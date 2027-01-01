import Image from "next/image";
import { LoopVideo } from "./motion";

/** A screenshot in a quiet window frame, a looping clip when `video` is set, or a film with sound and controls when `film` is. */
export function Shot({ src, alt, priority = false, video, film }: { src: string; alt: string; priority?: boolean; video?: string; film?: string }) {
  return (
    <figure className="overflow-hidden rounded-xl border border-line bg-card shadow-[0_30px_80px_-30px_rgba(167,139,250,0.25)]">
      <div className="flex items-center gap-1.5 border-b border-line px-3 py-2" aria-hidden>
        <span className="h-2.5 w-2.5 rounded-full bg-faint/50" />
        <span className="h-2.5 w-2.5 rounded-full bg-faint/50" />
        <span className="h-2.5 w-2.5 rounded-full bg-faint/50" />
      </div>
      {film ? (
        <video src={film} poster={src} aria-label={alt} width={1920} height={1080} controls playsInline preload="metadata" className="block h-auto w-full">
          <track kind="captions" src={film.replace(/\.mp4$/, ".vtt")} srcLang="en" label="English" />
        </video>
      ) : video ? (
        <LoopVideo src={video} poster={video.replace(/\.mp4$/, ".webp")} label={alt} className="block h-auto w-full" />
      ) : (
        <Image src={src} alt={alt} width={1200} height={750} priority={priority} className="mx-auto h-auto max-h-[540px] w-auto max-w-full" sizes="(min-width: 1024px) 560px, 100vw" />
      )}
    </figure>
  );
}
