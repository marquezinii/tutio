// Is anyone besides the maintainer using Tutio? Prints the public, aggregate signals the
// product spec tracks (docs/superpowers/specs/2026-12-19-objetivo-produto-requisitos-design.md,
// section 8): installer and APK downloads per release (not the updater feeds, which installed
// apps fetch on their own), stars, and issues opened by people other than the owner and bots.
// Installer and APK counts include the downloads the apps' own updaters make, so they measure
// installs plus updates, not people; the daily feed count on tutio.online is the closer proxy.
// Nothing here identifies anyone and nothing is written to disk.
//   node scripts/product-signals.mjs        (needs `gh` signed in)
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const REPO = "marquezinii/tutio";

const sum = (assets, test) => assets.filter((a) => test(a.name)).reduce((n, a) => n + a.download_count, 0);

/** The signals out of GitHub's answers: releases newest first, the repo, and its issues. */
export function summarize(releases, repo, issues, owner) {
  return {
    releases: releases.map((r) => ({
      tag: r.tag_name,
      installers: sum(r.assets, (n) => n.endsWith("-setup.exe")),
      apks: sum(r.assets, (n) => n.endsWith(".apk")),
    })),
    stars: repo.stargazers_count,
    outsideIssues: issues.filter((i) => !i.pull_request && i.user.login !== owner && i.user.type !== "Bot").length,
  };
}

function gh(path) {
  return JSON.parse(execFileSync("gh", ["api", "--paginate", "--slurp", path], { encoding: "utf8" })).flat();
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [repo] = gh(`repos/${REPO}`);
  const s = summarize(gh(`repos/${REPO}/releases?per_page=100`), repo, gh(`repos/${REPO}/issues?state=all&per_page=100`), repo.owner.login);
  console.log("release              installers   apks");
  for (const r of s.releases) console.log(`${r.tag.padEnd(20)} ${String(r.installers).padStart(10)} ${String(r.apks).padStart(6)}`);
  console.log(`\nstars: ${s.stars}\nissues from other people: ${s.outsideIssues}`);
}
