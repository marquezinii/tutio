// Refreshes scripts/third-party-android.json: the libraries on the Android app's shipped
// runtime classpath (not only the implementation() lines; Maven transitives ship too) and
// the licence each POM, or the parent it inherits from, declares.
//
//   node scripts/third-party-android.mjs
//
// Needs the Android build environment and the Gradle project Tauri generates (a build or
// `pnpm android:dev` creates tauri.settings.gradle). third-party-notices.mjs reads the
// snapshot, so the notices check itself only needs Node, Cargo and pnpm, as before.
// Run this after any Gradle dependency change, then regenerate THIRD_PARTY_NOTICES.md.
import { execSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const gradleDir = join(root, "apps/android/src-tauri/gen/android");
const out = new URL("third-party-android.json", import.meta.url);
const configuration = "universalReleaseRuntimeClasspath";

if (!existsSync(join(gradleDir, "tauri.settings.gradle"))) {
  throw new Error(`missing ${join(gradleDir, "tauri.settings.gradle")}: build the Android app once (or run pnpm android:dev) before refreshing this snapshot`);
}

const windows = process.platform === "win32";
const gradlew = join(gradleDir, windows ? "gradlew.bat" : "gradlew");
// A fixed command: no outside input reaches the shell. Quoting covers paths with spaces.
const tree = execSync(
  `"${gradlew}" :app:dependencies --configuration ${configuration} --console=plain --no-daemon`,
  { cwd: gradleDir, encoding: "utf8", maxBuffer: 64 << 20 },
);

// "+--- group:module:asked -> resolved (*)" and its indented children. A "(c)" line is a
// constraint, not an artifact, and a plain version without an arrow is already resolved.
const shown = new Map();
for (const line of tree.split(/\r?\n/)) {
  const m = line.match(/^[+|\\ -]+([A-Za-z0-9_.-]+):([A-Za-z0-9_.-]+):([^\s(]+)(?:\s+->\s+([^\s(]+))?(?:\s+\(([^)]*)\))?/);
  if (!m || /\(c\)|\(n\)|FAILED/.test(line)) continue;
  const [, group, module, asked, resolved] = m;
  const key = `${group}:${module}`;
  const versions = shown.get(key) ?? new Set();
  versions.add(resolved ?? asked);
  shown.set(key, versions);
}

const gradleHome = process.env.GRADLE_USER_HOME || join(homedir(), ".gradle");
const pomCache = join(gradleHome, "caches/modules-2/files-2.1");
const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const tag = (xml, name) => xml.match(new RegExp(`<${escape(name)}>\\s*([^<]*?)\\s*</${escape(name)}>`))?.[1] ?? "";

function readPom(group, module, version) {
  const dir = join(pomCache, group, module, version);
  if (!existsSync(dir)) return null;
  for (const hash of readdirSync(dir)) {
    const hashDir = join(dir, hash);
    for (const name of readdirSync(hashDir)) {
      if (name.endsWith(".pom")) return readFileSync(join(hashDir, name), "utf8");
    }
  }
  return null;
}

function pomInfo(group, module, version, seen = new Set()) {
  const xml = readPom(group, module, version);
  if (!xml) throw new Error(`no POM in the Gradle cache for ${group}:${module}:${version}: resolve it with Gradle first`);
  const packaging = tag(xml, "packaging") || "jar";
  const licensesBlock = xml.match(/<licenses>([\s\S]*?)<\/licenses>/)?.[1] ?? "";
  const names = [...licensesBlock.matchAll(/<license>([\s\S]*?)<\/license>/g)].map((m) => tag(m[1], "name")).filter(Boolean);
  if (names.length > 0) return { packaging, names };
  const parent = xml.match(/<parent>([\s\S]*?)<\/parent>/)?.[1];
  if (!parent) return { packaging, names };
  const parentId = ["groupId", "artifactId", "version"].map((k) => tag(parent, k));
  const id = parentId.join(":");
  if (parentId.some((v) => !v) || seen.has(id)) return { packaging, names };
  seen.add(id);
  const inherited = pomInfo(...parentId, seen);
  return { packaging, names: inherited.names };
}

// POM licence names are free text; the notices use the SPDX identifier the project uses.
// A new name stops the refresh rather than reaching the notices as an unknown licence.
const LICENCES = new Map([
  ["The Apache Software License, Version 2.0", "Apache-2.0"],
  ["The Apache License, Version 2.0", "Apache-2.0"],
  ["Apache License, Version 2.0", "Apache-2.0"],
  ["Apache 2.0", "Apache-2.0"],
  ["GNU General Public License v3.0", "GPL-3.0"],
]);
// rustls-platform-verifier's POM carries no licence; its artifact's licence files say
// MIT OR Apache-2.0. The Jellyfin decoder's POM says GPL-3.0 and its artifact bundles
// the FFmpeg decoder, as the Video playback section explains.
const OVERRIDES = new Map([
  ["org.rustls:rustls-platform-verifier", "MIT OR Apache-2.0"],
  ["org.jellyfin.media3:media3-ffmpeg-decoder", "GPL-3.0 (bundles FFmpeg)"],
]);

const libraries = [];
for (const [library, versions] of [...shown].sort(([a], [b]) => a.localeCompare(b))) {
  if (versions.size !== 1) throw new Error(`${library} resolved to several versions: ${[...versions].join(", ")}`);
  const [version] = versions;
  const [group, module] = library.split(":");
  const { packaging, names } = pomInfo(group, module, version);
  // BOMs and Kotlin/Coroutines metadata modules are constraints, not code in the app.
  if (packaging === "pom") continue;
  const knownNames = names.map((name) => {
    const known = LICENCES.get(name);
    if (!known) throw new Error(`unknown licence name "${name}" for ${library}:${version}: add it to LICENCES`);
    return known;
  });
  const licence = OVERRIDES.get(library) ?? [...new Set(knownNames)].join(" OR ");
  if (!licence) throw new Error(`no licence found for ${library}:${version}`);
  libraries.push({ library, version, licence });
}

const text = `${JSON.stringify({ source: `Gradle ${configuration}; packaging aar/jar/bundle; licence names from each POM or its parent, recorded as SPDX`, libraries }, null, 2)}\n`;
const current = existsSync(out) ? readFileSync(out, "utf8") : "";
if (current === text) {
  console.log(`third-party-android.json is current (${libraries.length} libraries)`);
} else {
  writeFileSync(out, text);
  console.log(`wrote third-party-android.json (${libraries.length} libraries)`);
}
