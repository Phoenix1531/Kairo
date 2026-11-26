"use client";

import { useEffect, useState } from "react";

/** Ponytail's "Pause motion": stops every animation on the site, remembered per visitor. */
export function MotionToggle() {
  const [off, setOff] = useState(false);

  useEffect(() => {
    let saved = false;
    try {
      saved = localStorage.getItem("motion") === "off";
    } catch {}
    setOff(saved);
  }, []);

  useEffect(() => {
    document.documentElement.classList.toggle("motion-off", off);
    window.dispatchEvent(new Event("motionchange"));
  }, [off]);

  const toggle = () => {
    setOff((o) => {
      try {
        localStorage.setItem("motion", o ? "on" : "off");
      } catch {}
      return !o;
    });
  };

  return (
    <button
      onClick={toggle}
      aria-pressed={off}
      aria-label={off ? "Play motion" : "Pause motion"}
      title={off ? "Play motion" : "Pause motion"}
      className="rounded p-2 text-soft transition-colors hover:text-ink"
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
        {off ? <path d="M7 4.5v15l12-7.5z" /> : <path d="M6 4h4v16H6zM14 4h4v16h-4z" />}
      </svg>
    </button>
  );
}

/** Whether animations should run: not under reduced motion or "Pause motion". */
export function motionAllowed() {
  return (
    typeof window !== "undefined" &&
    !window.matchMedia("(prefers-reduced-motion: reduce)").matches &&
    !document.documentElement.classList.contains("motion-off")
  );
}
