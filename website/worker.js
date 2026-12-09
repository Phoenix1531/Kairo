/**
 * Cloudflare Worker serving Kairo website static export
 * Serves all files from the ./out/ directory, handling all asset paths
 */

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const pathname = url.pathname;
    
    // Root route -> index.html
    if (pathname === '/' || pathname === '/index.html') {
      return fetch(new Request('./out/index.html', {
        headers: { 'Accept': request.headers.get('accept') || '' }
      }));
    }
    
    // Let the worker serve ANY path from the ./out/ directory
    // This handles: /index.html, /about.html, /shots/*.webp, /logo3d/*.webp, etc.
    let filePath = pathname === '/' ? 'index.html' : pathname.slice(1);
    
    // Security: prevent path traversal
    if (filePath.includes('..') || filePath.startsWith('/') || filePath.includes('..')) {
      return new Response('Forbidden', { status: 403 });
    }
    
    // Ensure file has extension or add .html
    if (!filePath.includes('.')) {
      filePath += '.html';
    }
    
    const filePathFull = `./out/${filePath}`;
    
    try {
      const fileResponse = await fetch(new Request(filePathFull, {
        headers: { 'Accept': request.headers.get('accept') || '' }
      }));
      
      if (fileResponse.ok) {
        // Add cache headers for better performance
        const newResp = new Response(fileResponse.body, fileResponse);
        newResp.headers.set('Cache-Control', 'public, max-age=3600');
        return newResp;
      }
      
      // If not found and it's an image request, try with leading slash removed
      if (pathname.startsWith('/')) {
        // Try without the leading slash for fallback
        const altPath = filePathFull.replace('./out/', '');
        return new Response('Not Found', { status: 404 });
      }
      
    } catch (e) {
      // File not found or error
    }
    
    // Default 404 page from out/
    return new Response('Not Found', { status: 404 });
  }
};