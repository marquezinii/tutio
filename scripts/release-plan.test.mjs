// node --test scripts/release-plan.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { SHARED, appPaths, plan } from "./release-plan.mjs";

const ships = (r) => ["desktop", "android", "tv"].filter((p) => r[p]);

test("an app's own folder ships only that app", () => {
  assert.deepEqual(ships(plan({ files: ["apps/android/src-tauri/src/lib.rs"] })), ["android"]);
  assert.deepEqual(ships(plan({ files: ["apps/desktop/src-tauri/src/updater.rs"] })), ["desktop"]);
  assert.deepEqual(ships(plan({ files: ["crates/tutio-player/src/lib.rs"] })), ["desktop"]);
});

test("shared code ships every app that can be built", () => {
  assert.deepEqual(ships(plan({ files: ["packages/ui/src/routes/+page.svelte"] })), ["desktop", "android"]);
  assert.deepEqual(ships(plan({ files: ["Cargo.lock"] })), ["desktop", "android"]);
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
  });
  assert.deepEqual(ships(r), ["android"]);
  assert.match(r.why, /each app's last release/);
  // Shared code counts for every app whose base it falls after.
  const s = plan({ files: { desktop: ["Cargo.lock"], android: [], tv: [] } });
  assert.deepEqual(ships(s), ["desktop"]);
});

// The release waits for CI on the commit it ships. If CI's path filters miss a file every app
// is built from, an app could be released without its build ever having run.
test("ci_filters_cover_every_path_an_app_is_built_from", async () => {
  const { readFileSync } = await import("node:fs");
  const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  const lines = ci.split(/\r?\n/);
  const block = (name) => {
    const start = lines.findIndex(
      (l) => l.startsWith("            ") && (l.trim() === `${name}:` || l.trim().startsWith(`${name}: &`)),
    );
    assert.ok(start >= 0, `no ${name} filter in ci.yml`);
    const out = [];
    for (const l of lines.slice(start + 1)) {
      const m = l.match(/^\s+- (.+)$/);
      if (!m) break;
      out.push(m[1].trim());
    }
    // `*shared` pulls in the anchored list.
    return out.flatMap((g) => (g === "*shared" ? block("shared") : [g]));
  };
  const covers = (globs, entry) =>
    globs.some((g) => (g.endsWith("/**") ? entry.startsWith(g.slice(0, -2)) : g === entry || g === `${entry}**`));
  for (const app of ["desktop", "android"]) {
    const globs = block(app);
    const missing = appPaths(app).filter((p) => !covers(globs, p));
    assert.deepEqual(missing, [], `${app} filter misses ${missing.join(", ")}`);
  }
});

// On main every push may be released, and the release only checks that CI's run on that
// commit succeeded. A job skipped by the path filters would let an app ship code no job ever
// checked (for example a shell change merged with `sem-release`, then a desktop-only merge
// shipping Android). On main every job runs.
test("main_pushes_run_every_job", async () => {
  const { readFileSync } = await import("node:fs");
  const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  const outputs = ci.split(/\r?\n/).filter((l) => /^ {6}(core|ui|desktop|android|tooling): \$\{\{/.test(l));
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
