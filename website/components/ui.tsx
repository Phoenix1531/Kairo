// Small presentational pieces shared by the pages.

import Link from "next/link";
import { coffeeUrl } from "@/content/site";
import { CodeTitle } from "./code";

/** Ponytail-style numbered section label: `01 / clipboard`. */
export function SectionLabel({ n, children }: { n: string; children: React.ReactNode }) {
  return (
    <p className="mb-4 font-mono text-xs tracking-wide text-muted">
      <span className="text-iris">{n}</span> / {children}
    </p>
  );
}

export function Keys({ keys, active = false }: { keys: string[]; active?: boolean }) {
  return (
    <span className="inline-flex items-center gap-1 font-mono text-[11px]">
      {keys.map((k, i) => (
        <span key={i} className="inline-flex items-center gap-1">
          {i > 0 && <span className="text-faint">+</span>}
          <kbd
            className={`rounded-md border px-1.5 py-0.5 shadow-[0_2px_0_rgba(239,233,221,0.08)] transition-colors duration-200 ${
              active ? "border-iris bg-iris/15 text-ink" : "border-line bg-card text-soft"
            }`}
          >
            {k}
          </kbd>
        </span>
      ))}
    </span>
  );
}

export function Section({ id, className = "", children }: { id?: string; className?: string; children: React.ReactNode }) {
  return (
    <section id={id} className={`mx-auto max-w-6xl scroll-mt-20 px-4 py-20 sm:px-6 sm:py-28 ${className}`}>
      {children}
    </section>
  );
}

/**
 * A page section in ponytail's layout: number and label in a left column,
 * a code-style title and the content on the right.
 */
export function Block({
  n,
  label,
  title,
  sub,
  id,
  children,
}: {
  n: string;
  label: string;
  title: string;
  sub?: string;
  id?: string;
  children?: React.ReactNode;
}) {
  return (
    <section id={id} className="mx-auto max-w-6xl scroll-mt-20 border-t border-line px-4 py-20 sm:px-6 sm:py-28">
      <div className="grid gap-6 lg:grid-cols-[150px_1fr] lg:gap-10">
        <p className="font-mono text-xs leading-relaxed">
          <span className="text-teal">{n}</span>
          <span className="block uppercase tracking-[0.2em] text-faint">{label}</span>
        </p>
        <div className="min-w-0">
          <CodeTitle text={title} sub={sub} className="max-w-3xl text-3xl leading-tight sm:text-5xl" />
          {children}
        </div>
      </div>
    </section>
  );
}

export function CoffeeCard() {
  return (
    <div className="relative overflow-hidden rounded-2xl border border-line bg-card p-6 sm:p-10">
      <div className="pointer-events-none absolute -right-16 -top-16 h-56 w-56 rounded-full bg-iris/10 blur-3xl" />
      <p className="font-mono text-xs text-muted">free forever · no ads · no tracking</p>
      <CodeTitle as="h3" text="kairo is free. coffee is not." className="mt-3 text-2xl sm:text-3xl" />
      <p className="mt-3 max-w-xl text-soft">
        If Kairo saves you a few minutes a day, a coffee keeps the next utility coming. No account, no subscription,
        no guilt if you don&apos;t.
      </p>
      <a
        href={coffeeUrl}
        target="_blank"
        rel="noopener noreferrer"
        className="mt-6 inline-flex items-center gap-2 rounded-full bg-[#ffdd00] px-5 py-2.5 font-mono text-sm font-semibold text-black transition-transform hover:-translate-y-0.5"
      >
        <span aria-hidden>☕</span> buy me a coffee
      </a>
    </div>
  );
}

export function PrimaryButton({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <Link
      href={href}
      className="inline-flex items-center gap-2 rounded-full bg-ink px-5 py-2.5 font-mono text-sm font-semibold text-bg transition-transform hover:-translate-y-0.5"
    >
      {children}
    </Link>
  );
}

export function GhostButton({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <Link
      href={href}
      className="inline-flex items-center gap-2 rounded-full border border-line px-5 py-2.5 font-mono text-sm text-soft transition-colors hover:border-faint hover:text-ink"
    >
      {children}
    </Link>
  );
}
