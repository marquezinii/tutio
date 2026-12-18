import { describe, expect, it } from "vitest";
import config from "../../vite.config.js?raw";

// Every Tauri API module the interface imports must be pre-bundled by Vite (optimizeDeps in
// vite.config.js). One left out and imported only by a lazily loaded page is found late on a
// cold cache (a fresh clone, CI), and Vite reloads the page mid-run: the e2e flows break.
const sources = import.meta.glob("/src/**/*.{ts,svelte}", { query: "?raw", import: "default", eager: true });

describe("tauri api pre-bundling", () => {
  it("every_imported_tauri_module_is_pre_bundled", () => {
    const imported = new Set<string>();
    for (const [file, src] of Object.entries(sources)) {
      if (file.endsWith(".test.ts")) continue;
      for (const m of (src as string).matchAll(/["'](@tauri-apps\/api(?:\/[\w-]+)*)["']/g)) imported.add(m[1]);
    }
    expect(imported.size).toBeGreaterThan(0);
    const block = config.match(/optimizeDeps:\s*\{[\s\S]*?include:\s*\[([\s\S]*?)\]/)?.[1] ?? "";
    const included = new Set([...block.matchAll(/["']([^"']+)["']/g)].map((m) => m[1]));
    expect([...imported].filter((m) => !included.has(m)).sort()).toEqual([]);
  });
});
