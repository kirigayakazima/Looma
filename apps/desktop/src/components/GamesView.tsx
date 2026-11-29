import React, { useState, useEffect, useMemo, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  Gamepad2,
  Plus,
  Search,
  ExternalLink,
  HardDrive,
  Folder,
  FolderOpen,
  CheckCircle2,
  Clock,
  PauseCircle,
  XCircle,
  Sparkles,
  X,
  Minus,
  RefreshCw,
  FolderSearch,
  AlertCircle,
  Clock3,
  Layers,
  ArrowUpDown,
  Monitor,
  Play,
  Bell,
  BellOff,
  Trophy,
} from 'lucide-react';
import {
  Entity,
  Asset,
  RecordStatus,
  GameCandidate,
  AutoMatchResult,
  AutoMatchProgress,
  GameActivityRecord,
  ActivePlaySession,
  PcSessionEvent,
  AchievementToastPayload,
} from '../types';
import {
  PRESET_GAME_PLATFORMS,
  UNCLASSIFIED_PLATFORM,
  GameActivitySummary,
  formatPlaytimeCompact,
  getPlatformBadgeClass,
  normalizePlatform,
  orderPlatforms,
  resolveGamePlatforms,
  summarizeGameActivities,
} from '../utils/gamePlatforms';
import { WorkDetailDrawer } from './WorkDetailDrawer';
import { SwitchImportModal } from './SwitchImportModal';
import { PcOfflineSyncModal } from './PcOfflineSyncModal';
import { CoverImage } from './CoverImage';
import { AiStatusBadge } from './AiStatusBadge';

interface GamesViewProps {
  assets: Asset[];
  onRefreshAll: () => Promise<void> | void;
}

export const GamesView: React.FC<GamesViewProps> = ({
  assets,
  onRefreshAll,
}) => {
  // Game entities (Work where work_type = 'game') & synced activities
  const [games, setGames] = useState<Entity[]>([]);
  const [allActivities, setAllActivities] = useState<GameActivityRecord[]>([]);
  const [loading, setLoading] = useState(false);

  // Filters & sorting
  const [platformFilter, setPlatformFilter] = useState<string>('all');
  const [statusFilter, setStatusFilter] = useState<string>('all');
  const [driveFilter, setDriveFilter] = useState<string>('all');
  const [sourceFilter, setSourceFilter] = useState<'all' | 'with_local' | 'with_activity'>('all');
  const [sortBy, setSortBy] = useState<'default' | 'playtime_desc' | 'last_played_desc' | 'title_asc'>('default');
  const [searchQuery, setSearchQuery] = useState('');

  // Active game detail drawer
  const [activeGameId, setActiveGameId] = useState<string | null>(null);

  // Modals
  const [showCreateModal, setShowCreateModal] = useState(false);
  const [showCandidateModal, setShowCandidateModal] = useState(false);
  const [showSwitchImportModal, setShowSwitchImportModal] = useState(false);
  const [showPcSyncModal, setShowPcSyncModal] = useState(false);

  // PC runtime launcher & achievement watcher state
  const [activePcSession, setActivePcSession] = useState<ActivePlaySession | null>(null);
  const [watcherEnabled, setWatcherEnabled] = useState(true);
  const [sessionBannerMsg, setSessionBannerMsg] = useState<string | null>(null);

  // Create Form State
  const [newTitle, setNewTitle] = useState('');
  const [newOrigTitle, setNewOrigTitle] = useState('');
  const [newStatus, setNewStatus] = useState<RecordStatus>('in_progress');
  const [newDesc, setNewDesc] = useState('');
  const [newLocalPath, setNewLocalPath] = useState('');
  const [newPlatforms, setNewPlatforms] = useState<string[]>([]);
  const [customPlatformInput, setCustomPlatformInput] = useState('');
  const [creating, setCreating] = useState(false);

  // Candidate Scanner State
  const [scanPath, setScanPath] = useState('D:/Games');
  const [scanningCandidates, setScanningCandidates] = useState(false);
  const [candidates, setCandidates] = useState<GameCandidate[]>([]);
  const [candidateError, setCandidateError] = useState<string | null>(null);

  // Auto Match State
  const [autoMatching, setAutoMatching] = useState(false);
  const [autoMatchMsg, setAutoMatchMsg] = useState<string | null>(null);
  const [autoMatchProgress, setAutoMatchProgress] = useState<AutoMatchProgress | null>(null);

  // Safe IPC invoke
  const safeInvoke = async <T,>(cmd: string, args?: Record<string, unknown>): Promise<T | null> => {
    try {
      return await invoke<T>(cmd, args);
    } catch (err) {
      console.warn(`[Tauri IPC] '${cmd}' failed:`, err);
      return null;
    }
  };

  // Load all games and activity records together so platform/status counts stay accurate
  const loadGames = useCallback(async () => {
    setLoading(true);
    try {
      const [list, acts] = await Promise.all([
        safeInvoke<Entity[]>('list_works', {
          workType: 'game',
          status: null,
        }),
        safeInvoke<GameActivityRecord[]>('list_all_game_activities'),
      ]);
      setGames(list || []);
      setAllActivities(acts || []);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadGames();
  }, [loadGames]);

  useEffect(() => {
    safeInvoke<ActivePlaySession | null>('get_active_pc_session').then((sess) => {
      if (sess) setActivePcSession(sess);
    });
    safeInvoke<boolean>('get_achievement_watcher_status').then((enabled) => {
      if (typeof enabled === 'boolean') setWatcherEnabled(enabled);
    });

    const unlistenSession = listen<PcSessionEvent>('pc-session-updated', (event) => {
      setActivePcSession(event.payload?.active || null);
      if (event.payload?.last_completed) {
        const lc = event.payload.last_completed;
        setSessionBannerMsg(
          `《${lc.work_title}》本次游玩 ${formatPlaytimeCompact(lc.elapsed_seconds)}，总本地计时已更新至 ${formatPlaytimeCompact(lc.total_playtime_seconds)} (${lc.launch_count} 次)`
        );
        loadGames();
        if (onRefreshAll) onRefreshAll();
      }
    });

    const unlistenAch = listen<AchievementToastPayload>('pc-achievement-unlocked', (event) => {
      if (event.payload) {
        setSessionBannerMsg(
          `解锁成就「${event.payload.title}」(${event.payload.game_name} ${event.payload.unlocked_count}${event.payload.total_count ? `/${event.payload.total_count}` : ''})`
        );
        loadGames();
        if (onRefreshAll) onRefreshAll();
      }
    });

    const unlistenCoverProg = listen<AutoMatchProgress>('cover-match-progress', (event) => {
      if (event.payload) {
        setAutoMatchProgress(event.payload);
      }
    });

    return () => {
      unlistenSession.then((u) => u()).catch(() => {});
      unlistenAch.then((u) => u()).catch(() => {});
      unlistenCoverProg.then((u) => u()).catch(() => {});
    };
  }, [loadGames, onRefreshAll]);

  const handleToggleWatcher = async () => {
    const next = await safeInvoke<boolean>('set_achievement_watcher_enabled', {
      enabled: !watcherEnabled,
    });
    if (typeof next === 'boolean') {
      setWatcherEnabled(next);
    }
  };

  const handleLaunchPcGame = async (workId: string, e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      const session = await invoke<ActivePlaySession>('launch_pc_game', { workId });
      setActivePcSession(session);
      setSessionBannerMsg(null);
    } catch (err: any) {
      setSessionBannerMsg(typeof err === 'string' ? err : err?.message || '启动游戏失败');
    }
  };

  // Handle open path in file manager
  const handleOpenPath = async (path: string) => {
    await safeInvoke('open_in_file_manager', { path });
  };

  // Quick Progress stepper for games
  const handleQuickStepProgress = async (gameId: string, currentPos: number, delta: number, e: React.MouseEvent) => {
    e.stopPropagation();
    const nextPos = Math.max(0, currentPos + delta);
    await safeInvoke('update_work_progress', {
      id: gameId,
      position: nextPos,
      positionType: 'chapter',
    });
    await loadGames();
    if (onRefreshAll) onRefreshAll();
  };

  // Handle pick folder for candidate detection
  const handlePickCandidateFolder = async () => {
    const picked = await safeInvoke<string>('pick_folder');
    if (picked) {
      setScanPath(picked);
    }
  };

  // Run Candidate Detection
  const handleRunCandidateScan = async () => {
    if (!scanPath.trim()) return;
    setScanningCandidates(true);
    setCandidateError(null);
    try {
      const res = await safeInvoke<GameCandidate[]>('detect_game_candidates', { rootPath: scanPath });
      setCandidates(res || []);
      if (!res || res.length === 0) {
        setCandidateError(`在目录 "${scanPath}" 下未检测到游戏子目录`);
      }
    } catch (err) {
      setCandidateError(String(err));
    } finally {
      setScanningCandidates(false);
    }
  };

  // Create work from detected candidate
  const handleCreateFromCandidate = async (cand: GameCandidate) => {
    try {
      const newWork = await safeInvoke<Entity>('create_work', {
        title: cand.deduced_title,
        kind: 'game',
        status: 'planned',
        description: `扫描自本地位置: ${cand.path}`,
        platforms: ['PC'],
      });

      if (newWork) {
        // Transactionally ensure Directory Asset and link to work via LoomaCore
        await safeInvoke('link_work_directory', {
          workId: newWork.id,
          path: cand.path,
        });

        // Remove from candidates list
        setCandidates((prev) => prev.filter((c) => c.id !== cand.id));
        await loadGames();
        if (onRefreshAll) onRefreshAll();
      }
    } catch (err) {
      alert(`创建游戏失败: ${err}`);
    }
  };

  // Link candidate to an existing game
  const handleLinkCandidateToGame = async (cand: GameCandidate, targetGameId: string) => {
    try {
      // Transactionally ensure Directory Asset and link to target work via LoomaCore
      await safeInvoke('link_work_directory', {
        workId: targetGameId,
        path: cand.path,
      });

      setCandidates((prev) => prev.filter((c) => c.id !== cand.id));
      await loadGames();
      if (onRefreshAll) onRefreshAll();
    } catch (err) {
      alert(`关联位置失败: ${err}`);
    }
  };

  const handleToggleNewPlatform = (platform: string) => {
    const norm = normalizePlatform(platform);
    if (!norm) return;
    setNewPlatforms((prev) => {
      const exists = prev.some((p) => p.toLowerCase() === norm.toLowerCase());
      if (exists) {
        return prev.filter((p) => p.toLowerCase() !== norm.toLowerCase());
      }
      return orderPlatforms([...prev, norm]);
    });
  };

  const handleAddCustomNewPlatform = () => {
    const norm = normalizePlatform(customPlatformInput);
    if (!norm) return;
    setNewPlatforms((prev) => orderPlatforms([...prev, norm]));
    setCustomPlatformInput('');
  };

  // Manual create game
  const handleCreateGame = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newTitle.trim()) return;
    setCreating(true);
    try {
      const trimmedPath = newLocalPath.trim();
      const effectivePlatforms =
        newPlatforms.length > 0
          ? orderPlatforms(newPlatforms)
          : trimmedPath
          ? ['PC']
          : [];

      const created = await safeInvoke<Entity>('create_work', {
        title: newTitle.trim(),
        kind: 'game',
        status: newStatus,
        originalTitle: newOrigTitle.trim() || null,
        description: newDesc.trim() || null,
        platforms: effectivePlatforms.length > 0 ? effectivePlatforms : null,
      });

      if (created && trimmedPath) {
        // Transactionally ensure Directory Asset and link to created work via LoomaCore
        await safeInvoke('link_work_directory', {
          workId: created.id,
          path: trimmedPath,
        });
      }

      setShowCreateModal(false);
      setNewTitle('');
      setNewOrigTitle('');
      setNewDesc('');
      setNewLocalPath('');
      setNewPlatforms([]);
      setCustomPlatformInput('');
      await loadGames();
      if (onRefreshAll) onRefreshAll();
    } finally {
      setCreating(false);
    }
  };

  // Batch auto match covers
  const handleBatchAutoMatch = async () => {
    setAutoMatching(true);
    setAutoMatchMsg(null);
    setAutoMatchProgress(null);
    try {
      const res = await safeInvoke<AutoMatchResult>('batch_auto_match_game_covers');
      if (res) {
        setAutoMatchMsg(
          `一键匹配完成！成功为 ${res.matched_count} 款游戏下载并持久化官方封面 (跳过已有 ${res.skipped_count} 款，未匹配 ${res.failed_count} 款)`
        );
        await loadGames();
        if (onRefreshAll) await onRefreshAll();
      }
    } catch (err: any) {
      setAutoMatchMsg(`自动匹配失败: ${err?.message || String(err)}`);
    } finally {
      setAutoMatching(false);
      setAutoMatchProgress(null);
    }
  };

  // Group activities by work ID
  const activitiesByWorkId = useMemo(() => {
    const map = new Map<string, GameActivityRecord[]>();
    for (const act of allActivities) {
      const list = map.get(act.work_id);
      if (list) {
        list.push(act);
      } else {
        map.set(act.work_id, [act]);
      }
    }
    return map;
  }, [allActivities]);

  // Precompute resolved platforms and activity summaries per game
  const gameComputedMap = useMemo(() => {
    const map = new Map<string, { platforms: string[]; actSummary: GameActivitySummary }>();
    for (const g of games) {
      const acts = activitiesByWorkId.get(g.id) || [];
      map.set(g.id, {
        platforms: resolveGamePlatforms(g, acts),
        actSummary: summarizeGameActivities(acts),
      });
    }
    return map;
  }, [games, activitiesByWorkId]);

  // Dynamic platform counts across the entire library
  const platformSummary = useMemo(() => {
    const countMap = new Map<string, number>();
    let unclassified = 0;

    for (const g of games) {
      const platforms = gameComputedMap.get(g.id)?.platforms || [];
      if (platforms.length === 0) {
        unclassified++;
        continue;
      }
      for (const p of platforms) {
        countMap.set(p, (countMap.get(p) || 0) + 1);
      }
    }

    const orderedNames = orderPlatforms(countMap.keys());
    const entries = orderedNames.map((platform) => ({
      platform,
      count: countMap.get(platform) || 0,
    }));

    return { entries, unclassified };
  }, [games, gameComputedMap]);

  const handleSelectPlatform = (nextPlatform: string) => {
    setPlatformFilter(nextPlatform);
    if (nextPlatform !== 'all' && nextPlatform !== 'PC') {
      setDriveFilter('all');
    }
  };

  // Extract drives and status metrics scoped to current platform selection
  const stats = useMemo(() => {
    let planned = 0;
    let inProgress = 0;
    let completed = 0;
    let paused = 0;
    let dropped = 0;

    const driveMap = new Map<string, number>();
    let matchedPlatformCount = 0;

    games.forEach((g) => {
      const platforms = gameComputedMap.get(g.id)?.platforms || [];
      if (platformFilter === UNCLASSIFIED_PLATFORM) {
        if (platforms.length > 0) return;
      } else if (platformFilter !== 'all') {
        if (!platforms.includes(platformFilter)) return;
      }

      matchedPlatformCount++;

      const meta = g.properties?.work as any;
      const st = meta?.status || g.properties?.status;
      if (st === 'planned') planned++;
      else if (st === 'in_progress') inProgress++;
      else if (st === 'completed') completed++;
      else if (st === 'paused') paused++;
      else if (st === 'dropped') dropped++;

      // Check description for local disk drive
      const desc = g.description || '';
      const driveMatch = desc.match(/([a-zA-Z]):[/\\]/);
      if (driveMatch) {
        const d = `${driveMatch[1].toUpperCase()}:`;
        driveMap.set(d, (driveMap.get(d) || 0) + 1);
      }
    });

    return {
      total: matchedPlatformCount,
      planned,
      inProgress,
      completed,
      paused,
      dropped,
      drives: Array.from(driveMap.entries())
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([drive, count]) => ({ drive, count })),
    };
  }, [games, gameComputedMap, platformFilter]);

  // Filtered and sorted games list
  const filteredGames = useMemo(() => {
    const filtered = games.filter((g) => {
      const meta = g.properties?.work as any;
      const st = meta?.status || g.properties?.status;
      const computed = gameComputedMap.get(g.id);
      const platforms = computed?.platforms || [];
      const actSummary = computed?.actSummary;
      const acts = activitiesByWorkId.get(g.id) || [];

      // Platform filter
      if (platformFilter === UNCLASSIFIED_PLATFORM) {
        if (platforms.length > 0) return false;
      } else if (platformFilter !== 'all') {
        if (!platforms.includes(platformFilter)) return false;
      }

      // Status
      if (statusFilter !== 'all' && st !== statusFilter) return false;

      // Search query (title, original_title, aliases, description, platforms, external_id / Title ID)
      if (searchQuery.trim()) {
        const q = searchQuery.toLowerCase();
        const tMatch = g.title.toLowerCase().includes(q);
        const origMatch = meta?.original_title?.toLowerCase().includes(q);
        const aliasMatch = Array.isArray(meta?.aliases)
          ? meta.aliases.some((al: string) => al.toLowerCase().includes(q))
          : false;
        const descMatch = g.description?.toLowerCase().includes(q);
        const platMatch = platforms.some((p) => p.toLowerCase().includes(q));
        const actMatch = acts.some(
          (a) =>
            a.external_id.toLowerCase().includes(q) ||
            (a.title_hint?.toLowerCase().includes(q) ?? false)
        );
        if (!tMatch && !origMatch && !aliasMatch && !descMatch && !platMatch && !actMatch) {
          return false;
        }
      }

      // Source presence filter
      const desc = g.description || '';
      const hasDrive = /[a-zA-Z]:[/\\]/.test(desc);
      if (sourceFilter === 'with_local' && !hasDrive) return false;
      if (sourceFilter === 'with_activity' && !actSummary?.hasActivity) return false;

      // Drive filter
      if (driveFilter !== 'all') {
        const driveMatch = desc.match(/([a-zA-Z]):[/\\]/);
        if (!driveMatch || `${driveMatch[1].toUpperCase()}:` !== driveFilter) {
          return false;
        }
      }

      return true;
    });

    if (sortBy === 'default') return filtered;

    return [...filtered].sort((a, b) => {
      const sa = gameComputedMap.get(a.id)?.actSummary;
      const sb = gameComputedMap.get(b.id)?.actSummary;

      if (sortBy === 'playtime_desc') {
        const diff = (sb?.totalPlaytimeSeconds || 0) - (sa?.totalPlaytimeSeconds || 0);
        if (diff !== 0) return diff;
        const lDiff = (sb?.totalLaunches || 0) - (sa?.totalLaunches || 0);
        if (lDiff !== 0) return lDiff;
        return a.title.localeCompare(b.title, 'zh-CN');
      }

      if (sortBy === 'last_played_desc') {
        const diff = (sb?.lastPlayedMs || 0) - (sa?.lastPlayedMs || 0);
        if (diff !== 0) return diff;
        const pDiff = (sb?.totalPlaytimeSeconds || 0) - (sa?.totalPlaytimeSeconds || 0);
        if (pDiff !== 0) return pDiff;
        return a.title.localeCompare(b.title, 'zh-CN');
      }

      return a.title.localeCompare(b.title, 'zh-CN');
    });
  }, [
    games,
    gameComputedMap,
    activitiesByWorkId,
    platformFilter,
    statusFilter,
    searchQuery,
    sourceFilter,
    driveFilter,
    sortBy,
  ]);

  const getStatusBadge = (status?: string) => {
    switch (status) {
      case 'in_progress':
        return (
          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs font-medium bg-emerald-500/10 text-emerald-400 border border-emerald-500/20">
            <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
            游玩中
          </span>
        );
      case 'completed':
        return (
          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs font-medium bg-sky-500/10 text-sky-400 border border-sky-500/20">
            <CheckCircle2 className="w-3 h-3" />
            已通关
          </span>
        );
      case 'planned':
        return (
          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs font-medium bg-neutral-800 text-neutral-300 border border-neutral-700">
            <Clock className="w-3 h-3 text-neutral-400" />
            想玩
          </span>
        );
      case 'paused':
        return (
          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs font-medium bg-amber-500/10 text-amber-400 border border-amber-500/20">
            <PauseCircle className="w-3 h-3" />
            搁置
          </span>
        );
      case 'dropped':
        return (
          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs font-medium bg-rose-500/10 text-rose-400 border border-rose-500/20">
            <XCircle className="w-3 h-3" />
            弃坑
          </span>
        );
      default:
        return (
          <span className="px-2 py-0.5 rounded-full text-xs bg-neutral-800 text-neutral-400">
            未知
          </span>
        );
    }
  };

  return (
    <div className="flex h-full w-full overflow-hidden select-none bg-neutral-950 text-neutral-100">
      {/* Main Game Library Container */}
      <div className="flex-1 flex flex-col h-full overflow-hidden">
        {/* Top Header & Stat Banner */}
        <div className="p-6 border-b border-neutral-800/80 bg-neutral-900/40 shrink-0">
          <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4 mb-5">
            <div>
              <div className="flex items-center gap-2.5">
                <div className="w-8 h-8 rounded-lg bg-emerald-500/10 border border-emerald-500/20 flex items-center justify-center text-emerald-400">
                  <Gamepad2 className="w-4 h-4" />
                </div>
                <h1 className="text-xl font-bold tracking-tight text-white">个人游戏库</h1>
                <span className="text-xs px-2.5 py-0.5 rounded-full bg-neutral-800 text-neutral-300 font-mono">
                  {platformFilter === 'all'
                    ? `${games.length} 款游戏`
                    : `${platformFilter === UNCLASSIFIED_PLATFORM ? '未分类' : platformFilter} · ${stats.total} / ${games.length} 款`}
                </span>
              </div>
              <p className="text-xs text-neutral-400 mt-1">
                统一管理 PC、Switch 及多平台游戏档案、累计游玩时长与本地存储位置，同一作品跨平台共用档案不重复
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <AiStatusBadge />

              <button
                onClick={handleToggleWatcher}
                className={`px-3 py-2 rounded-lg border text-xs font-medium flex items-center gap-1.5 transition-all cursor-pointer shadow-sm ${
                  watcherEnabled
                    ? 'bg-amber-950/30 hover:bg-amber-900/30 text-amber-300 border-amber-500/30'
                    : 'bg-neutral-900 hover:bg-neutral-800 text-neutral-400 border-neutral-800'
                }`}
                title="后台静默监听学习版离线成就解锁并在桌面右下角弹出 Steam 风格通知"
              >
                {watcherEnabled ? <Bell className="w-3.5 h-3.5 text-amber-400" /> : <BellOff className="w-3.5 h-3.5" />}
                <span>成就监听: {watcherEnabled ? '开启' : '暂停'}</span>
              </button>

              <button
                onClick={() => setShowPcSyncModal(true)}
                className="px-3.5 py-2 rounded-lg bg-sky-950/40 hover:bg-sky-900/40 text-sky-300 border border-sky-500/30 text-xs font-medium flex items-center gap-2 transition-all cursor-pointer shadow-sm"
              >
                <Monitor className="w-4 h-4 text-sky-400" />
                <span>同步 PC 离线存档/成就</span>
              </button>

              <button
                onClick={() => setShowSwitchImportModal(true)}
                className="px-3.5 py-2 rounded-lg bg-red-950/40 hover:bg-red-900/40 text-red-300 border border-red-500/30 text-xs font-medium flex items-center gap-2 transition-all cursor-pointer shadow-sm"
              >
                <RefreshCw className="w-4 h-4 text-red-400" />
                <span>同步 Switch 游玩记录</span>
              </button>

              <button
                onClick={handleBatchAutoMatch}
                disabled={autoMatching}
                className="px-3.5 py-2 rounded-lg bg-emerald-950/40 hover:bg-emerald-900/40 text-emerald-300 border border-emerald-500/30 text-xs font-semibold flex items-center gap-2 transition-all cursor-pointer shadow-sm disabled:opacity-50"
                title="自动为尚未设置封面的 Switch 与 Steam 游戏拉取官方海报并持久化"
              >
                <Sparkles className={`w-4 h-4 text-emerald-400 ${autoMatching ? 'animate-spin' : ''}`} />
                <span>
                  {autoMatching
                    ? autoMatchProgress
                      ? `正在匹配 (${autoMatchProgress.current}/${autoMatchProgress.total})...`
                      : '正在匹配封面...'
                    : '一键匹配在线封面'}
                </span>
              </button>

              <button
                onClick={() => {
                  setShowCandidateModal(true);
                  if (candidates.length === 0) {
                    handleRunCandidateScan();
                  }
                }}
                className="px-3.5 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-200 border border-neutral-700 text-xs font-medium flex items-center gap-2 transition-all cursor-pointer shadow-sm"
              >
                <FolderSearch className="w-4 h-4 text-emerald-400" />
                <span>扫描本地游戏候选</span>
              </button>

              <button
                onClick={() => setShowCreateModal(true)}
                className="px-3.5 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-neutral-950 text-xs font-semibold flex items-center gap-1.5 transition-all shadow-md shadow-emerald-500/20 cursor-pointer"
              >
                <Plus className="w-4 h-4" />
                <span>录入新游戏</span>
              </button>
            </div>
          </div>

          {/* Dynamic Platform Filter Bar */}
          <div className="flex flex-wrap items-center gap-2 pb-2.5 mb-2.5 border-b border-neutral-800/50 text-xs">
            <span className="text-neutral-400 font-medium flex items-center gap-1">
              <Layers className="w-3.5 h-3.5 text-neutral-500" />
              <span>平台筛选:</span>
            </span>
            <button
              onClick={() => handleSelectPlatform('all')}
              className={`px-2.5 py-1 rounded-lg text-[11px] font-medium border transition-colors cursor-pointer ${
                platformFilter === 'all'
                  ? 'bg-neutral-800 text-white border-neutral-600'
                  : 'bg-neutral-900/60 text-neutral-400 border-neutral-800 hover:text-neutral-200'
              }`}
            >
              全部 ({games.length})
            </button>
            {platformSummary.entries.map(({ platform, count }) => {
              const active = platformFilter === platform;
              return (
                <button
                  key={platform}
                  onClick={() => handleSelectPlatform(active ? 'all' : platform)}
                  className={`px-2.5 py-1 rounded-lg text-[11px] font-medium border transition-colors cursor-pointer ${
                    active
                      ? getPlatformBadgeClass(platform, true)
                      : 'bg-neutral-900/60 text-neutral-400 border-neutral-800 hover:text-neutral-200 hover:border-neutral-700'
                  }`}
                >
                  {platform} ({count})
                </button>
              );
            })}
            {platformSummary.unclassified > 0 && (
              <button
                onClick={() =>
                  handleSelectPlatform(
                    platformFilter === UNCLASSIFIED_PLATFORM ? 'all' : UNCLASSIFIED_PLATFORM
                  )
                }
                className={`px-2.5 py-1 rounded-lg text-[11px] font-medium border transition-colors cursor-pointer ${
                  platformFilter === UNCLASSIFIED_PLATFORM
                    ? 'bg-neutral-700 text-white border-neutral-500'
                    : 'bg-neutral-900/60 text-neutral-500 border-neutral-800 hover:text-neutral-300'
                }`}
              >
                未分类 ({platformSummary.unclassified})
              </button>
            )}
          </div>

          {/* Quick Metrics Bar & Context-Aware Disk Distribution */}
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-neutral-500 font-medium">状态指标:</span>
            <button
              onClick={() => setStatusFilter('all')}
              className={`px-2 py-0.5 rounded text-[11px] font-medium transition-colors ${
                statusFilter === 'all' ? 'bg-neutral-800 text-white' : 'text-neutral-400 hover:text-neutral-200'
              }`}
            >
              全部 ({stats.total})
            </button>
            <button
              onClick={() => setStatusFilter('in_progress')}
              className={`px-2 py-0.5 rounded text-[11px] font-medium transition-colors ${
                statusFilter === 'in_progress' ? 'bg-emerald-500/20 text-emerald-300' : 'text-neutral-400 hover:text-emerald-400'
              }`}
            >
              游玩中 ({stats.inProgress})
            </button>
            <button
              onClick={() => setStatusFilter('completed')}
              className={`px-2 py-0.5 rounded text-[11px] font-medium transition-colors ${
                statusFilter === 'completed' ? 'bg-sky-500/20 text-sky-300' : 'text-neutral-400 hover:text-sky-400'
              }`}
            >
              已通关 ({stats.completed})
            </button>
            <button
              onClick={() => setStatusFilter('planned')}
              className={`px-2 py-0.5 rounded text-[11px] font-medium transition-colors ${
                statusFilter === 'planned' ? 'bg-neutral-700 text-white' : 'text-neutral-400 hover:text-neutral-200'
              }`}
            >
              想玩 ({stats.planned})
            </button>

            {(platformFilter === 'all' || platformFilter === 'PC') && stats.drives.length > 0 && (
              <>
                <span className="text-neutral-700 mx-1">|</span>

                <span className="text-neutral-500 font-medium">盘符分布:</span>
                {stats.drives.map((d) => (
                  <button
                    key={d.drive}
                    onClick={() => setDriveFilter(driveFilter === d.drive ? 'all' : d.drive)}
                    className={`px-2 py-0.5 rounded text-[11px] font-mono transition-colors flex items-center gap-1 ${
                      driveFilter === d.drive
                        ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/30'
                        : 'bg-neutral-900 hover:bg-neutral-800 text-neutral-400 border border-neutral-800'
                    }`}
                  >
                    <HardDrive className="w-3 h-3 text-neutral-500" />
                    <span>{d.drive}</span>
                    <span className="text-[10px] text-neutral-500">({d.count})</span>
                  </button>
                ))}
              </>
            )}
          </div>
        </div>

        {/* Filter Controls & Search */}
        <div className="px-6 py-3 border-b border-neutral-800 flex flex-wrap items-center justify-between gap-4 bg-neutral-950/60">
          <div className="relative flex-1 min-w-[220px] max-w-md">
            <Search className="w-4 h-4 text-neutral-500 absolute left-3 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              placeholder="搜索游戏名称、别名、平台、Title ID 或本地路径..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              className="w-full pl-9 pr-4 py-1.5 bg-neutral-900/80 border border-neutral-800 rounded-lg text-xs text-neutral-200 placeholder-neutral-500 focus:outline-none focus:border-emerald-500 transition-colors"
            />
          </div>

          <div className="flex flex-wrap items-center gap-2 text-xs">
            <button
              onClick={() => setSourceFilter('all')}
              className={`px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                sourceFilter === 'all' ? 'bg-neutral-800 text-neutral-100' : 'text-neutral-400 hover:text-neutral-200'
              }`}
            >
              全部
            </button>
            <button
              onClick={() => setSourceFilter(sourceFilter === 'with_local' ? 'all' : 'with_local')}
              className={`px-2.5 py-1 rounded-md text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                sourceFilter === 'with_local' ? 'bg-neutral-800 text-emerald-400' : 'text-neutral-400 hover:text-neutral-200'
              }`}
            >
              <Folder className="w-3.5 h-3.5" />
              <span>本地已关联</span>
            </button>
            <button
              onClick={() => setSourceFilter(sourceFilter === 'with_activity' ? 'all' : 'with_activity')}
              className={`px-2.5 py-1 rounded-md text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                sourceFilter === 'with_activity' ? 'bg-neutral-800 text-red-400' : 'text-neutral-400 hover:text-neutral-200'
              }`}
            >
              <Clock3 className="w-3.5 h-3.5" />
              <span>有游玩记录</span>
            </button>

            <div className="flex items-center gap-1.5 ml-1 pl-2 border-l border-neutral-800">
              <ArrowUpDown className="w-3.5 h-3.5 text-neutral-500" />
              <select
                value={sortBy}
                onChange={(e) => setSortBy(e.target.value as any)}
                className="px-2 py-1 bg-neutral-900 border border-neutral-800 rounded-md text-xs text-neutral-200 focus:outline-none focus:border-emerald-500 cursor-pointer"
                title="排序方式"
              >
                <option value="default">默认排序</option>
                <option value="playtime_desc">游玩时长 ↓</option>
                <option value="last_played_desc">最近游玩 ↓</option>
                <option value="title_asc">名称 A-Z</option>
              </select>
            </div>

            <button
              onClick={() => loadGames()}
              className="p-1.5 rounded-md hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200 transition-colors ml-1"
              title="刷新游戏列表"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </div>

        {/* Active PC Play Session / Notification Banner */}
        {(activePcSession || sessionBannerMsg || autoMatchMsg || (autoMatching && autoMatchProgress)) && (
          <div className="mx-6 mt-4 space-y-2">
            {autoMatching && autoMatchProgress && (
              <div className="p-3 rounded-xl bg-sky-950/40 border border-sky-500/40 text-xs text-sky-200 flex items-center justify-between animate-in fade-in">
                <div className="flex items-center gap-2 min-w-0">
                  <Sparkles className="w-4 h-4 text-sky-400 animate-spin shrink-0" />
                  <span className="truncate">
                    正在后台并发匹配封面 ({autoMatchProgress.current}/{autoMatchProgress.total})：
                    <strong>《{autoMatchProgress.title}》</strong> · 已成功 {autoMatchProgress.matched_count}
                  </span>
                </div>
              </div>
            )}
            {activePcSession && (
              <div className="p-3 rounded-xl bg-emerald-950/40 border border-emerald-500/40 text-xs text-emerald-200 flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <span className="w-2 h-2 rounded-full bg-emerald-400 animate-ping" />
                  <span>
                    正在游玩并后台计时中: <strong>《{activePcSession.work_title}》</strong>（退出游戏后自动结算累计时长）
                  </span>
                </div>
                <span className="font-mono text-[11px] text-emerald-300 truncate max-w-xs">
                  {activePcSession.executable_path}
                </span>
              </div>
            )}
            {sessionBannerMsg && (
              <div className="p-3 rounded-xl bg-amber-950/30 border border-amber-500/30 text-xs text-amber-200 flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <Trophy className="w-4 h-4 text-amber-400 shrink-0" />
                  <span>{sessionBannerMsg}</span>
                </div>
                <button
                  onClick={() => setSessionBannerMsg(null)}
                  className="text-neutral-400 hover:text-neutral-200 ml-2 p-0.5 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            )}
            {autoMatchMsg && (
              <div className="p-3 rounded-xl bg-emerald-950/40 border border-emerald-800 text-xs text-emerald-300 flex items-center justify-between animate-in fade-in">
                <div className="flex items-center gap-2">
                  <Sparkles className="w-4 h-4 text-emerald-400 shrink-0" />
                  <span>{autoMatchMsg}</span>
                </div>
                <button
                  onClick={() => setAutoMatchMsg(null)}
                  className="text-neutral-500 hover:text-neutral-300 ml-2 p-0.5 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            )}
          </div>
        )}

        {/* Game Cards Grid */}
        <div className="flex-1 overflow-y-auto p-6">
          {loading && games.length === 0 ? (
            <div className="flex items-center justify-center h-48 text-neutral-500 text-xs">
              正在加载个人游戏库...
            </div>
          ) : filteredGames.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-64 text-center">
              <Gamepad2 className="w-12 h-12 text-neutral-700 mb-3" />
              <h3 className="text-sm font-semibold text-neutral-300 mb-1">未匹配到符合条件的游戏</h3>
              <p className="text-xs text-neutral-500 max-w-sm mb-4">
                你可以点击“扫描本地游戏候选”从本地硬盘自动检测游戏目录，或手动录入新的单机/Steam游戏档案。
              </p>
              <button
                onClick={() => setShowCandidateModal(true)}
                className="px-3.5 py-2 rounded-lg bg-emerald-500/20 text-emerald-300 hover:bg-emerald-500/30 text-xs font-medium flex items-center gap-2 transition-colors cursor-pointer"
              >
                <FolderSearch className="w-4 h-4" />
                <span>扫描本地游戏候选</span>
              </button>
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
              {filteredGames.map((game) => {
                const meta = game.properties?.work as any;
                const progress = meta?.progress;
                const desc = game.description || '';
                const pathMatch = desc.match(/[a-zA-Z]:[/\\][^,\n\r]+/);
                const localPath = pathMatch ? pathMatch[0].trim() : null;
                const isSelected = activeGameId === game.id;
                const computed = gameComputedMap.get(game.id);
                const platforms = computed?.platforms || [];
                const actSummary = computed?.actSummary;
                const executablePath = meta?.type_metadata?.executable_path as string | undefined;
                const isRunningThis = activePcSession?.work_id === game.id;

                return (
                  <div
                    key={game.id}
                    onClick={() => setActiveGameId(game.id)}
                    className={`rounded-xl border p-4 transition-all cursor-pointer relative group flex flex-col justify-between ${
                      isSelected
                        ? 'bg-neutral-900 border-emerald-500/80 shadow-lg shadow-emerald-500/10'
                        : 'bg-neutral-900/60 border-neutral-800/80 hover:border-neutral-700 hover:bg-neutral-900'
                    }`}
                  >
                    <div>
                      {/* Cover Poster / Artwork */}
                      <div className="w-full h-44 rounded-lg overflow-hidden mb-3 border border-neutral-800/80 bg-neutral-950">
                        <CoverImage
                          assetId={meta?.cover_asset_id}
                          title={game.title}
                          className="w-full h-full"
                        />
                      </div>

                      {/* Top Bar: Platform Badges & Status */}
                      <div className="flex items-center justify-between gap-2 mb-2">
                        <div className="flex items-center gap-1 flex-wrap min-w-0">
                          {platforms.length > 0 ? (
                            platforms.map((platform) => (
                              <span
                                key={platform}
                                className={`text-[10px] font-mono px-2 py-0.5 rounded border flex items-center gap-1 ${getPlatformBadgeClass(platform)}`}
                              >
                                <Gamepad2 className="w-2.5 h-2.5 opacity-80" />
                                <span>{platform}</span>
                              </span>
                            ))
                          ) : (
                            <span className="text-[11px] font-mono px-2 py-0.5 rounded bg-neutral-800 text-neutral-300 flex items-center gap-1">
                              <Gamepad2 className="w-3 h-3 text-emerald-400" />
                              <span>Game</span>
                            </span>
                          )}
                        </div>
                        <div className="shrink-0">
                          {getStatusBadge(meta?.status || game.properties?.status)}
                        </div>
                      </div>

                      {/* Title & Original Title */}
                      <h3 className="font-semibold text-sm text-neutral-100 group-hover:text-emerald-300 transition-colors line-clamp-1">
                        {game.title}
                      </h3>
                      {meta?.original_title && (
                        <p className="text-xs text-neutral-500 font-sans line-clamp-1 mb-2">
                          {meta.original_title}
                        </p>
                      )}

                      {/* Description / Summary */}
                      {game.description && (
                        <p className="text-xs text-neutral-400 line-clamp-2 leading-relaxed mb-3 mt-1">
                          {game.description}
                        </p>
                      )}
                    </div>

                    {/* Bottom Details & Progress */}
                    <div className="space-y-2.5 pt-3 border-t border-neutral-800/60 mt-2">
                      {/* Playtime & Activity Badge */}
                      {actSummary?.hasActivity && (
                        <div className="flex items-center justify-between gap-2 text-xs bg-neutral-950/80 px-2.5 py-1.5 rounded-lg border border-neutral-800/80">
                          <div className="flex items-center gap-1.5 min-w-0 text-neutral-300">
                            <Clock3 className="w-3.5 h-3.5 text-red-400 shrink-0" />
                            <span className="font-mono text-[11px] text-emerald-400 font-semibold">
                              {actSummary.totalPlaytimeSeconds > 0
                                ? `累计 ${formatPlaytimeCompact(actSummary.totalPlaytimeSeconds)}`
                                : actSummary.achievementLabel || '已关联记录'}
                            </span>
                            {actSummary.totalLaunches > 0 && (
                              <span className="text-[11px] text-neutral-400 font-mono">
                                · {actSummary.totalLaunches} 次
                              </span>
                            )}
                          </div>
                          {actSummary.primarySourceLabel && (
                            <span className="text-[10px] font-mono text-neutral-500 truncate max-w-[125px]">
                              {actSummary.primarySourceLabel}
                            </span>
                          )}
                        </div>
                      )}

                      {/* Bound Executable Quick Launcher */}
                      {executablePath && (
                        <div className="flex items-center justify-between gap-2 text-xs bg-emerald-950/20 px-2.5 py-1.5 rounded-lg border border-emerald-500/25">
                          <span className="font-mono text-[11px] text-neutral-300 truncate" title={executablePath}>
                            {executablePath.split(/[/\\]/).pop()}
                          </span>
                          <button
                            onClick={(e) => handleLaunchPcGame(game.id, e)}
                            disabled={!!activePcSession}
                            className="px-2 py-0.5 rounded bg-emerald-500 hover:bg-emerald-400 text-neutral-950 text-[11px] font-bold flex items-center gap-1 shrink-0 cursor-pointer disabled:opacity-50"
                          >
                            <Play className="w-2.5 h-2.5 fill-current" />
                            <span>{isRunningThis ? '运行计时中' : '启动并计时'}</span>
                          </button>
                        </div>
                      )}

                      {/* Local Path Badge */}
                      {localPath ? (
                        <div className="flex items-center justify-between gap-2 text-xs bg-neutral-950/80 px-2.5 py-1.5 rounded-lg border border-neutral-800/80">
                          <div className="flex items-center gap-1.5 min-w-0 text-neutral-300">
                            <FolderOpen className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                            <span className="font-mono text-[11px] truncate" title={localPath}>
                              {localPath}
                            </span>
                          </div>
                          <button
                            onClick={(e) => {
                              e.stopPropagation();
                              handleOpenPath(localPath);
                            }}
                            className="text-[11px] text-emerald-400 hover:text-emerald-300 font-medium shrink-0 cursor-pointer"
                            title="在资源管理器中打开目录"
                          >
                            打开
                          </button>
                        </div>
                      ) : !actSummary?.hasActivity && !executablePath ? (
                        <div className="text-[11px] text-neutral-600 flex items-center gap-1 italic">
                          <ExternalLink className="w-3 h-3" />
                          <span>手动建档作品</span>
                        </div>
                      ) : null}

                      {/* Progress Bar & Stepper */}
                      <div className="flex items-center justify-between gap-3 text-xs">
                        <div className="flex-1">
                          <div className="flex justify-between text-[11px] text-neutral-400 mb-1">
                            <span>游玩进度</span>
                            <span className="font-mono font-medium text-emerald-400">
                              {progress
                                ? `${progress.position}${progress.total_positions ? ` / ${progress.total_positions}` : ''} ${progress.unit || '章'}`
                                : '0'}
                            </span>
                          </div>
                          <div className="w-full bg-neutral-800 h-1.5 rounded-full overflow-hidden">
                            <div
                              className="bg-emerald-500 h-full rounded-full transition-all"
                              style={{
                                width: `${Math.min(
                                  100,
                                  progress?.total_positions
                                    ? (progress.position / progress.total_positions) * 100
                                    : progress?.position
                                    ? 45
                                    : 0
                                )}%`,
                              }}
                            />
                          </div>
                        </div>

                        {/* Stepper buttons (+ / -) */}
                        <div className="flex items-center gap-1">
                          <button
                            onClick={(e) => handleQuickStepProgress(game.id, progress?.position || 0, -1, e)}
                            className="p-1 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-300 hover:text-white transition-colors"
                            title="进度 -1"
                          >
                            <Minus className="w-3 h-3" />
                          </button>
                          <button
                            onClick={(e) => handleQuickStepProgress(game.id, progress?.position || 0, 1, e)}
                            className="p-1 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-300 hover:text-white transition-colors"
                            title="进度 +1"
                          >
                            <Plus className="w-3 h-3" />
                          </button>
                        </div>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* Unified Work Detail Drawer */}
      {activeGameId && (
        <WorkDetailDrawer
          workId={activeGameId}
          onClose={() => setActiveGameId(null)}
          onRefreshAll={async () => {
            await loadGames();
            if (onRefreshAll) await onRefreshAll();
          }}
          availableAssets={assets}
        />
      )}

      {/* Candidate Detection Modal */}
      {showCandidateModal && (
        <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
          <div className="bg-neutral-900 border border-neutral-800 rounded-2xl w-full max-w-2xl overflow-hidden shadow-2xl flex flex-col max-h-[85vh]">
            <div className="p-5 border-b border-neutral-800 flex items-center justify-between">
              <div className="flex items-center gap-2">
                <div className="w-7 h-7 rounded-lg bg-emerald-500/10 flex items-center justify-center text-emerald-400">
                  <FolderSearch className="w-4 h-4" />
                </div>
                <div>
                  <h3 className="font-bold text-sm text-white">扫描本地游戏候选 (Candidate Detection)</h3>
                  <p className="text-xs text-neutral-400 mt-0.5">
                    仅提供识别建议，绝不擅自批量向数据库写入未确认的垃圾条目
                  </p>
                </div>
              </div>
              <button
                onClick={() => setShowCandidateModal(false)}
                className="p-1 rounded hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            {/* Folder Input & Scan trigger */}
            <div className="p-5 border-b border-neutral-800/60 bg-neutral-950/50">
              <div className="flex gap-2">
                <input
                  type="text"
                  value={scanPath}
                  onChange={(e) => setScanPath(e.target.value)}
                  placeholder="例如: D:/Games 或 E:/SteamLibrary/steamapps/common"
                  className="flex-1 px-3 py-2 bg-neutral-900 border border-neutral-700 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-emerald-500 font-mono"
                />
                <button
                  type="button"
                  onClick={handlePickCandidateFolder}
                  className="px-3 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-300 text-xs font-medium border border-neutral-700 transition-colors"
                >
                  浏览...
                </button>
                <button
                  type="button"
                  onClick={handleRunCandidateScan}
                  disabled={scanningCandidates}
                  className="px-4 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-neutral-950 text-xs font-bold transition-all disabled:opacity-50 flex items-center gap-1.5"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${scanningCandidates ? 'animate-spin' : ''}`} />
                  <span>{scanningCandidates ? '扫描中...' : '开始扫描'}</span>
                </button>
              </div>

              {candidateError && (
                <div className="flex items-center gap-1.5 text-xs text-amber-400 mt-2.5">
                  <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                  <span>{candidateError}</span>
                </div>
              )}
            </div>

            {/* Candidate List */}
            <div className="flex-1 overflow-y-auto p-5 space-y-3">
              {candidates.length === 0 ? (
                <div className="text-center py-12 text-xs text-neutral-500">
                  {scanningCandidates ? '正在分析子目录特征与执行文件...' : '输入游戏根目录并点击开始扫描'}
                </div>
              ) : (
                candidates.map((cand) => (
                  <div
                    key={cand.id}
                    className="p-3.5 rounded-xl bg-neutral-950 border border-neutral-800/90 flex items-center justify-between gap-3 text-xs"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 mb-1">
                        <span className="font-bold text-neutral-200 text-sm">{cand.deduced_title}</span>
                        {cand.has_executable && (
                          <span className="px-1.5 py-0.5 rounded text-[10px] bg-emerald-500/10 text-emerald-400 border border-emerald-500/20 font-mono">
                            .exe 就绪
                          </span>
                        )}
                        <span className="px-1.5 py-0.5 rounded text-[10px] bg-neutral-800 text-neutral-400 font-mono">
                          {cand.drive}
                        </span>
                      </div>
                      <div className="text-neutral-500 font-mono text-[11px] truncate" title={cand.path}>
                        {cand.path}
                      </div>

                      {/* Duplicate / Match Hint */}
                      {cand.already_linked ? (
                        <div className="mt-1.5 flex items-center gap-1 text-[11px] text-emerald-400">
                          <CheckCircle2 className="w-3 h-3" />
                          <span>已与现有档案关联（无需重复录入）</span>
                        </div>
                      ) : cand.matched_work_title ? (
                        <div className="mt-1.5 flex items-center gap-1 text-[11px] text-sky-400">
                          <Sparkles className="w-3 h-3" />
                          <span>已匹配现有游戏档案: 《{cand.matched_work_title}》</span>
                        </div>
                      ) : null}
                    </div>

                    {/* Candidate Actions */}
                    <div className="flex items-center gap-2 shrink-0">
                      {cand.already_linked ? (
                        <span className="px-2.5 py-1 rounded bg-neutral-800 text-neutral-400 text-xs border border-neutral-700">
                          已关联本目录
                        </span>
                      ) : (
                        <>
                          {cand.matched_work_id ? (
                            <button
                              onClick={() => handleLinkCandidateToGame(cand, cand.matched_work_id!)}
                              className="px-3 py-1.5 rounded-lg bg-sky-500/20 hover:bg-sky-500/30 text-sky-300 font-medium text-xs transition-colors"
                            >
                              关联为附加位置
                            </button>
                          ) : (
                            <button
                              onClick={() => handleCreateFromCandidate(cand)}
                              className="px-3 py-1.5 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-neutral-950 font-bold text-xs transition-all shadow-sm"
                            >
                              建立游戏档案
                            </button>
                          )}
                          <select
                            defaultValue=""
                            onChange={(e) => {
                              if (e.target.value) {
                                handleLinkCandidateToGame(cand, e.target.value);
                              }
                            }}
                            className="bg-neutral-900 border border-neutral-800 text-[11px] text-neutral-300 rounded px-2 py-1 max-w-[130px] truncate"
                          >
                            <option value="">关联至已有档案...</option>
                            {games.map((g) => (
                              <option key={g.id} value={g.id}>
                                {g.title}
                              </option>
                            ))}
                          </select>
                        </>
                      )}
                      <button
                        onClick={() => setCandidates((prev) => prev.filter((c) => c.id !== cand.id))}
                        className="p-1.5 rounded hover:bg-neutral-800 text-neutral-500 hover:text-neutral-300 transition-colors"
                        title="忽略此候选"
                      >
                        <X className="w-4 h-4" />
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      )}

      {/* Manual Create Game Modal */}
      {showCreateModal && (
        <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
          <div className="bg-neutral-900 border border-neutral-800 rounded-2xl w-full max-w-lg overflow-hidden shadow-2xl">
            <div className="p-5 border-b border-neutral-800 flex items-center justify-between">
              <h3 className="font-bold text-sm text-white flex items-center gap-2">
                <Gamepad2 className="w-4 h-4 text-emerald-400" />
                <span>录入新游戏档案</span>
              </h3>
              <button
                onClick={() => {
                  setShowCreateModal(false);
                  setNewPlatforms([]);
                  setCustomPlatformInput('');
                }}
                className="p-1 rounded hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <form onSubmit={handleCreateGame} className="p-5 space-y-4">
              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1.5">
                  游戏名称 <span className="text-emerald-400">*</span>
                </label>
                <input
                  type="text"
                  required
                  placeholder="例如: NieR:Automata"
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                  className="w-full px-3 py-2 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-emerald-500"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1.5">
                  原名 / 别名 (可选)
                </label>
                <input
                  type="text"
                  placeholder="例如: ニーア オートマタ"
                  value={newOrigTitle}
                  onChange={(e) => setNewOrigTitle(e.target.value)}
                  className="w-full px-3 py-2 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-emerald-500"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1.5">
                  游玩状态
                </label>
                <select
                  value={newStatus}
                  onChange={(e) => setNewStatus(e.target.value as RecordStatus)}
                  className="w-full px-3 py-2 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 focus:outline-none focus:border-emerald-500"
                >
                  <option value="in_progress">游玩中 (In Progress)</option>
                  <option value="planned">想玩 (Planned)</option>
                  <option value="completed">已通关 (Completed)</option>
                  <option value="paused">搁置 (Paused)</option>
                  <option value="dropped">弃坑 (Dropped)</option>
                </select>
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1.5">
                  所属平台 (可多选)
                </label>
                <div className="flex flex-wrap gap-1.5 mb-2">
                  {orderPlatforms([...PRESET_GAME_PLATFORMS, ...newPlatforms]).map((platform) => {
                    const selected = newPlatforms.some(
                      (p) => p.toLowerCase() === platform.toLowerCase()
                    );
                    return (
                      <button
                        key={platform}
                        type="button"
                        onClick={() => handleToggleNewPlatform(platform)}
                        className={`px-2.5 py-1 rounded-lg text-[11px] font-medium border transition-colors cursor-pointer ${
                          selected
                            ? getPlatformBadgeClass(platform, true)
                            : 'bg-neutral-950 text-neutral-400 border-neutral-800 hover:text-neutral-200 hover:border-neutral-700'
                        }`}
                      >
                        {platform}
                      </button>
                    );
                  })}
                </div>
                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    placeholder="自定义平台，例如 PS5 / Steam Deck..."
                    value={customPlatformInput}
                    onChange={(e) => setCustomPlatformInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        handleAddCustomNewPlatform();
                      }
                    }}
                    className="flex-1 px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-emerald-500"
                  />
                  <button
                    type="button"
                    onClick={handleAddCustomNewPlatform}
                    className="px-3 py-1.5 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-xs font-medium transition-colors"
                  >
                    + 添加
                  </button>
                </div>
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1.5">
                  本地存储目录 (可选)
                </label>
                <input
                  type="text"
                  placeholder="例如: E:\Games\NieR_Automata"
                  value={newLocalPath}
                  onChange={(e) => setNewLocalPath(e.target.value)}
                  className="w-full px-3 py-2 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-emerald-500 font-mono"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1.5">
                  简介与备忘
                </label>
                <textarea
                  rows={3}
                  placeholder="游戏简介、游玩平台、攻略备忘..."
                  value={newDesc}
                  onChange={(e) => setNewDesc(e.target.value)}
                  className="w-full px-3 py-2 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-emerald-500 resize-none"
                />
              </div>

              <div className="pt-2 flex justify-end gap-2.5">
                <button
                  type="button"
                  onClick={() => {
                    setShowCreateModal(false);
                    setNewPlatforms([]);
                    setCustomPlatformInput('');
                  }}
                  className="px-4 py-2 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-300 text-xs font-medium transition-colors"
                >
                  取消
                </button>
                <button
                  type="submit"
                  disabled={creating}
                  className="px-5 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-neutral-950 text-xs font-bold transition-all disabled:opacity-50"
                >
                  {creating ? '创建中...' : '确认创建'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
      {/* Switch Import Modal */}
      <SwitchImportModal
        isOpen={showSwitchImportModal}
        onClose={() => setShowSwitchImportModal(false)}
        onSuccess={async () => {
          await loadGames();
          if (onRefreshAll) await onRefreshAll();
        }}
      />
      {/* PC Offline Save & Achievement Sync Modal */}
      <PcOfflineSyncModal
        isOpen={showPcSyncModal}
        onClose={() => setShowPcSyncModal(false)}
        onSuccess={async () => {
          await loadGames();
          if (onRefreshAll) await onRefreshAll();
        }}
      />
    </div>
  );
};
