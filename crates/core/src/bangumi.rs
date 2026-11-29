use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::error::{LoomaError, LoomaResult};
use crate::facade::LoomaCore;
use crate::http::external_agent;
use crate::models::{
    AnimeSpecificMeta, BangumiBoundCounts, BangumiConflictPolicy, BangumiGameBindEntry,
    BangumiGameBindResult, BangumiPrivacyMode, BangumiSyncActionKind, BangumiSyncConfig,
    BangumiSyncExecutionResult, BangumiSyncItemPreview, BangumiSyncMode, BangumiSyncPreview,
    BangumiSyncStatus, ExternalReference, MangaSpecificMeta, ProgressPositionType, RecordStatus,
    TypeSpecificMetadata, WorkMetadata, WorkType,
};

const BANGUMI_API_BASE: &str = "https://api.bgm.tv";
const BANGUMI_USER_AGENT: &str = "Looma/0.6 (https://github.com/kirigayakazima/Looma)";
const REQUEST_PACING_MS: u64 = 135;

#[derive(Debug, Deserialize)]
struct BgmMeResponse {
    id: u64,
    username: Option<String>,
    nickname: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BgmCollectionsPage {
    #[serde(default)]
    total: usize,
    #[serde(default)]
    data: Vec<BgmUserCollection>,
}

#[derive(Debug, Clone, Deserialize)]
struct BgmUserCollection {
    subject_id: u64,
    #[serde(rename = "type")]
    collection_type: u8,
    #[serde(default)]
    ep_status: u32,
    #[serde(default)]
    vol_status: u32,
    #[serde(default)]
    subject: Option<BgmSlimSubject>,
}

#[derive(Debug, Clone, Deserialize)]
struct BgmSlimSubject {
    #[serde(default)]
    name: String,
    #[serde(default)]
    name_cn: String,
    #[serde(default)]
    short_summary: String,
    #[serde(default)]
    eps: u32,
    #[serde(default)]
    volumes: u32,
    #[serde(default)]
    images: Option<BgmImages>,
}

#[derive(Debug, Clone, Deserialize)]
struct BgmImages {
    #[serde(default)]
    large: String,
    #[serde(default)]
    common: String,
    #[serde(default)]
    medium: String,
    #[serde(default)]
    small: String,
}

#[derive(Debug, Deserialize)]
struct BgmFullSubject {
    #[serde(default)]
    nsfw: bool,
}

#[derive(Debug, Deserialize)]
struct BgmEpisodesPage {
    #[serde(default)]
    total: usize,
    #[serde(default)]
    data: Vec<BgmEpisodeItem>,
}

#[derive(Debug, Deserialize)]
struct BgmEpisodeItem {
    id: u64,
    #[serde(default)]
    sort: f64,
}

/// Request payload for `POST /v0/users/-/collections/{subject_id}`.
/// Note: `ep_status` and `vol_status` are ONLY valid on Bangumi when `subject_type == 1` (Book/Manga).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct BgmCollectionUpsertPayload {
    #[serde(rename = "type")]
    pub collection_type: u8,
    pub private: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ep_status: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vol_status: Option<u32>,
}

/// Builds a Bangumi collection upsert payload, enforcing that `ep_status` and `vol_status`
/// are never attached for non-book subjects (such as games or anime).
pub(crate) fn build_collection_upsert_payload(
    subject_type: u8,
    collection_type: u8,
    private: bool,
    ep_progress: u32,
    vol_progress: u32,
    is_volume_unit: bool,
) -> BgmCollectionUpsertPayload {
    let (ep_status, vol_status) = if subject_type == 1 {
        if is_volume_unit {
            (None, Some(vol_progress))
        } else if ep_progress > 0 {
            (Some(ep_progress), None)
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    BgmCollectionUpsertPayload {
        collection_type,
        private,
        ep_status,
        vol_status,
    }
}

/// Masks a Bangumi Personal Access Token so raw secrets never appear in UI or CLI responses.
pub fn mask_token(token: &str) -> Option<String> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() <= 8 {
        Some("****".to_string())
    } else {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        Some(format!("{head}...{tail}"))
    }
}

/// Maps Looma `WorkType` to Bangumi `subject_type` (`1=Book/Manga, 2=Anime, 4=Game`).
pub fn work_type_to_bangumi_subject_type(wt: WorkType) -> Option<u8> {
    match wt {
        WorkType::Manga => Some(1),
        WorkType::Anime => Some(2),
        WorkType::Game => Some(4),
        _ => None,
    }
}

/// Maps Bangumi `subject_type` to Looma `WorkType`.
pub fn bangumi_subject_type_to_work_type(subject_type: u8) -> WorkType {
    match subject_type {
        1 => WorkType::Manga,
        2 => WorkType::Anime,
        4 => WorkType::Game,
        _ => WorkType::Other,
    }
}

/// Maps Looma `RecordStatus` (with optional progress hint for `Unknown`) to Bangumi collection type (`1..=5`).
pub fn record_status_to_bgm_type(status: RecordStatus, has_progress: bool) -> u8 {
    match status {
        RecordStatus::Planned => 1,
        RecordStatus::Completed | RecordStatus::Revisit | RecordStatus::Archived => 2,
        RecordStatus::InProgress => 3,
        RecordStatus::Paused => 4,
        RecordStatus::Dropped => 5,
        RecordStatus::Unknown => {
            if has_progress {
                3
            } else {
                1
            }
        }
    }
}

/// Maps Bangumi collection type (`1..=5`) to Looma `RecordStatus`.
pub fn bgm_type_to_record_status(bgm_type: u8) -> RecordStatus {
    match bgm_type {
        1 => RecordStatus::Planned,
        2 => RecordStatus::Completed,
        3 => RecordStatus::InProgress,
        4 => RecordStatus::Paused,
        5 => RecordStatus::Dropped,
        _ => RecordStatus::Planned,
    }
}

/// Monotonic progression rank for `ConservativeMerge`:
/// `Planned(1) < InProgress(2) < Paused(3) < Dropped(4) < Completed/Revisit/Archived(5)`.
pub fn status_rank(status: RecordStatus) -> u8 {
    match status {
        RecordStatus::Unknown => 0,
        RecordStatus::Planned => 1,
        RecordStatus::InProgress => 2,
        RecordStatus::Paused => 3,
        RecordStatus::Dropped => 4,
        RecordStatus::Completed | RecordStatus::Revisit | RecordStatus::Archived => 5,
    }
}

/// Extracts a numeric Bangumi `subject_id` from an `ExternalReference`.
pub fn extract_bangumi_subject_id(reference: &ExternalReference) -> Option<u64> {
    if reference.provider != "bangumi"
        && !reference.url.contains("bgm.tv/subject/")
        && !reference.url.contains("bangumi.tv/subject/")
    {
        return None;
    }
    if let Some(id) = reference.metadata.get("subject_id").and_then(|v| v.as_u64()) {
        if id > 0 {
            return Some(id);
        }
    }
    extract_subject_id_from_url(&reference.url)
}

/// Parses `https://bgm.tv/subject/<id>` or `https://bangumi.tv/subject/<id>`.
pub fn extract_subject_id_from_url(url: &str) -> Option<u64> {
    let (_, after) = url.split_once("/subject/")?;
    let digits: String = after
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok().filter(|&v| v > 0)
    }
}

/// Local snapshot of a single unbound Looma work.
#[derive(Debug, Clone)]
pub(crate) struct LocalWorkEntry {
    pub work_id: String,
    pub work_type: WorkType,
    pub subject_type: u8,
    pub title: String,
    pub status: RecordStatus,
    pub progress_raw: f64,
}

/// Aggregated local view for one unique `(subject_type, subject_id)`.
#[derive(Debug, Clone)]
pub(crate) struct LocalSubjectGroup {
    pub primary_work_id: String,
    pub all_work_ids: Vec<String>,
    pub title: String,
    pub status: RecordStatus,
    pub progress_raw: f64,
    pub progress_floor: u32,
    pub is_volume_unit: bool,
    pub nsfw_hint: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffDecision {
    pub primary_action: BangumiSyncActionKind,
    pub push_needed: bool,
    pub pull_needed: bool,
    pub target_bgm_type: u8,
    pub target_local_status: RecordStatus,
    pub target_ep: u32,
    pub target_vol: u32,
    pub reason: String,
}

/// Computes the reconciliation decision between an aggregated local subject group and an optional remote collection.
pub(crate) fn decide_sync_diff(
    subject_type: u8,
    local: Option<&LocalSubjectGroup>,
    remote_type: Option<u8>,
    remote_ep: u32,
    remote_vol: u32,
    policy: BangumiConflictPolicy,
) -> DiffDecision {
    match (local, remote_type) {
        (Some(loc), None) => {
            let target_bgm = record_status_to_bgm_type(loc.status, loc.progress_floor > 0);
            DiffDecision {
                primary_action: BangumiSyncActionKind::PushCreate,
                push_needed: true,
                pull_needed: false,
                target_bgm_type: target_bgm,
                target_local_status: loc.status,
                target_ep: if loc.is_volume_unit { 0 } else { loc.progress_floor },
                target_vol: if loc.is_volume_unit { loc.progress_floor } else { 0 },
                reason: "Bangumi 尚未收录到你的收藏，可新建同步".to_string(),
            }
        }
        (None, Some(rem_type)) => DiffDecision {
            primary_action: BangumiSyncActionKind::PullCreate,
            push_needed: false,
            pull_needed: true,
            target_bgm_type: rem_type,
            target_local_status: bgm_type_to_record_status(rem_type),
            target_ep: remote_ep,
            target_vol: remote_vol,
            reason: "Looma 本地尚未收录，可从 Bangumi 拉取新建".to_string(),
        },
        (None, None) => DiffDecision {
            primary_action: BangumiSyncActionKind::InSync,
            push_needed: false,
            pull_needed: false,
            target_bgm_type: 1,
            target_local_status: RecordStatus::Planned,
            target_ep: 0,
            target_vol: 0,
            reason: "无变更".to_string(),
        },
        (Some(loc), Some(rem_type)) => {
            let loc_bgm = record_status_to_bgm_type(loc.status, loc.progress_floor > 0);
            let rem_status = bgm_type_to_record_status(rem_type);
            let loc_rank = status_rank(loc.status);
            let rem_rank = status_rank(rem_status);

            let track_ep = subject_type == 1 || subject_type == 2;
            let track_vol = subject_type == 1 && loc.is_volume_unit;

            let loc_ep = if track_ep && !track_vol {
                loc.progress_floor
            } else {
                0
            };
            let loc_vol = if track_vol { loc.progress_floor } else { 0 };

            let ep_diff = track_ep && !track_vol && loc_ep != remote_ep;
            let vol_diff = track_vol && loc_vol != remote_vol;
            let status_equivalent = loc_bgm == rem_type;

            match policy {
                BangumiConflictPolicy::ConservativeMerge => {
                    let mut push_needed = false;
                    let mut pull_needed = false;
                    let mut reasons = Vec::new();

                    let (target_bgm, target_local_st) = if loc_rank > rem_rank {
                        push_needed = true;
                        reasons.push(format!("状态本地更靠前({}→BGM)", loc.status.as_str()));
                        (loc_bgm, loc.status)
                    } else if rem_rank > loc_rank {
                        pull_needed = true;
                        reasons.push(format!("状态云端更靠前({}→本地)", rem_status.as_str()));
                        (rem_type, rem_status)
                    } else {
                        (rem_type, loc.status)
                    };

                    let target_ep = if track_ep && !track_vol {
                        if loc_ep > remote_ep {
                            push_needed = true;
                            reasons.push(format!("本地进度更高({loc_ep} > {remote_ep})"));
                            loc_ep
                        } else if remote_ep > loc_ep {
                            pull_needed = true;
                            reasons.push(format!("云端进度更高({remote_ep} > {loc_ep})"));
                            remote_ep
                        } else {
                            remote_ep
                        }
                    } else {
                        remote_ep
                    };

                    let target_vol = if track_vol {
                        if loc_vol > remote_vol {
                            push_needed = true;
                            reasons.push(format!("本地卷数更高({loc_vol} > {remote_vol})"));
                            loc_vol
                        } else if remote_vol > loc_vol {
                            pull_needed = true;
                            reasons.push(format!("云端卷数更高({remote_vol} > {loc_vol})"));
                            remote_vol
                        } else {
                            remote_vol
                        }
                    } else {
                        remote_vol
                    };

                    let primary_action = if push_needed {
                        BangumiSyncActionKind::PushUpdate
                    } else if pull_needed {
                        BangumiSyncActionKind::PullUpdate
                    } else {
                        BangumiSyncActionKind::InSync
                    };

                    let reason = if reasons.is_empty() {
                        "已同步".to_string()
                    } else {
                        reasons.join("；")
                    };

                    DiffDecision {
                        primary_action,
                        push_needed,
                        pull_needed,
                        target_bgm_type: target_bgm,
                        target_local_status: target_local_st,
                        target_ep,
                        target_vol,
                        reason,
                    }
                }
                BangumiConflictPolicy::PreferLocal => {
                    let changed = !status_equivalent || ep_diff || vol_diff;
                    DiffDecision {
                        primary_action: if changed {
                            BangumiSyncActionKind::PushUpdate
                        } else {
                            BangumiSyncActionKind::InSync
                        },
                        push_needed: changed,
                        pull_needed: false,
                        target_bgm_type: loc_bgm,
                        target_local_status: loc.status,
                        target_ep: loc_ep,
                        target_vol: loc_vol,
                        reason: if changed {
                            "以本地 Looma 为准覆盖 Bangumi".to_string()
                        } else {
                            "已同步".to_string()
                        },
                    }
                }
                BangumiConflictPolicy::PreferRemote => {
                    let changed = !status_equivalent || ep_diff || vol_diff;
                    DiffDecision {
                        primary_action: if changed {
                            BangumiSyncActionKind::PullUpdate
                        } else {
                            BangumiSyncActionKind::InSync
                        },
                        push_needed: false,
                        pull_needed: changed,
                        target_bgm_type: rem_type,
                        target_local_status: rem_status,
                        target_ep: remote_ep,
                        target_vol: remote_vol,
                        reason: if changed {
                            "以云端 Bangumi 为准覆盖本地".to_string()
                        } else {
                            "已同步".to_string()
                        },
                    }
                }
            }
        }
    }
}

fn resolve_privacy(mode: BangumiPrivacyMode, is_nsfw: Option<bool>) -> Option<bool> {
    match mode {
        BangumiPrivacyMode::AllPrivate => Some(true),
        BangumiPrivacyMode::AllPublic => Some(false),
        BangumiPrivacyMode::NsfwPrivate => is_nsfw,
    }
}

fn format_ureq_error(err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let snippet: String = body.chars().take(240).collect();
            format!("HTTP {code}: {snippet}")
        }
        ureq::Error::Transport(t) => format!("Network transport error: {t}"),
    }
}

fn bgm_get_json<T: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    token: &str,
    path_and_query: &str,
) -> LoomaResult<T> {
    let url = format!("{BANGUMI_API_BASE}{path_and_query}");
    let backoffs_ms = [1000u64, 2500, 5000];
    let mut attempt = 0usize;
    loop {
        let res = agent
            .get(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", BANGUMI_USER_AGENT)
            .set("Accept", "application/json")
            .call();
        match res {
            Ok(resp) => {
                let text = resp
                    .into_string()
                    .map_err(|e| LoomaError::Internal(format!("Failed reading Bangumi response: {e}")))?;
                return serde_json::from_str(&text).map_err(|e| {
                    LoomaError::Validation(format!(
                        "Failed parsing Bangumi JSON from {path_and_query}: {e}"
                    ))
                });
            }
            Err(ureq::Error::Status(code, resp)) if (code == 429 || code >= 500) && attempt < backoffs_ms.len() => {
                let _ = resp.into_string();
                std::thread::sleep(Duration::from_millis(backoffs_ms[attempt]));
                attempt += 1;
            }
            Err(ureq::Error::Transport(_)) if attempt < backoffs_ms.len() => {
                std::thread::sleep(Duration::from_millis(backoffs_ms[attempt]));
                attempt += 1;
            }
            Err(e) => {
                return Err(LoomaError::Validation(format!(
                    "Bangumi GET {path_and_query} failed: {}",
                    format_ureq_error(e)
                )));
            }
        }
    }
}

fn bgm_write_json<P: Serialize>(
    agent: &ureq::Agent,
    token: &str,
    method: &str,
    path_and_query: &str,
    payload: &P,
) -> LoomaResult<()> {
    let url = format!("{BANGUMI_API_BASE}{path_and_query}");
    let body = serde_json::to_string(payload)?;
    let backoffs_ms = [1000u64, 2500, 5000];
    let mut attempt = 0usize;
    loop {
        let req = match method {
            "PATCH" => agent.patch(&url),
            _ => agent.post(&url),
        };
        let res = req
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", BANGUMI_USER_AGENT)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json")
            .send_string(&body);
        match res {
            Ok(resp) => {
                let status = resp.status();
                if (200..300).contains(&status) {
                    return Ok(());
                }
                let text = resp.into_string().unwrap_or_default();
                return Err(LoomaError::Validation(format!(
                    "Bangumi {method} {path_and_query} unexpected status {status}: {text}"
                )));
            }
            Err(ureq::Error::Status(code, resp)) if (code == 429 || code >= 500) && attempt < backoffs_ms.len() => {
                let _ = resp.into_string();
                std::thread::sleep(Duration::from_millis(backoffs_ms[attempt]));
                attempt += 1;
            }
            Err(ureq::Error::Transport(_)) if attempt < backoffs_ms.len() => {
                std::thread::sleep(Duration::from_millis(backoffs_ms[attempt]));
                attempt += 1;
            }
            Err(e) => {
                return Err(LoomaError::Validation(format!(
                    "Bangumi {method} {path_and_query} failed: {}",
                    format_ureq_error(e)
                )));
            }
        }
    }
}

fn fetch_user_collections(
    agent: &ureq::Agent,
    token: &str,
    username: &str,
    subject_type: u8,
) -> LoomaResult<Vec<BgmUserCollection>> {
    let mut all = Vec::new();
    let mut offset = 0usize;
    let limit = 50usize;
    loop {
        let path = format!(
            "/v0/users/{username}/collections?subject_type={subject_type}&limit={limit}&offset={offset}"
        );
        let page: BgmCollectionsPage = bgm_get_json(agent, token, &path)?;
        let count = page.data.len();
        all.extend(page.data);
        offset += count;
        if count == 0 || offset >= page.total {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Ok(all)
}

fn sync_anime_episodes_progress(
    agent: &ureq::Agent,
    token: &str,
    subject_id: u64,
    target_ep: u32,
) -> LoomaResult<()> {
    if target_ep == 0 {
        return Ok(());
    }
    let mut episode_ids = Vec::new();
    let mut offset = 0usize;
    let limit = 100usize;
    loop {
        let path = format!("/v0/episodes?subject_id={subject_id}&type=0&limit={limit}&offset={offset}");
        let page: BgmEpisodesPage = bgm_get_json(agent, token, &path)?;
        let count = page.data.len();
        for ep in page.data {
            if ep.sort > 0.0 && ep.sort <= (target_ep as f64) + 1e-6 {
                episode_ids.push(ep.id);
            }
        }
        offset += count;
        if count == 0 || offset >= page.total {
            break;
        }
    }
    if episode_ids.is_empty() {
        return Ok(());
    }
    let payload = json!({
        "episode_id": episode_ids,
        "type": 2,
    });
    bgm_write_json(
        agent,
        token,
        "PATCH",
        &format!("/v0/users/-/collections/{subject_id}/episodes"),
        &payload,
    )
}

impl LoomaCore {
    fn bangumi_config_path(&self) -> LoomaResult<Option<PathBuf>> {
        let info = self.get_vault_info()?;
        if info.vault_path.as_os_str() == ":memory:" {
            return Ok(None);
        }
        Ok(Some(info.vault_path.join(".looma").join("bangumi_sync.json")))
    }

    fn load_bangumi_config(&self) -> LoomaResult<Option<BangumiSyncConfig>> {
        let Some(path) = self.bangumi_config_path()? else {
            return Ok(None);
        };
        if !path.is_file() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&path)?;
        let cfg: BangumiSyncConfig = serde_json::from_str(&raw).map_err(|e| {
            LoomaError::Validation(format!("Invalid bangumi_sync.json config: {e}"))
        })?;
        Ok(Some(cfg))
    }

    fn save_bangumi_config_file(&self, cfg: &BangumiSyncConfig) -> LoomaResult<()> {
        let path = self.bangumi_config_path()?.ok_or_else(|| {
            LoomaError::Validation("Bangumi sync config requires a file-backed vault".to_string())
        })?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json_bytes = serde_json::to_vec_pretty(cfg)?;
        let tmp_path = path.with_extension("json.tmp");
        std::fs::write(&tmp_path, &json_bytes)?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::rename(&tmp_path, &path)?;
        Ok(())
    }

    fn collect_bound_groups(
        &self,
        include_manga: bool,
        include_games: bool,
        include_anime: bool,
    ) -> LoomaResult<(BangumiBoundCounts, BTreeMap<(u8, u64), LocalSubjectGroup>, Vec<LocalWorkEntry>)> {
        let works = self.list_works(None, None)?;
        let all_refs = self.list_external_references(None)?;

        let mut refs_by_entity: HashMap<String, Vec<ExternalReference>> = HashMap::new();
        for r in all_refs {
            if let Some(eid) = &r.entity_id {
                refs_by_entity.entry(eid.clone()).or_default().push(r);
            }
        }

        let mut counts = BangumiBoundCounts::default();
        let mut groups: BTreeMap<(u8, u64), LocalSubjectGroup> = BTreeMap::new();
        let mut unbound = Vec::new();

        for w in works {
            let meta: WorkMetadata = w.as_work_metadata().unwrap_or_else(|| WorkMetadata {
                work_type: WorkType::parse(&w.entity_type),
                status: w
                    .properties
                    .get("status")
                    .and_then(|v| v.as_str())
                    .map(RecordStatus::parse)
                    .unwrap_or(RecordStatus::Planned),
                ..Default::default()
            });
            let wt = if meta.work_type != WorkType::Other {
                meta.work_type
            } else {
                WorkType::parse(&w.entity_type)
            };
            let Some(subject_type) = work_type_to_bangumi_subject_type(wt) else {
                continue;
            };

            let w_refs = refs_by_entity.get(&w.id);
            let bgm_match = w_refs.and_then(|list| {
                list.iter()
                    .find_map(|r| extract_bangumi_subject_id(r).map(|sid| (sid, r)))
            });

            let progress_raw = meta.progress.as_ref().map(|p| p.position).unwrap_or(0.0);
            let progress_floor = if progress_raw > 0.0 {
                progress_raw.floor() as u32
            } else {
                0
            };
            let is_volume_unit = meta.progress.as_ref().map_or(false, |p| {
                matches!(&p.position_type, ProgressPositionType::Custom(u) if u == "volume")
            });

            let enabled = match wt {
                WorkType::Manga => include_manga,
                WorkType::Game => include_games,
                WorkType::Anime => include_anime,
                _ => false,
            };

            if let Some((subject_id, ref_item)) = bgm_match {
                match wt {
                    WorkType::Manga => counts.manga_bound += 1,
                    WorkType::Game => counts.game_bound += 1,
                    WorkType::Anime => counts.anime_bound += 1,
                    _ => {}
                }
                if !enabled {
                    continue;
                }
                let nsfw_hint = ref_item.metadata.get("nsfw").and_then(|v| v.as_bool());
                groups
                    .entry((subject_type, subject_id))
                    .and_modify(|g| {
                        g.all_work_ids.push(w.id.clone());
                        if status_rank(meta.status) > status_rank(g.status) {
                            g.status = meta.status;
                        }
                        if progress_floor > g.progress_floor
                            || (progress_floor == g.progress_floor && progress_raw > g.progress_raw)
                        {
                            g.progress_floor = progress_floor;
                            g.progress_raw = progress_raw;
                            g.is_volume_unit = is_volume_unit;
                        }
                        if g.nsfw_hint.is_none() {
                            g.nsfw_hint = nsfw_hint;
                        }
                    })
                    .or_insert_with(|| LocalSubjectGroup {
                        primary_work_id: w.id.clone(),
                        all_work_ids: vec![w.id.clone()],
                        title: w.title.clone(),
                        status: meta.status,
                        progress_raw,
                        progress_floor,
                        is_volume_unit,
                        nsfw_hint,
                    });
            } else {
                match wt {
                    WorkType::Manga => counts.manga_unbound += 1,
                    WorkType::Game => counts.game_unbound += 1,
                    WorkType::Anime => counts.anime_unbound += 1,
                    _ => {}
                }
                if !enabled {
                    continue;
                }
                unbound.push(LocalWorkEntry {
                    work_id: w.id.clone(),
                    work_type: wt,
                    subject_type,
                    title: w.title.clone(),
                    status: meta.status,
                    progress_raw,
                });
            }
        }

        Ok((counts, groups, unbound))
    }

    /// Returns safe, token-redacted Bangumi sync status and vault binding counts.
    pub fn get_bangumi_sync_status(&self) -> LoomaResult<BangumiSyncStatus> {
        let (counts, _, _) = self.collect_bound_groups(false, false, false)?;
        let cfg = self.load_bangumi_config()?;
        match cfg {
            Some(c) => Ok(BangumiSyncStatus {
                configured: !c.access_token.trim().is_empty(),
                token_preview: mask_token(&c.access_token),
                user_id: c.user_id,
                username: c.username,
                nickname: c.nickname,
                privacy_mode: c.privacy_mode,
                conflict_policy: c.conflict_policy,
                sync_manga: c.sync_manga,
                sync_games: c.sync_games,
                sync_anime: c.sync_anime,
                last_synced_at: c.last_synced_at,
                bound_counts: counts,
                cached_nsfw_count: c.subject_nsfw_cache.len(),
            }),
            None => Ok(BangumiSyncStatus {
                configured: false,
                token_preview: None,
                user_id: None,
                username: None,
                nickname: None,
                privacy_mode: BangumiPrivacyMode::default(),
                conflict_policy: BangumiConflictPolicy::default(),
                sync_manga: true,
                sync_games: true,
                sync_anime: true,
                last_synced_at: None,
                bound_counts: counts,
                cached_nsfw_count: 0,
            }),
        }
    }

    /// Saves or updates Bangumi sync configuration. When `token` is `Some`, verifies it live via `/v0/me`.
    pub fn save_bangumi_sync_config(
        &self,
        actor: &str,
        token: Option<String>,
        privacy_mode: BangumiPrivacyMode,
        conflict_policy: BangumiConflictPolicy,
        sync_manga: bool,
        sync_games: bool,
        sync_anime: bool,
    ) -> LoomaResult<BangumiSyncStatus> {
        let existing = self.load_bangumi_config()?;
        let new_token = token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let token_to_use = new_token
            .clone()
            .or_else(|| existing.as_ref().map(|c| c.access_token.clone()))
            .ok_or_else(|| {
                LoomaError::Validation("Please enter a valid Bangumi Personal Access Token".to_string())
            })?;

        let mut cfg = existing.unwrap_or_default();
        cfg.access_token = token_to_use.clone();
        cfg.privacy_mode = privacy_mode;
        cfg.conflict_policy = conflict_policy;
        cfg.sync_manga = sync_manga;
        cfg.sync_games = sync_games;
        cfg.sync_anime = sync_anime;

        if new_token.is_some() || cfg.username.is_none() {
            let agent = external_agent(25);
            let me: BgmMeResponse = bgm_get_json(&agent, &token_to_use, "/v0/me")?;
            let uname = me
                .username
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| me.id.to_string());
            cfg.user_id = Some(me.id);
            cfg.username = Some(uname);
            cfg.nickname = me.nickname;
        }

        self.save_bangumi_config_file(&cfg)?;

        self.record_audit(
            actor,
            "bangumi.config_save",
            "vault",
            "bangumi_sync",
            "success",
            json!({
                "user_id": cfg.user_id,
                "username": cfg.username,
                "privacy_mode": cfg.privacy_mode.as_str(),
                "conflict_policy": cfg.conflict_policy.as_str(),
                "token_updated": new_token.is_some(),
            }),
        )?;

        self.get_bangumi_sync_status()
    }

    /// Removes the local `.looma/bangumi_sync.json` file (keeps all Vault works and links untouched).
    pub fn clear_bangumi_sync_config(&self, actor: &str) -> LoomaResult<()> {
        if let Some(path) = self.bangumi_config_path()? {
            if path.is_file() {
                std::fs::remove_file(&path)?;
            }
        }
        self.record_audit(
            actor,
            "bangumi.config_clear",
            "vault",
            "bangumi_sync",
            "success",
            json!({}),
        )?;
        Ok(())
    }

    /// Binds verified Bangumi subject IDs to existing works via `ExternalReference` rows.
    pub fn bind_bangumi_subjects(
        &self,
        actor: &str,
        entries: &[BangumiGameBindEntry],
    ) -> LoomaResult<BangumiGameBindResult> {
        let mut result = BangumiGameBindResult::default();
        let all_refs = self.list_external_references(None)?;
        let mut refs_by_entity: HashMap<String, Vec<ExternalReference>> = HashMap::new();
        for r in all_refs {
            if let Some(eid) = &r.entity_id {
                refs_by_entity.entry(eid.clone()).or_default().push(r);
            }
        }

        let mut cfg = self.load_bangumi_config()?;
        let mut cache_dirty = false;

        for entry in entries {
            let Some(_entity) = self.get_entity(&entry.work_id)? else {
                result.skipped_missing += 1;
                continue;
            };

            if let Some(nsfw) = entry.nsfw {
                if let Some(c) = cfg.as_mut() {
                    c.subject_nsfw_cache.insert(entry.subject_id, nsfw);
                    cache_dirty = true;
                }
            }

            let existing_list = refs_by_entity.get(&entry.work_id).cloned().unwrap_or_default();
            if let Some(mut existing_bgm) = existing_list
                .iter()
                .find(|r| extract_bangumi_subject_id(r) == Some(entry.subject_id))
                .cloned()
            {
                if let Some(nsfw) = entry.nsfw {
                    let needs_meta_update = existing_bgm
                        .metadata
                        .get("nsfw")
                        .and_then(|v| v.as_bool())
                        != Some(nsfw);
                    if needs_meta_update {
                        if let Some(obj) = existing_bgm.metadata.as_object_mut() {
                            obj.insert("nsfw".to_string(), json!(nsfw));
                            obj.insert("subject_id".to_string(), json!(entry.subject_id));
                            obj.insert("subject_type".to_string(), json!(entry.subject_type));
                        } else {
                            existing_bgm.metadata = json!({
                                "subject_id": entry.subject_id,
                                "subject_type": entry.subject_type,
                                "nsfw": nsfw,
                            });
                        }
                        existing_bgm.updated_at = Utc::now();
                        let _ = self.update_external_reference(actor, &existing_bgm);
                    }
                }
                result.already_bound += 1;
                continue;
            }

            let has_primary = existing_list.iter().any(|r| r.is_primary());
            let now = Utc::now();
            let mut meta = json!({
                "subject_id": entry.subject_id,
                "subject_type": entry.subject_type,
                "is_primary": !has_primary,
            });
            if let Some(nsfw) = entry.nsfw {
                meta.as_object_mut()
                    .unwrap()
                    .insert("nsfw".to_string(), json!(nsfw));
            }
            let ext_ref = ExternalReference {
                id: format!("ref_{}", &Uuid::new_v4().simple().to_string()[..8]),
                entity_id: Some(entry.work_id.clone()),
                provider: "bangumi".to_string(),
                title: format!("Bangumi: {}", entry.title),
                url: format!("https://bgm.tv/subject/{}", entry.subject_id),
                description: None,
                metadata: meta,
                created_at: now,
                updated_at: now,
            };

            match self.create_external_reference(actor, &ext_ref) {
                Ok(()) => {
                    result.bound += 1;
                    refs_by_entity
                        .entry(entry.work_id.clone())
                        .or_default()
                        .push(ext_ref);
                }
                Err(e) => {
                    result
                        .errors
                        .push(format!("Bind failed for {}: {e}", entry.work_id));
                }
            }
        }

        if cache_dirty {
            if let Some(c) = cfg.as_ref() {
                let _ = self.save_bangumi_config_file(c);
            }
        }

        Ok(result)
    }

    /// Computes a dry-run diff preview between local Vault works and Bangumi remote collections.
    pub fn preview_bangumi_sync(
        &self,
        include_manga: Option<bool>,
        include_games: Option<bool>,
        include_anime: Option<bool>,
    ) -> LoomaResult<BangumiSyncPreview> {
        let cfg = self.load_bangumi_config()?.ok_or_else(|| {
            LoomaError::Validation("Bangumi account is not configured yet".to_string())
        })?;
        let token = cfg.access_token.trim();
        if token.is_empty() {
            return Err(LoomaError::Validation(
                "Bangumi access token is missing".to_string(),
            ));
        }

        let inc_manga = include_manga.unwrap_or(cfg.sync_manga);
        let inc_games = include_games.unwrap_or(cfg.sync_games);
        let inc_anime = include_anime.unwrap_or(cfg.sync_anime);

        let agent = external_agent(25);
        let username = match &cfg.username {
            Some(u) if !u.trim().is_empty() => u.clone(),
            _ => {
                let me: BgmMeResponse = bgm_get_json(&agent, token, "/v0/me")?;
                me.username
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| me.id.to_string())
            }
        };

        let (_, groups, unbound) =
            self.collect_bound_groups(inc_manga, inc_games, inc_anime)?;

        let mut remote_map: HashMap<(u8, u64), BgmUserCollection> = HashMap::new();
        for (enabled, st) in [(inc_manga, 1u8), (inc_games, 4u8), (inc_anime, 2u8)] {
            if !enabled {
                continue;
            }
            for item in fetch_user_collections(&agent, token, &username, st)? {
                remote_map.insert((st, item.subject_id), item);
            }
        }

        let mut all_keys: BTreeMap<(u8, u64), ()> = BTreeMap::new();
        for k in groups.keys() {
            all_keys.insert(*k, ());
        }
        for k in remote_map.keys() {
            all_keys.insert(*k, ());
        }

        let mut push_create_count = 0usize;
        let mut push_update_count = 0usize;
        let mut pull_create_count = 0usize;
        let mut pull_update_count = 0usize;
        let mut in_sync_count = 0usize;
        let skipped_unbound_count = unbound.len();
        let mut items = Vec::new();

        for (st, sid) in all_keys.keys().copied() {
            let loc = groups.get(&(st, sid));
            let rem = remote_map.get(&(st, sid));
            let decision = decide_sync_diff(
                st,
                loc,
                rem.map(|r| r.collection_type),
                rem.map(|r| r.ep_status).unwrap_or(0),
                rem.map(|r| r.vol_status).unwrap_or(0),
                cfg.conflict_policy,
            );

            let is_nsfw = cfg
                .subject_nsfw_cache
                .get(&sid)
                .copied()
                .or_else(|| loc.and_then(|l| l.nsfw_hint));
            let will_be_private = resolve_privacy(cfg.privacy_mode, is_nsfw);

            match decision.primary_action {
                BangumiSyncActionKind::PushCreate => push_create_count += 1,
                BangumiSyncActionKind::PushUpdate => push_update_count += 1,
                BangumiSyncActionKind::PullCreate => pull_create_count += 1,
                BangumiSyncActionKind::PullUpdate => pull_update_count += 1,
                BangumiSyncActionKind::InSync => {
                    in_sync_count += 1;
                    continue;
                }
                BangumiSyncActionKind::SkippedUnbound => {}
            }

            let title = loc
                .map(|l| l.title.clone())
                .or_else(|| {
                    rem.and_then(|r| r.subject.as_ref()).map(|s| {
                        if !s.name_cn.trim().is_empty() {
                            s.name_cn.clone()
                        } else {
                            s.name.clone()
                        }
                    })
                })
                .unwrap_or_else(|| format!("Bangumi #{sid}"));

            let wt_str = bangumi_subject_type_to_work_type(st).as_str().to_string();
            items.push(BangumiSyncItemPreview {
                action: decision.primary_action,
                work_type: wt_str,
                subject_id: Some(sid),
                work_id: loc.map(|l| l.primary_work_id.clone()),
                title,
                local_status: loc.map(|l| l.status.as_str().to_string()),
                remote_status: rem.map(|r| bgm_type_to_record_status(r.collection_type).as_str().to_string()),
                local_progress: loc.and_then(|l| if st == 4 { None } else { Some(l.progress_raw) }),
                remote_progress: rem.and_then(|r| {
                    if st == 4 {
                        None
                    } else if loc.map_or(false, |l| l.is_volume_unit) {
                        Some(r.vol_status)
                    } else {
                        Some(r.ep_status)
                    }
                }),
                is_nsfw,
                will_be_private,
                reason: decision.reason,
            });
        }

        for u in unbound {
            items.push(BangumiSyncItemPreview {
                action: BangumiSyncActionKind::SkippedUnbound,
                work_type: u.work_type.as_str().to_string(),
                subject_id: None,
                work_id: Some(u.work_id),
                title: u.title,
                local_status: Some(u.status.as_str().to_string()),
                remote_status: None,
                local_progress: if u.subject_type == 4 { None } else { Some(u.progress_raw) },
                remote_progress: None,
                is_nsfw: None,
                will_be_private: None,
                reason: "无 Bangumi 条目绑定（已跳过）".to_string(),
            });
        }

        Ok(BangumiSyncPreview {
            username,
            nickname: cfg.nickname,
            privacy_mode: cfg.privacy_mode,
            conflict_policy: cfg.conflict_policy,
            push_create_count,
            push_update_count,
            pull_create_count,
            pull_update_count,
            in_sync_count,
            skipped_unbound_count,
            items,
        })
    }

    /// Executes Bangumi synchronization according to `mode` and configured privacy & conflict policies.
    pub fn execute_bangumi_sync(
        &self,
        actor: &str,
        mode: BangumiSyncMode,
        include_manga: Option<bool>,
        include_games: Option<bool>,
        include_anime: Option<bool>,
    ) -> LoomaResult<BangumiSyncExecutionResult> {
        let start = Instant::now();
        let mut cfg = self.load_bangumi_config()?.ok_or_else(|| {
            LoomaError::Validation("Bangumi account is not configured yet".to_string())
        })?;
        let token = cfg.access_token.trim().to_string();
        if token.is_empty() {
            return Err(LoomaError::Validation(
                "Bangumi access token is missing".to_string(),
            ));
        }

        let inc_manga = include_manga.unwrap_or(cfg.sync_manga);
        let inc_games = include_games.unwrap_or(cfg.sync_games);
        let inc_anime = include_anime.unwrap_or(cfg.sync_anime);

        let agent = external_agent(25);
        let username = match &cfg.username {
            Some(u) if !u.trim().is_empty() => u.clone(),
            _ => {
                let me: BgmMeResponse = bgm_get_json(&agent, &token, "/v0/me")?;
                let uname = me
                    .username
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| me.id.to_string());
                cfg.user_id = Some(me.id);
                cfg.username = Some(uname.clone());
                cfg.nickname = me.nickname;
                uname
            }
        };

        let (_, groups, unbound) =
            self.collect_bound_groups(inc_manga, inc_games, inc_anime)?;

        let mut remote_map: HashMap<(u8, u64), BgmUserCollection> = HashMap::new();
        for (enabled, st) in [(inc_manga, 1u8), (inc_games, 4u8), (inc_anime, 2u8)] {
            if !enabled {
                continue;
            }
            for item in fetch_user_collections(&agent, &token, &username, st)? {
                remote_map.insert((st, item.subject_id), item);
            }
        }

        let mut all_keys: BTreeMap<(u8, u64), ()> = BTreeMap::new();
        for k in groups.keys() {
            all_keys.insert(*k, ());
        }
        for k in remote_map.keys() {
            all_keys.insert(*k, ());
        }

        let allow_push = matches!(mode, BangumiSyncMode::Bidirectional | BangumiSyncMode::PushOnly);
        let allow_pull = matches!(mode, BangumiSyncMode::Bidirectional | BangumiSyncMode::PullOnly);

        let mut pushed_created = 0usize;
        let mut pushed_updated = 0usize;
        let mut pulled_created = 0usize;
        let mut pulled_updated = 0usize;
        let mut in_sync = 0usize;
        let skipped_unbound = unbound.len();
        let mut nsfw_private_count = 0usize;
        let mut public_count = 0usize;
        let mut errors = Vec::new();
        let mut new_nsfw_lookups = 0usize;

        for (st, sid) in all_keys.keys().copied() {
            let loc = groups.get(&(st, sid));
            let rem = remote_map.get(&(st, sid));

            let decision = decide_sync_diff(
                st,
                loc,
                rem.map(|r| r.collection_type),
                rem.map(|r| r.ep_status).unwrap_or(0),
                rem.map(|r| r.vol_status).unwrap_or(0),
                cfg.conflict_policy,
            );

            if !decision.push_needed && !decision.pull_needed {
                in_sync += 1;
                continue;
            }

            if decision.push_needed && allow_push {
                let resolved_private: Option<bool> = match cfg.privacy_mode {
                    BangumiPrivacyMode::AllPrivate => Some(true),
                    BangumiPrivacyMode::AllPublic => Some(false),
                    BangumiPrivacyMode::NsfwPrivate => {
                        if let Some(&cached) = cfg.subject_nsfw_cache.get(&sid) {
                            Some(cached)
                        } else if let Some(hint) = loc.and_then(|l| l.nsfw_hint) {
                            cfg.subject_nsfw_cache.insert(sid, hint);
                            Some(hint)
                        } else {
                            std::thread::sleep(Duration::from_millis(REQUEST_PACING_MS));
                            match bgm_get_json::<BgmFullSubject>(
                                &agent,
                                &token,
                                &format!("/v0/subjects/{sid}"),
                            ) {
                                Ok(subj) => {
                                    cfg.subject_nsfw_cache.insert(sid, subj.nsfw);
                                    new_nsfw_lookups += 1;
                                    if new_nsfw_lookups % 25 == 0 {
                                        let _ = self.save_bangumi_config_file(&cfg);
                                    }
                                    Some(subj.nsfw)
                                }
                                Err(e) => {
                                    errors.push(format!(
                                        "NSFW lookup failed for subject {sid} (skipped push for safety): {e}"
                                    ));
                                    None
                                }
                            }
                        }
                    }
                };

                if let Some(is_private) = resolved_private {
                    let is_vol = loc.map_or(false, |l| l.is_volume_unit);
                    let payload = build_collection_upsert_payload(
                        st,
                        decision.target_bgm_type,
                        is_private,
                        decision.target_ep,
                        decision.target_vol,
                        is_vol,
                    );

                    std::thread::sleep(Duration::from_millis(REQUEST_PACING_MS));
                    match bgm_write_json(
                        &agent,
                        &token,
                        "POST",
                        &format!("/v0/users/-/collections/{sid}"),
                        &payload,
                    ) {
                        Ok(()) => {
                            if st == 2 && decision.target_ep > rem.map(|r| r.ep_status).unwrap_or(0) {
                                if let Err(e) = sync_anime_episodes_progress(
                                    &agent,
                                    &token,
                                    sid,
                                    decision.target_ep,
                                ) {
                                    errors.push(format!("Anime episode sync failed for {sid}: {e}"));
                                }
                            }
                            if is_private {
                                nsfw_private_count += 1;
                            } else {
                                public_count += 1;
                            }
                            if rem.is_none() {
                                pushed_created += 1;
                            } else {
                                pushed_updated += 1;
                            }
                        }
                        Err(e) => {
                            errors.push(format!("Push failed for subject {sid}: {e}"));
                        }
                    }
                }
            }

            if decision.pull_needed && allow_pull {
                if let Some(loc_group) = loc {
                    let mut updated_any = false;
                    for wid in &loc_group.all_work_ids {
                        if decision.target_local_status != loc_group.status {
                            if let Err(e) = self.update_work_status(actor, wid, decision.target_local_status) {
                                errors.push(format!("Local status update failed for {wid}: {e}"));
                                continue;
                            }
                            updated_any = true;
                        }
                        if st == 1 || st == 2 {
                            let target_pos = if loc_group.is_volume_unit {
                                decision.target_vol as f64
                            } else {
                                decision.target_ep as f64
                            };
                            let current_floor = loc_group.progress_floor as f64;
                            let need_prog_update = match cfg.conflict_policy {
                                BangumiConflictPolicy::PreferRemote => {
                                    (target_pos - current_floor).abs() > 1e-6
                                }
                                _ => target_pos > current_floor,
                            };
                            if need_prog_update {
                                let p_type = if loc_group.is_volume_unit {
                                    Some(ProgressPositionType::Custom("volume".to_string()))
                                } else if st == 2 {
                                    Some(ProgressPositionType::Episode)
                                } else {
                                    Some(ProgressPositionType::Chapter)
                                };
                                let unit = if loc_group.is_volume_unit {
                                    Some("卷".to_string())
                                } else if st == 2 {
                                    Some("集".to_string())
                                } else {
                                    Some("话".to_string())
                                };
                                if let Err(e) = self.update_work_progress(
                                    actor,
                                    wid,
                                    target_pos,
                                    p_type,
                                    None,
                                    unit,
                                ) {
                                    errors.push(format!("Local progress update failed for {wid}: {e}"));
                                    continue;
                                }
                                updated_any = true;
                            }
                        }
                    }
                    if updated_any {
                        pulled_updated += 1;
                    }
                } else if let Some(remote_item) = rem {
                    match self.create_work_from_bangumi(actor, st, remote_item, &agent, &token, &mut cfg) {
                        Ok(()) => {
                            pulled_created += 1;
                        }
                        Err(e) => {
                            errors.push(format!("Pull create failed for subject {sid}: {e}"));
                        }
                    }
                }
            }
        }

        let synced_at = Utc::now();
        cfg.last_synced_at = Some(synced_at);
        self.save_bangumi_config_file(&cfg)?;

        let result = BangumiSyncExecutionResult {
            mode,
            pushed_created,
            pushed_updated,
            pulled_created,
            pulled_updated,
            in_sync,
            skipped_unbound,
            nsfw_private_count,
            public_count,
            errors,
            duration_ms: start.elapsed().as_millis() as u64,
            synced_at,
        };

        self.record_audit(
            actor,
            "bangumi.sync_execute",
            "vault",
            "bangumi_sync",
            if result.errors.is_empty() { "success" } else { "partial" },
            json!({
                "mode": result.mode.as_str(),
                "pushed_created": result.pushed_created,
                "pushed_updated": result.pushed_updated,
                "pulled_created": result.pulled_created,
                "pulled_updated": result.pulled_updated,
                "in_sync": result.in_sync,
                "skipped_unbound": result.skipped_unbound,
                "nsfw_private_count": result.nsfw_private_count,
                "public_count": result.public_count,
                "error_count": result.errors.len(),
            }),
        )?;

        Ok(result)
    }

    fn create_work_from_bangumi(
        &self,
        actor: &str,
        subject_type: u8,
        remote: &BgmUserCollection,
        agent: &ureq::Agent,
        token: &str,
        cfg: &mut BangumiSyncConfig,
    ) -> LoomaResult<()> {
        let wt = bangumi_subject_type_to_work_type(subject_type);
        let status = bgm_type_to_record_status(remote.collection_type);
        let subj = remote.subject.as_ref();

        let raw_name = subj.map(|s| s.name.trim()).unwrap_or("");
        let raw_cn = subj.map(|s| s.name_cn.trim()).unwrap_or("");
        let title = if !raw_cn.is_empty() {
            raw_cn.to_string()
        } else if !raw_name.is_empty() {
            raw_name.to_string()
        } else {
            format!("Bangumi #{}", remote.subject_id)
        };
        let original_title = if !raw_name.is_empty() && raw_name != title {
            Some(raw_name.to_string())
        } else {
            None
        };
        let description = subj
            .map(|s| s.short_summary.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let entity = self.create_work(actor, &title, wt, status, original_title, description)?;

        let total_eps = subj.and_then(|s| if s.eps > 0 { Some(s.eps) } else { None });
        let total_vols = subj.and_then(|s| if s.volumes > 0 { Some(s.volumes) } else { None });
        match wt {
            WorkType::Anime => {
                let meta = TypeSpecificMetadata::Anime(AnimeSpecificMeta {
                    total_episodes: total_eps,
                    ..Default::default()
                });
                let _ = self.update_work_type_metadata(actor, &entity.id, Some(meta));
            }
            WorkType::Manga => {
                let meta = TypeSpecificMetadata::Manga(MangaSpecificMeta {
                    total_chapters: total_eps,
                    total_volumes: total_vols,
                    ..Default::default()
                });
                let _ = self.update_work_type_metadata(actor, &entity.id, Some(meta));
            }
            _ => {}
        }

        if subject_type == 1 || subject_type == 2 {
            let is_vol = subject_type == 1 && remote.ep_status == 0 && remote.vol_status > 0;
            let pos = if is_vol {
                remote.vol_status as f64
            } else {
                remote.ep_status as f64
            };
            let total_pos = if is_vol {
                total_vols.map(|v| v as f64)
            } else {
                total_eps.map(|v| v as f64)
            };
            let p_type = if is_vol {
                ProgressPositionType::Custom("volume".to_string())
            } else if subject_type == 2 {
                ProgressPositionType::Episode
            } else {
                ProgressPositionType::Chapter
            };
            let unit = if is_vol {
                "卷"
            } else if subject_type == 2 {
                "集"
            } else {
                "话"
            };
            if pos > 0.0 || total_pos.is_some() {
                let _ = self.update_work_progress(
                    actor,
                    &entity.id,
                    pos,
                    Some(p_type),
                    total_pos,
                    Some(unit.to_string()),
                );
            }
        }

        // Fetch full subject once so NSFW metadata cache is populated cleanly
        let is_nsfw = if let Some(&cached) = cfg.subject_nsfw_cache.get(&remote.subject_id) {
            Some(cached)
        } else {
            bgm_get_json::<BgmFullSubject>(agent, token, &format!("/v0/subjects/{}", remote.subject_id))
                .ok()
                .map(|full| {
                    cfg.subject_nsfw_cache.insert(remote.subject_id, full.nsfw);
                    full.nsfw
                })
        };

        let now = Utc::now();
        let ext_ref = ExternalReference {
            id: format!("ref_{}", &Uuid::new_v4().simple().to_string()[..8]),
            entity_id: Some(entity.id.clone()),
            provider: "bangumi".to_string(),
            title: format!("Bangumi: {title}"),
            url: format!("https://bgm.tv/subject/{}", remote.subject_id),
            description: None,
            metadata: json!({
                "subject_id": remote.subject_id,
                "subject_type": subject_type,
                "nsfw": is_nsfw,
                "is_primary": true,
            }),
            created_at: now,
            updated_at: now,
        };
        let _ = self.create_external_reference(actor, &ext_ref);

        if let Some(images) = subj.and_then(|s| s.images.as_ref()) {
            let cover_url = [
                images.large.trim(),
                images.common.trim(),
                images.medium.trim(),
                images.small.trim(),
            ]
            .into_iter()
            .find(|u| !u.is_empty());
            if let Some(url) = cover_url {
                let _ = self.download_and_set_work_cover(actor, &entity.id, url, false);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_group(
        status: RecordStatus,
        progress_raw: f64,
        is_volume_unit: bool,
    ) -> LocalSubjectGroup {
        LocalSubjectGroup {
            primary_work_id: "work_1".to_string(),
            all_work_ids: vec!["work_1".to_string()],
            title: "Test Work".to_string(),
            status,
            progress_raw,
            progress_floor: progress_raw.max(0.0).floor() as u32,
            is_volume_unit,
            nsfw_hint: None,
        }
    }

    #[test]
    fn test_extract_subject_id_from_url_variants() {
        assert_eq!(extract_subject_id_from_url("https://bgm.tv/subject/347780"), Some(347780));
        assert_eq!(extract_subject_id_from_url("https://bangumi.tv/subject/209250/"), Some(209250));
        assert_eq!(extract_subject_id_from_url("https://bgm.tv/subject/40?tab=chars"), Some(40));
        assert_eq!(extract_subject_id_from_url("https://hikarinagi.org/mangas/18979"), None);
    }

    #[test]
    fn test_status_round_trip() {
        for (status, expected_bgm) in [
            (RecordStatus::Planned, 1u8),
            (RecordStatus::Completed, 2u8),
            (RecordStatus::InProgress, 3u8),
            (RecordStatus::Paused, 4u8),
            (RecordStatus::Dropped, 5u8),
        ] {
            let bgm = record_status_to_bgm_type(status, false);
            assert_eq!(bgm, expected_bgm);
            assert_eq!(bgm_type_to_record_status(bgm), status);
        }
        assert_eq!(record_status_to_bgm_type(RecordStatus::Revisit, false), 2);
        assert_eq!(record_status_to_bgm_type(RecordStatus::Archived, false), 2);
    }

    #[test]
    fn test_payload_omits_ep_for_games_and_keeps_for_manga() {
        let game_payload = build_collection_upsert_payload(4, 3, true, 12, 0, false);
        let game_json = serde_json::to_value(&game_payload).unwrap();
        assert_eq!(game_json["type"], 3);
        assert_eq!(game_json["private"], true);
        assert!(game_json.get("ep_status").is_none());
        assert!(game_json.get("vol_status").is_none());

        let manga_payload = build_collection_upsert_payload(1, 3, false, 35, 0, false);
        let manga_json = serde_json::to_value(&manga_payload).unwrap();
        assert_eq!(manga_json["type"], 3);
        assert_eq!(manga_json["private"], false);
        assert_eq!(manga_json["ep_status"], 35);
        assert!(manga_json.get("vol_status").is_none());

        let vol_payload = build_collection_upsert_payload(1, 3, false, 0, 7, true);
        let vol_json = serde_json::to_value(&vol_payload).unwrap();
        assert_eq!(vol_json["vol_status"], 7);
        assert!(vol_json.get("ep_status").is_none());
    }

    #[test]
    fn test_conservative_merge_fractional_chapter_and_progress_comparison() {
        let frac = sample_group(RecordStatus::InProgress, 35.3, false);
        let same_floor = decide_sync_diff(
            1,
            Some(&frac),
            Some(3),
            35,
            0,
            BangumiConflictPolicy::ConservativeMerge,
        );
        assert_eq!(same_floor.primary_action, BangumiSyncActionKind::InSync);
        assert!(!same_floor.push_needed);
        assert!(!same_floor.pull_needed);

        let local_higher = decide_sync_diff(
            1,
            Some(&frac),
            Some(3),
            30,
            0,
            BangumiConflictPolicy::ConservativeMerge,
        );
        assert_eq!(local_higher.primary_action, BangumiSyncActionKind::PushUpdate);
        assert_eq!(local_higher.target_ep, 35);

        let remote_higher = decide_sync_diff(
            1,
            Some(&frac),
            Some(3),
            40,
            0,
            BangumiConflictPolicy::ConservativeMerge,
        );
        assert_eq!(remote_higher.primary_action, BangumiSyncActionKind::PullUpdate);
        assert_eq!(remote_higher.target_ep, 40);
    }

    #[test]
    fn test_conservative_merge_never_downgrades_status() {
        let completed = sample_group(RecordStatus::Completed, 0.0, false);
        let dec = decide_sync_diff(
            4,
            Some(&completed),
            Some(3),
            0,
            0,
            BangumiConflictPolicy::ConservativeMerge,
        );
        assert_eq!(dec.primary_action, BangumiSyncActionKind::PushUpdate);
        assert_eq!(dec.target_bgm_type, 2);

        let planned = sample_group(RecordStatus::Planned, 0.0, false);
        let dec2 = decide_sync_diff(
            4,
            Some(&planned),
            Some(2),
            0,
            0,
            BangumiConflictPolicy::ConservativeMerge,
        );
        assert_eq!(dec2.primary_action, BangumiSyncActionKind::PullUpdate);
        assert_eq!(dec2.target_local_status, RecordStatus::Completed);
    }
}
