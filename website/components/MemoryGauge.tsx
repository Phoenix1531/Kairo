"use client";

// The memory figure for the performance section: one large number and one
// thin bar that fills to it. Deliberately plain — the number is the point,
// and the bar just shows how little of the scale it takes.

import { useEffect, useRef, useState } from "react";
import { motionAllowed } from "./MotionToggle";

/**
 * Counts up to `mb` when it scrolls into view, and fills a bar against a
 * 64 MB reference, so the size reads at a glance.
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
      const duration = 1400;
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
      { threshold: 0.3 },
    );
    io.observe(el);
    return () => {
      io.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [mb]);

  const pct = Math.min(100, (shown / REFERENCE) * 100);

  return (
    <div ref={ref} className="mt-12 max-w-xl" role="img" aria-label={label}>
      <p className="flex items-baseline gap-2">
        <span className="holo font-display text-6xl leading-none font-bold tracking-tight tabular-nums sm:text-7xl">
          {shown.toFixed(1)}
        </span>
        <span className="font-mono text-xl text-muted sm:text-2xl">MB</span>
      </p>

      {/* The bar: a thin track, filled against a 64 MB reference. */}
      <div className="mt-5 h-1.5 w-full overflow-hidden rounded-full bg-line">
        <div
          className="h-full rounded-full shadow-[0_0_18px_-2px_rgba(167,139,250,0.55)]"
          style={{ width: `${pct}%`, background: "var(--holo)", transition: "width 90ms linear" }}
        />
      </div>

      <p className="mt-3 font-mono text-xs text-muted">background RAM, all day</p>
    </div>
  );
}
