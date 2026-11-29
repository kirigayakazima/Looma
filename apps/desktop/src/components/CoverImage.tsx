import React, { useState, useEffect, useRef } from 'react';
import { Gamepad2, BookOpen, Tv, Clapperboard, Music } from 'lucide-react';
import { safeInvoke } from '../ipc';

const thumbCache = new Map<string, string>();

interface CoverImageProps {
  assetId?: string | null;
  title?: string;
  workType?: string;
  className?: string;
  aspectRatio?: '2:3' | '1:1';
}

export const CoverImage: React.FC<CoverImageProps> = ({
  assetId,
  title = '',
  workType,
  className = '',
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [shouldLoad, setShouldLoad] = useState<boolean>(
    () => Boolean(assetId && thumbCache.has(assetId))
  );
  const [thumbUrl, setThumbUrl] = useState<string | null>(
    () => (assetId ? thumbCache.get(assetId) ?? null : null)
  );

  useEffect(() => {
    if (!assetId) {
      setShouldLoad(false);
      setThumbUrl(null);
      return;
    }
    const cached = thumbCache.get(assetId);
    if (cached) {
      setThumbUrl(cached);
      setShouldLoad(true);
      return;
    }
    setThumbUrl(null);
    if (typeof IntersectionObserver === 'undefined') {
      setShouldLoad(true);
      return;
    }
    const el = containerRef.current;
    if (!el) {
      setShouldLoad(true);
      return;
    }
    let cancelled = false;
    const observer = new IntersectionObserver(
      (entries) => {
        if (!cancelled && entries.some((e) => e.isIntersecting)) {
          setShouldLoad(true);
          observer.disconnect();
        }
      },
      { rootMargin: '300px' }
    );
    observer.observe(el);
    return () => {
      cancelled = true;
      observer.disconnect();
    };
  }, [assetId]);

  useEffect(() => {
    let active = true;
    if (!assetId || !shouldLoad) {
      return;
    }
    const cached = thumbCache.get(assetId);
    if (cached) {
      setThumbUrl(cached);
      return;
    }
    safeInvoke<{ data_url: string } | null>(
      'get_asset_thumbnail',
      {
        assetId,
        maxDimension: 450,
      },
      true
    )
      .then((res) => {
        if (res?.data_url) {
          if (thumbCache.size > 1000) {
            const oldestKey = thumbCache.keys().next().value;
            if (oldestKey) thumbCache.delete(oldestKey);
          }
          thumbCache.set(assetId, res.data_url);
          if (active) setThumbUrl(res.data_url);
        }
      })
      .catch(() => {
        if (active) setThumbUrl(null);
      });
    return () => {
      active = false;
    };
  }, [assetId, shouldLoad]);

  if (thumbUrl) {
    return (
      <div
        ref={containerRef}
        className={`relative overflow-hidden bg-neutral-950 flex items-center justify-center select-none ${className}`}
      >
        {/* Ambient blurred backdrop for adaptive framing (e.g. 1:1 square icon in 2:3 card) */}
        <img
          src={thumbUrl}
          alt=""
          className="absolute inset-0 w-full h-full object-cover blur-md opacity-35 scale-110 pointer-events-none"
        />
        {/* Main sharp image */}
        <img
          src={thumbUrl}
          alt={title}
          className="relative max-h-full max-w-full object-contain shadow-md rounded"
          loading="lazy"
        />
      </div>
    );
  }

  const renderFallbackIcon = () => {
    switch (workType) {
      case 'manga':
      case 'book':
      case 'novel':
        return <BookOpen className="w-8 h-8 mb-1.5 opacity-35 text-amber-400" />;
      case 'anime':
        return <Tv className="w-8 h-8 mb-1.5 opacity-35 text-purple-400" />;
      case 'movie':
      case 'tv_series':
        return <Clapperboard className="w-8 h-8 mb-1.5 opacity-35 text-rose-400" />;
      case 'music':
      case 'album':
        return <Music className="w-8 h-8 mb-1.5 opacity-35 text-sky-400" />;
      default:
        return <Gamepad2 className="w-9 h-9 mb-1.5 opacity-30 text-emerald-400" />;
    }
  };

  // Fallback card when no cover image is linked
  return (
    <div
      ref={containerRef}
      className={`flex flex-col items-center justify-center bg-gradient-to-br from-neutral-900 to-neutral-950 border border-neutral-800 text-neutral-500 p-3 select-none ${className}`}
    >
      {renderFallbackIcon()}
      <span className="text-[11px] font-medium text-center line-clamp-2 text-neutral-400 px-1">
        {title}
      </span>
    </div>
  );
};
