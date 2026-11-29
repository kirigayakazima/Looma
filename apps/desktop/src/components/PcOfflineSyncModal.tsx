import React, { useState, useEffect, useMemo, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Monitor,
  X,
  Trophy,
  RefreshCw,
  CheckCircle2,
  Sparkles,
  Plus,
  Bell,
  BellOff,
  AlertTriangle,
  HardDrive,
} from 'lucide-react';
import {
  Entity,
  PcOfflineGameCandidate,
  PcOfflineSyncItemDecision,
  PcOfflineSyncOutcome,
  PcOfflineSyncPreview,
  SwitchImportAction,
} from '../types';
import { formatPlaytimeCompact } from '../utils/gamePlatforms';

interface PcOfflineSyncModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSuccess?: () => Promise<void> | void;
}

export const PcOfflineSyncModal: React.FC<PcOfflineSyncModalProps> = ({
  isOpen,
  onClose,
  onSuccess,
}) => {
  const [preview, setPreview] = useState<PcOfflineSyncPreview | null>(null);
  const [vaultGames, setVaultGames] = useState<Entity[]>([]);
  const [decisions, setDecisions] = useState<Record<string, SwitchImportAction>>({});
  const [watcherEnabled, setWatcherEnabled] = useState(true);
  const [loading, setLoading] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [testingToast, setTestingToast] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<PcOfflineSyncOutcome | null>(null);

  const initializeDecisions = useCallback((candidates: PcOfflineGameCandidate[]) => {
    const init: Record<string, SwitchImportAction> = {};
    for (const c of candidates) {
      if (
        (c.match_status === 'ExactMapped' || c.match_status === 'SuggestedMatch') &&
        c.matched_work_id
      ) {
        init[c.appid] = { type: 'LinkExistingWork', work_id: c.matched_work_id };
      } else {
        init[c.appid] = { type: 'CreateNewWork', title: c.title };
      }
    }
    setDecisions(init);
  }, []);

  const runScan = useCallback(async () => {
    setLoading(true);
    setErrorMsg(null);
    setOutcome(null);
    try {
      const [prev, works, wStatus] = await Promise.all([
        invoke<PcOfflineSyncPreview>('preview_pc_offline_sync', { fetchOnlineMeta: true }),
        invoke<Entity[]>('list_works', { workType: 'game', status: null }),
        invoke<boolean>('get_achievement_watcher_status'),
      ]);
      setVaultGames(works || []);
      setPreview(prev);
      setWatcherEnabled(!!wStatus);
      initializeDecisions(prev.candidates || []);
    } catch (err: any) {
      setErrorMsg(typeof err === 'string' ? err : err?.message || '扫描本机离线存档与成就失败');
    } finally {
      setLoading(false);
    }
  }, [initializeDecisions]);

  useEffect(() => {
    if (isOpen) {
      runScan();
    } else {
      setPreview(null);
      setDecisions({});
      setErrorMsg(null);
      setOutcome(null);
    }
  }, [isOpen, runScan]);

  const decisionCounts = useMemo(() => {
    let toCreate = 0;
    let toLink = 0;
    let toSkip = 0;
    for (const val of Object.values(decisions)) {
      if (val.type === 'CreateNewWork') toCreate++;
      else if (val.type === 'LinkExistingWork') toLink++;
      else if (val.type === 'Skip') toSkip++;
    }
    return { toCreate, toLink, toSkip };
  }, [decisions]);

  if (!isOpen) return null;

  const handleSetAction = (appid: string, action: SwitchImportAction) => {
    setDecisions((prev) => ({ ...prev, [appid]: action }));
  };

  const handleToggleWatcher = async () => {
    try {
      const next = await invoke<boolean>('set_achievement_watcher_enabled', {
        enabled: !watcherEnabled,
      });
      setWatcherEnabled(next);
    } catch (err: any) {
      setErrorMsg(typeof err === 'string' ? err : '切换成就监听状态失败');
    }
  };

  const handleTestToast = async () => {
    setTestingToast(true);
    setErrorMsg(null);
    try {
      await invoke('test_achievement_toast');
    } catch (err: any) {
      setErrorMsg(typeof err === 'string' ? err : '触发测试弹窗失败');
    } finally {
      setTimeout(() => setTestingToast(false), 600);
    }
  };

  const handleSubmit = async () => {
    if (!preview) return;
    setSubmitting(true);
    setErrorMsg(null);
    try {
      const items: PcOfflineSyncItemDecision[] = preview.candidates.map((c) => ({
        appid: c.appid,
        title: c.title,
        playtime_seconds: c.playtime_seconds,
        save_path: c.save_path ?? null,
        save_summary: c.save_summary ?? null,
        unlocked_achievements: c.unlocked_achievements,
        total_achievements: c.total_achievements ?? null,
        last_played_at: c.last_played_at ?? null,
        sources: c.sources,
        action: decisions[c.appid] || { type: 'Skip' },
      }));

      const res = await invoke<PcOfflineSyncOutcome>('commit_pc_offline_sync', { items });
      setOutcome(res);
      if (onSuccess) await onSuccess();
    } catch (err: any) {
      setErrorMsg(typeof err === 'string' ? err : err?.message || '同步提交失败');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center p-4 animate-in fade-in">
      <div className="bg-neutral-900 border border-neutral-800 rounded-2xl w-full max-w-4xl max-h-[90vh] shadow-2xl flex flex-col overflow-hidden text-neutral-100">
        {/* Header */}
        <div className="px-6 py-4 border-b border-neutral-800/80 bg-neutral-950/60 flex items-center justify-between shrink-0 gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shrink-0">
              <Monitor className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2 flex-wrap">
                <h3 className="text-sm font-bold text-white">同步 PC 离线存档与成就</h3>
                <span className="text-[10px] px-2 py-0.5 rounded-full bg-emerald-500/10 text-emerald-400 font-mono border border-emerald-500/20">
                  CODEX / RUNE / GSE / OnlineFix / 本地存档
                </span>
              </div>
              <p className="text-xs text-neutral-400 mt-0.5 truncate">
                只读解析本地学习版成就文件与已支持的游戏存档（如艾尔登法环 ER0000.sl2），自动关联中文成就信息
              </p>
            </div>
          </div>

          <button
            onClick={onClose}
            className="p-1 rounded-lg text-neutral-400 hover:text-neutral-200 hover:bg-neutral-800 transition-colors shrink-0"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Toolbar: Live Achievement Watcher & Test Toast */}
        <div className="px-6 py-3 border-b border-neutral-800/60 bg-neutral-950/40 flex flex-wrap items-center justify-between gap-3 text-xs shrink-0">
          <div className="flex items-center gap-2 flex-wrap">
            <button
              type="button"
              onClick={handleToggleWatcher}
              className={`px-3 py-1.5 rounded-lg border text-xs font-medium flex items-center gap-1.5 transition-colors cursor-pointer ${
                watcherEnabled
                  ? 'bg-amber-500/15 text-amber-300 border-amber-500/35'
                  : 'bg-neutral-900 text-neutral-400 border-neutral-800 hover:text-neutral-200'
              }`}
            >
              {watcherEnabled ? <Bell className="w-3.5 h-3.5 text-amber-400" /> : <BellOff className="w-3.5 h-3.5" />}
              <span>离线成就实时弹窗监听: {watcherEnabled ? '已开启' : '已暂停'}</span>
            </button>

            <button
              type="button"
              onClick={handleTestToast}
              disabled={testingToast}
              className="px-3 py-1.5 rounded-lg bg-neutral-900 hover:bg-neutral-800 text-amber-300 border border-amber-500/30 text-xs font-medium flex items-center gap-1.5 transition-colors cursor-pointer disabled:opacity-50"
              title="立即在屏幕右下角弹出 Steam 风格成就解锁通知预览"
            >
              <Trophy className="w-3.5 h-3.5 text-amber-400" />
              <span>{testingToast ? '正在弹出...' : '测试成就弹窗'}</span>
            </button>
          </div>

          <button
            type="button"
            onClick={runScan}
            disabled={loading}
            className="px-3 py-1.5 rounded-lg bg-neutral-800 hover:bg-neutral-700 text-neutral-200 text-xs font-medium flex items-center gap-1.5 transition-colors cursor-pointer disabled:opacity-50"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
            <span>{loading ? '扫描解析中...' : '重新扫描本机'}</span>
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-6 space-y-4">
          {outcome && (
            <div className="p-4 rounded-xl bg-emerald-500/10 border border-emerald-500/30 flex items-start gap-3 text-xs text-emerald-300">
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
              <div>
                <h5 className="font-bold text-emerald-200">PC 离线档案同步完成！</h5>
                <p className="mt-0.5">
                  写入/更新 <strong>{outcome.synced_records}</strong> 条记录，关联已有作品{' '}
                  <strong>{outcome.updated_works}</strong> 款，新建 <strong>{outcome.created_works}</strong> 款，跳过{' '}
                  <strong>{outcome.skipped}</strong> 款。
                </p>
              </div>
            </div>
          )}

          {errorMsg && (
            <div className="p-3.5 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-300 text-xs flex items-start gap-2">
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
              <span>{errorMsg}</span>
            </div>
          )}

          {loading && !preview ? (
            <div className="py-16 text-center text-xs text-neutral-400 flex flex-col items-center gap-2">
              <RefreshCw className="w-6 h-6 animate-spin text-emerald-400" />
              <span>正在扫描 CODEX / RUNE / GSE / OnlineFix 目录与本地游戏存档并匹配 Steam 中文成就名称...</span>
            </div>
          ) : !preview || preview.candidates.length === 0 ? (
            <div className="py-16 text-center text-xs text-neutral-500 space-y-2">
              <HardDrive className="w-10 h-10 text-neutral-700 mx-auto" />
              <div className="text-sm text-neutral-300 font-medium">未检测到有游玩记录的离线单机存档或成就</div>
              <p className="max-w-md mx-auto">
                你也可以在具体游戏的详情抽屉中手动绑定 <code className="font-mono">.exe</code> 启动程序与存档路径，支持任意离线单机自动计时。
              </p>
            </div>
          ) : (
            <div className="space-y-3">
              {preview.candidates.map((c) => {
                const curAction = decisions[c.appid] || { type: 'Skip' };
                return (
                  <div
                    key={c.appid}
                    className="p-4 rounded-xl bg-neutral-950/70 border border-neutral-800 hover:border-neutral-700 transition-colors flex flex-col gap-3"
                  >
                    <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                      <div className="space-y-1 min-w-0">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="font-bold text-sm text-white">{c.title}</span>
                          <span className="text-[10px] font-mono px-2 py-0.5 rounded bg-neutral-900 border border-neutral-800 text-neutral-400">
                            AppID: {c.appid}
                          </span>
                          {c.sources.map((src) => (
                            <span
                              key={src}
                              className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-300 border border-emerald-500/20"
                            >
                              {src}
                            </span>
                          ))}
                        </div>

                        <div className="flex items-center gap-3 flex-wrap text-xs text-neutral-400">
                          {c.playtime_seconds > 0 && (
                            <span className="font-mono text-emerald-400 font-semibold">
                              存档时长: {formatPlaytimeCompact(c.playtime_seconds)}
                            </span>
                          )}
                          {c.save_summary && (
                            <span className="text-sky-300 font-mono text-[11px]">
                              角色进度: {c.save_summary}
                            </span>
                          )}
                          {c.unlocked_achievements > 0 && (
                            <span className="text-amber-300 font-mono text-[11px] flex items-center gap-1">
                              <Trophy className="w-3 h-3 text-amber-400" />
                              <span>
                                成就: {c.unlocked_achievements}
                                {c.total_achievements ? ` / ${c.total_achievements}` : ''}
                              </span>
                            </span>
                          )}
                        </div>
                      </div>

                      <div className="flex items-center gap-2 flex-wrap shrink-0">
                        {c.match_status === 'ExactMapped' && (
                          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] bg-emerald-500/10 text-emerald-400 border border-emerald-500/20 font-medium">
                            <CheckCircle2 className="w-3 h-3" />
                            <span>已绑定: {c.matched_work_title}</span>
                          </span>
                        )}
                        {c.match_status === 'SuggestedMatch' && (
                          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] bg-sky-500/10 text-sky-400 border border-sky-500/20 font-medium">
                            <Sparkles className="w-3 h-3" />
                            <span>建议关联: {c.matched_work_title}</span>
                          </span>
                        )}
                        {c.match_status === 'NewGame' && (
                          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] bg-purple-500/10 text-purple-400 border border-purple-500/20 font-medium">
                            <Plus className="w-3 h-3" />
                            <span>新建档案</span>
                          </span>
                        )}

                        <select
                          value={curAction.type}
                          onChange={(e) => {
                            const val = e.target.value;
                            if (val === 'LinkExistingWork') {
                              handleSetAction(c.appid, {
                                type: 'LinkExistingWork',
                                work_id: c.matched_work_id || (vaultGames[0]?.id ?? ''),
                              });
                            } else if (val === 'CreateNewWork') {
                              handleSetAction(c.appid, { type: 'CreateNewWork', title: c.title });
                            } else {
                              handleSetAction(c.appid, { type: 'Skip' });
                            }
                          }}
                          className="px-2 py-1 bg-neutral-900 border border-neutral-800 rounded text-xs text-neutral-200 focus:outline-none focus:border-emerald-500"
                        >
                          <option value="CreateNewWork">新建作品</option>
                          <option value="LinkExistingWork">关联已有</option>
                          <option value="Skip">跳过</option>
                        </select>

                        {curAction.type === 'LinkExistingWork' && (
                          <select
                            value={curAction.work_id}
                            onChange={(e) =>
                              handleSetAction(c.appid, {
                                type: 'LinkExistingWork',
                                work_id: e.target.value,
                              })
                            }
                            className="px-2 py-1 bg-neutral-900 border border-neutral-800 rounded text-xs text-neutral-200 max-w-[160px] truncate focus:outline-none"
                          >
                            {vaultGames.map((w) => (
                              <option key={w.id} value={w.id}>
                                {w.title}
                              </option>
                            ))}
                          </select>
                        )}
                      </div>
                    </div>

                    {/* Recent Unlocked Achievements Preview */}
                    {c.recent_achievements.length > 0 && (
                      <div className="flex flex-wrap gap-1.5 pt-2 border-t border-neutral-800/60">
                        {c.recent_achievements.map((ach) => (
                          <span
                            key={ach.api_name}
                            className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-neutral-900 border border-amber-500/20 text-[11px] text-neutral-200"
                            title={ach.description || ach.api_name}
                          >
                            {ach.icon_url ? (
                              <img src={ach.icon_url} alt="" className="w-3.5 h-3.5 rounded-sm object-cover" />
                            ) : (
                              <Trophy className="w-3 h-3 text-amber-400" />
                            )}
                            <span>{ach.name}</span>
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="px-6 py-4 border-t border-neutral-800 bg-neutral-950/80 flex items-center justify-between shrink-0 text-xs">
          <div className="text-neutral-400">
            {preview && preview.candidates.length > 0 && (
              <span>
                本次将处理: <strong className="text-sky-400">{decisionCounts.toLink}</strong> 款关联，
                <strong className="text-purple-400">{decisionCounts.toCreate}</strong> 款新建，
                <strong className="text-neutral-500">{decisionCounts.toSkip}</strong> 款跳过
              </span>
            )}
          </div>

          <div className="flex items-center gap-2.5">
            <button
              onClick={onClose}
              className="px-4 py-2 rounded-xl bg-neutral-800 hover:bg-neutral-700 text-neutral-300 font-medium transition-all"
            >
              {outcome ? '完成' : '取消'}
            </button>

            {preview && preview.candidates.length > 0 && !outcome && (
              <button
                onClick={handleSubmit}
                disabled={submitting || (decisionCounts.toCreate === 0 && decisionCounts.toLink === 0)}
                className="px-5 py-2 rounded-xl bg-emerald-500 hover:bg-emerald-400 text-neutral-950 font-bold transition-all shadow-lg shadow-emerald-500/20 flex items-center gap-2 disabled:opacity-50 cursor-pointer"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${submitting ? 'animate-spin' : ''}`} />
                <span>{submitting ? '正在写入...' : '确认同步入库'}</span>
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
