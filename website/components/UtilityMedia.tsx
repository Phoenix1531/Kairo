import Image from "next/image";
import type { Utility } from "@/content/utilities";
import { Shot } from "./Shot";
import { Slideshow } from "./Slideshow";

/** A utility's picture: its slideshow, its clip, or its screenshot. */
export function UtilityMedia({ u }: { u: Utility }) {
  if (u.slides) return <Slideshow slides={u.slides} label={u.name} />;
  return u.shot ? <Shot src={u.shot} alt={`${u.name} in Kairo`} video={u.effects?.[0].video} /> : null;
}

/** The cards under a utility, such as the other cats. */
export function Gallery({ u }: { u: Utility }) {
  if (!u.gallery) return null;
  return (
    <ul className="order-last grid gap-4 sm:grid-cols-3 md:col-span-2 lg:col-span-2">
      {u.gallery.map((g) => (
        <li key={g.name} className="flex gap-4 rounded-2xl border border-line bg-card p-4">
          <Image src={g.img} alt={`${g.name}, ${g.title}`} width={64} height={64} className="h-16 w-16 shrink-0 [image-rendering:pixelated]" />
          <div>
            <p className="font-mono text-sm font-bold">{g.name.toLowerCase()}</p>
            <p className="font-mono text-[11px] text-iris">{g.title}</p>
            <p className="mt-1.5 text-sm leading-relaxed text-soft">{g.line}</p>
          </div>
        </li>
      ))}
    </ul>
  );
}
