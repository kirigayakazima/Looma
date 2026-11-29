mod achievement_watcher;
mod pc_runtime;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use base64::Engine;
use directories::ProjectDirs;
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

use looma_core::models::*;
use looma_core::pc_offline::{
    get_or_fetch_steam_schema, ParsedPcSave, PcOfflineSyncItemDecision, PcOfflineSyncOutcome,
    PcOfflineSyncPreview, WorkAchievementStatus,
};
use looma_core::LoomaCore;
use looma_database::LoomaDb;
use looma_scanner::{ScanOptions, ScanProgress, ScanSummary, Scanner};

use achievement_watcher::{
    show_achievement_toast_window, start_achievement_watcher, AchievementToastPayload,
};
use pc_runtime::{launch_pc_game_session, ActivePlaySession};

pub struct AppState {
    pub core: LoomaCore,
    pub active_session: Arc<Mutex<Option<ActivePlaySession>>>,
    pub watcher_enabled: Arc<AtomicBool>,
    pub pending_toast: Arc<Mutex<Option<AchievementToastPayload>>>,
    pub toast_gen: Arc<AtomicU64>,
}

// -------------------------------------------------------------
// Tauri IPC Commands
// -------------------------------------------------------------

#[tauri::command]
fn get_vault_info(state: State<'_, AppState>) -> Result<VaultInfo, String> {
    state.core.get_vault_info().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_vault_stats(state: State<'_, AppState>) -> Result<VaultStats, String> {
    state.core.get_vault_stats().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_assets(filter: Option<AssetFilter>, state: State<'_, AppState>) -> Result<Vec<Asset>, String> {
    state.core
        .query_assets(&filter.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn count_assets(filter: Option<AssetFilter>, state: State<'_, AppState>) -> Result<u64, String> {
    state.core
        .count_assets_with_filter(&filter.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn search_vault(
    query: String,
    category: Option<String>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<VaultSearchResults, String> {
    state.core
        .search_vault(&query, category.as_deref(), limit.unwrap_or(50))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_asset(id: String, state: State<'_, AppState>) -> Result<Option<Asset>, String> {
    state.core.get_asset(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_asset(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.delete_asset("desktop", &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn pick_folder() -> Result<Option<String>, String> {
    let folder = rfd::FileDialog::new().pick_folder();
    Ok(folder.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
async fn scan_directory(
    path: String,
    compute_hash: Option<bool>,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<ScanSummary, String> {
    let core = state.core.clone();
    let root = PathBuf::from(path);
    let options = ScanOptions {
        compute_hash: compute_hash.unwrap_or(true),
        ..Default::default()
    };

    tauri::async_runtime::spawn_blocking(move || {
        let progress_cb = move |progress: ScanProgress| {
            let _ = app_handle.emit("scan-progress", &progress);
        };
        core.scan_directory(&root, Some(options), Some(progress_cb))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_in_file_manager(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        // Windows explorer /select,"path" opens explorer with the file selected
        cmd.arg(format!("/select,{}", path));
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(&path);
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        let p = std::path::Path::new(&path);
        let parent = p.parent().unwrap_or(p);
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(parent);
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn read_asset_preview(path: String) -> Result<String, String> {
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err("File not found".to_string());
    }
    let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if meta.len() > 30 * 1024 * 1024 {
        return Err("File too large for direct inline preview".to_string());
    }
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

#[tauri::command]
fn list_entities(filter: Option<EntityFilter>, state: State<'_, AppState>) -> Result<Vec<Entity>, String> {
    state.core
        .list_entities(&filter.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_entity(id: String, state: State<'_, AppState>) -> Result<Option<Entity>, String> {
    state.core.get_entity(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_entity(entity: Entity, state: State<'_, AppState>) -> Result<(), String> {
    state.core.create_entity("desktop", &entity).map_err(|e| e.to_string())
}

#[tauri::command]
fn update_entity(entity: Entity, state: State<'_, AppState>) -> Result<(), String> {
    state.core.update_entity("desktop", &entity).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_entity(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.delete_entity("desktop", &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_relation(relation: Relation, state: State<'_, AppState>) -> Result<(), String> {
    state.core.create_relation("desktop", &relation).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_relation(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.delete_relation("desktop", &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_relation_between(source_id: String, target_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.delete_relation_between("desktop", &source_id, &target_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_relations_for_item(item_id: String, state: State<'_, AppState>) -> Result<Vec<Relation>, String> {
    state.core.list_relations_for_item(&item_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_memories(limit: Option<usize>, offset: Option<usize>, state: State<'_, AppState>) -> Result<Vec<Memory>, String> {
    state.core
        .list_memories(limit.unwrap_or(50), offset.unwrap_or(0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_memory(memory: Memory, state: State<'_, AppState>) -> Result<(), String> {
    state.core.create_memory("desktop", &memory).map_err(|e| e.to_string())
}

#[tauri::command]
fn update_memory(memory: Memory, state: State<'_, AppState>) -> Result<(), String> {
    state.core.update_memory("desktop", &memory).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_memory(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.delete_memory("desktop", &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_collections(state: State<'_, AppState>) -> Result<Vec<Collection>, String> {
    state.core.list_collections().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_collection(id: String, state: State<'_, AppState>) -> Result<Option<Collection>, String> {
    state.core.get_collection(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_collection(collection: Collection, state: State<'_, AppState>) -> Result<(), String> {
    state.core.create_collection("desktop", &collection).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_collection(id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.delete_collection("desktop", &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_collection_items(collection_id: String, state: State<'_, AppState>) -> Result<Vec<CollectionItem>, String> {
    state.core.list_collection_items(&collection_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn add_item_to_collection(collection_id: String, item_id: String, item_type: String, state: State<'_, AppState>) -> Result<(), String> {
    state.core.add_item_to_collection("desktop", &collection_id, &item_id, &item_type).map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_item_from_collection(collection_id: String, item_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.core.remove_item_from_collection("desktop", &collection_id, &item_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn query_timeline(filter: Option<TimelineFilter>, state: State<'_, AppState>) -> Result<Vec<TimelineItem>, String> {
    state.core
        .query_timeline(&filter.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct BackupArchiveEntry {
    name: String,
    path: String,
    created_at: String,
    manifest_version: String,
    entities_count: usize,
    assets_count: usize,
    covers_count: usize,
    achievement_schemas_count: usize,
    saves_count: usize,
    game_activities_count: usize,
    collections_count: usize,
    collection_items_count: usize,
    size_bytes: u64,
}

fn dir_size_bytes(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            } else if p.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            }
        }
    }
    total
}

#[tauri::command]
fn generate_manifest(state: State<'_, AppState>) -> Result<VaultManifest, String> {
    state.core.generate_manifest().map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_backup(destination_dir: Option<String>, state: State<'_, AppState>) -> Result<BackupResult, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dest_path = match destination_dir.and_then(|s| {
            let trimmed = s.trim().to_string();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        }) {
            Some(dir) => PathBuf::from(dir),
            None => core
                .get_vault_info()
                .map(|v| v.vault_path)
                .unwrap_or_else(|_| resolve_default_vault_path())
                .join("backups"),
        };
        std::fs::create_dir_all(&dest_path).map_err(|e| e.to_string())?;
        core.export_backup("desktop", &dest_path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn restore_backup(backup_path: String, state: State<'_, AppState>) -> Result<RestoreResult, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(backup_path);
        core.restore_backup("desktop", &p).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_recent_backups(state: State<'_, AppState>) -> Result<Vec<BackupArchiveEntry>, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let backups_dir = core
            .get_vault_info()
            .map(|v| v.vault_path)
            .unwrap_or_else(|_| resolve_default_vault_path())
            .join("backups");
        if !backups_dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut entries_out = Vec::new();
        let rd = std::fs::read_dir(&backups_dir).map_err(|e| e.to_string())?;
        for entry in rd.flatten() {
            let dir_path = entry.path();
            if !dir_path.is_dir() {
                continue;
            }
            let manifest_path = dir_path.join("manifest.json");
            if !manifest_path.is_file() {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_str::<VaultManifest>(&raw) else {
                continue;
            };
            let size_bytes = dir_size_bytes(&dir_path);
            entries_out.push(BackupArchiveEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                path: dir_path.to_string_lossy().to_string(),
                created_at: manifest.created_at.to_rfc3339(),
                manifest_version: manifest.manifest_version,
                entities_count: manifest.entities_count,
                assets_count: manifest.assets_count,
                covers_count: manifest.covers_count,
                achievement_schemas_count: manifest.achievement_schemas_count,
                saves_count: manifest.saves_count,
                game_activities_count: manifest.game_activities_count,
                collections_count: manifest.collections_count,
                collection_items_count: manifest.collection_items_count,
                size_bytes,
            });
        }
        entries_out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        entries_out.truncate(10);
        Ok(entries_out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn doctor_inspect(state: State<'_, AppState>) -> Result<VaultDoctorReport, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.doctor_inspect().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn doctor_cleanup_missing(state: State<'_, AppState>) -> Result<usize, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.doctor_cleanup_missing("desktop").map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_smart_insights(
    state: State<'_, AppState>,
) -> Result<looma_intelligence::SmartInsightsReport, String> {
    looma_intelligence::IntelligenceEngine::generate_insights(&state.core).map_err(|e| e.to_string())
}

#[tauri::command]
fn apply_smart_suggestion(
    state: State<'_, AppState>,
    suggestion: looma_intelligence::Suggestion,
) -> Result<bool, String> {
    looma_intelligence::IntelligenceEngine::apply_suggestion(&state.core, "desktop", &suggestion)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn apply_batch_suggestions(
    state: State<'_, AppState>,
    suggestions: Vec<looma_intelligence::Suggestion>,
) -> Result<looma_intelligence::BatchApplyResult, String> {
    Ok(looma_intelligence::IntelligenceEngine::apply_batch_suggestions(
        &state.core,
        "desktop",
        &suggestions,
    ))
}

#[tauri::command]
fn list_recent_audits(
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<AuditLog>, String> {
    state.core.list_recent_audits(limit.unwrap_or(50)).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_external_references(
    entity_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<ExternalReference>, String> {
    state.core.list_external_references(entity_id.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_external_reference(
    reference: ExternalReference,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.core.create_external_reference("desktop", &reference).map_err(|e| e.to_string())
}

#[tauri::command]
fn update_external_reference(
    reference: ExternalReference,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.core.update_external_reference("desktop", &reference).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_external_reference(
    id: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.core.delete_external_reference("desktop", &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_works(
    work_type: Option<String>,
    status: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<Entity>, String> {
    state.core.list_works(work_type.as_deref(), status.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_work_summary(
    id: String,
    state: State<'_, AppState>,
) -> Result<Option<WorkSummary>, String> {
    state.core.get_work_summary(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_work(
    title: String,
    kind: String,
    status: String,
    original_title: Option<String>,
    description: Option<String>,
    aliases: Option<Vec<String>>,
    platforms: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    let work_type = WorkType::parse(&kind);
    let record_status = RecordStatus::parse(&status);
    let mut work = state.core.create_work("desktop", &title, work_type, record_status, original_title, description)
        .map_err(|e| e.to_string())?;
    if let Some(alias_list) = aliases {
        if !alias_list.is_empty() {
            work = state.core.update_work_aliases("desktop", &work.id, alias_list)
                .map_err(|e| e.to_string())?;
        }
    }
    if work_type == WorkType::Game {
        if let Some(platform_list) = platforms {
            if !platform_list.is_empty() {
                work = state.core.update_work_platforms("desktop", &work.id, platform_list)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(work)
}

#[tauri::command]
fn update_work_platforms(
    id: String,
    platforms: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    state.core.update_work_platforms("desktop", &id, platforms)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_work_aliases(
    id: String,
    aliases: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    state.core.update_work_aliases("desktop", &id, aliases)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_primary_external_reference(
    entity_id: String,
    reference_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ExternalReference>, String> {
    state.core.set_primary_external_reference("desktop", &entity_id, &reference_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_work_status(
    id: String,
    status: String,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    let record_status = RecordStatus::parse(&status);
    state.core.update_work_status("desktop", &id, record_status)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_work_progress(
    id: String,
    position: f64,
    position_type: Option<String>,
    total_positions: Option<f64>,
    unit: Option<String>,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    let p_type = position_type.map(|s| ProgressPositionType::parse(&s));
    state.core.update_work_progress("desktop", &id, position, p_type, total_positions, unit)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    tauri_plugin_opener::open_url(&url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GameCandidate {
    pub id: String,
    pub path: String,
    pub deduced_title: String,
    pub drive: String,
    pub has_executable: bool,
    pub file_count: usize,
    pub matched_work_id: Option<String>,
    pub matched_work_title: Option<String>,
    pub already_linked: bool,
}

#[tauri::command]
fn update_work_cover_asset(
    id: String,
    cover_asset_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    state.core.update_work_cover_asset("desktop", &id, cover_asset_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn ensure_directory_asset(
    path: String,
    state: State<'_, AppState>,
) -> Result<Asset, String> {
    state.core.ensure_directory_asset("desktop", &path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn link_work_directory(
    work_id: String,
    path: String,
    state: State<'_, AppState>,
) -> Result<Asset, String> {
    let (asset, _) = state.core.link_work_directory("desktop", &work_id, &path)
        .map_err(|e| e.to_string())?;
    Ok(asset)
}

#[tauri::command]
fn relocate_work_directory(
    work_id: String,
    old_asset_id: String,
    new_path: String,
    state: State<'_, AppState>,
) -> Result<Asset, String> {
    let (asset, _) = state.core.relocate_work_directory("desktop", &work_id, &old_asset_id, &new_path)
        .map_err(|e| e.to_string())?;
    Ok(asset)
}

#[tauri::command]
fn record_experience(
    subject_id: String,
    event_type: String,
    title: Option<String>,
    note: Option<String>,
    occurred_precision: Option<String>,
    occurred_value: Option<String>,
    context_json: Option<serde_json::Value>,
    state: State<'_, AppState>,
) -> Result<ExperienceEntry, String> {
    let mut exp = ExperienceEntry::new(subject_id, event_type);
    exp.title = title;
    exp.note = note;
    if let Some(p) = occurred_precision {
        exp.occurred_precision = p;
    }
    exp.occurred_value = occurred_value;
    if let Some(ctx) = context_json {
        exp.context_json = ctx;
    }

    state.core.record_experience("desktop", &exp, &[], None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn complete_work_and_record_experience(
    work_id: String,
    event_type: Option<String>,
    title: Option<String>,
    note: Option<String>,
    occurred_precision: Option<String>,
    occurred_value: Option<String>,
    context_json: Option<serde_json::Value>,
    state: State<'_, AppState>,
) -> Result<(Entity, ExperienceEntry), String> {
    let mut exp = ExperienceEntry::new(&work_id, event_type.unwrap_or_else(|| experience_events::COMPLETED.to_string()));
    exp.title = title;
    exp.note = note;
    if let Some(p) = occurred_precision {
        exp.occurred_precision = p;
    }
    exp.occurred_value = occurred_value;
    if let Some(ctx) = context_json {
        exp.context_json = ctx;
    }

    state.core.complete_work_and_record_experience("desktop", &work_id, exp, &[], None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_experiences_for_work(
    work_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ExperienceEntry>, String> {
    state.core.list_experiences_for_work(&work_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn archive_experience(
    id: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.core.archive_experience("desktop", &id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pick_json_file() -> Result<Option<String>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("JSON Files", &["json"])
        .pick_file();
    Ok(file.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
fn read_file_content(path: String) -> Result<String, String> {
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err(format!("File does not exist: {path}"));
    }
    let metadata = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if metadata.len() > 50 * 1024 * 1024 {
        return Err("File is too large (maximum 50MB)".to_string());
    }
    std::fs::read_to_string(p).map_err(|e| format!("Failed to read file: {e}"))
}

#[tauri::command]
fn preview_switch_import(
    json_content: String,
    user_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<SwitchImportPreview, String> {
    state.core.preview_switch_import(&json_content, user_id.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn commit_switch_import(
    decision: SwitchImportDecision,
    state: State<'_, AppState>,
) -> Result<SwitchImportOutcome, String> {
    state.core.commit_switch_import("desktop", &decision).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_game_activities(
    work_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<GameActivityRecord>, String> {
    state.core.list_game_activities_for_work(&work_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_all_game_activities(
    state: State<'_, AppState>,
) -> Result<Vec<GameActivityRecord>, String> {
    state.core.list_all_game_activities().map_err(|e| e.to_string())
}

#[tauri::command]
fn pick_exe_file() -> Result<Option<String>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("Windows Executables", &["exe"])
        .pick_file();
    Ok(file.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
fn pick_save_file() -> Result<Option<String>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("Game Saves", &["sl2", "co2", "sav", "dat", "json", "*"])
        .pick_file();
    Ok(file.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
fn update_work_pc_config(
    id: String,
    steam_appid: Option<String>,
    executable_path: Option<String>,
    save_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<Entity, String> {
    state
        .core
        .update_work_pc_config("desktop", &id, steam_appid, executable_path, save_path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn preview_pc_offline_sync(
    fetch_online_meta: Option<bool>,
    state: State<'_, AppState>,
) -> Result<PcOfflineSyncPreview, String> {
    let core = state.core.clone();
    let fetch = fetch_online_meta.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || core.preview_pc_offline_sync(fetch))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn commit_pc_offline_sync(
    items: Vec<PcOfflineSyncItemDecision>,
    state: State<'_, AppState>,
) -> Result<PcOfflineSyncOutcome, String> {
    state
        .core
        .commit_pc_offline_sync("desktop", &items)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn refresh_pc_work_save(
    work_id: String,
    state: State<'_, AppState>,
) -> Result<Option<ParsedPcSave>, String> {
    state
        .core
        .refresh_pc_work_save("desktop", &work_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_work_achievements(
    work_id: String,
    allow_network: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Option<WorkAchievementStatus>, String> {
    let core = state.core.clone();
    let network = allow_network.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || core.get_work_achievements(&work_id, network))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_pc_game(
    work_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActivePlaySession, String> {
    launch_pc_game_session(
        app_handle,
        state.core.clone(),
        state.active_session.clone(),
        work_id,
    )
}

#[tauri::command]
fn get_active_pc_session(
    state: State<'_, AppState>,
) -> Result<Option<ActivePlaySession>, String> {
    Ok(state.active_session.lock().clone())
}

#[tauri::command]
fn get_achievement_watcher_status(
    state: State<'_, AppState>,
) -> Result<bool, String> {
    Ok(state.watcher_enabled.load(Ordering::Relaxed))
}

#[tauri::command]
fn set_achievement_watcher_enabled(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.watcher_enabled.store(enabled, Ordering::Relaxed);
    Ok(enabled)
}

#[tauri::command]
fn get_pending_achievement_toast(
    state: State<'_, AppState>,
) -> Result<Option<AchievementToastPayload>, String> {
    Ok(state.pending_toast.lock().clone())
}

#[tauri::command]
async fn test_achievement_toast(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let core = state.core.clone();
    let payload = tauri::async_runtime::spawn_blocking(move || -> Result<AchievementToastPayload, String> {
        let cache_dir = core
            .steam_achievement_cache_dir()
            .map_err(|e| e.to_string())?;
        let schema = get_or_fetch_steam_schema(&cache_dir, "1245620", true);
        let sample_meta = schema.as_ref().and_then(|s| {
            s.achievements
                .iter()
                .find(|a| a.api_name == "ACH34")
                .or_else(|| s.achievements.first())
        });

        Ok(AchievementToastPayload {
            appid: "1245620".to_string(),
            game_name: schema
                .as_ref()
                .and_then(|s| s.game_name.clone())
                .unwrap_or_else(|| "艾尔登法环".to_string()),
            api_name: sample_meta
                .map(|m| m.api_name.clone())
                .unwrap_or_else(|| "ACH34".to_string()),
            title: sample_meta
                .map(|m| m.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "狮子混种".to_string()),
            description: sample_meta
                .map(|m| m.description.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "打败狮子混种".to_string()),
            icon_url: sample_meta.and_then(|m| m.icon_url.clone()),
            unlocked_count: 2,
            total_count: schema.as_ref().map(|s| s.total_count).filter(|&c| c > 0).or(Some(42)),
            source: "CODEX · 预览测试".to_string(),
        })
    })
    .await
    .map_err(|e| e.to_string())??;

    show_achievement_toast_window(
        &app_handle,
        &state.pending_toast,
        &state.toast_gen,
        payload,
    );
    Ok(())
}

#[tauri::command]
fn pick_image_file() -> Result<Option<String>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
        .pick_file();
    Ok(file.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
async fn set_work_cover_from_file(
    work_id: String,
    file_path: String,
    state: State<'_, AppState>,
) -> Result<Asset, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = std::path::Path::new(&file_path);
        core.set_work_cover_from_file("desktop", &work_id, p, true)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_work_cover(
    work_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.remove_work_cover("desktop", &work_id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_and_set_work_cover(
    work_id: String,
    image_url: String,
    user_selected: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Asset, String> {
    let core = state.core.clone();
    let selected = user_selected.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        core.download_and_set_work_cover("desktop", &work_id, &image_url, selected)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_cover_candidates(
    work_id: String,
    search_term: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<CoverCandidate>, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.fetch_cover_candidates(&work_id, search_term.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn batch_auto_match_game_covers(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<AutoMatchResult, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.batch_auto_match_game_covers_with_progress("desktop", move |prog| {
            let _ = app_handle.emit("cover-match-progress", &prog);
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_ai_service_status(
    endpoint: Option<String>,
    api_key: Option<String>,
    state: State<'_, AppState>,
) -> Result<AiServiceStatus, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.check_ai_service_status(endpoint.as_deref(), api_key.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn analyze_game_with_ai(
    raw_title: String,
    endpoint: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    state: State<'_, AppState>,
) -> Result<AiGameAnalysis, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.analyze_game_with_ai(
            &raw_title,
            endpoint.as_deref(),
            api_key.as_deref(),
            model.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_bangumi_sync_status(
    state: State<'_, AppState>,
) -> Result<BangumiSyncStatus, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.get_bangumi_sync_status())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_bangumi_sync_config(
    token: Option<String>,
    privacy_mode: BangumiPrivacyMode,
    conflict_policy: BangumiConflictPolicy,
    sync_manga: bool,
    sync_games: bool,
    sync_anime: bool,
    state: State<'_, AppState>,
) -> Result<BangumiSyncStatus, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.save_bangumi_sync_config(
            "desktop",
            token,
            privacy_mode,
            conflict_policy,
            sync_manga,
            sync_games,
            sync_anime,
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_bangumi_sync_config(state: State<'_, AppState>) -> Result<(), String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.clear_bangumi_sync_config("desktop"))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn preview_bangumi_sync(
    include_manga: Option<bool>,
    include_games: Option<bool>,
    include_anime: Option<bool>,
    state: State<'_, AppState>,
) -> Result<BangumiSyncPreview, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.preview_bangumi_sync(include_manga, include_games, include_anime)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn execute_bangumi_sync(
    mode: BangumiSyncMode,
    include_manga: Option<bool>,
    include_games: Option<bool>,
    include_anime: Option<bool>,
    state: State<'_, AppState>,
) -> Result<BangumiSyncExecutionResult, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.execute_bangumi_sync("desktop", mode, include_manga, include_games, include_anime)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn detect_game_candidates(
    root_path: String,
    state: State<'_, AppState>,
) -> Result<Vec<GameCandidate>, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = std::path::Path::new(&root_path);
        if !p.exists() {
            return Err(format!("Path does not exist: {}", root_path));
        }

        let existing_games = core.list_works(Some("game"), None).unwrap_or_default();

        let mut candidates = Vec::new();
        let read_dir = match std::fs::read_dir(p) {
            Ok(rd) => rd,
            Err(e) => return Err(format!("Failed to read directory: {e}")),
        };

        for entry in read_dir.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                let dir_name = entry.file_name().to_string_lossy().to_string();
                if dir_name.starts_with('.') || dir_name == "$RECYCLE.BIN" || dir_name == "System Volume Information" {
                    continue;
                }

                let mut has_exe = false;
                let mut file_count = 0usize;
                if let Ok(sub_rd) = std::fs::read_dir(&entry_path) {
                    for sub_entry in sub_rd.flatten() {
                        file_count += 1;
                        if let Some(ext) = sub_entry.path().extension() {
                            if ext.to_string_lossy().eq_ignore_ascii_case("exe") {
                                has_exe = true;
                            }
                        }
                    }
                }

                let path_str = entry_path.to_string_lossy().to_string();
                let drive = if path_str.len() >= 2 && &path_str[1..2] == ":" {
                    path_str[0..2].to_uppercase()
                } else {
                    "Local".to_string()
                };

                let deduced_title = dir_name.replace('_', " ").replace('-', " ");
                let mut matched_work_id = None;
                let mut matched_work_title = None;
                let norm_deduced = deduced_title.to_lowercase().replace(' ', "");

                for w in &existing_games {
                    let norm_w = w.title.to_lowercase().replace(' ', "");
                    let mut is_match = norm_w == norm_deduced || norm_w.contains(&norm_deduced) || norm_deduced.contains(&norm_w);
                    if !is_match {
                        if let Some(meta) = w.as_work_metadata() {
                            if let Some(ref orig) = meta.original_title {
                                let norm_orig = orig.to_lowercase().replace(' ', "");
                                if norm_orig == norm_deduced || norm_orig.contains(&norm_deduced) || norm_deduced.contains(&norm_orig) {
                                    is_match = true;
                                }
                            }
                            if !is_match {
                                for al in &meta.aliases {
                                    let norm_al = al.to_lowercase().replace(' ', "");
                                    if norm_al == norm_deduced || norm_al.contains(&norm_deduced) || norm_deduced.contains(&norm_al) {
                                        is_match = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if is_match {
                        matched_work_id = Some(w.id.clone());
                        matched_work_title = Some(w.title.clone());
                        break;
                    }
                }

                let norm_path = looma_core::normalize_directory_path(&path_str);
                let already_linked = core.get_asset_by_path(&norm_path).unwrap_or(None).is_some()
                    || core.get_asset_by_path(&path_str).unwrap_or(None).is_some();

                candidates.push(GameCandidate {
                    id: format!("cand_{}", uuid::Uuid::new_v4().to_string()[..8].to_string()),
                    path: path_str,
                    deduced_title,
                    drive,
                    has_executable: has_exe,
                    file_count,
                    matched_work_id,
                    matched_work_title,
                    already_linked,
                });
            }
        }

        Ok(candidates)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_asset_thumbnail(
    asset_id: String,
    max_dimension: Option<u32>,
    state: State<'_, AppState>,
) -> Result<Option<ThumbnailResult>, String> {
    state.core.get_asset_thumbnail(&asset_id, max_dimension.unwrap_or(320))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_thumbnail_cache_stats(
    state: State<'_, AppState>,
) -> Result<ThumbnailCacheStats, String> {
    state.core.get_thumbnail_cache_stats()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_thumbnail_cache(
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.core.clear_thumbnail_cache()
        .map_err(|e| e.to_string())
}

fn resolve_default_vault_path() -> PathBuf {
    if let Some(proj_dirs) = ProjectDirs::from("com", "looma", "Looma") {
        let data_dir = proj_dirs.data_dir();
        std::fs::create_dir_all(data_dir).ok();
        data_dir.to_path_buf()
    } else {
        PathBuf::from("./looma_vault")
    }
}

pub fn run() {
    let vault_path = resolve_default_vault_path();
    let vp_clone = vault_path.clone();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("Looma panicked: {info}\nBacktrace:\n{:?}", std::backtrace::Backtrace::capture());
        let _ = std::fs::write("looma_crash.log", &msg);
        let _ = std::fs::write(vp_clone.join("looma_crash.log"), &msg);
        eprintln!("{msg}");
    }));

    tracing_subscriber::fmt::init();
    let db = match LoomaDb::open(&vault_path) {
        Ok(db) => db,
        Err(e) => {
            let msg = format!("Failed to open LoomaDb at {:?}: {e}", vault_path);
            let _ = std::fs::write("looma_error.log", &msg);
            let _ = std::fs::write(vault_path.join("looma_error.log"), &msg);
            panic!("{}", msg);
        }
    };
    let core = LoomaCore::new(Arc::new(db)).with_scan_engine(Arc::new(Scanner));
    let active_session = Arc::new(Mutex::new(None));
    let watcher_enabled = Arc::new(AtomicBool::new(true));
    let pending_toast = Arc::new(Mutex::new(None));
    let toast_gen = Arc::new(AtomicU64::new(0));

    let core_for_watcher = core.clone();
    let watcher_flag_clone = watcher_enabled.clone();
    let pending_toast_clone = pending_toast.clone();
    let toast_gen_clone = toast_gen.clone();

    if let Err(e) = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            core,
            active_session,
            watcher_enabled,
            pending_toast,
            toast_gen,
        })
        .setup(move |app| {
            start_achievement_watcher(
                app.handle().clone(),
                core_for_watcher.clone(),
                watcher_flag_clone.clone(),
                pending_toast_clone.clone(),
                toast_gen_clone.clone(),
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    if let Some(toast) = window.app_handle().get_webview_window("achievement-toast") {
                        let _ = toast.close();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_vault_info,
            get_vault_stats,
            list_assets,
            count_assets,
            search_vault,
            get_asset,
            delete_asset,
            pick_folder,
            scan_directory,
            open_in_file_manager,
            read_asset_preview,
            list_entities,
            get_entity,
            create_entity,
            update_entity,
            delete_entity,
            create_relation,
            delete_relation,
            delete_relation_between,
            list_relations_for_item,
            list_memories,
            create_memory,
            update_memory,
            delete_memory,
            list_collections,
            get_collection,
            create_collection,
            delete_collection,
            list_collection_items,
            add_item_to_collection,
            remove_item_from_collection,
            query_timeline,
            generate_manifest,
            export_backup,
            restore_backup,
            list_recent_backups,
            doctor_inspect,
            doctor_cleanup_missing,
            get_smart_insights,
            apply_smart_suggestion,
            apply_batch_suggestions,
            list_recent_audits,
            list_external_references,
            create_external_reference,
            update_external_reference,
            delete_external_reference,
            list_works,
            get_work_summary,
            create_work,
            update_work_status,
            update_work_progress,
            update_work_aliases,
            set_primary_external_reference,
            update_work_cover_asset,
            ensure_directory_asset,
            link_work_directory,
            relocate_work_directory,
            detect_game_candidates,
            open_external_url,
            record_experience,
            complete_work_and_record_experience,
            list_experiences_for_work,
            archive_experience,
            get_asset_thumbnail,
            get_thumbnail_cache_stats,
            clear_thumbnail_cache,
            pick_json_file,
            read_file_content,
            preview_switch_import,
            commit_switch_import,
            list_game_activities,
            list_all_game_activities,
            update_work_platforms,
            pick_exe_file,
            pick_save_file,
            update_work_pc_config,
            preview_pc_offline_sync,
            commit_pc_offline_sync,
            refresh_pc_work_save,
            get_work_achievements,
            launch_pc_game,
            get_active_pc_session,
            get_achievement_watcher_status,
            set_achievement_watcher_enabled,
            get_pending_achievement_toast,
            test_achievement_toast,
            pick_image_file,
            set_work_cover_from_file,
            remove_work_cover,
            download_and_set_work_cover,
            fetch_cover_candidates,
            batch_auto_match_game_covers,
            check_ai_service_status,
            analyze_game_with_ai,
            get_bangumi_sync_status,
            save_bangumi_sync_config,
            clear_bangumi_sync_config,
            preview_bangumi_sync,
            execute_bangumi_sync
        ])
        .run(tauri::generate_context!())
    {
        let msg = format!("Failed to run Tauri: {e}");
        let _ = std::fs::write("looma_error.log", &msg);
        let _ = std::fs::write(vault_path.join("looma_error.log"), &msg);
        panic!("{}", msg);
    }
}
