import React, { useState, useEffect } from 'react';
import {
  VaultInfo,
  BackupResult,
  RestoreResult,
  VaultDoctorReport,
  ThumbnailCacheStats,
  BackupArchiveEntry,
  BangumiSyncStatus,
  BangumiPrivacyMode,
  BangumiConflictPolicy,
  BangumiSyncMode,
  BangumiSyncPreview,
  BangumiSyncExecutionResult,
  BangumiSyncActionKind,
} from '../types';
import {
  ShieldCheck,
  HardDrive,
  Database,
  Globe,
  Check,
  Archive,
  RotateCcw,
  Stethoscope,
  Sparkles,
  AlertTriangle,
  FolderOpen,
  Terminal,
  Cpu,
  Sun,
  Moon,
  Monitor,
  Image as ImageIcon,
  RefreshCw,
  Trash2,
  ExternalLink,
  Clock,
  Cloud,
  Upload,
  Download,
  Lock,
  Eye,
  KeyRound,
  Unlink,
} from 'lucide-react';
import { useI18n, Locale } from '../i18n';
import { useTheme, Theme } from '../theme';
import { invoke } from '@tauri-apps/api/core';

interface SettingsViewProps {
  vaultInfo: VaultInfo | null;
  onRefresh?: () => Promise<void>;
}

export const SettingsView: React.FC<SettingsViewProps> = ({ vaultInfo, onRefresh }) => {
  const { locale, setLocale, t } = useI18n();
  const { theme, setTheme } = useTheme();

  // Backup & Restore states
  const [isExporting, setIsExporting] = useState(false);
  const [backupResult, setBackupResult] = useState<BackupResult | null>(null);
  const [backupError, setBackupError] = useState<string | null>(null);
  const [recentBackups, setRecentBackups] = useState<BackupArchiveEntry[]>([]);
  const [loadingBackups, setLoadingBackups] = useState(false);

  const [isRestoring, setIsRestoring] = useState(false);
  const [restoreResult, setRestoreResult] = useState<RestoreResult | null>(null);
  const [restoreError, setRestoreError] = useState<string | null>(null);

  // Doctor states
  const [isCheckingDoctor, setIsCheckingDoctor] = useState(false);
  const [doctorReport, setDoctorReport] = useState<VaultDoctorReport | null>(null);
  const [isCleaning, setIsCleaning] = useState(false);
  const [cleanMessage, setCleanMessage] = useState<string | null>(null);

  // Thumbnail Cache states
  const [cacheStats, setCacheStats] = useState<ThumbnailCacheStats | null>(null);
  const [clearingCache, setClearingCache] = useState(false);

  // Bangumi Cloud Sync states
  const [bgmStatus, setBgmStatus] = useState<BangumiSyncStatus | null>(null);
  const [bgmTokenInput, setBgmTokenInput] = useState('');
  const [bgmPrivacyMode, setBgmPrivacyMode] = useState<BangumiPrivacyMode>('nsfw_private');
  const [bgmConflictPolicy, setBgmConflictPolicy] = useState<BangumiConflictPolicy>('conservative_merge');
  const [bgmSyncManga, setBgmSyncManga] = useState(true);
  const [bgmSyncGames, setBgmSyncGames] = useState(true);
  const [bgmSyncAnime, setBgmSyncAnime] = useState(true);
  const [bgmSaving, setBgmSaving] = useState(false);
  const [bgmPreviewing, setBgmPreviewing] = useState(false);
  const [bgmSyncing, setBgmSyncing] = useState(false);
  const [bgmPreview, setBgmPreview] = useState<BangumiSyncPreview | null>(null);
  const [bgmExecResult, setBgmExecResult] = useState<BangumiSyncExecutionResult | null>(null);
  const [bgmError, setBgmError] = useState<string | null>(null);

  const safeInvoke = async <T,>(cmd: string, args?: Record<string, unknown>): Promise<T | null> => {
    try {
      return await invoke<T>(cmd, args);
    } catch (err) {
      console.warn(`[Tauri IPC] '${cmd}' failed:`, err);
      return null;
    }
  };

  const loadCacheStats = async () => {
    const stats = await safeInvoke<ThumbnailCacheStats>('get_thumbnail_cache_stats');
    if (stats) setCacheStats(stats);
  };

  const loadRecentBackups = async () => {
    setLoadingBackups(true);
    try {
      const list = await safeInvoke<BackupArchiveEntry[]>('list_recent_backups');
      if (list) setRecentBackups(list);
    } finally {
      setLoadingBackups(false);
    }
  };

  const loadBangumiStatus = async () => {
    const status = await safeInvoke<BangumiSyncStatus>('get_bangumi_sync_status');
    if (status) {
      setBgmStatus(status);
      setBgmPrivacyMode(status.privacy_mode);
      setBgmConflictPolicy(status.conflict_policy);
      setBgmSyncManga(status.sync_manga);
      setBgmSyncGames(status.sync_games);
      setBgmSyncAnime(status.sync_anime);
    }
  };

  useEffect(() => {
    loadCacheStats();
    loadRecentBackups();
    loadBangumiStatus();
  }, []);

  const handleSaveBangumiConfig = async () => {
    setBgmSaving(true);
    setBgmError(null);
    try {
      const saved = await invoke<BangumiSyncStatus>('save_bangumi_sync_config', {
        token: bgmTokenInput.trim() ? bgmTokenInput.trim() : null,
        privacyMode: bgmPrivacyMode,
        conflictPolicy: bgmConflictPolicy,
        syncManga: bgmSyncManga,
        syncGames: bgmSyncGames,
        syncAnime: bgmSyncAnime,
      });
      setBgmStatus(saved);
      setBgmTokenInput('');
      setBgmPreview(null);
    } catch (err) {
      setBgmError(err instanceof Error ? err.message : String(err));
    } finally {
      setBgmSaving(false);
    }
  };

  const handleClearBangumiConfig = async () => {
    if (!window.confirm('确定断开 Bangumi Token 连接吗？（本地 Vault 作品与外链不会被删除）')) return;
    setBgmSaving(true);
    setBgmError(null);
    try {
      await invoke('clear_bangumi_sync_config');
      setBgmTokenInput('');
      setBgmPreview(null);
      setBgmExecResult(null);
      await loadBangumiStatus();
    } catch (err) {
      setBgmError(err instanceof Error ? err.message : String(err));
    } finally {
      setBgmSaving(false);
    }
  };

  const handlePreviewBangumiSync = async () => {
    setBgmPreviewing(true);
    setBgmError(null);
    setBgmPreview(null);
    try {
      const preview = await invoke<BangumiSyncPreview>('preview_bangumi_sync', {
        includeManga: bgmSyncManga,
        includeGames: bgmSyncGames,
        includeAnime: bgmSyncAnime,
      });
      setBgmPreview(preview);
    } catch (err) {
      setBgmError(err instanceof Error ? err.message : String(err));
    } finally {
      setBgmPreviewing(false);
    }
  };

  const handleExecuteBangumiSync = async (mode: BangumiSyncMode) => {
    setBgmSyncing(true);
    setBgmError(null);
    setBgmExecResult(null);
    try {
      const res = await invoke<BangumiSyncExecutionResult>('execute_bangumi_sync', {
        mode,
        includeManga: bgmSyncManga,
        includeGames: bgmSyncGames,
        includeAnime: bgmSyncAnime,
      });
      setBgmExecResult(res);
      setBgmPreview(null);
      await loadBangumiStatus();
      if (onRefresh) {
        await onRefresh();
      }
    } catch (err) {
      setBgmError(err instanceof Error ? err.message : String(err));
    } finally {
      setBgmSyncing(false);
    }
  };

  const bgmActionBadge = (action: BangumiSyncActionKind) => {
    switch (action) {
      case 'push_create':
        return { label: '推送新建', cls: 'bg-sky-500/15 text-sky-300 border-sky-500/30' };
      case 'push_update':
        return { label: '推送更新', cls: 'bg-indigo-500/15 text-indigo-300 border-indigo-500/30' };
      case 'pull_create':
        return { label: '拉取新建', cls: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30' };
      case 'pull_update':
        return { label: '拉取更新', cls: 'bg-teal-500/15 text-teal-300 border-teal-500/30' };
      case 'skipped_unbound':
        return { label: '未绑定跳过', cls: 'bg-neutral-800 text-neutral-400 border-neutral-700' };
      default:
        return { label: '已同步', cls: 'bg-neutral-800 text-neutral-300 border-neutral-700' };
    }
  };

  const handleClearCache = async () => {
    setClearingCache(true);
    try {
      await safeInvoke('clear_thumbnail_cache');
      await loadCacheStats();
    } finally {
      setClearingCache(false);
    }
  };

  const languages: { code: Locale; label: string; desc: string }[] = [
    { code: 'zh-CN', label: t.settings.langZh, desc: '默认语言 (Default)' },
    { code: 'en-US', label: t.settings.langEn, desc: 'English (US)' },
  ];

  const themes: { code: Theme; label: string; icon: React.ComponentType<{ className?: string }> }[] = [
    { code: 'dark', label: t.settings.themeDark, icon: Moon },
    { code: 'light', label: t.settings.themeLight, icon: Sun },
    { code: 'system', label: t.settings.themeSystem, icon: Monitor },
  ];

  // Handle Quick Backup to default backups folder
  const handleQuickBackup = async () => {
    setIsExporting(true);
    setBackupResult(null);
    setBackupError(null);
    try {
      const res = await invoke<BackupResult>('export_backup', {
        destinationDir: undefined,
      });
      setBackupResult(res);
      await loadRecentBackups();
    } catch (err) {
      setBackupError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsExporting(false);
    }
  };

  // Handle Custom Folder Export Backup (cancelling folder picker aborts cleanly)
  const handleCustomBackup = async () => {
    setBackupError(null);
    let chosenDir: string | null = null;
    try {
      chosenDir = await invoke<string | null>('pick_folder');
    } catch (err) {
      setBackupError(err instanceof Error ? err.message : String(err));
      return;
    }
    if (!chosenDir) return;

    setIsExporting(true);
    setBackupResult(null);
    try {
      const res = await invoke<BackupResult>('export_backup', {
        destinationDir: chosenDir,
      });
      setBackupResult(res);
      await loadRecentBackups();
    } catch (err) {
      setBackupError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsExporting(false);
    }
  };

  // Restore from a chosen path (picker or recent snapshot)
  const handleRestoreFromPath = async (targetPath: string) => {
    if (!window.confirm(t.settings.restoreConfirm)) return;

    setIsRestoring(true);
    setRestoreResult(null);
    setRestoreError(null);
    try {
      const res = await invoke<RestoreResult>('restore_backup', {
        backupPath: targetPath,
      });
      setRestoreResult(res);
      if (onRefresh) {
        await onRefresh();
      }
    } catch (err) {
      setRestoreError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsRestoring(false);
    }
  };

  // Handle Restore Backup via folder picker
  const handleRestoreBackup = async () => {
    setRestoreError(null);
    let chosenDir: string | null = null;
    try {
      chosenDir = await invoke<string | null>('pick_folder');
    } catch (err) {
      setRestoreError(err instanceof Error ? err.message : String(err));
      return;
    }
    if (!chosenDir) return;
    await handleRestoreFromPath(chosenDir);
  };

  const handleOpenPath = async (targetPath: string) => {
    await safeInvoke('open_in_file_manager', { path: targetPath });
  };

  // Handle Doctor Inspection
  const handleRunDoctor = async () => {
    setIsCheckingDoctor(true);
    setCleanMessage(null);
    try {
      const report = await safeInvoke<VaultDoctorReport>('doctor_inspect');
      if (report) {
        setDoctorReport(report);
      }
    } finally {
      setIsCheckingDoctor(false);
    }
  };

  // Handle Doctor Cleanup & Vacuum
  const handleDoctorCleanup = async () => {
    setIsCleaning(true);
    try {
      const count = await safeInvoke<number>('doctor_cleanup_missing');
      setCleanMessage(
        (t.settings.cleanSuccess || 'Cleanup successful!').replace('{count}', (count ?? 0).toString())
      );
      // Re-inspect
      await handleRunDoctor();
      if (onRefresh) {
        await onRefresh();
      }
    } finally {
      setIsCleaning(false);
    }
  };

  const formatBytes = (bytes: number) => {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  };

  return (
    <div className="space-y-6 max-w-4xl pb-10">
      <div>
        <h3 className="text-base font-semibold text-neutral-100">{t.settings.title}</h3>
        <p className="text-xs text-neutral-400">{t.settings.subtitle}</p>
      </div>

      <div className="space-y-4">
        {/* Vault Backup & Export Section */}
        <div className="p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <Archive className="w-4 h-4 text-amber-400" />
            <span>{t.settings.backupTitle}</span>
          </div>
          <p className="text-xs text-neutral-400 leading-relaxed">
            {t.settings.backupDesc}
          </p>

          <div className="p-3 rounded-lg bg-neutral-950/70 border border-neutral-800/80 text-[11px] text-neutral-400 space-y-1.5">
            <div className="text-neutral-300 font-medium">完整迁移覆盖范围（含 SHA-256 校验）：</div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-1 text-neutral-400">
              <div>• 作品库、别名、评分、进度、Steam AppID 与已解锁成就清单</div>
              <div>• 精选集与条目映射 (`collections` + `collection_items`)</div>
              <div>• Switch / PC 游玩时长与活动记录 (`game_activity_records`)</div>
              <div>• 托管高清封面 (`media/covers`) 与成就定义缓存 (`cache/steam_achievements`)</div>
              <div>• 已绑定本地存档文件 (`saves/`, ≤50MB/文件) 与完整 `vault.db` 快照</div>
              <div>• 记忆手记 (JSON + Markdown)、感想评价与关联关系网</div>
            </div>
          </div>

          <div className="pt-1 flex flex-wrap items-center gap-2.5">
            <button
              onClick={handleQuickBackup}
              disabled={isExporting}
              className="flex items-center space-x-2 px-3.5 py-2 rounded-lg bg-amber-600 hover:bg-amber-500 disabled:opacity-50 text-white text-xs font-medium shadow-sm transition-colors"
            >
              <Archive className="w-3.5 h-3.5" />
              <span>{isExporting ? t.settings.exporting : '一键快速备份（默认目录）'}</span>
            </button>
            <button
              onClick={handleCustomBackup}
              disabled={isExporting}
              className="flex items-center space-x-2 px-3.5 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-750 disabled:opacity-50 text-neutral-200 text-xs font-medium border border-neutral-700 transition-colors"
            >
              <FolderOpen className="w-3.5 h-3.5 text-amber-400" />
              <span>{t.settings.exportBackupBtn}（自定义目录）</span>
            </button>
          </div>

          {backupError && (
            <div className="p-3 rounded-lg bg-rose-950/30 border border-rose-500/40 text-xs text-rose-300 flex items-center space-x-2">
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
              <span className="break-all">备份失败：{backupError}</span>
            </div>
          )}

          {backupResult && (
            <div className="mt-3 p-3.5 rounded-lg bg-neutral-950 border border-amber-500/30 text-xs space-y-2">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center space-x-1.5 text-amber-400 font-medium">
                  <Check className="w-4 h-4 text-emerald-400" />
                  <span>{t.settings.exportSuccess}</span>
                </div>
                <button
                  onClick={() => handleOpenPath(backupResult.backup_path)}
                  className="flex items-center space-x-1 px-2 py-1 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-[11px] transition-colors"
                >
                  <ExternalLink className="w-3 h-3" />
                  <span>打开目录</span>
                </button>
              </div>
              <p className="font-mono text-[11px] text-neutral-300 bg-neutral-900 p-2 rounded break-all select-text">
                {backupResult.backup_path}
              </p>
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-[11px] text-neutral-400 pt-1">
                <div>
                  实体作品: <span className="text-neutral-200 font-mono">{backupResult.manifest.entities_count}</span>
                </div>
                <div>
                  托管封面: <span className="text-neutral-200 font-mono">{backupResult.manifest.covers_count ?? 0}</span>
                </div>
                <div>
                  成就定义: <span className="text-neutral-200 font-mono">{backupResult.manifest.achievement_schemas_count ?? 0}</span>
                </div>
                <div>
                  游玩记录: <span className="text-neutral-200 font-mono">{backupResult.manifest.game_activities_count ?? 0}</span>
                </div>
                <div>
                  精选集/条目: <span className="text-neutral-200 font-mono">{backupResult.manifest.collections_count} / {backupResult.manifest.collection_items_count ?? 0}</span>
                </div>
                <div>
                  本地存档: <span className="text-neutral-200 font-mono">{backupResult.manifest.saves_count ?? 0}</span>
                </div>
                <div>
                  资产/手记: <span className="text-neutral-200 font-mono">{backupResult.manifest.assets_count} / {backupResult.manifest.memories_count}</span>
                </div>
                <div>
                  耗时: <span className="text-neutral-200 font-mono">{backupResult.duration_ms} ms</span>
                </div>
              </div>
            </div>
          )}

          {/* Recent Backup Snapshots */}
          <div className="pt-2 border-t border-neutral-800/80 space-y-2">
            <div className="flex items-center justify-between text-xs">
              <div className="flex items-center space-x-1.5 text-neutral-300 font-medium">
                <Clock className="w-3.5 h-3.5 text-amber-400" />
                <span>最近默认备份快照 ({recentBackups.length})</span>
              </div>
              <button
                onClick={loadRecentBackups}
                disabled={loadingBackups}
                className="flex items-center space-x-1 px-2 py-1 rounded hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200 text-[11px] transition-colors"
              >
                <RefreshCw className={`w-3 h-3 ${loadingBackups ? 'animate-spin' : ''}`} />
                <span>刷新</span>
              </button>
            </div>

            {recentBackups.length === 0 ? (
              <div className="text-[11px] text-neutral-500 py-1">
                默认目录暂无备份快照，点击上方“一键快速备份”即可创建完整快照。
              </div>
            ) : (
              <div className="space-y-1.5 max-h-56 overflow-y-auto pr-1">
                {recentBackups.map((snap) => (
                  <div
                    key={snap.path}
                    className="p-2.5 rounded-lg bg-neutral-950/80 border border-neutral-800 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2 text-[11px]"
                  >
                    <div className="min-w-0 space-y-0.5">
                      <div className="font-mono text-neutral-200 truncate">{snap.name}</div>
                      <div className="text-neutral-400 flex flex-wrap gap-x-3 gap-y-0.5">
                        <span>时间: {new Date(snap.created_at).toLocaleString()}</span>
                        <span>大小: {formatBytes(snap.size_bytes)}</span>
                        <span>实体: {snap.entities_count}</span>
                        <span>封面: {snap.covers_count}</span>
                        <span>成就定义: {snap.achievement_schemas_count}</span>
                        <span>存档: {snap.saves_count}</span>
                      </div>
                    </div>
                    <div className="flex items-center space-x-1.5 shrink-0">
                      <button
                        onClick={() => handleOpenPath(snap.path)}
                        className="px-2 py-1 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-300 transition-colors"
                      >
                        打开目录
                      </button>
                      <button
                        onClick={() => handleRestoreFromPath(snap.path)}
                        disabled={isRestoring}
                        className="px-2 py-1 rounded bg-sky-600/20 hover:bg-sky-600/30 border border-sky-500/40 text-sky-300 transition-colors disabled:opacity-50"
                      >
                        恢复
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        {/* Bangumi Cloud Sync Section */}
        <div className="p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
              <Cloud className="w-4 h-4 text-pink-400" />
              <span>Bangumi 云端同步 (bgm.tv)</span>
              {bgmStatus?.configured && (
                <span className="px-2 py-0.5 rounded-full text-[10px] font-medium bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                  已连接
                </span>
              )}
            </div>
            <button
              onClick={() => safeInvoke('open_external_url', { url: 'https://next.bgm.tv/demo/access-token' })}
              className="flex items-center space-x-1 px-2.5 py-1 rounded-md bg-neutral-800 hover:bg-neutral-700 text-neutral-300 text-[11px] transition-colors"
            >
              <ExternalLink className="w-3 h-3 text-pink-400" />
              <span>获取 / 管理 Bangumi Token</span>
            </button>
          </div>

          <p className="text-xs text-neutral-400 leading-relaxed">
            通过 Personal Access Token 与 Bangumi 账号双向同步漫画、游戏与动画收藏进度。Token 仅保存在本地 Vault 隐私配置（<code className="font-mono text-neutral-300">.looma/bangumi_sync.json</code>），不会写入备份包或代码仓库。
          </p>

          {/* Status & Binding Summary */}
          <div className="p-3 rounded-lg bg-neutral-950/70 border border-neutral-800/80 text-[11px] space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              {bgmStatus?.configured ? (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-neutral-300">
                  <span>
                    账号: <strong className="text-neutral-100">{bgmStatus.nickname || bgmStatus.username}</strong>
                    {bgmStatus.user_id ? <span className="text-neutral-500 font-mono"> (uid: {bgmStatus.user_id})</span> : null}
                  </span>
                  {bgmStatus.token_preview && (
                    <span className="font-mono text-neutral-400">Token: {bgmStatus.token_preview}</span>
                  )}
                </div>
              ) : (
                <span className="text-neutral-400">尚未连接 Bangumi 账号，请在下方输入 Personal Access Token 验证保存。</span>
              )}
              {bgmStatus?.last_synced_at && (
                <span className="text-neutral-500">
                  上次同步: {new Date(bgmStatus.last_synced_at).toLocaleString()}
                </span>
              )}
            </div>

            {bgmStatus && (
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-neutral-400 pt-1 border-t border-neutral-800/60">
                <div>
                  漫画已绑定:{' '}
                  <span className="text-neutral-200 font-mono">
                    {bgmStatus.bound_counts.manga_bound} / {bgmStatus.bound_counts.manga_bound + bgmStatus.bound_counts.manga_unbound}
                  </span>
                </div>
                <div>
                  游戏已绑定:{' '}
                  <span className="text-neutral-200 font-mono">
                    {bgmStatus.bound_counts.game_bound} / {bgmStatus.bound_counts.game_bound + bgmStatus.bound_counts.game_unbound}
                  </span>
                </div>
                <div>
                  动画已绑定:{' '}
                  <span className="text-neutral-200 font-mono">
                    {bgmStatus.bound_counts.anime_bound} / {bgmStatus.bound_counts.anime_bound + bgmStatus.bound_counts.anime_unbound}
                  </span>
                </div>
                <div>
                  NSFW 已检测缓存:{' '}
                  <span className="text-neutral-200 font-mono">{bgmStatus.cached_nsfw_count}</span>
                </div>
              </div>
            )}
          </div>

          {/* Token & Policy Controls */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
            <div className="md:col-span-2 space-y-1">
              <label className="text-[11px] text-neutral-400 flex items-center space-x-1">
                <KeyRound className="w-3 h-3 text-pink-400" />
                <span>Personal Access Token</span>
              </label>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  type="password"
                  value={bgmTokenInput}
                  onChange={(e) => setBgmTokenInput(e.target.value)}
                  placeholder={bgmStatus?.configured ? '留空表示保留当前已保存的 Token（仅更新下方策略设置）' : '粘贴 Bangumi Personal Access Token...'}
                  className="flex-1 min-w-[220px] px-3 py-2 rounded-lg bg-neutral-950 border border-neutral-800 text-xs text-neutral-100 placeholder:text-neutral-600 focus:outline-none focus:border-pink-500/60 font-mono"
                />
                <button
                  onClick={handleSaveBangumiConfig}
                  disabled={bgmSaving || (!bgmStatus?.configured && !bgmTokenInput.trim())}
                  className="flex items-center space-x-1.5 px-3.5 py-2 rounded-lg bg-pink-600 hover:bg-pink-500 disabled:opacity-50 text-white text-xs font-medium transition-colors"
                >
                  <Check className="w-3.5 h-3.5" />
                  <span>{bgmSaving ? '验证中...' : '验证并保存'}</span>
                </button>
                {bgmStatus?.configured && (
                  <button
                    onClick={handleClearBangumiConfig}
                    disabled={bgmSaving}
                    className="flex items-center space-x-1.5 px-3 py-2 rounded-lg bg-neutral-800 hover:bg-rose-950/50 border border-neutral-700 hover:border-rose-500/40 text-neutral-300 hover:text-rose-300 text-xs transition-colors disabled:opacity-50"
                  >
                    <Unlink className="w-3.5 h-3.5" />
                    <span>断开连接</span>
                  </button>
                )}
              </div>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] text-neutral-400 flex items-center space-x-1">
                <Lock className="w-3 h-3 text-amber-400" />
                <span>隐私可见性策略</span>
              </label>
              <select
                value={bgmPrivacyMode}
                onChange={(e) => setBgmPrivacyMode(e.target.value as BangumiPrivacyMode)}
                className="w-full px-3 py-2 rounded-lg bg-neutral-950 border border-neutral-800 text-xs text-neutral-200 focus:outline-none focus:border-pink-500/60"
              >
                <option value="nsfw_private">仅 R18/NSFW 自动设为「仅自己可见」（推荐）</option>
                <option value="all_private">全部设为「仅自己可见」</option>
                <option value="all_public">全部公开可见</option>
              </select>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] text-neutral-400">进度 / 状态冲突策略</label>
              <select
                value={bgmConflictPolicy}
                onChange={(e) => setBgmConflictPolicy(e.target.value as BangumiConflictPolicy)}
                className="w-full px-3 py-2 rounded-lg bg-neutral-950 border border-neutral-800 text-xs text-neutral-200 focus:outline-none focus:border-pink-500/60"
              >
                <option value="conservative_merge">保守合并：较高进度与状态胜出，不降级不删除（推荐）</option>
                <option value="prefer_remote">以 Bangumi 为准（拉取时云端覆盖本地）</option>
                <option value="prefer_local">以 Looma 为准（推送时本地覆盖 Bangumi）</option>
              </select>
            </div>

            <div className="md:col-span-2 flex flex-wrap items-center gap-4 pt-1 text-xs text-neutral-300">
              <span className="text-[11px] text-neutral-400">同步范围:</span>
              <label className="inline-flex items-center space-x-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={bgmSyncManga}
                  onChange={(e) => setBgmSyncManga(e.target.checked)}
                  className="rounded border-neutral-700 bg-neutral-950 text-pink-500 focus:ring-0"
                />
                <span>漫画</span>
              </label>
              <label className="inline-flex items-center space-x-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={bgmSyncGames}
                  onChange={(e) => setBgmSyncGames(e.target.checked)}
                  className="rounded border-neutral-700 bg-neutral-950 text-pink-500 focus:ring-0"
                />
                <span>游戏</span>
              </label>
              <label className="inline-flex items-center space-x-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={bgmSyncAnime}
                  onChange={(e) => setBgmSyncAnime(e.target.checked)}
                  className="rounded border-neutral-700 bg-neutral-950 text-pink-500 focus:ring-0"
                />
                <span>动画</span>
              </label>
            </div>
          </div>

          {/* Sync Actions */}
          <div className="flex flex-wrap items-center gap-2 pt-1">
            <button
              onClick={handlePreviewBangumiSync}
              disabled={!bgmStatus?.configured || bgmPreviewing || bgmSyncing}
              className="flex items-center space-x-1.5 px-3 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-750 disabled:opacity-50 text-neutral-200 text-xs font-medium border border-neutral-700 transition-colors"
            >
              <Eye className="w-3.5 h-3.5 text-sky-400" />
              <span>{bgmPreviewing ? '计算差异中...' : '预览同步差异 (Diff)'}</span>
            </button>
            <button
              onClick={() => handleExecuteBangumiSync('bidirectional')}
              disabled={!bgmStatus?.configured || bgmPreviewing || bgmSyncing}
              className="flex items-center space-x-1.5 px-3.5 py-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-white text-xs font-medium transition-colors"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${bgmSyncing ? 'animate-spin' : ''}`} />
              <span>{bgmSyncing ? '正在同步 Bangumi...' : '执行双向同步'}</span>
            </button>
            <button
              onClick={() => handleExecuteBangumiSync('pull_only')}
              disabled={!bgmStatus?.configured || bgmPreviewing || bgmSyncing}
              className="flex items-center space-x-1.5 px-3 py-2 rounded-lg bg-emerald-600/20 hover:bg-emerald-600/30 border border-emerald-500/40 disabled:opacity-50 text-emerald-300 text-xs font-medium transition-colors"
            >
              <Download className="w-3.5 h-3.5" />
              <span>仅拉取回 Looma</span>
            </button>
            <button
              onClick={() => handleExecuteBangumiSync('push_only')}
              disabled={!bgmStatus?.configured || bgmPreviewing || bgmSyncing}
              className="flex items-center space-x-1.5 px-3 py-2 rounded-lg bg-sky-600/20 hover:bg-sky-600/30 border border-sky-500/40 disabled:opacity-50 text-sky-300 text-xs font-medium transition-colors"
            >
              <Upload className="w-3.5 h-3.5" />
              <span>仅推送到 Bangumi</span>
            </button>
          </div>

          {bgmError && (
            <div className="p-3 rounded-lg bg-rose-950/30 border border-rose-500/40 text-xs text-rose-300 flex items-center space-x-2">
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
              <span className="break-all">Bangumi 操作失败：{bgmError}</span>
            </div>
          )}

          {bgmPreview && (
            <div className="p-3.5 rounded-lg bg-neutral-950 border border-sky-500/30 text-xs space-y-3">
              <div className="flex flex-wrap items-center gap-2 text-[11px]">
                <span className="text-neutral-300 font-medium">同步差异预览：</span>
                <span className="px-2 py-0.5 rounded bg-sky-500/15 text-sky-300">推送新建 {bgmPreview.push_create_count}</span>
                <span className="px-2 py-0.5 rounded bg-indigo-500/15 text-indigo-300">推送更新 {bgmPreview.push_update_count}</span>
                <span className="px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-300">拉取新建 {bgmPreview.pull_create_count}</span>
                <span className="px-2 py-0.5 rounded bg-teal-500/15 text-teal-300">拉取更新 {bgmPreview.pull_update_count}</span>
                <span className="px-2 py-0.5 rounded bg-neutral-800 text-neutral-300">已一致 {bgmPreview.in_sync_count}</span>
                <span className="px-2 py-0.5 rounded bg-neutral-800 text-neutral-400">未绑定跳过 {bgmPreview.skipped_unbound_count}</span>
              </div>

              {bgmPreview.items.length === 0 ? (
                <div className="text-[11px] text-emerald-400">
                  全部已绑定条目均已与 Bangumi 完全一致，无需变更。
                </div>
              ) : (
                <div className="max-h-64 overflow-y-auto border border-neutral-800 rounded-md divide-y divide-neutral-800/80">
                  {bgmPreview.items.slice(0, 200).map((item, idx) => {
                    const badge = bgmActionBadge(item.action);
                    return (
                      <div key={`${item.subject_id ?? item.work_id ?? idx}`} className="p-2 flex flex-wrap items-center justify-between gap-2 text-[11px]">
                        <div className="min-w-0 flex-1 space-y-0.5">
                          <div className="flex items-center gap-1.5 flex-wrap">
                            <span className={`px-1.5 py-0.5 rounded border text-[10px] ${badge.cls}`}>{badge.label}</span>
                            <span className="px-1.5 py-0.5 rounded bg-neutral-800 text-neutral-300 text-[10px] uppercase">{item.work_type}</span>
                            <span className="text-neutral-100 font-medium truncate">{item.title}</span>
                            {item.subject_id ? (
                              <span className="font-mono text-neutral-500">#{item.subject_id}</span>
                            ) : null}
                          </div>
                          <div className="text-neutral-400 truncate">
                            {item.reason}
                            {item.local_status ? ` · 本地: ${item.local_status}${item.local_progress ? ` (${item.local_progress})` : ''}` : ''}
                            {item.remote_status ? ` · BGM: ${item.remote_status}${item.remote_progress ? ` (${item.remote_progress})` : ''}` : ''}
                          </div>
                        </div>
                        {item.action !== 'skipped_unbound' && (
                          <span className={`px-1.5 py-0.5 rounded text-[10px] shrink-0 ${
                            item.will_be_private === true
                              ? 'bg-amber-500/15 text-amber-300'
                              : item.will_be_private === false
                              ? 'bg-neutral-800 text-neutral-300'
                              : 'bg-neutral-800 text-neutral-500'
                          }`}>
                            {item.will_be_private === true ? '仅自己可见' : item.will_be_private === false ? '公开' : '同步时检测NSFW'}
                          </span>
                        )}
                      </div>
                    );
                  })}
                  {bgmPreview.items.length > 200 && (
                    <div className="p-2 text-center text-[11px] text-neutral-500">
                      仅显示前 200 条（共 {bgmPreview.items.length} 条差异/跳过记录）
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {bgmExecResult && (
            <div className="p-3.5 rounded-lg bg-neutral-950 border border-emerald-500/30 text-xs space-y-2">
              <div className="flex items-center justify-between text-emerald-400 font-medium">
                <div className="flex items-center space-x-1.5">
                  <Check className="w-4 h-4" />
                  <span>Bangumi 同步完成（耗时 {(bgmExecResult.duration_ms / 1000).toFixed(1)} 秒）</span>
                </div>
                <span className="text-[11px] text-neutral-400">模式: {bgmExecResult.mode}</span>
              </div>
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-[11px] text-neutral-400">
                <div>推送新建: <span className="text-neutral-200 font-mono">{bgmExecResult.pushed_created}</span></div>
                <div>推送更新: <span className="text-neutral-200 font-mono">{bgmExecResult.pushed_updated}</span></div>
                <div>拉取新建: <span className="text-neutral-200 font-mono">{bgmExecResult.pulled_created}</span></div>
                <div>拉取更新: <span className="text-neutral-200 font-mono">{bgmExecResult.pulled_updated}</span></div>
                <div>已一致: <span className="text-neutral-200 font-mono">{bgmExecResult.in_sync}</span></div>
                <div>未绑定跳过: <span className="text-neutral-200 font-mono">{bgmExecResult.skipped_unbound}</span></div>
                <div>NSFW私密: <span className="text-amber-300 font-mono">{bgmExecResult.nsfw_private_count}</span></div>
                <div>公开条目: <span className="text-neutral-200 font-mono">{bgmExecResult.public_count}</span></div>
              </div>
              {bgmExecResult.errors.length > 0 && (
                <div className="p-2 rounded bg-rose-950/30 border border-rose-500/30 text-[11px] text-rose-300 space-y-1 max-h-28 overflow-y-auto">
                  <div>部分条目出错 ({bgmExecResult.errors.length}):</div>
                  {bgmExecResult.errors.slice(0, 10).map((e, i) => (
                    <div key={i} className="font-mono break-all">• {e}</div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Restore Vault Section */}
        <div className="p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <RotateCcw className="w-4 h-4 text-sky-400" />
            <span>{t.settings.restoreTitle}</span>
          </div>
          <p className="text-xs text-neutral-400 leading-relaxed">
            {t.settings.restoreDesc}（本地备份的存档文件将安全提取至 Vault 内的 <code className="font-mono text-neutral-300">.looma/restored_saves/</code> 目录，不会直接覆盖系统游戏目录）
          </p>

          <div className="pt-1">
            <button
              onClick={handleRestoreBackup}
              disabled={isRestoring}
              className="flex items-center space-x-2 px-3.5 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-750 disabled:opacity-50 text-neutral-200 text-xs font-medium border border-neutral-700 transition-colors"
            >
              <FolderOpen className="w-3.5 h-3.5 text-sky-400" />
              <span>{isRestoring ? t.settings.restoring : t.settings.restoreBtn}</span>
            </button>
          </div>

          {restoreError && (
            <div className="p-3 rounded-lg bg-rose-950/30 border border-rose-500/40 text-xs text-rose-300 flex items-center space-x-2">
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
              <span className="break-all">恢复失败：{restoreError}</span>
            </div>
          )}

          {restoreResult && (
            <div className="mt-3 p-3.5 rounded-lg bg-neutral-950 border border-sky-500/30 text-xs space-y-1.5">
              <div className="flex items-center space-x-1.5 text-sky-400 font-medium">
                <Check className="w-4 h-4 text-emerald-400" />
                <span>{t.settings.restoreSuccess}</span>
              </div>
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-[11px] text-neutral-400">
                <div>
                  恢复实体: <span className="text-neutral-200 font-mono">{restoreResult.restored_entities}</span>
                </div>
                <div>
                  恢复封面: <span className="text-neutral-200 font-mono">{restoreResult.restored_covers ?? 0}</span>
                </div>
                <div>
                  成就定义: <span className="text-neutral-200 font-mono">{restoreResult.restored_achievement_schemas ?? 0}</span>
                </div>
                <div>
                  游玩记录: <span className="text-neutral-200 font-mono">{restoreResult.restored_game_activities ?? 0}</span>
                </div>
                <div>
                  精选集/条目: <span className="text-neutral-200 font-mono">{restoreResult.restored_collections} / {restoreResult.restored_collection_items ?? 0}</span>
                </div>
                <div>
                  恢复资产: <span className="text-neutral-200 font-mono">{restoreResult.restored_assets}</span>
                </div>
                <div>
                  恢复手记: <span className="text-neutral-200 font-mono">{restoreResult.restored_memories}</span>
                </div>
                <div>
                  耗时: <span className="text-neutral-200 font-mono">{restoreResult.duration_ms} ms</span>
                </div>
              </div>
            </div>
          )}
        </div>

        {/* Vault Doctor Section */}
        <div className="p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <Stethoscope className="w-4 h-4 text-emerald-400" />
            <span>{t.settings.doctorTitle}</span>
          </div>
          <p className="text-xs text-neutral-400 leading-relaxed">
            {t.settings.doctorDesc}
          </p>

          <div className="flex flex-wrap items-center gap-2 pt-1">
            <button
              onClick={handleRunDoctor}
              disabled={isCheckingDoctor}
              className="flex items-center space-x-2 px-3.5 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-xs font-medium shadow-sm transition-colors"
            >
              <Stethoscope className="w-3.5 h-3.5" />
              <span>{isCheckingDoctor ? t.settings.checking : t.settings.runDoctorBtn}</span>
            </button>

            {doctorReport && (
              <button
                onClick={handleDoctorCleanup}
                disabled={isCleaning}
                className="flex items-center space-x-2 px-3.5 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-750 disabled:opacity-50 text-neutral-300 text-xs font-medium border border-neutral-700 transition-colors"
              >
                <Sparkles className="w-3.5 h-3.5 text-amber-400" />
                <span>{isCleaning ? t.settings.cleaning : t.settings.cleanDoctorBtn}</span>
              </button>
            )}
          </div>

          {cleanMessage && (
            <div className="text-xs text-emerald-400 font-medium bg-emerald-950/40 border border-emerald-500/20 p-2 rounded">
              {cleanMessage}
            </div>
          )}

          {doctorReport && (
            <div className="mt-3 p-3.5 rounded-lg bg-neutral-950 border border-neutral-800 text-xs space-y-2">
              <div className="grid grid-cols-2 sm:grid-cols-3 gap-3">
                <div className="p-2.5 rounded bg-neutral-900 border border-neutral-800">
                  <span className="text-neutral-500 block text-[11px] mb-0.5">{t.settings.doctorIntegrity}</span>
                  <span className={`font-medium ${doctorReport.integrity_ok ? 'text-emerald-400' : 'text-rose-400'}`}>
                    {doctorReport.integrity_message}
                  </span>
                </div>
                <div className="p-2.5 rounded bg-neutral-900 border border-neutral-800">
                  <span className="text-neutral-500 block text-[11px] mb-0.5">{t.settings.doctorDbSize}</span>
                  <span className="font-mono text-neutral-200">
                    {formatBytes(doctorReport.database_size_bytes)}
                  </span>
                </div>
                <div className="p-2.5 rounded bg-neutral-900 border border-neutral-800">
                  <span className="text-neutral-500 block text-[11px] mb-0.5">活跃资产 / 总资产</span>
                  <span className="font-mono text-neutral-200">
                    {doctorReport.active_assets} / {doctorReport.total_assets}
                  </span>
                </div>
              </div>

              {doctorReport.missing_assets.length > 0 ? (
                <div className="p-3 rounded bg-rose-950/20 border border-rose-500/30 space-y-1">
                  <div className="flex items-center space-x-1.5 text-rose-400 text-xs font-semibold">
                    <AlertTriangle className="w-3.5 h-3.5" />
                    <span>
                      {t.settings.doctorMissing} ({doctorReport.missing_assets.length})
                    </span>
                  </div>
                  <div className="max-h-24 overflow-y-auto font-mono text-[10px] text-neutral-400 space-y-0.5">
                    {doctorReport.missing_assets.map((p) => (
                      <div key={p} className="truncate">{p}</div>
                    ))}
                  </div>
                </div>
              ) : (
                <div className="text-[11px] text-emerald-400 flex items-center space-x-1 pt-1">
                  <Check className="w-3.5 h-3.5" />
                  <span>{t.settings.doctorMissingNone}</span>
                </div>
              )}
            </div>
          )}
        </div>

        {/* I18N Language Selection Section */}
        <div className="p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-4">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <Globe className="w-4 h-4 text-indigo-400" />
            <span>{t.settings.i18nTitle}</span>
          </div>
          <p className="text-xs text-neutral-400">
            {t.settings.i18nDesc}
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1">
            {languages.map((lang) => {
              const active = locale === lang.code;
              return (
                <button
                  key={lang.code}
                  onClick={() => setLocale(lang.code)}
                  className={`p-3 rounded-lg border text-left transition-all flex items-center justify-between ${
                    active
                      ? 'bg-indigo-600/10 border-indigo-500/80 text-white shadow-sm shadow-indigo-500/10'
                      : 'bg-neutral-850 border-neutral-700/60 text-neutral-300 hover:border-neutral-600 hover:bg-neutral-800'
                  }`}
                >
                  <div>
                    <div className="text-xs font-semibold">{lang.label}</div>
                    <div className="text-[11px] text-neutral-400 mt-0.5">{lang.desc}</div>
                  </div>
                  {active && (
                    <div className="w-5 h-5 rounded-full bg-indigo-600 flex items-center justify-center text-white">
                      <Check className="w-3 h-3 stroke-[3]" />
                    </div>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        {/* Theme Selection Section */}
        <div className="p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-4">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <Sun className="w-4 h-4 text-amber-400" />
            <span>{t.settings.themeTitle}</span>
          </div>
          <p className="text-xs text-neutral-400">
            {t.settings.themeDesc}
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 pt-1">
            {themes.map((item) => {
              const active = theme === item.code;
              const Icon = item.icon;
              return (
                <button
                  key={item.code}
                  onClick={() => setTheme(item.code)}
                  className={`p-3 rounded-lg border text-left transition-all flex items-center justify-between cursor-pointer ${
                    active
                      ? 'bg-amber-500/10 border-amber-500/80 text-neutral-100 shadow-sm shadow-amber-500/10'
                      : 'bg-neutral-850 border-neutral-700/60 text-neutral-300 hover:border-neutral-600 hover:bg-neutral-800'
                  }`}
                >
                  <div className="flex items-center space-x-2.5">
                    <div className={`p-1.5 rounded-md ${active ? 'bg-amber-500/20 text-amber-400' : 'bg-neutral-800 text-neutral-400'}`}>
                      <Icon className="w-4 h-4" />
                    </div>
                    <div className="text-xs font-semibold">{item.label}</div>
                  </div>
                  {active && (
                    <div className="w-5 h-5 rounded-full bg-amber-500 flex items-center justify-center text-white">
                      <Check className="w-3 h-3 stroke-[3]" />
                    </div>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        {/* Vault Storage Paths */}
        <div className="p-4 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <HardDrive className="w-4 h-4 text-indigo-400" />
            <span>{t.settings.storageTitle}</span>
          </div>
          <div className="space-y-2 text-xs">
            <div className="flex flex-col space-y-1">
              <span className="text-neutral-500">{t.settings.vaultRootLabel}</span>
              <span className="font-mono text-neutral-300 bg-neutral-800/80 p-2 rounded select-text break-all">
                {vaultInfo?.vault_path || t.settings.notLoaded}
              </span>
            </div>
            <div className="flex flex-col space-y-1">
              <span className="text-neutral-500">{t.settings.databaseFileLabel}</span>
              <span className="font-mono text-neutral-300 bg-neutral-800/80 p-2 rounded select-text break-all">
                {vaultInfo?.database_path || t.settings.notLoaded}
              </span>
            </div>
          </div>
        </div>

        {/* Thumbnail Cache Management (PR 2 Usability) */}
        <div className="p-4 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
              <ImageIcon className="w-4 h-4 text-emerald-400" />
              <span>本地缩略图缓存 (Thumbnail Cache)</span>
            </div>
            <div className="flex items-center space-x-2">
              <button
                onClick={loadCacheStats}
                className="p-1 rounded hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200 transition-colors"
                title="刷新缓存统计"
              >
                <RefreshCw className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={handleClearCache}
                disabled={clearingCache || !cacheStats || cacheStats.file_count === 0}
                className="px-2.5 py-1 rounded-lg bg-rose-500/10 hover:bg-rose-500/20 text-rose-400 border border-rose-500/30 text-xs font-medium flex items-center space-x-1 transition-colors disabled:opacity-40"
              >
                <Trash2 className="w-3 h-3" />
                <span>{clearingCache ? '清空中...' : '清空缓存'}</span>
              </button>
            </div>
          </div>

          <p className="text-xs text-neutral-400 leading-relaxed">
            图片资产采用按需异步生成的 WebP 缩略图缓存，绝不修改原始参考图片。可随时清空重建，不影响数据库索引。
          </p>

          <div className="grid grid-cols-2 gap-3 text-xs pt-1">
            <div className="p-3 rounded bg-neutral-850 border border-neutral-800">
              <div className="text-neutral-500 mb-1">缓存文件数量</div>
              <div className="text-neutral-200 font-medium font-mono">
                {cacheStats ? `${cacheStats.file_count} 张缓存图片` : '加载中...'}
              </div>
            </div>
            <div className="p-3 rounded bg-neutral-850 border border-neutral-800">
              <div className="text-neutral-500 mb-1">缓存占用空间</div>
              <div className="text-neutral-200 font-medium font-mono">
                {cacheStats
                  ? `${(cacheStats.total_bytes / (1024 * 1024)).toFixed(2)} MB`
                  : '加载中...'}
              </div>
            </div>
          </div>

          {cacheStats?.cache_dir && (
            <div className="text-[11px] text-neutral-500 font-mono truncate">
              缓存路径: {cacheStats.cache_dir}
            </div>
          )}
        </div>

        {/* Database & Architecture */}
        <div className="p-4 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center space-x-2 text-sm font-medium text-neutral-200">
            <Database className="w-4 h-4 text-emerald-400" />
            <span>{t.settings.engineTitle}</span>
          </div>
          <div className="grid grid-cols-2 gap-3 text-xs">
            <div className="p-3 rounded bg-neutral-850 border border-neutral-800">
              <div className="text-neutral-500 mb-1">{t.settings.dbEngineLabel}</div>
              <div className="text-neutral-200 font-medium">{t.settings.dbEngineVal}</div>
            </div>
            <div className="p-3 rounded bg-neutral-850 border border-neutral-800">
              <div className="text-neutral-500 mb-1">{t.settings.archVersionLabel}</div>
              <div className="text-neutral-200 font-medium">Looma Architecture v{vaultInfo?.version || '0.2'}</div>
            </div>
          </div>
        </div>

        {/* Phase 5: External Interfaces (CLI & MCP) */}
        <div className="p-4 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div className="flex items-center space-x-2 text-xs font-semibold text-neutral-300">
            <Terminal className="w-4 h-4 text-cyan-400" />
            <span>{t.settings.interfacesTitle}</span>
          </div>
          <p className="text-xs text-neutral-400 leading-relaxed">
            {t.settings.interfacesDesc}
          </p>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs pt-1">
            <div className="p-3 rounded bg-neutral-850 border border-neutral-800">
              <div className="flex items-center space-x-1.5 text-neutral-400 mb-1.5 font-medium">
                <Terminal className="w-3.5 h-3.5 text-neutral-300" />
                <span>{t.settings.cliLabel}</span>
              </div>
              <code className="text-[11px] font-mono text-cyan-300 bg-neutral-900/80 px-2 py-1 rounded block">
                {t.settings.cliCmd}
              </code>
            </div>
            <div className="p-3 rounded bg-neutral-850 border border-neutral-800">
              <div className="flex items-center space-x-1.5 text-neutral-400 mb-1.5 font-medium">
                <Cpu className="w-3.5 h-3.5 text-purple-400" />
                <span>{t.settings.mcpLabel}</span>
              </div>
              <code className="text-[11px] font-mono text-purple-300 bg-neutral-900/80 px-2 py-1 rounded block">
                {t.settings.mcpCmd}
              </code>
            </div>
          </div>
        </div>

        {/* Privacy Baseline */}
        <div className="p-4 rounded-xl bg-neutral-900 border border-neutral-800 space-y-2">
          <div className="flex items-center space-x-2 text-xs font-semibold text-emerald-400">
            <ShieldCheck className="w-4 h-4" />
            <span>{t.settings.privacyTitle}</span>
          </div>
          <p className="text-xs text-neutral-400 leading-relaxed">
            {t.settings.privacyDesc}
          </p>
        </div>
      </div>
    </div>
  );
};
