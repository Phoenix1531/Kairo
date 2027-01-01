/**
 * Cloudflare Worker for the Kairo static site.
 *
 * Static assets live in ./out and are exposed to this Worker through the
 * `ASSETS` binding (see wrangler.toml). The default asset handler already
 * serves files and maps clean URLs to their .html file, so this Worker only
 * needs to fall through to it.
 *
 * The previous version called `fetch(new Request('./out/index.html'))`, which
 * does nothing in Workers (a relative path is not a fetchable URL), and never
 * declared the assets binding, so it could not serve files. Using
 * `env.ASSETS.fetch(request)` is the supported way.
 */

/** Part of a video. The asset handler only sends whole files, while the cache
 *  answers Range requests (206), so the file goes through the cache. */
async function range(request, env, url) {
  const asset = await env.ASSETS.fetch(new Request(url));
  if (!asset.ok) return asset;
  // By ETag: a new version of the file is a new entry.
  const key = `${url.origin}${url.pathname}?${encodeURIComponent(asset.headers.get("ETag") ?? "")}`;
  const ask = () => caches.default.match(new Request(key, { headers: { Range: request.headers.get("Range") } }));
  const hit = await ask();
  if (hit) {
    await asset.body?.cancel();
    return hit;
  }
  const headers = new Headers(asset.headers);
  headers.set("Cache-Control", "public, max-age=86400");
  headers.set("Accept-Ranges", "bytes");
  await caches.default.put(key, new Response(asset.body, { headers }));
  return ask();
}

const worker = {
  async fetch(request, env) {
    const url = new URL(request.url);

    // Directory-style root -> index.html (the asset handler does this too,
    // but being explicit avoids a redirect loop on some edge cases).
    if (url.pathname === "/") {
      url.pathname = "/index.html";
      return env.ASSETS.fetch(new Request(url, request));
    }

    if (url.pathname.endsWith(".mp4") && request.headers.has("Range")) {
      const part = await range(request, env, url);
      if (part) return part;
    }

    // Everything else (html, images, fonts, chunks) is served by the assets
    // handler, which also applies the 404 page from not_found_handling.
    return env.ASSETS.fetch(request);
  },
};

export default worker;
