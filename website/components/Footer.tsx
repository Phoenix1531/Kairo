import Image from "next/image";
import Link from "next/link";
import { coffeeUrl, repoUrl, version } from "@/content/site";

export function Footer() {
  return (
    <footer className="border-t border-line">
      <div className="mx-auto flex max-w-[1440px] flex-col gap-6 px-4 py-10 font-mono text-xs text-muted sm:flex-row sm:items-center sm:px-6">
        <div className="flex items-center gap-2">
          <Image src="/logo.svg" alt="" width={18} height={18} />
          <span className="text-soft">kairo {version}</span>
          <span>· made for ubuntu · runs locally</span>
        </div>
        <ul className="flex flex-wrap items-center gap-x-5 gap-y-2 sm:ml-auto">
          <li><Link href="/features" className="hover:text-ink">features</Link></li>
          <li><Link href="/download" className="hover:text-ink">download</Link></li>
          <li><Link href="/about" className="hover:text-ink">about</Link></li>
          <li>
            <a href={repoUrl} target="_blank" rel="noopener noreferrer" className="inline-flex items-center gap-1.5 hover:text-ink">
              <span aria-hidden className="text-[#facc15]">★</span> github
            </a>
          </li>
          <li>
            <a href={coffeeUrl} target="_blank" rel="noopener noreferrer" className="inline-flex items-center gap-1.5 hover:text-ink">
              <span aria-hidden>☕</span> coffee
            </a>
          </li>
        </ul>
      </div>
    </footer>
  );
}
