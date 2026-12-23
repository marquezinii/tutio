// @ts-nocheck a plain script: the interface's type check only reaches it through e2e/pwa.spec.ts
// Serves apps/web/dist on http://localhost:4174 the way app.tutio.online does: files as they
// are, any other address gets index.html (the interface's own routes). For checking a build
// locally (`node apps/web/build.mjs`, then this); the real host is site/app (wrangler).
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
};

/** A server for the build in `dir` (packages/ui/e2e/pwa.spec.ts serves small ones with it). */
export function serve(dir) {
  const dist = resolve(dir);
  return createServer((req, res) => {
    let path;
    try {
      path = normalize(decodeURIComponent(new URL(req.url ?? "/", "http://x").pathname)).replace(/^([\\/])+/, "");
    } catch {
      res.writeHead(400, { "content-type": "text/plain; charset=utf-8" });
      res.end("Bad Request");
      return;
    }
    let file = join(dist, path);
    const inside = file === dist || file.startsWith(dist + sep);
    if (!inside || !existsSync(file) || statSync(file).isDirectory()) file = join(dist, "index.html");
    const stream = createReadStream(file);
    stream.on("error", () => {
      if (!res.headersSent) res.writeHead(404, { "content-type": "text/plain; charset=utf-8" });
      res.end("Not Found");
    });
    stream.on("open", () => {
      res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream", "cache-control": "no-store" });
      stream.pipe(res);
    });
  });
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const port = Number(process.env.PORT || 4174);
  serve(join(dirname(fileURLToPath(import.meta.url)), "dist")).listen(port, () => console.log(`http://localhost:${port}`));
}
