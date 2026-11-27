import Link from "next/link";
import { originals, essentials, utilities } from "@/content/utilities";
import { download, footprint, version } from "@/content/site";
import { Block, Keys, CoffeeCard, PrimaryButton, GhostButton } from "@/components/ui";
import { Reveal, ShortcutTicker, Marquee, Counter } from "@/components/motion";
import { CodeArt, CodeBackground, CodeTitle, Terminal } from "@/components/code";
import { Shot } from "@/components/Shot";
import { Logo3D } from "@/components/Logo3D";
import { Faq } from "@/components/Faq";

// The four originals that get a full row; the other two get cards.
const spotlight = originals.slice(0, 4);
const more = originals.slice(4);

export default function Home() {
  return (
    <>
      {/* Hero */}
      <section className="relative isolate overflow-hidden">
        <CodeBackground />
        <div className="mx-auto grid max-w-6xl items-center gap-10 px-4 pb-16 pt-16 sm:px-6 sm:pt-24 lg:grid-cols-[1fr_auto]">
          <div className="min-w-0">
            <p className="font-mono text-xs text-muted">
              <span className="text-teal">●</span> kairo {version} · free · for ubuntu with gnome
            </p>
            <CodeTitle
              as="h1"
              text="the linux power toolkit."
              sub="speak. draw. clean up. focus."
              className="mt-5 max-w-3xl text-4xl leading-[1.05] sm:text-6xl"
            />
            <p className="mt-6 max-w-xl text-lg text-soft">
              Type with your voice in any app. Draw over a live call. Find the gigabytes removed apps left behind. Turn
              your clock into a toolbox. Plus the everyday essentials, all in one tool that idles at {footprint.daemonMb}{" "}
              MB.
            </p>
            <div className="mt-8 flex flex-wrap gap-3">
              <PrimaryButton href="/download">↓ download for ubuntu</PrimaryButton>
              <GhostButton href="/features">see all 13 tools →</GhostButton>
            </div>
            <div className="mt-10">
              <ShortcutTicker />
            </div>
          </div>
          <Logo3D className="order-first mx-auto w-56 sm:w-72 lg:order-none lg:w-[440px]" />
        </div>
        <div className="mx-auto grid max-w-6xl gap-5 px-4 pb-20 sm:px-6 lg:grid-cols-[2fr_1fr]">
          <Reveal>
            <Shot src="/shots/draw.webp" alt="Draw on Screen: notes drawn over a live app" priority />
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

      {/* Originals */}
      <Block n="01" label="originals" title="six things powertoys never had." sub="built for linux, from scratch.">
        <div className="mt-14 space-y-20">
          {spotlight.map((u, i) => (
            <Reveal key={u.id}>
              <article className="grid items-center gap-8 md:grid-cols-2">
                <div className={i % 2 ? "md:order-2" : ""}>
                  <p className="font-mono text-xs text-iris">✦ {u.id}</p>
                  <CodeTitle as="h3" text={u.name.toLowerCase()} sub={u.tagline} className="mt-2 text-2xl sm:text-3xl" />
                  <p className="mt-4 leading-relaxed text-soft">{u.description}</p>
                  <div className="mt-5">
                    {u.keys ? <Keys keys={u.keys} /> : <span className="font-mono text-xs text-muted">{u.trigger}</span>}
                  </div>
                </div>
                <div className={i % 2 ? "md:order-1" : ""}>
                  <Shot src={u.shot} alt={`${u.name} in Kairo`} />
                </div>
              </article>
            </Reveal>
          ))}
          <div className="grid gap-5 sm:grid-cols-2">
            {more.map((u) => (
              <Reveal key={u.id}>
                <Link href={`/features#${u.id}`} className="group block h-full rounded-2xl border border-line bg-card p-4 transition-colors hover:border-iris/50">
                  <div className="overflow-hidden rounded-lg border border-line">
                    {/* eslint-disable-next-line @next/next/no-img-element */}
                    <img src={u.shot} alt="" loading="lazy" className="aspect-[16/10] w-full object-cover object-top transition-transform duration-500 group-hover:scale-[1.03]" />
                  </div>
                  <div className="px-1 pb-1 pt-4">
                    <p className="font-mono text-[11px] text-muted">{u.trigger}</p>
                    <h3 className="mt-1 font-mono font-bold">{u.name.toLowerCase()}</h3>
                    <p className="mt-1 text-sm italic text-soft">{u.tagline}</p>
                  </div>
                </Link>
              </Reveal>
            ))}
          </div>
        </div>
      </Block>

      {/* Lightweight */}
      <Block n="02" label="lightweight" title="thirteen tools. barely there." sub="one small rust service. no electron, no browser engine.">
        <CodeArt text={`${footprint.daemonMb} MB`} cols={96} label={`${footprint.daemonMb} megabytes`} className="mt-12 overflow-hidden text-[5px] sm:text-[8px] lg:text-[10px]" />
        <p className="mt-3 font-mono text-xs text-muted">in memory, all day. drawn here in kairo&apos;s own source code.</p>
        <div className="mt-12">
          <div className="grid grid-cols-2 gap-px overflow-hidden rounded-2xl border border-line bg-line">
            {[
              { value: <Counter to={footprint.idleCpu} suffix="%" />, label: "CPU while you're not using it" },
              { value: <Counter to={footprint.daemonMb} suffix=" MB" />, label: "background service in memory" },
              { value: <Counter to={footprint.debMb} suffix=" MB" />, label: "download, offline OCR included" },
              { value: <Counter to={footprint.installedMb} suffix=" MB" />, label: "on disk, all thirteen tools" },
            ].map((s, i) => (
              <div key={i} className="bg-bg p-6">
                <p className="font-mono text-3xl font-bold tracking-tight sm:text-4xl">{s.value}</p>
                <p className="mt-2 font-mono text-xs text-muted">{s.label}</p>
              </div>
            ))}
          </div>
        </div>
        <p className="mt-6 max-w-2xl text-sm text-muted">
          The window process starts on your first shortcut, stays warm for a few minutes so the next one is instant, then
          exits and gives its memory back. Measured on a 2014 dual-core laptop running Ubuntu 24.04.
        </p>
      </Block>

      {/* Essentials */}
      <Block n="03" label="essentials" title="and the essentials, done right." sub="the tools you'd install anyway, in one place.">
        <div className="mt-12 grid gap-px overflow-hidden rounded-2xl border border-line bg-line sm:grid-cols-2 lg:grid-cols-3 sm:[&>:last-child:nth-child(2n+1)]:col-span-2 lg:[&>:last-child:nth-child(2n+1)]:col-span-1 lg:[&>:last-child:nth-child(3n+1)]:col-span-3">
          {essentials.map((u) => (
            <Link key={u.id} href={`/features#${u.id}`} className="group bg-bg p-6 transition-colors hover:bg-card">
              <p className="font-mono font-bold">{u.name.toLowerCase()}</p>
              <p className="mt-1 text-sm italic text-muted">{u.tagline}</p>
              <div className="mt-4">
                {u.keys ? <Keys keys={u.keys} /> : <span className="font-mono text-[11px] text-faint">{u.trigger}</span>}
              </div>
            </Link>
          ))}
        </div>
      </Block>

      {/* How it works */}
      <Block n="04" label="how it works" title="press a shortcut. do the thing." sub="then it gets out of the way.">
        <ol className="mt-12 divide-y divide-line border-y border-line font-mono text-sm">
          {[
            ["press", "Every tool has a shortcut you can change in the hub; Kairo checks it against GNOME's own."],
            ["do", "The tool opens where you are: pick the clip, draw the circle, say the sentence."],
            ["gone", `The window process exits after a few quiet minutes. What's left is a ${footprint.daemonMb} MB background service.`],
          ].map(([step, text], i) => (
            <li key={step} className="grid grid-cols-[2.5rem_4rem_1fr] gap-3 py-5 sm:grid-cols-[3rem_8rem_1fr]">
              <span className="text-faint">0{i + 1}</span>
              <span className="text-ink">{step}.</span>
              <span className="font-sans text-soft">{text}</span>
            </li>
          ))}
        </ol>
      </Block>

      {/* Privacy */}
      <Block n="05" label="privacy" title="your screen stays on your screen." sub="no account. no cloud. no telemetry.">
        <div className="mt-12 grid gap-4 md:grid-cols-3">
          {[
            { t: "OCR and voice, offline", d: "Text Extractor reads screenshots and Voice Typing hears you with models that run on your computer. Nothing is uploaded, ever." },
            { t: "passwords skipped", d: "Clipboard history ignores copies that password managers mark as secret, and any app you add to the ignore list." },
            { t: "only kairo gets in", d: "The GNOME extension answers Kairo and nothing else, so other programs can't use it to read your screen." },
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
      <Block id="faq" n="06" label="questions" title="before you install." sub="asked before anyone asked.">
        <div className="mt-10">
          <Faq />
        </div>
      </Block>

      {/* Coffee + closing */}
      <section className="mx-auto max-w-6xl px-4 pb-24 sm:px-6">
        <CoffeeCard />
        <div className="mt-24 text-center">
          <CodeTitle text="less clicking." sub="more doing." className="text-4xl sm:text-6xl" />
          <p className="mt-6 font-mono text-sm text-muted">
            {download.file} · {download.size} · ubuntu 24.04+
          </p>
          <div className="mt-8 flex justify-center gap-3">
            <PrimaryButton href="/download">↓ get kairo</PrimaryButton>
          </div>
        </div>
      </section>
    </>
  );
}
