// The contract between the Rust commands and the interface (command-types.mjs): the generated
// types are up to date, and the generator reads what it knows and stops at what it doesn't.
// Run: node --test scripts/command-types.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { ciFilter, globMatches } from "./ci-filters.mjs";
import { OUTPUT, SOURCES, current, generate, sources } from "./command-types.mjs";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8").replaceAll("\r\n", "\n");

/** The generated lines for one Rust file, without the header. */
const from = (rust, more = {}) => generate({ "crates/x/src/commands.rs": rust, ...more });

test("the generated types are what the Rust sources say today", () => {
  assert.ok(read(OUTPUT) === current(), `${OUTPUT} is out of date: run node scripts/command-types.mjs`);
});

test("arguments and answers keep what serde does to them", () => {
  const ts = from(`
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Row {
        pub full_name: String,
        /// A comment, with a comma and a { brace.
        pub year: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub note: Option<String>,
        #[serde(rename = "type")]
        pub kind: Kind,
        #[serde(skip)]
        secret: String,
    }
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Kind { Movie, Series }
    #[derive(Deserialize)]
    pub struct Wanted { #[serde(default)] some_ids: Vec<Option<String>> }

    #[tauri::command]
    pub async fn rows(state: Shared<'_>, wanted: Wanted, max_rows: Option<u32>) -> CmdResult<Vec<Row>> { todo!() }
    #[tauri::command]
    pub fn stop(app: AppHandle) {}
  `);
  assert.match(ts, /export type RowOut = \{ fullName: string; year: number \| null; note\?: string; type: KindOut \};/);
  assert.match(ts, /export type KindOut = "movie" \| "series";/);
  assert.match(ts, /export type WantedIn = \{ some_ids\?: \(string \| null\)\[\] \};/);
  assert.match(ts, /rows: \{ args: \{ wanted: WantedIn; maxRows\?: number \| null \}; ret: RowOut\[\] \};/);
  assert.match(ts, /stop: \{ args: void; ret: void \};/);
});

test("what comes after a file's tests is read, and a command it can't read stops it", () => {
  const ts = from(`
    #[cfg(test)]
    mod tests {
        fn odd() { let s = "}"; let c = '}'; }
        #[derive(Serialize)]
        struct OnlyHere { a: Unknown }
    }
    #[tauri::command]
    pub fn late(a: bool) {}
  `);
  assert.match(ts, /late: \{ args: \{ a: boolean \}; ret: void \};/);
  assert.doesNotMatch(ts, /OnlyHere/);
  assert.throws(() => from("#[tauri::command]\nfn hidden() {}"), /1 commands written, 0 read/);
  assert.throws(() => from("#[cfg(windows)]\n#[tauri::command]\npub fn here() {}"), /cfg/);
  assert.throws(() => from("#[tauri::command]\n#[cfg(windows)]\npub fn here() {}"), /cfg/);
});

test("a tagged enum is a union the interface can tell apart", () => {
  const ts = from(`
    #[derive(Serialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Event { AllDone, Failed { why: String } }
    #[tauri::command]
    pub fn events(channel: Channel<Event>) {}
  `);
  assert.match(ts, /export type EventOut = \{ kind: "all_done" \} \| \{ kind: "failed"; why: string \};/);
  assert.match(ts, /events: \{ args: \{ channel: Channel<EventOut> \}; ret: void \};/);
});

test("what it can't read stops it instead of being guessed", () => {
  const command = "#[tauri::command]\npub fn one() -> Odd { todo!() }";
  assert.throws(() => from(command), /which Odd\?/);
  assert.throws(() => from(`#[derive(Serialize)]\npub struct Odd { #[serde(borrow)] a: String }\n${command}`), /borrow/);
  assert.throws(() => from(`#[derive(Serialize)]\n#[serde(rename_all = "kebab-case")]\npub enum Odd { A }\n${command}`), /kebab-case/);
  assert.throws(() => from(`#[derive(Serialize)]\npub enum Odd { A { b: String } }\n${command}`), /only tagged or untagged/);
  assert.throws(
    () => from(command, { "a.rs": "#[derive(Serialize)]\npub struct Odd {}", "b.rs": "#[derive(Serialize)]\npub struct Odd {}" }),
    /which Odd\? \(a\.rs, b\.rs\)/,
  );
  const odd = (field) => `#[derive(Serialize)]\npub struct Odd { ${field} }\n${command}`;
  assert.throws(() => from(odd('#[serde(with = "secs")] a: Date')), /serde\(with\)/);
  assert.throws(() => from(odd("#[cfg(windows)] a: String")), /#\[cfg\]/);
  assert.throws(() => from(odd("a: Result<String, u8>")), /which Result/);
  assert.throws(() => from('#[tauri::command(rename_all = "snake_case")]\npub fn one(a_b: u8) {}'), /rename_all/);
  // Written by hand here, so the one that derives it elsewhere isn't what the page gets.
  assert.throws(() => from(`pub struct Odd {}\n${command}`, { "a.rs": "#[derive(Serialize)]\npub struct Odd {}" }), /which Odd\?/);
});

test("a name means what the file that uses it says", () => {
  const rows = {
    "crates/x/src/other.rs": "#[derive(Serialize)]\npub struct Row { there: u8 }",
    "crates/x/src/third.rs": "#[derive(Serialize)]\npub struct Line { third: u8 }",
  };
  const here = "#[derive(Serialize)]\npub struct Row { here: u8 }\n#[tauri::command]\n";
  assert.match(from(`${here}pub fn one() -> Row {}`, rows), /RowOut = \{ here: number \}/);
  assert.match(from(`${here}pub fn one() -> other::Row {}`, rows), /RowOut = \{ there: number \}/);
  const renamed = "use crate::other::Row as Line;\n#[tauri::command]\npub fn one() -> Line {}";
  assert.match(from(renamed, rows), /RowOut = \{ there: number \}/);
});

test("a type read through another takes what the other does", () => {
  const ts = from(`
    #[derive(Serialize, Deserialize)]
    #[serde(from = "Raw")]
    pub struct Row { a: u8 }
    #[derive(Deserialize)]
    struct Raw { #[serde(default)] b: String }
    #[tauri::command]
    pub fn one(row: Row) -> Row {}
  `);
  assert.match(ts, /RowIn = RawIn;/);
  assert.match(ts, /RawIn = \{ b\?: string \};/);
  assert.match(ts, /RowOut = \{ a: number \};/);
});

// The browser's worker answers the same commands with types of its own (it can't use the shell's,
// which come with Tauri) and takes each argument by name.
test("the browser answers with the apps' shapes and asks for the apps' arguments", () => {
  const WEB = "crates/tutio-web/src";
  const web = sources([WEB]);
  const probe = (file, name) => `${web[file]}\n#[tauri::command]\npub fn probe() -> ${name} {}`;
  const core = sources(["crates/tutio-core/src"]);
  const rust = read(OUTPUT);
  const shape = (ts, name) => ts.match(new RegExp(`^export type ${name}Out = .*$`, "m"))?.[0];
  const own = [];
  let copies = 0;
  for (const [file, text] of Object.entries(web)) {
    for (const [, name] of text.matchAll(/#\[derive\([^)]*\bSerialize\b[^)]*\)\]\s*(?:#\[[^\]]*\]\s*)*pub\(crate\) struct (\w+)/g)) {
      const theirs = shape(rust, name);
      if (!theirs) own.push(name);
      else {
        assert.equal(shape(generate({ ...core, [file]: probe(file, name) }), name), theirs, `${file} ${name}`);
        copies++;
      }
    }
  }
  assert.ok(copies >= 4, `only ${copies} read`);
  assert.deepEqual(own.sort(), ["BackupFile", "WebSubtitle"], "what only the browser has");

  const taken = new Set([...rust.matchAll(/args: \{ (.*?) \}; ret:/g)].flatMap((m) => [...m[1].matchAll(/(\w+)\??:/g)].map((a) => a[1])));
  const asked = new Set(Object.values(web).flatMap((t) => [...t.matchAll(/\barg(?:::<[^(]*>)?\(&?\w+, "(\w+)"\)/g)].map((m) => m[1])));
  assert.ok(asked.size > 30, `only ${asked.size} read`);
  // Those of the commands only the browser has (`web_streams`, `web_sound`…).
  const webOnly = ["caps", "channel", "fileName", "mode", "streamSubtitles"];
  assert.deepEqual([...asked].filter((a) => !taken.has(a)).sort(), webOnly, "arguments no command has");
});

test("every reason Android gives for holding an update is one Rust reads", () => {
  // `Updates.blocked` (Kotlin) says it as text and `Blocked` (Rust) reads it: a word Rust doesn't
  // know would show as an update about to install by itself, and it never would.
  const kotlin = "apps/android/src-tauri/gen/android/app/src/main/java/app/tutio/android";
  const block = (path, start, end) => {
    const text = read(path);
    const at = text.indexOf(start);
    assert.ok(at >= 0, `${start} not found in ${path}`);
    return text.slice(at + start.length, text.indexOf(end, at));
  };
  const words = [
    block(`${kotlin}/UpdatePlugin.kt`, "fun blocked(ctx: Context): String? {", "\n  }"),
    block(`${kotlin}/Rules.kt`, "fun refusesQuietly(result: String?) =", "\n\n"),
  ].flatMap((code) => [...code.matchAll(/(getString\()?"(\w+)"/g)].filter((m) => !m[1]).map((m) => m[2]));
  const reasons = block("crates/tutio-shell/src/update.rs", "pub enum Blocked {", "\n}")
    .match(/^ {4}[A-Z]\w+/gm)
    .map((v) => v.trim().toLowerCase());
  assert.deepEqual([...new Set(words)].sort(), reasons.sort());
});

// The shell refuses any other name, and most callers don't show it: a typo would be a button that
// does nothing.
test("the page changes only what the player lets it", () => {
  const names = (text) => [...text.matchAll(/"([a-z-]+)"/g)].map((m) => m[1]).sort();
  const typed = read("packages/ui/src/lib/types.ts").match(/export type PlayerProperty =([^;]*);/)[1];
  const guard = read("crates/tutio-shell/src/commands/playback/guards.rs").match(/fn allowed_property[^{]*\{([\s\S]*?)\n\}/)[1];
  assert.deepEqual(names(typed), [...names(guard), "sound-mode"].sort());
});

test("ci runs these checks when a file they read changes", () => {
  const globs = ciFilter("tooling");
  const missing = [
    OUTPUT,
    "packages/ui/src/lib/types.ts",
    ...[...SOURCES, "crates/tutio-web/src"].map((s) => `${s}/some/module.rs`),
    "apps/android/src-tauri/gen/android/app/src/main/java/app/tutio/android/UpdatePlugin.kt",
    "apps/android/src-tauri/gen/android/app/src/main/java/app/tutio/android/Rules.kt",
  ].filter((p) => !globs.some((g) => globMatches(g, p)));
  assert.deepEqual(missing, [], `the tooling filter misses ${missing.join(", ")}`);
  assert.ok(SOURCES.every((s) => existsSync(new URL(`../${s}`, import.meta.url))));
});
