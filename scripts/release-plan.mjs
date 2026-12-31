#!/usr/bin/env node
// Decides which platforms a release ships (used by .github/workflows/release.yml).
//
// In order, the first rule that says something wins:
//   1. Manual run (workflow_dispatch): the platforms ticked in the form.
//   2. "[skip release]" in the commit message's subject line or on a line of its own, anywhere
//      in the merged PR's title, or the PR label `sem-release`: nothing. Quoted inside a
//      sentence of a body it doesn't count (a squash merge carries every commit's body).
//   3. PR labels `release:desktop`, `release:android`, `release:tv`: exactly those.
//   4. Otherwise the files changed since each app's last release: an app ships when its own
//      folder or shared code (UI, Rust crates, lockfiles) changed since the release that last
//      shipped it (a release that shipped only one app doesn't reset the other's changes).
//      An app on pause (PAUSED) never ships by this rule, only when 1 or 3 name it.
// Docs (any .md), the site, CI files and the like never ship anything by themselves.
//
//   node scripts/release-plan.mjs --base v1.2.2026 [--base-desktop v1.1.2026] [--base-android …]
//     [--labels "a,b"] [--message "…"] [--title "…"] [--manual "desktop,android"]
// Prints `key=value` lines (desktop/android/tv=true|false, any=true|false, why=…) for $GITHUB_OUTPUT.
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const PLATFORMS = ["desktop", "android", "tv"];

// Apps on pause since the day in docs/releasing.md ("Android is on pause", which also says how to
// take one off it). CI's ANDROID_PAUSED says the same: release-plan.test.mjs keeps them equal.
export const PAUSED = ["android"];

// Paths that belong to one app only.
const OWN = {
  desktop: ["apps/desktop/", "crates/tutio-player/", "scripts/fetch-libmpv.ps1"],
  android: ["apps/android/"],
  tv: ["apps/tv/"],
};
// Paths every app is built from (CI's path filters must cover them: release-plan.test.mjs).
export const SHARED = [
  "packages/ui/",
  "crates/tutio-core/",
  "crates/tutio-shell/",
  "crates/tutio-stream/",
  "assets/app-icons/",
  "Cargo.toml",
  "Cargo.lock",
  "package.json",
  "pnpm-lock.yaml",
  "pnpm-workspace.yaml",
  ".node-version",
  "rust-toolchain.toml",
];

/** Every path an app is built from: its own folders and the shared code. */
export function appPaths(platform) {
  if (!OWN[platform]) throw new Error(`unknown platform: ${platform}`);
  return [...OWN[platform], ...SHARED];
}

const under = (file, prefixes) => prefixes.some((p) => (p.endsWith("/") ? file.startsWith(p) : file === p));

/** Platforms touched by a list of changed files (repo-relative, forward slashes). */
export function fromFiles(files) {
  const out = new Set();
  for (const f of files) {
    // Docs never change an app, even inside its folder (apps/android/README.md).
    if (f.endsWith(".md")) continue;
    if (under(f, SHARED)) PLATFORMS.forEach((p) => out.add(p));
    for (const p of PLATFORMS) if (under(f, OWN[p])) out.add(p);
  }
  return out;
}

/**
 * Whether "[skip release]" was meant: in the subject line (first line) of the commit message,
 * on a line of its own anywhere in it, or anywhere in the merged PR's title.
 */
export function skipRelease(message = "", title = "") {
  const token = /\[skip release\]/i;
  const lines = message.split(/\r?\n/);
  return token.test(title) || token.test(lines[0]) || lines.some((l) => l.trim().toLowerCase() === "[skip release]");
}

/**
 * The whole decision. `buildable` lists the platforms the release workflow can build today
 * (the TV app has no build yet, so it is dropped with a note rather than failing the run).
 * When the TV app gets a release job, add "tv" to the default here.
 */
export function plan({
  files = [],
  labels = [],
  message = "",
  title = "",
  manual = null,
  buildable = ["desktop", "android"],
  paused = PAUSED,
}) {
  const releaseLabels = labels.filter((l) => l.startsWith("release:"));
  let chosen;
  let why;
  let named = true;
  if (manual) {
    chosen = new Set(manual);
    why = "manual run";
  } else if (skipRelease(message, title) || labels.includes("sem-release")) {
    chosen = new Set();
    why = labels.includes("sem-release") ? "label sem-release" : "[skip release] in the message or PR title";
  } else if (releaseLabels.length) {
    chosen = new Set(releaseLabels.map((l) => l.slice("release:".length)));
    why = `labels ${releaseLabels.join(", ")}`;
  } else if (Array.isArray(files)) {
    named = false;
    chosen = fromFiles(files);
    why = chosen.size ? "files changed since the last release" : "nothing an app is built from changed";
  } else {
    // Files per platform, each since that platform's own last release.
    named = false;
    chosen = new Set(PLATFORMS.filter((p) => fromFiles(files[p] ?? []).has(p)));
    why = chosen.size ? "files changed since each app's last release" : "nothing an app is built from changed";
  }
  const held = named ? [] : [...chosen].filter((p) => paused.includes(p));
  for (const p of held) chosen.delete(p);
  if (held.length) why += ` (on pause: ${held.join(", ")})`;
  const result = Object.fromEntries(PLATFORMS.map((p) => [p, chosen.has(p) && buildable.includes(p)]));
  const dropped = [...chosen].filter((p) => !buildable.includes(p));
  if (dropped.length) why += ` (no build yet for: ${dropped.join(", ")})`;
  return { ...result, any: PLATFORMS.some((p) => result[p]), why };
}

function arg(name) {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : undefined;
}

/** The entries of a comma-separated argument ("a, b"). */
const list = (text) => text.split(",").map((s) => s.trim()).filter(Boolean);

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain && arg("paths")) {
  // `--paths desktop`: the app's paths, one per line (for git log in the release notes).
  console.log(appPaths(arg("paths")).join("\n"));
} else if (isMain) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const base = arg("base");
  const manualArg = arg("manual");
  // --no-renames: a file moved out of an app's folder counts for that app too.
  const diff = (from) =>
    from
      ? execFileSync("git", ["diff", "--name-only", "--no-renames", `${from}...HEAD`], { cwd: root, encoding: "utf8" })
          .split("\n")
          .filter(Boolean)
      : // First release ever: everything is new.
        ["Cargo.toml"];
  const files = Object.fromEntries(PLATFORMS.map((p) => [p, diff(arg(`base-${p}`) || base)]));
  const result = plan({
    files,
    labels: list(arg("labels") ?? ""),
    message: arg("message") ?? "",
    title: arg("title") ?? "",
    manual: manualArg === undefined ? null : list(manualArg),
  });
  for (const [k, v] of Object.entries(result)) console.log(`${k}=${v}`);
}
