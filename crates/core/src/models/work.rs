use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{Asset, Collection, Entity, ExperienceEntry, ExternalReference, Memory, Relation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkType {
    Anime,
    Manga,
    Game,
    Movie,
    TvSeries,
    Music,
    Album,
    Book,
    Novel,
    Documentary,
    #[serde(other)]
    Other,
}

impl WorkType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Anime => "anime",
            Self::Manga => "manga",
            Self::Game => "game",
            Self::Movie => "movie",
            Self::TvSeries => "tv_series",
            Self::Music => "music",
            Self::Album => "album",
            Self::Book => "book",
            Self::Novel => "novel",
            Self::Documentary => "documentary",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "anime" => Self::Anime,
            "manga" => Self::Manga,
            "game" => Self::Game,
            "movie" => Self::Movie,
            "tv_series" | "tv" | "series" => Self::TvSeries,
            "music" | "song" => Self::Music,
            "album" => Self::Album,
            "book" => Self::Book,
            "novel" => Self::Novel,
            "documentary" => Self::Documentary,
            _ => Self::Other,
        }
    }
}

impl Default for WorkType {
    fn default() -> Self {
        Self::Other
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    Planned,
    InProgress,
    Completed,
    Paused,
    Dropped,
    Revisit,
    Archived,
    #[serde(other)]
    Unknown,
}

impl RecordStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Paused => "paused",
            Self::Dropped => "dropped",
            Self::Revisit => "revisit",
            Self::Archived => "archived",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "planned" | "plan" | "wishlist" => Self::Planned,
            "in_progress" | "watching" | "playing" | "reading" | "ongoing" => Self::InProgress,
            "completed" | "done" | "finished" => Self::Completed,
            "paused" | "on_hold" => Self::Paused,
            "dropped" | "abandoned" => Self::Dropped,
            "revisit" | "rewatch" | "replay" => Self::Revisit,
            "archived" | "archive" => Self::Archived,
            _ => Self::Unknown,
        }
    }
}

impl Default for RecordStatus {
    fn default() -> Self {
        Self::Unknown
    }
}

/// Standardized relation vocabularies across Personal Records
pub mod relation_types {
    pub const CREATED_BY: &str = "created_by";
    pub const CREATED: &str = "created";
    pub const PERFORMED_BY: &str = "performed_by";
    pub const DEVELOPED_BY: &str = "developed_by";
    pub const PUBLISHED_BY: &str = "published_by";
    pub const ADAPTATION_OF: &str = "adaptation_of";
    pub const SEQUEL_OF: &str = "sequel_of";
    pub const PREQUEL_OF: &str = "prequel_of";
    pub const PART_OF: &str = "part_of";
    pub const SPIN_OFF_OF: &str = "spin_off_of";
    pub const REMAKE_OF: &str = "remake_of";
    pub const BASED_ON: &str = "based_on";
    pub const RELATED_TO: &str = "related_to";
    pub const INSPIRED_BY: &str = "inspired_by";
    pub const FEATURES: &str = "features";
    pub const REFERENCED_BY: &str = "referenced_by";
    pub const ATTACHES: &str = "attaches";
}

/// Type of position for tracking consumption progress
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressPositionType {
    Episode,
    Chapter,
    Page,
    Minute,
    Percentage,
    Custom(String),
}

impl ProgressPositionType {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Episode => "episode",
            Self::Chapter => "chapter",
            Self::Page => "page",
            Self::Minute => "minute",
            Self::Percentage => "percentage",
            Self::Custom(s) => s.as_str(),
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "episode" | "ep" => Self::Episode,
            "chapter" | "ch" => Self::Chapter,
            "page" | "p" => Self::Page,
            "minute" | "min" => Self::Minute,
            "percentage" | "percent" | "%" => Self::Percentage,
            other => Self::Custom(other.to_string()),
        }
    }
}

impl Default for ProgressPositionType {
    fn default() -> Self {
        Self::Episode
    }
}

/// Consumption progress of a personal work (episodes, chapters, pages, etc.)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkProgress {
    pub position: f64,
    pub position_type: ProgressPositionType,
    pub total_positions: Option<f64>,
    pub unit: Option<String>,
    pub updated_at: chrono::DateTime<Utc>,
}

/// Type-specific metadata overlays for personal cultural works.
/// Zero-breaking schema: stored safely in `properties_json.work.type_metadata` without adding dedicated tables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypeSpecificMetadata {
    Game(GameSpecificMeta),
    Anime(AnimeSpecificMeta),
    Manga(MangaSpecificMeta),
    Book(BookSpecificMeta),
    Movie(MovieSpecificMeta),
    TvSeries(TvSeriesSpecificMeta),
    Music(MusicSpecificMeta),
    Custom(serde_json::Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PersistedAchievementUnlock {
    pub api_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_time: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GameSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub developer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_appid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlocked_achievements: Vec<PersistedAchievementUnlock>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AnimeSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_episodes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anime_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broadcast_day: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MangaSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_volumes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_chapters: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub magazine: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BookSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isbn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pages: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MovieSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_minutes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub director: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TvSeriesSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_seasons: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_episodes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MusicSpecificMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_number: Option<u32>,
}

/// Strongly-typed view of a Work entity (stored transparently in Entity.properties)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkMetadata {
    pub work_type: WorkType,
    pub status: RecordStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_year: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_asset_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<WorkProgress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_metadata: Option<TypeSpecificMetadata>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

impl Default for WorkMetadata {
    fn default() -> Self {
        Self {
            work_type: WorkType::Other,
            status: RecordStatus::Planned,
            original_title: None,
            release_year: None,
            start_date: None,
            end_date: None,
            cover_asset_id: None,
            rating: None,
            progress: None,
            type_metadata: None,
            aliases: Vec::new(),
        }
    }
}

impl Entity {
    /// Create a new Entity representing an entertainment or cultural Work (Anime, Game, Movie, Book, etc.)
    pub fn new_work(
        title: &str,
        work_type: WorkType,
        status: RecordStatus,
        original_title: Option<String>,
        description: Option<String>,
    ) -> Self {
        let meta = WorkMetadata {
            work_type,
            status,
            original_title,
            release_year: None,
            start_date: None,
            end_date: None,
            cover_asset_id: None,
            rating: None,
            progress: None,
            type_metadata: None,
            aliases: Vec::new(),
        };

        Self {
            id: format!("work_{}", &Uuid::new_v4().to_string()[..8]),
            entity_type: work_type.as_str().to_string(),
            title: title.to_string(),
            description,
            properties: json!({
                "work": meta,
                "domain": "work",
                "status": status.as_str(),
                "work_type": work_type.as_str(),
            }),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    /// Attach initial progress to this work
    pub fn with_progress(mut self, progress: WorkProgress) -> Self {
        if let Some(obj) = self.properties.as_object_mut() {
            if let Some(work_val) = obj.get_mut("work") {
                if let Some(work_obj) = work_val.as_object_mut() {
                    work_obj.insert("progress".to_string(), json!(progress));
                }
            }
            obj.insert("progress".to_string(), json!(progress));
        }
        self
    }

    /// Attach a cover asset ID to this work
    pub fn with_cover_asset(mut self, asset_id: &str) -> Self {
        self.set_cover_asset_id(Some(asset_id));
        self
    }

    /// Set or clear cover asset ID on work metadata
    pub fn set_cover_asset_id(&mut self, asset_id: Option<&str>) {
        if let Some(obj) = self.properties.as_object_mut() {
            if let Some(work_val) = obj.get_mut("work") {
                if let Some(work_obj) = work_val.as_object_mut() {
                    match asset_id {
                        Some(id) => {
                            work_obj.insert("cover_asset_id".to_string(), json!(id));
                        }
                        None => {
                            work_obj.remove("cover_asset_id");
                        }
                    }
                }
            }
            match asset_id {
                Some(id) => {
                    obj.insert("cover_asset_id".to_string(), json!(id));
                }
                None => {
                    obj.remove("cover_asset_id");
                }
            }
            self.updated_at = Utc::now();
        }
    }

    /// Create a new Entity representing a Person or Character
    pub fn new_person(name: &str, subtype: Option<&str>, description: Option<String>) -> Self {
        Self {
            id: format!("per_{}", &Uuid::new_v4().to_string()[..8]),
            entity_type: "person".to_string(),
            title: name.to_string(),
            description,
            properties: json!({
                "domain": "person",
                "subtype": subtype.unwrap_or("person"),
            }),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    /// Create a new Entity representing a Project
    pub fn new_project(title: &str, description: Option<String>) -> Self {
        Self {
            id: format!("proj_{}", &Uuid::new_v4().to_string()[..8]),
            entity_type: "project".to_string(),
            title: title.to_string(),
            description,
            properties: json!({
                "domain": "project",
                "status": "active",
            }),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    /// Extract Work metadata if this entity represents a work
    pub fn as_work_metadata(&self) -> Option<WorkMetadata> {
        if let Some(work_val) = self.properties.get("work") {
            if let Ok(meta) = serde_json::from_value::<WorkMetadata>(work_val.clone()) {
                return Some(meta);
            }
        }

        // Fallback: deduce from entity_type if it matches known work types
        let parsed_type = WorkType::parse(&self.entity_type);
        if parsed_type != WorkType::Other || self.entity_type == "other" || self.entity_type == "work" {
            let status = self.properties.get("status")
                .and_then(|v| v.as_str())
                .map(RecordStatus::parse)
                .unwrap_or_default();
            return Some(WorkMetadata {
                work_type: parsed_type,
                status,
                original_title: None,
                release_year: None,
                start_date: None,
                end_date: None,
                cover_asset_id: None,
                rating: None,
                progress: None,
                type_metadata: None,
                aliases: Vec::new(),
            });
        }

        None
    }

    /// Attach aliases to this work
    pub fn with_aliases(mut self, aliases: Vec<String>) -> Self {
        self.set_aliases(aliases);
        self
    }

    /// Set or update aliases on work metadata and properties (trimmed, deduplicated case-insensitively)
    pub fn set_aliases(&mut self, aliases: Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        let mut clean_aliases = Vec::new();
        for a in aliases {
            let trimmed = a.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lower = trimmed.to_lowercase();
            if seen.insert(lower) {
                clean_aliases.push(trimmed.to_string());
            }
        }

        if let Some(obj) = self.properties.as_object_mut() {
            if let Some(work_val) = obj.get_mut("work") {
                if let Some(work_obj) = work_val.as_object_mut() {
                    if clean_aliases.is_empty() {
                        work_obj.remove("aliases");
                    } else {
                        work_obj.insert("aliases".to_string(), json!(clean_aliases));
                    }
                }
            }
            if clean_aliases.is_empty() {
                obj.remove("aliases");
            } else {
                obj.insert("aliases".to_string(), json!(clean_aliases));
            }
            self.updated_at = Utc::now();
        }
    }

    /// Check if this work matches an alias query specifically
    pub fn matches_alias(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return false;
        }
        if let Some(meta) = self.as_work_metadata() {
            for alias in &meta.aliases {
                if alias.to_lowercase().contains(&q) {
                    return true;
                }
            }
        }
        false
    }

    /// Match entity against a search query across title, description, original_title, and aliases
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if self.title.to_lowercase().contains(&q) {
            return true;
        }
        if let Some(desc) = &self.description {
            if desc.to_lowercase().contains(&q) {
                return true;
            }
        }
        if let Some(meta) = self.as_work_metadata() {
            if let Some(orig) = &meta.original_title {
                if orig.to_lowercase().contains(&q) {
                    return true;
                }
            }
            for alias in &meta.aliases {
                if alias.to_lowercase().contains(&q) {
                    return true;
                }
            }
        }
        false
    }

    /// Attach type-specific metadata overlay to this work
    pub fn with_type_metadata(mut self, meta: TypeSpecificMetadata) -> Self {
        self.set_type_metadata(Some(meta));
        self
    }

    /// Set or clear type-specific metadata overlay on work entity
    pub fn set_type_metadata(&mut self, meta: Option<TypeSpecificMetadata>) {
        if let Some(obj) = self.properties.as_object_mut() {
            if let Some(work_val) = obj.get_mut("work") {
                if let Some(work_obj) = work_val.as_object_mut() {
                    match &meta {
                        Some(m) => {
                            work_obj.insert("type_metadata".to_string(), json!(m));
                        }
                        None => {
                            work_obj.remove("type_metadata");
                        }
                    }
                }
            }
            match &meta {
                Some(m) => {
                    obj.insert("type_metadata".to_string(), json!(m));
                }
                None => {
                    obj.remove("type_metadata");
                }
            }
            self.updated_at = Utc::now();
        }
    }
}

/// Fully aggregated unified digital footprint for a Work / Personal Record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkSummary {
    pub entity: Entity,
    pub work_metadata: Option<WorkMetadata>,
    pub relations: Vec<Relation>,
    pub linked_assets: Vec<Asset>,
    pub linked_memories: Vec<Memory>,
    pub linked_collections: Vec<Collection>,
    pub external_references: Vec<ExternalReference>,
    #[serde(default)]
    pub experiences: Vec<ExperienceEntry>,
}

/// Candidate artwork for a game work from online providers (Nlib Switch, Steam, etc.)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverCandidate {
    pub provider: String,
    pub title: String,
    pub image_url: String,
    pub aspect_ratio: String,
    pub description: Option<String>,
}

/// Statistics and titles resulting from a batch auto cover matching operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoMatchResult {
    pub matched_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub matched_titles: Vec<String>,
}

/// Live progress update streamed while batch auto cover matching runs in the background
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoMatchProgress {
    pub current: usize,
    pub total: usize,
    pub work_id: String,
    pub title: String,
    pub matched_count: usize,
    pub failed_count: usize,
    pub skipped_count: usize,
}

/// Status of the local or remote OpenAI-compatible AI service (e.g. Gemini reverse proxy on :8081)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiServiceStatus {
    pub online: bool,
    pub endpoint: String,
    pub model: String,
    pub latency_ms: Option<u64>,
    pub message: Option<String>,
}

/// Structural deduction for raw or messy game directory/title by AI
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiGameAnalysis {
    pub canonical_title: String,
    pub english_title: Option<String>,
    pub steam_appid: Option<String>,
    pub switch_title_id: Option<String>,
}

/// Machine-readable invariant violation code
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrityViolationCode {
    DuplicatePrimary,
    DuplicateRelation,
    InvalidAttachmentDirection,
    InvalidAttachmentKind,
    SelfRelation,
    MissingRelationEndpoint,
    DanglingAsset,
    DanglingReference,
    InvalidWorkMetadata,
    WorkNotFound,
    NotAWork,
    #[serde(other)]
    Unknown,
}

impl IntegrityViolationCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DuplicatePrimary => "duplicate_primary",
            Self::DuplicateRelation => "duplicate_relation",
            Self::InvalidAttachmentDirection => "invalid_attachment_direction",
            Self::InvalidAttachmentKind => "invalid_attachment_kind",
            Self::SelfRelation => "self_relation",
            Self::MissingRelationEndpoint => "missing_relation_endpoint",
            Self::DanglingAsset => "dangling_asset",
            Self::DanglingReference => "dangling_reference",
            Self::InvalidWorkMetadata => "invalid_work_metadata",
            Self::WorkNotFound => "work_not_found",
            Self::NotAWork => "not_a_work",
            Self::Unknown => "unknown",
        }
    }
}

/// Integrity violation item detected on a Work entity
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IntegrityViolation {
    pub code: IntegrityViolationCode,
    #[serde(default)]
    pub kind: String,
    pub message: String,
    pub entity_id: Option<String>,
    pub relation_id: Option<String>,
    pub reference_id: Option<String>,
}

impl IntegrityViolation {
    pub fn new(code: IntegrityViolationCode, message: impl Into<String>) -> Self {
        let msg = message.into();
        Self {
            code,
            kind: code.as_str().to_string(),
            message: msg,
            entity_id: None,
            relation_id: None,
            reference_id: None,
        }
    }

    pub fn with_context(
        code: IntegrityViolationCode,
        message: impl Into<String>,
        entity_id: Option<String>,
        relation_id: Option<String>,
        reference_id: Option<String>,
    ) -> Self {
        let msg = message.into();
        Self {
            code,
            kind: code.as_str().to_string(),
            message: msg,
            entity_id,
            relation_id,
            reference_id,
        }
    }
}

/// Integrity check report summarizing invariant checks for a Work entity
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IntegrityReport {
    pub valid: bool,
    pub violations: Vec<IntegrityViolation>,
    pub checked_relations: usize,
    pub checked_references: usize,
    pub checked_assets: usize,
}

impl IntegrityReport {
    pub fn ok(checked_relations: usize, checked_references: usize, checked_assets: usize) -> Self {
        Self {
            valid: true,
            violations: Vec::new(),
            checked_relations,
            checked_references,
            checked_assets,
        }
    }

    pub fn with_violations(
        violations: Vec<IntegrityViolation>,
        checked_relations: usize,
        checked_references: usize,
        checked_assets: usize,
    ) -> Self {
        let valid = violations.is_empty();
        Self {
            valid,
            violations,
            checked_relations,
            checked_references,
            checked_assets,
        }
    }
}

/// Action kind for repair preview
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairActionKind {
    DemoteDuplicatePrimary,
    RemoveDuplicateRelation,
    DetachInvalidAttachment,
    RemoveSelfRelation,
    InspectMissingEndpoint,
    InspectMissingEntity,
}

impl RepairActionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DemoteDuplicatePrimary => "demote_duplicate_primary",
            Self::RemoveDuplicateRelation => "remove_duplicate_relation",
            Self::DetachInvalidAttachment => "detach_invalid_attachment",
            Self::RemoveSelfRelation => "remove_self_relation",
            Self::InspectMissingEndpoint => "inspect_missing_endpoint",
            Self::InspectMissingEntity => "inspect_missing_entity",
        }
    }
}

/// Individual action in an integrity repair plan (preview representation)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IntegrityRepairAction {
    pub kind: RepairActionKind,
    pub description: String,
    pub target_id: String,
    pub details: serde_json::Value,
}

/// Machine-executable repair operation targeting a single, explicitly identified entity or relation
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IntegrityRepairOperation {
    RemoveDuplicateRelation {
        relation_id: String,
    },
    RemoveDuplicatePrimary {
        reference_id: String,
    },
    RemoveInvalidAttachment {
        relation_id: String,
    },
    RemoveSelfRelation {
        relation_id: String,
    },
}

impl IntegrityRepairOperation {
    pub fn target_id(&self) -> &str {
        match self {
            Self::RemoveDuplicateRelation { relation_id } => relation_id,
            Self::RemoveDuplicatePrimary { reference_id } => reference_id,
            Self::RemoveInvalidAttachment { relation_id } => relation_id,
            Self::RemoveSelfRelation { relation_id } => relation_id,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RemoveDuplicateRelation { .. } => "remove_duplicate_relation",
            Self::RemoveDuplicatePrimary { .. } => "remove_duplicate_primary",
            Self::RemoveInvalidAttachment { .. } => "remove_invalid_attachment",
            Self::RemoveSelfRelation { .. } => "remove_self_relation",
        }
    }
}

/// Deterministic, auditable repair plan for an integrity violation on a Work entity
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IntegrityRepairPlan {
    pub work_id: String,
    pub plan_id: String,
    pub generated_at: chrono::DateTime<chrono::Utc>,
    pub violations: Vec<IntegrityViolation>,
    pub operations: Vec<IntegrityRepairOperation>,
    pub repairable: bool,
    // Retained for v0.6 backward compatibility
    #[serde(default)]
    pub safe: bool,
    #[serde(default)]
    pub actions: Vec<IntegrityRepairAction>,
}

impl IntegrityRepairPlan {
    /// Deterministically computes a unique plan_id from:
    /// work_id + sorted violation codes + sorted target object ids
    pub fn compute_plan_id(
        work_id: &str,
        violations: &[IntegrityViolation],
        operations: &[IntegrityRepairOperation],
    ) -> String {
        let mut codes: Vec<String> = violations.iter().map(|v| v.code.as_str().to_string()).collect();
        codes.sort();

        let mut target_ids: Vec<String> = operations.iter().map(|op| op.target_id().to_string()).collect();
        target_ids.sort();

        let raw = format!("{}:{}:{}", work_id, codes.join(","), target_ids.join(","));
        use sha2::{Sha256, Digest};
        let mut hasher = Sha256::new();
        hasher.update(raw.as_bytes());
        let hash = hex::encode(hasher.finalize());
        format!("plan_{}_{}", work_id, &hash[..16])
    }
}

/// Architectural alias: A Work Profile represents the complete unified digital footprint for any medium.
pub type WorkProfile = WorkSummary;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_work_metadata_serde_with_type_metadata() {
        let anime_meta = TypeSpecificMetadata::Anime(AnimeSpecificMeta {
            season: Some("2024-10".to_string()),
            total_episodes: Some(24),
            anime_format: Some("tv".to_string()),
            studio: Some("Pierrot".to_string()),
            broadcast_day: Some("Saturday".to_string()),
        });

        let mut work = Entity::new_work(
            "BLEACH 千年血战篇",
            WorkType::Anime,
            RecordStatus::InProgress,
            Some("BLEACH 千年血戦篇".to_string()),
            Some("死神千年血战篇动画化".to_string()),
        ).with_type_metadata(anime_meta.clone());

        let meta = work.as_work_metadata().expect("as_work_metadata should succeed");
        assert_eq!(meta.work_type, WorkType::Anime);
        assert_eq!(meta.status, RecordStatus::InProgress);
        assert_eq!(meta.type_metadata, Some(anime_meta));

        // Test progress without total_positions (ongoing/serialized work)
        work = work.with_progress(WorkProgress {
            position: 12.0,
            position_type: ProgressPositionType::Episode,
            total_positions: None,
            unit: Some("集".to_string()),
            updated_at: Utc::now(),
        });

        let meta2 = work.as_work_metadata().unwrap();
        assert_eq!(meta2.progress.as_ref().unwrap().position, 12.0);
        assert_eq!(meta2.progress.as_ref().unwrap().total_positions, None);
    }

    #[test]
    fn test_manga_and_book_type_metadata_overlays() {
        let manga_meta = TypeSpecificMetadata::Manga(MangaSpecificMeta {
            total_volumes: Some(18),
            total_chapters: None, // ongoing serialized manga
            author: Some("藤本树".to_string()),
            magazine: Some("少年JUMP+".to_string()),
        });

        let manga = Entity::new_work(
            "电锯人",
            WorkType::Manga,
            RecordStatus::InProgress,
            Some("チェンソーマン".to_string()),
            None,
        ).with_type_metadata(manga_meta.clone());

        let meta = manga.as_work_metadata().unwrap();
        assert_eq!(meta.work_type, WorkType::Manga);
        assert_eq!(meta.type_metadata, Some(manga_meta));

        let book_meta = TypeSpecificMetadata::Book(BookSpecificMeta {
            isbn: Some("9787111544937".to_string()),
            author: Some("Randal E. Bryant".to_string()),
            translator: Some("龚奕利".to_string()),
            publisher: Some("机械工业出版社".to_string()),
            total_pages: Some(737),
        });

        let book = Entity::new_work(
            "深入理解计算机系统",
            WorkType::Book,
            RecordStatus::Planned,
            Some("Computer Systems: A Programmer's Perspective".to_string()),
            None,
        ).with_type_metadata(book_meta.clone());

        let b_meta = book.as_work_metadata().unwrap();
        assert_eq!(b_meta.work_type, WorkType::Book);
        assert_eq!(b_meta.type_metadata, Some(book_meta));
    }

    #[test]
    fn test_backward_compatibility_without_type_metadata() {
        // Plain json without type_metadata field deserializes cleanly to None
        let legacy_json = json!({
            "work_type": "game",
            "status": "completed",
            "original_title": "Elden Ring",
            "rating": 9.8
        });

        let parsed: WorkMetadata = serde_json::from_value(legacy_json).expect("legacy json must parse");
        assert_eq!(parsed.work_type, WorkType::Game);
        assert_eq!(parsed.status, RecordStatus::Completed);
        assert_eq!(parsed.type_metadata, None);
    }
}
