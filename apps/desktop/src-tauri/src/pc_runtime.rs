use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use looma_core::models::TypeSpecificMetadata;
use looma_core::LoomaCore;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivePlaySession {
    pub work_id: String,
    pub work_title: String,
    pub executable_path: String,
    pub started_at_unix: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedSessionSummary {
    pub work_id: String,
    pub work_title: String,
    pub elapsed_seconds: u64,
    pub total_playtime_seconds: u64,
    pub launch_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcSessionEvent {
    pub active: Option<ActivePlaySession>,
    pub last_completed: Option<CompletedSessionSummary>,
}

pub fn is_process_running(exe_name: &str) -> bool {
    let trimmed = exe_name.trim();
    if trimmed.is_empty() {
        return false;
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let output = Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {trimmed}"), "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(out) = output {
            let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return text.contains(&trimmed.to_lowercase());
        }
    }

    false
}

pub fn launch_pc_game_session(
    app_handle: AppHandle,
    core: LoomaCore,
    active_session: Arc<Mutex<Option<ActivePlaySession>>>,
    work_id: String,
) -> Result<ActivePlaySession, String> {
    let entity = core
        .get_entity(&work_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("未找到游戏档案: {work_id}"))?;

    let exe_path = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
        Some(TypeSpecificMetadata::Game(g)) => g.executable_path,
        _ => None,
    }
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "尚未绑定游戏启动程序 (.exe)，请先选择可执行文件".to_string())?;

    let exe = Path::new(&exe_path);
    if !exe.is_file() {
        return Err(format!("启动程序不存在: {exe_path}"));
    }

    {
        let guard = active_session.lock();
        if let Some(ref running) = *guard {
            return Err(format!("当前已有游戏正在运行计时: {}", running.work_title));
        }
    }

    let mut cmd = Command::new(exe);
    if let Some(parent) = exe.parent() {
        cmd.current_dir(parent);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动游戏失败 ({exe_path}): {e}"))?;

    let started_at_unix = Utc::now().timestamp();
    let session = ActivePlaySession {
        work_id: work_id.clone(),
        work_title: entity.title.clone(),
        executable_path: exe_path.clone(),
        started_at_unix,
    };

    *active_session.lock() = Some(session.clone());
    let _ = app_handle.emit_to(
        "main",
        "pc-session-updated",
        PcSessionEvent {
            active: Some(session.clone()),
            last_completed: None,
        },
    );

    let exe_name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let work_title = entity.title.clone();

    std::thread::spawn(move || {
        let _ = child.wait();

        // Give stub launchers a moment in case they respawn under the same executable name
        if !exe_name.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(1200));
            while is_process_running(&exe_name) {
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        }

        let elapsed_secs = (Utc::now().timestamp() - started_at_unix).max(0) as u64;
        *active_session.lock() = None;

        let mut last_completed = None;
        if elapsed_secs >= 5 {
            if let Ok(rec) = core.record_pc_launch_session("desktop", &work_id, elapsed_secs) {
                let _ = core.refresh_pc_work_save("desktop", &work_id);
                last_completed = Some(CompletedSessionSummary {
                    work_id: work_id.clone(),
                    work_title: work_title.clone(),
                    elapsed_seconds: elapsed_secs,
                    total_playtime_seconds: rec.playtime_seconds,
                    launch_count: rec.launch_count.unwrap_or(1),
                });
            }
        }

        let _ = app_handle.emit_to(
            "main",
            "pc-session-updated",
            PcSessionEvent {
                active: None,
                last_completed,
            },
        );
    });

    Ok(session)
}
