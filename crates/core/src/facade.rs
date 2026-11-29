use std::path::Path;
use std::sync::Arc;
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;
use base64::Engine;

use crate::error::{LoomaError, LoomaResult};
use crate::events::{DomainEvent, EventBus, EventEnvelope};
use crate::models::*;
use crate::pc_offline::*;
use crate::services::*;

pub trait VaultRepository:
    VaultService
    + AssetService
    + EntityService
    + RelationService
    + MemoryService
    + CollectionService
    + TimelineService
    + BackupService
    + AuditService
    + ExternalReferenceService
    + ExperienceService
    + SourceRootService
    + SearchService
    + GameActivityService
    + Send
    + Sync
{
}

impl<T> VaultRepository for T where
    T: VaultService
        + AssetService
        + EntityService
        + RelationService
        + MemoryService
        + CollectionService
        + TimelineService
        + BackupService
        + AuditService
        + ExternalReferenceService
        + ExperienceService
        + SourceRootService
        + SearchService
        + GameActivityService
        + Send
        + Sync
{
}

/// Normalizes a directory path string for stable cross-platform deduplication and storage.
pub fn normalize_directory_path(raw: &str) -> String {
    let s = raw.trim();
    // Replace all backslashes with forward slashes
    let mut normalized = s.replace('\\', "/");
    // Strip Windows extended-length prefix \\?\ or //?/
    if let Some(stripped) = normalized.strip_prefix("//?/") {
        normalized = stripped.to_string();
    }
    // Check if Windows UNC network path (starts with //)
    let is_unc = normalized.starts_with("//");
    let body = if is_unc {
        &normalized[2..]
    } else {
        &normalized[..]
    };

    // Remove consecutive duplicate slashes in the path body
    let mut cleaned = String::with_capacity(normalized.len());
    let mut prev_slash = false;
    for c in body.chars() {
        if c == '/' {
            if !prev_slash {
                cleaned.push(c);
                prev_slash = true;
            }
        } else {
            cleaned.push(c);
            prev_slash = false;
        }
    }

    let mut result = if is_unc {
        format!("//{}", cleaned)
    } else {
        cleaned
    };

    // Uppercase drive letter on Windows (e.g. "e:/..." -> "E:/...")
    if result.len() >= 2 && result.as_bytes()[1] == b':' {
        let drive = result[0..1].to_ascii_uppercase();
        result = format!("{}{}", drive, &result[1..]);
    }
    // Trim trailing slash unless it's root like "E:/" or "/" or UNC root like "//server/share"
    if !is_unc && result.len() > 3 && result.ends_with('/') {
        result.pop();
    } else if is_unc && result.len() > 2 && result.ends_with('/') {
        result.pop();
    }
    result
}

/// Checks if `child_path` is strictly equal to or inside `root_path`.
/// Handles Windows case-insensitivity and segment boundaries correctly.
pub fn is_path_under_root(child_path: &str, root_path: &str) -> bool {
    let child_norm = normalize_directory_path(child_path);
    let root_norm = normalize_directory_path(root_path);

    #[cfg(target_os = "windows")]
    let (c, r) = (child_norm.to_lowercase(), root_norm.to_lowercase());
    #[cfg(not(target_os = "windows"))]
    let (c, r) = (child_norm, root_norm);

    if c == r {
        return true;
    }

    if c.starts_with(&r) {
        if r.ends_with('/') {
            return true;
        }
        if c.as_bytes().get(r.len()) == Some(&b'/') {
            return true;
        }
    }
    false
}

/// Computes the relative subpath of `target_path` within `base_path`.
/// Returns `Some(relative_path)` if `target_path` is strictly equal to or inside `base_path`,
/// or `None` otherwise. Handles Windows case-insensitivity and path segment boundaries.
pub fn compute_relative_subpath(base_path: &str, target_path: &str) -> Option<String> {
    let base_norm = normalize_directory_path(base_path);
    let target_norm = normalize_directory_path(target_path);

    #[cfg(target_os = "windows")]
    let matches = target_norm.to_lowercase().starts_with(&base_norm.to_lowercase());
    #[cfg(not(target_os = "windows"))]
    let matches = target_norm.starts_with(&base_norm);

    if !matches {
        return None;
    }

    if target_norm.len() == base_norm.len() {
        return Some(String::new());
    }

    let remainder = &target_norm[base_norm.len()..];
    if remainder.starts_with('/') {
        Some(remainder.trim_start_matches('/').to_string())
    } else {
        None
    }
}

/// The unified Core Application Facade for Looma.
/// Desktop, CLI, and MCP MUST interact with this facade instead of directly manipulating database or internal state.
#[derive(Clone)]
pub struct LoomaCore {
    repo: Arc<dyn VaultRepository>,
    event_bus: EventBus,
    scan_engine: Arc<std::sync::RwLock<Option<Arc<dyn ScanEngine>>>>,
}

use std::sync::atomic::{AtomicUsize, Ordering};

static CONCURRENT_THUMBNAIL_JOBS: AtomicUsize = AtomicUsize::new(0);
const MAX_CONCURRENT_THUMBNAIL_DECODES: usize = 4;

struct ThumbnailThrottleGuard;

impl ThumbnailThrottleGuard {
    fn acquire() -> Self {
        while CONCURRENT_THUMBNAIL_JOBS.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_THUMBNAIL_DECODES {
            CONCURRENT_THUMBNAIL_JOBS.fetch_sub(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        ThumbnailThrottleGuard
    }
}

impl Drop for ThumbnailThrottleGuard {
    fn drop(&mut self) {
        CONCURRENT_THUMBNAIL_JOBS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl LoomaCore {
    pub fn new(repo: Arc<dyn VaultRepository>) -> Self {
        Self {
            repo,
            event_bus: EventBus::new(),
            scan_engine: Arc::new(std::sync::RwLock::new(None)),
        }
    }

    pub fn with_event_bus(repo: Arc<dyn VaultRepository>, event_bus: EventBus) -> Self {
        Self {
            repo,
            event_bus,
            scan_engine: Arc::new(std::sync::RwLock::new(None)),
        }
    }

    pub fn with_scan_engine(self, engine: Arc<dyn ScanEngine>) -> Self {
        *self.scan_engine.write().unwrap() = Some(engine);
        self
    }

    pub fn set_scan_engine(&self, engine: Arc<dyn ScanEngine>) {
        *self.scan_engine.write().unwrap() = Some(engine);
    }

    pub fn repository(&self) -> &Arc<dyn VaultRepository> {
        &self.repo
    }

    pub fn event_bus(&self) -> &EventBus {
        &self.event_bus
    }

    pub fn subscribe_events<F>(&self, handler: F)
    where
        F: Fn(&EventEnvelope) + Send + Sync + 'static,
    {
        self.event_bus.subscribe(handler);
    }

    fn emit_event(&self, actor: &str, event: DomainEvent) {
        self.event_bus.publish(EventEnvelope::new(actor, event));
    }

    // --- Audit Log ---
    pub fn record_audit(
        &self,
        actor: &str,
        operation: &str,
        target_type: &str,
        target_id: &str,
        result: &str,
        details: serde_json::Value,
    ) -> LoomaResult<()> {
        let log = AuditLog {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            actor: actor.to_string(),
            operation: operation.to_string(),
            target_type: target_type.to_string(),
            target_id: target_id.to_string(),
            result: result.to_string(),
            details,
        };
        self.repo.record_audit(&log)
    }

    pub fn list_recent_audits(&self, limit: usize) -> LoomaResult<Vec<AuditLog>> {
        self.repo.list_recent_audits(limit)
    }

    // --- Vault Meta & Stats ---
    pub fn get_vault_info(&self) -> LoomaResult<VaultInfo> {
        self.repo.get_vault_info()
    }

    pub fn get_vault_stats(&self) -> LoomaResult<VaultStats> {
        self.repo.get_vault_stats()
    }

    // --- Assets ---
    pub fn list_assets(&self, limit: usize, offset: usize) -> LoomaResult<Vec<Asset>> {
        self.repo.list_assets(limit, offset)
    }

    pub fn get_asset(&self, id: &str) -> LoomaResult<Option<Asset>> {
        self.repo.get_asset_by_id(id)
    }

    pub fn get_asset_by_path(&self, path: &str) -> LoomaResult<Option<Asset>> {
        self.repo.get_asset_by_path(path)
    }

    pub fn list_assets_by_prefix(&self, prefix: &str) -> LoomaResult<Vec<Asset>> {
        self.repo.list_assets_by_prefix(prefix)
    }

    pub fn count_assets(&self) -> LoomaResult<u64> {
        self.repo.count_assets()
    }

    pub fn count_assets_with_filter(&self, filter: &AssetFilter) -> LoomaResult<u64> {
        self.repo.count_assets_with_filter(filter)
    }

    pub fn search_vault(&self, query: &str, category: Option<&str>, limit: usize) -> LoomaResult<VaultSearchResults> {
        self.repo.search_vault(query, category, limit)
    }

    pub fn count_entities(&self) -> LoomaResult<u64> {
        self.repo.count_entities()
    }

    pub fn upsert_asset(&self, actor: &str, asset: &Asset) -> LoomaResult<()> {
        self.repo.upsert_asset(asset)?;
        self.record_audit(
            actor,
            "asset.upsert",
            "asset",
            &asset.id,
            "success",
            json!({ "path": asset.path, "kind": format!("{:?}", asset.kind) }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::AssetCreated {
                id: asset.id.clone(),
                path: asset.path.clone(),
            },
        );
        Ok(())
    }

    pub fn query_assets(&self, filter: &AssetFilter) -> LoomaResult<Vec<Asset>> {
        self.repo.query_assets(filter)
    }

    pub fn delete_asset(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_asset(id)?;
        if deleted {
            self.record_audit(actor, "asset.delete", "asset", id, "success", json!({}))?;
            self.emit_event(actor, DomainEvent::AssetDeleted { id: id.to_string() });
        }
        Ok(deleted)
    }

    // --- Entities ---
    pub fn list_entities(&self, filter: &EntityFilter) -> LoomaResult<Vec<Entity>> {
        self.repo.list_entities(filter)
    }

    pub fn get_entity(&self, id: &str) -> LoomaResult<Option<Entity>> {
        self.repo.get_entity_by_id(id)
    }

    pub fn create_entity(&self, actor: &str, entity: &Entity) -> LoomaResult<()> {
        if entity.title.trim().is_empty() {
            return Err(LoomaError::Validation("Entity title cannot be empty".to_string()));
        }
        self.repo.create_entity(entity)?;
        self.record_audit(
            actor,
            "entity.create",
            "entity",
            &entity.id,
            "success",
            json!({ "title": entity.title, "type": entity.entity_type }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::EntityCreated {
                id: entity.id.clone(),
                title: entity.title.clone(),
            },
        );
        Ok(())
    }

    pub fn update_entity(&self, actor: &str, entity: &Entity) -> LoomaResult<()> {
        if entity.title.trim().is_empty() {
            return Err(LoomaError::Validation("Entity title cannot be empty".to_string()));
        }

        // Fetch existing entity to verify existence and check for Work domain protection
        let existing = self.repo.get_entity_by_id(&entity.id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Entity not found: {}", entity.id)))?;

        let is_work = existing.as_work_metadata().is_some()
            || existing.entity_type == "work"
            || existing.properties.get("domain").and_then(|v| v.as_str()) == Some("work");

        let mut final_entity = entity.clone();

        if is_work {
            if let Some(work_val) = entity.properties.get("work") {
                // Must be a valid JSON Object, not a scalar string or number
                if !work_val.is_object() {
                    return Err(LoomaError::Validation(
                        "Invalid properties.work: expected a JSON object representing WorkMetadata, found non-object scalar".to_string()
                    ));
                }
                // Must deserialize to WorkMetadata
                if let Err(e) = serde_json::from_value::<WorkMetadata>(work_val.clone()) {
                    return Err(LoomaError::Validation(format!(
                        "Invalid properties.work payload: {e}"
                    )));
                }
            } else {
                // Caller did not provide "work", e.g. generic entity editor modifying title/description/custom fields.
                // PRESERVE the existing WorkMetadata and work domain attributes!
                if let Some(existing_work) = existing.properties.get("work") {
                    if let Some(obj) = final_entity.properties.as_object_mut() {
                        obj.insert("work".to_string(), existing_work.clone());
                        if !obj.contains_key("domain") {
                            obj.insert("domain".to_string(), serde_json::json!("work"));
                        }
                        if !obj.contains_key("status") {
                            if let Some(st) = existing.properties.get("status") {
                                obj.insert("status".to_string(), st.clone());
                            }
                        }
                        if !obj.contains_key("work_type") {
                            if let Some(wt) = existing.properties.get("work_type") {
                                obj.insert("work_type".to_string(), wt.clone());
                            }
                        }
                    }
                }
            }
        }

        // CAS check: if caller passed an entity with an older updated_at than what is in DB
        if entity.updated_at < existing.updated_at {
            return Err(LoomaError::Validation(format!(
                "Stale update conflict for entity '{}': loaded at {}, but current DB version is {}",
                entity.id, entity.updated_at, existing.updated_at
            )));
        }

        final_entity.updated_at = Utc::now();

        let cas_ok = self.repo.update_entity_cas(&final_entity, &existing.updated_at)?;
        if !cas_ok {
            return Err(LoomaError::Validation(format!(
                "Concurrent update conflict: entity '{}' was modified concurrently by another transaction",
                final_entity.id
            )));
        }
        self.record_audit(
            actor,
            "entity.update",
            "entity",
            &final_entity.id,
            "success",
            json!({ "title": final_entity.title, "type": final_entity.entity_type }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::EntityUpdated {
                id: final_entity.id.clone(),
            },
        );
        Ok(())
    }

    pub fn delete_entity(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_entity(id)?;
        if deleted {
            self.record_audit(actor, "entity.delete", "entity", id, "success", json!({}))?;
            self.emit_event(actor, DomainEvent::EntityDeleted { id: id.to_string() });
        }
        Ok(deleted)
    }

    // --- Personal Records / Work Domain (Expansion Pack) ---
    pub fn create_work(
        &self,
        actor: &str,
        title: &str,
        work_type: WorkType,
        status: RecordStatus,
        original_title: Option<String>,
        description: Option<String>,
    ) -> LoomaResult<Entity> {
        let entity = Entity::new_work(title, work_type, status, original_title, description);
        self.create_entity(actor, &entity)?;
        Ok(entity)
    }

    pub fn update_work_status(
        &self,
        actor: &str,
        entity_id: &str,
        status: RecordStatus,
    ) -> LoomaResult<Entity> {
        let mut entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;
        
        let mut props = entity.properties.clone();
        if let Some(obj) = props.as_object_mut() {
            obj.insert("status".to_string(), json!(status.as_str()));
            if let Some(work_val) = obj.get_mut("work") {
                if let Some(work_obj) = work_val.as_object_mut() {
                    work_obj.insert("status".to_string(), json!(status));
                }
            }
        }
        entity.properties = props;
        entity.updated_at = Utc::now();
        self.update_entity(actor, &entity)?;
        Ok(entity)
    }

    pub fn update_work_progress(
        &self,
        actor: &str,
        entity_id: &str,
        position: f64,
        position_type: Option<ProgressPositionType>,
        total_positions: Option<f64>,
        unit: Option<String>,
    ) -> LoomaResult<Entity> {
        let mut entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;

        let mut props = entity.properties.clone();
        if let Some(obj) = props.as_object_mut() {
            let existing_status = entity.as_work_metadata().map(|m| m.status).unwrap_or_else(|| {
                entity.properties.get("status")
                    .and_then(|v| v.as_str())
                    .map(RecordStatus::parse)
                    .unwrap_or(RecordStatus::Planned)
            });

            let mut work_meta: WorkMetadata = if let Some(w) = obj.get("work") {
                serde_json::from_value(w.clone()).unwrap_or_else(|_| WorkMetadata {
                    work_type: WorkType::parse(&entity.entity_type),
                    status: existing_status,
                    ..Default::default()
                })
            } else {
                WorkMetadata {
                    work_type: WorkType::parse(&entity.entity_type),
                    status: existing_status,
                    ..Default::default()
                }
            };

            let p_type = position_type.unwrap_or_else(|| {
                work_meta.progress.as_ref().map(|p| p.position_type.clone()).unwrap_or_else(|| {
                    match work_meta.work_type {
                        WorkType::Anime | WorkType::TvSeries => ProgressPositionType::Episode,
                        WorkType::Manga => ProgressPositionType::Chapter,
                        WorkType::Book | WorkType::Novel => ProgressPositionType::Chapter,
                        WorkType::Movie | WorkType::Documentary => ProgressPositionType::Minute,
                        _ => ProgressPositionType::Custom("step".to_string()),
                    }
                })
            });

            let total = total_positions.or_else(|| work_meta.progress.as_ref().and_then(|p| p.total_positions));
            let unit_str = unit.or_else(|| work_meta.progress.as_ref().and_then(|p| p.unit.clone()));

            let progress = WorkProgress {
                position,
                position_type: p_type,
                total_positions: total,
                unit: unit_str,
                updated_at: Utc::now(),
            };

            work_meta.progress = Some(progress.clone());
            obj.insert("work".to_string(), json!(work_meta));
            obj.insert("progress".to_string(), json!(progress));
        }

        entity.properties = props;
        entity.updated_at = Utc::now();
        self.update_entity(actor, &entity)?;

        self.record_audit(
            actor,
            "work.progress_update",
            "entity",
            entity_id,
            "success",
            json!({ "position": position }),
        )?;

        self.emit_event(
            actor,
            DomainEvent::EntityUpdated { id: entity_id.to_string() },
        );

        Ok(entity)
    }

    pub fn update_work_aliases(
        &self,
        actor: &str,
        entity_id: &str,
        aliases: Vec<String>,
    ) -> LoomaResult<Entity> {
        let mut entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;

        entity.set_aliases(aliases.clone());
        self.update_entity(actor, &entity)?;

        self.record_audit(
            actor,
            "work.aliases_update",
            "entity",
            entity_id,
            "success",
            json!({ "aliases": aliases }),
        )?;

        self.emit_event(
            actor,
            DomainEvent::EntityUpdated { id: entity_id.to_string() },
        );

        Ok(entity)
    }

    pub fn set_primary_external_reference(
        &self,
        actor: &str,
        entity_id: &str,
        reference_id: &str,
    ) -> LoomaResult<Vec<ExternalReference>> {
        let res: LoomaResult<Vec<ExternalReference>> = (|| {
            // Pre-validation 1: Entity exists
            if self.get_entity(entity_id)?.is_none() {
                return Err(LoomaError::NotFound(format!("Entity not found: {entity_id}")));
            }

            // Pre-validation 2: Reference exists and belongs to entity
            let r = self.get_external_reference(reference_id)?
                .ok_or_else(|| LoomaError::NotFound(format!("External reference not found: {reference_id}")))?;
            if r.entity_id.as_deref() != Some(entity_id) {
                return Err(LoomaError::Validation(format!(
                    "External reference {reference_id} does not belong to entity {entity_id}"
                )));
            }

            // Execute atomic transaction in repository
            self.repo.set_primary_external_reference(entity_id, reference_id)?;

            self.list_external_references(Some(entity_id))
        })();

        match res {
            Ok(updated) => {
                self.record_audit(
                    actor,
                    "work.set_primary_external_reference",
                    "entity",
                    entity_id,
                    "success",
                    json!({ "primary_reference_id": reference_id }),
                )?;

                self.emit_event(
                    actor,
                    DomainEvent::EntityUpdated {
                        id: entity_id.to_string(),
                    },
                );

                Ok(updated)
            }
            Err(e) => {
                let _ = self.record_audit(
                    actor,
                    "work.set_primary_external_reference",
                    "entity",
                    entity_id,
                    "failure",
                    json!({
                        "target_reference_id": reference_id,
                        "error": e.to_string(),
                    }),
                );
                Err(e)
            }
        }
    }

    pub fn update_work_cover_asset(
        &self,
        actor: &str,
        entity_id: &str,
        cover_asset_id: Option<String>,
    ) -> LoomaResult<Entity> {
        let mut entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;

        entity.set_cover_asset_id(cover_asset_id.as_deref());
        self.update_entity(actor, &entity)?;

        self.record_audit(
            actor,
            "work.cover_update",
            "entity",
            entity_id,
            "success",
            json!({ "cover_asset_id": cover_asset_id }),
        )?;

        self.emit_event(
            actor,
            DomainEvent::EntityUpdated { id: entity_id.to_string() },
        );

        Ok(entity)
    }

    /// Cleans raw candidate or rip folder names for accurate Steam store search.
    pub fn clean_game_title_for_search(raw: &str) -> String {
        let mut s = String::new();
        let mut in_bracket = false;
        for c in raw.chars() {
            if c == '[' || c == '【' || c == '(' {
                in_bracket = true;
            } else if c == ']' || c == '】' || c == ')' {
                in_bracket = false;
            } else if !in_bracket {
                s.push(c);
            }
        }

        // Replace +, _, - with space first
        s = s.replace('+', " ")
             .replace('_', " ")
             .replace('-', " ");

        // Strip version tokens like v1.2, v0.0.9, v1.0 before dot replacement
        let pre_words = s.split_whitespace().collect::<Vec<_>>();
        let mut pre_kept = Vec::new();
        for word in pre_words {
            let lower = word.to_lowercase();
            // If token starts with 'v' or 'ver' followed by a digit (e.g. v1.2, v0.0.9, v2)
            if (lower.starts_with('v') || lower.starts_with("ver"))
                && lower.chars().skip_while(|c| c.is_alphabetic()).next().map_or(false, |c| c.is_ascii_digit())
            {
                continue;
            }
            pre_kept.push(word);
        }
        s = pre_kept.join(" ");

        // Now replace . with space for remaining words (e.g. Shapez.2 -> Shapez 2)
        s = s.replace('.', " ");

        // Case-insensitive phrase stripping for common edition prefixes/suffixes
        let lower_initial = s.to_lowercase();
        let phrases_to_remove = [
            "game of the yorha edition",
            "game of the year edition",
            "game of the year",
            "definitive edition",
            "legendary edition",
            "enhanced edition",
            "special edition",
            "digital deluxe",
            "deluxe edition",
            "gold edition",
        ];
        for phrase in phrases_to_remove {
            if let Some(idx) = lower_initial.find(phrase) {
                s.replace_range(idx..idx + phrase.len(), " ");
                break;
            }
        }

        let remove_keywords = [
            "3dmgame", "chs", "cht", "green", "repack", "goldberg", "build",
            "launcher", "edition", "yorha", "remastered", "test",
            "demo", "version", "v0", "v1", "v2", "v3", "v4", "v5", "v6", "v7", "v8", "v9",
            "测试版", "客户端", "整合包", "单机"
        ];

        let words: Vec<&str> = s.split_whitespace().collect();
        let mut kept_words = Vec::new();
        for word in words {
            let lower = word.to_lowercase();
            if remove_keywords.iter().any(|&kw| lower == kw || lower.starts_with(kw)) {
                continue;
            }
            kept_words.push(word);
        }

        // If the last word is a lone 0 leftover from version splitting (e.g. v1.0 -> v1 0)
        if let Some(&"0") = kept_words.last() {
            if kept_words.len() > 1 {
                kept_words.pop();
            }
        }

        let result = kept_words.join(" ").trim().to_string();
        if result.is_empty() {
            raw.trim().to_string()
        } else {
            result
        }
    }

    /// Percent encodes a string for HTTP query params without external dependencies.
    pub fn percent_encode(input: &str) -> String {
        let mut encoded = String::new();
        for b in input.bytes() {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
                encoded.push(b as char);
            } else if b == b' ' {
                encoded.push('+');
            } else {
                encoded.push_str(&format!("%{:02X}", b));
            }
        }
        encoded
    }

    pub fn set_work_cover_from_bytes(
        &self,
        actor: &str,
        work_id: &str,
        bytes: &[u8],
        user_selected: bool,
        provider: Option<&str>,
    ) -> LoomaResult<Asset> {
        let _work = self.get_entity(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity '{work_id}' not found")))?;

        if bytes.len() > 50 * 1024 * 1024 {
            return Err(LoomaError::Validation("Cover image exceeds 50MB safety limit".to_string()));
        }

        let cursor = std::io::Cursor::new(bytes);
        let reader = image::ImageReader::new(cursor)
            .with_guessed_format()
            .map_err(|e| LoomaError::Validation(format!("Unsupported image format: {e}")))?;

        let format = reader.format()
            .ok_or_else(|| LoomaError::Validation("Unknown image format".to_string()))?;

        let (width, height) = reader.into_dimensions()
            .map_err(|e| LoomaError::Validation(format!("Corrupted or unsupported image header: {e}")))?;

        if (width as u64) * (height as u64) > 64_000_000 {
            return Err(LoomaError::Validation("Image resolution exceeds 64 megapixels limit".to_string()));
        }

        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let hash = format!("{:x}", hasher.finalize());

        let (ext, mime_type) = match format {
            image::ImageFormat::Png => ("png", "image/png"),
            image::ImageFormat::Jpeg => ("jpg", "image/jpeg"),
            image::ImageFormat::WebP => ("webp", "image/webp"),
            image::ImageFormat::Gif => ("gif", "image/gif"),
            _ => ("bin", "application/octet-stream"),
        };

        let aspect_ratio = if (width as f64 / height as f64 - 1.0).abs() < 0.15 {
            "1:1"
        } else if height > width {
            "2:3"
        } else {
            "landscape"
        };

        let vault_info = self.get_vault_info()?;
        let covers_dir = if vault_info.vault_path.as_os_str() == ":memory:" {
            std::env::temp_dir().join("looma_test_media").join("covers")
        } else {
            vault_info.vault_path.join(".looma").join("media").join("covers")
        };
        std::fs::create_dir_all(&covers_dir)?;

        let file_name = format!("{hash}.{ext}");
        let dest_path = covers_dir.join(&file_name);
        if !dest_path.exists() {
            std::fs::write(&dest_path, bytes)?;
        }

        let rel_path = format!(".looma/media/covers/{file_name}");
        let asset_id = format!("cover_{}", &hash[..16]);
        let now = Utc::now();
        let asset = Asset {
            id: asset_id.clone(),
            kind: AssetKind::Image,
            source: AssetSource::Managed,
            path: Some(rel_path),
            size: Some(bytes.len() as u64),
            hash: Some(hash.clone()),
            mime_type: Some(mime_type.to_string()),
            metadata: json!({
                "role": "work_cover",
                "user_selected": user_selected,
                "provider": provider.unwrap_or("unknown"),
                "aspect_ratio": aspect_ratio,
                "width": width,
                "height": height,
                "content_sha256": hash,
            }),
            status: AssetStatus::Active,
            created_at: now,
            modified_at: now,
            indexed_at: now,
        };
        self.upsert_asset(actor, &asset)?;
        self.update_work_cover_asset(actor, work_id, Some(asset_id))?;

        Ok(asset)
    }

    pub fn set_work_cover_from_file(
        &self,
        actor: &str,
        work_id: &str,
        file_path: &Path,
        user_selected: bool,
    ) -> LoomaResult<Asset> {
        if !file_path.exists() {
            return Err(LoomaError::NotFound(format!("File does not exist: {}", file_path.display())));
        }
        let file_meta = file_path.metadata()?;
        if file_meta.len() > 50 * 1024 * 1024 {
            return Err(LoomaError::Validation("Cover image exceeds 50MB safety limit".to_string()));
        }
        let bytes = std::fs::read(file_path)?;
        self.set_work_cover_from_bytes(actor, work_id, &bytes, user_selected, Some("local_file"))
    }

    /// Fast non-blocking health check for local or remote OpenAI-compatible AI reverse proxy.
    pub fn check_ai_service_status(
        &self,
        endpoint: Option<&str>,
        api_key: Option<&str>,
    ) -> AiServiceStatus {
        let raw_ep = endpoint.unwrap_or("http://127.0.0.1:8081/v1").trim_end_matches('/');
        let ep = if raw_ep.contains("localhost") {
            raw_ep.replace("localhost", "127.0.0.1")
        } else {
            raw_ep.to_string()
        };
        let key = api_key.unwrap_or("sk-gemini");
        let model = "gemini-flash-lite";

        let loopback_probe = crate::http::is_loopback_port_open(&ep, 250);
        if loopback_probe == Some(false) {
            return AiServiceStatus {
                online: false,
                endpoint: ep,
                model: model.to_string(),
                latency_ms: None,
                message: Some("Local AI port unreachable (fast TCP probe)".to_string()),
            };
        }

        let agent = if loopback_probe.is_some() {
            crate::http::direct_agent(3)
        } else {
            crate::http::external_agent(3)
        };

        let start = std::time::Instant::now();
        let models_url = format!("{ep}/models");

        match agent
            .get(&models_url)
            .set("Authorization", &format!("Bearer {key}"))
            .call()
        {
            Ok(resp) => {
                if resp.status() == 200 {
                    let latency = start.elapsed().as_millis() as u64;
                    AiServiceStatus {
                        online: true,
                        endpoint: ep,
                        model: model.to_string(),
                        latency_ms: Some(latency),
                        message: Some("Local AI reverse proxy connected".to_string()),
                    }
                } else {
                    AiServiceStatus {
                        online: false,
                        endpoint: ep,
                        model: model.to_string(),
                        latency_ms: None,
                        message: Some(format!("HTTP error {}", resp.status())),
                    }
                }
            }
            Err(e) => AiServiceStatus {
                online: false,
                endpoint: ep,
                model: model.to_string(),
                latency_ms: None,
                message: Some(format!("Unreachable: {e}")),
            },
        }
    }

    /// Analyzes an unnormalized or messy game folder name/title using local or remote LLM.
    pub fn analyze_game_with_ai(
        &self,
        raw_title: &str,
        endpoint: Option<&str>,
        api_key: Option<&str>,
        model: Option<&str>,
    ) -> LoomaResult<AiGameAnalysis> {
        let raw_ep = endpoint.unwrap_or("http://127.0.0.1:8081/v1").trim_end_matches('/');
        let ep = if raw_ep.contains("localhost") {
            raw_ep.replace("localhost", "127.0.0.1")
        } else {
            raw_ep.to_string()
        };
        let key = api_key.unwrap_or("sk-gemini");
        let chosen_model = model.unwrap_or("gemini-flash-lite");

        let prompt = format!(
            "You are a video game catalog expert. Analyze the following messy game title or directory name from a user's library:\n\
            \"{raw_title}\"\n\n\
            Identify the exact commercial game. Deduce its official primary title (in Chinese if popular, else English), English title, Steam AppID (if available on Steam), and Nintendo Switch Title ID (16-char hex like 01007EF00011E000, if on Switch).\n\
            Respond ONLY with a valid JSON object matching this schema:\n\
            {{\n\
              \"canonical_title\": \"official title\",\n\
              \"english_title\": \"English title or null\",\n\
              \"steam_appid\": \"Steam AppID numeric string or null\",\n\
              \"switch_title_id\": \"16-char hex Title ID or null\"\n\
            }}\n\
            Do not include any code block markdown like ```json, only the raw JSON."
        );

        let body = json!({
            "model": chosen_model,
            "messages": [
                {
                    "role": "user",
                    "content": prompt,
                }
            ],
            "temperature": 0.2
        });

        let agent = if crate::http::is_loopback_port_open(&ep, 250).is_some() {
            crate::http::direct_agent(18)
        } else {
            crate::http::external_agent(18)
        };
        let chat_url = format!("{ep}/chat/completions");
        let resp = agent
            .post(&chat_url)
            .set("Authorization", &format!("Bearer {key}"))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
            .map_err(|e| LoomaError::Validation(format!("AI service request failed: {e}")))?;

        if resp.status() != 200 {
            return Err(LoomaError::Validation(format!("AI service returned HTTP {}", resp.status())));
        }

        let val: serde_json::Value = serde_json::from_reader(resp.into_reader())
            .map_err(|e| LoomaError::Validation(format!("Failed to parse AI JSON response: {e}")))?;

        let content = val.get("choices")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|cnt| cnt.as_str())
            .ok_or_else(|| LoomaError::Validation("Empty or invalid choices from AI".to_string()))?;

        let cleaned = content.trim();
        let cleaned = if cleaned.starts_with("```") {
            let without_start = cleaned.trim_start_matches('`');
            let without_lang = if without_start.starts_with("json") {
                &without_start[4..]
            } else {
                without_start
            };
            without_lang.trim_end_matches('`').trim()
        } else {
            cleaned
        };

        let analysis: AiGameAnalysis = serde_json::from_str(cleaned)
            .map_err(|e| LoomaError::Validation(format!("Failed to deserialize AI game analysis: {e}. Raw content: {cleaned}")))?;

        Ok(analysis)
    }

    pub fn normalize_for_similarity(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            let folded = match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32((c as u32) - 0xFEE0).unwrap_or(c),
                '\u{3000}' => ' ',
                _ => c,
            };
            for lc in folded.to_lowercase() {
                if lc.is_alphanumeric() {
                    out.push(lc);
                }
            }
        }
        out
    }

    fn normalized_words_for_similarity(s: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut cur = String::new();
        for c in s.chars() {
            let folded = match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32((c as u32) - 0xFEE0).unwrap_or(c),
                _ => c,
            };
            if folded.is_ascii_alphanumeric() {
                cur.push(folded.to_ascii_lowercase());
            } else {
                if cur.len() >= 2 {
                    tokens.push(cur.clone());
                }
                cur.clear();
            }
        }
        if cur.len() >= 2 {
            tokens.push(cur);
        }
        tokens
    }

    pub fn titles_reasonably_match(query: &str, candidates: &[&str]) -> bool {
        use std::collections::HashSet;

        let nq = Self::normalize_for_similarity(query);
        let q_chars: HashSet<char> = nq.chars().collect();
        let q_words: HashSet<String> = Self::normalized_words_for_similarity(query)
            .into_iter()
            .filter(|w| !matches!(w.as_str(), "the" | "and" | "of" | "ver" | "tc" | "fd" | "demo"))
            .collect();

        if nq.chars().count() < 2 {
            return false;
        }

        for cand in candidates {
            let nc = Self::normalize_for_similarity(cand);
            if nc.chars().count() < 2 {
                continue;
            }
            if nq == nc {
                return true;
            }
            if (nq.chars().count() >= 3 && nc.contains(&nq))
                || (nc.chars().count() >= 3 && nq.contains(&nc))
            {
                return true;
            }

            if !q_words.is_empty() {
                let c_words: HashSet<String> = Self::normalized_words_for_similarity(cand)
                    .into_iter()
                    .filter(|w| !matches!(w.as_str(), "the" | "and" | "of" | "ver" | "tc" | "fd" | "demo"))
                    .collect();
                if !c_words.is_empty() {
                    let word_overlap = q_words.intersection(&c_words).count();
                    let min_words = q_words.len().min(c_words.len());
                    if word_overlap >= 2 && (word_overlap as f64 / min_words as f64) >= 0.55 {
                        return true;
                    }
                }
            }

            let c_chars: HashSet<char> = nc.chars().collect();
            let min_chars = q_chars.len().min(c_chars.len());
            if min_chars >= 4 {
                let overlap = q_chars.intersection(&c_chars).count();
                if (overlap as f64 / min_chars as f64) >= 0.6 {
                    return true;
                }
            }
        }
        false
    }

    fn strip_tilde_and_edition_suffix(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut in_tilde = false;
        for c in raw.chars() {
            if c == '~' || c == '～' {
                in_tilde = !in_tilde;
                out.push(' ');
            } else if !in_tilde {
                out.push(c);
            }
        }
        let mut cleaned = Self::clean_game_title_for_search(&out);
        for suffix in [
            "10th anniversary",
            "anniversary",
            "classic98",
            "classic",
        ] {
            let lower = cleaned.to_lowercase();
            if let Some(pos) = lower.find(suffix) {
                cleaned.replace_range(pos..pos + suffix.len(), " ");
            }
        }
        cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn build_cover_search_queries(work: &Entity) -> Vec<String> {
        let mut queries = Vec::new();
        let mut push_q = |raw: &str| {
            let cleaned = Self::clean_game_title_for_search(raw);
            if cleaned.chars().count() >= 2 && !queries.iter().any(|q: &String| q.eq_ignore_ascii_case(&cleaned)) {
                queries.push(cleaned);
            }
            let simpler = Self::strip_tilde_and_edition_suffix(raw);
            if simpler.chars().count() >= 2 && !queries.iter().any(|q: &String| q.eq_ignore_ascii_case(&simpler)) {
                queries.push(simpler);
            }
        };

        if let Some(meta) = work.as_work_metadata() {
            if let Some(ref orig) = meta.original_title {
                push_q(orig);
            }
            for al in &meta.aliases {
                push_q(al);
            }
        }
        push_q(&work.title);
        queries
    }

    fn fetch_steam_app_header_image(agent: &ureq::Agent, app_id: &str) -> Option<String> {
        let url = format!("https://store.steampowered.com/api/appdetails?appids={app_id}&l=schinese&filters=basic");
        let resp = agent.get(&url).set("User-Agent", "Mozilla/5.0").call().ok()?;
        if resp.status() != 200 {
            return None;
        }
        let val: serde_json::Value = serde_json::from_reader(resp.into_reader()).ok()?;
        let app_obj = val.get(app_id)?;
        if app_obj.get("success").and_then(|v| v.as_bool()) != Some(true) {
            return None;
        }
        app_obj
            .get("data")?
            .get("header_image")?
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn search_steam_store(agent: &ureq::Agent, query: &str) -> Vec<(u64, String, Option<String>)> {
        let encoded = Self::percent_encode(query);
        for cc_param in ["cc=CN&l=schinese", "cc=US"] {
            let search_url = format!("https://store.steampowered.com/api/storesearch/?term={encoded}&{cc_param}");
            if let Ok(resp) = agent.get(&search_url).call() {
                if resp.status() == 200 {
                    if let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                        if let Some(items) = val.get("items").and_then(|v| v.as_array()) {
                            let mut hits = Vec::new();
                            for item in items.iter().take(6) {
                                if let (Some(id), Some(name)) = (
                                    item.get("id").and_then(|v| v.as_u64()),
                                    item.get("name").and_then(|v| v.as_str()),
                                ) {
                                    let tiny = item
                                        .get("tiny_image")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string());
                                    hits.push((id, name.to_string(), tiny));
                                }
                            }
                            if !hits.is_empty() {
                                return hits;
                            }
                        }
                    }
                }
            }
        }
        Vec::new()
    }

    fn search_vndb_covers(agent: &ureq::Agent, query: &str) -> Vec<(String, String, String)> {
        let body = json!({
            "filters": ["search", "=", query],
            "fields": "id,title,alttitle,image.url",
            "results": 5
        });
        let Ok(resp) = agent
            .post("https://api.vndb.org/kana/vn")
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
        else {
            return Vec::new();
        };
        if resp.status() != 200 {
            return Vec::new();
        }
        let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        if let Some(arr) = val.get("results").and_then(|v| v.as_array()) {
            for item in arr {
                let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let alt = item.get("alttitle").and_then(|v| v.as_str()).unwrap_or("");
                let img = item.get("image").and_then(|i| i.get("url")).and_then(|v| v.as_str());
                if let Some(url) = img {
                    if !url.is_empty() {
                        hits.push((title.to_string(), alt.to_string(), url.to_string()));
                    }
                }
            }
        }
        hits
    }

    pub(crate) fn parse_hikarinagi_search_hits(val: &serde_json::Value) -> Vec<(String, String, String, String)> {
        let mut raw_items: Vec<&serde_json::Value> = Vec::new();
        if let Some(arr) = val.pointer("/list/items").and_then(|v| v.as_array()) {
            raw_items.extend(arr.iter());
        } else if let Some(groups) = val.pointer("/data/groups").and_then(|v| v.as_array()) {
            for grp in groups {
                if grp.get("type").and_then(|v| v.as_str()) == Some("manga") {
                    if let Some(arr) = grp.get("items").and_then(|v| v.as_array()) {
                        raw_items.extend(arr.iter());
                    }
                }
            }
        }

        let mut hits = Vec::new();
        for item in raw_items.into_iter().take(10) {
            if let Some(t) = item.get("type").and_then(|v| v.as_str()) {
                if t != "manga" {
                    continue;
                }
            }
            let id = match item.get("id") {
                Some(v) if v.is_u64() => v.as_u64().map(|n| n.to_string()),
                Some(v) if v.is_i64() => v.as_i64().filter(|&n| n > 0).map(|n| n.to_string()),
                Some(v) => v.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                None => None,
            };
            let Some(id_str) = id else { continue };
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let subtitle = item
                .get("subtitle")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let raw_src = item
                .pointer("/cover/src")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if raw_src.is_empty() {
                continue;
            }
            let cover_url = if raw_src.starts_with("http://") {
                raw_src.replacen("http://", "https://", 1)
            } else if raw_src.starts_with("https://") {
                raw_src.to_string()
            } else {
                format!(
                    "https://imagesp.yurari.moe/{}?w=600&q=86&f=jpeg",
                    raw_src.trim_start_matches('/')
                )
            };
            hits.push((id_str, title, subtitle, cover_url));
        }
        hits
    }

    fn search_hikarinagi_manga_covers(
        agent: &ureq::Agent,
        query: &str,
    ) -> Vec<(String, String, String, String)> {
        let encoded = Self::percent_encode(query);
        let typed_url = format!("https://www.hikarinagi.org/api/pages/search?q={encoded}&types=manga");
        if let Ok(resp) = agent
            .get(&typed_url)
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .call()
        {
            if resp.status() == 200 {
                if let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                    let hits = Self::parse_hikarinagi_search_hits(&val);
                    if !hits.is_empty() {
                        return hits;
                    }
                }
            }
        }

        let instant_url = format!("https://www.hikarinagi.org/api/v3/search/instant?q={encoded}");
        if let Ok(resp) = agent
            .get(&instant_url)
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .call()
        {
            if resp.status() == 200 {
                if let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                    return Self::parse_hikarinagi_search_hits(&val);
                }
            }
        }
        Vec::new()
    }

    pub(crate) fn parse_kuaikan_search_hits(val: &serde_json::Value) -> Vec<(String, String, String, String)> {
        let mut hits = Vec::new();
        if let Some(arr) = val.pointer("/data/hit").and_then(|v| v.as_array()) {
            for item in arr.iter().take(6) {
                let id = match item.get("id") {
                    Some(v) if v.is_u64() => v.as_u64().map(|n| n.to_string()),
                    Some(v) if v.is_i64() => v.as_i64().filter(|&n| n > 0).map(|n| n.to_string()),
                    Some(v) => v.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                    None => None,
                };
                let Some(id_str) = id else { continue };
                let title = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let img = item
                    .get("vertical_image_url")
                    .or_else(|| item.get("cover_image_url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if title.is_empty() || img.is_empty() {
                    continue;
                }
                let secure_url = if img.starts_with("http://") {
                    img.replacen("http://", "https://", 1)
                } else {
                    img.to_string()
                };
                let count_desc = item
                    .get("comics_count")
                    .and_then(|v| v.as_u64())
                    .map(|c| format!("共 {c} 话"))
                    .unwrap_or_default();
                hits.push((id_str, title, count_desc, secure_url));
            }
        }
        hits
    }

    fn search_kuaikan_manga_covers(
        agent: &ureq::Agent,
        query: &str,
    ) -> Vec<(String, String, String, String)> {
        let encoded = Self::percent_encode(query);
        let url = format!("https://www.kuaikanmanhua.com/v1/search/topic?q={encoded}&f=3&size=5");
        let Ok(resp) = agent
            .get(&url)
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .call()
        else {
            return Vec::new();
        };
        if resp.status() != 200 {
            return Vec::new();
        }
        let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) else {
            return Vec::new();
        };
        Self::parse_kuaikan_search_hits(&val)
    }

    fn extract_bangumi_items(items: &[serde_json::Value]) -> Vec<(String, String, String)> {
        let mut hits = Vec::new();
        for item in items.iter().take(6) {
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let name_cn = item.get("name_cn").and_then(|v| v.as_str()).unwrap_or("");
            let img_url = item
                .get("images")
                .and_then(|img| img.get("large").or_else(|| img.get("common")))
                .or_else(|| item.get("image"))
                .and_then(|v| v.as_str());
            if let Some(u) = img_url {
                if !u.is_empty() {
                    let secure_url = if u.starts_with("http://") {
                        u.replacen("http://", "https://", 1)
                    } else {
                        u.to_string()
                    };
                    if !hits.iter().any(|(_, _, url)| url == &secure_url) {
                        hits.push((name.to_string(), name_cn.to_string(), secure_url));
                    }
                }
            }
        }
        hits
    }

    fn search_bangumi_covers(agent: &ureq::Agent, query: &str, subject_type: u8) -> Vec<(String, String, String)> {
        // Prefer Bangumi v0 search endpoint (better Chinese/alias recall across Manga/Anime/Game)
        let v0_body = serde_json::json!({
            "keyword": query,
            "filter": { "type": [subject_type] }
        })
        .to_string();
        if let Ok(resp) = agent
            .post("https://api.bgm.tv/v0/search/subjects?limit=6")
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .set("Content-Type", "application/json")
            .send_string(&v0_body)
        {
            if resp.status() == 200 {
                if let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                    if let Some(list) = val.get("data").and_then(|v| v.as_array()) {
                        let hits = Self::extract_bangumi_items(list);
                        if !hits.is_empty() {
                            return hits;
                        }
                    }
                }
            }
        }

        let encoded = Self::percent_encode(query);
        let bgm_url = format!("https://api.bgm.tv/search/subject/{encoded}?type={subject_type}");
        let Ok(resp) = agent
            .get(&bgm_url)
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .call()
        else {
            return Vec::new();
        };
        if resp.status() != 200 {
            return Vec::new();
        }
        let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) else {
            return Vec::new();
        };
        if let Some(list) = val.get("list").and_then(|v| v.as_array()) {
            return Self::extract_bangumi_items(list);
        }
        Vec::new()
    }

    fn extract_largest_png_from_exe(exe_path: &Path) -> Option<Vec<u8>> {
        let meta = std::fs::metadata(exe_path).ok()?;
        // Avoid scanning huge multi-hundred-MB Shipping executables directly
        if meta.len() == 0 || meta.len() > 20 * 1024 * 1024 {
            return None;
        }
        let bytes = std::fs::read(exe_path).ok()?;
        const PNG_HDR: &[u8] = b"\x89PNG\r\n\x1a\n";
        const PNG_END: &[u8] = b"IEND\xaeB`\x82";
        // Stock Unreal Engine default black/white "U" icon — never use as a game's cover
        const STOCK_UE_ICON_SHA256: &str = "2399dfb472a6c753447b847fbb144235145ca6507a60941b5295389c6fc45639";

        let mut best: Option<(u32, Vec<u8>)> = None;
        let mut pos = 0usize;
        while let Some(rel_start) = bytes[pos..].windows(PNG_HDR.len()).position(|w| w == PNG_HDR) {
            let start = pos + rel_start;
            if let Some(rel_end) = bytes[start + PNG_HDR.len()..].windows(PNG_END.len()).position(|w| w == PNG_END) {
                let end = start + PNG_HDR.len() + rel_end + PNG_END.len();
                let slice = &bytes[start..end];
                if slice.len() >= 128 && slice.len() <= 4 * 1024 * 1024 {
                    use sha2::{Digest, Sha256};
                    let hash = format!("{:x}", Sha256::digest(slice));
                    if hash != STOCK_UE_ICON_SHA256 {
                        if let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(slice)).with_guessed_format() {
                            if let Ok((w, h)) = reader.into_dimensions() {
                                if w >= 64 && h >= 64 {
                                    let area = w.saturating_mul(h);
                                    if best.as_ref().map_or(true, |(best_area, _)| area > *best_area) {
                                        best = Some((area, slice.to_vec()));
                                    }
                                }
                            }
                        }
                    }
                }
                pos = end;
            } else {
                break;
            }
        }
        best.map(|(_, data)| data)
    }

    fn try_extract_local_exe_cover(
        &self,
        actor: &str,
        work: &Entity,
        save_lock: &std::sync::Mutex<()>,
    ) -> bool {
        let mut exe_candidates: Vec<std::path::PathBuf> = Vec::new();
        if let Some(TypeSpecificMetadata::Game(g)) = work.as_work_metadata().and_then(|m| m.type_metadata) {
            if let Some(ep) = g.executable_path {
                let p = std::path::PathBuf::from(ep);
                if p.is_file() {
                    exe_candidates.push(p);
                }
            }
        }
        if let Ok(Some(summary)) = self.get_work_summary(&work.id) {
            for asset in &summary.linked_assets {
                if asset.kind == AssetKind::Directory {
                    if let Some(ref raw_dir) = asset.path {
                        let root = std::path::PathBuf::from(raw_dir);
                        if root.is_dir() {
                            let mut queue = vec![(root, 0usize)];
                            while let Some((dir, depth)) = queue.pop() {
                                if let Ok(rd) = std::fs::read_dir(&dir) {
                                    for entry in rd.flatten() {
                                        let p = entry.path();
                                        if p.is_dir() && depth < 2 {
                                            queue.push((p, depth + 1));
                                        } else if p.is_file()
                                            && p.extension()
                                                .and_then(|e| e.to_str())
                                                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                                        {
                                            let lower = p
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("")
                                                .to_ascii_lowercase();
                                            if !lower.contains("unins")
                                                && !lower.contains("crash")
                                                && !lower.contains("redist")
                                                && !lower.contains("setup")
                                            {
                                                exe_candidates.push(p);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        for exe in exe_candidates {
            if let Some(png_bytes) = Self::extract_largest_png_from_exe(&exe) {
                let _guard = save_lock.lock().unwrap_or_else(|e| e.into_inner());
                if self
                    .set_work_cover_from_bytes(actor, &work.id, &png_bytes, false, Some("local_exe_icon"))
                    .is_ok()
                {
                    return true;
                }
            }
        }
        false
    }

    fn download_and_set_work_cover_with_agent(
        &self,
        agent: &ureq::Agent,
        actor: &str,
        work_id: &str,
        url: &str,
        user_selected: bool,
        save_lock: Option<&std::sync::Mutex<()>>,
    ) -> LoomaResult<Asset> {
        let resp = agent
            .get(url)
            .set("User-Agent", "Looma/0.6 (+https://github.com/kirigayakazima/Looma)")
            .call()
            .map_err(|e| LoomaError::Validation(format!("Failed to fetch cover from URL: {e}")))?;

        if resp.status() != 200 {
            return Err(LoomaError::Validation(format!("Cover image URL returned status {}", resp.status())));
        }

        use std::io::Read;
        let mut bytes = Vec::new();
        resp.into_reader()
            .take(50 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;

        if bytes.len() > 50 * 1024 * 1024 {
            return Err(LoomaError::Validation("Downloaded cover image exceeds 50MB safety limit".to_string()));
        }

        let provider = if url.contains("nlib.cc") {
            "nlib"
        } else if url.contains("steam") {
            "steam"
        } else if url.contains("yurari.moe") || url.contains("hikarinagi.org") {
            "hikarinagi"
        } else if url.contains("v3mh.com") || url.contains("kuaikanmanhua.com") {
            "kuaikan"
        } else if url.contains("acimg.cn") || url.contains("ac.qq.com") {
            "ac_qq"
        } else if url.contains("bgm.tv") {
            "bangumi"
        } else if url.contains("vndb.org") {
            "vndb"
        } else {
            "online"
        };

        let _guard = save_lock.map(|m| m.lock().unwrap_or_else(|e| e.into_inner()));
        self.set_work_cover_from_bytes(actor, work_id, &bytes, user_selected, Some(provider))
    }

    fn download_steam_cover_with_fallbacks_agent(
        &self,
        agent: &ureq::Agent,
        actor: &str,
        work_id: &str,
        app_id_str: &str,
        tiny_image: Option<&str>,
        save_lock: Option<&std::sync::Mutex<()>>,
    ) -> bool {
        let capsule_url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id_str}/library_600x900.jpg");
        if self
            .download_and_set_work_cover_with_agent(agent, actor, work_id, &capsule_url, false, save_lock)
            .is_ok()
        {
            return true;
        }
        let header_url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id_str}/header.jpg");
        if self
            .download_and_set_work_cover_with_agent(agent, actor, work_id, &header_url, false, save_lock)
            .is_ok()
        {
            return true;
        }
        let cdn_header = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id_str}/header.jpg");
        if self
            .download_and_set_work_cover_with_agent(agent, actor, work_id, &cdn_header, false, save_lock)
            .is_ok()
        {
            return true;
        }
        if let Some(hashed_header) = Self::fetch_steam_app_header_image(agent, app_id_str) {
            if self
                .download_and_set_work_cover_with_agent(agent, actor, work_id, &hashed_header, false, save_lock)
                .is_ok()
            {
                return true;
            }
        }
        if let Some(tiny) = tiny_image {
            if self
                .download_and_set_work_cover_with_agent(agent, actor, work_id, tiny, false, save_lock)
                .is_ok()
            {
                return true;
            }
        }
        false
    }

    pub fn download_and_set_work_cover(
        &self,
        actor: &str,
        work_id: &str,
        url: &str,
        user_selected: bool,
    ) -> LoomaResult<Asset> {
        let agent = crate::http::external_agent(10);
        self.download_and_set_work_cover_with_agent(&agent, actor, work_id, url, user_selected, None)
    }

    pub fn fetch_cover_candidates(
        &self,
        work_id: &str,
        search_term: Option<&str>,
    ) -> LoomaResult<Vec<CoverCandidate>> {
        let summary = self.get_work_summary(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work '{work_id}' not found")))?;
        let work = &summary.entity;
        let mut candidates = Vec::new();
        let agent = crate::http::external_agent(6);

        let explicit_term = search_term.map(|s| s.trim()).filter(|s| !s.is_empty());
        let work_type = work
            .as_work_metadata()
            .map(|m| m.work_type)
            .unwrap_or(WorkType::Game);

        // 1. Check if term is a 16-hex Nintendo Switch Title ID (`01...`) or Game work has Switch activities
        let mut tids = Vec::new();
        if let Some(t) = explicit_term {
            if t.len() == 16 && t.chars().all(|c| c.is_ascii_hexdigit()) {
                tids.push(t.to_uppercase());
            }
        }
        if matches!(work_type, WorkType::Game) {
            let activities = self.list_game_activities_for_work(work_id).unwrap_or_default();
            for act in &activities {
                if act.provider == "switch_nx" {
                    let upper = act.external_id.to_uppercase();
                    if upper.len() == 16 && upper.starts_with("01") && !tids.contains(&upper) {
                        tids.push(upper);
                    }
                }
            }
        }

        for tid in tids {
            let nlib_meta_url = format!("https://api.nlib.cc/nx/{tid}");
            let mut game_name = None;
            if let Ok(resp) = agent.get(&nlib_meta_url).call() {
                if resp.status() == 200 {
                    if let Ok(val) = serde_json::from_reader::<_, serde_json::Value>(resp.into_reader()) {
                        if let Some(n) = val.get("name").and_then(|v| v.as_str()) {
                            game_name = Some(n.to_string());
                        }
                    }
                }
            }
            let label_prefix = game_name.unwrap_or_else(|| work.title.clone());
            candidates.push(CoverCandidate {
                provider: "nlib".to_string(),
                title: format!("{label_prefix} (Switch 官方方形图标)"),
                image_url: format!("https://api.nlib.cc/nx/{tid}/icon"),
                aspect_ratio: "1:1".to_string(),
                description: Some(format!("512×512 高清图标 | Title ID: {tid}")),
            });
            candidates.push(CoverCandidate {
                provider: "nlib".to_string(),
                title: format!("{label_prefix} (Switch 官方横版横幅)"),
                image_url: format!("https://api.nlib.cc/nx/{tid}/banner/720p"),
                aspect_ratio: "landscape".to_string(),
                description: Some(format!("720p 横幅 | Title ID: {tid}")),
            });
        }

        // 2. Check Steam AppID from term, GameSpecificMeta, activities, or external references
        let mut appids = Vec::new();
        if let Some(t) = explicit_term {
            if t.chars().all(|c| c.is_ascii_digit()) && t.len() >= 3 && t.len() <= 9 {
                appids.push(t.to_string());
            }
        }
        if matches!(work_type, WorkType::Game) {
            if let Some(resolved_id) = self.resolve_work_steam_appid(work) {
                if !appids.contains(&resolved_id) {
                    appids.push(resolved_id);
                }
            }
            for r in &summary.external_references {
                if r.provider == "steam" || r.url.contains("store.steampowered.com/app/") {
                    if let Some(part) = r.url.split("/app/").nth(1) {
                        if let Some(id_str) = part.split('/').next() {
                            if id_str.chars().all(|c| c.is_ascii_digit()) && !appids.contains(&id_str.to_string()) {
                                appids.push(id_str.to_string());
                            }
                        }
                    }
                }
            }
        }

        for appid in appids {
            candidates.push(CoverCandidate {
                provider: "steam".to_string(),
                title: format!("{} (Steam 官方竖版海报)", work.title),
                image_url: format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900.jpg"),
                aspect_ratio: "2:3".to_string(),
                description: Some(format!("600×900 官方海报 | AppID: {appid}")),
            });
            let header_url = Self::fetch_steam_app_header_image(&agent, &appid)
                .unwrap_or_else(|| format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{appid}/header.jpg"));
            candidates.push(CoverCandidate {
                provider: "steam".to_string(),
                title: format!("{} (Steam 官方横幅)", work.title),
                image_url: header_url,
                aspect_ratio: "landscape".to_string(),
                description: Some(format!("Steam Header | AppID: {appid}")),
            });
        }

        // 3. Online keyword search across Steam (CN + US), Bangumi, and VNDB
        let query_text = explicit_term
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                Self::build_cover_search_queries(work)
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| Self::clean_game_title_for_search(&work.title))
            });

        if query_text.chars().count() >= 2 && !query_text.chars().all(|c| c.is_ascii_hexdigit()) {
            if matches!(work_type, WorkType::Manga) {
                for (id, title, subtitle, cover_url) in
                    Self::search_hikarinagi_manga_covers(&agent, &query_text)
                {
                    if !candidates.iter().any(|c| c.image_url == cover_url) {
                        let desc = if subtitle.is_empty() {
                            format!("Hikarinagi 漫画库 | ID: {id}")
                        } else {
                            format!("Hikarinagi 漫画库 | {subtitle} (ID: {id})")
                        };
                        candidates.push(CoverCandidate {
                            provider: "hikarinagi".to_string(),
                            title,
                            image_url: cover_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }

                for (id, title, count_desc, cover_url) in
                    Self::search_kuaikan_manga_covers(&agent, &query_text)
                {
                    if !candidates.iter().any(|c| c.image_url == cover_url) {
                        let desc = if count_desc.is_empty() {
                            format!("快看漫画库 | ID: {id}")
                        } else {
                            format!("快看漫画库 | {count_desc} (ID: {id})")
                        };
                        candidates.push(CoverCandidate {
                            provider: "kuaikan".to_string(),
                            title,
                            image_url: cover_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }

                for (orig_name, name_cn, secure_url) in
                    Self::search_bangumi_covers(&agent, &query_text, 1)
                {
                    if !candidates.iter().any(|c| c.image_url == secure_url) {
                        let display = if !name_cn.is_empty() { name_cn.clone() } else { orig_name.clone() };
                        let desc = if !orig_name.is_empty() && orig_name != display {
                            format!("Bangumi 漫画/书籍库 | 原名: {orig_name}")
                        } else {
                            "Bangumi 官方漫画/书籍库".to_string()
                        };
                        candidates.push(CoverCandidate {
                            provider: "bangumi".to_string(),
                            title: display,
                            image_url: secure_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }
            } else if matches!(work_type, WorkType::Book | WorkType::Novel) {
                for (orig_name, name_cn, secure_url) in
                    Self::search_bangumi_covers(&agent, &query_text, 1)
                {
                    if !candidates.iter().any(|c| c.image_url == secure_url) {
                        let display = if !name_cn.is_empty() { name_cn.clone() } else { orig_name.clone() };
                        let desc = if !orig_name.is_empty() && orig_name != display {
                            format!("Bangumi 书籍库 | 原名: {orig_name}")
                        } else {
                            "Bangumi 官方书籍库".to_string()
                        };
                        candidates.push(CoverCandidate {
                            provider: "bangumi".to_string(),
                            title: display,
                            image_url: secure_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }
            } else if matches!(work_type, WorkType::Anime) {
                for (orig_name, name_cn, secure_url) in
                    Self::search_bangumi_covers(&agent, &query_text, 2)
                {
                    if !candidates.iter().any(|c| c.image_url == secure_url) {
                        let display = if !name_cn.is_empty() { name_cn.clone() } else { orig_name.clone() };
                        let desc = if !orig_name.is_empty() && orig_name != display {
                            format!("Bangumi 动画库 | 原名: {orig_name}")
                        } else {
                            "Bangumi 官方动画库".to_string()
                        };
                        candidates.push(CoverCandidate {
                            provider: "bangumi".to_string(),
                            title: display,
                            image_url: secure_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }
            } else {
                for (id, name, tiny) in Self::search_steam_store(&agent, &query_text) {
                    let capsule_url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg");
                    if !candidates.iter().any(|c| c.image_url == capsule_url) {
                        candidates.push(CoverCandidate {
                            provider: "steam".to_string(),
                            title: name.clone(),
                            image_url: capsule_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(format!("Steam 600×900 海报 | AppID: {id}")),
                        });
                    }
                    if let Some(tiny_url) = tiny {
                        if !candidates.iter().any(|c| c.image_url == tiny_url) {
                            candidates.push(CoverCandidate {
                                provider: "steam".to_string(),
                                title: format!("{name} (横版封面)"),
                                image_url: tiny_url,
                                aspect_ratio: "landscape".to_string(),
                                description: Some(format!("Steam 商店海报 | AppID: {id}")),
                            });
                        }
                    }
                }

                for (orig_name, name_cn, secure_url) in
                    Self::search_bangumi_covers(&agent, &query_text, 4)
                {
                    if !candidates.iter().any(|c| c.image_url == secure_url) {
                        let display = if !name_cn.is_empty() { name_cn.clone() } else { orig_name.clone() };
                        let desc = if !orig_name.is_empty() && orig_name != display {
                            format!("Bangumi 官方库 | 原名: {orig_name}")
                        } else {
                            "Bangumi 官方全平台库".to_string()
                        };
                        candidates.push(CoverCandidate {
                            provider: "bangumi".to_string(),
                            title: display,
                            image_url: secure_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }

                for (title, alt_title, vndb_url) in Self::search_vndb_covers(&agent, &query_text) {
                    if !candidates.iter().any(|c| c.image_url == vndb_url) {
                        let display = if !alt_title.is_empty() { alt_title.clone() } else { title.clone() };
                        let desc = if !title.is_empty() && title != display {
                            format!("VNDB 视觉小说库 | {title}")
                        } else {
                            "VNDB 视觉小说库".to_string()
                        };
                        candidates.push(CoverCandidate {
                            provider: "vndb".to_string(),
                            title: display,
                            image_url: vndb_url,
                            aspect_ratio: "2:3".to_string(),
                            description: Some(desc),
                        });
                    }
                }
            }
        }

        // 4. AI-assisted fallback if no candidates found for Game works and AI service is online
        if candidates.is_empty() && matches!(work_type, WorkType::Game) {
            let ai_status = self.check_ai_service_status(None, None);
            if ai_status.online {
                if let Ok(analysis) = self.analyze_game_with_ai(&work.title, None, None, None) {
                    if let Some(appid) = &analysis.steam_appid {
                        let id_clean = appid.trim();
                        if id_clean.chars().all(|c| c.is_ascii_digit()) && !id_clean.is_empty() {
                            let capsule_url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id_clean}/library_600x900.jpg");
                            candidates.push(CoverCandidate {
                                provider: "steam".to_string(),
                                title: format!("{} (AI 识别: {})", analysis.canonical_title, work.title),
                                image_url: capsule_url,
                                aspect_ratio: "2:3".to_string(),
                                description: Some(format!("AI 识别 Steam AppID: {id_clean}")),
                            });
                        }
                    }

                    if let Some(tid) = &analysis.switch_title_id {
                        let upper = tid.trim().to_uppercase();
                        if upper.len() == 16 && upper.chars().all(|c| c.is_ascii_hexdigit()) {
                            candidates.push(CoverCandidate {
                                provider: "nlib".to_string(),
                                title: format!("{} (AI 识别 Switch 图标)", analysis.canonical_title),
                                image_url: format!("https://api.nlib.cc/nx/{upper}/icon"),
                                aspect_ratio: "1:1".to_string(),
                                description: Some(format!("AI 识别 Switch Title ID: {upper}")),
                            });
                        }
                    }

                    if !analysis.canonical_title.trim().is_empty() {
                        for (id, name, _tiny) in Self::search_steam_store(&agent, &analysis.canonical_title) {
                            let capsule_url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg");
                            if !candidates.iter().any(|c| c.image_url == capsule_url) {
                                candidates.push(CoverCandidate {
                                    provider: "steam".to_string(),
                                    title: format!("{} (AI 检索)", name),
                                    image_url: capsule_url,
                                    aspect_ratio: "2:3".to_string(),
                                    description: Some(format!("AI 匹配 Steam | AppID: {id}")),
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(candidates)
    }

    fn match_single_game_cover(
        &self,
        agent: &ureq::Agent,
        actor: &str,
        work: &Entity,
        ai_online: bool,
        save_lock: &std::sync::Mutex<()>,
    ) -> Option<String> {
        let activities = self.list_game_activities_for_work(&work.id).unwrap_or_default();

        // 1. Official Switch Title ID (`01...`; skip homebrew `024...`/`023...` TIDs on nlib)
        let switch_tid = activities.iter().find_map(|act| {
            if act.provider == "switch_nx" && act.external_id.len() == 16 {
                let upper = act.external_id.to_uppercase();
                if upper.starts_with("01") {
                    Some(upper)
                } else {
                    None
                }
            } else {
                None
            }
        });
        if let Some(tid) = switch_tid {
            let icon_url = format!("https://api.nlib.cc/nx/{tid}/icon");
            if self
                .download_and_set_work_cover_with_agent(agent, actor, &work.id, &icon_url, false, Some(save_lock))
                .is_ok()
            {
                return Some(work.title.clone());
            }
        }

        // 2. Known Steam AppID (`GameSpecificMeta.steam_appid`, `pc_save`/`pc_emu` activities, or Steam URL refs)
        let mut known_steam_appid = self.resolve_work_steam_appid(work);
        if known_steam_appid.is_none() {
            if let Ok(Some(summary)) = self.get_work_summary(&work.id) {
                known_steam_appid = summary.external_references.iter().find_map(|r| {
                    if r.provider == "steam" || r.url.contains("store.steampowered.com/app/") {
                        r.url
                            .split("/app/")
                            .nth(1)?
                            .split('/')
                            .next()
                            .filter(|id| id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty())
                            .map(|s| s.to_string())
                    } else {
                        None
                    }
                });
            }
        }
        if let Some(appid) = known_steam_appid {
            if self.download_steam_cover_with_fallbacks_agent(agent, actor, &work.id, &appid, None, Some(save_lock)) {
                return Some(work.title.clone());
            }
        }

        let queries = Self::build_cover_search_queries(work);

        // 3. Bilingual Steam Store search (`cc=CN&l=schinese`, fallback `cc=US`) with relevance guard
        for q in &queries {
            for (app_id, name, tiny) in Self::search_steam_store(agent, q) {
                if !Self::titles_reasonably_match(q, &[name.as_str()]) {
                    continue;
                }
                if self.download_steam_cover_with_fallbacks_agent(
                    agent,
                    actor,
                    &work.id,
                    &app_id.to_string(),
                    tiny.as_deref(),
                    Some(save_lock),
                ) {
                    return Some(work.title.clone());
                }
            }
        }

        // 4. VNDB Kana search (high-res covers for visual novels / Galgames, incl. 18+ entries)
        for q in &queries {
            for (v_title, v_alt, v_url) in Self::search_vndb_covers(agent, q) {
                if !Self::titles_reasonably_match(q, &[v_title.as_str(), v_alt.as_str()]) {
                    continue;
                }
                if self
                    .download_and_set_work_cover_with_agent(agent, actor, &work.id, &v_url, false, Some(save_lock))
                    .is_ok()
                {
                    return Some(format!("{} (VNDB)", work.title));
                }
            }
        }

        // 5. Bangumi official game search with strict relevance check
        for q in &queries {
            for (b_name, b_cn, b_url) in Self::search_bangumi_covers(agent, q, 4) {
                if !Self::titles_reasonably_match(q, &[b_name.as_str(), b_cn.as_str()]) {
                    continue;
                }
                if self
                    .download_and_set_work_cover_with_agent(agent, actor, &work.id, &b_url, false, Some(save_lock))
                    .is_ok()
                {
                    return Some(format!("{} (Bangumi)", work.title));
                }
            }
        }

        // 6. Optional AI fallback (status checked ONCE per batch, never per game)
        if ai_online {
            if let Ok(analysis) = self.analyze_game_with_ai(&work.title, None, None, None) {
                if let Some(appid) = &analysis.steam_appid {
                    let id_clean = appid.trim();
                    if id_clean.chars().all(|c| c.is_ascii_digit()) && !id_clean.is_empty() {
                        if self.download_steam_cover_with_fallbacks_agent(agent, actor, &work.id, id_clean, None, Some(save_lock)) {
                            return Some(format!("{} (AI -> {})", work.title, analysis.canonical_title));
                        }
                    }
                }
                if let Some(tid) = &analysis.switch_title_id {
                    let upper = tid.trim().to_uppercase();
                    if upper.len() == 16 && upper.chars().all(|c| c.is_ascii_hexdigit()) {
                        let icon_url = format!("https://api.nlib.cc/nx/{upper}/icon");
                        if self
                            .download_and_set_work_cover_with_agent(agent, actor, &work.id, &icon_url, false, Some(save_lock))
                            .is_ok()
                        {
                            return Some(format!("{} (AI Switch -> {})", work.title, analysis.canonical_title));
                        }
                    }
                }
                let mut ai_terms = Vec::new();
                if !analysis.canonical_title.trim().is_empty() {
                    ai_terms.push(analysis.canonical_title.trim().to_string());
                }
                if let Some(en) = &analysis.english_title {
                    if !en.trim().is_empty() && !ai_terms.iter().any(|t| t == en.trim()) {
                        ai_terms.push(en.trim().to_string());
                    }
                }
                for term in &ai_terms {
                    for (app_id, _name, tiny) in Self::search_steam_store(agent, term) {
                        if self.download_steam_cover_with_fallbacks_agent(
                            agent,
                            actor,
                            &work.id,
                            &app_id.to_string(),
                            tiny.as_deref(),
                            Some(save_lock),
                        ) {
                            return Some(format!("{} (AI -> {})", work.title, analysis.canonical_title));
                        }
                    }
                    for (_v_title, _v_alt, v_url) in Self::search_vndb_covers(agent, term) {
                        if self
                            .download_and_set_work_cover_with_agent(agent, actor, &work.id, &v_url, false, Some(save_lock))
                            .is_ok()
                        {
                            return Some(format!("{} (VNDB -> {})", work.title, analysis.canonical_title));
                        }
                    }
                    for (_b_name, _b_cn, b_url) in Self::search_bangumi_covers(agent, term, 4) {
                        if self
                            .download_and_set_work_cover_with_agent(agent, actor, &work.id, &b_url, false, Some(save_lock))
                            .is_ok()
                        {
                            return Some(format!("{} (Bangumi -> {})", work.title, analysis.canonical_title));
                        }
                    }
                }
            }
        }

        // 7. Local `.exe` high-resolution PNG icon fallback for unpackaged indie demos
        if self.try_extract_local_exe_cover(actor, work, save_lock) {
            return Some(format!("{} (本地图标)", work.title));
        }

        None
    }

    pub fn batch_auto_match_game_covers(
        &self,
        actor: &str,
    ) -> LoomaResult<AutoMatchResult> {
        self.batch_auto_match_game_covers_with_progress(actor, |_| {})
    }

    pub fn batch_auto_match_game_covers_with_progress<F>(
        &self,
        actor: &str,
        on_progress: F,
    ) -> LoomaResult<AutoMatchResult>
    where
        F: Fn(AutoMatchProgress) + Send + Sync,
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Mutex;

        let all_works = self.list_works(Some("game"), None)?;
        let mut skipped_count = 0usize;
        let mut missing = Vec::new();
        for work in all_works {
            let has_cover = work
                .as_work_metadata()
                .map_or(false, |m| m.cover_asset_id.is_some());
            if has_cover {
                skipped_count += 1;
            } else {
                missing.push(work);
            }
        }

        let total = missing.len();
        if total == 0 {
            return Ok(AutoMatchResult {
                matched_count: 0,
                skipped_count,
                failed_count: 0,
                matched_titles: Vec::new(),
            });
        }

        // Probe local AI proxy ONCE upfront (250ms TCP check) rather than repeating per game
        let ai_online = self.check_ai_service_status(None, None).online;
        let next_idx = AtomicUsize::new(0);
        let save_lock = Mutex::new(());
        let state_lock = Mutex::new((0usize, 0usize, 0usize, Vec::<String>::new()));

        let worker_count = total.min(4);
        std::thread::scope(|s| {
            for _ in 0..worker_count {
                s.spawn(|| {
                    let agent = crate::http::external_agent(6);
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::SeqCst);
                        if idx >= total {
                            break;
                        }
                        let work = &missing[idx];
                        let matched_opt = self.match_single_game_cover(
                            &agent,
                            actor,
                            work,
                            ai_online,
                            &save_lock,
                        );

                        let progress = {
                            let mut st = state_lock.lock().unwrap();
                            st.0 += 1;
                            if let Some(title) = matched_opt {
                                st.1 += 1;
                                st.3.push(title);
                            } else {
                                st.2 += 1;
                            }
                            AutoMatchProgress {
                                current: st.0,
                                total,
                                work_id: work.id.clone(),
                                title: work.title.clone(),
                                matched_count: st.1,
                                failed_count: st.2,
                                skipped_count,
                            }
                        };
                        on_progress(progress);
                    }
                });
            }
        });

        let (_, matched_count, failed_count, matched_titles) = state_lock.into_inner().unwrap();
        Ok(AutoMatchResult {
            matched_count,
            skipped_count,
            failed_count,
            matched_titles,
        })
    }

    pub fn remove_work_cover(
        &self,
        actor: &str,
        work_id: &str,
    ) -> LoomaResult<()> {
        self.update_work_cover_asset(actor, work_id, None)?;
        Ok(())
    }

    pub fn list_works(
        &self,
        work_type: Option<&str>,
        status: Option<&str>,
    ) -> LoomaResult<Vec<Entity>> {
        let all_entities = self.list_entities(&EntityFilter::default())?;
        let filtered = all_entities
            .into_iter()
            .filter(|e| {
                let meta = e.as_work_metadata();
                if meta.is_none() && e.entity_type != "work" && e.properties.get("domain").and_then(|v| v.as_str()) != Some("work") {
                    if WorkType::parse(&e.entity_type) == WorkType::Other && e.entity_type != "other" {
                        return false;
                    }
                }

                if let Some(wt) = work_type {
                    let parsed = WorkType::parse(wt);
                    let e_type = meta.as_ref().map(|m| m.work_type).unwrap_or_else(|| WorkType::parse(&e.entity_type));
                    if e_type != parsed && e.entity_type != wt {
                        return false;
                    }
                }

                if let Some(st) = status {
                    let parsed_st = RecordStatus::parse(st);
                    let e_st = meta.as_ref().map(|m| m.status).unwrap_or_else(|| {
                        e.properties.get("status")
                            .and_then(|v| v.as_str())
                            .map(RecordStatus::parse)
                            .unwrap_or(RecordStatus::Unknown)
                    });
                    if e_st != parsed_st {
                        return false;
                    }
                }

                true
            })
            .collect();
        Ok(filtered)
    }

    /// Search works with broad SQLite filtering followed by strict Rust semantic verification (title, description, original_title, aliases)
    pub fn search_works(
        &self,
        work_type: Option<&str>,
        status: Option<&str>,
        query: Option<&str>,
    ) -> LoomaResult<Vec<Entity>> {
        let mut filter = EntityFilter::default();
        if let Some(q) = query {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                filter.search_query = Some(trimmed.to_string());
            }
        }
        let candidates = self.list_entities(&filter)?;
        let filtered = candidates
            .into_iter()
            .filter(|e| {
                let meta = e.as_work_metadata();
                if meta.is_none() && e.entity_type != "work" && e.properties.get("domain").and_then(|v| v.as_str()) != Some("work") {
                    if WorkType::parse(&e.entity_type) == WorkType::Other && e.entity_type != "other" {
                        return false;
                    }
                }

                if let Some(wt) = work_type {
                    let parsed = WorkType::parse(wt);
                    let e_type = meta.as_ref().map(|m| m.work_type).unwrap_or_else(|| WorkType::parse(&e.entity_type));
                    if e_type != parsed && e.entity_type != wt {
                        return false;
                    }
                }

                if let Some(st) = status {
                    let parsed_st = RecordStatus::parse(st);
                    let e_st = meta.as_ref().map(|m| m.status).unwrap_or_else(|| {
                        e.properties.get("status")
                            .and_then(|v| v.as_str())
                            .map(RecordStatus::parse)
                            .unwrap_or(RecordStatus::Unknown)
                    });
                    if e_st != parsed_st {
                        return false;
                    }
                }

                if let Some(q) = query {
                    if !e.matches_query(q) {
                        return false;
                    }
                }

                true
            })
            .collect();
        Ok(filtered)
    }

    pub fn get_work_summary(&self, entity_id: &str) -> LoomaResult<Option<WorkSummary>> {
        let entity = match self.get_entity(entity_id)? {
            Some(e) => e,
            None => return Ok(None),
        };

        let work_metadata = entity.as_work_metadata();
        let relations = self.list_relations_for_item(entity_id)?;
        let external_references = self.list_external_references(Some(entity_id))?;

        let mut linked_assets = Vec::new();
        let mut linked_memories = Vec::new();

        for r in &relations {
            let other_id = if r.source_id == entity_id {
                &r.target_id
            } else {
                &r.source_id
            };
            let other_type = if r.source_id == entity_id {
                &r.target_type
            } else {
                &r.source_type
            };

            if other_type == "asset" {
                if let Ok(Some(mut asset)) = self.get_asset(other_id) {
                    if let Some(ref p) = asset.path {
                        let exists = Path::new(p).exists();
                        if !exists && asset.status == AssetStatus::Active {
                            asset.status = AssetStatus::Missing;
                            let _ = self.repo.upsert_asset(&asset);
                        } else if exists && asset.status == AssetStatus::Missing {
                            asset.status = AssetStatus::Active;
                            let _ = self.repo.upsert_asset(&asset);
                        }
                    }
                    linked_assets.push(asset);
                }
            } else if other_type == "memory" {
                if let Ok(Some(memory)) = self.get_memory(other_id) {
                    linked_memories.push(memory);
                }
            }
        }

        let mut linked_collections = Vec::new();
        if let Ok(collections) = self.list_collections() {
            for col in collections {
                if let Ok(items) = self.list_collection_items(&col.id) {
                    if items.iter().any(|item| item.item_id == entity_id) {
                        linked_collections.push(col);
                    }
                }
            }
        }

        let experiences = self.list_experiences_for_work(entity_id).unwrap_or_default();

        Ok(Some(WorkSummary {
            entity,
            work_metadata,
            relations,
            linked_assets,
            linked_memories,
            linked_collections,
            external_references,
            experiences,
        }))
    }

    pub fn link_work_asset(
        &self,
        actor: &str,
        work_id: &str,
        asset_id: &str,
        relation_type: Option<&str>,
    ) -> LoomaResult<Relation> {
        // Enforce Data Integrity Invariant: target asset and source work must exist
        if self.get_asset(asset_id)?.is_none() {
            return Err(LoomaError::NotFound(format!(
                "Cannot link nonexistent asset: {asset_id}"
            )));
        }
        if self.get_entity(work_id)?.is_none() {
            return Err(LoomaError::NotFound(format!(
                "Cannot link nonexistent work entity: {work_id}"
            )));
        }

        let r_type = relation_type.unwrap_or(relation_types::ATTACHES);
        let existing = self.list_relations_for_item(work_id)?;
        if let Some(r) = existing.into_iter().find(|r| {
            r.relation_type == r_type && (
                (r.source_id == work_id && r.target_id == asset_id) ||
                (r.source_id == asset_id && r.target_id == work_id)
            )
        }) {
            return Ok(r);
        }

        let rel = Relation {
            id: format!("rel_{}", &Uuid::new_v4().to_string()[..8]),
            source_id: work_id.to_string(),
            source_type: "entity".to_string(),
            relation_type: r_type.to_string(),
            target_id: asset_id.to_string(),
            target_type: "asset".to_string(),
            metadata: json!({ "domain": "personal_records" }),
            created_at: Utc::now(),
        };
        self.create_relation(actor, &rel)?;
        Ok(rel)
    }

    pub fn ensure_directory_asset(
        &self,
        actor: &str,
        raw_path: &str,
    ) -> LoomaResult<Asset> {
        let norm_path = normalize_directory_path(raw_path);
        if norm_path.is_empty() {
            return Err(LoomaError::Validation("Directory path cannot be empty".to_string()));
        }

        // Case A: Asset already exists in database
        if let Some(existing) = self.get_asset_by_path(&norm_path)? {
            return Ok(existing);
        }

        // Case C: Path does not exist on disk or is not a directory
        let p = Path::new(&norm_path);
        if !p.exists() {
            return Err(LoomaError::Validation(format!(
                "Directory path does not exist: {norm_path}"
            )));
        }
        if !p.is_dir() {
            return Err(LoomaError::Validation(format!(
                "Path is not a directory: {norm_path}"
            )));
        }

        // Case B: Create new Directory Asset
        let dir_name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| norm_path.clone());

        let drive = if norm_path.len() >= 2 && &norm_path[1..2] == ":" {
            norm_path[0..2].to_uppercase()
        } else {
            "Local".to_string()
        };

        let now = Utc::now();
        let new_asset = Asset {
            id: Uuid::new_v4().to_string(),
            kind: AssetKind::Directory,
            source: AssetSource::Local,
            path: Some(norm_path.clone()),
            size: None,
            hash: None,
            mime_type: Some("inode/directory".to_string()),
            metadata: json!({
                "directory_name": dir_name,
                "drive": drive,
            }),
            status: AssetStatus::Active,
            created_at: now,
            modified_at: now,
            indexed_at: now,
        };

        self.upsert_asset(actor, &new_asset)?;
        Ok(new_asset)
    }

    /// Lists all directory assets attached to a Work entity via strict Work -> Directory Asset 'attaches' relations.
    pub fn list_work_directory_attachments(
        &self,
        work_id: &str,
    ) -> LoomaResult<Vec<(Asset, Relation)>> {
        let entity = self.get_entity(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity '{work_id}' not found")))?;

        if entity.as_work_metadata().is_none() && entity.entity_type != "work" {
            return Err(LoomaError::Validation(format!(
                "Entity '{work_id}' is of type '{}', expected a work entity",
                entity.entity_type
            )));
        }

        let relations = self.list_relations_for_source(work_id)?;
        let mut results = Vec::new();

        for rel in relations {
            if rel.relation_type == relation_types::ATTACHES && rel.target_type == "asset" {
                if let Some(asset) = self.get_asset(&rel.target_id)? {
                    if asset.kind == AssetKind::Directory {
                        results.push((asset, rel));
                    }
                }
            }
        }

        Ok(results)
    }

    /// Read-only validation of all invariants and integrity rules for a given Work entity.
    pub fn validate_work_integrity(&self, work_id: &str) -> LoomaResult<IntegrityReport> {
        let mut violations = Vec::new();

        // 1. Work Entity existence and type check
        let entity = match self.get_entity(work_id)? {
            Some(e) => e,
            None => {
                return Ok(IntegrityReport::with_violations(
                    vec![IntegrityViolation::with_context(
                        IntegrityViolationCode::WorkNotFound,
                        format!("Work entity '{work_id}' not found"),
                        Some(work_id.to_string()),
                        None,
                        None,
                    )],
                    0,
                    0,
                    0,
                ));
            }
        };

        if entity.as_work_metadata().is_none() && entity.entity_type != "work" {
            return Ok(IntegrityReport::with_violations(
                vec![IntegrityViolation::with_context(
                    IntegrityViolationCode::NotAWork,
                    format!("Entity '{work_id}' has entity_type '{}', expected a work entity", entity.entity_type),
                    Some(work_id.to_string()),
                    None,
                    None,
                )],
                0,
                0,
                0,
            ));
        }

        // 2. External References Primary Invariant (at most 1 primary)
        let ext_refs = self.list_external_references(Some(work_id))?;
        let primary_count = ext_refs.iter().filter(|r| r.is_primary()).count();
        if primary_count > 1 {
            violations.push(IntegrityViolation::with_context(
                IntegrityViolationCode::DuplicatePrimary,
                format!(
                    "Work '{work_id}' has {primary_count} primary external references, maximum allowed is 1"
                ),
                Some(work_id.to_string()),
                None,
                None,
            ));
        }

        // 3. Relations and Attachment Invariants
        let relations = self.list_relations_for_item(work_id)?;
        let mut seen_identities = std::collections::HashSet::new();
        let mut seen_attached_assets = std::collections::HashSet::new();
        let mut checked_assets = std::collections::HashSet::new();

        for r in &relations {
            // 3a. Self-relation check
            if r.source_id == r.target_id {
                violations.push(IntegrityViolation::with_context(
                    IntegrityViolationCode::SelfRelation,
                    format!(
                        "Relation '{}' has identical source and target endpoint: '{}'",
                        r.id, r.source_id
                    ),
                    Some(work_id.to_string()),
                    Some(r.id.clone()),
                    None,
                ));
            }

            // 3b. Missing endpoints check
            if !self.check_item_exists(&r.source_id, &r.source_type)? {
                violations.push(IntegrityViolation::with_context(
                    IntegrityViolationCode::MissingRelationEndpoint,
                    format!(
                        "Relation '{}' source {} '{}' does not exist",
                        r.id, r.source_type, r.source_id
                    ),
                    Some(work_id.to_string()),
                    Some(r.id.clone()),
                    None,
                ));
            }
            if !self.check_item_exists(&r.target_id, &r.target_type)? {
                violations.push(IntegrityViolation::with_context(
                    IntegrityViolationCode::MissingRelationEndpoint,
                    format!(
                        "Relation '{}' target {} '{}' does not exist",
                        r.id, r.target_type, r.target_id
                    ),
                    Some(work_id.to_string()),
                    Some(r.id.clone()),
                    None,
                ));
            }

            // 3c. Duplicate relation check (Logical Identity: source_id, relation_type, target_id)
            let identity = (r.source_id.clone(), r.relation_type.clone(), r.target_id.clone());
            if !seen_identities.insert(identity.clone()) {
                violations.push(IntegrityViolation::with_context(
                    IntegrityViolationCode::DuplicateRelation,
                    format!(
                        "Duplicate relation detected: source='{}', type='{}', target='{}'",
                        identity.0, identity.1, identity.2
                    ),
                    Some(work_id.to_string()),
                    Some(r.id.clone()),
                    None,
                ));
            }

            // 3d. Attachment checks
            if r.relation_type == relation_types::ATTACHES {
                if r.target_id == work_id {
                    // Reverse attachment detected!
                    violations.push(IntegrityViolation::with_context(
                        IntegrityViolationCode::InvalidAttachmentDirection,
                        format!(
                            "Reverse attachment detected: asset '{}' -> work '{}'",
                            r.source_id, r.target_id
                        ),
                        Some(work_id.to_string()),
                        Some(r.id.clone()),
                        None,
                    ));
                } else if r.source_id == work_id {
                    // Target must be directory asset
                    checked_assets.insert(r.target_id.clone());
                    if let Ok(Some(asset)) = self.get_asset(&r.target_id) {
                        if asset.kind != AssetKind::Directory {
                            violations.push(IntegrityViolation::with_context(
                                IntegrityViolationCode::InvalidAttachmentKind,
                                format!(
                                    "Attachment target asset '{}' is of kind '{:?}', expected Directory",
                                    asset.id, asset.kind
                                ),
                                Some(work_id.to_string()),
                                Some(r.id.clone()),
                                None,
                            ));
                        }
                    }
                    if !seen_attached_assets.insert(r.target_id.clone()) {
                        violations.push(IntegrityViolation::with_context(
                            IntegrityViolationCode::DuplicateRelation,
                            format!(
                                "Work '{work_id}' has duplicate attachment to directory asset '{}'",
                                r.target_id
                            ),
                            Some(work_id.to_string()),
                            Some(r.id.clone()),
                            None,
                        ));
                    }
                }
            }
        }

        Ok(IntegrityReport::with_violations(
            violations,
            relations.len(),
            ext_refs.len(),
            checked_assets.len(),
        ))
    }

    /// Deterministic, read-only preview of repair actions for an integrity violation on a Work entity.
    /// Does NOT perform any writes to the database.
    pub fn preview_work_integrity_repair(&self, work_id: &str) -> LoomaResult<IntegrityRepairPlan> {
        let report = self.validate_work_integrity(work_id)?;
        let mut operations = Vec::new();
        let mut actions = Vec::new();
        let mut has_unrepairable = false;

        if report.valid {
            let plan_id = IntegrityRepairPlan::compute_plan_id(work_id, &report.violations, &[]);
            let _ = self.record_audit(
                "system",
                "integrity_repair_preview",
                "work",
                work_id,
                "success",
                json!({
                    "action": "integrity_repair_preview",
                    "plan_id": plan_id,
                    "write": false,
                    "repairable": false,
                    "operations_count": 0
                }),
            );
            return Ok(IntegrityRepairPlan {
                work_id: work_id.to_string(),
                plan_id,
                generated_at: Utc::now(),
                violations: Vec::new(),
                operations: Vec::new(),
                repairable: false,
                safe: true,
                actions: Vec::new(),
            });
        }

        // 1. Deterministic Primary Resolution (Earliest created_at, then lexicographically smallest id)
        if report.violations.iter().any(|v| v.code == IntegrityViolationCode::DuplicatePrimary) {
            let refs = self.list_external_references(Some(work_id))?;
            let mut primary_refs: Vec<_> = refs.into_iter().filter(|r| r.is_primary()).collect();
            if primary_refs.len() > 1 {
                primary_refs.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
                let winner = &primary_refs[0];
                for demotee in &primary_refs[1..] {
                    operations.push(IntegrityRepairOperation::RemoveDuplicatePrimary {
                        reference_id: demotee.id.clone(),
                    });
                    actions.push(IntegrityRepairAction {
                        kind: RepairActionKind::DemoteDuplicatePrimary,
                        description: format!("Demote redundant primary flag on reference '{}' (retaining '{}')", demotee.id, winner.id),
                        target_id: demotee.id.clone(),
                        details: json!({
                            "retained_primary_id": winner.id,
                            "demoted_reference_id": demotee.id,
                        }),
                    });
                }
            }
        }

        // 2. Deterministic Duplicate Relation Resolution (Earliest created_at, then lexicographically smallest id)
        if report.violations.iter().any(|v| v.code == IntegrityViolationCode::DuplicateRelation) {
            let source_relations = self.list_relations_for_source(work_id)?;
            let mut grouped: std::collections::HashMap<(String, String, String), Vec<Relation>> = std::collections::HashMap::new();
            for r in source_relations {
                grouped.entry((r.source_id.clone(), r.relation_type.clone(), r.target_id.clone()))
                    .or_default()
                    .push(r);
            }

            for (_key, mut group) in grouped {
                if group.len() > 1 {
                    group.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
                    let winner = &group[0];
                    for loser in &group[1..] {
                        operations.push(IntegrityRepairOperation::RemoveDuplicateRelation {
                            relation_id: loser.id.clone(),
                        });
                        actions.push(IntegrityRepairAction {
                            kind: RepairActionKind::RemoveDuplicateRelation,
                            description: format!("Remove redundant duplicate relation '{}' (retaining '{}')", loser.id, winner.id),
                            target_id: loser.id.clone(),
                            details: json!({
                                "retained_relation_id": winner.id,
                                "removed_relation_id": loser.id,
                            }),
                        });
                    }
                }
            }
        }

        // 3. Inspect other violation codes
        for v in &report.violations {
            match v.code {
                IntegrityViolationCode::InvalidAttachmentDirection | IntegrityViolationCode::InvalidAttachmentKind => {
                    if let Some(ref rel_id) = v.relation_id {
                        if !operations.iter().any(|op| match op {
                            IntegrityRepairOperation::RemoveInvalidAttachment { relation_id } => relation_id == rel_id,
                            _ => false,
                        }) {
                            operations.push(IntegrityRepairOperation::RemoveInvalidAttachment {
                                relation_id: rel_id.clone(),
                            });
                            actions.push(IntegrityRepairAction {
                                kind: RepairActionKind::DetachInvalidAttachment,
                                description: format!("Detach invalid attachment relation '{}'", rel_id),
                                target_id: rel_id.clone(),
                                details: json!({ "violation_message": v.message }),
                            });
                        }
                    }
                }
                IntegrityViolationCode::SelfRelation => {
                    if let Some(ref rel_id) = v.relation_id {
                        if !operations.iter().any(|op| match op {
                            IntegrityRepairOperation::RemoveSelfRelation { relation_id } => relation_id == rel_id,
                            _ => false,
                        }) {
                            operations.push(IntegrityRepairOperation::RemoveSelfRelation {
                                relation_id: rel_id.clone(),
                            });
                            actions.push(IntegrityRepairAction {
                                kind: RepairActionKind::RemoveSelfRelation,
                                description: format!("Remove self-referencing relation '{}'", rel_id),
                                target_id: rel_id.clone(),
                                details: json!({ "violation_message": v.message }),
                            });
                        }
                    }
                }
                IntegrityViolationCode::MissingRelationEndpoint => {
                    has_unrepairable = true;
                    let rel_id = v.relation_id.clone().unwrap_or_default();
                    actions.push(IntegrityRepairAction {
                        kind: RepairActionKind::InspectMissingEndpoint,
                        description: format!("Inspect dangling relation endpoint for relation '{}'", rel_id),
                        target_id: rel_id,
                        details: json!({ "violation_message": v.message }),
                    });
                }
                IntegrityViolationCode::WorkNotFound | IntegrityViolationCode::NotAWork => {
                    has_unrepairable = true;
                    actions.push(IntegrityRepairAction {
                        kind: RepairActionKind::InspectMissingEntity,
                        description: format!("Entity '{}' missing or not a work entity", work_id),
                        target_id: work_id.to_string(),
                        details: json!({ "violation_message": v.message }),
                    });
                }
                IntegrityViolationCode::DuplicatePrimary | IntegrityViolationCode::DuplicateRelation => {
                    // Already processed with deterministic ordering above
                }
                _ => {
                    has_unrepairable = true;
                }
            }
        }

        // Section 6: If unrepairable violations exist, do not generate automatic repair operations
        if has_unrepairable {
            operations.clear();
        }

        let repairable = !has_unrepairable && !operations.is_empty();
        let safe = !has_unrepairable;

        let plan_id = IntegrityRepairPlan::compute_plan_id(work_id, &report.violations, &operations);

        let _ = self.record_audit(
            "system",
            "integrity_repair_preview",
            "work",
            work_id,
            "success",
            json!({
                "action": "integrity_repair_preview",
                "plan_id": plan_id,
                "write": false,
                "repairable": repairable,
                "operations_count": operations.len()
            }),
        );

        Ok(IntegrityRepairPlan {
            work_id: work_id.to_string(),
            plan_id,
            generated_at: Utc::now(),
            violations: report.violations,
            operations,
            repairable,
            safe,
            actions,
        })
    }

    /// Executes an authorized, transactional repair plan for a Work entity.
    ///
    /// Guardrails:
    /// - Revalidates current plan identity (stale plan protection)
    /// - Executes in a single SQLite transaction via LoomaDb
    /// - Full rollback if any operation fails
    /// - Revalidates integrity after transaction commit
    /// - Audits all outcomes (preview, success, conflict, failure)
    pub fn repair_work_integrity(
        &self,
        actor: &str,
        work_id: &str,
        plan_id: &str,
    ) -> LoomaResult<IntegrityReport> {
        // 1. Preview current repair plan
        let current_plan = self.preview_work_integrity_repair(work_id)?;

        // 2. Validate plan staleness
        if plan_id != current_plan.plan_id {
            let msg = format!(
                "Integrity repair plan is stale. Expected plan: {}, Current plan: {}",
                plan_id, current_plan.plan_id
            );
            let _ = self.record_audit(
                actor,
                "integrity_repair",
                "work",
                work_id,
                "failure",
                json!({
                    "action": "integrity_repair",
                    "reason": "stale_plan",
                    "expected_plan": plan_id,
                    "current_plan": current_plan.plan_id
                }),
            );
            return Err(LoomaError::Conflict(msg));
        }

        // 3. Reject if unrepairable
        if !current_plan.repairable {
            return Err(LoomaError::Validation(format!(
                "Integrity repair plan '{}' contains unrepairable violations",
                plan_id
            )));
        }

        // 4. If no operations needed (already clean)
        if current_plan.operations.is_empty() {
            return self.validate_work_integrity(work_id);
        }

        // 4. Single-transaction repair execution
        if let Err(e) = self.repo.repair_work_integrity(work_id, &current_plan) {
            let _ = self.record_audit(
                actor,
                "integrity_repair",
                "work",
                work_id,
                "failure",
                json!({
                    "action": "integrity_repair",
                    "reason": "transaction_rollback",
                    "error": e.to_string(),
                    "plan_id": plan_id
                }),
            );
            return Err(e);
        }

        // 5. Mandatory post-repair integrity validation
        let post_report = self.validate_work_integrity(work_id)?;
        if !post_report.valid {
            let _ = self.record_audit(
                actor,
                "integrity_repair",
                "work",
                work_id,
                "failure",
                json!({
                    "action": "integrity_repair",
                    "reason": "repair_completed_but_integrity_failed",
                    "plan_id": plan_id,
                    "violations": post_report.violations
                }),
            );
            return Err(LoomaError::Integrity(format!(
                "Work integrity repair completed but post-repair integrity check failed for '{}'",
                work_id
            )));
        }

        // 6. Record successful write audit
        self.record_audit(
            actor,
            "integrity_repair",
            "work",
            work_id,
            "success",
            json!({
                "action": "integrity_repair",
                "plan_id": plan_id,
                "applied_operations": current_plan.operations.len(),
                "write": true
            }),
        )?;

        self.emit_event(
            actor,
            DomainEvent::EntityUpdated {
                id: work_id.to_string(),
            },
        );

        Ok(post_report)
    }

    pub fn link_work_directory(
        &self,
        actor: &str,
        work_id: &str,
        dir_path: &str,
    ) -> LoomaResult<(Asset, Relation)> {
        let asset = self.ensure_directory_asset(actor, dir_path)?;
        let rel = self.link_work_asset(actor, work_id, &asset.id, Some(relation_types::ATTACHES))?;
        Ok((asset, rel))
    }

    /// Atomically relocates a work's directory asset to a new filesystem path without modifying the Work identity.
    pub fn relocate_work_directory(
        &self,
        actor: &str,
        work_id: &str,
        old_asset_id: &str,
        new_dir_path: &str,
    ) -> LoomaResult<(Asset, Relation)> {
        let res: LoomaResult<(Asset, Relation)> = (|| {
            // Pre-validation 1: Work entity must exist
            if self.get_entity(work_id)?.is_none() {
                return Err(LoomaError::NotFound(format!("Work entity not found: {work_id}")));
            }

            // Pre-validation 2: Old asset must exist and be a directory
            let old_asset = self.get_asset(old_asset_id)?
                .ok_or_else(|| LoomaError::NotFound(format!("Old asset not found: {old_asset_id}")))?;
            if old_asset.kind != AssetKind::Directory {
                return Err(LoomaError::Validation(format!(
                    "Asset {old_asset_id} is not a directory asset"
                )));
            }

            // Pre-validation 3: Old asset must be linked to work strictly via ATTACHES relation
            // Direction must be source = work_id, target = old_asset_id
            let existing_source_relations = self.list_relations_for_source(work_id)?;
            let old_rel = existing_source_relations.iter().find(|r| {
                r.target_id == old_asset_id && r.relation_type == relation_types::ATTACHES
            }).ok_or_else(|| LoomaError::Validation(format!(
                "Old asset {old_asset_id} is not linked to work {work_id} via attaches relation"
            )))?;

            // Pre-validation 4: Validate new path exists on disk and is a directory
            let norm_path = normalize_directory_path(new_dir_path);
            if norm_path.is_empty() {
                return Err(LoomaError::Validation("Directory path cannot be empty".to_string()));
            }
            let p = Path::new(&norm_path);
            if !p.exists() {
                return Err(LoomaError::Validation(format!(
                    "Directory path does not exist: {norm_path}"
                )));
            }
            if !p.is_dir() {
                return Err(LoomaError::Validation(format!(
                    "Path is not a directory: {norm_path}"
                )));
            }

            // Case E: New path and old path are identical -> Idempotent success!
            if let Some(ref old_path) = old_asset.path {
                if normalize_directory_path(old_path) == norm_path {
                    return Ok((old_asset, old_rel.clone()));
                }
            }

            // Prepare new asset (reuse if path already in DB, or create new)
            let new_asset = if let Some(existing) = self.get_asset_by_path(&norm_path)? {
                if existing.kind != AssetKind::Directory {
                    return Err(LoomaError::Validation(format!(
                        "Target asset {} is not a directory asset", existing.id
                    )));
                }
                existing
            } else {
                let dir_name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| norm_path.clone());

                let drive = if norm_path.len() >= 2 && &norm_path[1..2] == ":" {
                    norm_path[0..2].to_uppercase()
                } else {
                    "Local".to_string()
                };

                let now = Utc::now();
                Asset {
                    id: Uuid::new_v4().to_string(),
                    kind: AssetKind::Directory,
                    source: AssetSource::Local,
                    path: Some(norm_path.clone()),
                    size: None,
                    hash: None,
                    mime_type: Some("inode/directory".to_string()),
                    metadata: json!({
                        "directory_name": dir_name,
                        "drive": drive,
                    }),
                    status: AssetStatus::Active,
                    created_at: now,
                    modified_at: now,
                    indexed_at: now,
                }
            };

            // Prepare new relation
            let new_rel = Relation {
                id: format!("rel_{}", &Uuid::new_v4().to_string()[..8]),
                source_id: work_id.to_string(),
                source_type: "entity".to_string(),
                relation_type: relation_types::ATTACHES.to_string(),
                target_id: new_asset.id.clone(),
                target_type: "asset".to_string(),
                metadata: json!({ "domain": "personal_records" }),
                created_at: Utc::now(),
            };

            // Check if target is already attached to work
            let existing_target_rel = existing_source_relations.iter().find(|r| {
                r.target_id == new_asset.id && r.relation_type == relation_types::ATTACHES
            });

            // Atomically relocate in DB (single transaction: upsert new asset, delete old relation, insert new relation if needed)
            self.repo.relocate_work_directory(work_id, old_asset_id, &new_asset, &new_rel)?;

            let final_rel = if let Some(existing_r) = existing_target_rel {
                existing_r.clone()
            } else {
                new_rel.clone()
            };

            Ok((new_asset, final_rel))
        })();

        match res {
            Ok((new_asset, final_rel)) => {
                self.record_audit(
                    actor,
                    "work.relocate_directory",
                    "entity",
                    work_id,
                    "success",
                    json!({
                        "old_asset_id": old_asset_id,
                        "new_asset_id": new_asset.id,
                        "new_path": new_asset.path,
                    }),
                )?;

                self.emit_event(
                    actor,
                    DomainEvent::RelationCreated {
                        id: final_rel.id.clone(),
                        source_id: work_id.to_string(),
                        target_id: new_asset.id.clone(),
                    },
                );

                Ok((new_asset, final_rel))
            }
            Err(e) => {
                let _ = self.record_audit(
                    actor,
                    "work.relocate_directory",
                    "entity",
                    work_id,
                    "failure",
                    json!({
                        "old_asset_id": old_asset_id,
                        "new_path": new_dir_path,
                        "error": e.to_string(),
                    }),
                );
                Err(e)
            }
        }
    }

    /// Update type-specific metadata overlay on a Work entity
    pub fn update_work_type_metadata(
        &self,
        actor: &str,
        entity_id: &str,
        meta: Option<TypeSpecificMetadata>,
    ) -> LoomaResult<Entity> {
        let mut entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;
        entity.set_type_metadata(meta.clone());
        self.update_entity(actor, &entity)?;
        self.record_audit(
            actor,
            "work.type_metadata_update",
            "entity",
            entity_id,
            "success",
            json!({ "type_metadata": meta }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::EntityUpdated { id: entity_id.to_string() },
        );
        Ok(entity)
    }

    /// Update explicit platforms on a Game Work entity while preserving other GameSpecificMeta fields
    pub fn update_work_platforms(
        &self,
        actor: &str,
        entity_id: &str,
        platforms: Vec<String>,
    ) -> LoomaResult<Entity> {
        let entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;

        let mut seen = std::collections::HashSet::new();
        let mut cleaned = Vec::new();
        for p in platforms {
            let trimmed = p.trim();
            if trimmed.is_empty() {
                continue;
            }
            if seen.insert(trimmed.to_lowercase()) {
                cleaned.push(trimmed.to_string());
            }
        }

        let mut game_meta = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
            Some(TypeSpecificMetadata::Game(existing)) => existing,
            _ => GameSpecificMeta::default(),
        };
        game_meta.platform = if cleaned.is_empty() { None } else { Some(cleaned) };

        self.update_work_type_metadata(actor, entity_id, Some(TypeSpecificMetadata::Game(game_meta)))
    }

    /// Update PC-specific launch & save configuration on a Game Work while preserving platforms and studio fields.
    pub fn update_work_pc_config(
        &self,
        actor: &str,
        entity_id: &str,
        steam_appid: Option<String>,
        executable_path: Option<String>,
        save_path: Option<String>,
    ) -> LoomaResult<Entity> {
        let entity = self.get_entity(entity_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity not found: {entity_id}")))?;

        let clean_opt = |opt: Option<String>| -> Option<String> {
            opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        };

        let mut game_meta = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
            Some(TypeSpecificMetadata::Game(existing)) => existing,
            _ => GameSpecificMeta::default(),
        };
        game_meta.steam_appid = clean_opt(steam_appid);
        game_meta.executable_path = clean_opt(executable_path);
        game_meta.save_path = clean_opt(save_path);

        self.update_work_type_metadata(actor, entity_id, Some(TypeSpecificMetadata::Game(game_meta)))
    }

    pub fn resolve_work_platform_bucket(
        &self,
        work: &Entity,
        all_activities: &[GameActivityRecord],
    ) -> std::collections::HashSet<String> {
        let mut bucket = std::collections::HashSet::new();
        let norm_plat = |raw: &str| -> String {
            let lower = raw.trim().to_ascii_lowercase();
            if lower.contains("switch") || lower == "ns" {
                "switch".to_string()
            } else if lower == "pc" || lower.contains("windows") || lower == "steam" {
                "pc".to_string()
            } else {
                lower
            }
        };

        if let Some(TypeSpecificMetadata::Game(g)) = work.as_work_metadata().and_then(|m| m.type_metadata) {
            if let Some(plats) = g.platform {
                for p in plats {
                    let n = norm_plat(&p);
                    if !n.is_empty() {
                        bucket.insert(n);
                    }
                }
            }
            if g.steam_appid.as_deref().is_some_and(|s| !s.trim().is_empty())
                || g.executable_path.as_deref().is_some_and(|s| !s.trim().is_empty())
                || g.save_path.as_deref().is_some_and(|s| !s.trim().is_empty())
            {
                bucket.insert("pc".to_string());
            }
        }

        for act in all_activities {
            if act.work_id != work.id {
                continue;
            }
            match act.provider.as_str() {
                "switch_nx" => {
                    bucket.insert("switch".to_string());
                }
                "pc_save" | "pc_emu" | "pc_local" | "steam" => {
                    bucket.insert("pc".to_string());
                }
                _ => {}
            }
        }

        if bucket.is_empty() {
            if let Ok(rels) = self.list_relations_for_item(&work.id) {
                for rel in rels {
                    let target_id = if rel.source_id == work.id {
                        &rel.target_id
                    } else {
                        &rel.source_id
                    };
                    if let Ok(Some(asset)) = self.repo.get_asset_by_id(target_id) {
                        if asset.kind == AssetKind::Directory {
                            bucket.insert("pc".to_string());
                            break;
                        }
                    }
                }
            }
        }

        bucket
    }

    /// Merges duplicate works that belong to the same platform (e.g. PC+PC or Switch+Switch).
    /// Refuses cross-platform merges so PC and Switch libraries stay strictly separated.
    pub fn merge_same_platform_works(
        &self,
        actor: &str,
        keep_id: &str,
        drop_id: &str,
    ) -> LoomaResult<Entity> {
        if keep_id == drop_id {
            return Err(LoomaError::Validation("Cannot merge a work into itself".to_string()));
        }

        let keep = self
            .get_entity(keep_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Keep work not found: {keep_id}")))?;
        let drop = self
            .get_entity(drop_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Drop work not found: {drop_id}")))?;

        let all_acts = self.list_all_game_activities()?;
        let keep_plats = self.resolve_work_platform_bucket(&keep, &all_acts);
        let drop_plats = self.resolve_work_platform_bucket(&drop, &all_acts);

        if !keep_plats.is_empty() && !drop_plats.is_empty() && keep_plats.is_disjoint(&drop_plats) {
            return Err(LoomaError::Validation(format!(
                "Refusing to merge works from different platforms: {:?} vs {:?}",
                keep_plats, drop_plats
            )));
        }

        // 1. Migrate relations onto keep_id
        for rel in self.list_relations_for_item(drop_id)? {
            let new_src = if rel.source_id == drop_id {
                keep_id.to_string()
            } else {
                rel.source_id.clone()
            };
            let new_tgt = if rel.target_id == drop_id {
                keep_id.to_string()
            } else {
                rel.target_id.clone()
            };
            if new_src != new_tgt {
                let migrated = Relation {
                    id: format!("rel_{}", &Uuid::new_v4().to_string()[..8]),
                    source_id: new_src,
                    source_type: rel.source_type.clone(),
                    relation_type: rel.relation_type.clone(),
                    target_id: new_tgt,
                    target_type: rel.target_type.clone(),
                    metadata: rel.metadata.clone(),
                    created_at: Utc::now(),
                };
                self.create_relation(actor, &migrated)?;
            }
            let _ = self.delete_relation(actor, &rel.id)?;
        }

        // 2. Migrate collection memberships
        for col in self.list_collections()? {
            let items = self.list_collection_items(&col.id)?;
            if items.iter().any(|it| it.item_id == drop_id) {
                let _ = self.add_item_to_collection(actor, &col.id, keep_id, "entity");
                let _ = self.remove_item_from_collection(actor, &col.id, drop_id)?;
            }
        }

        // 3. Migrate game activity records
        for mut act in self.list_game_activities_for_work(drop_id)? {
            act.work_id = keep_id.to_string();
            act.updated_at = Utc::now();
            self.upsert_game_activity(&act)?;
        }

        // 4. Migrate external references
        for mut ext_ref in self.list_external_references(Some(drop_id))? {
            ext_ref.entity_id = Some(keep_id.to_string());
            ext_ref.updated_at = Utc::now();
            self.update_external_reference(actor, &ext_ref)?;
        }

        // 5. Migrate experiences / footprints
        for mut exp in self.list_experiences_for_work(drop_id)? {
            exp.subject_id = keep_id.to_string();
            exp.updated_at = Utc::now();
            self.update_experience(actor, &exp)?;
        }

        // 6. Merge aliases & metadata onto keep_id
        let keep_meta = keep.as_work_metadata().unwrap_or_default();
        let drop_meta = drop.as_work_metadata().unwrap_or_default();

        let mut merged_aliases = keep_meta.aliases.clone();
        let drop_trimmed = drop.title.trim().to_string();
        if !drop_trimmed.is_empty()
            && !drop_trimmed.eq_ignore_ascii_case("all")
            && !drop_trimmed.eq_ignore_ascii_case(keep.title.trim())
            && !merged_aliases.iter().any(|a| a.eq_ignore_ascii_case(&drop_trimmed))
        {
            merged_aliases.push(drop_trimmed);
        }
        for al in &drop_meta.aliases {
            let trimmed = al.trim();
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case(keep.title.trim())
                && !merged_aliases.iter().any(|a| a.eq_ignore_ascii_case(trimmed))
            {
                merged_aliases.push(trimmed.to_string());
            }
        }
        if merged_aliases != keep_meta.aliases {
            self.update_work_aliases(actor, keep_id, merged_aliases)?;
        }

        let mut g_keep = match keep_meta.type_metadata {
            Some(TypeSpecificMetadata::Game(g)) => g,
            _ => GameSpecificMeta::default(),
        };
        if let Some(TypeSpecificMetadata::Game(g_drop)) = drop_meta.type_metadata {
            let mut plats = g_keep.platform.unwrap_or_default();
            if let Some(dp) = g_drop.platform {
                for p in dp {
                    if !plats.iter().any(|existing| existing.eq_ignore_ascii_case(&p)) {
                        plats.push(p);
                    }
                }
            }
            g_keep.platform = if plats.is_empty() { None } else { Some(plats) };
            if g_keep.developer.is_none() {
                g_keep.developer = g_drop.developer;
            }
            if g_keep.publisher.is_none() {
                g_keep.publisher = g_drop.publisher;
            }
            if g_keep.engine.is_none() {
                g_keep.engine = g_drop.engine;
            }
            if g_keep.steam_appid.is_none() {
                g_keep.steam_appid = g_drop.steam_appid;
            }
            if g_keep.executable_path.is_none() {
                g_keep.executable_path = g_drop.executable_path;
            }
            if g_keep.save_path.is_none() {
                g_keep.save_path = g_drop.save_path;
            }
            if !g_drop.unlocked_achievements.is_empty() {
                let drop_live: Vec<UnlockedAchievement> = g_drop
                    .unlocked_achievements
                    .into_iter()
                    .map(|p| UnlockedAchievement {
                        api_name: p.api_name,
                        unlock_time: p.unlock_time,
                        source: p.source,
                    })
                    .collect();
                g_keep.unlocked_achievements =
                    Self::merge_persisted_achievements(&g_keep.unlocked_achievements, &drop_live);
            }
            self.update_work_type_metadata(actor, keep_id, Some(TypeSpecificMetadata::Game(g_keep)))?;
        }

        if keep_meta.cover_asset_id.is_none() {
            if let Some(cov_id) = drop_meta.cover_asset_id {
                self.update_work_cover_asset(actor, keep_id, Some(cov_id))?;
            }
        }

        self.delete_entity(actor, drop_id)?;
        self.record_audit(
            actor,
            "work.merge",
            "entity",
            keep_id,
            "success",
            json!({ "keep_id": keep_id, "dropped_id": drop_id, "dropped_title": drop.title }),
        )?;

        self.get_entity(keep_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Merged work missing: {keep_id}")))
    }

    pub fn link_work_memory(
        &self,
        actor: &str,
        work_id: &str,
        memory_id: &str,
    ) -> LoomaResult<Relation> {
        let rel = Relation {
            id: format!("rel_{}", &Uuid::new_v4().to_string()[..8]),
            source_id: memory_id.to_string(),
            source_type: "memory".to_string(),
            relation_type: relation_types::REFERENCED_BY.to_string(),
            target_id: work_id.to_string(),
            target_type: "entity".to_string(),
            metadata: json!({ "domain": "personal_records" }),
            created_at: Utc::now(),
        };
        self.create_relation(actor, &rel)?;
        Ok(rel)
    }

    // --- Relations ---
    pub fn list_relations_for_item(&self, item_id: &str) -> LoomaResult<Vec<Relation>> {
        self.repo.list_relations_for_item(item_id)
    }

    pub fn list_relations_for_source(&self, source_id: &str) -> LoomaResult<Vec<Relation>> {
        self.repo.list_relations_for_source(source_id)
    }

    pub fn list_relations_for_target(&self, target_id: &str) -> LoomaResult<Vec<Relation>> {
        self.repo.list_relations_for_target(target_id)
    }

    fn check_item_exists(&self, item_id: &str, item_type: &str) -> LoomaResult<bool> {
        match item_type {
            "entity" => Ok(self.repo.get_entity_by_id(item_id)?.is_some()),
            "asset" => Ok(self.repo.get_asset_by_id(item_id)?.is_some()),
            "memory" => Ok(self.repo.get_memory_by_id(item_id)?.is_some()),
            _ => {
                if self.repo.get_entity_by_id(item_id)?.is_some() {
                    return Ok(true);
                }
                if self.repo.get_asset_by_id(item_id)?.is_some() {
                    return Ok(true);
                }
                if self.repo.get_memory_by_id(item_id)?.is_some() {
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub fn create_relation(&self, actor: &str, relation: &Relation) -> LoomaResult<()> {
        let res: LoomaResult<()> = (|| {
            // P1 Integrity Check 1: Self relation is rejected
            if relation.source_id == relation.target_id {
                return Err(LoomaError::Validation(format!(
                    "Self-relation is not allowed: source_id and target_id are both '{}'",
                    relation.source_id
                )));
            }

            // P1 Integrity Check 2: Relation source must exist
            if !self.check_item_exists(&relation.source_id, &relation.source_type)? {
                return Err(LoomaError::NotFound(format!(
                    "Relation source {} '{}' not found",
                    relation.source_type, relation.source_id
                )));
            }

            // P1 Integrity Check 3: Relation target must exist
            if !self.check_item_exists(&relation.target_id, &relation.target_type)? {
                return Err(LoomaError::NotFound(format!(
                    "Relation target {} '{}' not found",
                    relation.target_type, relation.target_id
                )));
            }

            // P1 Integrity Check 4: Duplicate relation protection (idempotent success)
            let existing = self.repo.list_relations_for_source(&relation.source_id)?;
            if existing.iter().any(|r| r.relation_type == relation.relation_type && r.target_id == relation.target_id) {
                return Ok(());
            }

            self.repo.create_relation(relation)?;
            Ok(())
        })();

        match res {
            Ok(()) => {
                self.record_audit(
                    actor,
                    "relation.create",
                    "relation",
                    &relation.id,
                    "success",
                    json!({
                        "source_id": relation.source_id,
                        "target_id": relation.target_id,
                        "relation_type": relation.relation_type,
                    }),
                )?;
                self.emit_event(
                    actor,
                    DomainEvent::RelationCreated {
                        id: relation.id.clone(),
                        source_id: relation.source_id.clone(),
                        target_id: relation.target_id.clone(),
                    },
                );
                Ok(())
            }
            Err(e) => {
                let _ = self.record_audit(
                    actor,
                    "relation.create",
                    "relation",
                    &relation.id,
                    "failure",
                    json!({
                        "source_id": relation.source_id,
                        "target_id": relation.target_id,
                        "relation_type": relation.relation_type,
                        "error": e.to_string(),
                    }),
                );
                Err(e)
            }
        }
    }

    pub fn delete_relation(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_relation(id)?;
        if deleted {
            self.record_audit(actor, "relation.delete", "relation", id, "success", json!({}))?;
            self.emit_event(actor, DomainEvent::RelationDeleted { id: id.to_string() });
        }
        Ok(deleted)
    }

    pub fn delete_relation_between(&self, actor: &str, source_id: &str, target_id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_relation_between(source_id, target_id)?;
        if deleted {
            self.record_audit(
                actor,
                "relation.delete_between",
                "relation",
                &format!("{source_id}<->{target_id}"),
                "success",
                json!({ "source_id": source_id, "target_id": target_id }),
            )?;
            self.emit_event(actor, DomainEvent::RelationDeleted { id: format!("{source_id}<->{target_id}") });
        }
        Ok(deleted)
    }

    // --- Memories ---
    pub fn list_memories(&self, limit: usize, offset: usize) -> LoomaResult<Vec<Memory>> {
        self.repo.list_memories(limit, offset)
    }

    pub fn get_memory(&self, id: &str) -> LoomaResult<Option<Memory>> {
        self.repo.get_memory_by_id(id)
    }

    pub fn create_memory(&self, actor: &str, memory: &Memory) -> LoomaResult<()> {
        if memory.title.trim().is_empty() {
            return Err(LoomaError::Validation("Memory title cannot be empty".to_string()));
        }
        self.repo.create_memory(memory)?;
        self.record_audit(
            actor,
            "memory.create",
            "memory",
            &memory.id,
            "success",
            json!({ "title": memory.title }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::MemoryCreated {
                id: memory.id.clone(),
                title: memory.title.clone(),
            },
        );
        Ok(())
    }

    pub fn update_memory(&self, actor: &str, memory: &Memory) -> LoomaResult<()> {
        if memory.title.trim().is_empty() {
            return Err(LoomaError::Validation("Memory title cannot be empty".to_string()));
        }
        self.repo.update_memory(memory)?;
        self.record_audit(
            actor,
            "memory.update",
            "memory",
            &memory.id,
            "success",
            json!({ "title": memory.title }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::MemoryUpdated {
                id: memory.id.clone(),
            },
        );
        Ok(())
    }

    pub fn delete_memory(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_memory(id)?;
        if deleted {
            self.record_audit(actor, "memory.delete", "memory", id, "success", json!({}))?;
            self.emit_event(actor, DomainEvent::MemoryDeleted { id: id.to_string() });
        }
        Ok(deleted)
    }

    // --- Collections ---
    pub fn list_collections(&self) -> LoomaResult<Vec<Collection>> {
        self.repo.list_collections()
    }

    pub fn get_collection(&self, id: &str) -> LoomaResult<Option<Collection>> {
        self.repo.get_collection_by_id(id)
    }

    pub fn create_collection(&self, actor: &str, collection: &Collection) -> LoomaResult<()> {
        if collection.title.trim().is_empty() {
            return Err(LoomaError::Validation("Collection title cannot be empty".to_string()));
        }
        self.repo.create_collection(collection)?;
        self.record_audit(
            actor,
            "collection.create",
            "collection",
            &collection.id,
            "success",
            json!({ "title": collection.title }),
        )?;
        Ok(())
    }

    pub fn delete_collection(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_collection(id)?;
        if deleted {
            self.record_audit(actor, "collection.delete", "collection", id, "success", json!({}))?;
        }
        Ok(deleted)
    }

    pub fn list_collection_items(&self, collection_id: &str) -> LoomaResult<Vec<CollectionItem>> {
        self.repo.list_items_for_collection(collection_id)
    }

    pub fn add_item_to_collection(&self, actor: &str, collection_id: &str, item_id: &str, item_type: &str) -> LoomaResult<()> {
        self.repo.add_item_to_collection(collection_id, item_id, item_type)?;
        self.record_audit(
            actor,
            "collection.add_item",
            "collection_item",
            item_id,
            "success",
            json!({ "collection_id": collection_id, "item_type": item_type }),
        )?;
        Ok(())
    }

    pub fn remove_item_from_collection(&self, actor: &str, collection_id: &str, item_id: &str) -> LoomaResult<bool> {
        let removed = self.repo.remove_item_from_collection(collection_id, item_id)?;
        if removed {
            self.record_audit(
                actor,
                "collection.remove_item",
                "collection_item",
                item_id,
                "success",
                json!({ "collection_id": collection_id }),
            )?;
        }
        Ok(removed)
    }

    // --- External References (P1) ---
    pub fn list_external_references(&self, entity_id: Option<&str>) -> LoomaResult<Vec<ExternalReference>> {
        self.repo.list_external_references(entity_id)
    }

    pub fn get_external_reference(&self, id: &str) -> LoomaResult<Option<ExternalReference>> {
        self.repo.get_external_reference_by_id(id)
    }

    pub fn create_external_reference(&self, actor: &str, reference: &ExternalReference) -> LoomaResult<()> {
        if reference.url.trim().is_empty() {
            return Err(LoomaError::Validation("External reference URL cannot be empty".to_string()));
        }
        self.repo.create_external_reference(reference)?;
        self.record_audit(
            actor,
            "external_reference.create",
            "external_reference",
            &reference.id,
            "success",
            json!({ "url": reference.url, "provider": reference.provider }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::ExternalReferenceCreated {
                id: reference.id.clone(),
                url: reference.url.clone(),
            },
        );
        Ok(())
    }

    pub fn update_external_reference(&self, actor: &str, reference: &ExternalReference) -> LoomaResult<()> {
        if reference.url.trim().is_empty() {
            return Err(LoomaError::Validation("External reference URL cannot be empty".to_string()));
        }
        self.repo.update_external_reference(reference)?;
        self.record_audit(
            actor,
            "external_reference.update",
            "external_reference",
            &reference.id,
            "success",
            json!({ "url": reference.url, "provider": reference.provider }),
        )?;
        Ok(())
    }

    pub fn delete_external_reference(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let deleted = self.repo.delete_external_reference(id)?;
        if deleted {
            self.record_audit(actor, "external_reference.delete", "external_reference", id, "success", json!({}))?;
            self.emit_event(actor, DomainEvent::ExternalReferenceDeleted { id: id.to_string() });
        }
        Ok(deleted)
    }

    // --- Timeline ---
    pub fn query_timeline(&self, filter: &TimelineFilter) -> LoomaResult<Vec<TimelineItem>> {
        self.repo.query_timeline(filter)
    }

    // --- Backup & Doctor ---
    pub fn generate_manifest(&self) -> LoomaResult<VaultManifest> {
        self.repo.generate_manifest()
    }

    pub fn export_backup(&self, actor: &str, destination_dir: &Path) -> LoomaResult<BackupResult> {
        let res = self.repo.export_backup(destination_dir)?;
        self.record_audit(
            actor,
            "backup.export",
            "backup",
            &res.backup_path,
            "success",
            json!({ "duration_ms": res.duration_ms }),
        )?;
        self.emit_event(
            actor,
            DomainEvent::BackupCompleted {
                path: res.backup_path.clone(),
                duration_ms: res.duration_ms,
            },
        );
        Ok(res)
    }

    pub fn restore_backup(&self, actor: &str, backup_dir_or_file: &Path) -> LoomaResult<RestoreResult> {
        let res = self.repo.restore_backup(backup_dir_or_file)?;
        self.record_audit(
            actor,
            "backup.restore",
            "backup",
            &backup_dir_or_file.to_string_lossy(),
            "success",
            json!({ "restored_assets": res.restored_assets, "duration_ms": res.duration_ms }),
        )?;
        Ok(res)
    }

    pub fn doctor_inspect(&self) -> LoomaResult<VaultDoctorReport> {
        self.repo.doctor_inspect()
    }

    pub fn doctor_cleanup_missing(&self, actor: &str) -> LoomaResult<usize> {
        let count = self.repo.doctor_cleanup_missing()?;
        self.record_audit(
            actor,
            "doctor.cleanup_missing",
            "system",
            "vault",
            "success",
            json!({ "cleaned_count": count }),
        )?;
        Ok(count)
    }

    // --- Unified Directory Scan ---
    pub fn scan_directory<F>(
        &self,
        path: &Path,
        options: Option<ScanOptions>,
        progress_cb: Option<F>,
    ) -> LoomaResult<ScanSummary>
    where
        F: FnMut(ScanProgress) + Send + 'static,
    {
        let engine_opt = self.scan_engine.read().unwrap().clone();
        let engine = engine_opt.ok_or_else(|| {
            LoomaError::Internal("No ScanEngine registered with LoomaCore".to_string())
        })?;

        let norm_str = normalize_directory_path(&path.to_string_lossy());
        let norm_path = std::path::PathBuf::from(&norm_str);
        if !norm_path.exists() {
            return Err(LoomaError::Validation(format!(
                "Scan path does not exist: {}",
                norm_str
            )));
        }

        // 1. Resolve or inherit SourceRoot
        let all_roots = self.repo.list_source_roots()?;
        let exact_root = all_roots.iter().find(|r| {
            #[cfg(target_os = "windows")]
            { normalize_directory_path(&r.path).eq_ignore_ascii_case(&norm_str) }
            #[cfg(not(target_os = "windows"))]
            { normalize_directory_path(&r.path) == norm_str }
        }).cloned();

        let mut source_root = if let Some(r) = exact_root {
            r
        } else {
            // Check if norm_str is under an existing registered SourceRoot (deepest/longest ancestor)
            let ancestor_root = all_roots
                .iter()
                .filter(|r| is_path_under_root(&norm_str, &r.path))
                .max_by_key(|r| r.path.len())
                .cloned();

            if let Some(parent) = ancestor_root {
                parent
            } else {
                let label = norm_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&norm_str)
                    .to_string();
                let new_root = SourceRoot {
                    id: format!("root_{}", &Uuid::new_v4().to_string()[..8]),
                    label,
                    path: norm_str.clone(),
                    source_kind: "local".to_string(),
                    enabled: true,
                    state: "online".to_string(),
                    last_successful_scan_at: None,
                    last_seen_at: Some(Utc::now()),
                    settings_json: serde_json::json!({}),
                };
                self.repo.create_source_root(&new_root)?
            }
        };

        // 2. Load and inherit tombstone suppressions for this SourceRoot and all ancestor roots
        let mut opts = options.unwrap_or_default();
        let mut candidate_roots = vec![source_root.clone()];
        for r in &all_roots {
            if is_path_under_root(&norm_str, &r.path) && r.id != source_root.id {
                candidate_roots.push(r.clone());
            }
        }

        for root in &candidate_roots {
            let suppressions = self.repo.list_suppressions(Some(&root.id))?;
            let root_norm = normalize_directory_path(&root.path);
            for sup in suppressions {
                let clean_rel = sup.relative_path.trim_start_matches('/').trim_start_matches('\\');
                let full_sup_path = format!("{}/{}", root_norm.trim_end_matches('/'), clean_rel);
                if let Some(rel_to_scan) = compute_relative_subpath(&norm_str, &full_sup_path) {
                    let target_rel = if rel_to_scan.is_empty() {
                        ".".to_string()
                    } else {
                        rel_to_scan
                    };
                    if !opts.suppressed_relative_paths.iter().any(|p| p.eq_ignore_ascii_case(&target_rel)) {
                        opts.suppressed_relative_paths.push(target_rel);
                    }
                }
            }
        }

        // 3. Delegate to ScanEngine
        let cb_box: Option<ScanProgressCallback> = progress_cb.map(|f| Box::new(f) as ScanProgressCallback);
        let summary = engine.scan_directory(&*self.repo, &norm_path, &opts, cb_box)?;

        // 4. Update SourceRoot scan stats & timestamps
        source_root.last_successful_scan_at = Some(Utc::now());
        source_root.last_seen_at = Some(Utc::now());
        source_root.state = "online".to_string();
        self.repo.update_source_root(&source_root)?;

        // 5. Ensure asset_lifecycle records are linked to this SourceRoot for indexed assets
        let assets_under_root = self.repo.list_assets_by_prefix(&norm_str)?;
        for asset in assets_under_root {
            if let Some(ref p) = asset.path {
                let norm_asset_p = normalize_directory_path(p);
                let rel = compute_relative_subpath(&source_root.path, &norm_asset_p)
                    .unwrap_or_else(|| norm_asset_p.clone());

                let existing_lc_opt = self.repo.get_asset_lifecycle(&asset.id)?;
                if let Some(mut existing_lc) = existing_lc_opt {
                    if existing_lc.root_id.is_none() || existing_lc.relative_path.is_none() {
                        existing_lc.root_id = Some(source_root.id.clone());
                        existing_lc.relative_path = Some(rel);
                    }
                    existing_lc.availability = "online".to_string();
                    existing_lc.last_verified_at = Some(Utc::now());
                    self.repo.set_asset_lifecycle(&existing_lc)?;
                } else {
                    let new_lc = AssetLifecycle {
                        asset_id: asset.id.clone(),
                        root_id: Some(source_root.id.clone()),
                        relative_path: Some(rel),
                        availability: "online".to_string(),
                        visibility: "active".to_string(),
                        tracking: "tracked".to_string(),
                        last_verified_at: Some(Utc::now()),
                        untracked_at: None,
                        untracked_reason: None,
                    };
                    self.repo.set_asset_lifecycle(&new_lc)?;
                }
            }
        }

        // 6. Record audit log
        self.record_audit(
            "system",
            "asset.scan",
            "source_root",
            &source_root.id,
            "success",
            serde_json::json!({
                "path": norm_str,
                "total": summary.total_scanned,
                "new": summary.new_assets,
                "modified": summary.modified_assets,
                "suppressed": summary.suppressed_assets,
                "duration_ms": summary.duration_ms,
            }),
        )?;

        Ok(summary)
    }

    // --- Experience / Footprints ---
    pub fn record_experience(
        &self,
        actor: &str,
        entry: &ExperienceEntry,
        links: &[ExperienceLink],
        request_id: Option<(&str, &str)>,
    ) -> LoomaResult<ExperienceEntry> {
        entry.validate()?;
        for link in links {
            link.validate()?;
        }

        // Validate subject exists
        if self.get_entity(&entry.subject_id)?.is_none() {
            return Err(LoomaError::NotFound(format!(
                "Experience subject entity '{}' not found",
                entry.subject_id
            )));
        }

        let created = self.repo.create_experience(entry, links, request_id)?;

        self.record_audit(
            actor,
            "experience.create",
            "experience",
            &created.id,
            "success",
            json!({
                "subject_id": created.subject_id,
                "event_type": created.event_type,
                "occurred_precision": created.occurred_precision,
                "occurred_value": created.occurred_value,
            }),
        )?;

        self.emit_event(
            actor,
            DomainEvent::ExperienceCreated {
                id: created.id.clone(),
                subject_id: created.subject_id.clone(),
                event_type: created.event_type.clone(),
            },
        );

        Ok(created)
    }

    pub fn complete_work_and_record_experience(
        &self,
        actor: &str,
        work_id: &str,
        mut experience: ExperienceEntry,
        links: &[ExperienceLink],
        request_id: Option<(&str, &str)>,
    ) -> LoomaResult<(Entity, ExperienceEntry)> {
        experience.subject_type = "entity".to_string();
        experience.subject_id = work_id.to_string();
        if experience.event_type.trim().is_empty() {
            experience.event_type = experience_events::COMPLETED.to_string();
        }
        experience.validate()?;

        for link in links {
            link.validate()?;
        }

        // Validate work entity exists and is a work
        let entity = self.get_entity(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work entity '{work_id}' not found")))?;
        if entity.as_work_metadata().is_none() && entity.entity_type != "work" && entity.properties.get("domain").and_then(|v| v.as_str()) != Some("work") {
            return Err(LoomaError::Validation(format!(
                "Entity '{work_id}' is of type '{}', expected a work entity",
                entity.entity_type
            )));
        }

        let audit = AuditLog {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            actor: actor.to_string(),
            operation: "work.complete_with_experience".to_string(),
            target_type: "work".to_string(),
            target_id: work_id.to_string(),
            result: "success".to_string(),
            details: json!({
                "experience_id": experience.id,
                "event_type": experience.event_type,
                "occurred_precision": experience.occurred_precision,
                "occurred_value": experience.occurred_value,
            }),
        };

        let (updated_work, created_exp) = self.repo.complete_work_and_record_experience(
            work_id,
            &experience,
            links,
            request_id,
            &audit,
        )?;

        self.emit_event(
            actor,
            DomainEvent::EntityUpdated {
                id: work_id.to_string(),
            },
        );
        self.emit_event(
            actor,
            DomainEvent::ExperienceCreated {
                id: created_exp.id.clone(),
                subject_id: created_exp.subject_id.clone(),
                event_type: created_exp.event_type.clone(),
            },
        );

        Ok((updated_work, created_exp))
    }

    pub fn get_experience(&self, id: &str) -> LoomaResult<Option<ExperienceEntry>> {
        self.repo.get_experience_by_id(id)
    }

    pub fn list_experiences(&self, filter: &ExperienceFilter) -> LoomaResult<Vec<ExperienceEntry>> {
        self.repo.list_experiences(filter)
    }

    pub fn list_experiences_for_work(&self, work_id: &str) -> LoomaResult<Vec<ExperienceEntry>> {
        self.repo.list_experiences(&ExperienceFilter {
            subject_id: Some(work_id.to_string()),
            ..Default::default()
        })
    }

    pub fn update_experience(
        &self,
        actor: &str,
        entry: &ExperienceEntry,
    ) -> LoomaResult<()> {
        entry.validate()?;
        self.repo.update_experience(entry)?;
        self.record_audit(
            actor,
            "experience.update",
            "experience",
            &entry.id,
            "success",
            json!({ "title": entry.title, "event_type": entry.event_type }),
        )?;
        self.emit_event(actor, DomainEvent::ExperienceUpdated { id: entry.id.clone() });
        Ok(())
    }

    pub fn archive_experience(&self, actor: &str, id: &str) -> LoomaResult<bool> {
        let archived = self.repo.archive_experience(id)?;
        if archived {
            self.record_audit(
                actor,
                "experience.archive",
                "experience",
                id,
                "success",
                json!({}),
            )?;
            self.emit_event(actor, DomainEvent::ExperienceArchived { id: id.to_string() });
        }
        Ok(archived)
    }

    // --- Game Activity / Playtime Records ---
    pub fn list_all_game_activities(&self) -> LoomaResult<Vec<GameActivityRecord>> {
        self.repo.list_all_game_activities()
    }

    pub fn list_game_activities_for_work(&self, work_id: &str) -> LoomaResult<Vec<GameActivityRecord>> {
        self.repo.list_game_activities_for_work(work_id)
    }

    pub fn get_game_activity(&self, provider: &str, source_key: &str, external_id: &str) -> LoomaResult<Option<GameActivityRecord>> {
        self.repo.get_game_activity(provider, source_key, external_id)
    }

    pub fn upsert_game_activity(&self, record: &GameActivityRecord) -> LoomaResult<()> {
        self.repo.upsert_game_activity(record)
    }

    pub fn delete_game_activity(&self, id: &str) -> LoomaResult<bool> {
        self.repo.delete_game_activity(id)
    }

    // --- PC Offline Saves, Achievements & Launch Session Timing ---

    pub fn steam_achievement_cache_dir(&self) -> LoomaResult<std::path::PathBuf> {
        let vault_info = self.get_vault_info()?;
        let dir = if vault_info.vault_path.as_os_str() == ":memory:" {
            std::env::temp_dir().join("looma_test_cache").join("steam_achievements")
        } else {
            vault_info.vault_path.join(".looma").join("cache").join("steam_achievements")
        };
        Ok(dir)
    }

    fn resolve_work_steam_appid(&self, entity: &Entity) -> Option<String> {
        if let Some(TypeSpecificMetadata::Game(g)) = entity.as_work_metadata().and_then(|m| m.type_metadata) {
            if let Some(id) = g.steam_appid {
                let trimmed = id.trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }
        if let Ok(acts) = self.list_game_activities_for_work(&entity.id) {
            for act in acts {
                if matches!(act.provider.as_str(), "pc_save" | "pc_emu" | "steam")
                    && !act.external_id.trim().is_empty()
                    && act.external_id.chars().all(|c| c.is_ascii_digit())
                {
                    return Some(act.external_id);
                }
            }
        }
        let lower = entity.title.to_lowercase();
        let orig_lower = entity
            .as_work_metadata()
            .and_then(|m| m.original_title)
            .unwrap_or_default()
            .to_lowercase();
        if lower.contains("艾尔登法环") || lower.contains("elden ring") || orig_lower.contains("elden ring") {
            return Some("1245620".to_string());
        }
        None
    }

    pub fn find_work_by_steam_appid(&self, appid: &str) -> LoomaResult<Option<Entity>> {
        let works = self.list_works(Some("game"), None)?;
        for w in &works {
            if let Some(TypeSpecificMetadata::Game(g)) = w.as_work_metadata().and_then(|m| m.type_metadata) {
                if g.steam_appid.as_deref() == Some(appid) {
                    return Ok(Some(w.clone()));
                }
            }
        }
        let all_acts = self.list_all_game_activities()?;
        for act in all_acts {
            if act.external_id == appid && matches!(act.provider.as_str(), "pc_save" | "pc_emu" | "steam") {
                if let Some(found) = works.iter().find(|w| w.id == act.work_id) {
                    return Ok(Some(found.clone()));
                }
            }
        }
        Ok(None)
    }

    pub fn preview_pc_offline_sync(&self, fetch_online_meta: bool) -> LoomaResult<PcOfflineSyncPreview> {
        use std::collections::{BTreeMap, HashSet};

        struct MergedRaw {
            appid: String,
            sources: Vec<String>,
            achievements: Vec<UnlockedAchievement>,
            emu_playtime: u64,
            save: Option<ParsedPcSave>,
            last_played_at: Option<chrono::DateTime<Utc>>,
        }

        let mut merged: BTreeMap<String, MergedRaw> = BTreeMap::new();

        for emu in scan_offline_steam_emulators() {
            let entry = merged.entry(emu.appid.clone()).or_insert_with(|| MergedRaw {
                appid: emu.appid.clone(),
                sources: Vec::new(),
                achievements: Vec::new(),
                emu_playtime: 0,
                save: None,
                last_played_at: None,
            });
            for src in emu.emulators {
                if !entry.sources.contains(&src) {
                    entry.sources.push(src);
                }
            }
            entry.achievements = emu.achievements;
            entry.emu_playtime = entry.emu_playtime.max(emu.playtime_seconds);
            if let Some(dt) = emu.last_modified_at {
                entry.last_played_at = Some(entry.last_played_at.map_or(dt, |cur| cur.max(dt)));
            }
        }

        for save in scan_known_pc_saves() {
            let appid = save.steam_appid.clone();
            let entry = merged.entry(appid.clone()).or_insert_with(|| MergedRaw {
                appid,
                sources: Vec::new(),
                achievements: Vec::new(),
                emu_playtime: 0,
                save: None,
                last_played_at: None,
            });
            let save_tag = std::path::Path::new(&save.save_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("LocalSave")
                .to_string();
            if !entry.sources.contains(&save_tag) {
                entry.sources.insert(0, save_tag);
            }
            if let Some(dt) = save.last_modified_at {
                entry.last_played_at = Some(entry.last_played_at.map_or(dt, |cur| cur.max(dt)));
            }
            entry.save = Some(save);
        }

        let cache_dir = self.steam_achievement_cache_dir()?;
        let existing_works = self.list_works(Some("game"), None)?;
        let all_activities = self.list_all_game_activities()?;

        let mut candidates = Vec::new();
        let mut matched_count = 0usize;
        let mut new_count = 0usize;

        for (_, raw) in merged {
            let playtime_seconds = raw
                .save
                .as_ref()
                .map(|s| s.playtime_seconds)
                .unwrap_or(0)
                .max(raw.emu_playtime);
            let unlocked_achievements = raw.achievements.len();
            if unlocked_achievements == 0 && playtime_seconds == 0 && raw.save.is_none() {
                continue;
            }

            let schema = get_or_fetch_steam_schema(&cache_dir, &raw.appid, fetch_online_meta);
            let resolved_all = resolve_achievements(&raw.achievements, schema.as_ref());
            let recent_achievements: Vec<ResolvedAchievement> = resolved_all
                .into_iter()
                .filter(|a| a.achieved)
                .take(8)
                .collect();

            let title = schema
                .as_ref()
                .and_then(|s| s.game_name.clone())
                .or_else(|| raw.save.as_ref().map(|s| s.title_hint.clone()))
                .unwrap_or_else(|| format!("Steam Game {}", raw.appid));

            let total_achievements = schema
                .as_ref()
                .map(|s| s.total_count)
                .filter(|&c| c > 0);

            // Match existing work
            let mut match_status = SwitchGameMatchStatus::NewGame;
            let mut matched_work_id: Option<String> = None;
            let mut matched_work_title: Option<String> = None;

            // 1. Direct steam_appid match on GameSpecificMeta
            if let Some(w) = existing_works.iter().find(|w| {
                matches!(
                    w.as_work_metadata().and_then(|m| m.type_metadata),
                    Some(TypeSpecificMetadata::Game(ref g)) if g.steam_appid.as_deref() == Some(raw.appid.as_str())
                )
            }) {
                match_status = SwitchGameMatchStatus::ExactMapped;
                matched_work_id = Some(w.id.clone());
                matched_work_title = Some(w.title.clone());
            } else if let Some(act) = all_activities.iter().find(|a| {
                a.external_id == raw.appid && matches!(a.provider.as_str(), "pc_save" | "pc_emu" | "steam")
            }) {
                if let Some(w) = existing_works.iter().find(|w| w.id == act.work_id) {
                    match_status = SwitchGameMatchStatus::ExactMapped;
                    matched_work_id = Some(w.id.clone());
                    matched_work_title = Some(w.title.clone());
                }
            }

            if matched_work_id.is_none() {
                let mut candidate_names = HashSet::new();
                candidate_names.insert(title.trim().to_lowercase());
                if let Some(ref s) = raw.save {
                    candidate_names.insert(s.title_hint.trim().to_lowercase());
                }
                if let Some(ref sc) = schema {
                    if let Some(ref gn) = sc.game_name {
                        candidate_names.insert(gn.trim().to_lowercase());
                    }
                }
                let candidate_vec: Vec<String> = candidate_names.iter().cloned().collect();

                if let Some(w) = existing_works.iter().find(|w| {
                    // Never auto-match a Switch-only work when syncing PC games
                    let plats = self.resolve_work_platform_bucket(w, &all_activities);
                    if plats.contains("switch") && !plats.contains("pc") {
                        return false;
                    }

                    let mut work_names = vec![w.title.clone()];
                    if let Some(meta) = w.as_work_metadata() {
                        if let Some(ref orig) = meta.original_title {
                            work_names.push(orig.clone());
                        }
                        work_names.extend(meta.aliases.clone());
                    }
                    if let Ok(rels) = self.list_relations_for_item(&w.id) {
                        for rel in rels {
                            let asset_id = if rel.source_id == w.id { &rel.target_id } else { &rel.source_id };
                            if let Ok(Some(asset)) = self.repo.get_asset_by_id(asset_id) {
                                if asset.kind == AssetKind::Directory {
                                    if let Some(ref dir_path) = asset.path {
                                        let p = std::path::Path::new(dir_path);
                                        if let Some(fname) = p.file_name().and_then(|n| n.to_str()) {
                                            work_names.push(fname.to_string());
                                        }
                                        if let Ok(rd) = std::fs::read_dir(p) {
                                            for sub in rd.flatten().take(4) {
                                                if sub.path().is_dir() {
                                                    work_names.push(sub.file_name().to_string_lossy().to_string());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    work_names.iter().any(|raw_wn| {
                        let lower = raw_wn.trim().to_lowercase();
                        if candidate_names.contains(&lower) {
                            return true;
                        }
                        let cleaned_wn = Self::clean_game_title_for_search(raw_wn);
                        let wn_refs = [cleaned_wn.as_str()];
                        candidate_vec.iter().any(|cn| {
                            let cleaned_cn = Self::clean_game_title_for_search(cn);
                            Self::titles_reasonably_match(&cleaned_cn, &wn_refs)
                        })
                    })
                }) {
                    match_status = SwitchGameMatchStatus::SuggestedMatch;
                    matched_work_id = Some(w.id.clone());
                    matched_work_title = Some(w.title.clone());
                }
            }

            if matches!(match_status, SwitchGameMatchStatus::NewGame) {
                new_count += 1;
            } else {
                matched_count += 1;
            }

            candidates.push(PcOfflineGameCandidate {
                appid: raw.appid,
                title,
                sources: raw.sources,
                playtime_seconds,
                playtime_hours: (playtime_seconds as f64) / 3600.0,
                save_path: raw.save.as_ref().map(|s| s.save_path.clone()),
                save_summary: raw.save.as_ref().map(|s| s.summary_label.clone()),
                unlocked_achievements,
                total_achievements,
                recent_achievements,
                last_played_at: raw.last_played_at,
                match_status,
                matched_work_id,
                matched_work_title,
            });
        }

        candidates.sort_by(|a, b| {
            b.playtime_seconds
                .cmp(&a.playtime_seconds)
                .then_with(|| b.unlocked_achievements.cmp(&a.unlocked_achievements))
                .then_with(|| a.title.cmp(&b.title))
        });

        let total_found = candidates.len();
        Ok(PcOfflineSyncPreview {
            candidates,
            total_found,
            matched_count,
            new_count,
        })
    }

    pub fn commit_pc_offline_sync(
        &self,
        actor: &str,
        items: &[PcOfflineSyncItemDecision],
    ) -> LoomaResult<PcOfflineSyncOutcome> {
        let mut synced_records = 0usize;
        let mut created_works = 0usize;
        let mut updated_works = 0usize;
        let mut skipped = 0usize;
        let now = Utc::now();

        let needs_emu_scan = items
            .iter()
            .any(|it| !matches!(it.action, SwitchImportAction::Skip) && !it.appid.trim().is_empty());
        let mut emu_by_appid: std::collections::HashMap<String, Vec<UnlockedAchievement>> =
            std::collections::HashMap::new();
        if needs_emu_scan {
            for emu in scan_offline_steam_emulators() {
                emu_by_appid.entry(emu.appid).or_default().extend(emu.achievements);
            }
        }

        for item in items {
            let (work_id, mut entity) = match &item.action {
                SwitchImportAction::Skip => {
                    skipped += 1;
                    continue;
                }
                SwitchImportAction::CreateNewWork { title } => {
                    let created = self.create_work(
                        actor,
                        title,
                        WorkType::Game,
                        RecordStatus::InProgress,
                        None,
                        None,
                    )?;
                    created_works += 1;
                    (created.id.clone(), created)
                }
                SwitchImportAction::LinkExistingWork { work_id } => {
                    let found = self.get_entity(work_id)?
                        .ok_or_else(|| LoomaError::NotFound(format!("Target work not found: {work_id}")))?;
                    updated_works += 1;
                    (found.id.clone(), found)
                }
            };

            // Preserve existing GameSpecificMeta fields while ensuring PC tag, steam_appid, and save_path
            let mut game_meta = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
                Some(TypeSpecificMetadata::Game(existing)) => existing,
                _ => GameSpecificMeta::default(),
            };
            let mut plats = game_meta.platform.unwrap_or_default();
            if !plats.iter().any(|p| p.eq_ignore_ascii_case("pc")) {
                plats.push("PC".to_string());
            }
            game_meta.platform = Some(plats);
            if !item.appid.trim().is_empty() {
                game_meta.steam_appid = Some(item.appid.trim().to_string());
            }
            if let Some(ref sp) = item.save_path {
                if !sp.trim().is_empty() {
                    game_meta.save_path = Some(sp.trim().to_string());
                }
            }
            if let Some(live_achs) = emu_by_appid.get(item.appid.trim()) {
                if !live_achs.is_empty() {
                    game_meta.unlocked_achievements =
                        Self::merge_persisted_achievements(&game_meta.unlocked_achievements, live_achs);
                }
            }
            entity = self.update_work_type_metadata(actor, &work_id, Some(TypeSpecificMetadata::Game(game_meta)))?;

            // Upsert save / playtime record if save parsed or playtime > 0
            if item.save_summary.is_some() || item.playtime_seconds > 0 {
                let existing = self.get_game_activity("pc_save", "local_save", &item.appid)?;
                let (rec_id, peak_seen, first_played) = match existing {
                    Some(prev) => (
                        prev.id,
                        prev.peak_seen_seconds.max(item.playtime_seconds),
                        prev.first_played_at,
                    ),
                    None => (
                        format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                        item.playtime_seconds,
                        item.last_played_at,
                    ),
                };
                let label = item
                    .save_summary
                    .as_ref()
                    .map(|s| format!("PC 存档 ({s})"))
                    .unwrap_or_else(|| "PC 离线记录".to_string());

                self.upsert_game_activity(&GameActivityRecord {
                    id: rec_id,
                    work_id: work_id.clone(),
                    provider: "pc_save".to_string(),
                    source_key: "local_save".to_string(),
                    external_id: item.appid.clone(),
                    source_label: Some(label),
                    title_hint: Some(item.title.clone()),
                    playtime_seconds: item.playtime_seconds,
                    peak_seen_seconds: peak_seen,
                    launch_count: None,
                    first_played_at: first_played,
                    last_played_at: item.last_played_at.or(Some(now)),
                    source_exported_at: None,
                    last_import_sha256: None,
                    updated_at: now,
                })?;
                synced_records += 1;
            }

            // Upsert offline emulator achievements record
            if item.unlocked_achievements > 0 {
                let existing = self.get_game_activity("pc_emu", "offline_emu", &item.appid)?;
                let (rec_id, peak_seen, first_played) = match existing {
                    Some(prev) => (prev.id, prev.peak_seen_seconds, prev.first_played_at),
                    None => (
                        format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                        0,
                        item.last_played_at,
                    ),
                };
                let total_str = item
                    .total_achievements
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "?".to_string());
                let emu_srcs: Vec<&str> = item
                    .sources
                    .iter()
                    .map(|s| s.as_str())
                    .filter(|s| !s.ends_with(".sl2") && !s.ends_with(".co2"))
                    .collect();
                let label = if emu_srcs.is_empty() {
                    format!("离线成就 {}/{}", item.unlocked_achievements, total_str)
                } else {
                    format!(
                        "离线成就 {}/{} ({})",
                        item.unlocked_achievements,
                        total_str,
                        emu_srcs.join("+")
                    )
                };

                self.upsert_game_activity(&GameActivityRecord {
                    id: rec_id,
                    work_id: work_id.clone(),
                    provider: "pc_emu".to_string(),
                    source_key: "offline_emu".to_string(),
                    external_id: item.appid.clone(),
                    source_label: Some(label),
                    title_hint: Some(item.title.clone()),
                    playtime_seconds: 0,
                    peak_seen_seconds: peak_seen,
                    launch_count: None,
                    first_played_at: first_played,
                    last_played_at: item.last_played_at.or(Some(now)),
                    source_exported_at: None,
                    last_import_sha256: None,
                    updated_at: now,
                })?;
                synced_records += 1;

                // Update achievement progress if Work has no manual progress yet or already tracks achievements
                let should_update_progress = match entity.as_work_metadata().and_then(|m| m.progress) {
                    None => true,
                    Some(p) => p.position == 0.0 || p.unit.as_deref() == Some("成就"),
                };
                if should_update_progress {
                    let _ = self.update_work_progress(
                        actor,
                        &work_id,
                        item.unlocked_achievements as f64,
                        Some(ProgressPositionType::Custom("achievement".to_string())),
                        item.total_achievements.map(|t| t as f64),
                        Some("成就".to_string()),
                    );
                }
            }
        }

        Ok(PcOfflineSyncOutcome {
            synced_records,
            created_works,
            updated_works,
            skipped,
        })
    }

    pub fn refresh_pc_work_save(&self, actor: &str, work_id: &str) -> LoomaResult<Option<ParsedPcSave>> {
        let entity = self.get_entity(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work not found: {work_id}")))?;
        let appid_opt = self.resolve_work_steam_appid(&entity);
        let save_path_opt = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
            Some(TypeSpecificMetadata::Game(g)) => g.save_path,
            _ => None,
        };

        let parsed = if let Some(ref sp) = save_path_opt {
            let p = std::path::Path::new(sp);
            if p.is_file() {
                parse_elden_ring_sl2(p)
            } else {
                None
            }
        } else if appid_opt.as_deref() == Some("1245620") {
            scan_known_pc_saves().into_iter().find(|s| s.steam_appid == "1245620")
        } else {
            None
        };

        let Some(save) = parsed else {
            return Ok(None);
        };

        // Ensure save_path & steam_appid are stored on GameSpecificMeta
        let mut game_meta = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
            Some(TypeSpecificMetadata::Game(existing)) => existing,
            _ => GameSpecificMeta::default(),
        };
        let mut plats = game_meta.platform.unwrap_or_default();
        if !plats.iter().any(|p| p.eq_ignore_ascii_case("pc")) {
            plats.push("PC".to_string());
        }
        game_meta.platform = Some(plats);
        game_meta.steam_appid = Some(save.steam_appid.clone());
        game_meta.save_path = Some(save.save_path.clone());
        self.update_work_type_metadata(actor, work_id, Some(TypeSpecificMetadata::Game(game_meta)))?;

        let now = Utc::now();
        let existing = self.get_game_activity("pc_save", "local_save", &save.steam_appid)?;
        let (rec_id, peak_seen, first_played) = match existing {
            Some(prev) => (
                prev.id,
                prev.peak_seen_seconds.max(save.playtime_seconds),
                prev.first_played_at,
            ),
            None => (
                format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                save.playtime_seconds,
                save.last_modified_at,
            ),
        };

        self.upsert_game_activity(&GameActivityRecord {
            id: rec_id,
            work_id: work_id.to_string(),
            provider: "pc_save".to_string(),
            source_key: "local_save".to_string(),
            external_id: save.steam_appid.clone(),
            source_label: Some(format!("PC 存档 ({})", save.summary_label)),
            title_hint: Some(entity.title),
            playtime_seconds: save.playtime_seconds,
            peak_seen_seconds: peak_seen,
            launch_count: None,
            first_played_at: first_played,
            last_played_at: save.last_modified_at.or(Some(now)),
            source_exported_at: None,
            last_import_sha256: None,
            updated_at: now,
        })?;

        Ok(Some(save))
    }

    pub fn record_pc_launch_session(
        &self,
        _actor: &str,
        work_id: &str,
        elapsed_seconds: u64,
    ) -> LoomaResult<GameActivityRecord> {
        let entity = self.get_entity(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work not found: {work_id}")))?;
        let now = Utc::now();
        let existing = self.get_game_activity("pc_local", "looma_launcher", work_id)?;
        let record = match existing {
            Some(prev) => {
                let next_secs = prev.playtime_seconds.saturating_add(elapsed_seconds);
                GameActivityRecord {
                    id: prev.id,
                    work_id: work_id.to_string(),
                    provider: "pc_local".to_string(),
                    source_key: "looma_launcher".to_string(),
                    external_id: work_id.to_string(),
                    source_label: Some("PC 本地计时".to_string()),
                    title_hint: Some(entity.title),
                    playtime_seconds: next_secs,
                    peak_seen_seconds: prev.peak_seen_seconds.max(next_secs),
                    launch_count: Some(prev.launch_count.unwrap_or(0).saturating_add(1)),
                    first_played_at: prev.first_played_at.or(Some(now)),
                    last_played_at: Some(now),
                    source_exported_at: None,
                    last_import_sha256: None,
                    updated_at: now,
                }
            }
            None => GameActivityRecord {
                id: format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                work_id: work_id.to_string(),
                provider: "pc_local".to_string(),
                source_key: "looma_launcher".to_string(),
                external_id: work_id.to_string(),
                source_label: Some("PC 本地计时".to_string()),
                title_hint: Some(entity.title),
                playtime_seconds: elapsed_seconds,
                peak_seen_seconds: elapsed_seconds,
                launch_count: Some(1),
                first_played_at: Some(now),
                last_played_at: Some(now),
                source_exported_at: None,
                last_import_sha256: None,
                updated_at: now,
            },
        };
        self.upsert_game_activity(&record)?;
        Ok(record)
    }

    fn merge_persisted_achievements(
        existing: &[PersistedAchievementUnlock],
        live: &[UnlockedAchievement],
    ) -> Vec<PersistedAchievementUnlock> {
        let mut by_api: std::collections::BTreeMap<String, PersistedAchievementUnlock> =
            std::collections::BTreeMap::new();
        for item in existing {
            if item.api_name.trim().is_empty() {
                continue;
            }
            by_api.insert(item.api_name.clone(), item.clone());
        }
        for item in live {
            if item.api_name.trim().is_empty() {
                continue;
            }
            by_api
                .entry(item.api_name.clone())
                .and_modify(|cur| {
                    cur.unlock_time = match (cur.unlock_time, item.unlock_time) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    };
                    if cur.source.trim().is_empty() && !item.source.trim().is_empty() {
                        cur.source = item.source.clone();
                    }
                })
                .or_insert_with(|| PersistedAchievementUnlock {
                    api_name: item.api_name.clone(),
                    unlock_time: item.unlock_time,
                    source: item.source.clone(),
                });
        }
        let mut merged: Vec<PersistedAchievementUnlock> = by_api.into_values().collect();
        merged.sort_by(|a, b| {
            b.unlock_time
                .cmp(&a.unlock_time)
                .then_with(|| a.api_name.cmp(&b.api_name))
        });
        merged
    }

    pub fn get_work_achievements(
        &self,
        work_id: &str,
        allow_network: bool,
    ) -> LoomaResult<Option<WorkAchievementStatus>> {
        let entity = self.get_entity(work_id)?
            .ok_or_else(|| LoomaError::NotFound(format!("Work not found: {work_id}")))?;
        let Some(appid) = self.resolve_work_steam_appid(&entity) else {
            return Ok(None);
        };

        let cache_dir = self.steam_achievement_cache_dir()?;
        let schema = get_or_fetch_steam_schema(&cache_dir, &appid, allow_network);

        let mut game_meta = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
            Some(TypeSpecificMetadata::Game(existing)) => existing,
            _ => GameSpecificMeta::default(),
        };

        let emu_entry = scan_offline_steam_emulators()
            .into_iter()
            .find(|e| e.appid == appid);

        let live_unlocked = emu_entry
            .as_ref()
            .map(|e| e.achievements.clone())
            .unwrap_or_default();
        let mut sources = emu_entry
            .as_ref()
            .map(|e| e.emulators.clone())
            .unwrap_or_default();

        let merged_persisted =
            Self::merge_persisted_achievements(&game_meta.unlocked_achievements, &live_unlocked);
        if merged_persisted != game_meta.unlocked_achievements && !live_unlocked.is_empty() {
            game_meta.unlocked_achievements = merged_persisted.clone();
            if game_meta.steam_appid.is_none() {
                game_meta.steam_appid = Some(appid.clone());
            }
            let _ = self.update_work_type_metadata(
                "system",
                work_id,
                Some(TypeSpecificMetadata::Game(game_meta)),
            );
        }

        let unlocked: Vec<UnlockedAchievement> = merged_persisted
            .into_iter()
            .map(|p| UnlockedAchievement {
                api_name: p.api_name,
                unlock_time: p.unlock_time,
                source: if p.source.trim().is_empty() {
                    "vault_backup".to_string()
                } else {
                    p.source
                },
            })
            .collect();

        for u in &unlocked {
            if !u.source.trim().is_empty() && !sources.contains(&u.source) {
                sources.push(u.source.clone());
            }
        }

        if schema.is_none() && unlocked.is_empty() {
            return Ok(None);
        }

        let items = resolve_achievements(&unlocked, schema.as_ref());
        let unlocked_count = items.iter().filter(|a| a.achieved).count();
        let total_count = schema
            .as_ref()
            .map(|s| s.total_count)
            .filter(|&c| c > 0)
            .unwrap_or(items.len());
        let game_name = schema
            .and_then(|s| s.game_name)
            .or_else(|| Some(entity.title));

        Ok(Some(WorkAchievementStatus {
            appid,
            game_name,
            unlocked_count,
            total_count,
            sources,
            items,
        }))
    }

    pub fn record_unlocked_achievement_for_appid(
        &self,
        actor: &str,
        appid: &str,
        unlocked_count: usize,
        total_count: Option<usize>,
        emu_sources: &[String],
    ) -> LoomaResult<Option<Entity>> {
        let Some(entity) = self.find_work_by_steam_appid(appid)? else {
            return Ok(None);
        };
        let mut game_meta = match entity.as_work_metadata().and_then(|m| m.type_metadata) {
            Some(TypeSpecificMetadata::Game(existing)) => existing,
            _ => GameSpecificMeta::default(),
        };
        let live_unlocked = scan_offline_steam_emulators()
            .into_iter()
            .find(|e| e.appid == appid)
            .map(|e| e.achievements)
            .unwrap_or_default();
        let merged_persisted =
            Self::merge_persisted_achievements(&game_meta.unlocked_achievements, &live_unlocked);
        let effective_unlocked_count = unlocked_count.max(merged_persisted.len());
        let entity = if (merged_persisted != game_meta.unlocked_achievements && !live_unlocked.is_empty())
            || game_meta.steam_appid.as_deref() != Some(appid)
        {
            game_meta.unlocked_achievements = merged_persisted;
            if game_meta.steam_appid.is_none() {
                game_meta.steam_appid = Some(appid.to_string());
            }
            self.update_work_type_metadata(actor, &entity.id, Some(TypeSpecificMetadata::Game(game_meta)))?
        } else {
            entity
        };

        let now = Utc::now();
        let existing = self.get_game_activity("pc_emu", "offline_emu", appid)?;
        let (rec_id, peak_seen, first_played) = match existing {
            Some(prev) => (prev.id, prev.peak_seen_seconds, prev.first_played_at),
            None => (
                format!("act_{}", &Uuid::new_v4().to_string()[..8]),
                0,
                Some(now),
            ),
        };
        let total_str = total_count
            .map(|t| t.to_string())
            .unwrap_or_else(|| "?".to_string());
        let label = if emu_sources.is_empty() {
            format!("离线成就 {}/{}", effective_unlocked_count, total_str)
        } else {
            format!(
                "离线成就 {}/{} ({})",
                effective_unlocked_count,
                total_str,
                emu_sources.join("+")
            )
        };

        self.upsert_game_activity(&GameActivityRecord {
            id: rec_id,
            work_id: entity.id.clone(),
            provider: "pc_emu".to_string(),
            source_key: "offline_emu".to_string(),
            external_id: appid.to_string(),
            source_label: Some(label),
            title_hint: Some(entity.title.clone()),
            playtime_seconds: 0,
            peak_seen_seconds: peak_seen,
            launch_count: None,
            first_played_at: first_played,
            last_played_at: Some(now),
            source_exported_at: None,
            last_import_sha256: None,
            updated_at: now,
        })?;

        let should_update_progress = match entity.as_work_metadata().and_then(|m| m.progress) {
            None => true,
            Some(p) => p.position == 0.0 || p.unit.as_deref() == Some("成就"),
        };
        if should_update_progress {
            let _ = self.update_work_progress(
                actor,
                &entity.id,
                effective_unlocked_count as f64,
                Some(ProgressPositionType::Custom("achievement".to_string())),
                total_count.map(|t| t as f64),
                Some("成就".to_string()),
            );
        }

        Ok(Some(entity))
    }

    pub fn preview_switch_import(
        &self,
        json_content: &str,
        user_id: Option<&str>,
    ) -> LoomaResult<SwitchImportPreview> {
        if json_content.len() > 50 * 1024 * 1024 {
            return Err(LoomaError::Validation("JSON file is too large (exceeds 50MB limit)".to_string()));
        }

        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(json_content.as_bytes());
        let file_sha256 = format!("{:x}", hasher.finalize());

        let export: NxActivityLogExport = serde_json::from_str(json_content)
            .map_err(|e| LoomaError::Validation(format!("Invalid NX Activity Log JSON: {e}")))?;

        if export.users.is_empty() {
            return Err(LoomaError::Validation("No user profiles found in export".to_string()));
        }

        let profiles: Vec<SwitchProfilePreview> = export
            .users
            .iter()
            .map(|u| SwitchProfilePreview {
                user_id: u.id.trim().to_lowercase(),
                user_name: u.name.clone().unwrap_or_else(|| "Unknown".to_string()),
                title_count: u.titles.len(),
            })
            .collect();

        let selected_user = if let Some(uid) = user_id {
            let norm = uid.trim().to_lowercase();
            export
                .users
                .iter()
                .find(|u| u.id.trim().to_lowercase() == norm)
                .ok_or_else(|| LoomaError::NotFound(format!("Profile '{uid}' not found in export")))?
        } else {
            &export.users[0]
        };

        let selected_user_id = selected_user.id.trim().to_lowercase();
        let selected_user_name = selected_user.name.clone().unwrap_or_else(|| "Unknown".to_string());

        let existing_works = self.search_works(None, None, None).unwrap_or_default();

        let mut games = Vec::new();
        let mut new_games_count = 0;
        let mut matched_games_count = 0;
        let mut warning_count = 0;

        for t in &selected_user.titles {
            let external_id = t.id.trim().to_lowercase();
            if external_id.is_empty() {
                continue;
            }
            let title_name = t.name.clone().unwrap_or_else(|| external_id.clone());
            let summary = t.summary.as_ref();
            let playtime_seconds = summary.and_then(|s| s.playtime).unwrap_or(0);
            let playtime_hours = (playtime_seconds as f64) / 3600.0;
            let launches = summary.and_then(|s| s.launches);

            let first_played_at = summary
                .and_then(|s| s.first_played)
                .and_then(|ts| if ts > 0 { chrono::DateTime::from_timestamp(ts, 0) } else { None });
            let last_played_at = summary
                .and_then(|s| s.last_played)
                .and_then(|ts| if ts > 0 { chrono::DateTime::from_timestamp(ts, 0) } else { None });

            let existing_record = self.get_game_activity("switch_nx", &selected_user_id, &external_id)?;

            let mut is_time_decreased = false;
            let mut is_duplicate_snapshot = false;
            let mut warning = None;

            let (
                match_status,
                matched_work_id,
                matched_work_title,
                existing_playtime_seconds,
                existing_peak_seconds,
            ) = if let Some(existing) = existing_record {
                let work_title = self.get_entity(&existing.work_id).ok().flatten().map(|e| e.title);

                if playtime_seconds < existing.playtime_seconds {
                    is_time_decreased = true;
                    warning = Some(format!(
                        "游玩时长较上次减少 ({:.1}h -> {:.1}h)，历史峰值 {:.1}h",
                        existing.playtime_hours(),
                        playtime_hours,
                        (existing.peak_seen_seconds as f64) / 3600.0
                    ));
                } else if playtime_seconds == existing.playtime_seconds
                    && existing.last_import_sha256.as_deref() == Some(&file_sha256)
                {
                    is_duplicate_snapshot = true;
                    warning = Some("与先前导入的快照完全一致".to_string());
                } else if let (Some(exp_ts), Some(prev_exp)) = (export.export_timestamp, existing.source_exported_at) {
                    if exp_ts < prev_exp {
                        warning = Some("导出时间早于已保存记录的导出时间".to_string());
                    }
                }

                matched_games_count += 1;
                (
                    SwitchGameMatchStatus::ExactMapped,
                    Some(existing.work_id),
                    work_title,
                    Some(existing.playtime_seconds),
                    Some(existing.peak_seen_seconds),
                )
            } else {
                let all_acts = self.list_all_game_activities().unwrap_or_default();
                let norm_title = title_name.trim().to_lowercase();
                let candidate = existing_works.iter().find(|w| {
                    // Never auto-match a PC-only work when importing Switch games
                    let plats = self.resolve_work_platform_bucket(w, &all_acts);
                    if plats.contains("pc") && !plats.contains("switch") {
                        return false;
                    }
                    if w.title.trim().to_lowercase() == norm_title {
                        return true;
                    }
                    if let Some(meta) = w.as_work_metadata() {
                        if meta.aliases.iter().any(|a| a.trim().to_lowercase() == norm_title) {
                            return true;
                        }
                    }
                    false
                });

                if let Some(w) = candidate {
                    matched_games_count += 1;
                    (
                        SwitchGameMatchStatus::SuggestedMatch,
                        Some(w.id.clone()),
                        Some(w.title.clone()),
                        None,
                        None,
                    )
                } else {
                    new_games_count += 1;
                    (
                        SwitchGameMatchStatus::NewGame,
                        None,
                        None,
                        None,
                        None,
                    )
                }
            };

            if warning.is_some() {
                warning_count += 1;
            }

            games.push(SwitchGameCandidatePreview {
                external_id,
                title_name,
                playtime_seconds,
                playtime_hours,
                launches,
                first_played_at,
                last_played_at,
                match_status,
                matched_work_id,
                matched_work_title,
                existing_playtime_seconds,
                existing_peak_seconds,
                is_time_decreased,
                is_duplicate_snapshot,
                warning,
            });
        }

        let total_games = games.len();
        Ok(SwitchImportPreview {
            file_sha256,
            export_timestamp: export.export_timestamp,
            export_version: export.export_version,
            profiles,
            selected_user_id,
            selected_user_name,
            games,
            total_games,
            new_games_count,
            matched_games_count,
            warning_count,
        })
    }

    pub fn commit_switch_import(
        &self,
        actor: &str,
        decision: &SwitchImportDecision,
    ) -> LoomaResult<SwitchImportOutcome> {
        let outcome = self.repo.commit_switch_import(actor, decision)?;
        self.emit_event(
            actor,
            DomainEvent::GameActivityImported {
                count: outcome.imported_records,
                provider: "switch_nx".to_string(),
            },
        );
        Ok(outcome)
    }

    pub fn list_experience_links(&self, experience_id: &str) -> LoomaResult<Vec<ExperienceLink>> {
        self.repo.list_experience_links(experience_id)
    }

    pub fn add_experience_link(
        &self,
        actor: &str,
        link: &ExperienceLink,
    ) -> LoomaResult<()> {
        link.validate()?;
        self.repo.add_experience_link(link)?;
        self.record_audit(
            actor,
            "experience.link",
            "experience",
            &link.experience_id,
            "success",
            json!({ "linked_type": link.linked_type, "linked_id": link.linked_id }),
        )?;
        Ok(())
    }

    pub fn remove_experience_link(
        &self,
        actor: &str,
        experience_id: &str,
        linked_type: &str,
        linked_id: &str,
    ) -> LoomaResult<bool> {
        let removed = self.repo.remove_experience_link(experience_id, linked_type, linked_id)?;
        if removed {
            self.record_audit(
                actor,
                "experience.unlink",
                "experience",
                experience_id,
                "success",
                json!({ "linked_type": linked_type, "linked_id": linked_id }),
            )?;
        }
        Ok(removed)
    }

    // ==========================================
    // SourceRoot & Reference Lifecycle Facade
    // ==========================================

    pub fn create_source_root(
        &self,
        actor: &str,
        label: &str,
        path: &str,
    ) -> LoomaResult<SourceRoot> {
        let norm_path = normalize_directory_path(path);
        let root = SourceRoot::new(uuid::Uuid::new_v4().to_string(), label, norm_path);
        let created = self.repo.create_source_root(&root)?;
        self.record_audit(
            actor,
            "sourceroot.create",
            "source_root",
            &created.id,
            "success",
            json!({ "label": created.label, "path": created.path }),
        )?;
        self.event_bus.publish(crate::events::EventEnvelope::new(
            actor,
            crate::events::DomainEvent::SourceRootCreated {
                id: created.id.clone(),
                path: created.path.clone(),
            },
        ));
        Ok(created)
    }

    pub fn get_source_root(&self, id: &str) -> LoomaResult<Option<SourceRoot>> {
        self.repo.get_source_root(id)
    }

    pub fn list_source_roots(&self) -> LoomaResult<Vec<SourceRoot>> {
        self.repo.list_source_roots()
    }

    pub fn rebind_source_root(
        &self,
        actor: &str,
        id: &str,
        new_path: &str,
    ) -> LoomaResult<SourceRoot> {
        let norm_path = normalize_directory_path(new_path);
        let existing = self
            .repo
            .get_source_root(id)?
            .ok_or_else(|| LoomaError::NotFound(format!("SourceRoot '{id}' not found")))?;
        let old_path = existing.path.clone();

        let rebound = self.repo.rebind_source_root(id, &norm_path)?;
        self.record_audit(
            actor,
            "sourceroot.rebind",
            "source_root",
            id,
            "success",
            json!({ "old_path": old_path, "new_path": norm_path }),
        )?;
        self.event_bus.publish(crate::events::EventEnvelope::new(
            actor,
            crate::events::DomainEvent::SourceRootRebound {
                id: id.to_string(),
                old_path,
                new_path: norm_path,
            },
        ));
        Ok(rebound)
    }

    pub fn inspect_source_root(&self, id: &str) -> LoomaResult<SourceRootInspection> {
        self.repo.inspect_source_root(id)
    }

    pub fn archive_asset(&self, actor: &str, asset_id: &str) -> LoomaResult<()> {
        self.repo.archive_asset(asset_id)?;
        self.record_audit(
            actor,
            "asset.archive",
            "asset",
            asset_id,
            "success",
            json!({}),
        )?;
        self.event_bus.publish(crate::events::EventEnvelope::new(
            actor,
            crate::events::DomainEvent::AssetArchived {
                id: asset_id.to_string(),
            },
        ));
        Ok(())
    }

    pub fn unarchive_asset(&self, actor: &str, asset_id: &str) -> LoomaResult<()> {
        self.repo.unarchive_asset(asset_id)?;
        self.record_audit(
            actor,
            "asset.unarchive",
            "asset",
            asset_id,
            "success",
            json!({}),
        )?;
        self.event_bus.publish(crate::events::EventEnvelope::new(
            actor,
            crate::events::DomainEvent::AssetUnarchived {
                id: asset_id.to_string(),
            },
        ));
        Ok(())
    }

    pub fn untrack_asset(&self, actor: &str, asset_id: &str, reason: Option<&str>) -> LoomaResult<()> {
        self.repo.untrack_asset(asset_id, reason)?;
        self.record_audit(
            actor,
            "asset.untrack",
            "asset",
            asset_id,
            "success",
            json!({ "reason": reason }),
        )?;
        self.event_bus.publish(crate::events::EventEnvelope::new(
            actor,
            crate::events::DomainEvent::AssetUntracked {
                id: asset_id.to_string(),
                reason: reason.map(|s| s.to_string()),
            },
        ));
        Ok(())
    }

    pub fn resume_tracking(&self, actor: &str, asset_id: &str) -> LoomaResult<()> {
        self.repo.resume_tracking(asset_id)?;
        self.record_audit(
            actor,
            "asset.resume_tracking",
            "asset",
            asset_id,
            "success",
            json!({}),
        )?;
        self.event_bus.publish(crate::events::EventEnvelope::new(
            actor,
            crate::events::DomainEvent::AssetTrackingResumed {
                id: asset_id.to_string(),
            },
        ));
        Ok(())
    }

    pub fn get_asset_lifecycle(&self, asset_id: &str) -> LoomaResult<Option<AssetLifecycle>> {
        self.repo.get_asset_lifecycle(asset_id)
    }

    pub fn list_suppressions(&self, root_id: Option<&str>) -> LoomaResult<Vec<AssetScanSuppression>> {
        self.repo.list_suppressions(root_id)
    }

    pub fn is_asset_suppressed(&self, root_id: &str, relative_path: &str) -> LoomaResult<bool> {
        self.repo.is_asset_suppressed(root_id, relative_path)
    }

    pub fn add_suppression(&self, root_id: &str, relative_path: &str, reason: Option<&str>) -> LoomaResult<()> {
        self.repo.add_suppression(root_id, relative_path, reason)
    }

    /// Retrieve or generate an on-demand, bounded WebP thumbnail for an image asset.
    /// Results are persisted in `.looma/cache/thumbnails/<asset_id>_w<max_dimension>.webp`.
    /// The generated thumbnail is written atomically via a tempfile to prevent corrupt cache on cancellation.
    pub fn get_asset_thumbnail(
        &self,
        asset_id: &str,
        max_dimension: u32,
    ) -> LoomaResult<Option<ThumbnailResult>> {
        let asset = match self.get_asset(asset_id)? {
            Some(a) => a,
            None => return Ok(None),
        };

        if asset.kind != AssetKind::Image {
            return Ok(None);
        }

        let source_path_str = match &asset.path {
            Some(p) => p,
            None => return Ok(None),
        };

        let vault_info = self.get_vault_info()?;
        let source_path_buf = if std::path::Path::new(source_path_str).is_absolute() && std::path::Path::new(source_path_str).exists() {
            std::path::PathBuf::from(source_path_str)
        } else {
            let candidate = vault_info.vault_path.join(source_path_str);
            if candidate.exists() {
                candidate
            } else if vault_info.vault_path.as_os_str() == ":memory:" {
                let fname = std::path::Path::new(source_path_str).file_name().unwrap_or_default();
                std::env::temp_dir().join("looma_test_media").join("covers").join(fname)
            } else {
                std::path::PathBuf::from(source_path_str)
            }
        };

        if !source_path_buf.exists() {
            return Ok(None);
        }
        let source_path = &source_path_buf;

        // Bounded safety: if file is larger than 100MB, avoid synchronous full-image memory spikes
        if let Ok(meta) = source_path.metadata() {
            if meta.len() > 100 * 1024 * 1024 {
                return Err(LoomaError::Validation(format!(
                    "Image file size ({} MB) exceeds safety threshold of 100MB for thumbnail generation",
                    meta.len() / (1024 * 1024)
                )));
            }
        }

        let vault_info = self.get_vault_info()?;
        let cache_dir = if vault_info.vault_path.as_os_str() == ":memory:" {
            std::env::temp_dir().join("looma_test_cache").join("thumbnails")
        } else {
            vault_info.vault_path.join(".looma").join("cache").join("thumbnails")
        };
        std::fs::create_dir_all(&cache_dir)?;

        let cache_file_name = format!("{}_w{}.webp", asset.id, max_dimension);
        let cache_path = cache_dir.join(cache_file_name);

        let mut needs_generation = true;
        if cache_path.exists() {
            if let (Ok(meta_src), Ok(meta_cache)) = (source_path.metadata(), cache_path.metadata()) {
                if let (Ok(mtime_src), Ok(mtime_cache)) = (meta_src.modified(), meta_cache.modified()) {
                    if mtime_cache >= mtime_src && meta_cache.len() > 0 {
                        needs_generation = false;
                    }
                }
            }
        }

        let is_newly_generated = needs_generation;
        if needs_generation {
            let _guard = ThumbnailThrottleGuard::acquire();

            let reader = image::ImageReader::open(source_path)
                .map_err(|e| LoomaError::Io(std::io::Error::new(std::io::ErrorKind::Other, format!("Failed to open image {}: {}", source_path.display(), e))))?
                .with_guessed_format()
                .map_err(|e| LoomaError::Io(std::io::Error::new(std::io::ErrorKind::Other, format!("Failed to guess format: {}", e))))?;

            // Bounded safety: Check header dimensions before full decompression
            if let Ok((width, height)) = reader.into_dimensions() {
                let megapixels = (width as u64) * (height as u64);
                if megapixels > 64_000_000 {
                    return Err(LoomaError::Validation(format!(
                        "Image resolution ({}x{} = {} MP) exceeds safety threshold of 64 MP",
                        width, height, megapixels / 1_000_000
                    )));
                }
            }

            let reader = image::ImageReader::open(source_path)
                .map_err(|e| LoomaError::Io(std::io::Error::new(std::io::ErrorKind::Other, format!("Failed to open image {}: {}", source_path.display(), e))))?
                .with_guessed_format()
                .map_err(|e| LoomaError::Io(std::io::Error::new(std::io::ErrorKind::Other, format!("Failed to guess format: {}", e))))?;

            let img = reader.decode()
                .map_err(|e| LoomaError::Validation(format!("Failed to decode image: {}", e)))?;

            let thumb = img.thumbnail(max_dimension, max_dimension);

            let tmp_path = cache_dir.join(format!("{}.tmp", uuid::Uuid::new_v4()));
            thumb.save_with_format(&tmp_path, image::ImageFormat::WebP)
                .map_err(|e| LoomaError::Io(std::io::Error::new(std::io::ErrorKind::Other, format!("Failed to encode/save webp thumbnail: {}", e))))?;

            let _ = std::fs::remove_file(&cache_path);
            std::fs::rename(&tmp_path, &cache_path)
                .map_err(|e| LoomaError::Io(std::io::Error::new(std::io::ErrorKind::Other, format!("Failed to finalize thumbnail file: {}", e))))?;
        }

        let thumb_bytes = std::fs::read(&cache_path)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&thumb_bytes);
        let data_url = format!("data:image/webp;base64,{}", b64);

        Ok(Some(ThumbnailResult {
            asset_id: asset_id.to_string(),
            cache_path: cache_path.to_string_lossy().to_string(),
            data_url,
            is_newly_generated,
        }))
    }

    /// Return statistics on thumbnail cache usage (file count, total size, directory).
    pub fn get_thumbnail_cache_stats(&self) -> LoomaResult<ThumbnailCacheStats> {
        let vault_info = self.get_vault_info()?;
        let cache_dir = if vault_info.vault_path.as_os_str() == ":memory:" {
            std::env::temp_dir().join("looma_test_cache").join("thumbnails")
        } else {
            vault_info.vault_path.join(".looma").join("cache").join("thumbnails")
        };

        if !cache_dir.exists() {
            return Ok(ThumbnailCacheStats {
                file_count: 0,
                total_bytes: 0,
                cache_dir: cache_dir.to_string_lossy().to_string(),
            });
        }

        let mut file_count = 0;
        let mut total_bytes = 0;
        if let Ok(entries) = std::fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        file_count += 1;
                        total_bytes += meta.len();
                    }
                }
            }
        }

        Ok(ThumbnailCacheStats {
            file_count,
            total_bytes,
            cache_dir: cache_dir.to_string_lossy().to_string(),
        })
    }

    /// Clear all cached thumbnail files and return count of removed files.
    pub fn clear_thumbnail_cache(&self) -> LoomaResult<usize> {
        let vault_info = self.get_vault_info()?;
        let cache_dir = if vault_info.vault_path.as_os_str() == ":memory:" {
            std::env::temp_dir().join("looma_test_cache").join("thumbnails")
        } else {
            vault_info.vault_path.join(".looma").join("cache").join("thumbnails")
        };

        if !cache_dir.exists() {
            return Ok(0);
        }

        let mut removed = 0;
        if let Ok(entries) = std::fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        if std::fs::remove_file(entry.path()).is_ok() {
                            removed += 1;
                        }
                    }
                }
            }
        }

        Ok(removed)
    }
}

impl AssetService for LoomaCore {
    fn list_assets(&self, limit: usize, offset: usize) -> LoomaResult<Vec<Asset>> {
        self.repo.list_assets(limit, offset)
    }

    fn query_assets(&self, filter: &AssetFilter) -> LoomaResult<Vec<Asset>> {
        self.repo.query_assets(filter)
    }

    fn get_asset_by_id(&self, id: &str) -> LoomaResult<Option<Asset>> {
        self.repo.get_asset_by_id(id)
    }

    fn get_asset_by_path(&self, path: &str) -> LoomaResult<Option<Asset>> {
        self.repo.get_asset_by_path(path)
    }

    fn list_assets_by_prefix(&self, prefix: &str) -> LoomaResult<Vec<Asset>> {
        self.repo.list_assets_by_prefix(prefix)
    }

    fn upsert_asset(&self, asset: &Asset) -> LoomaResult<()> {
        self.repo.upsert_asset(asset)
    }

    fn delete_asset(&self, id: &str) -> LoomaResult<bool> {
        self.repo.delete_asset(id)
    }

    fn count_assets(&self) -> LoomaResult<u64> {
        self.repo.count_assets()
    }

    fn count_assets_with_filter(&self, filter: &AssetFilter) -> LoomaResult<u64> {
        self.repo.count_assets_with_filter(filter)
    }
}

impl SearchService for LoomaCore {
    fn search_vault(&self, query: &str, category: Option<&str>, limit: usize) -> LoomaResult<VaultSearchResults> {
        self.repo.search_vault(query, category, limit)
    }
}

#[cfg(test)]
mod cover_matching_tests {
    use super::*;

    #[test]
    fn test_titles_reasonably_match_precision_and_recall() {
        assert!(LoomaCore::titles_reasonably_match(
            "年上彼女2",
            &["Toshiue Kanojo 2", "年上彼女２"]
        ));
        assert!(LoomaCore::titles_reasonably_match(
            "圣罗的甜蜜侍奉",
            &["为主人献上圣罗的甜蜜侍奉"]
        ));
        assert!(LoomaCore::titles_reasonably_match(
            "COVEN AND LABYRINTH OF REFRAIN",
            &["Labyrinth of Refrain: Coven of Dusk"]
        ));
        assert!(LoomaCore::titles_reasonably_match(
            "サクラノ詩",
            &["Sakura no Uta", "サクラノ詩－櫻の森の上を舞う－"]
        ));

        // Reject unrelated fuzzy Bangumi matches
        assert!(!LoomaCore::titles_reasonably_match(
            "姐姐妹妹想要扭曲我的性癖",
            &["山賊クエスト外伝「山賊騎士団と血の婚礼(The Bloody Wedding)」【単体版】"]
        ));
        assert!(!LoomaCore::titles_reasonably_match(
            "双子的恋情无法看透",
            &["100日公主◆美男宫殿现代乐章"]
        ));
        assert!(!LoomaCore::titles_reasonably_match(
            "恋爱初邂逅fd",
            &["花鸟风月 ～坠入爱河的花园之姬～"]
        ));
    }

    #[test]
    fn test_strip_tilde_and_edition_suffix() {
        assert_eq!(
            LoomaCore::strip_tilde_and_edition_suffix("サクラノ詩 ~櫻の森の上を舞う~ 10th Anniversary Edition"),
            "サクラノ詩"
        );
        assert_eq!(
            LoomaCore::strip_tilde_and_edition_suffix("仙剑奇侠传Classic98"),
            "仙剑奇侠传"
        );
    }

    #[test]
    fn test_parse_hikarinagi_search_hits() {
        let sample = serde_json::json!({
            "mode": "typed",
            "list": {
                "items": [
                    {
                        "type": "manga",
                        "id": 44,
                        "title": "迷宫饭",
                        "subtitle": "已完结 2015",
                        "cover": {
                            "src": "images/3f5c7e0b-48cb-4f93-9f59-71b42f86d43a.webp"
                        }
                    },
                    {
                        "type": "galgame",
                        "id": 999,
                        "title": "Ignore Non Manga",
                        "cover": { "src": "images/x.webp" }
                    }
                ]
            }
        });
        let hits = LoomaCore::parse_hikarinagi_search_hits(&sample);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "44");
        assert_eq!(hits[0].1, "迷宫饭");
        assert_eq!(hits[0].2, "已完结 2015");
        assert_eq!(
            hits[0].3,
            "https://imagesp.yurari.moe/images/3f5c7e0b-48cb-4f93-9f59-71b42f86d43a.webp?w=600&q=86&f=jpeg"
        );

        let instant_sample = serde_json::json!({
            "success": true,
            "data": {
                "groups": [
                    {
                        "type": "manga",
                        "items": [
                            {
                                "type": "manga",
                                "id": 6200,
                                "title": "怪兽8号",
                                "subtitle": "已完结 2020",
                                "cover": { "src": "https://imagesp.yurari.moe/images/test.webp" }
                            }
                        ]
                    }
                ]
            }
        });
        let instant_hits = LoomaCore::parse_hikarinagi_search_hits(&instant_sample);
        assert_eq!(instant_hits.len(), 1);
        assert_eq!(instant_hits[0].0, "6200");
        assert_eq!(instant_hits[0].3, "https://imagesp.yurari.moe/images/test.webp");
    }

    #[test]
    fn test_parse_kuaikan_search_hits() {
        let sample = serde_json::json!({
            "code": 200,
            "data": {
                "hit": [
                    {
                        "id": 22985,
                        "title": "地球第一剑",
                        "vertical_image_url": "https://hs1-f2.v3mh.com/image/240514/jguyDxKHC.webp-w320.w",
                        "comics_count": 260
                    }
                ]
            }
        });
        let hits = LoomaCore::parse_kuaikan_search_hits(&sample);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "22985");
        assert_eq!(hits[0].1, "地球第一剑");
        assert_eq!(hits[0].2, "共 260 话");
    }
}
