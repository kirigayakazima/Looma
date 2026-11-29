import { Entity, GameActivityRecord } from '../types';

export const PRESET_GAME_PLATFORMS = [
  'PC',
  'Switch',
  'Steam',
  'PlayStation',
  'Xbox',
  '掌机/复古',
  '移动端',
] as const;

export const UNCLASSIFIED_PLATFORM = '__unclassified__';

export interface GameActivitySummary {
  totalPlaytimeSeconds: number;
  totalPlaytimeHours: number;
  totalLaunches: number;
  lastPlayedMs: number;
  hasActivity: boolean;
  primarySourceLabel: string | null;
  achievementLabel?: string | null;
}

const PLATFORM_ALIASES: Record<string, string> = {
  switch: 'Switch',
  'nintendo switch': 'Switch',
  ns: 'Switch',
  switch_nx: 'Switch',
  pc: 'PC',
  windows: 'PC',
  win: 'PC',
  steam: 'Steam',
  ps: 'PlayStation',
  ps4: 'PlayStation',
  ps5: 'PlayStation',
  playstation: 'PlayStation',
  psn: 'PlayStation',
  xbox: 'Xbox',
  retro: '掌机/复古',
  gba: '掌机/复古',
  '3ds': '掌机/复古',
  psp: '掌机/复古',
  nds: '掌机/复古',
  复古: '掌机/复古',
  掌机: '掌机/复古',
  '掌机/复古': '掌机/复古',
  mobile: '移动端',
  ios: '移动端',
  android: '移动端',
  手游: '移动端',
  移动端: '移动端',
};

export function normalizePlatform(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  return PLATFORM_ALIASES[trimmed.toLowerCase()] ?? trimmed;
}

export function providerToPlatform(provider: string): string {
  const lower = provider.trim().toLowerCase();
  if (lower === 'switch_nx') return 'Switch';
  if (lower === 'pc_save' || lower === 'pc_local' || lower === 'pc_emu') return 'PC';
  if (lower === 'steam') return 'Steam';
  if (lower === 'psn') return 'PlayStation';
  if (lower === 'xbox') return 'Xbox';
  if (lower === 'retro') return '掌机/复古';
  return normalizePlatform(provider);
}

export function orderPlatforms(platforms: Iterable<string>): string[] {
  const deduped = new Map<string, string>();
  for (const raw of platforms) {
    const norm = normalizePlatform(raw);
    if (!norm) continue;
    const key = norm.toLowerCase();
    if (!deduped.has(key)) {
      deduped.set(key, norm);
    }
  }

  const presetIndex = new Map<string, number>(
    PRESET_GAME_PLATFORMS.map((p, idx) => [p.toLowerCase(), idx])
  );

  return Array.from(deduped.values()).sort((a, b) => {
    const ia = presetIndex.get(a.toLowerCase());
    const ib = presetIndex.get(b.toLowerCase());
    if (ia !== undefined && ib !== undefined) return ia - ib;
    if (ia !== undefined) return -1;
    if (ib !== undefined) return 1;
    return a.localeCompare(b, 'zh-CN');
  });
}

export function getExplicitGamePlatforms(entity: Entity | null | undefined): string[] {
  if (!entity?.properties) return [];
  const props = entity.properties as Record<string, any>;
  const rawList =
    props?.work?.type_metadata?.platform ?? props?.type_metadata?.platform;
  if (!Array.isArray(rawList)) return [];
  const valid = rawList.filter((item): item is string => typeof item === 'string');
  return orderPlatforms(valid);
}

export function hasLocalDrivePath(entity: Entity | null | undefined): boolean {
  const desc = entity?.description || '';
  return /[a-zA-Z]:[/\\]/.test(desc);
}

export function resolveGamePlatforms(
  entity: Entity,
  activities: GameActivityRecord[] = []
): string[] {
  const collected: string[] = [...getExplicitGamePlatforms(entity)];
  for (const act of activities) {
    const p = providerToPlatform(act.provider);
    if (p) collected.push(p);
  }
  if (hasLocalDrivePath(entity)) {
    collected.push('PC');
  }
  return orderPlatforms(collected);
}

export function summarizeGameActivities(
  activities: GameActivityRecord[] = []
): GameActivitySummary {
  if (activities.length === 0) {
    return {
      totalPlaytimeSeconds: 0,
      totalPlaytimeHours: 0,
      totalLaunches: 0,
      lastPlayedMs: 0,
      hasActivity: false,
      primarySourceLabel: null,
      achievementLabel: null,
    };
  }

  let pcMaxSeconds = 0;
  let otherSeconds = 0;
  let totalLaunches = 0;
  let lastPlayedMs = 0;
  let topRecord = activities[0];
  let achievementLabel: string | null = null;

  for (const act of activities) {
    const secs = Number.isFinite(act.playtime_seconds) ? act.playtime_seconds : 0;
    const prov = act.provider.trim().toLowerCase();
    if (prov === 'pc_save' || prov === 'pc_local' || prov === 'pc_emu') {
      if (secs > pcMaxSeconds) pcMaxSeconds = secs;
    } else {
      otherSeconds += secs;
    }

    if (prov === 'pc_emu' && act.source_label?.trim()) {
      achievementLabel = act.source_label.trim();
    }

    if (act.launch_count != null && Number.isFinite(act.launch_count)) {
      totalLaunches += act.launch_count;
    }
    if (act.last_played_at) {
      const ms = Date.parse(act.last_played_at);
      if (Number.isFinite(ms) && ms > lastPlayedMs) {
        lastPlayedMs = ms;
      }
    }
    if (
      secs > (topRecord?.playtime_seconds ?? -1) ||
      (secs === (topRecord?.playtime_seconds ?? 0) && prov === 'pc_save')
    ) {
      topRecord = act;
    }
  }

  const totalPlaytimeSeconds = pcMaxSeconds + otherSeconds;
  const primarySourceLabel =
    topRecord?.source_label?.trim() ||
    (topRecord?.provider ? providerToPlatform(topRecord.provider) : null);

  return {
    totalPlaytimeSeconds,
    totalPlaytimeHours: totalPlaytimeSeconds / 3600,
    totalLaunches,
    lastPlayedMs,
    hasActivity: true,
    primarySourceLabel,
    achievementLabel,
  };
}

export function formatPlaytimeCompact(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '0 h';
  if (seconds >= 3600) {
    return `${(seconds / 3600).toFixed(1)} h`;
  }
  if (seconds >= 60) {
    return `${Math.round(seconds / 60)} min`;
  }
  return '< 1 min';
}

export function getPlatformBadgeClass(platform: string, active = false): string {
  const key = normalizePlatform(platform).toLowerCase();
  if (active) {
    switch (key) {
      case 'switch':
        return 'bg-red-500/20 text-red-300 border-red-500/40';
      case 'pc':
        return 'bg-emerald-500/20 text-emerald-300 border-emerald-500/40';
      case 'steam':
        return 'bg-sky-500/20 text-sky-300 border-sky-500/40';
      case 'playstation':
        return 'bg-indigo-500/20 text-indigo-300 border-indigo-500/40';
      case 'xbox':
        return 'bg-green-500/20 text-green-300 border-green-500/40';
      case '掌机/复古':
        return 'bg-amber-500/20 text-amber-300 border-amber-500/40';
      case '移动端':
        return 'bg-violet-500/20 text-violet-300 border-violet-500/40';
      default:
        return 'bg-cyan-500/20 text-cyan-300 border-cyan-500/40';
    }
  }

  switch (key) {
    case 'switch':
      return 'bg-red-500/10 text-red-300 border-red-500/25';
    case 'pc':
      return 'bg-emerald-500/10 text-emerald-300 border-emerald-500/25';
    case 'steam':
      return 'bg-sky-500/10 text-sky-300 border-sky-500/25';
    case 'playstation':
      return 'bg-indigo-500/10 text-indigo-300 border-indigo-500/25';
    case 'xbox':
      return 'bg-green-500/10 text-green-300 border-green-500/25';
    case '掌机/复古':
      return 'bg-amber-500/10 text-amber-300 border-amber-500/25';
    case '移动端':
      return 'bg-violet-500/10 text-violet-300 border-violet-500/25';
    default:
      return 'bg-cyan-500/10 text-cyan-300 border-cyan-500/25';
  }
}
