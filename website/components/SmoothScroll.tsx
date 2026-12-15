"use client";

import { useEffect } from "react";
import gsap from "gsap";
import { ScrollToPlugin } from "gsap/ScrollToPlugin";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { motionAllowed } from "./MotionToggle";

gsap.registerPlugin(ScrollToPlugin, ScrollTrigger);

/** Eases the mouse wheel and in-page links with GSAP. The page keeps its
 *  native scroll, so sticky bars, keyboard and touch scrolling work as usual. */
export function SmoothScroll() {
  useEffect(() => {
    let target = window.scrollY;
    const onWheel = (e: WheelEvent) => {
      // Pinch-zoom, sideways scrolling and nested scrollers keep their own.
      if (!motionAllowed() || e.ctrlKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      if ((e.target as Element).closest?.("[data-native-scroll], .overflow-x-auto, .overflow-y-auto")) return;
      e.preventDefault();
      const max = document.documentElement.scrollHeight - window.innerHeight;
      if (!gsap.isTweening(window)) target = window.scrollY;
      const step = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY;
      target = Math.max(0, Math.min(max, target + step));
      gsap.to(window, { scrollTo: { y: target, autoKill: true }, duration: 0.9, ease: "power3.out", overwrite: true, onUpdate: ScrollTrigger.update });
    };
    const onClick = (e: MouseEvent) => {
      const link = (e.target as Element).closest?.('a[href*="#"]') as HTMLAnchorElement | null;
      if (!link || !motionAllowed() || link.pathname !== location.pathname || !link.hash) return;
      const el = document.getElementById(decodeURIComponent(link.hash.slice(1)));
      if (!el) return;
      e.preventDefault();
      gsap.to(window, { scrollTo: { y: el, offsetY: 72, autoKill: true }, duration: 1.1, ease: "power3.inOut", overwrite: true });
      history.pushState(null, "", link.hash);
    };
    window.addEventListener("wheel", onWheel, { passive: false });
    document.addEventListener("click", onClick);
    return () => {
      window.removeEventListener("wheel", onWheel);
      document.removeEventListener("click", onClick);
    };
  }, []);
  return null;
}
