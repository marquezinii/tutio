import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolveConfig } from "vite";
import { expect, it } from "vitest";

// Android tells apart a page its WebView is too old for (WebViewRules in Rules.kt). The limit is
// the browser Vite builds for, which moves with Vite: the README once stayed four versions behind.
it("android_explains_every_webview_the_page_is_not_built_for", async () => {
  const { build } = await resolveConfig({ root: fileURLToPath(new URL("../../", import.meta.url)) }, "build");
  const chrome = [build.target || []].flat().find((t) => t.startsWith("chrome"));
  const kotlin = "../../../../apps/android/src-tauri/gen/android/app/src/main/java/app/tutio/android/Rules.kt";
  const rules = readFileSync(new URL(kotlin, import.meta.url), "utf8");
  expect(`chrome${rules.match(/MIN_MAJOR = (\d+)/)?.[1]}`).toBe(chrome);
});
