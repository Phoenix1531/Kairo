import type { Metadata } from "next";
import { SectionLabel, CoffeeCard } from "@/components/ui";
import { Reveal } from "@/components/motion";
import { CodeTitle } from "@/components/code";

export const metadata: Metadata = {
  title: "About",
  description: "Why Kairo exists: a free, offline-first Linux desktop toolkit built with Rust, small, fast, local tools, built with care.",
  alternates: { canonical: "/about" },
};

const principles = [
  { t: "local.", d: "Your screen, clipboard and habits are yours. Kairo works offline and sends nothing anywhere." },
  { t: "light.", d: "A few megabytes in the background, nothing while idle. Tools open fast and leave when you're done." },
  { t: "honest.", d: "It says what it can't do yet, warns before it removes anything, and never pretends a guess is a fact." },
];

export default function About() {
  return (
    <div className="mx-auto max-w-4xl px-4 sm:px-6">
      <header className="pb-12 pt-16 sm:pt-24">
        <SectionLabel n="00">about</SectionLabel>
        <CodeTitle as="h1" text="small tools," sub="built with care." className="text-4xl leading-tight sm:text-6xl" />
      </header>

      {/* TODO(launch): replace with the founder's own words. */}
      <Reveal className="space-y-5 text-lg leading-relaxed text-soft">
        <p>
          Kairo started as a simple question: why does Windows have PowerToys and Linux doesn&apos;t? The clipboard
          history, the color picker, the &ldquo;copy the text in this screenshot&rdquo; button. Small things you reach
          for twenty times a day.
        </p>
        <p>
          Wayland made them hard to build. It protects your screen and clipboard from every app, which is right, and
          leaves tools like these without a way in. Kairo found one, one desktop at a time, starting with the most used:
          Ubuntu with GNOME.
        </p>
        <p>Then it kept going, with tools Linux was missing altogether: an app manager that finds what removed apps left behind, a notch for your clock, drawing over a live screen.</p>
      </Reveal>

      <section className="py-20">
        <SectionLabel n="01">how it&apos;s built</SectionLabel>
        <div className="grid gap-4 sm:grid-cols-3">
          {principles.map((p, i) => (
            <Reveal key={p.t} delay={i * 0.06} className="rounded-2xl border border-line p-6">
              <h2 className="text-xl font-semibold">{p.t}</h2>
              <p className="mt-2 text-sm leading-relaxed text-soft">{p.d}</p>
            </Reveal>
          ))}
        </div>
      </section>

      <section className="pb-16">
        <SectionLabel n="02">say hello</SectionLabel>
        <p className="text-soft">
          Found a bug, want a utility, or just want to say it works?{" "}
          {/* TODO(launch): contact address. */}
          <a href="mailto:arjun@getkairo.tech" className="text-ink underline decoration-iris underline-offset-4">
            arjun@getkairo.tech
          </a>
        </p>
      </section>

      <div className="pb-24">
        <CoffeeCard />
      </div>
    </div>
  );
}
