"use client";

import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { roasts, giveUp, justKidding } from "@/content/roasts";
import { motionAllowed } from "./MotionToggle";

/** A real light/dark switch that refuses light mode, with a new excuse each time. */
export function ThemeToggle() {
  const [message, setMessage] = useState<string | null>(null);
  const [kidding, setKidding] = useState(false);
  const order = useRef<number[]>([]);
  const tries = useRef(0);
  const timers = useRef<number[]>([]);

  useEffect(() => () => timers.current.forEach(clearTimeout), []);

  const later = (ms: number, fn: () => void) => timers.current.push(window.setTimeout(fn, ms));

  const nextRoast = () => {
    // Shuffled, so none repeats until every one has been seen.
    if (order.current.length === 0) {
      order.current = roasts.map((_, i) => i).sort(() => Math.random() - 0.5);
    }
    return roasts[order.current.pop()!];
  };

  const flash = (ms: number) => {
    if (!motionAllowed()) return;
    document.body.classList.add("light-flash");
    later(ms, () => document.body.classList.remove("light-flash"));
  };

  const refuse = () => {
    timers.current.forEach(clearTimeout);
    timers.current = [];
    tries.current += 1;
    if (tries.current >= 5) {
      tries.current = 0;
      setMessage(giveUp);
      later(900, () => {
        // Under reduced motion: words only, no bright screen.
        if (motionAllowed()) setKidding(true);
        later(1100, () => {
          setKidding(false);
          setMessage(justKidding);
          later(2200, () => setMessage(null));
        });
      });
      return;
    }
    flash(150);
    setMessage(nextRoast());
    later(4200, () => setMessage(null));
    // Forget the streak after a pause.
    later(8000, () => (tries.current = 0));
  };

  return (
    <>
      <button
        onClick={refuse}
        aria-label="Switch to light mode"
        title="Light mode"
        className="rounded p-2 text-soft transition-colors hover:text-ink"
      >
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden>
          <circle cx="12" cy="12" r="4" />
          <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
        </svg>
      </button>
      <div aria-live="polite" className="pointer-events-none fixed inset-x-0 top-16 z-50 flex justify-center px-4">
        <AnimatePresence>
          {message && (
            <motion.p
              key={message}
              initial={{ opacity: 0, y: -8, scale: 0.98 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.25 }}
              className="max-w-md rounded-xl border border-line bg-card/95 px-4 py-3 font-mono text-[13px] text-soft shadow-2xl backdrop-blur"
            >
              <span className="text-iris">✕ light mode</span> · {message}
            </motion.p>
          )}
        </AnimatePresence>
      </div>
      {kidding && (
        <div className="fixed inset-0 z-[60] grid place-items-center bg-[#fbf8f1]" aria-hidden>
          <span className="-rotate-6 rounded-lg border-4 border-[#c2410c] px-6 py-3 font-mono text-3xl font-bold uppercase text-[#c2410c]">
            {justKidding}
          </span>
        </div>
      )}
    </>
  );
}
