import { readFileSync } from "node:fs";
import { resolveConfig } from "vite";
import { expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

// Android tells apart a page its WebView is too old for (WebViewRules in Rules.kt). The limit is
// the browser Vite builds for, which moves with Vite: the README once stayed four versions behind.
it("android_explains_every_webview_the_page_is_not_built_for", async () => {
  // Vite's own default: loading the whole configuration takes seconds, and it names no other.
  expect(read("../../vite.config.js")).not.toMatch(/\btarget\b/);
  const { build } = await resolveConfig({ configFile: false }, "build");
  const chrome = [build.target || []].flat().find((t) => t.startsWith("chrome"));
  const rules = read("../../../../apps/android/src-tauri/gen/android/app/src/main/java/app/tutio/android/Rules.kt");
  expect(`chrome${rules.match(/MIN_MAJOR = (\d+)/)?.[1]}`).toBe(chrome);
});
