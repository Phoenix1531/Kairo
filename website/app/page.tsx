import Link from "next/link";
import { flagship, rest, utilities } from "@/content/utilities";
import { download, footprint, version } from "@/content/site";
import { Block, Keys, CoffeeCard, StarCard, StarButton, PrimaryButton, GhostButton } from "@/components/ui";
import { LoopVideo, Reveal, ShortcutTicker, Marquee, Counter } from "@/components/motion";
import { CodeBackground, CodeTitle, Terminal } from "@/components/code";
import { MemoryGauge } from "@/components/MemoryGauge";
import { Shot } from "@/components/Shot";
import { UtilityMedia, Gallery } from "@/components/UtilityMedia";
import { Logo3D } from "@/components/Logo3D";
import { Faq } from "@/components/Faq";

export default function Home() {
  return (
    <>
      {/* Hero */}
      <section className="relative isolate overflow-hidden">
        <CodeBackground />
        <div className="mx-auto grid max-w-[1440px] items-center gap-10 px-4 pb-16 pt-16 sm:px-6 sm:pt-24 lg:grid-cols-[1fr_auto]">
          <div className="min-w-0">
            <p className="font-mono text-xs text-muted">
              <span className="text-teal">●</span> kairo {version} · 19 tools · Rust · free · offline
            </p>
            <CodeTitle
              as="h1"
              text="Linux on steroids"
              sub="the tools linux forgot to ship."
              className="holo font-display! mt-5 max-w-4xl text-5xl uppercase leading-[0.95] tracking-tight sm:text-7xl lg:text-8xl"
              subClassName="font-mono! tracking-normal text-lg normal-case not-italic sm:text-xl"
            />
            <p className="mt-6 max-w-xl text-lg text-soft">
              Built with Rust, completely free, and using just ~{footprint.daemonMb} MB of background RAM.
            </p>
            <div className="mt-8 flex flex-wrap gap-3">
              <PrimaryButton href="/download">download kairo</PrimaryButton>
              <StarButton />
              <GhostButton href="/features">explore all tools →</GhostButton>
            </div>
            <div className="mt-10">
              <ShortcutTicker />
            </div>
          </div>
          <Logo3D className="order-first mx-auto w-56 sm:w-72 lg:order-none lg:w-[440px]" />
        </div>
        <div className="mx-auto grid max-w-[1440px] gap-5 px-4 pb-20 sm:px-6 lg:grid-cols-[2fr_1fr]">
          <Reveal>
            <Shot src="/demo.webp" film="/demo.mp4" alt="Kairo demo: all the tools at work, in two and a half minutes" />
            <p className="mt-3 font-mono text-xs text-muted">sample data, waiting times cut</p>
          </Reveal>
          <Reveal delay={0.1}>
            <Terminal
              title="~ first run"
              lines={[
                { cmd: `sudo apt install ./${download.file}` },
                { out: `✓ kairo installed · ${footprint.installedMb} MB`, tone: "ok" },
                { out: "log out and back in, once", tone: "dim" },
                { cmd: "# super+space, then talk" },
                { out: "“ship the website on friday”", tone: "ok" },
                { out: "typed into the focused text box", tone: "dim" },
              ]}
            />
          </Reveal>
        </div>
      </section>

      <Marquee items={utilities.map((u) => u.name.toLowerCase())} />

      {/* The toolkit, one unified section, flagships first */}
      <Block n="01" label="the toolkit" title="it's all already in kairo." sub="nineteen tools. one app.">
        <div className="mt-14 space-y-20">
          {flagship.map((u, i) =>
            u.slides ? (
              // The Notch gets the full width: its six tools are the point,
              // and the panel is wide, so it does not belong in a column.
              <Reveal key={u.id}>
                <article>
                  <div className="max-w-3xl">
                    <p className="font-mono text-xs text-iris">
                      <span className="text-teal">01</span> / flagship
                    </p>
                    <CodeTitle as="h3" text={u.name.toLowerCase()} sub={u.tagline} className="mt-2 text-3xl sm:text-4xl" />
                    <p className="mt-4 leading-relaxed text-soft">{u.description}</p>
                  </div>
                  {/* The picture leads; the tools sit beside it as a rail. */}
                  <div className="mt-10 grid gap-8 lg:grid-cols-[minmax(0,1.9fr)_minmax(0,1fr)] lg:gap-10">
                    <UtilityMedia u={u} />
                    <div>
                      <p className="font-mono text-xs uppercase tracking-[0.2em] text-faint">inside the notch</p>
                      <ul className="mt-4 divide-y divide-line border-y border-line">
                        {u.slides.map((s) => (
                          <li key={s.name} className="py-3">
                            <p className="font-mono text-sm font-semibold">{s.name}</p>
                            <p className="mt-0.5 text-[13px] leading-relaxed text-soft">{s.caption}</p>
                          </li>
                        ))}
                      </ul>
                      <div className="mt-5">
                        <span className="font-mono text-xs text-muted">{u.trigger}</span>
                      </div>
                    </div>
                  </div>
                </article>
              </Reveal>
            ) : (
              <Reveal key={u.id}>
                <article className="grid items-center gap-8 md:grid-cols-2">
                  <div className={i % 2 ? "md:order-2" : ""}>
                    <p className="font-mono text-xs text-iris">
                      <span className="text-teal">{String(i + 1).padStart(2, "0")}</span> / flagship
                    </p>
                    <CodeTitle as="h3" text={u.name.toLowerCase()} sub={u.tagline} className="mt-2 text-2xl sm:text-3xl" />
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
                  </div>
                  {(u.shot || u.slides) && <div className={u.slides ? "md:col-span-2" : i % 2 ? "md:order-1" : ""}>
                    <UtilityMedia u={u} />
                  </div>}
                  <Gallery u={u} />
                </article>
              </Reveal>
            ),
          )}
        </div>
      </Block>

      {/* Remaining tools */}
      <Block n="02" label="and there's more" title="the little things." sub="the ones you forget you have.">
        <div className="mt-14 grid gap-5 sm:grid-cols-2 lg:grid-cols-3">
          {rest.map((u) => (
            <Reveal key={u.id}>
              <Link href={`/features#${u.id}`} className="group flex h-full flex-col rounded-2xl border border-line bg-card p-4 transition-colors hover:border-iris/50">
                <div className="overflow-hidden rounded-lg border border-line">
                  {u.video ? (
                    <LoopVideo src={u.video} poster={u.shot!} label={`${u.name} in Kairo`} className="aspect-[16/10] w-full object-cover object-top transition-transform duration-500 group-hover:scale-[1.03]" />
                  ) : (
                    // eslint-disable-next-line @next/next/no-img-element
                    <img src={u.shot} alt={`${u.name} in Kairo`} loading="lazy" className="aspect-[16/10] w-full object-cover object-top transition-transform duration-500 group-hover:scale-[1.03]" />
                  )}
                </div>
                <div className="px-1 pb-1 pt-4">
                  <p className="font-mono text-[11px] text-muted">{u.keys ? u.keys.join(" + ") : u.trigger}</p>
                  <h3 className="mt-1 font-mono font-bold">{u.name.toLowerCase()}</h3>
                  <p className="mt-1 text-sm italic text-soft">{u.tagline}</p>
                </div>
              </Link>
            </Reveal>
          ))}
        </div>
      </Block>

      {/* Performance */}
      <Block
        n="03"
        label="performance"
        title="heavy on features, light on memory."
        sub="rust under the hood. ~10 MB in the background."
      >
        <MemoryGauge mb={footprint.daemonMb} label={`${footprint.daemonMb} megabytes of background RAM`} />

        <div className="mt-12 grid grid-cols-2 gap-px overflow-hidden rounded-2xl border border-line bg-line lg:grid-cols-4">
          {[
            { value: `~${footprint.daemonMb} MB`, label: "background RAM usage" },
            { value: "Rust", label: "native performance" },
            { value: "Offline", label: "local-first by default" },
            { value: "Free", label: "no subscriptions or paywalls" },
          ].map((s, i) => (
            <div key={i} className="bg-bg p-6">
              <p className={`font-mono font-bold tracking-tight ${i === 0 ? "text-4xl sm:text-5xl" : "text-2xl sm:text-3xl"}`}>{s.value}</p>
              <p className="mt-2 font-mono text-xs text-muted">{s.label}</p>
            </div>
          ))}
        </div>

        <p className="mt-6 max-w-2xl text-sm text-muted">
          The ~{footprint.daemonMb} MB is the background service only, it sits at <Counter to={footprint.idleCpu} suffix="%" /> CPU
          while it listens for your shortcuts. Tool windows start on your first shortcut, stay warm for a few minutes so the
          next one is instant, then exit and give their memory back. The download is {download.size}
          ({footprint.installedMb} MB installed, offline OCR included); OCR and voice load their models on top, only while they
          run, and Voice Typing&apos;s model (32 to 67 MB) downloads once, only if you use it. Measured on a 2014 dual-core
          laptop running Ubuntu 24.04.
        </p>
      </Block>

      {/* Privacy */}
      <Block n="04" label="privacy" title="Privacy without compromises." sub="no account. no cloud. no telemetry.">
        <div className="mt-12 grid gap-4 md:grid-cols-3">
          {[
            { t: "OCR and voice, on your machine", d: "Text Extractor and Voice Typing run their models locally. Kairo only goes online when you ask it to: the one-time voice model download and the Notch's speed test." },
            { t: "passwords stay out", d: "Clipboard history skips copies that password managers mark as secret, and any app you add to the ignore list." },
            { t: "only kairo gets in", d: "Kairo's GNOME extension answers Kairo and nothing else, so other programs can't use it to read your screen or clipboard." },
          ].map((p, i) => (
            <Reveal key={p.t} delay={i * 0.06} className="rounded-2xl border border-line p-6">
              <p className="font-mono text-teal">✓</p>
              <h3 className="mt-2 font-mono font-bold">{p.t}</h3>
              <p className="mt-2 text-sm leading-relaxed text-soft">{p.d}</p>
            </Reveal>
          ))}
        </div>
      </Block>

      {/* FAQ */}
      <Block id="faq" n="05" label="questions" title="before you install." sub="straight answers.">
        <div className="mt-10">
          <Faq />
        </div>
      </Block>

      {/* Coffee + closing */}
      <section className="mx-auto max-w-[1440px] px-4 pb-24 sm:px-6">
        <div className="grid gap-5 lg:grid-cols-2">
          <StarCard />
          <CoffeeCard />
        </div>
        <div className="mt-24 text-center">
          <CodeTitle text="more power, less fuss." sub="nineteen tools. zero subscriptions." className="text-4xl sm:text-6xl" />
          <p className="mx-auto mt-6 max-w-xl text-soft">
            Built with Rust. Designed for Linux. Completely free. No subscriptions, no unnecessary background overhead , 
            just tools that make your desktop better.
          </p>
          <p className="mt-6 font-mono text-sm text-muted">
            kairo {version} · ubuntu 24.04+ · x86_64 · {download.size}
          </p>
          <div className="mt-8 flex flex-wrap justify-center gap-3">
            <PrimaryButton href="/download">download kairo</PrimaryButton>
            <StarButton />
            <GhostButton href="/features">explore all features →</GhostButton>
          </div>
        </div>
      </section>
    </>
  );
}
