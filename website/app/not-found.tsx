import type { Metadata } from "next";
import Link from "next/link";
import { coffeeUrl, repoUrl } from "@/content/site";
import { CodeTitle } from "@/components/code";
import { CodeBackground } from "@/components/code";

export const metadata: Metadata = {
  title: "404",
  description: "This page doesn't exist. Here's the way back.",
};

/** The paths most likely to be what someone meant. */
const routes = [
  { href: "/", label: "home", note: "the pitch" },
  { href: "/features", label: "features", note: "all 15 tools" },
  { href: "/download", label: "download", note: "the .deb" },
  { href: "/about", label: "about", note: "why kairo" },
];

export default function NotFound() {
  return (
    <section className="relative isolate overflow-hidden">
      <CodeBackground />
      <div className="mx-auto flex min-h-[70vh] max-w-3xl flex-col items-center justify-center px-4 py-24 text-center sm:px-6">
        {/* The error code, glitched: two offset copies in the site colours. */}
        <div className="relative" aria-hidden>
          <p className="font-display text-[7rem] leading-none font-bold tracking-tight text-iris/25 sm:text-[11rem]">
            404
          </p>
          <p className="absolute inset-0 font-display text-[7rem] leading-none font-bold tracking-tight text-teal/25 sm:text-[11rem]">
            404
          </p>
          <p className="relative font-display text-[7rem] leading-none font-bold tracking-tight text-ink sm:text-[11rem]">
            404
          </p>
        </div>

        <CodeTitle
          as="h1"
          text="this page took a shortcut elsewhere."
          sub="kairos: the right moment, and this isn't it."
          className="mt-6 max-w-2xl text-3xl leading-tight sm:text-5xl"
        />

        <p className="mt-6 max-w-lg text-soft">
          The link is broken, the page moved, or you made a typo. Nothing is lost &mdash; here&apos;s where everything
          actually lives.
        </p>

        {/* The way back: the real routes, as a terminal would list them. */}
        <nav aria-label="Site sections" className="mt-10 w-full max-w-lg text-left">
          <ul className="divide-y divide-line overflow-hidden rounded-2xl border border-line bg-card font-mono text-sm">
            {routes.map((r) => (
              <li key={r.href}>
                <Link
                  href={r.href}
                  className="group flex items-center gap-3 px-5 py-3.5 transition-colors hover:bg-ink/5"
                >
                  <span className="text-teal">→</span>
                  <span className="text-ink group-hover:text-iris">{r.label}</span>
                  <span className="text-faint">{r.note}</span>
                  <span className="ml-auto text-faint transition-transform group-hover:translate-x-1">→</span>
                </Link>
              </li>
            ))}
          </ul>
        </nav>

        <div className="mt-10 flex flex-wrap items-center justify-center gap-3">
          <Link
            href="/"
            className="inline-flex items-center gap-2 rounded-full bg-ink px-5 py-2.5 font-mono text-sm font-semibold text-bg transition-transform hover:-translate-y-0.5"
          >
            take me home
          </Link>
          <a
            href={repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-2 rounded-full border border-line px-5 py-2.5 font-mono text-sm text-soft transition-colors hover:border-faint hover:text-ink"
          >
            <span aria-hidden className="text-xl leading-none text-[#facc15]">★</span> report a broken link
          </a>
          <a
            href={coffeeUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-2 rounded-full border border-line px-5 py-2.5 font-mono text-sm text-soft transition-colors hover:border-faint hover:text-ink"
          >
            <span aria-hidden>☕</span> buy me coffee
          </a>
        </div>

        {/* A small piece of the site's own humour. */}
        <p className="mt-12 font-mono text-xs text-faint">
          tip: kairo has 15 tools that do exist. one of them probably does what you wanted.
        </p>
      </div>
    </section>
  );
}
