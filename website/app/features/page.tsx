import type { Metadata } from "next";
import { originals, essentials, type Utility } from "@/content/utilities";
import { Keys, CoffeeCard, PrimaryButton } from "@/components/ui";
import { LoopVideo, Reveal } from "@/components/motion";
import { CodeBackground, CodeTitle } from "@/components/code";
import { Shot } from "@/components/Shot";

export const metadata: Metadata = {
  title: "Features",
  description: "Voice typing, live screen drawing, an app manager that finds leftovers, a notch, screen time, and the everyday essentials.",
};

const groups: { id: string; n: string; label: string; title: string; sub: string; tools: Utility[] }[] = [
  { id: "originals", n: "01", label: "originals", title: "what makes kairo different.", sub: "seven tools built from scratch for the linux desktop.", tools: originals },
  { id: "essentials", n: "02", label: "essentials", title: "plus seven everyday essentials.", sub: "the tools you'd otherwise install one by one.", tools: essentials },
];

export default function Features() {
  let n = 0;
  return (
    <div>
      <header className="relative isolate overflow-hidden">
        <CodeBackground />
        <div className="mx-auto max-w-6xl px-4 pb-12 pt-16 sm:px-6 sm:pt-24">
          <p className="font-mono text-xs text-muted">
            <span className="text-teal">00</span> / features
          </p>
          <CodeTitle as="h1" text="fourteen small tools." sub="all a shortcut away." className="mt-4 max-w-3xl text-4xl leading-tight sm:text-6xl" />
        </div>
      </header>

      <nav aria-label="Groups" className="sticky top-14 z-30 border-y border-line bg-bg/85 backdrop-blur-md">
        <ul className="mx-auto flex max-w-6xl gap-2 overflow-x-auto px-4 py-3 font-mono text-xs sm:px-6">
          {groups.map((g) => (
            <li key={g.id}>
              <a href={`#${g.id}`} className="inline-block whitespace-nowrap rounded-full border border-line px-3 py-1.5 text-soft transition-colors hover:border-iris/60 hover:text-ink">
                {g.label} <span className="text-faint">{g.tools.length}</span>
              </a>
            </li>
          ))}
        </ul>
      </nav>

      {groups.map((g) => (
        <section key={g.id} id={g.id} className="mx-auto max-w-6xl scroll-mt-28 px-4 py-20 sm:px-6">
          <div className="grid gap-6 lg:grid-cols-[150px_1fr] lg:gap-10">
            <p className="font-mono text-xs leading-relaxed">
              <span className="text-teal">{g.n}</span>
              <span className="block uppercase tracking-[0.2em] text-faint">{g.label}</span>
            </p>
            <CodeTitle text={g.title} sub={g.sub} className="text-3xl leading-tight sm:text-5xl" />
          </div>
          <div className="mt-16 space-y-24">
            {g.tools.map((u) => {
              n += 1;
              const flip = n % 2 === 0;
              return (
                <article key={u.id} id={u.id} className="grid scroll-mt-32 items-center gap-8 lg:grid-cols-2 lg:gap-14">
                  <Reveal className={flip ? "lg:order-2" : ""}>
                    <p className="font-mono text-xs text-muted">
                      <span className="text-iris">{String(n).padStart(2, "0")}</span> / {u.id}
                      {u.original && <span className="ml-2 text-iris">✦ original</span>}
                    </p>
                    <CodeTitle as="h3" text={u.name.toLowerCase()} sub={u.tagline} className="mt-3 text-2xl sm:text-3xl" />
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
                  </Reveal>
                  <Reveal delay={0.1} className={flip ? "lg:order-1" : ""}>
                    <Shot src={u.shot} alt={`${u.name} in Kairo`} video={u.effects?.[0].video} />
                  </Reveal>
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
      ))}

      <div className="mx-auto max-w-6xl px-4 py-20 sm:px-6">
        <CoffeeCard />
        <div className="mt-16 text-center">
          <PrimaryButton href="/download">↓ download kairo</PrimaryButton>
        </div>
      </div>
    </div>
  );
}
