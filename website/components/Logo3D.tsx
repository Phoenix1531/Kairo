"use client";

// The hero logo in 3D: the ring, the bird and the star are separate layers
// at different depths, so tilting the stage gives real parallax. It tilts
// toward the pointer, floats when left alone, and holds still when motion
// is off (reduced motion or "Pause motion").

import { useEffect, useRef } from "react";
import { motion, useMotionValue, useSpring, useTransform } from "framer-motion";
import { motionAllowed } from "./MotionToggle";

const layers = [
  { src: "/logo3d/ring.webp", z: -40, className: "logo-ring" },
  { src: "/logo3d/bird.webp", z: 50, className: "drop-shadow-[0_24px_30px_rgba(124,91,230,0.45)]" },
  { src: "/logo3d/star.webp", z: 110, className: "logo-star" },
];

export function Logo3D({ className = "" }: { className?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  // Pointer position over the stage, -0.5..0.5 on each axis.
  const px = useMotionValue(0);
  const py = useMotionValue(0);
  const spring = { stiffness: 90, damping: 18, mass: 0.6 };
  const rotateY = useSpring(useTransform(px, [-0.5, 0.5], [-22, 22]), spring);
  const rotateX = useSpring(useTransform(py, [-0.5, 0.5], [18, -18]), spring);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let pointerAt = 0;
    const onMove = (e: PointerEvent) => {
      if (!motionAllowed()) return;
      const r = el.getBoundingClientRect();
      // Follows the pointer across the whole hero, not just the logo.
      px.set(Math.max(-0.5, Math.min(0.5, (e.clientX - (r.left + r.width / 2)) / (window.innerWidth * 0.6))));
      py.set(Math.max(-0.5, Math.min(0.5, (e.clientY - (r.top + r.height / 2)) / (window.innerHeight * 0.6))));
      pointerAt = performance.now();
    };
    // Left alone, it drifts in a slow figure of eight.
    let frame = 0;
    const idle = (now: number) => {
      if (motionAllowed() && now - pointerAt > 2500) {
        const t = now / 1000;
        px.set(Math.sin(t * 0.5) * 0.28);
        py.set(Math.sin(t * 1.0) * 0.16);
      } else if (!motionAllowed()) {
        px.set(-0.12);
        py.set(0.08);
      }
      frame = requestAnimationFrame(idle);
    };
    frame = requestAnimationFrame(idle);
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", onMove);
    };
  }, [px, py]);

  return (
    <div ref={ref} className={`relative aspect-square [perspective:1100px] ${className}`} role="img" aria-label="The Kairo logo: an origami bird in a ring">
      {/* Glow on the "floor" behind the stage. */}
      <div aria-hidden className="absolute inset-[18%] rounded-full bg-[radial-gradient(circle,rgba(124,91,230,0.35),rgba(66,199,183,0.12)_45%,transparent_70%)] blur-2xl" />
      <motion.div aria-hidden className="absolute inset-0 [transform-style:preserve-3d]" style={{ rotateX, rotateY }}>
        {layers.map((l) => (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            key={l.src}
            src={l.src}
            alt=""
            draggable={false}
            className={`absolute inset-0 h-full w-full select-none ${l.className}`}
            style={{ transform: `translateZ(${l.z}px)` }}
          />
        ))}
      </motion.div>
    </div>
  );
}
