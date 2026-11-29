import React, { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  X,
  ExternalLink,
  Plus,
  Compass,
  Archive,
  HardDrive,
  FolderOpen,
  Folder,
  Layers,
  Minus,
  Clock,
  Trash2,
  Gamepad2,
  AlertTriangle,
  Image as ImageIcon,
  Sparkles,
  Play,
  Trophy,
  Monitor,
  RefreshCw,
} from 'lucide-react';
import {
  Asset,
  Entity,
  WorkSummary,
  RecordStatus,
  ExternalReference,
  GameActivityRecord,
  WorkAchievementStatus,
  ParsedPcSave,
  ActivePlaySession,
  PcSessionEvent,
} from '../types';
import {
  PRESET_GAME_PLATFORMS,
  getExplicitGamePlatforms,
  getPlatformBadgeClass,
  hasLocalDrivePath,
  normalizePlatform,
  orderPlatforms,
  providerToPlatform,
} from '../utils/gamePlatforms';
import { ExperienceModal } from './ExperienceModal';
import { CoverImage } from './CoverImage';
import { OnlineCoverModal } from './OnlineCoverModal';

interface WorkDetailDrawerProps {
  workId: string | null;
  onClose: () => void;
  onRefreshAll?: () => Promise<void> | void;
  availableAssets: Asset[];
}

export const WorkDetailDrawer: React.FC<WorkDetailDrawerProps> = ({
  workId,
  onClose,
  onRefreshAll,
  availableAssets,
}) => {
  const [summary, setSummary] = useState<WorkSummary | null>(null);
  const [loading, setLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Experience modal state
  const [showExpModal, setShowExpModal] = useState(false);
  const [expDefaultType, setExpDefaultType] = useState('completed');
  const [expDefaultPlatform, setExpDefaultPlatform] = useState('');
  const [expDefaultNote, setExpDefaultNote] = useState('');

  // Game activity records
  const [activities, setActivities] = useState<GameActivityRecord[]>([]);

  // Add Ref Modal State
  const [showAddRefModal, setShowAddRefModal] = useState(false);
  const [refProvider, setRefProvider] = useState('steam');
  const [refTitle, setRefTitle] = useState('');
  const [refUrl, setRefUrl] = useState('');
  const [addingRef, setAddingRef] = useState(false);

  // Link Asset Modal State
  const [showLinkAssetModal, setShowLinkAssetModal] = useState(false);
  const [assetSearchQuery, setAssetSearchQuery] = useState('');

  // Alias addition
  const [showAddAlias, setShowAddAlias] = useState(false);
  const [newAliasInput, setNewAliasInput] = useState('');

  // Game platforms editing
  const [customPlatformInput, setCustomPlatformInput] = useState('');
  const [savingPlatforms, setSavingPlatforms] = useState(false);

  // PC Launch, Save & Offline Achievements
  const [workAchievements, setWorkAchievements] = useState<WorkAchievementStatus | null>(null);
  const [loadingAchievements, setLoadingAchievements] = useState(false);
  const [pcAppidInput, setPcAppidInput] = useState('');
  const [savingPcConfig, setSavingPcConfig] = useState(false);
  const [refreshingSave, setRefreshingSave] = useState(false);
  const [launchingGame, setLaunchingGame] = useState(false);
  const [activePcSession, setActivePcSession] = useState<ActivePlaySession | null>(null);
  const [pcActionNotice, setPcActionNotice] = useState<string | null>(null);

  // Cover uploading state
  const [uploadingCover, setUploadingCover] = useState(false);
  const [showOnlineCoverModal, setShowOnlineCoverModal] = useState(false);

  const safeInvoke = async <T,>(cmd: string, args?: Record<string, unknown>): Promise<T | null> => {
    try {
      return await invoke<T>(cmd, args);
    } catch (err: any) {
      console.warn(`[Tauri IPC] '${cmd}' failed:`, err);
      setErrorMsg(err?.message || String(err));
      return null;
    }
  };

  const loadSummary = useCallback(async () => {
    if (!workId) {
      setSummary(null);
      setActivities([]);
      setWorkAchievements(null);
      setPcAppidInput('');
      return;
    }
    setLoading(true);
    setErrorMsg(null);
    try {
      const [data, acts, activeSess] = await Promise.all([
        safeInvoke<WorkSummary>('get_work_summary', { id: workId }),
        safeInvoke<GameActivityRecord[]>('list_game_activities', { workId }),
        safeInvoke<ActivePlaySession | null>('get_active_pc_session'),
      ]);
      if (data) {
        setSummary(data);
        const wm: any = data.work_metadata || (data.entity?.properties?.work as any);
        const isGame = (wm?.work_type || data.entity?.entity_type) === 'game';
        const storedAppid = (wm?.type_metadata?.steam_appid as string | undefined) || '';
        setPcAppidInput(storedAppid);
        if (isGame) {
          setLoadingAchievements(true);
          safeInvoke<WorkAchievementStatus | null>('get_work_achievements', {
            workId,
            allowNetwork: true,
          })
            .then((achStatus) => setWorkAchievements(achStatus || null))
            .finally(() => setLoadingAchievements(false));
        } else {
          setWorkAchievements(null);
        }
      }
      if (acts) setActivities(acts);
      setActivePcSession(activeSess || null);
    } finally {
      setLoading(false);
    }
  }, [workId]);

  useEffect(() => {
    setPcActionNotice(null);
    loadSummary();
  }, [loadSummary]);

  useEffect(() => {
    if (!workId) return;
    const unlistenSession = listen<PcSessionEvent>('pc-session-updated', (event) => {
      setActivePcSession(event.payload?.active || null);
      if (event.payload?.last_completed?.work_id === workId) {
        loadSummary();
      }
    });
    const unlistenAch = listen('pc-achievement-unlocked', () => {
      loadSummary();
    });
    return () => {
      unlistenSession.then((u) => u()).catch(() => {});
      unlistenAch.then((u) => u()).catch(() => {});
    };
  }, [workId, loadSummary]);

  if (!workId) return null;

  const work = summary?.entity;
  const meta = summary?.work_metadata || (work?.properties?.work as any);
  const progress = meta?.progress;
  const aliases: string[] = meta?.aliases || [];

  const isGameWork = (meta?.work_type || work?.entity_type) === 'game';
  const explicitPlatforms = work ? getExplicitGamePlatforms(work) : [];
  const inferredPlatformSet = new Set<string>();
  for (const act of activities) {
    const p = providerToPlatform(act.provider);
    if (p) inferredPlatformSet.add(p);
  }
  if (work && hasLocalDrivePath(work)) {
    inferredPlatformSet.add('PC');
  }
  const inferredPlatforms = orderPlatforms(inferredPlatformSet);
  const platformChoices = orderPlatforms([
    ...PRESET_GAME_PLATFORMS,
    ...explicitPlatforms,
    ...inferredPlatforms,
  ]);

  // Status update
  const handleUpdateStatus = async (newStatus: RecordStatus) => {
    if (newStatus === 'completed') {
      setExpDefaultType('completed');
      setShowExpModal(true);
      return;
    }
    await safeInvoke('update_work_status', { id: workId, status: newStatus });
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Progress update
  const handleUpdateProgress = async (newPos: number) => {
    if (!workId) return;
    const pos = Math.max(0, newPos);
    await safeInvoke('update_work_progress', {
      entityId: workId,
      position: pos,
      positionType: progress?.position_type || 'episode',
      totalPositions: progress?.total_positions || null,
      unit: progress?.unit || null,
    });
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Add alias
  const handleAddAlias = async () => {
    if (!newAliasInput.trim() || !workId) return;
    const updated = Array.from(new Set([...aliases, newAliasInput.trim()]));
    await safeInvoke('update_work_aliases', { id: workId, aliases: updated });
    setNewAliasInput('');
    setShowAddAlias(false);
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Remove alias
  const handleRemoveAlias = async (aliasToRemove: string) => {
    if (!workId) return;
    const updated = aliases.filter((a) => a !== aliasToRemove);
    await safeInvoke('update_work_aliases', { id: workId, aliases: updated });
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Save explicit platforms
  const handleSavePlatforms = async (nextPlatforms: string[]) => {
    if (!workId || savingPlatforms) return;
    setSavingPlatforms(true);
    try {
      const updated = await safeInvoke<Entity>('update_work_platforms', {
        id: workId,
        platforms: orderPlatforms(nextPlatforms),
      });
      if (updated) {
        await loadSummary();
        if (onRefreshAll) await onRefreshAll();
      }
    } finally {
      setSavingPlatforms(false);
    }
  };

  const handleToggleExplicitPlatform = async (platform: string) => {
    const norm = normalizePlatform(platform);
    if (!norm) return;
    const exists = explicitPlatforms.some(
      (p) => p.toLowerCase() === norm.toLowerCase()
    );
    const next = exists
      ? explicitPlatforms.filter((p) => p.toLowerCase() !== norm.toLowerCase())
      : [...explicitPlatforms, norm];
    await handleSavePlatforms(next);
  };

  const handleAddCustomPlatform = async () => {
    const norm = normalizePlatform(customPlatformInput);
    if (!norm) return;
    setCustomPlatformInput('');
    await handleSavePlatforms([...explicitPlatforms, norm]);
  };

  // PC Launch, Save & Steam AppID Config
  const currentExePath = (meta?.type_metadata?.executable_path as string | undefined) || '';
  const currentSavePath = (meta?.type_metadata?.save_path as string | undefined) || '';
  const currentSteamAppid = (meta?.type_metadata?.steam_appid as string | undefined) || '';

  const savePcConfig = async (
    nextAppid: string | null,
    nextExe: string | null,
    nextSave: string | null
  ): Promise<boolean> => {
    if (!workId) return false;
    setSavingPcConfig(true);
    try {
      const res = await safeInvoke<Entity>('update_work_pc_config', {
        id: workId,
        steamAppid: nextAppid,
        executablePath: nextExe,
        savePath: nextSave,
      });
      if (res) {
        await loadSummary();
        if (onRefreshAll) await onRefreshAll();
        return true;
      }
      return false;
    } finally {
      setSavingPcConfig(false);
    }
  };

  const handlePickExeFile = async () => {
    const picked = await safeInvoke<string | null>('pick_exe_file');
    if (!picked) return;
    const ok = await savePcConfig(currentSteamAppid || null, picked, currentSavePath || null);
    if (ok) {
      setPcActionNotice(`已绑定启动程序: ${picked}`);
    }
  };

  const handlePickSaveFile = async () => {
    const picked = await safeInvoke<string | null>('pick_save_file');
    if (!picked) return;
    const ok = await savePcConfig(currentSteamAppid || null, currentExePath || null, picked);
    if (ok) {
      const parsed = await safeInvoke<ParsedPcSave | null>('refresh_pc_work_save', { workId });
      if (parsed) {
        setPcActionNotice(
          `已解析存档: ${parsed.summary_label}（${(parsed.playtime_seconds / 3600).toFixed(1)} h）`
        );
      } else {
        setPcActionNotice(`已绑定存档文件: ${picked}`);
      }
      await loadSummary();
      if (onRefreshAll) await onRefreshAll();
    }
  };

  const handleRefreshPcSave = async () => {
    if (!workId) return;
    setRefreshingSave(true);
    try {
      const parsed = await safeInvoke<ParsedPcSave | null>('refresh_pc_work_save', { workId });
      if (parsed) {
        setPcActionNotice(
          `已刷新存档时长: ${parsed.summary_label} · ${(parsed.playtime_seconds / 3600).toFixed(1)} h`
        );
        await loadSummary();
        if (onRefreshAll) await onRefreshAll();
      } else {
        setPcActionNotice('未识别到已内置解析器的本地存档（可用「启动游戏并计时」追踪时长）');
      }
    } finally {
      setRefreshingSave(false);
    }
  };

  const handleSaveAppid = async () => {
    const trimmed = pcAppidInput.trim();
    const ok = await savePcConfig(trimmed || null, currentExePath || null, currentSavePath || null);
    if (ok) {
      setPcActionNotice(trimmed ? `已关联 Steam AppID: ${trimmed}` : '已清除 Steam AppID');
    }
  };

  const handleLaunchPcGame = async () => {
    if (!workId) return;
    setLaunchingGame(true);
    setPcActionNotice(null);
    try {
      const sess = await invoke<ActivePlaySession>('launch_pc_game', { workId });
      setActivePcSession(sess);
      setPcActionNotice(`已启动《${sess.work_title}》，后台正在计时...`);
    } catch (err: any) {
      setErrorMsg(typeof err === 'string' ? err : err?.message || '启动游戏失败');
    } finally {
      setLaunchingGame(false);
    }
  };

  // Archive experience
  const handleArchiveExperience = async (expId: string) => {
    if (!confirm('确定归档此条经历足迹吗？')) return;
    await safeInvoke('archive_experience', { id: expId });
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Relocate directory
  const handleRelocateDirectory = async (oldAssetId: string) => {
    const newPath = await safeInvoke<string | null>('pick_folder');
    if (!newPath || !workId) return;
    await safeInvoke('relocate_work_directory', {
      workId,
      oldAssetId,
      newPath,
    });
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Add External Reference
  const handleAddRef = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!refUrl.trim() || !workId) return;
    setAddingRef(true);
    try {
      const ref: ExternalReference = {
        id: 'ref_' + Math.random().toString(36).substring(2, 9),
        entity_id: workId,
        provider: refProvider,
        title: refTitle.trim() || refProvider,
        url: refUrl.trim(),
        description: null,
        metadata: {},
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
      };
      await safeInvoke('create_external_reference', { reference: ref });
      // Set as primary if no primary yet
      if (!summary?.external_references.length) {
        await safeInvoke('set_primary_external_reference', {
          workId,
          referenceId: ref.id,
        });
      }
      setShowAddRefModal(false);
      setRefTitle('');
      setRefUrl('');
      await loadSummary();
      if (onRefreshAll) await onRefreshAll();
    } finally {
      setAddingRef(false);
    }
  };

  // Delete work
  const handleDeleteWork = async () => {
    if (!confirm(`确定彻底删除作品《${work?.title || ''}》档案吗？所有关联经历与关系也将一并移除。`)) return;
    await safeInvoke('delete_entity', { id: workId });
    if (onRefreshAll) await onRefreshAll();
    onClose();
  };

  // Pick & Set work cover
  const handlePickCover = async () => {
    if (!workId) return;
    try {
      setUploadingCover(true);
      setErrorMsg(null);
      const filePath = await safeInvoke<string | null>('pick_image_file');
      if (!filePath) return;
      const res = await safeInvoke('set_work_cover_from_file', {
        workId,
        filePath,
      });
      if (res) {
        await loadSummary();
        if (onRefreshAll) await onRefreshAll();
      }
    } catch (err: any) {
      console.error('Failed to set work cover:', err);
      setErrorMsg(err?.message || String(err));
    } finally {
      setUploadingCover(false);
    }
  };

  // Remove work cover
  const handleRemoveCover = async () => {
    if (!workId) return;
    if (!confirm('确定移除该作品的封面关联吗？')) return;
    try {
      setUploadingCover(true);
      setErrorMsg(null);
      await safeInvoke('remove_work_cover', { workId });
      await loadSummary();
      if (onRefreshAll) await onRefreshAll();
    } catch (err: any) {
      console.error('Failed to remove work cover:', err);
      setErrorMsg(err?.message || String(err));
    } finally {
      setUploadingCover(false);
    }
  };

  // Link asset
  const handleLinkAsset = async (assetId: string) => {
    if (!workId) return;
    const relation = {
      id: 'rel_' + Math.random().toString(36).substring(2, 9),
      source_id: assetId,
      source_type: 'asset',
      relation_type: 'attaches',
      target_id: workId,
      target_type: 'entity',
      metadata: {},
      created_at: new Date().toISOString(),
    };
    await safeInvoke('create_relation', { relation });
    setShowLinkAssetModal(false);
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  // Unlink asset
  const handleUnlinkAsset = async (assetId: string) => {
    if (!workId) return;
    await safeInvoke('delete_relation_between', {
      sourceId: assetId,
      targetId: workId,
    });
    await loadSummary();
    if (onRefreshAll) await onRefreshAll();
  };

  return (
    <>
      <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/75 backdrop-blur-sm animate-in fade-in">
        <div className="bg-neutral-900 border border-neutral-800 rounded-2xl w-full max-w-3xl max-h-[90vh] flex flex-col shadow-2xl overflow-hidden">
          {/* Header */}
          <div className="p-5 border-b border-neutral-800 flex items-center justify-between bg-neutral-900/60">
            <div className="flex items-center gap-3 min-w-0">
              <span className="p-2 rounded-xl bg-indigo-500/10 text-indigo-400 border border-indigo-500/20">
                <Layers className="w-5 h-5" />
              </span>
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-neutral-800 text-neutral-400">
                    {meta?.work_type || work?.entity_type || 'work'}
                  </span>
                  <h3 className="text-base font-bold text-white truncate">
                    {work?.title || '加载中...'}
                  </h3>
                </div>
                {meta?.original_title && (
                  <p className="text-xs text-neutral-400 mt-0.5 truncate">
                    原名: {meta.original_title}
                  </p>
                )}
              </div>
            </div>

            <div className="flex items-center gap-2">
              <button
                onClick={handleDeleteWork}
                className="p-1.5 rounded-lg hover:bg-neutral-800 text-neutral-500 hover:text-red-400 transition-colors"
                title="删除作品档案"
              >
                <Trash2 className="w-4 h-4" />
              </button>
              <button
                onClick={onClose}
                className="p-1.5 rounded-lg hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200 transition-colors"
              >
                <X className="w-5 h-5" />
              </button>
            </div>
          </div>

          {/* Drawer Body */}
          <div className="flex-1 overflow-y-auto p-6 space-y-6">
            {loading && !summary ? (
              <div className="text-center py-16 text-neutral-500 text-xs">正在加载作品详情...</div>
            ) : summary ? (
              <>
                {errorMsg && (
                  <div className="p-3 rounded-xl bg-red-950/40 border border-red-800 text-xs text-red-300">
                    {errorMsg}
                  </div>
                )}
                {/* Cover Hero Card */}
                <div className="flex flex-col sm:flex-row gap-5 p-4 rounded-xl bg-neutral-950 border border-neutral-850 items-center sm:items-start">
                  <div className="w-32 h-44 sm:w-28 sm:h-40 flex-shrink-0 shadow-lg rounded-xl overflow-hidden border border-neutral-800 bg-neutral-900">
                    <CoverImage
                      assetId={meta?.cover_asset_id}
                      title={work?.title}
                      className="w-full h-full"
                    />
                  </div>
                  <div className="flex-1 space-y-3 min-w-0 flex flex-col justify-between self-stretch">
                    <div>
                      <div className="flex items-center gap-2">
                        <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-neutral-800 text-neutral-400">
                          {meta?.work_type || 'work'}
                        </span>
                        <h4 className="text-base font-bold text-white truncate">{work?.title}</h4>
                      </div>
                      <p className="text-xs text-neutral-400 mt-1">
                        {meta?.cover_asset_id
                          ? '已设置个人库作品封面（本地持久化媒体资产）'
                          : '尚未设置封面海报'}
                      </p>
                    </div>

                    <div className="space-y-2 pt-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          onClick={() => setShowOnlineCoverModal(true)}
                          disabled={uploadingCover}
                          className="px-3 py-1.5 rounded-lg bg-emerald-600/20 hover:bg-emerald-600/30 text-emerald-300 border border-emerald-500/30 text-xs font-medium flex items-center gap-1.5 transition-colors disabled:opacity-50 cursor-pointer shadow-sm"
                        >
                          <Sparkles className="w-3.5 h-3.5 text-emerald-400" />
                          <span>在线匹配官方封面</span>
                        </button>

                        <button
                          type="button"
                          onClick={handlePickCover}
                          disabled={uploadingCover}
                          className="px-3 py-1.5 rounded-lg bg-neutral-900 hover:bg-neutral-800 text-neutral-300 hover:text-white border border-neutral-800 text-xs font-medium flex items-center gap-1.5 transition-colors disabled:opacity-50 cursor-pointer"
                        >
                          <ImageIcon className="w-3.5 h-3.5 text-neutral-400" />
                          <span>
                            {uploadingCover
                              ? '正在处理...'
                              : meta?.cover_asset_id
                              ? '更换本地图片'
                              : '选择本地图片'}
                          </span>
                        </button>

                        {meta?.cover_asset_id && (
                          <button
                            type="button"
                            onClick={handleRemoveCover}
                            disabled={uploadingCover}
                            className="px-3 py-1.5 rounded-lg bg-neutral-900 hover:bg-neutral-800 text-neutral-400 hover:text-red-400 border border-neutral-800 text-xs font-medium flex items-center gap-1.5 transition-colors disabled:opacity-50 cursor-pointer"
                            title="解除封面绑定（不会破坏已备份的持久化文件）"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                            <span>移除封面</span>
                          </button>
                        )}
                      </div>
                      <p className="text-[11px] text-neutral-500 leading-relaxed">
                        支持在线拉取 Switch/Steam 官方素材或上传本地图片。选定封面将持久保存在媒体库，完整纳入 Vault 备份并在游戏网格自动呈现。
                      </p>
                    </div>
                  </div>
                </div>

                {/* Status & Aliases Bar */}
                <div className="flex flex-wrap items-center justify-between gap-3 p-4 rounded-xl bg-neutral-950 border border-neutral-850">
                  <div className="flex items-center gap-2">
                    <span className="text-xs text-neutral-400 font-medium">当前状态:</span>
                    <select
                      value={meta?.status || 'unknown'}
                      onChange={(e) => handleUpdateStatus(e.target.value as RecordStatus)}
                      className="px-2.5 py-1 bg-neutral-900 border border-neutral-800 rounded-lg text-xs font-semibold text-neutral-200 focus:outline-none focus:border-indigo-500 cursor-pointer"
                    >
                      <option value="in_progress">进行中 (In Progress)</option>
                      <option value="planned">想看/想玩 (Planned)</option>
                      <option value="completed">已完成/已通关 (Completed)</option>
                      <option value="paused">搁置 (Paused)</option>
                      <option value="dropped">弃坑 (Dropped)</option>
                      <option value="revisit">重温中 (Revisit)</option>
                      <option value="archived">已归档 (Archived)</option>
                    </select>
                  </div>

                  {/* Aliases */}
                  <div className="flex items-center gap-1.5 flex-wrap">
                    <span className="text-xs text-neutral-500 font-mono">别名:</span>
                    {aliases.map((al) => (
                      <span
                        key={al}
                        className="inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded bg-neutral-900 text-neutral-300 border border-neutral-800 font-mono"
                      >
                        <span>{al}</span>
                        <button
                          onClick={() => handleRemoveAlias(al)}
                          className="text-neutral-500 hover:text-red-400 ml-0.5"
                        >
                          ×
                        </button>
                      </span>
                    ))}
                    {showAddAlias ? (
                      <div className="inline-flex items-center gap-1">
                        <input
                          type="text"
                          value={newAliasInput}
                          onChange={(e) => setNewAliasInput(e.target.value)}
                          onKeyDown={(e) => e.key === 'Enter' && handleAddAlias()}
                          placeholder="输入别名..."
                          className="px-2 py-0.5 text-xs bg-neutral-900 border border-indigo-500 rounded text-neutral-200 focus:outline-none w-24 font-mono"
                          autoFocus
                        />
                        <button
                          onClick={handleAddAlias}
                          className="px-2 py-0.5 bg-indigo-600 hover:bg-indigo-500 text-white text-[11px] rounded"
                        >
                          添加
                        </button>
                        <button
                          onClick={() => setShowAddAlias(false)}
                          className="text-neutral-500 text-xs px-1"
                        >
                          取消
                        </button>
                      </div>
                    ) : (
                      <button
                        onClick={() => setShowAddAlias(true)}
                        className="text-[11px] px-2 py-0.5 rounded bg-neutral-900 hover:bg-neutral-850 text-indigo-400 border border-neutral-800 flex items-center gap-0.5 transition-colors"
                      >
                        <Plus className="w-3 h-3" />
                        <span>添加别名</span>
                      </button>
                    )}
                  </div>
                </div>

                {/* Game Platform Selector (Multi-Select + Custom) */}
                {isGameWork && (
                  <div className="p-4 rounded-xl bg-neutral-950 border border-neutral-850 space-y-2.5">
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <span className="text-neutral-300 font-semibold flex items-center gap-1.5">
                        <Layers className="w-3.5 h-3.5 text-emerald-400" />
                        <span>游戏平台</span>
                        {savingPlatforms && (
                          <span className="text-[11px] text-neutral-500 font-normal">保存中...</span>
                        )}
                      </span>
                      {inferredPlatforms.length > 0 && (
                        <span className="text-[11px] text-neutral-500">
                          自动识别来源:{' '}
                          <span className="text-neutral-300 font-mono">
                            {inferredPlatforms.join(' / ')}
                          </span>
                        </span>
                      )}
                    </div>

                    <div className="flex flex-wrap gap-1.5">
                      {platformChoices.map((platform) => {
                        const isExplicit = explicitPlatforms.some(
                          (p) => p.toLowerCase() === platform.toLowerCase()
                        );
                        const isInferred = inferredPlatforms.some(
                          (p) => p.toLowerCase() === platform.toLowerCase()
                        );
                        return (
                          <button
                            key={platform}
                            type="button"
                            disabled={savingPlatforms}
                            onClick={() => handleToggleExplicitPlatform(platform)}
                            title={
                              isExplicit
                                ? '已手动标记此平台（点击移除）'
                                : isInferred
                                ? '已从活动记录/本地路径自动识别（点击可同时固化为手动标签）'
                                : '点击添加此平台'
                            }
                            className={`px-2.5 py-1 rounded-lg text-[11px] font-medium border transition-colors cursor-pointer disabled:opacity-50 flex items-center gap-1 ${
                              isExplicit
                                ? getPlatformBadgeClass(platform, true)
                                : isInferred
                                ? `${getPlatformBadgeClass(platform, false)} border-dashed opacity-90`
                                : 'bg-neutral-900 text-neutral-400 border-neutral-800 hover:text-neutral-200 hover:border-neutral-700'
                            }`}
                          >
                            <span>{platform}</span>
                            {!isExplicit && isInferred && (
                              <span className="text-[9px] opacity-75 font-mono">自动</span>
                            )}
                          </button>
                        );
                      })}
                    </div>

                    <div className="flex items-center gap-2 pt-0.5">
                      <input
                        type="text"
                        value={customPlatformInput}
                        onChange={(e) => setCustomPlatformInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            handleAddCustomPlatform();
                          }
                        }}
                        placeholder="+ 自定义平台 (如 PS5 / Steam Deck / 3DS)..."
                        className="flex-1 px-2.5 py-1 text-xs bg-neutral-900 border border-neutral-800 rounded-lg text-neutral-200 placeholder-neutral-500 focus:outline-none focus:border-emerald-500"
                      />
                      <button
                        type="button"
                        disabled={savingPlatforms || !customPlatformInput.trim()}
                        onClick={handleAddCustomPlatform}
                        className="px-2.5 py-1 bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-[11px] font-medium rounded-lg transition-colors disabled:opacity-50"
                      >
                        + 自定义平台
                      </button>
                    </div>
                  </div>
                )}

                {/* PC Launch Timer & Save Binding Section */}
                {isGameWork && (
                  <div className="p-4 rounded-xl bg-neutral-950 border border-neutral-850 space-y-3">
                    <div className="flex items-center justify-between gap-2 text-xs">
                      <span className="text-neutral-300 font-semibold flex items-center gap-1.5">
                        <Monitor className="w-3.5 h-3.5 text-sky-400" />
                        <span>PC 启动计时、存档与离线成就配置</span>
                      </span>
                      {activePcSession?.work_id === workId && (
                        <span className="text-[11px] px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 font-medium animate-pulse">
                          运行计时中...
                        </span>
                      )}
                    </div>

                    {/* Exe launcher row */}
                    <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs p-2.5 rounded-lg bg-neutral-900/70 border border-neutral-800/80">
                      <div className="min-w-0 flex-1">
                        <div className="text-[11px] text-neutral-500">启动程序 (.exe)</div>
                        <div className="font-mono text-[11px] text-neutral-200 truncate" title={currentExePath}>
                          {currentExePath || '尚未绑定（绑定后可从 Looma 启动并自动累计时长）'}
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          onClick={handlePickExeFile}
                          disabled={savingPcConfig}
                          className="px-2.5 py-1 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-[11px] font-medium transition-colors cursor-pointer"
                        >
                          选择 .exe
                        </button>
                        {currentExePath && (
                          <button
                            type="button"
                            onClick={handleLaunchPcGame}
                            disabled={launchingGame || !!activePcSession}
                            className="px-2.5 py-1 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-neutral-950 text-[11px] font-bold flex items-center gap-1 transition-colors cursor-pointer disabled:opacity-50"
                          >
                            <Play className="w-3 h-3 fill-current" />
                            <span>{activePcSession?.work_id === workId ? '计时中' : '启动游戏'}</span>
                          </button>
                        )}
                      </div>
                    </div>

                    {/* Save path row */}
                    <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs p-2.5 rounded-lg bg-neutral-900/70 border border-neutral-800/80">
                      <div className="min-w-0 flex-1">
                        <div className="text-[11px] text-neutral-500">本地存档路径 (.sl2 / 存档文件)</div>
                        <div className="font-mono text-[11px] text-neutral-200 truncate" title={currentSavePath}>
                          {currentSavePath || '未绑定（支持艾尔登法环 ER0000.sl2 自动探测读取进度与时长）'}
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          onClick={handlePickSaveFile}
                          disabled={savingPcConfig}
                          className="px-2.5 py-1 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-[11px] font-medium transition-colors cursor-pointer"
                        >
                          选择存档
                        </button>
                        <button
                          type="button"
                          onClick={handleRefreshPcSave}
                          disabled={refreshingSave}
                          className="px-2.5 py-1 rounded-lg bg-sky-500/15 hover:bg-sky-500/25 text-sky-300 border border-sky-500/30 text-[11px] font-medium flex items-center gap-1 transition-colors cursor-pointer disabled:opacity-50"
                        >
                          <RefreshCw className={`w-3 h-3 ${refreshingSave ? 'animate-spin' : ''}`} />
                          <span>刷新存档时长</span>
                        </button>
                      </div>
                    </div>

                    {/* Steam AppID row */}
                    <div className="flex items-center gap-2 text-xs">
                      <span className="text-[11px] text-neutral-400 shrink-0">Steam AppID:</span>
                      <input
                        type="text"
                        value={pcAppidInput}
                        onChange={(e) => setPcAppidInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            handleSaveAppid();
                          }
                        }}
                        placeholder="如 1245620 (用于关联学习版成就墙与实时弹窗)"
                        className="flex-1 px-2.5 py-1 text-xs bg-neutral-900 border border-neutral-800 rounded-lg text-neutral-200 placeholder-neutral-500 font-mono focus:outline-none focus:border-emerald-500"
                      />
                      <button
                        type="button"
                        onClick={handleSaveAppid}
                        disabled={savingPcConfig}
                        className="px-2.5 py-1 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-[11px] font-medium transition-colors cursor-pointer"
                      >
                        保存 AppID
                      </button>
                    </div>

                    {pcActionNotice && (
                      <div className="text-[11px] text-emerald-300 bg-emerald-500/10 border border-emerald-500/25 rounded-lg px-2.5 py-1.5">
                        {pcActionNotice}
                      </div>
                    )}
                  </div>
                )}

                {/* Progress Tracking Section */}
                <div className="p-4 rounded-xl bg-neutral-950 border border-neutral-850 space-y-2">
                  <div className="flex items-center justify-between text-xs">
                    <span className="text-neutral-300 font-semibold flex items-center gap-1.5">
                      <Clock className="w-3.5 h-3.5 text-indigo-400" />
                      <span>进度追踪</span>
                    </span>
                    <span className="text-neutral-400 font-mono">
                      当前进度: {progress?.position || 0}
                      {progress?.total_positions ? ` / ${progress.total_positions}` : ''}{' '}
                      {progress?.unit || ''}
                    </span>
                  </div>

                  <div className="flex items-center gap-3 pt-1">
                    <button
                      onClick={() => handleUpdateProgress((progress?.position || 0) - 1)}
                      className="p-1.5 rounded-lg bg-neutral-900 hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200 border border-neutral-800 transition-colors"
                      title="后退 1"
                    >
                      <Minus className="w-3.5 h-3.5" />
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={progress?.total_positions || 100}
                      value={progress?.position || 0}
                      onChange={(e) => handleUpdateProgress(Number(e.target.value))}
                      className="flex-1 accent-indigo-500 h-1.5 bg-neutral-800 rounded-lg cursor-pointer"
                    />
                    <button
                      onClick={() => handleUpdateProgress((progress?.position || 0) + 1)}
                      className="p-1.5 rounded-lg bg-neutral-900 hover:bg-neutral-800 text-neutral-400 hover:text-neutral-200 border border-neutral-800 transition-colors"
                      title="前进 1"
                    >
                      <Plus className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                {/* Cross-Platform Playtime & Activity Records */}
                {activities.length > 0 && (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between">
                      <h4 className="text-xs font-semibold text-neutral-200 uppercase tracking-wider flex items-center gap-1.5">
                        <Gamepad2 className="w-3.5 h-3.5 text-red-400" />
                        <span>游玩时长与设备记录 ({activities.length})</span>
                      </h4>
                    </div>

                    <div className="space-y-2.5">
                      {activities.map((act) => {
                        const hours = (act.playtime_seconds / 3600).toFixed(1);
                        const peakHours = (act.peak_seen_seconds / 3600).toFixed(1);
                        const isReset = act.peak_seen_seconds > act.playtime_seconds;
                        const lastPlayed = act.last_played_at
                          ? new Date(act.last_played_at).toLocaleDateString()
                          : '未记录';

                        const isPc = act.provider.startsWith('pc_');
                        return (
                          <div
                            key={act.id}
                            className="p-3.5 rounded-xl bg-neutral-950 border border-neutral-850 space-y-2.5 text-xs"
                          >
                            <div className="flex items-center justify-between gap-2 flex-wrap">
                              <div className="flex items-center gap-2">
                                <span
                                  className={`px-2 py-0.5 rounded text-[10px] font-bold border ${
                                    isPc
                                      ? 'bg-emerald-500/10 text-emerald-400 border-emerald-500/20'
                                      : 'bg-red-500/10 text-red-400 border-red-500/20'
                                  }`}
                                >
                                  {act.source_label || (act.provider === 'switch_nx' ? 'Switch' : act.provider)}
                                </span>
                                <span className="font-mono text-emerald-400 font-bold text-sm">
                                  {hours} 小时
                                </span>
                                {act.launch_count != null && (
                                  <span className="text-[11px] text-neutral-400">
                                    • {act.launch_count} 次启动
                                  </span>
                                )}
                              </div>

                              <button
                                onClick={() => {
                                  const plat = act.provider === 'switch_nx' ? 'Switch' : 'PC';
                                  setExpDefaultType('completed');
                                  setExpDefaultPlatform(act.source_label || plat);
                                  setExpDefaultNote(`${plat} 累计游玩约 ${hours} 小时`);
                                  setShowExpModal(true);
                                }}
                                className="px-2.5 py-1 rounded-lg bg-emerald-500/10 hover:bg-emerald-500/20 text-emerald-400 border border-emerald-500/30 font-medium text-[11px] flex items-center gap-1 transition-colors cursor-pointer"
                                title="以当前游玩时长为参考，补录通关足迹"
                              >
                                <Compass className="w-3 h-3" />
                                <span>补录通关足迹</span>
                              </button>
                            </div>

                            <div className="flex items-center gap-3 text-[11px] text-neutral-400 flex-wrap">
                              <span>最近游玩: {lastPlayed}</span>
                              <span>•</span>
                              <span className="font-mono text-[10px]">
                                {isPc ? `AppID / Source ID: ${act.external_id}` : `Title ID: ${act.external_id}`}
                              </span>
                            </div>

                            {isReset && (
                              <div className="p-2 rounded-lg bg-amber-500/10 border border-amber-500/20 text-amber-300 text-[11px] flex items-center gap-1.5">
                                <AlertTriangle className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                                <span>
                                  当前源报告 {hours}h；历史曾报告 {peakHours}h（可能经历过系统重置）
                                </span>
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}

                {/* Offline Steam Achievements Wall */}
                {isGameWork && (loadingAchievements || workAchievements) && (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between gap-2 flex-wrap">
                      <h4 className="text-xs font-semibold text-neutral-200 uppercase tracking-wider flex items-center gap-1.5">
                        <Trophy className="w-3.5 h-3.5 text-amber-400" />
                        <span>
                          离线成就墙
                          {workAchievements
                            ? ` (${workAchievements.unlocked_count} / ${workAchievements.total_count})`
                            : ''}
                        </span>
                      </h4>
                      {workAchievements && workAchievements.sources.length > 0 && (
                        <div className="flex items-center gap-1">
                          {workAchievements.sources.map((src) => (
                            <span
                              key={src}
                              className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-amber-500/10 text-amber-300 border border-amber-500/20"
                            >
                              {src}
                            </span>
                          ))}
                        </div>
                      )}
                    </div>

                    {loadingAchievements && !workAchievements ? (
                      <div className="p-4 rounded-xl bg-neutral-950 border border-neutral-850 text-xs text-neutral-400">
                        正在加载离线成就与中文详情...
                      </div>
                    ) : workAchievements ? (
                      <div className="p-3.5 rounded-xl bg-neutral-950 border border-neutral-850 space-y-3">
                        <div className="space-y-1">
                          <div className="flex justify-between text-[11px] text-neutral-400">
                            <span>达成率</span>
                            <span className="font-mono text-amber-300 font-semibold">
                              {workAchievements.total_count > 0
                                ? `${Math.round(
                                    (workAchievements.unlocked_count / workAchievements.total_count) * 100
                                  )}%`
                                : '0%'}
                            </span>
                          </div>
                          <div className="w-full h-1.5 rounded-full bg-neutral-800 overflow-hidden">
                            <div
                              className="h-full bg-amber-400 rounded-full transition-all"
                              style={{
                                width: `${
                                  workAchievements.total_count > 0
                                    ? Math.min(
                                        100,
                                        (workAchievements.unlocked_count / workAchievements.total_count) * 100
                                      )
                                    : 0
                                }%`,
                              }}
                            />
                          </div>
                        </div>

                        <div className="max-h-72 overflow-y-auto grid grid-cols-1 sm:grid-cols-2 gap-2 pr-1">
                          {workAchievements.items.map((ach) => (
                            <div
                              key={ach.api_name}
                              className={`p-2 rounded-lg border flex items-center gap-2.5 text-xs ${
                                ach.achieved
                                  ? 'bg-neutral-900/90 border-amber-500/30 text-neutral-100'
                                  : 'bg-neutral-900/30 border-neutral-800/70 text-neutral-500 opacity-70'
                              }`}
                            >
                              <div className="w-9 h-9 rounded shrink-0 bg-neutral-950 border border-neutral-800 overflow-hidden flex items-center justify-center">
                                {ach.icon_url ? (
                                  <img
                                    src={ach.icon_url}
                                    alt={ach.name}
                                    className={`w-full h-full object-cover ${ach.achieved ? '' : 'grayscale opacity-50'}`}
                                  />
                                ) : (
                                  <Trophy
                                    className={`w-4 h-4 ${ach.achieved ? 'text-amber-400' : 'text-neutral-600'}`}
                                  />
                                )}
                              </div>
                              <div className="min-w-0 flex-1">
                                <div className="font-semibold text-[11px] truncate">{ach.name}</div>
                                <div className="text-[10px] text-neutral-400 line-clamp-1">
                                  {ach.description || ach.api_name}
                                </div>
                                {ach.achieved && ach.unlock_time ? (
                                  <div className="text-[9px] font-mono text-amber-300/80 mt-0.5">
                                    {new Date(ach.unlock_time * 1000).toLocaleDateString()}
                                    {ach.source ? ` · ${ach.source}` : ''}
                                  </div>
                                ) : null}
                              </div>
                            </div>
                          ))}
                        </div>
                      </div>
                    ) : null}
                  </div>
                )}

                {/* Personal Footprints & Experiences (Core V0.5 Highlight) */}
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h4 className="text-xs font-semibold text-neutral-200 uppercase tracking-wider flex items-center gap-1.5">
                      <Compass className="w-3.5 h-3.5 text-emerald-400" />
                      <span>个人经历与足迹 ({summary.experiences.length})</span>
                    </h4>
                    <button
                      onClick={() => {
                        setExpDefaultType('completed');
                        setShowExpModal(true);
                      }}
                      className="text-xs px-2.5 py-1 rounded-lg bg-emerald-500/10 hover:bg-emerald-500/20 text-emerald-400 border border-emerald-500/30 font-medium flex items-center gap-1 transition-colors"
                    >
                      <Plus className="w-3 h-3" />
                      <span>记录新足迹</span>
                    </button>
                  </div>

                  {summary.experiences.length === 0 ? (
                    <div className="p-6 text-center rounded-xl bg-neutral-950 border border-neutral-850 space-y-1.5">
                      <p className="text-xs text-neutral-400">暂无此作品的个人足迹记录</p>
                      <p className="text-[11px] text-neutral-500">
                        记录通关日期、多周目重温、游玩平台或专属回忆，永不因文件搬移而丢失。
                      </p>
                    </div>
                  ) : (
                    <div className="space-y-2">
                      {summary.experiences.map((exp) => {
                        const isUnknown = exp.occurred_precision === 'unknown';
                        const ctx = (exp.context_json || {}) as any;
                        return (
                          <div
                            key={exp.id}
                            className="p-3.5 rounded-xl bg-neutral-950 border border-neutral-850 flex items-start justify-between gap-3 text-xs"
                          >
                            <div className="space-y-1 flex-1">
                              <div className="flex items-center gap-2 flex-wrap">
                                <span className="px-2 py-0.5 rounded text-[10px] bg-emerald-500/10 text-emerald-400 font-semibold border border-emerald-500/20">
                                  {exp.event_type === 'completed'
                                    ? '通关达成'
                                    : exp.event_type === 'replayed'
                                    ? '多周目'
                                    : exp.event_type === 'started'
                                    ? '入坑'
                                    : exp.event_type}
                                </span>
                                <span className="font-bold text-neutral-200">
                                  {exp.title || '个人足迹'}
                                </span>
                                {isUnknown ? (
                                  <span className="text-[10px] px-1.5 py-0.5 rounded bg-neutral-800 text-neutral-400 font-mono">
                                    发生时间未知
                                  </span>
                                ) : (
                                  <span className="text-[11px] text-neutral-400 font-mono">
                                    {exp.occurred_value}
                                  </span>
                                )}
                                {ctx.platform && (
                                  <span className="text-[10px] px-1.5 py-0.5 rounded bg-neutral-900 border border-neutral-800 text-sky-400 font-mono">
                                    {ctx.platform}
                                  </span>
                                )}
                              </div>
                              {exp.note && (
                                <p className="text-neutral-400 text-xs leading-relaxed mt-1 pl-1 border-l-2 border-neutral-800">
                                  {exp.note}
                                </p>
                              )}
                            </div>

                            <button
                              onClick={() => handleArchiveExperience(exp.id)}
                              className="text-neutral-500 hover:text-neutral-300 p-1 rounded hover:bg-neutral-900"
                              title="归档此足迹"
                            >
                              <Archive className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>

                {/* Primary Reference & External Links */}
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h4 className="text-xs font-semibold text-neutral-200 uppercase tracking-wider flex items-center gap-1.5">
                      <ExternalLink className="w-3.5 h-3.5 text-sky-400" />
                      <span>外部权威参考 ({summary.external_references.length})</span>
                    </h4>
                    <button
                      onClick={() => setShowAddRefModal(true)}
                      className="text-xs px-2.5 py-1 rounded-lg bg-sky-500/10 hover:bg-sky-500/20 text-sky-400 border border-sky-500/30 font-medium flex items-center gap-1 transition-colors"
                    >
                      <Plus className="w-3 h-3" />
                      <span>添加外链</span>
                    </button>
                  </div>

                  {summary.external_references.length === 0 ? (
                    <div className="p-4 rounded-xl bg-neutral-950 border border-neutral-850 text-xs text-neutral-500">
                      暂未关联 Steam、Bangumi、VNDB 或官方外链。
                    </div>
                  ) : (
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      {summary.external_references.map((ref) => (
                        <div
                          key={ref.id}
                          onClick={() => invoke('open_external_url', { url: ref.url })}
                          className="p-3 rounded-xl bg-neutral-950 border border-neutral-850 hover:border-neutral-700 transition-all flex items-center justify-between cursor-pointer group"
                        >
                          <div className="min-w-0 pr-2">
                            <div className="flex items-center gap-1.5 mb-0.5">
                              <span className="text-[10px] font-mono uppercase px-1.5 py-0.2 rounded bg-neutral-900 text-sky-400 border border-neutral-800">
                                {ref.provider}
                              </span>
                              <span className="text-xs font-semibold text-neutral-200 truncate">
                                {ref.title}
                              </span>
                            </div>
                            <p className="text-[11px] text-neutral-500 font-mono truncate">
                              {ref.url}
                            </p>
                          </div>
                          <ExternalLink className="w-3.5 h-3.5 text-neutral-500 group-hover:text-sky-400 shrink-0 transition-colors" />
                        </div>
                      ))}
                    </div>
                  )}
                </div>

                {/* Linked Assets & Directory Attachments */}
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h4 className="text-xs font-semibold text-neutral-200 uppercase tracking-wider flex items-center gap-1.5">
                      <HardDrive className="w-3.5 h-3.5 text-amber-400" />
                      <span>存储目录与关联资产 ({summary.linked_assets.length})</span>
                    </h4>
                    <button
                      onClick={() => setShowLinkAssetModal(true)}
                      className="text-xs px-2.5 py-1 rounded-lg bg-neutral-800 hover:bg-neutral-750 text-neutral-300 border border-neutral-700 font-medium flex items-center gap-1 transition-colors"
                    >
                      <Plus className="w-3 h-3" />
                      <span>关联新资产</span>
                    </button>
                  </div>

                  {summary.linked_assets.length === 0 ? (
                    <div className="p-4 rounded-xl bg-neutral-950 border border-neutral-850 text-xs text-neutral-500">
                      暂无关联文件或媒体。可在下方选择已有资产进行绑定。
                    </div>
                  ) : (
                    <div className="space-y-2">
                      {summary.linked_assets.map((asset) => (
                        <div
                          key={asset.id}
                          className="p-3 rounded-xl bg-neutral-950 border border-neutral-850 flex items-center justify-between gap-3 text-xs"
                        >
                            <div className="flex items-center gap-2.5 min-w-0 flex-1">
                              <span className="p-1.5 rounded-lg bg-neutral-900 text-neutral-400 border border-neutral-800 shrink-0">
                                <Folder className="w-4 h-4 text-amber-400" />
                              </span>
                              <div className="min-w-0">
                                <span className="font-mono text-neutral-300 truncate block">
                                  {asset.path || asset.id}
                                </span>
                                <span className="text-[10px] text-neutral-500 font-mono">
                                  类型: {asset.kind} · 状态: {asset.status}
                                </span>
                              </div>
                            </div>

                            <div className="flex items-center gap-1.5 shrink-0">
                              <button
                                onClick={() => handleRelocateDirectory(asset.id)}
                                className="px-2 py-1 rounded bg-neutral-900 hover:bg-neutral-800 text-neutral-300 text-[11px] border border-neutral-800 transition-colors"
                                title="重定位物理路径"
                              >
                                重定位
                              </button>
                              <button
                                onClick={() => handleUnlinkAsset(asset.id)}
                                className="p-1 rounded text-neutral-500 hover:text-red-400 transition-colors"
                                title="解除关联"
                              >
                                <X className="w-3.5 h-3.5" />
                              </button>
                            </div>
                          </div>
                        ))}
                      </div>
                  )}
                </div>
              </>
            ) : null}
          </div>
        </div>
      </div>

      {/* Experience Footprint Modal */}
      <ExperienceModal
        isOpen={showExpModal}
        onClose={() => {
          setShowExpModal(false);
          setExpDefaultPlatform('');
          setExpDefaultNote('');
        }}
        workId={workId}
        workTitle={work?.title || ''}
        defaultEventType={expDefaultType}
        defaultPlatform={expDefaultPlatform}
        defaultNote={expDefaultNote}
        onSuccess={async () => {
          await loadSummary();
          if (onRefreshAll) await onRefreshAll();
        }}
      />

      {/* Add Reference Modal */}
      {showAddRefModal && (
        <div className="fixed inset-0 z-[60] bg-black/80 backdrop-blur-sm flex items-center justify-center p-4 animate-in fade-in">
          <div className="bg-neutral-900 border border-neutral-800 rounded-2xl w-full max-w-md overflow-hidden shadow-2xl p-5 space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-white flex items-center gap-2">
                <ExternalLink className="w-4 h-4 text-sky-400" />
                <span>添加外部权威参考链接</span>
              </h3>
              <button
                onClick={() => setShowAddRefModal(false)}
                className="text-neutral-500 hover:text-neutral-300"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <form onSubmit={handleAddRef} className="space-y-3.5">
              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1">
                  平台 / 提供方
                </label>
                <select
                  value={refProvider}
                  onChange={(e) => setRefProvider(e.target.value)}
                  className="w-full px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 focus:outline-none focus:border-sky-500"
                >
                  <option value="steam">Steam</option>
                  <option value="bangumi">Bangumi (番组计划)</option>
                  <option value="vndb">VNDB</option>
                  <option value="douban">豆瓣 (Douban)</option>
                  <option value="epic">Epic Games</option>
                  <option value="gog">GOG</option>
                  <option value="official">官方网站 (Official)</option>
                  <option value="other">其他</option>
                </select>
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1">
                  标题 (可选)
                </label>
                <input
                  type="text"
                  placeholder="例如: Steam 商店页 / Bangumi 词条"
                  value={refTitle}
                  onChange={(e) => setRefTitle(e.target.value)}
                  className="w-full px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-sky-500"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-neutral-300 mb-1">
                  链接地址 (URL) <span className="text-sky-400">*</span>
                </label>
                <input
                  type="url"
                  required
                  placeholder="https://..."
                  value={refUrl}
                  onChange={(e) => setRefUrl(e.target.value)}
                  className="w-full px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-100 placeholder-neutral-500 focus:outline-none focus:border-sky-500 font-mono"
                />
              </div>

              <div className="pt-2 flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setShowAddRefModal(false)}
                  className="px-3 py-1.5 rounded-lg bg-neutral-800 text-neutral-300 text-xs"
                >
                  取消
                </button>
                <button
                  type="submit"
                  disabled={addingRef}
                  className="px-4 py-1.5 rounded-lg bg-sky-500 hover:bg-sky-400 text-neutral-950 text-xs font-bold transition-all disabled:opacity-50"
                >
                  {addingRef ? '添加中...' : '确认添加'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Link Asset Modal */}
      {showLinkAssetModal && (
        <div className="fixed inset-0 z-[60] bg-black/80 backdrop-blur-sm flex items-center justify-center p-4 animate-in fade-in">
          <div className="bg-neutral-900 border border-neutral-800 rounded-2xl w-full max-w-lg overflow-hidden shadow-2xl p-5 space-y-4 max-h-[85vh] flex flex-col">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-white flex items-center gap-2">
                <FolderOpen className="w-4 h-4 text-amber-400" />
                <span>关联数字资产至作品</span>
              </h3>
              <button
                onClick={() => setShowLinkAssetModal(false)}
                className="text-neutral-500 hover:text-neutral-300"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <input
              type="text"
              placeholder="搜索资产路径或文件名..."
              value={assetSearchQuery}
              onChange={(e) => setAssetSearchQuery(e.target.value)}
              className="w-full px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-200 placeholder-neutral-500 focus:outline-none font-mono"
            />

            <div className="flex-1 overflow-y-auto space-y-1.5 max-h-64 pr-1">
              {availableAssets
                .filter((a) => {
                  if (!assetSearchQuery.trim()) return true;
                  const q = assetSearchQuery.toLowerCase();
                  return (a.path || '').toLowerCase().includes(q) || a.id.includes(q);
                })
                .slice(0, 50)
                .map((a) => (
                  <div
                    key={a.id}
                    onClick={() => handleLinkAsset(a.id)}
                    className="p-2.5 rounded-lg bg-neutral-950 hover:bg-neutral-850 border border-neutral-850 hover:border-neutral-700 flex items-center justify-between cursor-pointer transition-colors text-xs"
                  >
                    <span className="font-mono text-neutral-300 truncate max-w-sm">
                      {a.path || a.id}
                    </span>
                    <button className="px-2 py-0.5 rounded bg-indigo-600 hover:bg-indigo-500 text-white text-[11px] font-medium">
                      关联
                    </button>
                  </div>
                ))}
            </div>

            <div className="flex justify-end pt-2 border-t border-neutral-800">
              <button
                onClick={() => setShowLinkAssetModal(false)}
                className="px-3 py-1.5 rounded-lg text-neutral-400 hover:text-neutral-200 text-xs"
              >
                关闭
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Online Cover Search Modal */}
      {showOnlineCoverModal && work && (
        <OnlineCoverModal
          workId={work.id}
          workTitle={work.title}
          onClose={() => setShowOnlineCoverModal(false)}
          onCoverApplied={async () => {
            await loadSummary();
            if (onRefreshAll) await onRefreshAll();
          }}
        />
      )}
    </>
  );
};
