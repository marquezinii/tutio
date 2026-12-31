// The domain model's numbers that more than one layer repeats (docs/domain-model.md): the
// interface, the core and the sync server's schema each keep a copy, and a change to one must
// change the others. CI's tooling job runs this whenever a file it reads changes.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { ciFilter, globMatches } from "./ci-filters.mjs";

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

const ANDROID_RULES = "apps/android/src-tauri/gen/android/app/src/main/java/app/tutio/android/Rules.kt";

const READ_HERE = [
  "packages/ui/src/lib/episodes.ts",
  "packages/ui/src/lib/playback.svelte.ts",
  "packages/ui/src/lib/watchlist.ts",
  "packages/ui/src/lib/localize.svelte.ts",
  "packages/ui/src/lib/player/failover.ts",
  "crates/tutio-core/src/tmdb_service.rs",
  "crates/tutio-core/src/store/model.rs",
  "crates/tutio-core/src/store/mod.rs",
  "crates/tutio-core/src/store/household.rs",
  "crates/tutio-core/src/store/lists.rs",
  "crates/tutio-core/src/store/library.rs",
  "crates/tutio-core/src/autopick/mod.rs",
  "crates/tutio-core/src/autopick/looks.rs",
  "crates/tutio-core/src/subtitles.rs",
  ANDROID_RULES,
  ...MIGRATIONS,
];

test("a video is finished at the same share in the interface and the core", () => {
  const ui = one("packages/ui/src/lib/episodes.ts", /export const FINISHED = ([\d.]+);/);
  const core = one("crates/tutio-core/src/store/model.rs", /pub const FINISHED_AT: f64 = ([\d.]+);/);
  assert.equal(Number(ui), Number(core), "FINISHED (interface) differs from FINISHED_AT (core)");
});

test("a source at the ready holds as long as what was seen of its file", () => {
  const ui = one("packages/ui/src/lib/player/failover.ts", /export const READY_FOR_MS = (\d+) \* 60_000;/);
  const core = one("crates/tutio-core/src/autopick/looks.rs", /const HOLDS: Duration = Duration::from_secs\((\d+) \* 60\);/);
  assert.equal(ui, core, "READY_FOR_MS (interface) differs from HOLDS (core), in minutes");
});

test("a list of titles is read as far as the core takes it", () => {
  const ui = one("packages/ui/src/lib/watchlist.ts", /export const MAX_ITEMS = ([\d_]+);/).replaceAll("_", "");
  const core = one("crates/tutio-core/src/store/library.rs", /pub const MAX_IMPORTED: usize = ([\d_]+);/).replaceAll("_", "");
  assert.equal(Number(ui), Number(core), "MAX_ITEMS (interface) differs from MAX_IMPORTED (core)");
});

test("Android has room for every subtitle a film can get", () => {
  // The stream's own and the subtitle add-ons', each ranked and cut by the core.
  const core = one("crates/tutio-core/src/subtitles.rs", /pub const MAX_ADDON_SUBTITLES: usize = (\d+);/);
  const slots = one(ANDROID_RULES, /const val SLOTS = (\d+)/);
  assert.equal(Number(slots), 2 * Number(core), "SideRules.SLOTS (Android) isn't twice MAX_ADDON_SUBTITLES (core)");
});

test("the server keeps as many profiles as the core allows", () => {
  const core = one("crates/tutio-core/src/store/mod.rs", /pub const MAX_PROFILES: usize = (\d+);/);
  const server = latest(/create trigger profiles_cap after insert on public\.profiles\s+referencing[^;]*?tutio_row_cap_batch\((\d+),/g);
  assert.equal(server, core, "the server's live-profile cap differs from MAX_PROFILES");
});

test("the core's sync caps on seen marks and positions are the server's", () => {
  // An import from Trakt or SIMKL stops short of them (R-TRK-4): a stale copy here would let it
  // fill the account past what the server takes.
  for (const [core, table] of [
    ["MAX_CLOUD_SEEN_MARKS", "watched"],
    ["MAX_CLOUD_PROGRESS", "progress"],
  ]) {
    const mine = one("crates/tutio-core/src/store/mod.rs", new RegExp(`pub const ${core}: usize = (\\d+);`));
    const server = latest(
      new RegExp(`create trigger ${table}_cap after insert on public\\.${table}\\s+referencing[^;]*?tutio_row_cap_batch\\((\\d+),`, "g"),
    );
    assert.equal(server, mine, `the server's ${table} cap differs from ${core}`);
  }
});

test("the interface asks for as many titles per call as the core asks TMDB about at once", () => {
  const ui = one("packages/ui/src/lib/localize.svelte.ts", /const BATCH = (\d+);/);
  const core = one("crates/tutio-core/src/tmdb_service.rs", /pub const PARALLEL: usize = (\d+);/);
  assert.equal(ui, core, "BATCH (interface) differs from PARALLEL (core): the first cards wait for more rounds");
});

test("a profile name fits the server's column", () => {
  const core = one("crates/tutio-core/src/store/household.rs", /pub const MAX_PROFILE_NAME: usize = (\d+);/);
  const server = latest(/name\s+text not null check \(char_length\(name\) between 1 and (\d+)\)/g);
  assert.equal(server, core, "the server's profile name limit differs from MAX_PROFILE_NAME");
});

test("the server keeps as many lists and list titles as the core allows every profile", () => {
  const profiles = Number(one("crates/tutio-core/src/store/mod.rs", /pub const MAX_PROFILES: usize = (\d+);/));
  const lists = Number(one("crates/tutio-core/src/store/lists.rs", /pub const MAX_LISTS: usize = (\d+);/));
  const items = Number(one("crates/tutio-core/src/store/lists.rs", /pub const MAX_LIST_ITEMS: usize = (\d+);/));
  const name = Number(one("crates/tutio-core/src/store/lists.rs", /pub const MAX_LIST_NAME: usize = (\d+);/));
  const serverLists = latest(/create trigger lists_cap after insert on public\.lists\s+referencing[^;]*?tutio_row_cap_batch\((\d+),/g);
  const serverItems = latest(/create trigger list_items_cap after insert on public\.list_items\s+referencing[^;]*?tutio_row_cap_batch\((\d+),/g);
  const serverName = latest(/create table public\.lists \([^;]*?name\s+text not null check \(char_length\(name\) <= (\d+)\)/g);
  assert.equal(Number(serverLists), lists * profiles, "lists: server cap != MAX_LISTS x MAX_PROFILES");
  assert.equal(Number(serverItems), items * profiles, "list titles: server cap != MAX_LIST_ITEMS x MAX_PROFILES");
  assert.ok(Number(serverName) >= name, "a list name may not fit the server's column");
});

test("a torrent without a file index gets the same key in the interface and the core", () => {
  // The player's list of sources already tried compares keys made on both sides.
  const ui = one("packages/ui/src/lib/playback.svelte.ts", /\$\{s\.fileIdx \?\? (\d+)\}/);
  const core = one("crates/tutio-core/src/autopick/mod.rs", /file_idx\.unwrap_or\((u32::MAX)\)/);
  assert.equal(core, "u32::MAX");
  assert.equal(Number(ui), 2 ** 32 - 1, "the interface's stand-in index is not u32::MAX");
});

test("ci runs these checks when a file they read changes", () => {
  const globs = ciFilter("tooling");
  const missing = READ_HERE.filter((p) => !globs.some((g) => globMatches(g, p)));
  assert.deepEqual(missing, [], `the tooling filter misses ${missing.join(", ")}`);
});
