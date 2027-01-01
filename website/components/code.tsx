"use client";

// Ponytail-style code effects: faint source code behind the hero, shapes
// and numbers drawn out of code characters, titles that decode into place,
// and a terminal that types. All of them show their final state when motion
// is off (reduced motion or "Pause motion").

import { Fragment, useEffect, useRef, useState } from "react";
import { kairoSource } from "@/content/code";
import { motionAllowed } from "./MotionToggle";

const GLYPHS = "{}[]()<>/\\=+-*_;:&|!?#$%~^01";
const SOURCE = kairoSource.replace(/\s+/g, "·");

/** Runs `fn` once when `ref` first scrolls into view (or at once if it's there). */
function useOnView(ref: React.RefObject<Element | null>, fn: () => void | (() => void)) {
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let cleanup: void | (() => void);
    const io = new IntersectionObserver(
      ([e]) => {
        if (e.isIntersecting) {
          io.disconnect();
          cleanup = fn();
        }
      },
      { threshold: 0.2 },
    );
    io.observe(el);
    return () => {
      io.disconnect();
      if (cleanup) cleanup();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}

/** Dense, faint source code behind a section, drifting slowly upward. */
export function CodeBackground() {
  const text = kairoSource.repeat(3);
  return (
    <div
      aria-hidden
      className="pointer-events-none absolute inset-0 -z-10 overflow-hidden [mask-image:radial-gradient(ellipse_at_50%_35%,black_10%,transparent_75%)]"
    >
      <div className="code-drift">
        {[0, 1].map((i) => (
          <p key={i} className="break-all font-mono text-[11px] leading-[1.45] text-ink/[0.07]">
            {text}
          </p>
        ))}
      </div>
    </div>
  );
}

/**
 * A shape (an image's opaque pixels, or bold text) filled with code
 * characters in the holo gradient, which shimmer while in view.
 */
export function CodeArt({
  src,
  text,
  cols = 64,
  className = "",
  label,
}: {
  src?: string;
  text?: string;
  cols?: number;
  className?: string;
  label: string;
}) {
  const ref = useRef<HTMLPreElement>(null);
  const [mask, setMask] = useState<boolean[][] | null>(null);
  const [offset, setOffset] = useState(0);

  // Sample the shape onto a character grid. Monospace cells are about twice
  // as tall as wide, so rows are halved.
  useEffect(() => {
    let alive = true;
    const sample = (draw: (ctx: CanvasRenderingContext2D, w: number, h: number) => void, aspect: number) => {
      const rows = Math.max(4, Math.round((cols * aspect) / 2));
      const canvas = document.createElement("canvas");
      canvas.width = cols;
      canvas.height = rows;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return;
      draw(ctx, cols, rows);
      const data = ctx.getImageData(0, 0, cols, rows).data;
      const grid = Array.from({ length: rows }, (_, y) =>
        Array.from({ length: cols }, (_, x) => data[(y * cols + x) * 4 + 3] > 40),
      );
      if (alive) setMask(grid);
    };
    if (src) {
      const img = new Image();
      img.onload = () => sample((ctx, w, h) => ctx.drawImage(img, 0, 0, w, h), img.height / img.width || 1);
      img.src = src;
    } else if (text) {
      // Text is measured at a large size, then drawn into the grid.
      const probe = document.createElement("canvas").getContext("2d");
      if (!probe) return;
      probe.font = "800 100px ui-sans-serif, system-ui, sans-serif";
      const aspect = 100 / probe.measureText(text).width;
      sample((ctx, w, h) => {
        ctx.font = `800 ${h * 1.05}px ui-sans-serif, system-ui, sans-serif`;
        ctx.textBaseline = "middle";
        ctx.textAlign = "center";
        ctx.fillText(text, w / 2, h / 2 + h * 0.06, w);
      }, aspect * 1.3);
    }
    return () => {
      alive = false;
    };
  }, [src, text, cols]);

  useOnView(ref, () => {
    if (!motionAllowed()) return;
    const id = window.setInterval(() => {
      if (motionAllowed()) setOffset((o) => (o + 7) % SOURCE.length);
    }, 140);
    return () => clearInterval(id);
  });

  let i = offset;
  const art = mask
    ? mask.map((row) => row.map((on) => (on ? SOURCE[i++ % SOURCE.length] : " ")).join("")).join("\n")
    : "";
  return (
    <pre
      ref={ref}
      role="img"
      aria-label={label}
      className={`holo select-none font-mono font-bold leading-[1.1] ${className}`}
    >
      {art}
    </pre>
  );
}

/**
 * A title in monospace that decodes from code glyphs into its text when it
 * first comes into view, with an optional italic second line.
 */
export function CodeTitle({
  as: Tag = "h2",
  text,
  sub,
  className = "",
  subClassName = "",
}: {
  as?: "h1" | "h2" | "h3";
  text: string;
  sub?: string;
  className?: string;
  /** Overrides the subtitle's size. It otherwise inherits the title's. */
  subClassName?: string;
}) {
  const ref = useRef<HTMLHeadingElement>(null);
  const [shown, setShown] = useState(text);
  const words = text.split(" ");

  useOnView(ref, () => {
    if (!motionAllowed()) return;
    const start = performance.now();
    const duration = 380 + text.length * 22;
    let frame = 0;
    const tick = (now: number) => {
      const p = Math.min(1, (now - start) / duration);
      const settled = Math.floor(p * text.length);
      setShown(
        text
          .split("")
          .map((c, k) => (k < settled || c === " " ? c : GLYPHS[(k * 7 + Math.floor(now / 40)) % GLYPHS.length]))
          .join(""),
      );
      if (p < 1) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  });

  return (
    <Tag ref={ref} className={`font-mono font-bold tracking-tight ${className}`}>
      <span className="sr-only">
        {text}
        {sub ? ` ${sub}` : ""}
      </span>
      {/* Words stay whole while scrambling, so glyphs like "/" can't reflow the line. */}
      {/* Remounted when settled: Chrome can keep a stale frame of background-clip text. */}
      <span aria-hidden key={shown === text ? "done" : "scrambling"}>
        {shown.split(" ").map((w, k) => (
          <Fragment key={k}>
            {k > 0 && " "}
            {/* The real word holds the space, so the glyphs' widths can't move the page. */}
            <span className="inline-grid whitespace-nowrap">
              {shown !== text && <span className="invisible [grid-area:1/1]">{words[k]}</span>}
              <span className={shown === text ? "" : "w-0 [grid-area:1/1]"}>{w}</span>
            </span>
          </Fragment>
        ))}
      </span>
      {sub && (
        <span aria-hidden className={`mt-1 block font-normal italic text-muted ${subClassName}`}>
          {sub}
        </span>
      )}
    </Tag>
  );
}

export type TermLine = { cmd?: string; out?: string; tone?: "ok" | "dim" };

/** A terminal that types its commands and prints their output, once. */
export function Terminal({ lines, title = "~ terminal" }: { lines: TermLine[]; title?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  // [line index, characters of its command typed]
  const [state, setState] = useState<[number, number]>([lines.length, 0]);

  useOnView(ref, () => {
    if (!motionAllowed()) return;
    setState([0, 0]);
    let line = 0;
    let typed = 0;
    let timer = 0;
    const step = () => {
      const l = lines[line];
      if (!l) return;
      if (l.cmd && typed < l.cmd.length) {
        typed += 1;
        setState([line, typed]);
        timer = window.setTimeout(step, 28 + Math.random() * 40);
        return;
      }
      line += 1;
      typed = 0;
      setState([line, 0]);
      timer = window.setTimeout(step, l.cmd ? 420 : 140);
    };
    timer = window.setTimeout(step, 500);
    return () => clearTimeout(timer);
  });

  const [current, typed] = state;
  return (
    <div ref={ref} className="overflow-hidden rounded-xl border border-line bg-card font-mono text-[12.5px] shadow-[0_30px_80px_-40px_rgba(66,199,183,0.3)]">
      <div className="flex items-center gap-2 border-b border-line px-4 py-2 text-[11px] text-faint">
        <span className="h-2 w-2 rounded-full bg-teal/70" />
        {title}
      </div>
      <div className="min-h-[13rem] space-y-1 px-4 py-4" aria-label="Terminal session" role="log">
        {lines.slice(0, current + 1).map((l, i) => {
          const live = i === current;
          if (live && !l.cmd && i >= lines.length) return null;
          if (live && !l.cmd) return null;
          return (
            <p key={i} className={`whitespace-pre-wrap break-words ${l.tone === "ok" ? "text-teal" : l.tone === "dim" ? "text-faint" : "text-soft"}`}>
              {l.cmd ? (
                <>
                  <span className="select-none text-iris">$ </span>
                  <span className={live ? "caret" : ""}>{live ? l.cmd.slice(0, typed) : l.cmd}</span>
                </>
              ) : (
                l.out
              )}
            </p>
          );
        })}
        {current >= lines.length && (
          <p className="text-soft">
            <span className="select-none text-iris">$ </span>
            <span className="caret" />
          </p>
        )}
      </div>
    </div>
  );
}
