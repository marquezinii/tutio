// node --test scripts/release-plan.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { plan } from "./release-plan.mjs";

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
