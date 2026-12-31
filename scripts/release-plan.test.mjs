// node --test scripts/release-plan.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { ciFilter } from "./ci-filters.mjs";
import { PAUSED, SHARED, appPaths, plan } from "./release-plan.mjs";

const ships = (r) => ["desktop", "android", "tv"].filter((p) => r[p]);

/** A workflow's text, by file name. */
const workflow = (name) => readFileSync(new URL(`../.github/workflows/${name}`, import.meta.url), "utf8");

/** The lines of a workflow's step called `name` (after its `- name:` line, up to the next step). */
function stepLines(file, name) {
  const lines = workflow(file).split(/\r?\n/);
  const start = lines.findIndex((l) => l.trim() === `- name: ${name}`);
  assert.ok(start >= 0, `no ${name} step in ${file}`);
  const indent = lines[start].indexOf("-");
  const step = [];
  for (const l of lines.slice(start + 1)) {
    if (l.trim() && l.search(/\S/) <= indent) break;
    step.push(l);
  }
  return step;
}

/** The script as release.yml runs it. Without --base: the first-release path, no git history. */
const cli = (...args) =>
  execFileSync(process.execPath, [fileURLToPath(new URL("./release-plan.mjs", import.meta.url)), ...args], { encoding: "utf8" });

test("an app's own folder ships only that app", () => {
  assert.deepEqual(ships(plan({ files: ["apps/android/src-tauri/src/lib.rs"], paused: [] })), ["android"]);
  assert.deepEqual(ships(plan({ files: ["apps/desktop/src-tauri/src/updater.rs"] })), ["desktop"]);
  assert.deepEqual(ships(plan({ files: ["crates/tutio-player/src/lib.rs"] })), ["desktop"]);
});

test("shared code ships every app that can be built", () => {
  assert.deepEqual(ships(plan({ files: ["packages/ui/src/routes/+page.svelte"], paused: [] })), ["desktop", "android"]);
  assert.deepEqual(ships(plan({ files: ["Cargo.lock"], paused: [] })), ["desktop", "android"]);
});

// An app on pause gets nothing by itself, neither from shared code nor from its own folder.
test("an_app_on_pause_ships_only_when_somebody_names_it", () => {
  const paused = ["android"];
  const shared = plan({ files: ["packages/ui/x.ts"], paused });
  assert.deepEqual(ships(shared), ["desktop"]);
  assert.match(shared.why, /on pause: android/);
  const own = plan({ files: { desktop: [], android: ["apps/android/src-tauri/src/lib.rs"], tv: [] }, paused });
  assert.equal(own.any, false);
  assert.match(own.why, /on pause: android/);
  // Nothing of it changed: nothing to say about it.
  assert.doesNotMatch(plan({ files: ["apps/desktop/x.rs"], paused }).why, /on pause/);
  // A label or a tick in the form is somebody's decision.
  assert.deepEqual(ships(plan({ files: ["packages/ui/x.ts"], labels: ["release:desktop", "release:android"], paused })), ["desktop", "android"]);
  assert.deepEqual(ships(plan({ files: [], manual: ["android"], paused })), ["android"]);
});

// The pause is written twice: here for what ships, in ci.yml for what is built on every push.
test("ci_pauses_the_same_apps", () => {
  const ci = workflow("ci.yml").replace(/\r\n/g, "\n");
  const flag = ci.match(/^ {2}ANDROID_PAUSED: "(true|false)"$/m);
  assert.ok(flag, "no ANDROID_PAUSED in ci.yml");
  assert.equal(flag[1] === "true", PAUSED.includes("android"));
  // On pause its jobs run for its own files alone; off it, for every path it is built from.
  const output = ci.match(/^ {6}android: (.*)$/m)[1];
  assert.match(output, /filter\.outputs\.android-own == 'true' \|\| \(env\.ANDROID_PAUSED != 'true' && \(/);
  assert.deepEqual(ciFilter("android-own"), ["apps/android/**", ".github/actions/android-apk/**", ".github/actions/android-sign/**"]);
});

test("docs, site and CI never ship by themselves", () => {
  const r = plan({
    files: ["README.md", "site/build.mjs", ".github/workflows/ci.yml", "docs/x.md", "apps/android/README.md"],
  });
  assert.equal(r.any, false);
});

test("labels override the files", () => {
  const r = plan({ files: ["packages/ui/x.ts"], labels: ["release:android"] });
  assert.deepEqual(ships(r), ["android"]);
});

test("sem-release and [skip release] ship nothing", () => {
  assert.equal(plan({ files: ["packages/ui/x.ts"], labels: ["sem-release"] }).any, false);
  assert.equal(plan({ files: ["packages/ui/x.ts"], message: "Merge dev [skip release]" }).any, false);
});

test("a manual run ships exactly what was ticked", () => {
  assert.deepEqual(ships(plan({ files: [], manual: ["desktop"] })), ["desktop"]);
});

test("the TV app is dropped with a note until it has a build", () => {
  const r = plan({ files: ["apps/tv/src-tauri/src/main.rs"] });
  assert.equal(r.any, false);
  assert.match(r.why, /no build yet for: tv/);
});

test("each app counts its changes from the release that last shipped it", () => {
  // The last release shipped only the desktop app: android's own change from before it still
  // ships android now, though nothing changed since that release.
  const r = plan({
    files: { desktop: [], android: ["apps/android/src-tauri/src/lib.rs"], tv: [] },
    paused: [],
  });
  assert.deepEqual(ships(r), ["android"]);
  assert.match(r.why, /each app's last release/);
  // Shared code counts for every app whose base it falls after.
  const s = plan({ files: { desktop: ["Cargo.lock"], android: [], tv: [] } });
  assert.deepEqual(ships(s), ["desktop"]);
});

// The release waits for CI on the commit it ships. If CI's path filters miss a file every app
// is built from, an app could be released without its build ever having run.
test("ci_filters_cover_every_path_an_app_is_built_from", () => {
  const covers = (globs, entry) =>
    globs.some((g) => (g.endsWith("/**") ? entry.startsWith(g.slice(0, -2)) : g === entry || g === `${entry}**`));
  for (const app of ["desktop", "android"]) {
    const globs = ciFilter(app);
    const missing = appPaths(app).filter((p) => !covers(globs, p));
    assert.deepEqual(missing, [], `${app} filter misses ${missing.join(", ")}`);
  }
});

// On main every push may be released, and the release only checks that CI's run on that
// commit succeeded. A job skipped by the path filters would let an app ship code no job ever
// checked (for example a shell change merged with `sem-release`, then a desktop-only merge
// shipping Android). On main every job runs, except those of an app on pause.
test("main_pushes_run_every_job", () => {
  const outputs = workflow("ci.yml").split(/\r?\n/).filter((l) => /^ {6}(core|ui|desktop|android|tooling): \$\{\{/.test(l));
  assert.equal(outputs.length, 5);
  for (const l of outputs) assert.match(l, /refs\/heads\/main/, l.trim());
});

// The release notes list each app's commits since its last release, over these paths.
test("app_paths_cover_own_and_shared", () => {
  const desktop = appPaths("desktop");
  assert.ok(desktop.includes("apps/desktop/") && desktop.includes("crates/tutio-player/"));
  assert.ok(SHARED.every((p) => desktop.includes(p)));
  assert.ok(!desktop.includes("apps/android/"));
  assert.ok(appPaths("android").includes("apps/android/"));
  assert.throws(() => appPaths("mac"));
});

// "[skip release]" is a marker, not a word: it counts in the subject line, on a line of its own
// or in the merged PR's title, never quoted inside a sentence of a commit body. A squash merge
// of dev puts every commit's body into the message, and bodies talk about the token.
test("skip_release_counts_in_the_subject_a_line_of_its_own_or_the_pr_title", () => {
  const ui = ["packages/ui/x.ts"];
  assert.equal(plan({ files: ui, message: "Hotfix the player [Skip Release]\n\nBody." }).any, false);
  assert.equal(plan({ files: ui, message: "Hotfix the player\n\nBody.\n  [skip release]  \n" }).any, false);
  assert.equal(plan({ files: ui, message: "Hotfix the player\r\n\r\n[SKIP RELEASE]\r\n" }).any, false);
  assert.equal(plan({ files: ui, message: "Merge pull request #9 from x/dev\n\nRelease", title: "Docs [skip release]" }).any, false);
  assert.match(plan({ files: ui, title: "Docs [skip release]" }).why, /\[skip release\]/);
});

test("skip_release_quoted_in_a_body_ships_anyway", () => {
  const ui = ["packages/ui/x.ts"];
  const r = plan({ files: ui, message: 'Release\n\n- the token "[skip release]" in a title ships nothing\n- `[skip release]`' });
  assert.equal(r.any, true);
  assert.deepEqual(ships(r), PAUSED.includes("android") ? ["desktop"] : ["desktop", "android"]);
  // The PR title still counts anywhere in it, but a quoting body never does.
  assert.equal(plan({ files: ui, message: "Release\n\nsee [skip release] docs", title: "Release" }).any, true);
});

// The bodies of ae72841 and 4611a92, as a squash merge of dev into main would carry them.
test("squash_merge_of_dev_with_commits_that_quote_the_token_still_ships", () => {
  const ae72841 = `Release: wait for CI, only the tip of main, pinned signing keys

- Each app's changes count from the release that last shipped it (read
  from its feed): a release that shipped only one app no longer hides
  the other's earlier changes from the next release.
- The plan waits for CI on the same commit; red CI ships nothing, a
  CI cancelled by a newer push leaves the release to that push.
- Only the tip of main releases, and publish refuses to put an older
  version above a newer one, so re-running an old run can't publish
  old code as Latest. Manual runs work from main only.
- The installer's minisign signature is checked against the app's
  public key (scripts/verify-minisign.mjs, tested), and the APK's
  certificate against the pinned SHA-256, before anything ships.
- gh failures stop the run instead of reading as "no release" or "no
  labels"; every step runs bash with pipefail.
- Dry runs have their own concurrency group, so one can't push a real
  release out of the queue.
- "[skip release]" also counts in the merged PR's title or text (squash
  merges may drop it from the commit); diffs use --no-renames.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`;
  const commit4611a92 = `Android keyboard without a gap; HLS hints only from names; retries

- With the keyboard up the page no longer leaves room for the
  navigation bar, which is under the keyboard (the bottom bar floated
  a bar's height above it). Checked on the emulator.
- HLS/DASH hints come only from a path segment or a query value
  ending in .m3u8/.mpd: folder names like /hls/ also hold plain files.
- "[skip release]" counts in a merged PR's title, not its description,
  so a description quoting it doesn't cancel a release.
- The libmpv download retries GitHub's brief 5xx answers (a 504 failed
  a CI run).
- Docs: the sign-up limits' reliance on the platform's address header.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`;
  const title = "Release: hardening round";
  const message = `${title} (#42)\n\n* ${ae72841}\n\n* ${commit4611a92}\n`;
  const r = plan({ files: ["packages/ui/x.ts", "apps/android/src-tauri/src/lib.rs"], message, title, paused: [] });
  assert.equal(r.any, true, r.why);
  assert.deepEqual(ships(r), ["desktop", "android"]);
});

// release.yml calls the script, not plan(): the title must reach it through --title.
test("cli_reads_the_pr_title_apart_from_the_message", () => {
  assert.match(cli("--message", "Merge pull request #3 from x/dev", "--title", "Docs [skip release]"), /^any=false$/m);
  assert.match(cli("--message", 'Merge dev\n\n- "[skip release]" counts in a title', "--title", "Release"), /^any=true$/m);
});

// What release.yml appends to $GITHUB_OUTPUT, line for line. With no --base every app's diff is
// "everything is new".
test("cli_prints_one_key_value_line_per_answer", () => {
  const paused = PAUSED.length ? ` (on pause: ${PAUSED.join(", ")})` : "";
  assert.equal(
    cli(),
    `desktop=true\nandroid=${!PAUSED.includes("android")}\ntv=false\nany=true\nwhy=files changed since each app's last release${paused} (no build yet for: tv)\n`,
  );
});

test("cli_lists_take_commas_spaces_and_empty_entries", () => {
  assert.equal(cli("--manual", " desktop , android,"), "desktop=true\nandroid=true\ntv=false\nany=true\nwhy=manual run\n");
  // A manual run with nothing ticked is still a manual run: nothing ships.
  assert.equal(cli("--manual", ""), "desktop=false\nandroid=false\ntv=false\nany=false\nwhy=manual run\n");
  assert.equal(
    cli("--labels", " release:android , other ,"),
    "desktop=false\nandroid=true\ntv=false\nany=true\nwhy=labels release:android\n",
  );
  assert.match(cli("--labels", "sem-release"), /^any=false\nwhy=label sem-release$/m);
});

// `--paths <app>`: what the release notes' git log is limited to.
test("cli_paths_prints_an_apps_paths_one_per_line", () => {
  assert.equal(cli("--paths", "android"), `${appPaths("android").join("\n")}\n`);
});

// A release only ships when CI on main succeeded. The live TMDB test depends on a third party
// (outages, rate limits, an edited title), so on main its failure must not fail the run, or it
// would hold back every release, fix-forward ones included. On dev and PRs it stays strict.
test("live_tmdb_check_cannot_fail_ci_on_main", () => {
  const step = stepLines("ci.yml", "TMDB live check");
  const coe = step.find((l) => /^\s+continue-on-error:/.test(l));
  assert.ok(coe, "the TMDB live check has no continue-on-error");
  assert.match(coe, /github\.event_name == 'push' && github\.ref == 'refs\/heads\/main'/);
  assert.ok(!step.some((l) => /^\s+if:/.test(l)), "the TMDB live check must still run on main");
});

// The live sync tests pull a whole stack of images from a registry: on dev they fail CI, but for
// main (a push, or the pull request a release is merged from) they don't run at all.
test("the_sync_server_job_cannot_hold_a_release", () => {
  const lines = workflow("ci.yml").split(/\r?\n/);
  const at = lines.indexOf("  sync-server:");
  assert.ok(at >= 0, "no sync-server job in ci.yml");
  const when = lines.slice(at).find((l) => /^ {4}if:/.test(l));
  assert.match(when, /&& github\.ref != 'refs\/heads\/main' && github\.base_ref != 'main'$/);
});

// A dry run and a real release can wait on the same CI run and pick the same version. The dry
// run deletes its draft by tag at the end, so its tag must never be a real release's, and file
// names come from the version, not from the tag.
test("a_dry_run_drafts_under_a_tag_of_its_own", () => {
  const release = workflow("release.yml").replace(/\r\n/g, "\n");
  const text = stepLines("release.yml", "Version").join("\n");
  assert.match(text, /DRY_RUN: \$\{\{ inputs\.dry-run \}\}/);
  assert.match(text, /if \[ "\$DRY_RUN" = "true" \]; then tag="\$tag-dry-run"; fi/);
  assert.match(text, /echo "tag=\$tag" >> "\$GITHUB_OUTPUT"/);
  assert.ok(!/echo "tag=v\$v"/.test(text), "the tag is written once, after the dry-run suffix");
  // Asset names never come from the tag (a dry run's ends in -dry-run).
  assert.ok(!/\$\{TAG#v\}_/.test(release), "a file name built from the tag");
  // publish deletes (dry run) or publishes by that same tag.
  assert.match(release, /gh release delete "\$TAG"/);
});
