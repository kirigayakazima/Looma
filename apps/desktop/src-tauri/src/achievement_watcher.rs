use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalPosition, Manager, WebviewUrl, WebviewWindowBuilder};

use looma_core::pc_offline::{
    get_or_fetch_steam_schema, list_watched_achievement_files, parse_achievement_file,
    scan_offline_steam_emulators,
};
use looma_core::LoomaCore;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AchievementToastPayload {
    pub appid: String,
    pub game_name: String,
    pub api_name: String,
    pub title: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    pub unlocked_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_count: Option<usize>,
    pub source: String,
}

fn position_bottom_right(app_handle: &AppHandle) -> Option<(f64, f64)> {
    if let Ok(Some(mon)) = app_handle.primary_monitor() {
        let scale = mon.scale_factor();
        let w_logical = (mon.size().width as f64) / scale;
        let h_logical = (mon.size().height as f64) / scale;
        let x = (w_logical - 416.0).max(16.0);
        let y = (h_logical - 160.0).max(16.0);
        return Some((x, y));
    }
    None
}

pub fn show_achievement_toast_window(
    app_handle: &AppHandle,
    pending_toast: &Arc<Mutex<Option<AchievementToastPayload>>>,
    toast_gen: &Arc<AtomicU64>,
    payload: AchievementToastPayload,
) {
    *pending_toast.lock() = Some(payload.clone());
    let gen = toast_gen.fetch_add(1, Ordering::SeqCst) + 1;

    let app_for_ui = app_handle.clone();
    let payload_for_ui = payload.clone();
    let _ = app_handle.run_on_main_thread(move || {
        if let Some(win) = app_for_ui.get_webview_window("achievement-toast") {
            if let Some((x, y)) = position_bottom_right(&app_for_ui) {
                let _ = win.set_position(LogicalPosition::new(x, y));
            }
            let _ = win.set_ignore_cursor_events(true);
            let _ = win.show();
            let _ = win.emit("show-achievement-toast", &payload_for_ui);
        } else {
            let mut builder = WebviewWindowBuilder::new(
                &app_for_ui,
                "achievement-toast",
                WebviewUrl::App("index.html?view=achievement-toast".into()),
            )
            .title("Looma Achievement")
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .focused(false)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .inner_size(392.0, 112.0);

            if let Some((x, y)) = position_bottom_right(&app_for_ui) {
                builder = builder.position(x, y);
            }

            if let Ok(win) = builder.build() {
                let _ = win.set_ignore_cursor_events(true);
                let win_emit = win.clone();
                let p_clone = payload_for_ui.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(350));
                    let _ = win_emit.emit("show-achievement-toast", &p_clone);
                });
            }
        }
    });

    let app_hide = app_handle.clone();
    let gen_ref = toast_gen.clone();
    let pending_hide = pending_toast.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(6200));
        if gen_ref.load(Ordering::SeqCst) == gen {
            *pending_hide.lock() = None;
            let app_inner = app_hide.clone();
            let _ = app_hide.run_on_main_thread(move || {
                if let Some(win) = app_inner.get_webview_window("achievement-toast") {
                    let _ = win.hide();
                }
            });
        }
    });
}

pub fn start_achievement_watcher(
    app_handle: AppHandle,
    core: LoomaCore,
    watcher_enabled: Arc<AtomicBool>,
    pending_toast: Arc<Mutex<Option<AchievementToastPayload>>>,
    toast_gen: Arc<AtomicU64>,
) {
    std::thread::spawn(move || {
        let mut known_unlocked: HashSet<(String, String)> = HashSet::new();
        let mut file_mtimes: HashMap<PathBuf, SystemTime> = HashMap::new();

        // Snapshot already unlocked achievements at startup so we never replay old popups
        for (appid, source, path) in list_watched_achievement_files() {
            if let Ok(meta) = fs::metadata(&path) {
                if let Ok(mtime) = meta.modified() {
                    file_mtimes.insert(path.clone(), mtime);
                }
            }
            for item in parse_achievement_file(&path, &source) {
                known_unlocked.insert((appid.clone(), item.api_name));
            }
        }

        loop {
            std::thread::sleep(Duration::from_secs(2));
            if !watcher_enabled.load(Ordering::Relaxed) {
                continue;
            }

            let watched = list_watched_achievement_files();
            for (appid, source, path) in watched {
                let Ok(meta) = fs::metadata(&path) else { continue };
                let Ok(mtime) = meta.modified() else { continue };
                if let Some(prev_mtime) = file_mtimes.get(&path) {
                    if *prev_mtime == mtime {
                        continue;
                    }
                }
                file_mtimes.insert(path.clone(), mtime);

                let items = parse_achievement_file(&path, &source);
                let newly_unlocked: Vec<_> = items
                    .into_iter()
                    .filter(|item| !known_unlocked.contains(&(appid.clone(), item.api_name.clone())))
                    .collect();

                if newly_unlocked.is_empty() {
                    continue;
                }

                let cache_dir = core
                    .steam_achievement_cache_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("looma_steam_cache"));
                let schema = get_or_fetch_steam_schema(&cache_dir, &appid, true);
                let emu_entry = scan_offline_steam_emulators()
                    .into_iter()
                    .find(|e| e.appid == appid);

                let unlocked_count = emu_entry
                    .as_ref()
                    .map(|e| e.achievements.len())
                    .unwrap_or(newly_unlocked.len());
                let total_count = schema.as_ref().map(|s| s.total_count).filter(|&c| c > 0);
                let sources = emu_entry
                    .as_ref()
                    .map(|e| e.emulators.clone())
                    .unwrap_or_else(|| vec![source.clone()]);

                let updated_work = core
                    .record_unlocked_achievement_for_appid(
                        "desktop",
                        &appid,
                        unlocked_count,
                        total_count,
                        &sources,
                    )
                    .ok()
                    .flatten();

                let game_name = updated_work
                    .as_ref()
                    .map(|w| w.title.clone())
                    .or_else(|| schema.as_ref().and_then(|s| s.game_name.clone()))
                    .unwrap_or_else(|| format!("AppID {appid}"));

                for (idx, ach) in newly_unlocked.into_iter().enumerate() {
                    if idx > 0 {
                        std::thread::sleep(Duration::from_millis(4500));
                    }
                    known_unlocked.insert((appid.clone(), ach.api_name.clone()));

                    let ach_meta = schema
                        .as_ref()
                        .and_then(|s| s.achievements.iter().find(|m| m.api_name == ach.api_name));

                    let title = ach_meta
                        .map(|m| m.name.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| ach.api_name.clone());
                    let description = ach_meta
                        .map(|m| m.description.clone())
                        .unwrap_or_else(|| format!("来自 {source} 的离线成就解锁"));
                    let icon_url = ach_meta.and_then(|m| m.icon_url.clone());

                    let payload = AchievementToastPayload {
                        appid: appid.clone(),
                        game_name: game_name.clone(),
                        api_name: ach.api_name.clone(),
                        title,
                        description,
                        icon_url,
                        unlocked_count,
                        total_count,
                        source: source.clone(),
                    };

                    show_achievement_toast_window(&app_handle, &pending_toast, &toast_gen, payload.clone());
                    let _ = app_handle.emit_to("main", "pc-achievement-unlocked", &payload);
                }
            }
        }
    });
}
