"use client";

import Image from "next/image";
import { useState } from "react";

export type Slide = { name: string; caption: string; src: string };

/**
 * The Notch's own tabs: a picture of the panel with the six tools as a tab
 * strip under it, the way the notch itself is organised. The active tab's
 * picture is shown, and the caption sits with the tab, not under the frame.
 */
export function Slideshow({ slides, label }: { slides: Slide[]; label: string }) {
  const [i, setI] = useState(0);
  const slide = slides[i];
  const go = (n: number) => setI((n + slides.length) % slides.length);

  return (
    <div
      role="region"
      aria-roledescription="carousel"
      aria-label={label}
      className="w-full"
    >
      {/* The picture. All slides are in the page so switching is instant. */}
      <figure className="relative overflow-hidden rounded-2xl border border-line bg-card shadow-[0_30px_80px_-30px_rgba(167,139,250,0.25)]">
        <div className="flex items-center gap-2 border-b border-line px-4 py-2.5">
          <span className="h-2.5 w-2.5 rounded-full bg-faint/50" aria-hidden />
          <span className="h-2.5 w-2.5 rounded-full bg-faint/50" aria-hidden />
          <span className="h-2.5 w-2.5 rounded-full bg-faint/50" aria-hidden />
          <span className="ml-auto font-mono text-[11px] text-muted" aria-live="polite">
            {String(i + 1).padStart(2, "0")} / {String(slides.length).padStart(2, "0")}
          </span>
        </div>
        <div className="relative bg-bg">
          {slides.map((s, n) => (
            <Image
              key={s.src}
              src={s.src}
              alt={`${label}: ${s.name}, ${s.caption}`}
              width={900}
              height={490}
              aria-hidden={n !== i}
              className={`h-auto w-full transition-opacity duration-300 ${n === i ? "relative opacity-100" : "absolute inset-0 opacity-0"}`}
              sizes="(min-width: 1024px) 620px, 100vw"
            />
          ))}
        </div>
      </figure>

      {/* The tabs: the notch's own six tools, as a strip under the picture. */}
      <div className="mt-4 flex flex-wrap gap-2" role="tablist" aria-label={`${label} sections`}>
        {slides.map((s, n) => (
          <button
            key={s.name}
            type="button"
            role="tab"
            id={`tab-${label}-${n}`}
            aria-selected={n === i}
            aria-controls={`panel-${label}`}
            onClick={() => go(n)}
            className={`rounded-full border px-3.5 py-1.5 font-mono text-[12px] transition-colors ${
              n === i
                ? "border-iris/70 bg-iris/10 text-ink"
                : "border-line text-muted hover:border-iris/40 hover:text-ink"
            }`}
          >
            {s.name.toLowerCase()}
          </button>
        ))}
      </div>

      {/* The caption, with the active tab, in one line under the strip. */}
      <p
        id={`panel-${label}`}
        role="tabpanel"
        aria-labelledby={`tab-${label}-${i}`}
        className="mt-3 text-sm text-soft"
      >
        {slide.caption}
      </p>
    </div>
  );
}
