import { describe, expect, it } from "vitest";
import webCrate from "../../../../crates/tutio-web/src/lib.rs?raw";
import { COMMANDS } from "./commands";
import { LOCAL_COMMANDS, UNSUPPORTED } from "./web.svelte";

/** The names in one `pub const NAME: &[&str] = &[...]` of crates/tutio-web. */
const listed = (name: string) => {
  const m = webCrate.match(new RegExp(`pub const ${name}: &\\[&str\\] = &\\[([^\\]]*)\\]`));
  if (!m) throw new Error(`${name} not found`);
  return [...m[1].matchAll(/"(\w+)"/g)].map((x) => x[1]);
};

describe("the web version", () => {
  it("answers_every_command_in_exactly_one_place", () => {
    const worker = listed("COMMANDS");
    expect(worker.length).toBeGreaterThan(40);
    const owners = (cmd: string) =>
      [worker.includes(cmd), LOCAL_COMMANDS.includes(cmd as never), UNSUPPORTED.includes(cmd as never)].filter(Boolean).length;
    expect(COMMANDS.filter((c) => owners(c) !== 1)).toEqual([]);
    // Nothing the worker answers is missing from the interface's map, or answered twice.
    const typed = new Set<string>(COMMANDS);
    expect(worker.filter((c) => !typed.has(c))).toEqual([]);
    expect(new Set(worker).size).toBe(worker.length);
  });

  it("keeps_its_own_commands_out_of_the_interface", () => {
    const typed = new Set<string>(COMMANDS);
    expect(listed("WORKER_COMMANDS").filter((c) => typed.has(c))).toEqual([]);
  });
});
