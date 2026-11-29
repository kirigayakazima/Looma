use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

fn default_game_subject_type() -> u8 {
    4
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BangumiPrivacyMode {
    #[default]
    NsfwPrivate,
    AllPrivate,
    AllPublic,
}

impl BangumiPrivacyMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NsfwPrivate => "nsfw_private",
            Self::AllPrivate => "all_private",
            Self::AllPublic => "all_public",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "nsfw_private" | "nsfw" | "auto" => Ok(Self::NsfwPrivate),
            "all_private" | "private" => Ok(Self::AllPrivate),
            "all_public" | "public" => Ok(Self::AllPublic),
            other => Err(format!(
                "Invalid Bangumi privacy mode '{other}'. Expected one of: nsfw-private, all-private, all-public"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BangumiConflictPolicy {
    #[default]
    ConservativeMerge,
    PreferRemote,
    PreferLocal,
}

impl BangumiConflictPolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ConservativeMerge => "conservative_merge",
            Self::PreferRemote => "prefer_remote",
            Self::PreferLocal => "prefer_local",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "conservative_merge" | "conservative" | "merge" => Ok(Self::ConservativeMerge),
            "prefer_remote" | "remote" => Ok(Self::PreferRemote),
            "prefer_local" | "local" => Ok(Self::PreferLocal),
            other => Err(format!(
                "Invalid Bangumi conflict policy '{other}'. Expected one of: conservative, prefer-remote, prefer-local"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BangumiSyncMode {
    #[default]
    Bidirectional,
    PushOnly,
    PullOnly,
}

impl BangumiSyncMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bidirectional => "bidirectional",
            Self::PushOnly => "push_only",
            Self::PullOnly => "pull_only",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "bidirectional" | "both" | "two_way" => Ok(Self::Bidirectional),
            "push_only" | "push" => Ok(Self::PushOnly),
            "pull_only" | "pull" => Ok(Self::PullOnly),
            other => Err(format!(
                "Invalid Bangumi sync mode '{other}'. Expected one of: bidirectional, push-only, pull-only"
            )),
        }
    }
}

/// Local-only Bangumi sync configuration persisted in `<vault>/.looma/bangumi_sync.json`.
/// Never serialized directly to IPC/UI or copied into shareable backups.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BangumiSyncConfig {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    #[serde(default)]
    pub privacy_mode: BangumiPrivacyMode,
    #[serde(default)]
    pub conflict_policy: BangumiConflictPolicy,
    #[serde(default = "default_true")]
    pub sync_manga: bool,
    #[serde(default = "default_true")]
    pub sync_games: bool,
    #[serde(default = "default_true")]
    pub sync_anime: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub subject_nsfw_cache: HashMap<u64, bool>,
}

impl Default for BangumiSyncConfig {
    fn default() -> Self {
        Self {
            access_token: String::new(),
            user_id: None,
            username: None,
            nickname: None,
            privacy_mode: BangumiPrivacyMode::NsfwPrivate,
            conflict_policy: BangumiConflictPolicy::ConservativeMerge,
            sync_manga: true,
            sync_games: true,
            sync_anime: true,
            last_synced_at: None,
            subject_nsfw_cache: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct BangumiBoundCounts {
    pub manga_bound: usize,
    pub manga_unbound: usize,
    pub game_bound: usize,
    pub game_unbound: usize,
    pub anime_bound: usize,
    pub anime_unbound: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BangumiSyncStatus {
    pub configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    pub privacy_mode: BangumiPrivacyMode,
    pub conflict_policy: BangumiConflictPolicy,
    pub sync_manga: bool,
    pub sync_games: bool,
    pub sync_anime: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<DateTime<Utc>>,
    pub bound_counts: BangumiBoundCounts,
    pub cached_nsfw_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BangumiSyncActionKind {
    PushCreate,
    PushUpdate,
    PullCreate,
    PullUpdate,
    InSync,
    SkippedUnbound,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BangumiSyncItemPreview {
    pub action: BangumiSyncActionKind,
    pub work_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_id: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_progress: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_nsfw: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub will_be_private: Option<bool>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BangumiSyncPreview {
    pub username: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    pub privacy_mode: BangumiPrivacyMode,
    pub conflict_policy: BangumiConflictPolicy,
    pub push_create_count: usize,
    pub push_update_count: usize,
    pub pull_create_count: usize,
    pub pull_update_count: usize,
    pub in_sync_count: usize,
    pub skipped_unbound_count: usize,
    pub items: Vec<BangumiSyncItemPreview>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BangumiSyncExecutionResult {
    pub mode: BangumiSyncMode,
    pub pushed_created: usize,
    pub pushed_updated: usize,
    pub pulled_created: usize,
    pub pulled_updated: usize,
    pub in_sync: usize,
    pub skipped_unbound: usize,
    pub nsfw_private_count: usize,
    pub public_count: usize,
    pub errors: Vec<String>,
    pub duration_ms: u64,
    pub synced_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BangumiGameBindEntry {
    pub work_id: String,
    pub subject_id: u64,
    pub title: String,
    #[serde(default = "default_game_subject_type")]
    pub subject_type: u8,
    #[serde(default)]
    pub nsfw: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BangumiGameBindResult {
    pub bound: usize,
    pub already_bound: usize,
    pub skipped_missing: usize,
    pub errors: Vec<String>,
}
