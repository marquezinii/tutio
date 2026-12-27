// CI's path filters (the `filters: |` block of the `changes` job in .github/workflows/ci.yml),
// for the tests that check a job runs when a file it depends on changes: architecture.test.mjs,
// model.test.mjs and release-plan.test.mjs. Read as text (no YAML library: these tests run
// before `pnpm install` in CI).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

/**
 * The globs of one filter (`name:` under `filters: |`), comments left out and `*shared`
 * replaced by the anchored `shared` list.
 */
export function ciFilter(name) {
  const lines = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8").split(/\r?\n/);
  const start = lines.findIndex(
    (l) => l.startsWith("            ") && (l.trim() === `${name}:` || l.trim().startsWith(`${name}: &`)),
  );
  assert.ok(start >= 0, `no ${name} filter in ci.yml`);
  const globs = [];
  for (const l of lines.slice(start + 1)) {
    if (/^\s+#/.test(l)) continue;
    const m = l.match(/^\s+- (.+)$/);
    if (!m) break;
    globs.push(m[1].trim());
  }
  return globs.flatMap((g) => (g === "*shared" ? ciFilter("shared") : [g]));
}

/** Whether a paths-filter glob matches `path` (`**` any folders, `*` one name). */
export function globMatches(glob, path) {
  const re = glob
    .split("**")
    .map((part) => part.split("*").map((s) => s.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join("[^/]*"))
    .join(".*");
  return new RegExp(`^${re}$`).test(path);
}
