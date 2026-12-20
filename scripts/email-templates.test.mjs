// The account emails in supabase/templates are written by scripts/email-templates.mjs: an edit
// to one without the other would be lost at the next run. The script writes to
// supabase/templates under the folder it is run from, so it runs here in a temporary one.
// Run: node --test scripts/email-templates.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { ciFilter, globMatches } from "./ci-filters.mjs";

const script = fileURLToPath(new URL("./email-templates.mjs", import.meta.url));
const committed = fileURLToPath(new URL("../supabase/templates/", import.meta.url));
const read = (dir, name) => readFileSync(join(dir, name), "utf8").replace(/\r\n/g, "\n");

test("the_committed_email_templates_are_what_the_script_writes", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "tutio-emails-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const written = join(cwd, "supabase", "templates");
  mkdirSync(written, { recursive: true });
  const run = spawnSync(process.execPath, [script], { cwd, encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
  const names = readdirSync(written).sort();
  assert.deepEqual(names, ["invite.html", "magic_link.html", "password_changed.html", "recovery.html"]);
  assert.deepEqual(readdirSync(committed).sort(), names, "a template the script doesn't write");
  for (const name of names) {
    assert.equal(read(written, name), read(committed, name), `supabase/templates/${name} is out of date: run node scripts/email-templates.mjs`);
  }
});

test("ci_runs_this_check_when_a_template_changes", () => {
  const covered = ciFilter("tooling").some((glob) => globMatches(glob, "supabase/templates/invite.html"));
  assert.ok(covered, "the tooling filter misses supabase/templates");
});
