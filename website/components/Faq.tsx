import { distroShare, surveyUrl } from "@/content/site";
import { Bars } from "./motion";

const faqs: { q: string; a: React.ReactNode }[] = [
  {
    q: "Why only Ubuntu with GNOME on Wayland?",
    a: (
      <>
        <p>
          Wayland, the modern Linux display system, deliberately stops apps from reading the screen, the clipboard or
          the pointer. That&apos;s good for security and hard for tools like Kairo. Kairo gets those abilities through a
          small GNOME Shell extension, and every other desktop (KDE, Sway, Hyprland) needs its own way in, built and
          tested separately.
        </p>
        <p className="mt-3">
          So Kairo starts where most people are. Ubuntu is the most used Linux distribution for personal use, and it
          ships GNOME on Wayland out of the box:
        </p>
        <div className="mt-5 max-w-lg">
          <Bars rows={distroShare} unit="%" highlight="Ubuntu" />
        </div>
        <p className="mt-3 font-mono text-[11px] text-faint">
          personal use, <a href={surveyUrl} className="underline hover:text-muted" target="_blank" rel="noopener noreferrer">Stack Overflow Developer Survey 2025</a>
        </p>
        <p className="mt-3">Other Ubuntu-based GNOME desktops may work but aren&apos;t tested yet. KDE and wlroots are on the roadmap.</p>
      </>
    ),
  },
  {
    q: "Is it really free?",
    a: <p>Yes. No trial, no account, no ads. If you&apos;d like to support it, there&apos;s a coffee button.</p>,
  },
  {
    q: "How heavy is it?",
    a: <p>A 5 MB background service that idles at 0% CPU. The window process starts on your first shortcut and exits a few minutes after your last.</p>,
  },
  {
    q: "Why do I have to log out after installing?",
    a: <p>GNOME only loads new Shell extensions at login on Wayland. It&apos;s a one-time step, and again only when an update changes the extension.</p>,
  },
  {
    q: "Does anything leave my computer?",
    a: <p>No. OCR, voice typing, clipboard history and Screen Time stay local. Kairo only goes online for two things you start yourself: downloading the voice model once (from Hugging Face, checked against a pinned checksum) and the Notch&apos;s speed test.</p>,
  },
  {
    q: "Can I change the shortcuts?",
    a: <p>Every one, in the hub. Kairo warns you if a shortcut clashes with GNOME&apos;s or one of your own.</p>,
  },
  {
    q: "How do I uninstall it?",
    a: <p><code className="font-mono text-soft">sudo apt remove kairo</code>. Your settings stay in ~/.config/kairo if you reinstall later.</p>,
  },
];

export function Faq() {
  return (
    <div className="divide-y divide-line border-y border-line">
      {faqs.map((f, i) => (
        <details key={f.q} className="group py-5" open={i === 0}>
          <summary className="flex cursor-pointer list-none items-center justify-between gap-4 text-lg font-medium [&::-webkit-details-marker]:hidden">
            {f.q}
            <span className="font-mono text-muted transition-transform group-open:rotate-45" aria-hidden>
              +
            </span>
          </summary>
          <div className="mt-3 max-w-3xl text-[15px] leading-relaxed text-soft">{f.a}</div>
        </details>
      ))}
    </div>
  );
}
