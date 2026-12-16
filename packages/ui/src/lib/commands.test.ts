import { describe, expect, it } from "vitest";
import desktop from "../../../../apps/desktop/src-tauri/src/lib.rs?raw";
import android from "../../../../apps/android/src-tauri/src/lib.rs?raw";
import shell from "../../../../crates/tutio-shell/src/lib.rs?raw";
import { COMMANDS } from "./commands";

/** Function names inside each `tauri::generate_handler![…]`. */
const handlers = (src: string) => [...src.matchAll(/generate_handler!\[([^\]]*)\]/g)].flatMap((m) =>
    [...m[1].matchAll(/(\w+)\s*(?:,|$)/g)].map((n) => n[1]),
  );

describe("command map", () => {
  it("every_registered_command_is_typed", () => {
    const registered = new Set([
      ...handlers(shell),
      ...handlers(desktop),
      ...handlers(android),
    ]);
    expect(registered.size).toBeGreaterThan(50);
    const typed = new Set<string>(COMMANDS);
    expect([...registered].filter((c) => !typed.has(c))).toEqual([]);
    expect([...typed].filter((c) => !registered.has(c))).toEqual([]);
  });
});
