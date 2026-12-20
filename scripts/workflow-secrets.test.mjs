// The release signing keys (the Windows updater's minisign key, the Android keystore) can never
// be replaced: installed apps only accept updates signed with them. So no job that holds one may
// run code the project doesn't own: no package install, no cargo, no Gradle, no `tauri build`
// (vite and npm build plugins, every crate's build.rs and proc-macros, Gradle plugins). Builds
// run without the keys and upload what they made; a separate job downloads it and signs it.
//
// The workflows are read as text (no YAML library: this runs before `pnpm install` in CI), with
// local composite actions (`uses: ./.github/actions/x`) expanded into their own steps.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const root = new URL("../", import.meta.url);
const read = (rel) => readFileSync(new URL(rel, root), "utf8").replace(/\r\n/g, "\n");

const SIGNING_SECRETS = [
  "TAURI_SIGNING_PRIVATE_KEY",
  "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
  "ANDROID_KEYSTORE_B64",
  "ANDROID_KEYSTORE_PASSWORD",
  "ANDROID_KEY_ALIAS",
];

/** Commands that run third-party build code (or install it). */
const BUILD_CODE = [
  [/\bpnpm\b/, "pnpm"],
  [/\bnpm\s+(ci|i|install|exec|run|rebuild)\b/, "npm install/run"],
  [/\bnpx\b/, "npx"],
  [/\byarn\b/, "yarn"],
  // cargo as a command (`cargo build`, `cargo test`…), not a word inside a name like cargo-tauri.
  [/(^|[\s;&|(`"'])cargo\s+[a-z]/m, "cargo"],
  [/\bgradlew?\b/, "gradle"],
  [/\btauri\s+(android\s+)?build\b/, "tauri build"],
];

const indentOf = (line) => line.search(/\S/);

/** The lines of the block under `key:` (at `indent`), starting at line `from`. */
function block(lines, key, indent, from = 0, to = lines.length) {
  const start = lines.slice(from, to).findIndex((l) => indentOf(l) === indent && l.trim().startsWith(`${key}:`));
  if (start < 0) return null;
  const out = [];
  for (const l of lines.slice(from + start + 1, to)) {
    if (l.trim() && indentOf(l) <= indent) break;
    out.push(l);
  }
  return { start: from + start, lines: out, header: lines[from + start] };
}

/** The items of a YAML list, each as its text (the lines from its `-` to the next one). */
function items(listLines) {
  const first = listLines.find((l) => l.trim().startsWith("- "));
  if (!first) return [];
  const indent = indentOf(first);
  const out = [];
  for (const l of listLines) {
    if (indentOf(l) === indent && l.trim().startsWith("- ")) out.push([l]);
    else if (out.length) out[out.length - 1].push(l);
  }
  return out.map((ls) => ls.join("\n"));
}

/** The steps of a local composite action, by its `uses:` path, recursively expanded. */
function actionSteps(path, files) {
  const dir = path.replace(/^\.\//, "").replace(/\/$/, "");
  const text = files[dir] ?? files[`${dir}/action.yml`] ?? files[`${dir}/action.yaml`];
  assert.ok(text !== undefined, `no action at ${path}`);
  const lines = text.split("\n");
  const runs = block(lines, "runs", 0);
  assert.ok(runs, `${path} has no runs:`);
  const steps = block(runs.lines, "steps", 2);
  return steps ? items(steps.lines).map((s) => expand(s, files)) : [];
}

/** A step with what it runs: its own text plus, for a local action, that action's steps. */
function expand(text, files) {
  const uses = text.match(/^\s*-?\s*uses:\s*(\.\/\S+)/m);
  const inner = uses ? actionSteps(uses[1], files) : [];
  return { text, runs: [text, ...inner.map((s) => s.runs)].join("\n") };
}

const secretsIn = (text) => {
  if (/toJSON\(\s*secrets\s*\)|secrets:\s*inherit/.test(text)) return [...SIGNING_SECRETS];
  return SIGNING_SECRETS.filter((s) => new RegExp(`secrets\\.${s}\\b`).test(text));
};
const buildCodeIn = (text) => BUILD_CODE.filter(([re]) => re.test(text)).map(([, name]) => name);

/**
 * Every job of a workflow: its name, the signing secrets it can see (workflow and job `env:`
 * included) and the steps that run third-party build code.
 */
function jobs(workflowText, files) {
  const lines = workflowText.replace(/\r\n/g, "\n").split("\n");
  const globalEnv = block(lines, "env", 0);
  const jobsBlock = block(lines, "jobs", 0);
  assert.ok(jobsBlock, "no jobs: in workflow");
  const names = jobsBlock.lines.filter((l) => indentOf(l) === 2 && /^\s{2}[\w-]+:\s*$/.test(l));
  return names.map((header) => {
    const name = header.trim().slice(0, -1);
    const job = block(jobsBlock.lines, name, 2);
    const env = block(job.lines, "env", 4);
    const stepsBlock = block(job.lines, "steps", 4);
    const steps = stepsBlock ? items(stepsBlock.lines).map((s) => expand(s, files)) : [];
    const secrets = new Set([
      ...secretsIn(globalEnv ? globalEnv.lines.join("\n") : ""),
      ...secretsIn(env ? env.lines.join("\n") : ""),
      ...steps.flatMap((s) => secretsIn(s.text)),
    ]);
    const building = steps
      .map((s) => ({ step: s.text.trim().split("\n")[0], what: buildCodeIn(s.runs) }))
      .filter((s) => s.what.length);
    return { name, secrets: [...secrets], building };
  });
}

/** Every workflow and local action in the repository, by path. */
function repoFiles() {
  const files = {};
  for (const f of readdirSync(new URL(".github/workflows/", root))) {
    if (/\.ya?ml$/.test(f)) files[`.github/workflows/${f}`] = read(`.github/workflows/${f}`);
  }
  for (const d of readdirSync(new URL(".github/actions/", root))) {
    for (const f of ["action.yml", "action.yaml"]) {
      const rel = `.github/actions/${d}/${f}`;
      if (existsSync(new URL(rel, root))) files[`.github/actions/${d}`] = read(rel);
    }
  }
  return files;
}

const violations = (files) =>
  Object.entries(files)
    .filter(([path]) => path.startsWith(".github/workflows/"))
    .flatMap(([path, text]) =>
      jobs(text, files)
        .filter((j) => j.secrets.length && j.building.length)
        .map((j) => `${path} › ${j.name}: has ${j.secrets.join(", ")} and runs ${j.building.map((b) => `${b.what.join("+")} (${b.step})`).join("; ")}`),
    );

test("no_job_with_a_signing_key_runs_build_code", () => {
  assert.deepEqual(violations(repoFiles()), []);
});

// A check that finds nothing because it reads nothing would pass forever: every key must be in
// use somewhere (the releases sign), and only in jobs the parser understood.
test("every_signing_key_is_used_and_found", () => {
  const files = repoFiles();
  const seen = new Set();
  for (const [path, text] of Object.entries(files)) {
    if (!path.startsWith(".github/workflows/")) continue;
    for (const j of jobs(text, files)) for (const s of j.secrets) seen.add(s);
  }
  assert.deepEqual([...seen].sort(), [...SIGNING_SECRETS].sort());
  // The jobs the release is made of are all found.
  const release = jobs(files[".github/workflows/release.yml"], files).map((j) => j.name);
  for (const name of ["plan", "windows", "android", "publish"]) assert.ok(release.includes(name), `release.yml › ${name}`);
});

test("the_check_catches_a_key_next_to_a_build_even_through_an_action", () => {
  const files = {
    ".github/actions/build": `name: b\nruns:\n  using: composite\n  steps:\n    - shell: bash\n      run: pnpm install --frozen-lockfile\n`,
    ".github/actions/sign": `name: s\nruns:\n  using: composite\n  steps:\n    - shell: bash\n      run: apksigner sign x.apk\n`,
    ".github/workflows/a.yml": [
      "on: push",
      "env:",
      "  GLOBAL: 1",
      "jobs:",
      "  direct:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - run: cargo build --release",
      "      - env:",
      "          K: ${{ secrets.ANDROID_KEYSTORE_B64 }}",
      "        run: echo sign",
      "  through-action:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - uses: ./.github/actions/build",
      "        with:",
      "          key: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
      "  job-env:",
      "    runs-on: ubuntu-latest",
      "    env:",
      "      P: ${{ secrets.ANDROID_KEYSTORE_PASSWORD }}",
      "    steps:",
      "      - run: bash gradlew assembleRelease",
      "  clean-signer:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - uses: ./.github/actions/sign",
      "        with:",
      "          key: ${{ secrets.ANDROID_KEYSTORE_B64 }}",
      "      - run: node scripts/sign-minisign.mjs x 1.2.2026 && cargo-tauri --version",
      "        env:",
      "          K: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
      "  clean-builder:",
      "    runs-on: ubuntu-latest",
      "    steps:",
      "      - run: pnpm --filter x exec tauri build --ci --no-sign",
      "",
    ].join("\n"),
  };
  const found = violations(files);
  assert.equal(found.length, 3, found.join("\n"));
  assert.match(found[0], /› direct: has ANDROID_KEYSTORE_B64 and runs cargo/);
  assert.match(found[1], /› through-action: has TAURI_SIGNING_PRIVATE_KEY and runs pnpm/);
  assert.match(found[2], /› job-env: has ANDROID_KEYSTORE_PASSWORD and runs gradle/);
});
