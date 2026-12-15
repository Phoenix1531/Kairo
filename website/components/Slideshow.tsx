"use client";

import Image from "next/image";
import { useState } from "react";

export type Slide = { name: string; caption: string; src: string };

/** Screenshots in the same quiet frame as <Shot>, one at a time: the side
 *  buttons, the named tabs below, or the arrow keys move between them. */
export function Slideshow({ slides, label }: { slides: Slide[]; label: string }) {
  const [i, setI] = useState(0);
  const go = (n: number) => setI((n + slides.length) % slides.length);
  const slide = slides[i];
  const arrow =
    "absolute top-1/2 z-10 grid h-10 w-10 -translate-y-1/2 place-items-center rounded-full border border-line bg-bg/80 font-mono text-lg text-soft backdrop-blur transition-colors hover:border-iris/60 hover:text-ink";
  return (
    <div
      role="region"
      aria-roledescription="carousel"
      aria-label={label}
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft") go(i - 1);
        if (e.key === "ArrowRight") go(i + 1);
      }}
      className="mx-auto w-full max-w-3xl rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-iris/60"
    >
      <figure className="relative overflow-hidden rounded-xl border border-line bg-card shadow-[0_30px_80px_-30px_rgba(167,139,250,0.25)]">
        <div className="flex items-center gap-1.5 border-b border-line px-3 py-2">
          <span className="h-2.5 w-2.5 rounded-full bg-faint/50" aria-hidden />
          <span className="h-2.5 w-2.5 rounded-full bg-faint/50" aria-hidden />
          <span className="h-2.5 w-2.5 rounded-full bg-faint/50" aria-hidden />
          <span className="ml-auto font-mono text-[11px] text-muted" aria-live="polite">
            {String(i + 1).padStart(2, "0")} / {String(slides.length).padStart(2, "0")} · {slide.name}
          </span>
        </div>
        <div className="relative">
          {/* All slides are in the page so switching is instant; only one shows. */}
          {slides.map((s, n) => (
            <Image
              key={s.src}
              src={s.src}
              alt={`${label}: ${s.name}, ${s.caption}`}
              width={1280}
              height={800}
              aria-hidden={n !== i}
              className={`h-auto w-full transition-opacity duration-300 ${n === i ? "relative opacity-100" : "absolute inset-0 opacity-0"}`}
              sizes="(min-width: 800px) 768px, 100vw"
            />
          ))}
          <button type="button" className={`${arrow} left-3`} onClick={() => go(i - 1)} aria-label="Previous section">
            ‹
          </button>
          <button type="button" className={`${arrow} right-3`} onClick={() => go(i + 1)} aria-label="Next section">
            ›
          </button>
        </div>
      </figure>
      <p className="mt-3 text-sm text-soft">{slide.caption}</p>
      <ul className="mt-3 flex flex-wrap gap-2 font-mono text-[11px]">
        {slides.map((s, n) => (
          <li key={s.name}>
            <button
              type="button"
              onClick={() => go(n)}
              aria-current={n === i}
              className={`rounded-full border px-3 py-1 transition-colors ${n === i ? "border-iris/60 text-ink" : "border-line text-muted hover:text-ink"}`}
            >
              {s.name.toLowerCase()}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
