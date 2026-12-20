// The interface's texts in all five languages: every key English has, nothing extra, and the
// same {placeholders}. `pnpm check` can't catch these: a missing text silently falls back to
// English, and a mistyped placeholder shows up on screen as "{name}".
// Run: node --test scripts/i18n.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const dir = new URL("../packages/ui/src/lib/i18n/", import.meta.url);
const LOCALES = ["pt-BR", "es", "fr", "de"];

/** `"key": "text",` lines of a messages file, as a map. */
function messages(name) {
  const source = readFileSync(new URL(`${name}.ts`, dir), "utf8");
  const map = new Map();
  for (const m of source.matchAll(/^\s*"([^"]+)":\s*("(?:[^"\\]|\\.)*")\s*,?\s*$/gm)) {
    assert.ok(!map.has(m[1]), `${name}: "${m[1]}" appears twice`);
    map.set(m[1], JSON.parse(m[2]));
  }
  return map;
}

const placeholders = (text) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

const en = messages("en");

test("English has texts", () => {
  assert.ok(en.size > 100, `only ${en.size} texts read from en.ts`);
});

for (const locale of LOCALES) {
  test(`${locale} has every text and no stray ones`, () => {
    const other = messages(locale);
    const missing = [...en.keys()].filter((k) => !other.has(k));
    const extra = [...other.keys()].filter((k) => !en.has(k));
    assert.deepEqual(missing, [], `${locale} is missing texts`);
    assert.deepEqual(extra, [], `${locale} has texts English doesn't`);
  });

  test(`${locale} keeps the same placeholders`, () => {
    const other = messages(locale);
    const wrong = [...en].filter(([k, text]) => other.has(k) && placeholders(text).join() !== placeholders(other.get(k)).join());
    assert.deepEqual(
      wrong.map(([k]) => `${k}: ${other.get(k)}`),
      [],
      `${locale} texts whose {placeholders} differ from English`,
    );
  });
}

// The profile limit lives in the backend; the interface repeats it, and err.profile_limit
// can't take a placeholder (errors arrive as bare codes), so its number is written out.
test("the profile limit is the same in the backend, the interface and every text", () => {
  const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
  const core = read("crates/tutio-core/src/store/mod.rs").match(/pub const MAX_PROFILES: usize = (\d+);/);
  const ui = read("packages/ui/src/lib/session.svelte.ts").match(/export const MAX_PROFILES = (\d+);/);
  assert.ok(core && ui, "MAX_PROFILES not found");
  assert.equal(ui[1], core[1], "the interface's MAX_PROFILES differs from the backend's");
  for (const name of ["en", ...LOCALES]) {
    const text = messages(name).get("err.profile_limit");
    assert.match(text, new RegExp(`\\b${core[1]}\\b`), `${name}: err.profile_limit doesn't say ${core[1]}`);
  }
});
