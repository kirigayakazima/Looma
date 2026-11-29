import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Trophy } from 'lucide-react';
import { AchievementToastPayload } from '../types';

function playUnlockChime() {
  try {
    const AudioCtx =
      window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const now = ctx.currentTime;

    const notes = [
      { freq: 523.25, start: 0, dur: 0.16, peak: 0.08 }, // C5
      { freq: 783.99, start: 0.09, dur: 0.36, peak: 0.1 }, // G5
    ];

    for (const n of notes) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = 'triangle';
      osc.frequency.setValueAtTime(n.freq, now + n.start);
      gain.gain.setValueAtTime(0.0001, now + n.start);
      gain.gain.exponentialRampToValueAtTime(n.peak, now + n.start + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + n.start + n.dur);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + n.start);
      osc.stop(now + n.start + n.dur + 0.02);
    }

    setTimeout(() => {
      ctx.close().catch(() => {});
    }, 900);
  } catch {
    // Ignore audio context restrictions
  }
}

export const AchievementToastOverlay: React.FC = () => {
  const [payload, setPayload] = useState<AchievementToastPayload | null>(null);
  const [imgFailed, setImgFailed] = useState(false);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    document.documentElement.classList.add('toast-overlay-root');
    document.body.classList.add('toast-overlay-body');

    let activeTimer: ReturnType<typeof setTimeout> | null = null;
    let lastShown = { key: '', at: 0 };

    const triggerDisplay = (next: AchievementToastPayload) => {
      const key = `${next.appid}:${next.api_name}:${next.unlocked_count}:${next.title}`;
      const now = Date.now();
      if (lastShown.key === key && now - lastShown.at < 1500) {
        return;
      }
      lastShown = { key, at: now };

      setImgFailed(false);
      setPayload(next);
      setVisible(true);
      playUnlockChime();
      if (activeTimer) clearTimeout(activeTimer);
      activeTimer = setTimeout(() => {
        setVisible(false);
      }, 5600);
    };

    invoke<AchievementToastPayload | null>('get_pending_achievement_toast')
      .then((initial) => {
        if (initial) {
          triggerDisplay(initial);
        }
      })
      .catch(() => {});

    const unlistenPromise = listen<AchievementToastPayload>('show-achievement-toast', (event) => {
      if (event.payload) {
        triggerDisplay(event.payload);
      }
    });

    return () => {
      if (activeTimer) clearTimeout(activeTimer);
      unlistenPromise.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);

  if (!payload) return null;

  return (
    <div className="w-screen h-screen p-1.5 bg-transparent flex items-center justify-center pointer-events-none select-none overflow-hidden">
      <div
        className={`w-[380px] h-[98px] rounded-xl border border-amber-400/45 shadow-2xl shadow-black/70 overflow-hidden flex items-center gap-3.5 px-3.5 transition-all duration-300 ${
          visible ? 'opacity-100 translate-y-0 scale-100' : 'opacity-0 translate-y-2 scale-95'
        }`}
        style={{
          background:
            'linear-gradient(135deg, rgba(20, 24, 34, 0.96) 0%, rgba(13, 17, 25, 0.97) 68%, rgba(39, 31, 16, 0.96) 100%)',
        }}
      >
        {/* Golden Trophy / Steam Icon Frame */}
        <div className="w-16 h-16 rounded-lg shrink-0 border border-amber-400/40 bg-[#0b0e14] flex items-center justify-center overflow-hidden shadow-inner">
          {payload.icon_url && !imgFailed ? (
            <img
              src={payload.icon_url}
              alt={payload.title}
              onError={() => setImgFailed(true)}
              className="w-full h-full object-cover"
            />
          ) : (
            <Trophy className="w-8 h-8 text-amber-400" />
          )}
        </div>

        {/* Text Details */}
        <div className="flex-1 min-w-0">
          <div className="flex items-center justify-between gap-2 mb-0.5">
            <span className="text-[10px] font-bold uppercase tracking-wider text-amber-300 flex items-center gap-1 truncate">
              <Trophy className="w-3 h-3 text-amber-400 shrink-0" />
              <span className="truncate">成就已解锁 · {payload.game_name}</span>
            </span>
            <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-amber-400/15 text-amber-200 border border-amber-400/25 shrink-0">
              {payload.unlocked_count}
              {payload.total_count ? `/${payload.total_count}` : ''}
            </span>
          </div>

          <div className="text-sm font-bold text-white truncate leading-snug">
            {payload.title}
          </div>

          <div className="text-[11px] text-slate-300 line-clamp-1 mt-0.5">
            {payload.description || payload.source}
          </div>
        </div>
      </div>
    </div>
  );
};
