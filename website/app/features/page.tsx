import type { Metadata } from "next";
import { flagship, rest, utilities, type Utility } from "@/content/utilities";
import { Keys, CoffeeCard, PrimaryButton } from "@/components/ui";
import { LoopVideo, Reveal } from "@/components/motion";
import { CodeBackground, CodeTitle } from "@/components/code";
import { Shot } from "@/components/Shot";
import { UtilityMedia, Gallery } from "@/components/UtilityMedia";

export const metadata: Metadata = {
  title: "Features",
  description:
    "All 19 Kairo utilities for Linux: voice to text, an app manager that finds leftovers, a notch, a clipboard manager, a quick launcher, screen drawing, OCR, and more. Free and lightweight.",
  alternates: { canonical: "/features" },
};

/** Numbered heading + body for one tool, shared by both tiers. */
function ToolCopy({ u, n, flagshipTier }: { u: Utility; n: number; flagshipTier: boolean }) {
  return (
    <>
      <p className="font-mono text-xs text-muted">
        <span className="text-iris">{String(n).padStart(2, "0")}</span> / {u.id}
        {flagshipTier && <span className="ml-2 text-iris">✦ flagship</span>}
      </p>
      <CodeTitle as="h3" text={u.name.toLowerCase()} sub={u.tagline} className={`mt-3 ${flagshipTier ? "text-3xl sm:text-4xl" : "text-2xl sm:text-3xl"}`} />
      <p className="mt-4 leading-relaxed text-soft">{u.description}</p>
      <ul className="mt-5 space-y-1.5 font-mono text-[13px] text-soft">
        {u.points.map((p) => (
          <li key={p}>
            <span className="text-teal">→</span> {p}
          </li>
        ))}
      </ul>
      <div className="mt-6">
        {u.keys ? <Keys keys={u.keys} /> : <span className="font-mono text-xs text-muted">{u.trigger}</span>}
      </div>
    </>
  );
}

export default function Features() {
  return (
    <div>
      <header className="relative isolate overflow-hidden">
        <CodeBackground />
        <div className="mx-auto max-w-[1440px] px-4 pb-12 pt-16 sm:px-6 sm:pt-24">
          <p className="font-mono text-xs text-muted">
            <span className="text-teal">00</span> / features
          </p>
          <CodeTitle as="h1" text="everything you need. already in kairo." sub="nineteen tools. one app." className="mt-4 max-w-3xl text-4xl leading-tight sm:text-6xl" />
          <p className="mt-6 max-w-2xl text-lg text-soft">
            From everyday productivity to powerful desktop utilities, Kairo brings the tools you need together in one
            place. Built with Rust, offline-first, and free.
          </p>
        </div>
      </header>

      {/* Quick jump to any tool */}
      <nav aria-label="Tools" className="sticky top-14 z-30 border-y border-line bg-bg/85 backdrop-blur-md">
        <ul className="scroll-x mx-auto flex max-w-[1440px] gap-2 overflow-x-auto px-4 py-3 font-mono text-xs sm:px-6">
          {utilities.map((u) => (
            <li key={u.id}>
              <a href={`#${u.id}`} className="inline-block whitespace-nowrap rounded-full border border-line px-3 py-1.5 text-soft transition-colors hover:border-iris/60 hover:text-ink">
                {u.name.toLowerCase()}
              </a>
            </li>
          ))}
        </ul>
      </nav>

      {/* Flagships */}
      <section id="flagships" className="mx-auto max-w-[1440px] scroll-mt-28 px-4 py-20 sm:px-6">
        <p className="font-mono text-xs uppercase tracking-[0.2em] text-faint">the flagships</p>
        <div className="mt-14 space-y-24">
          {flagship.map((u, i) => {
            const n = i + 1;
            const flip = n % 2 === 0;
            if (u.slides) {
              // The Notch's panel is wide and its six tools are the point:
              // the picture goes beside the copy, not under it.
              return (
                <article key={u.id} id={u.id} className="scroll-mt-32">
                  <Reveal>
                    <ToolCopy u={u} n={n} flagshipTier />
                  </Reveal>
                  <div className="mt-10 grid gap-8 lg:grid-cols-[minmax(0,1.9fr)_minmax(0,1fr)] lg:gap-10">
                    <Reveal delay={0.1}>
                      <UtilityMedia u={u} />
                    </Reveal>
                    <Reveal delay={0.15}>
                      <p className="font-mono text-xs uppercase tracking-[0.2em] text-faint">inside the notch</p>
                      <ul className="mt-4 divide-y divide-line border-y border-line">
                        {u.slides.map((s) => (
                          <li key={s.name} className="py-3">
                            <p className="font-mono text-sm font-semibold">{s.name}</p>
                            <p className="mt-0.5 text-[13px] leading-relaxed text-soft">{s.caption}</p>
                          </li>
                        ))}
                      </ul>
                    </Reveal>
                  </div>
                  <Gallery u={u} />
                </article>
              );
            }
            return (
              <article key={u.id} id={u.id} className="grid scroll-mt-32 items-center gap-8 lg:grid-cols-2 lg:gap-14">
                <Reveal className={flip ? "lg:order-2" : ""}>
                  <ToolCopy u={u} n={n} flagshipTier />
                </Reveal>
                {u.shot && <Reveal delay={0.1} className={flip ? "lg:order-1" : ""}>
                  <Shot src={u.shot} alt={`${u.name} in Kairo`} video={u.effects?.[0].video} />
                </Reveal>}
                <Gallery u={u} />
              </article>
            );
          })}
        </div>
      </section>

      {/* The rest, in order */}
      <section id="all-tools" className="mx-auto max-w-[1440px] scroll-mt-28 border-t border-line px-4 py-20 sm:px-6">
        <p className="font-mono text-xs uppercase tracking-[0.2em] text-faint">{rest.length} more tools</p>
        <CodeTitle text="and the rest of the box." sub="the tools you'd otherwise install one by one." className="mt-4 max-w-3xl text-3xl leading-tight sm:text-5xl" />
        <div className="mt-16 space-y-24">
          {rest.map((u, i) => {
            const n = flagship.length + i + 1;
            const flip = n % 2 === 0;
            return (
              <article key={u.id} id={u.id} className="grid scroll-mt-32 items-center gap-8 lg:grid-cols-2 lg:gap-14">
                <Reveal className={flip ? "lg:order-2" : ""}>
                  <ToolCopy u={u} n={n} flagshipTier={false} />
                </Reveal>
                {u.shot && <Reveal delay={0.1} className={flip ? "lg:order-1" : ""}>
                  <Shot src={u.shot} alt={`${u.name} in Kairo`} video={u.effects?.[0].video} />
                </Reveal>}
                {u.effects && (
                  <Reveal className="lg:col-span-2">
                    <p className="font-mono text-xs text-muted">
                      <span className="text-teal">→</span> all {u.effects.length} effects <span className="text-faint">· slowed down to show</span>
                    </p>
                    <ul className="mt-4 grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-5">
                      {u.effects.map((e) => (
                        <li key={e.name} className="overflow-hidden rounded-xl border border-line bg-card">
                          <LoopVideo src={e.video} poster={e.video.replace(/\.mp4$/, ".webp")} label={`${u.name}: ${e.name}`} className="block aspect-[26/19] w-full object-cover" />
                          <p className="px-3 py-2 font-mono text-xs text-soft">{e.name}</p>
                        </li>
                      ))}
                    </ul>
                  </Reveal>
                )}
              </article>
            );
          })}
        </div>
      </section>

      <div className="mx-auto max-w-[1440px] px-4 py-20 sm:px-6">
        <CoffeeCard />
        <div className="mt-16 text-center">
          <PrimaryButton href="/download">download kairo</PrimaryButton>
        </div>
      </div>
    </div>
  );
}
