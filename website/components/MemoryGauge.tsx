"use client";

// A memory gauge for the performance section: a bar that fills to the
// number, with a live ticker counting up to the same value. It replaces the
// old "10 MB drawn in source code" art, which read as noise.

import { useEffect, useRef, useState } from "react";
import { motionAllowed } from "./MotionToggle";

/**
 * A gauge that fills to `mb` when it scrolls into view. The bar is scaled
 * against a reference of 64 MB, so the fill is honest about how small the
 * footprint really is.
 */
export function MemoryGauge({ mb, label }: { mb: number; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(0);
  const REFERENCE = 64;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (!motionAllowed()) {
      setShown(mb);
      return;
    }
    let frame = 0;
    let started = false;
    const run = () => {
      const start = performance.now();
      const duration = 1500;
      const tick = (now: number) => {
        const p = Math.min(1, (now - start) / duration);
        // Ease out, so it settles rather than stopping dead.
        setShown(mb * (1 - Math.pow(1 - p, 3)));
        if (p < 1) frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    };
    const io = new IntersectionObserver(
      ([e]) => {
        if (e.isIntersecting && !started) {
          started = true;
          io.disconnect();
          run();
        }
      },
      { threshold: 0.35 },
    );
    io.observe(el);
    return () => {
      io.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [mb]);

  const pct = Math.min(100, (shown / REFERENCE) * 100);

  return (
    <div ref={ref} className="mt-12" role="img" aria-label={label}>
      <div className="flex items-end justify-between gap-4">
        <p className="font-display text-6xl leading-none font-bold tracking-tight sm:text-8xl">
          <span className="holo tabular-nums">{shown.toFixed(1)}</span>
          <span className="ml-2 font-mono text-2xl text-muted sm:text-3xl">MB</span>
        </p>
        <p className="pb-2 text-right font-mono text-xs text-muted">
          background RAM
          <br />
          <span className="text-faint">measured on a 2014 dual-core laptop</span>
        </p>
      </div>

      {/* The gauge: a thin track with a filled portion and tick marks. */}
      <div className="mt-6 h-3 w-full overflow-hidden rounded-full bg-line">
        <div
          className="h-full rounded-full transition-[width] duration-100 ease-out"
          style={{ width: `${pct}%`, background: "var(--holo)" }}
        />
      </div>
      <div className="mt-2 flex justify-between font-mono text-[11px] text-faint">
        <span>0</span>
        <span>16</span>
        <span>32</span>
        <span>48</span>
        <span>64 MB</span>
      </div>
    </div>
  );
}
