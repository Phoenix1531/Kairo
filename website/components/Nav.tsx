"use client";

import Image from "next/image";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useState } from "react";
import { ThemeToggle } from "./ThemeToggle";
import { MotionToggle } from "./MotionToggle";
import { repoUrl, coffeeUrl } from "@/content/site";

const links = [
  { href: "/features", label: "features" },
  { href: "/download", label: "download" },
  { href: "/about", label: "about" },
];

export function Nav() {
  const path = usePathname();
  const [open, setOpen] = useState(false);
  return (
    <header className="sticky top-0 z-40 border-b border-line bg-bg/80 backdrop-blur-md">
      <nav className="mx-auto flex h-14 max-w-[1440px] items-center gap-4 px-4 sm:px-6" aria-label="Main">
        <Link href="/" className="flex items-center gap-2 font-mono text-sm font-semibold tracking-tight" onClick={() => setOpen(false)}>
          <Image src="/logo.svg" alt="" width={22} height={22} priority />
          kairo
        </Link>
        <ul className="ml-4 hidden items-center gap-6 font-mono text-[13px] sm:flex">
          {links.map((l) => (
            <li key={l.href}>
              <Link href={l.href} className={path === l.href ? "text-ink" : "text-muted transition-colors hover:text-ink"}>
                {l.label}
              </Link>
            </li>
          ))}
        </ul>
        <div className="ml-auto flex items-center gap-1">
          <MotionToggle />
          <ThemeToggle />
          <a
            href={repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            aria-label="Star Kairo on GitHub"
            className="ml-2 hidden rounded-full border border-line px-3 py-1.5 font-mono text-[13px] text-soft transition-colors hover:text-ink sm:inline-block"
          >
            <span aria-hidden className="text-lg leading-none text-[#facc15]">★</span> star
          </a>
          <a
            href={coffeeUrl}
            target="_blank"
            rel="noopener noreferrer"
            aria-label="Buy me a coffee"
            className="ml-2 hidden items-center gap-1.5 rounded-full bg-ink px-4 py-1.5 font-mono text-[13px] font-semibold text-bg transition-transform hover:-translate-y-px sm:inline-flex"
          >
            <span aria-hidden>☕</span> buy me coffee
          </a>
          <button
            className="ml-1 rounded p-2 font-mono text-sm text-soft sm:hidden"
            aria-expanded={open}
            aria-controls="mobile-menu"
            onClick={() => setOpen((o) => !o)}
          >
            {open ? "close" : "menu"}
          </button>
        </div>
      </nav>
      {open && (
        <ul id="mobile-menu" className="border-t border-line px-4 py-3 font-mono text-sm sm:hidden">
          {[{ href: "/", label: "home" }, ...links].map((l) => (
            <li key={l.href}>
              <Link href={l.href} className="block py-2 text-soft" onClick={() => setOpen(false)}>
                {l.label}
              </Link>
            </li>
          ))}
          <li>
            <a
              href={coffeeUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="block py-2 text-soft"
              onClick={() => setOpen(false)}
            >
              <span aria-hidden>☕</span> buy me coffee
            </a>
          </li>
        </ul>
      )}
    </header>
  );
}
