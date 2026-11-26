import Image from "next/image";

/** A screenshot in a quiet window frame. */
export function Shot({ src, alt, priority = false }: { src: string; alt: string; priority?: boolean }) {
  return (
    <figure className="overflow-hidden rounded-xl border border-line bg-card shadow-[0_30px_80px_-30px_rgba(167,139,250,0.25)]">
      <div className="flex items-center gap-1.5 border-b border-line px-3 py-2" aria-hidden>
        <span className="h-2.5 w-2.5 rounded-full bg-faint/50" />
        <span className="h-2.5 w-2.5 rounded-full bg-faint/50" />
        <span className="h-2.5 w-2.5 rounded-full bg-faint/50" />
      </div>
      <Image src={src} alt={alt} width={1200} height={750} priority={priority} className="mx-auto h-auto max-h-[540px] w-auto max-w-full" sizes="(min-width: 1024px) 560px, 100vw" />
    </figure>
  );
}
