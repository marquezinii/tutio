// Run: node --test scripts/product-signals.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { summarize } from "./product-signals.mjs";

const asset = (name, download_count) => ({ name, download_count });

test("counts only installers and APKs", () => {
  const releases = [
    {
      tag_name: "v1.2.2026",
      assets: [
        asset("Tutio_1.2.2026_x64-setup.exe", 18),
        asset("Tutio_1.2.2026_x64-setup.exe.sig", 2),
        asset("Tutio_1.2.2026_arm64.apk", 19),
        asset("latest.json", 54),
        asset("latest-android.json", 38),
      ],
    },
    { tag_name: "v1.1.2026", assets: [] },
  ];
  const got = summarize(releases, { stargazers_count: 3 }, [], "marquezinii");
  assert.deepEqual(got.releases, [
    { tag: "v1.2.2026", installers: 18, apks: 19 },
    { tag: "v1.1.2026", installers: 0, apks: 0 },
  ]);
  assert.equal(got.stars, 3);
});

test("outside issues exclude the owner and bots", () => {
  const issues = [
    { user: { login: "marquezinii", type: "User" } },
    { user: { login: "dependabot[bot]", type: "Bot" } },
    { user: { login: "alguem", type: "User" } },
  ];
  assert.equal(summarize([], { stargazers_count: 0 }, issues, "marquezinii").outsideIssues, 1);
});

test("pull requests are not issues", () => {
  const issues = [{ user: { login: "alguem", type: "User" }, pull_request: { url: "x" } }];
  assert.equal(summarize([], { stargazers_count: 0 }, issues, "marquezinii").outsideIssues, 0);
});
