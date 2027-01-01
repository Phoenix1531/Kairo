import type { Metadata } from "next";
import Link from "next/link";
import { download, version } from "@/content/site";
import { SectionLabel, CoffeeCard, StarCard } from "@/components/ui";
import { CopyCommand } from "@/components/CopyCommand";
import { Reveal } from "@/components/motion";
import { CodeTitle } from "@/components/code";

export const metadata: Metadata = {
  title: "Download",
  description: `Download Kairo for Ubuntu 24.04 or newer with GNOME. A free, lightweight Linux desktop toolkit, 19 tools, ${download.size}, runs locally.`,
  alternates: { canonical: "/download" },
};

const steps = [
  { t: "log out and back in", d: "GNOME loads Kairo's Shell extension at login. Once, and again only when an update changes the extension." },
  { t: "open kairo once", d: "From the app menu. This registers the shortcuts with GNOME." },
  { t: "turn on the extension", d: "In Kairo → Clipboard Manager. It powers clipboard history, flash-free capture and the overlays." },
];

export default function Download() {
  const store = download.kind === "store";
  return (
    <div className="mx-auto max-w-4xl px-4 sm:px-6">
      <header className="pb-12 pt-16 sm:pt-24">
        <SectionLabel n="00">download</SectionLabel>
        <CodeTitle as="h1" text="get kairo." sub="for ubuntu, free." className="text-4xl leading-tight sm:text-6xl" />
        <p className="mt-4 text-soft">Free. No account. Version {version}.</p>
      </header>

      <Reveal className="rounded-2xl border border-line bg-card p-6 sm:p-8">
        <div className="flex flex-col gap-6 sm:flex-row sm:items-center">
          <div className="flex-1">
            <p className="font-mono text-xs text-muted">{store ? "ubuntu app center" : download.file}</p>
            <p className="mt-1 text-2xl font-semibold">{store ? "Kairo in the App Center" : "Debian package"}</p>
            <p className="mt-1 font-mono text-xs text-faint">
              {download.size} · x86-64 · ubuntu 24.04+
            </p>
          </div>
          <a
            href={download.url}
            className="inline-flex items-center justify-center gap-2 rounded-full bg-ink px-6 py-3 font-mono text-sm font-semibold text-bg transition-transform hover:-translate-y-0.5"
          >
            ↓ {store ? "open in app center" : download.label}
          </a>
        </div>
        {!store && (
          <div className="mt-8">
            <p className="mb-3 font-mono text-xs text-muted">then, in the folder you downloaded it to:</p>
            <CopyCommand command={`sudo apt install ./${download.file}`} caret />
            <p className="mt-3 font-mono text-xs text-faint">
              when there&apos;s a new version, kairo tells you and ubuntu&apos;s software updater installs it.
            </p>
          </div>
        )}
      </Reveal>

      <section className="py-16">
        <SectionLabel n="01">after installing</SectionLabel>
        <ol className="grid gap-4 sm:grid-cols-3">
          {steps.map((s, i) => (
            <Reveal key={s.t} delay={i * 0.06} className="rounded-2xl border border-line p-6">
              <p className="font-mono text-xs text-iris">0{i + 1}</p>
              <h2 className="mt-2 font-semibold">{s.t}</h2>
              <p className="mt-2 text-sm leading-relaxed text-soft">{s.d}</p>
            </Reveal>
          ))}
        </ol>
      </section>

      <section className="pb-16">
        <SectionLabel n="02">requirements</SectionLabel>
        <dl className="grid gap-px overflow-hidden rounded-2xl border border-line bg-line font-mono text-sm sm:grid-cols-2">
          {[
            ["system", "Ubuntu 24.04 LTS or newer"],
            ["desktop", "GNOME 46+ on Wayland"],
            ["cpu", "x86-64"],
            ["disk", "about 86 MB installed"],
          ].map(([k, v]) => (
            <div key={k} className="bg-bg px-5 py-4">
              <dt className="text-xs text-faint">{k}</dt>
              <dd className="mt-1 text-soft">{v}</dd>
            </div>
          ))}
        </dl>
        <p className="mt-4 text-sm text-muted">
          Why only this setup? See <Link href="/#faq" className="underline hover:text-ink">the first question on the home page</Link>.
        </p>
      </section>

      <section className="pb-16">
        <SectionLabel n="03">updating & removing</SectionLabel>
        <div className="space-y-3">
          <CopyCommand command={`sudo apt install ./${download.file}`} />
          <CopyCommand command="sudo apt remove kairo" />
        </div>
        <p className="mt-3 text-sm text-muted">Installing a newer .deb updates in place. Your settings stay in ~/.config/kairo.</p>
      </section>

      <div className="pb-24">
        <div className="grid gap-5"><StarCard /><CoffeeCard /></div>
      </div>
    </div>
  );
}
