use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{SwitchGameMatchStatus, SwitchImportAction};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockedAchievement {
    pub api_name: String,
    pub unlock_time: Option<i64>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamAchievementMeta {
    pub api_name: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamAchievementSchema {
    pub appid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_name: Option<String>,
    pub total_count: usize,
    pub achievements: Vec<SteamAchievementMeta>,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedAchievement {
    pub api_name: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_time: Option<i64>,
    pub achieved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcCharacterSlot {
    pub slot: u8,
    pub name: String,
    pub level: u32,
    pub playtime_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedPcSave {
    pub game_key: String,
    pub steam_appid: String,
    pub title_hint: String,
    pub save_path: String,
    pub playtime_seconds: u64,
    pub summary_label: String,
    pub characters: Vec<PcCharacterSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineEmuEntry {
    pub appid: String,
    pub emulators: Vec<String>,
    pub achievements: Vec<UnlockedAchievement>,
    pub playtime_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified_at: Option<DateTime<Utc>>,
    pub source_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcOfflineGameCandidate {
    pub appid: String,
    pub title: String,
    pub sources: Vec<String>,
    pub playtime_seconds: u64,
    pub playtime_hours: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_summary: Option<String>,
    pub unlocked_achievements: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_achievements: Option<usize>,
    pub recent_achievements: Vec<ResolvedAchievement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played_at: Option<DateTime<Utc>>,
    pub match_status: SwitchGameMatchStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_work_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_work_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcOfflineSyncPreview {
    pub candidates: Vec<PcOfflineGameCandidate>,
    pub total_found: usize,
    pub matched_count: usize,
    pub new_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcOfflineSyncItemDecision {
    pub appid: String,
    pub title: String,
    pub playtime_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_summary: Option<String>,
    pub unlocked_achievements: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_achievements: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub sources: Vec<String>,
    pub action: SwitchImportAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcOfflineSyncOutcome {
    pub synced_records: usize,
    pub created_works: usize,
    pub updated_works: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkAchievementStatus {
    pub appid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_name: Option<String>,
    pub unlocked_count: usize,
    pub total_count: usize,
    pub sources: Vec<String>,
    pub items: Vec<ResolvedAchievement>,
}

fn system_time_to_utc(st: SystemTime) -> Option<DateTime<Utc>> {
    Some(DateTime::<Utc>::from(st))
}

fn file_modified_utc(path: &Path) -> Option<DateTime<Utc>> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok()).and_then(system_time_to_utc)
}

pub fn parse_codex_rune_achievements_ini(content: &str, source: &str) -> Vec<UnlockedAchievement> {
    let mut unlocked = Vec::new();
    let mut current_section: Option<String> = None;
    let mut achieved = false;
    let mut unlock_time: Option<i64> = None;

    let flush = |section: &Option<String>,
                 achieved: bool,
                 unlock_time: Option<i64>,
                 out: &mut Vec<UnlockedAchievement>| {
        if let Some(sec) = section {
            let lower = sec.to_ascii_lowercase();
            if achieved
                && !matches!(
                    lower.as_str(),
                    "steamachievements" | "general" | "stats" | "userstats"
                )
            {
                out.push(UnlockedAchievement {
                    api_name: sec.clone(),
                    unlock_time,
                    source: source.to_string(),
                });
            }
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            flush(&current_section, achieved, unlock_time, &mut unlocked);
            current_section = Some(line[1..line.len() - 1].trim().to_string());
            achieved = false;
            unlock_time = None;
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "achieved" {
                achieved = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes");
            } else if matches!(key.as_str(), "unlocktime" | "timestamp" | "unlockedtime") {
                if let Ok(ts) = val.parse::<i64>() {
                    if ts > 0 {
                        unlock_time = Some(ts);
                    }
                }
            }
        }
    }
    flush(&current_section, achieved, unlock_time, &mut unlocked);
    unlocked
}

pub fn parse_gse_achievements_json(content: &str, source: &str) -> Vec<UnlockedAchievement> {
    let Ok(val) = serde_json::from_str::<Value>(content.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let mut unlocked = Vec::new();

    match val {
        Value::Object(map) => {
            for (api_name, entry) in map {
                let Some(obj) = entry.as_object() else { continue };
                let earned = obj
                    .get("earned")
                    .or_else(|| obj.get("achieved"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !earned {
                    continue;
                }
                let unlock_time = obj
                    .get("earned_time")
                    .or_else(|| obj.get("unlock_time"))
                    .or_else(|| obj.get("timestamp"))
                    .and_then(|v| v.as_i64())
                    .filter(|&ts| ts > 0);
                unlocked.push(UnlockedAchievement {
                    api_name,
                    unlock_time,
                    source: source.to_string(),
                });
            }
        }
        Value::Array(arr) => {
            for entry in arr {
                let Some(obj) = entry.as_object() else { continue };
                let earned = obj
                    .get("earned")
                    .or_else(|| obj.get("achieved"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !earned {
                    continue;
                }
                let Some(api_name) = obj
                    .get("name")
                    .or_else(|| obj.get("api_name"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let unlock_time = obj
                    .get("earned_time")
                    .or_else(|| obj.get("unlock_time"))
                    .or_else(|| obj.get("timestamp"))
                    .and_then(|v| v.as_i64())
                    .filter(|&ts| ts > 0);
                unlocked.push(UnlockedAchievement {
                    api_name: api_name.to_string(),
                    unlock_time,
                    source: source.to_string(),
                });
            }
        }
        _ => {}
    }

    unlocked
}

pub fn parse_achievement_file(path: &Path, source: &str) -> Vec<UnlockedAchievement> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let ext_is_json = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    if ext_is_json {
        parse_gse_achievements_json(&content, source)
    } else {
        parse_codex_rune_achievements_ini(&content, source)
    }
}

pub fn parse_elden_ring_sl2_bytes(bytes: &[u8], save_path: &str, last_modified_at: Option<DateTime<Utc>>) -> Option<ParsedPcSave> {
    const ACTIVE_FLAGS_OFF: usize = 0x1901D04;
    const SLOTS_START_OFF: usize = 0x1901D0E;
    const SLOT_STRIDE: usize = 0x24C;
    const MIN_LEN: usize = SLOTS_START_OFF + 10 * SLOT_STRIDE;

    if bytes.len() < MIN_LEN || &bytes[0..4] != b"BND4" {
        return None;
    }

    let mut characters = Vec::new();
    let mut total_secs: u64 = 0;

    for slot in 0..10 {
        if bytes[ACTIVE_FLAGS_OFF + slot] != 1 {
            continue;
        }
        let off = SLOTS_START_OFF + slot * SLOT_STRIDE;
        let name_bytes = &bytes[off..off + 32];
        let mut u16_units = Vec::with_capacity(16);
        for chunk in name_bytes.chunks_exact(2) {
            let code = u16::from_le_bytes([chunk[0], chunk[1]]);
            if code == 0 {
                break;
            }
            u16_units.push(code);
        }
        let char_name = String::from_utf16_lossy(&u16_units).trim().to_string();
        let display_name = if char_name.is_empty() {
            format!("角色 {}", slot + 1)
        } else {
            char_name
        };
        let level = u32::from_le_bytes(bytes[off + 0x22..off + 0x26].try_into().ok()?);
        let secs = u32::from_le_bytes(bytes[off + 0x26..off + 0x2A].try_into().ok()?) as u64;
        total_secs = total_secs.saturating_add(secs);
        characters.push(PcCharacterSlot {
            slot: slot as u8,
            name: display_name,
            level,
            playtime_seconds: secs,
        });
    }

    if characters.is_empty() {
        return None;
    }

    let main_char = characters
        .iter()
        .max_by_key(|c| c.playtime_seconds)
        .unwrap_or(&characters[0]);

    let summary_label = if characters.len() == 1 {
        format!("{} · Lv.{}", main_char.name, main_char.level)
    } else {
        format!("{} · Lv.{} 等 {} 个角色", main_char.name, main_char.level, characters.len())
    };

    Some(ParsedPcSave {
        game_key: "elden_ring".to_string(),
        steam_appid: "1245620".to_string(),
        title_hint: "艾尔登法环".to_string(),
        save_path: save_path.to_string(),
        playtime_seconds: total_secs,
        summary_label,
        characters,
        last_modified_at,
    })
}

pub fn parse_elden_ring_sl2(path: &Path) -> Option<ParsedPcSave> {
    let bytes = fs::read(path).ok()?;
    let modified = file_modified_utc(path);
    parse_elden_ring_sl2_bytes(&bytes, &path.to_string_lossy(), modified)
}

fn known_emulator_roots() -> Vec<(&'static str, PathBuf)> {
    let mut roots = Vec::new();
    let public_base = std::env::var_os("PUBLIC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"));
    let docs = public_base.join("Documents");
    roots.push(("CODEX", docs.join("Steam").join("CODEX")));
    roots.push(("RUNE", docs.join("Steam").join("RUNE")));
    roots.push(("OnlineFix", docs.join("OnlineFix")));

    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        roots.push(("GSE", appdata.join("GSE Saves")));
        roots.push(("Goldberg", appdata.join("Goldberg SteamEmu Saves")));
        roots.push(("CODEX", appdata.join("Steam").join("CODEX")));
        roots.push(("EMPRESS", appdata.join("EMPRESS")));
    }

    roots
}

fn find_achievement_files_in_app_dir(source: &str, app_dir: &Path) -> Vec<PathBuf> {
    let candidates: &[&str] = match source {
        "OnlineFix" => &["Stats/Achievements.ini", "Stats/achievements.ini", "achievements.ini"],
        "GSE" | "Goldberg" => &["achievements.json"],
        "EMPRESS" => &["achievements.ini", "remote/achievements.ini"],
        _ => &["achievements.ini"],
    };
    let mut out = Vec::new();
    for rel in candidates {
        let p = app_dir.join(rel);
        if p.is_file() {
            out.push(p);
            break;
        }
    }
    out
}

pub fn list_watched_achievement_files() -> Vec<(String, String, PathBuf)> {
    let mut files = Vec::new();
    for (source, root) in known_emulator_roots() {
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            for ach_file in find_achievement_files_in_app_dir(source, &path) {
                files.push((name.to_string(), source.to_string(), ach_file));
            }
        }
    }
    files
}

fn merge_unlocked_achievement(map: &mut HashMap<String, UnlockedAchievement>, item: UnlockedAchievement) {
    match map.get_mut(&item.api_name) {
        Some(existing) => {
            if existing.unlock_time.is_none() {
                existing.unlock_time = item.unlock_time;
            } else if let (Some(a), Some(b)) = (existing.unlock_time, item.unlock_time) {
                if b > a {
                    existing.unlock_time = Some(b);
                    existing.source = item.source;
                }
            }
        }
        None => {
            map.insert(item.api_name.clone(), item);
        }
    }
}

pub fn scan_offline_steam_emulators() -> Vec<OfflineEmuEntry> {
    let mut by_appid: BTreeMap<String, OfflineEmuEntry> = BTreeMap::new();
    let mut ach_maps: HashMap<String, HashMap<String, UnlockedAchievement>> = HashMap::new();

    for (source, root) in known_emulator_roots() {
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let app_dir = entry.path();
            if !app_dir.is_dir() {
                continue;
            }
            let Some(appid) = app_dir
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                .map(|s| s.to_string())
            else {
                continue;
            };

            let mut dir_playtime: u64 = 0;
            let mut latest_mod: Option<DateTime<Utc>> = None;
            let mut found_files = find_achievement_files_in_app_dir(source, &app_dir);

            let playtime_file = app_dir.join("playtime.txt");
            if playtime_file.is_file() {
                if let Ok(txt) = fs::read_to_string(&playtime_file) {
                    if let Ok(secs) = txt.trim().parse::<u64>() {
                        dir_playtime = dir_playtime.max(secs);
                    }
                }
                if let Some(m) = file_modified_utc(&playtime_file) {
                    latest_mod = Some(latest_mod.map_or(m, |cur| cur.max(m)));
                }
            }

            let ach_map = ach_maps.entry(appid.clone()).or_default();
            for ach_path in found_files.drain(..) {
                if let Some(m) = file_modified_utc(&ach_path) {
                    latest_mod = Some(latest_mod.map_or(m, |cur| cur.max(m)));
                }
                for item in parse_achievement_file(&ach_path, source) {
                    if let Some(ts) = item.unlock_time {
                        if let Some(dt) = DateTime::<Utc>::from_timestamp(ts, 0) {
                            // Prefer genuine system time when reasonable (avoid skewed fake future clock overriding if not needed)
                            latest_mod = Some(latest_mod.map_or(dt, |cur| cur.max(dt)));
                        }
                    }
                    merge_unlocked_achievement(ach_map, item);
                }
            }

            let entry_rec = by_appid.entry(appid.clone()).or_insert_with(|| OfflineEmuEntry {
                appid: appid.clone(),
                emulators: Vec::new(),
                achievements: Vec::new(),
                playtime_seconds: 0,
                last_modified_at: None,
                source_paths: Vec::new(),
            });
            if !entry_rec.emulators.iter().any(|s| s == source) {
                entry_rec.emulators.push(source.to_string());
            }
            entry_rec.playtime_seconds = entry_rec.playtime_seconds.max(dir_playtime);
            if let Some(m) = latest_mod {
                entry_rec.last_modified_at = Some(entry_rec.last_modified_at.map_or(m, |cur| cur.max(m)));
            }
            let path_str = app_dir.to_string_lossy().to_string();
            if !entry_rec.source_paths.contains(&path_str) {
                entry_rec.source_paths.push(path_str);
            }
        }
    }

    for (appid, entry) in &mut by_appid {
        if let Some(ach_map) = ach_maps.remove(appid) {
            let mut items: Vec<UnlockedAchievement> = ach_map.into_values().collect();
            items.sort_by(|a, b| b.unlock_time.cmp(&a.unlock_time).then_with(|| a.api_name.cmp(&b.api_name)));
            entry.achievements = items;
        }
    }

    by_appid.into_values().collect()
}

pub fn scan_elden_ring_saves() -> Vec<ParsedPcSave> {
    let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let er_root = appdata.join("EldenRing");
    let Ok(entries) = fs::read_dir(&er_root) else {
        return Vec::new();
    };
    let mut parsed = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        for fname in ["ER0000.sl2", "ER0000.co2"] {
            let file_path = dir.join(fname);
            if file_path.is_file() {
                if let Some(save) = parse_elden_ring_sl2(&file_path) {
                    parsed.push(save);
                }
            }
        }
    }
    parsed.sort_by(|a, b| b.last_modified_at.cmp(&a.last_modified_at));
    parsed
}

pub fn scan_known_pc_saves() -> Vec<ParsedPcSave> {
    let mut results = Vec::new();
    let mut elden_saves = scan_elden_ring_saves();
    if !elden_saves.is_empty() {
        // Keep the most recently updated active save (while fallback could inspect others later)
        results.push(elden_saves.remove(0));
    }
    results
}

#[derive(Debug, Deserialize)]
struct RawSteamAchievementItem {
    #[serde(default)]
    api_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    icon_achieved: String,
}

fn scan_balanced_json_array(slice: &str, escaped_in_js_str: bool) -> Option<&str> {
    if !slice.starts_with('[') {
        return None;
    }
    let bytes = slice.as_bytes();
    let mut i = 0usize;
    let mut depth = 0i32;
    let mut in_str = false;

    while i < bytes.len() {
        if escaped_in_js_str {
            if bytes[i..].starts_with(b"\\\\\"") {
                i += 3;
                continue;
            }
            if bytes[i..].starts_with(b"\\\\") {
                i += 2;
                continue;
            }
            if bytes[i..].starts_with(b"\\\"") {
                in_str = !in_str;
                i += 2;
                continue;
            }
        } else {
            if in_str && bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_str = !in_str;
                i += 1;
                continue;
            }
        }

        if !in_str {
            if bytes[i] == b'[' {
                depth += 1;
            } else if bytes[i] == b']' {
                depth -= 1;
                if depth == 0 {
                    return Some(&slice[..=i]);
                }
            }
        }
        i += 1;
    }
    None
}

pub fn extract_steam_achievements_from_html(html: &str, appid: &str) -> Vec<SteamAchievementMeta> {
    let escaped_marker = format!("\\\"appid\\\":{appid},");
    let unescaped_marker = format!("\"appid\":{appid},");

    let (search_from, escaped) = if let Some(pos) = html.find(&escaped_marker) {
        (pos, true)
    } else if let Some(pos) = html.find(&unescaped_marker) {
        (pos, false)
    } else {
        return Vec::new();
    };

    let key = if escaped { "\\\"achievements\\\":[" } else { "\"achievements\":[" };
    let mut cursor = search_from;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Limit scan to this appid's data block (stops cleanly before next query item or after all groups)
    let limit_end = (search_from + 250_000).min(html.len());
    while cursor < limit_end {
        let Some(rel_pos) = html[cursor..limit_end].find(key) else {
            break;
        };
        let arr_start = cursor + rel_pos + key.len() - 1;
        if let Some(raw_arr) = scan_balanced_json_array(&html[arr_start..], escaped) {
            let unescaped_json = if escaped {
                let wrapped = format!("\"{raw_arr}\"");
                serde_json::from_str::<String>(&wrapped).ok()
            } else {
                Some(raw_arr.to_string())
            };

            if let Some(json_str) = unescaped_json {
                if let Ok(items) = serde_json::from_str::<Vec<RawSteamAchievementItem>>(&json_str) {
                    for item in items {
                        if item.api_name.is_empty() || !seen.insert(item.api_name.clone()) {
                            continue;
                        }
                        let icon_url = if item.icon_achieved.trim().is_empty() {
                            None
                        } else {
                            Some(format!(
                                "https://shared.fastly.steamstatic.com/community_assets/images/apps/{appid}/{}",
                                item.icon_achieved.trim()
                            ))
                        };
                        out.push(SteamAchievementMeta {
                            api_name: item.api_name,
                            name: item.name,
                            description: item.description,
                            icon_url,
                            hidden: item.hidden,
                        });
                    }
                }
            }
            cursor = arr_start + raw_arr.len();
            // Stop if we exit the `groups` block
            if html[cursor..limit_end.min(cursor + 32)].contains("queryKey") {
                break;
            }
        } else {
            break;
        }
    }

    out
}

fn fetch_steam_store_title(appid: &str) -> Option<String> {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&l=schinese&filters=basic");
    let resp = crate::http::external_agent(6)
        .get(&url)
        .set("User-Agent", "Mozilla/5.0")
        .call()
        .ok()?;
    let body = resp.into_string().ok()?;
    let json: Value = serde_json::from_str(&body).ok()?;
    let app_obj = json.get(appid)?;
    if app_obj.get("success").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    app_obj
        .get("data")?
        .get("name")?
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn fetch_steam_community_achievements(appid: &str) -> Vec<SteamAchievementMeta> {
    let url = format!("https://steamcommunity.com/stats/{appid}/achievements/?l=schinese");
    let Ok(resp) = crate::http::external_agent(8)
        .get(&url)
        .set("User-Agent", "Mozilla/5.0")
        .set("Cookie", "Steam_Language=schinese")
        .set("Accept-Language", "zh-CN,zh;q=0.9")
        .call()
    else {
        return Vec::new();
    };
    let Ok(html) = resp.into_string() else {
        return Vec::new();
    };
    extract_steam_achievements_from_html(&html, appid)
}

pub fn get_or_fetch_steam_schema(
    cache_dir: &Path,
    appid: &str,
    allow_network: bool,
) -> Option<SteamAchievementSchema> {
    if !appid.chars().all(|c| c.is_ascii_digit()) || appid.is_empty() {
        return None;
    }
    let cache_path = cache_dir.join(format!("{appid}.json"));
    if cache_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&cache_path) {
            if let Ok(schema) = serde_json::from_str::<SteamAchievementSchema>(&raw) {
                return Some(schema);
            }
        }
    }

    if !allow_network {
        return None;
    }

    let achievements = fetch_steam_community_achievements(appid);
    let game_name = fetch_steam_store_title(appid);
    if achievements.is_empty() && game_name.is_none() {
        return None;
    }

    let schema = SteamAchievementSchema {
        appid: appid.to_string(),
        game_name,
        total_count: achievements.len(),
        achievements,
        fetched_at: Utc::now().timestamp(),
    };

    if fs::create_dir_all(cache_dir).is_ok() {
        if let Ok(serialized) = serde_json::to_string_pretty(&schema) {
            let _ = fs::write(&cache_path, serialized);
        }
    }

    Some(schema)
}

pub fn resolve_achievements(
    unlocked: &[UnlockedAchievement],
    schema: Option<&SteamAchievementSchema>,
) -> Vec<ResolvedAchievement> {
    let mut unlocked_map: HashMap<&str, &UnlockedAchievement> = HashMap::new();
    for u in unlocked {
        unlocked_map.insert(u.api_name.as_str(), u);
    }

    let mut resolved = Vec::new();
    let mut covered = std::collections::HashSet::new();

    if let Some(sc) = schema {
        for meta in &sc.achievements {
            covered.insert(meta.api_name.as_str());
            let hit = unlocked_map.get(meta.api_name.as_str()).copied();
            resolved.push(ResolvedAchievement {
                api_name: meta.api_name.clone(),
                name: if meta.name.is_empty() {
                    meta.api_name.clone()
                } else {
                    meta.name.clone()
                },
                description: meta.description.clone(),
                icon_url: meta.icon_url.clone(),
                unlock_time: hit.and_then(|h| h.unlock_time),
                achieved: hit.is_some(),
                source: hit.map(|h| h.source.clone()),
            });
        }
    }

    for u in unlocked {
        if !covered.contains(u.api_name.as_str()) {
            resolved.push(ResolvedAchievement {
                api_name: u.api_name.clone(),
                name: u.api_name.clone(),
                description: String::new(),
                icon_url: None,
                unlock_time: u.unlock_time,
                achieved: true,
                source: Some(u.source.clone()),
            });
        }
    }

    resolved.sort_by(|a, b| {
        b.achieved
            .cmp(&a.achieved)
            .then_with(|| b.unlock_time.cmp(&a.unlock_time))
            .then_with(|| a.name.cmp(&b.name))
    });

    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_codex_rune_and_onlinefix_ini() {
        let codex_ini = r#"
[ACH34]
Achieved=1
CurProgress=0
MaxProgress=0
UnlockTime=1795915883

[ACH99]
Achieved=0
UnlockTime=0

[SteamAchievements]
00000=ACH34
Count=1
"#;
        let items = parse_codex_rune_achievements_ini(codex_ini, "CODEX");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].api_name, "ACH34");
        assert_eq!(items[0].unlock_time, Some(1795915883));
        assert_eq!(items[0].source, "CODEX");

        let onlinefix_ini = "[ACH39]\nachieved=true\ntimestamp=1771654354\n";
        let of_items = parse_codex_rune_achievements_ini(onlinefix_ini, "OnlineFix");
        assert_eq!(of_items.len(), 1);
        assert_eq!(of_items[0].api_name, "ACH39");
        assert_eq!(of_items[0].unlock_time, Some(1771654354));
        assert_eq!(of_items[0].source, "OnlineFix");
    }

    #[test]
    fn test_parse_gse_achievements_json() {
        let gse_json = r#"{
            "AM1": { "earned": true, "earned_time": 1794115882 },
            "AM2": { "earned": false, "earned_time": 0 }
        }"#;
        let items = parse_gse_achievements_json(gse_json, "GSE");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].api_name, "AM1");
        assert_eq!(items[0].unlock_time, Some(1794115882));
        assert_eq!(items[0].source, "GSE");
    }

    #[test]
    fn test_parse_elden_ring_sl2_synthetic() {
        let total_len = 0x1901D0E + 10 * 0x24C + 16;
        let mut buf = vec![0u8; total_len];
        buf[0..4].copy_from_slice(b"BND4");

        // Enable slot 0
        buf[0x1901D04] = 1;
        let off = 0x1901D0E;
        for (idx, ch) in "FX".encode_utf16().enumerate() {
            buf[off + idx * 2..off + idx * 2 + 2].copy_from_slice(&ch.to_le_bytes());
        }
        buf[off + 0x22..off + 0x26].copy_from_slice(&29u32.to_le_bytes());
        buf[off + 0x26..off + 0x2A].copy_from_slice(&17153u32.to_le_bytes());

        let parsed = parse_elden_ring_sl2_bytes(&buf, "C:/Saves/ER0000.sl2", None).unwrap();
        assert_eq!(parsed.steam_appid, "1245620");
        assert_eq!(parsed.playtime_seconds, 17153);
        assert_eq!(parsed.summary_label, "FX · Lv.29");
        assert_eq!(parsed.characters.len(), 1);
        assert_eq!(parsed.characters[0].name, "FX");
        assert_eq!(parsed.characters[0].level, 29);
    }

    #[test]
    fn test_extract_steam_achievements_from_html() {
        let mock_html = r#"<div data-props="{\"appid\":1245620,\"language\":\"schinese\",\"groups\":[{\"id\":0,\"achievements\":[{\"internal_key\":531,\"api_name\":\"ACH34\",\"name\":\"狮子混种\",\"description\":\"打败\\\"狮子混种\\\"\",\"hidden\":true,\"icon_achieved\":\"41d660878326.jpg\"},{\"internal_key\":536,\"api_name\":\"ACH39\",\"name\":\"圆桌厅堂\",\"description\":\"抵达圆桌厅堂\",\"hidden\":false,\"icon_achieved\":\"f4e5fd19d341.jpg\"}]}]}"></div>"#;
        let metas = extract_steam_achievements_from_html(mock_html, "1245620");
        assert_eq!(metas.len(), 2);
        assert_eq!(metas[0].api_name, "ACH34");
        assert_eq!(metas[0].name, "狮子混种");
        assert_eq!(metas[0].description, "打败\"狮子混种\"");
        assert_eq!(
            metas[0].icon_url.as_deref(),
            Some("https://shared.fastly.steamstatic.com/community_assets/images/apps/1245620/41d660878326.jpg")
        );
        assert_eq!(metas[1].api_name, "ACH39");
        assert_eq!(metas[1].name, "圆桌厅堂");
    }
}
