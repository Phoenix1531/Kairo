"use client";

// Everything that moves. Each piece checks motionAllowed() and shows its
// final state straight away when motion is off.

import { useEffect, useRef, useState } from "react";
import gsap from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { motionAllowed } from "./MotionToggle";
import { Keys } from "./ui";

gsap.registerPlugin(ScrollTrigger);

/** Fades its children up as they scroll into view. */
export function Reveal({ children, className = "", delay = 0 }: { children: React.ReactNode; className?: string; delay?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Content already on screen is never hidden, even for a frame.
    if (!ref.current || !motionAllowed() || ref.current.getBoundingClientRect().top < window.innerHeight) return;
    const ctx = gsap.context(() => {
      gsap.from(ref.current, {
        opacity: 0,
        y: 28,
        duration: 0.8,
        delay,
        ease: "power3.out",
        scrollTrigger: { trigger: ref.current, start: "top 88%", once: true },
      });
    });
    return () => ctx.revert();
  }, [delay]);
  return (
    <div ref={ref} className={className}>
      {children}
    </div>
  );
}

// The originals lead; the essentials follow.
const fired: { keys: string[]; what: string }[] = [
  { keys: ["Super", "Space"], what: "type with your voice" },
  { keys: ["Super", "Shift", "D"], what: "draw over a live screen" },
  { keys: ["Super", "Shift", "T"], what: "copy text out of any image" },
  { keys: ["Super", "V"], what: "everything you copied today" },
  { keys: ["Super", "R"], what: "apps, files, sums, commands" },
];

/** The hero's shortcut ticker: a shortcut "fires", then what it opens types out. */
export function ShortcutTicker() {
  const [i, setI] = useState(0);
  const [typed, setTyped] = useState(fired[0].what);
  useEffect(() => {
    let alive = true;
    let timer = 0;
    const run = (n: number) => {
      if (!alive) return;
      if (!motionAllowed()) {
        setTyped(fired[n].what);
        timer = window.setTimeout(() => run(n), 1000);
        return;
      }
      const next = (n + 1) % fired.length;
      setI(next);
      let c = 0;
      const step = () => {
        if (!alive) return;
        c += 1;
        setTyped(fired[next].what.slice(0, c));
        if (c < fired[next].what.length) timer = window.setTimeout(step, 38);
        else timer = window.setTimeout(() => run(next), 1900);
      };
      timer = window.setTimeout(step, 260);
    };
    timer = window.setTimeout(() => run(0), 1900);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, []);
  return (
    <div className="flex flex-wrap items-center gap-3 font-mono text-sm" aria-hidden>
      <Keys keys={fired[i].keys} active />
      <span className="text-faint">→</span>
      <span className="caret text-soft">{typed}</span>
    </div>
  );
}

export function Marquee({ items }: { items: string[] }) {
  const row = [...items, ...items];
  return (
    <div className="relative overflow-hidden border-y border-line py-5 [mask-image:linear-gradient(90deg,transparent,black_10%,black_90%,transparent)]">
      <div className="marquee-track flex w-max gap-10 font-mono text-sm text-muted">
        {row.map((t, i) => (
          <span key={i} className="flex items-center gap-10 whitespace-nowrap" aria-hidden={i >= items.length}>
            {t}
            <span className="text-iris">✦</span>
          </span>
        ))}
      </div>
    </div>
  );
}

/** Counts up to `to` when scrolled into view. */
export function Counter({ to, decimals = 0, suffix = "" }: { to: number; decimals?: number; suffix?: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [value, setValue] = useState(to);
  useEffect(() => {
    if (!ref.current || !motionAllowed()) return;
    const state = { v: 0 };
    setValue(0);
    const tween = gsap.to(state, {
      v: to,
      duration: 1.4,
      ease: "power2.out",
      onUpdate: () => setValue(state.v),
      scrollTrigger: { trigger: ref.current, start: "top 90%", once: true },
    });
    return () => {
      tween.scrollTrigger?.kill();
      tween.kill();
    };
  }, [to]);
  return (
    <span ref={ref} className="tabular-nums">
      {value.toFixed(decimals)}
      {suffix}
    </span>
  );
}

/** Horizontal bars that grow in, ponytail's benchmark look. */
export function Bars({ rows, unit = "", highlight }: { rows: { name: string; value: number }[]; unit?: string; highlight?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const max = Math.max(...rows.map((r) => r.value));
  useEffect(() => {
    if (!ref.current || !motionAllowed()) return;
    const ctx = gsap.context(() => {
      gsap.from(".bar-fill", {
        scaleX: 0,
        transformOrigin: "left center",
        duration: 1.1,
        stagger: 0.08,
        ease: "power3.out",
        scrollTrigger: { trigger: ref.current, start: "top 85%", once: true },
      });
    }, ref);
    return () => ctx.revert();
  }, []);
  return (
    <div ref={ref} className="space-y-2.5 font-mono text-xs">
      {rows.map((r) => (
        <div key={r.name} className="grid grid-cols-[5.5rem_1fr_3.5rem] items-center gap-3">
          <span className={r.name === highlight ? "text-ink" : "text-muted"}>{r.name}</span>
          <div className="h-2.5 overflow-hidden rounded-full bg-line">
            <div
              className="bar-fill h-full rounded-full"
              style={{
                width: `${(r.value / max) * 100}%`,
                background: r.name === highlight ? "var(--holo)" : "var(--faint)",
              }}
            />
          </div>
          <span className="text-right tabular-nums text-soft">
            {r.value}
            {unit}
          </span>
        </div>
      ))}
    </div>
  );
}

/** A short looping clip, muted. Plays only while motion is allowed; otherwise
 *  its poster frame stands still, and it follows the Pause motion toggle. */
export function LoopVideo({ src, poster, label, className = "" }: { src: string; poster: string; label: string; className?: string }) {
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const video = ref.current;
    if (!video) return;
    // Loads and plays only while it's on screen: a page holds a dozen of these.
    let seen = false;
    const sync = () => (seen && motionAllowed() ? video.play().catch(() => {}) : video.pause());
    const observer = new IntersectionObserver(([entry]) => {
      seen = entry.isIntersecting;
      sync();
    });
    observer.observe(video);
    window.addEventListener("motionchange", sync);
    return () => {
      observer.disconnect();
      window.removeEventListener("motionchange", sync);
    };
  }, []);
  return <video ref={ref} src={src} poster={poster} aria-label={label} muted loop playsInline preload="none" className={className} />;
}
