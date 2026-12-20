// The domain model's numbers that more than one layer repeats (docs/domain-model.md): the
// interface, the core and the sync server's schema each keep a copy, and a change to one must
// change the others. CI's tooling job runs this whenever a file it reads changes.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

/** The one value `re` captures in `path`, or a failure naming what is missing. */
function one(path, re) {
  const m = read(path).match(re);
  assert.ok(m, `${re} not found in ${path}`);
  return m[1];
}

/** The server's migrations, oldest first (their names start with the date). */
const MIGRATIONS = readdirSync(new URL("../supabase/migrations/", import.meta.url))
  .filter((f) => f.endsWith(".sql"))
  .sort()
  .map((f) => `supabase/migrations/${f}`);

/** The last value `re` captures across the migrations: what the server enforces today. */
function latest(re) {
  let found;
  for (const path of MIGRATIONS) {
    for (const m of read(path).matchAll(re)) found = m[1];
  }
  assert.ok(found, `${re} not found in supabase/migrations`);
  return found;
}

const READ_HERE = [
  "packages/ui/src/lib/episodes.ts",
  "packages/ui/src/lib/playback.svelte.ts",
  "crates/tutio-core/src/store/model.rs",
  "crates/tutio-core/src/store/mod.rs",
  "crates/tutio-core/src/store/household.rs",
  "crates/tutio-core/src/autopick/mod.rs",
  ...MIGRATIONS,
];

test("a video is finished at the same share in the interface and the core", () => {
  const ui = one("packages/ui/src/lib/episodes.ts", /export const FINISHED = ([\d.]+);/);
  const core = one("crates/tutio-core/src/store/model.rs", /pub const FINISHED_AT: f64 = ([\d.]+);/);
  assert.equal(Number(ui), Number(core), "FINISHED (interface) differs from FINISHED_AT (core)");
});

test("the server keeps as many profiles as the core allows", () => {
  const core = one("crates/tutio-core/src/store/mod.rs", /pub const MAX_PROFILES: usize = (\d+);/);
  const server = latest(/create trigger profiles_cap after insert on public\.profiles\s+referencing[^;]*?tutio_row_cap_batch\((\d+),/g);
  assert.equal(server, core, "the server's live-profile cap differs from MAX_PROFILES");
});

test("a profile name fits the server's column", () => {
  const core = one("crates/tutio-core/src/store/household.rs", /pub const MAX_PROFILE_NAME: usize = (\d+);/);
  const server = latest(/name\s+text not null check \(char_length\(name\) between 1 and (\d+)\)/g);
  assert.equal(server, core, "the server's profile name limit differs from MAX_PROFILE_NAME");
});

test("a torrent without a file index gets the same key in the interface and the core", () => {
  // The player's list of sources already tried compares keys made on both sides.
  const ui = one("packages/ui/src/lib/playback.svelte.ts", /\$\{s\.fileIdx \?\? (\d+)\}/);
  const core = one("crates/tutio-core/src/autopick/mod.rs", /file_idx\.unwrap_or\((u32::MAX)\)/);
  assert.equal(core, "u32::MAX");
  assert.equal(Number(ui), 2 ** 32 - 1, "the interface's stand-in index is not u32::MAX");
});

test("ci runs these checks when a file they read changes", () => {
  const lines = read(".github/workflows/ci.yml").split(/\r?\n/);
  const start = lines.findIndex((l) => l.trim() === "tooling:");
  assert.ok(start >= 0, "no tooling filter in ci.yml");
  const globs = [];
  for (const l of lines.slice(start + 1)) {
    if (/^\s+#/.test(l)) continue;
    const m = l.match(/^\s+- (.+)$/);
    if (!m) break;
    globs.push(m[1].trim());
  }
  const matches = (glob, path) =>
    new RegExp(
      `^${glob
        .split("**")
        .map((part) => part.split("*").map((s) => s.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join("[^/]*"))
        .join(".*")}$`,
    ).test(path);
  const missing = READ_HERE.filter((p) => !globs.some((g) => matches(g, p)));
  assert.deepEqual(missing, [], `the tooling filter misses ${missing.join(", ")}`);
});
