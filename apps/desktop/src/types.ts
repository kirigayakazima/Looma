export interface VaultInfo {
  name: string;
  version: string;
  vault_path: string;
  database_path: string;
  is_initialized: boolean;
  created_at: string | null;
}

export interface VaultStats {
  total_assets: number;
  total_entities: number;
  total_relations: number;
  total_memories: number;
  total_collections: number;
  database_size_bytes: number;
}

export type AssetKind = 'image' | 'video' | 'audio' | 'document' | 'archive' | 'model3d' | 'code' | 'directory' | 'other';
export type AssetSource = 'local' | 'managed' | 'external';
export type AssetStatus = 'active' | 'missing' | 'archived';

export interface GameCandidate {
  id: string;
  path: string;
  deduced_title: string;
  drive: string;
  has_executable: boolean;
  file_count: number;
  matched_work_id?: string | null;
  matched_work_title?: string | null;
  already_linked?: boolean;
}

export interface Asset {
  id: string;
  kind: AssetKind;
  source: AssetSource;
  path: string | null;
  size: number | null;
  hash: string | null;
  mime_type: string | null;
  metadata: Record<string, unknown>;
  status: AssetStatus;
  created_at: string;
  modified_at: string;
  indexed_at: string;
}

export interface AssetFilter {
  kind?: AssetKind;
  status?: AssetStatus;
  search_query?: string;
  limit?: number;
  offset?: number;
}

export interface ThumbnailResult {
  asset_id: string;
  cache_path: string;
  data_url: string;
  is_newly_generated: boolean;
}

export interface ThumbnailCacheStats {
  file_count: number;
  total_bytes: number;
  cache_dir: string;
}

export interface ScanProgress {
  total_discovered: number;
  new_assets: number;
  modified_assets: number;
  unchanged_assets: number;
  current_file: string | null;
}

export interface ScanSummary {
  root_path: string;
  duration_ms: number;
  total_scanned: number;
  new_assets: number;
  modified_assets: number;
  unchanged_assets: number;
  missing_assets: number;
  errors: string[];
}

export interface Entity {
  id: string;
  entity_type: string;
  title: string;
  description: string | null;
  properties: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface Memory {
  id: string;
  title: string;
  content: string;
  category: string | null;
  metadata: Record<string, unknown>;
  recorded_at: string;
  created_at: string;
  updated_at: string;
}

export interface Collection {
  id: string;
  title: string;
  description: string | null;
  query: string | null;
  metadata: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface Relation {
  id: string;
  source_id: string;
  source_type: string;
  relation_type: string;
  target_id: string;
  target_type: string;
  metadata: Record<string, unknown>;
  created_at: string;
}

export interface CollectionItem {
  collection_id: string;
  item_id: string;
  item_type: string;
  position: number;
  added_at: string;
}

export interface TimelineItem {
  id: string;
  item_type: 'asset' | 'entity' | 'memory' | 'experience';
  timestamp: string;
  title: string;
  description: string | null;
  badge: string | null;
  metadata: Record<string, unknown>;
  track?: 'personal' | 'system';
  occurred_precision?: string;
}

export interface TimelineFilter {
  item_types?: string[];
  track?: 'personal' | 'system' | 'all';
  limit?: number;
  offset?: number;
}

export interface VaultManifest {
  manifest_version: string;
  schema_version?: number;
  created_at: string;
  vault_info: VaultInfo;
  stats: VaultStats;
  assets_count: number;
  entities_count: number;
  memories_count: number;
  collections_count: number;
  relations_count: number;
  external_references_count?: number;
  experiences_count?: number;
  source_roots_count?: number;
  asset_suppressions_count?: number;
  collection_items_count?: number;
  game_activities_count?: number;
  covers_count?: number;
  achievement_schemas_count?: number;
  saves_count?: number;
}

export interface BackupResult {
  backup_path: string;
  manifest: VaultManifest;
  duration_ms: number;
}

export interface RestoreResult {
  restored_assets: number;
  restored_entities: number;
  restored_memories: number;
  restored_collections: number;
  restored_collection_items?: number;
  restored_relations: number;
  restored_external_references?: number;
  restored_experiences?: number;
  restored_source_roots?: number;
  restored_asset_suppressions?: number;
  restored_game_activities?: number;
  restored_covers?: number;
  restored_achievement_schemas?: number;
  duration_ms: number;
}

export interface BackupArchiveEntry {
  name: string;
  path: string;
  created_at: string;
  manifest_version: string;
  entities_count: number;
  assets_count: number;
  covers_count: number;
  achievement_schemas_count: number;
  saves_count: number;
  game_activities_count: number;
  collections_count: number;
  collection_items_count: number;
  size_bytes: number;
}

export interface VaultDoctorReport {
  total_assets: number;
  active_assets: number;
  missing_assets: string[];
  database_size_bytes: number;
  integrity_ok: boolean;
  integrity_message: string;
}

export type SuggestionType = 'relation' | 'tag' | 'cluster';

export interface Suggestion {
  id: string;
  suggestion_type: SuggestionType;
  title: string;
  description: string;
  confidence: number;
  source_id: string;
  source_name: string;
  target_id?: string;
  target_name?: string;
  relation_type?: string;
  tags: string[];
  action_payload?: Record<string, unknown>;
}

export interface SmartInsightsReport {
  total_suggestions: number;
  relation_suggestions: Suggestion[];
  tag_suggestions: Suggestion[];
  cluster_suggestions: Suggestion[];
}

export interface BatchApplyResult {
  total_attempted: number;
  success_count: number;
  failure_count: number;
  skipped_count: number;
  errors: string[];
}

export interface VaultSearchResultItem {
  id: string;
  category: 'asset' | 'entity' | 'collection' | 'memory';
  title: string;
  subtitle: string;
  badge?: string;
}

export interface VaultSearchResults {
  items: VaultSearchResultItem[];
  total_matches: number;
}

export interface ExternalReference {
  id: string;
  entity_id: string | null;
  provider: string;
  title: string;
  url: string;
  description: string | null;
  metadata: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export type WorkType =
  | 'anime'
  | 'manga'
  | 'game'
  | 'movie'
  | 'tv_series'
  | 'music'
  | 'album'
  | 'book'
  | 'novel'
  | 'documentary'
  | 'other';

export type RecordStatus =
  | 'planned'
  | 'in_progress'
  | 'completed'
  | 'paused'
  | 'dropped'
  | 'revisit'
  | 'archived'
  | 'unknown';

export type ProgressPositionType =
  | 'episode'
  | 'chapter'
  | 'page'
  | 'minute'
  | 'percentage'
  | string;

export interface WorkProgress {
  position: number;
  position_type: ProgressPositionType;
  total_positions: number | null;
  unit: string | null;
  updated_at: string;
}

export interface WorkMetadata {
  work_type: WorkType;
  status: RecordStatus;
  original_title: string | null;
  release_year: number | null;
  start_date: string | null;
  end_date: string | null;
  cover_asset_id: string | null;
  rating: number | null;
  progress?: WorkProgress | null;
  aliases?: string[];
  type_metadata?: Record<string, unknown> | null;
}

export interface ExperienceEntry {
  id: string;
  subject_type: string;
  subject_id: string;
  event_type: string;
  title?: string | null;
  note?: string | null;
  occurred_value?: string | null;
  occurred_precision: 'unknown' | 'year' | 'month' | 'day' | 'instant';
  context_json: Record<string, unknown>;
  visibility: 'normal' | 'archived';
  created_at: string;
  updated_at: string;
}

export interface ExperienceLink {
  experience_id: string;
  linked_type: 'asset' | 'memory' | 'external_reference';
  linked_id: string;
  relation_type: string;
  position: number;
}

export interface WorkSummary {
  entity: Entity;
  work_metadata: WorkMetadata | null;
  relations: Relation[];
  linked_assets: Asset[];
  linked_memories: Memory[];
  linked_collections: Collection[];
  external_references: ExternalReference[];
  experiences: ExperienceEntry[];
}

export interface GameActivityRecord {
  id: string;
  work_id: string;
  provider: string;
  source_key: string;
  external_id: string;
  source_label?: string | null;
  title_hint?: string | null;
  playtime_seconds: number;
  peak_seen_seconds: number;
  launch_count?: number | null;
  first_played_at?: string | null;
  last_played_at?: string | null;
  source_exported_at?: number | null;
  last_import_sha256?: string | null;
  updated_at: string;
}

export interface SwitchProfilePreview {
  user_id: string;
  user_name: string;
  title_count: number;
}

export type SwitchGameMatchStatus = 'ExactMapped' | 'SuggestedMatch' | 'NewGame';

export interface SwitchGameCandidatePreview {
  external_id: string;
  title_name: string;
  playtime_seconds: number;
  playtime_hours: number;
  launches?: number | null;
  first_played_at?: string | null;
  last_played_at?: string | null;
  match_status: SwitchGameMatchStatus;
  matched_work_id?: string | null;
  matched_work_title?: string | null;
  existing_playtime_seconds?: number | null;
  existing_peak_seconds?: number | null;
  is_time_decreased: boolean;
  is_duplicate_snapshot: boolean;
  warning?: string | null;
}

export interface SwitchImportPreview {
  file_sha256: string;
  export_timestamp?: number | null;
  export_version?: string | null;
  profiles: SwitchProfilePreview[];
  selected_user_id: string;
  selected_user_name: string;
  games: SwitchGameCandidatePreview[];
  total_games: number;
  new_games_count: number;
  matched_games_count: number;
  warning_count: number;
}

export type SwitchImportAction =
  | { type: 'LinkExistingWork'; work_id: string }
  | { type: 'CreateNewWork'; title: string }
  | { type: 'Skip' };

export interface SwitchImportItemDecision {
  external_id: string;
  title_hint: string;
  playtime_seconds: number;
  launch_count?: number | null;
  first_played_at?: string | null;
  last_played_at?: string | null;
  action: SwitchImportAction;
}

export interface SwitchImportDecision {
  file_sha256: string;
  selected_user_id: string;
  user_label?: string | null;
  source_exported_at?: number | null;
  items: SwitchImportItemDecision[];
}

export interface SwitchImportOutcome {
  imported_records: number;
  created_works: number;
  updated_records: number;
  skipped_records: number;
}

export interface CoverCandidate {
  provider: string;
  title: string;
  image_url: string;
  aspect_ratio: '1:1' | '2:3' | 'landscape';
  description?: string | null;
}

export interface AutoMatchResult {
  matched_count: number;
  skipped_count: number;
  failed_count: number;
  matched_titles: string[];
}

export interface AutoMatchProgress {
  current: number;
  total: number;
  work_id: string;
  title: string;
  matched_count: number;
  failed_count: number;
  skipped_count: number;
}

export interface AiServiceStatus {
  online: boolean;
  endpoint: string;
  model: string;
  latency_ms?: number | null;
  message?: string | null;
}

export interface AiGameAnalysis {
  canonical_title: string;
  english_title?: string | null;
  steam_appid?: string | null;
  switch_title_id?: string | null;
}

export interface ResolvedAchievement {
  api_name: string;
  name: string;
  description: string;
  icon_url?: string | null;
  unlock_time?: number | null;
  achieved: boolean;
  source?: string | null;
}

export interface ParsedPcSave {
  game_key: string;
  steam_appid: string;
  title_hint: string;
  save_path: string;
  playtime_seconds: number;
  summary_label: string;
  characters: {
    slot: number;
    name: string;
    level: number;
    playtime_seconds: number;
  }[];
  last_modified_at?: string | null;
}

export interface PcOfflineGameCandidate {
  appid: string;
  title: string;
  sources: string[];
  playtime_seconds: number;
  playtime_hours: number;
  save_path?: string | null;
  save_summary?: string | null;
  unlocked_achievements: number;
  total_achievements?: number | null;
  recent_achievements: ResolvedAchievement[];
  last_played_at?: string | null;
  match_status: SwitchGameMatchStatus;
  matched_work_id?: string | null;
  matched_work_title?: string | null;
}

export interface PcOfflineSyncPreview {
  candidates: PcOfflineGameCandidate[];
  total_found: number;
  matched_count: number;
  new_count: number;
}

export interface PcOfflineSyncItemDecision {
  appid: string;
  title: string;
  playtime_seconds: number;
  save_path?: string | null;
  save_summary?: string | null;
  unlocked_achievements: number;
  total_achievements?: number | null;
  last_played_at?: string | null;
  sources: string[];
  action: SwitchImportAction;
}

export interface PcOfflineSyncOutcome {
  synced_records: number;
  created_works: number;
  updated_works: number;
  skipped: number;
}

export interface WorkAchievementStatus {
  appid: string;
  game_name?: string | null;
  unlocked_count: number;
  total_count: number;
  sources: string[];
  items: ResolvedAchievement[];
}

export interface ActivePlaySession {
  work_id: string;
  work_title: string;
  executable_path: string;
  started_at_unix: number;
}

export interface PcSessionEvent {
  active?: ActivePlaySession | null;
  last_completed?: {
    work_id: string;
    work_title: string;
    elapsed_seconds: number;
    total_playtime_seconds: number;
    launch_count: number;
  } | null;
}

export interface AchievementToastPayload {
  appid: string;
  game_name: string;
  api_name: string;
  title: string;
  description: string;
  icon_url?: string | null;
  unlocked_count: number;
  total_count?: number | null;
  source: string;
}

export type BangumiPrivacyMode = 'nsfw_private' | 'all_private' | 'all_public';
export type BangumiConflictPolicy = 'conservative_merge' | 'prefer_remote' | 'prefer_local';
export type BangumiSyncMode = 'bidirectional' | 'push_only' | 'pull_only';
export type BangumiSyncActionKind =
  | 'push_create'
  | 'push_update'
  | 'pull_create'
  | 'pull_update'
  | 'in_sync'
  | 'skipped_unbound';

export interface BangumiBoundCounts {
  manga_bound: number;
  manga_unbound: number;
  game_bound: number;
  game_unbound: number;
  anime_bound: number;
  anime_unbound: number;
}

export interface BangumiSyncStatus {
  configured: boolean;
  token_preview?: string | null;
  user_id?: number | null;
  username?: string | null;
  nickname?: string | null;
  privacy_mode: BangumiPrivacyMode;
  conflict_policy: BangumiConflictPolicy;
  sync_manga: boolean;
  sync_games: boolean;
  sync_anime: boolean;
  last_synced_at?: string | null;
  bound_counts: BangumiBoundCounts;
  cached_nsfw_count: number;
}

export interface BangumiSyncItemPreview {
  action: BangumiSyncActionKind;
  work_type: string;
  subject_id?: number | null;
  work_id?: string | null;
  title: string;
  local_status?: string | null;
  remote_status?: string | null;
  local_progress?: number | null;
  remote_progress?: number | null;
  is_nsfw?: boolean | null;
  will_be_private?: boolean | null;
  reason: string;
}

export interface BangumiSyncPreview {
  username: string;
  nickname?: string | null;
  privacy_mode: BangumiPrivacyMode;
  conflict_policy: BangumiConflictPolicy;
  push_create_count: number;
  push_update_count: number;
  pull_create_count: number;
  pull_update_count: number;
  in_sync_count: number;
  skipped_unbound_count: number;
  items: BangumiSyncItemPreview[];
}

export interface BangumiSyncExecutionResult {
  mode: BangumiSyncMode;
  pushed_created: number;
  pushed_updated: number;
  pulled_created: number;
  pulled_updated: number;
  in_sync: number;
  skipped_unbound: number;
  nsfw_private_count: number;
  public_count: number;
  errors: string[];
  duration_ms: number;
  synced_at: string;
}


