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

const worker = {
  async fetch(request, env) {
    const url = new URL(request.url);

    // Directory-style root -> index.html (the asset handler does this too,
    // but being explicit avoids a redirect loop on some edge cases).
    if (url.pathname === "/") {
      url.pathname = "/index.html";
      return env.ASSETS.fetch(new Request(url, request));
    }

    // Everything else (html, images, fonts, chunks) is served by the assets
    // handler, which also applies the 404 page from not_found_handling.
    return env.ASSETS.fetch(request);
  },
};

export default worker;
