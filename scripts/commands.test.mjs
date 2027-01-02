// The apps only answer commands their window's capability allows (build.rs hands Tauri the
// command list from the generate_handler! blocks). A command registered but not allowed fails
// at run time in the real app only: the interface's tests run over a mock and would not see it.
// Run: node --test scripts/commands.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");

function handlers(file) {
  return read(file)
    .split("generate_handler![")
    .slice(1)
    .flatMap((block) => block.slice(0, block.indexOf("]")).split(","))
    .map((e) => e.trim())
    .filter(Boolean)
    .map((e) => e.split("::").pop());
}

const shared = handlers("crates/tutio-shell/src/lib.rs");
const apps = {
  desktop: [...shared, ...handlers("apps/desktop/src-tauri/src/lib.rs")],
  android: [...shared, ...handlers("apps/android/src-tauri/src/lib.rs")],
};

test("handler_lists_are_read", () => {
  assert.ok(shared.length > 40, `only ${shared.length} shared commands`);
  assert.ok(shared.includes("start_error") && apps.android.includes("device_insets"));
});

for (const [app, commands] of Object.entries(apps)) {
  test(`${app}_capability_allows_exactly_its_commands`, () => {
    const cap = JSON.parse(read(`apps/${app}/src-tauri/capabilities/default.json`));
    const allowed = cap.permissions.filter((p) => p.startsWith("allow-")).sort();
    const wanted = commands.map((c) => `allow-${c.replaceAll("_", "-")}`).sort();
    assert.deepEqual(allowed, wanted);
  });
}

// An app's own handler is only asked for the names beside it (`Platform::commands`).
for (const app of Object.keys(apps)) {
  test(`${app}_names_each_command_of_its_own`, () => {
    const file = `apps/${app}/src-tauri/src/lib.rs`;
    const names = [.../commands: &\[([^\]]*)\]/.exec(read(file))[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
    assert.deepEqual(names.sort(), handlers(file).sort());
  });
}

test("every_command_the_interface_calls_is_registered", () => {
  const map = read("packages/ui/src/lib/commands.ts");
  const called = [...map.matchAll(/^ {2}([a-z_]+): true,$/gm)].map((m) => m[1]);
  assert.ok(called.length > 40, `only ${called.length} commands read from commands.ts`);
  const registered = new Set([...apps.desktop, ...apps.android]);
  assert.deepEqual(called.filter((c) => !registered.has(c)), []);
});
