import { describe, expect, it, vi } from "vitest";
import webCrate from "../../../../crates/tutio-web/src/lib.rs?raw";
import { COMMANDS } from "./commands";
import { LOCAL_COMMANDS, UNSUPPORTED, webInvoke } from "./web.svelte";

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

describe("links the page opens", () => {
  it("only the web and an email", async () => {
    const open = vi.fn();
    vi.stubGlobal("window", { open });
    for (const url of ["javascript:alert(1)", "data:text/html,x", "http://plain.example", "file:///C:/x", " https://x"]) {
      await expect(webInvoke("open_link", { url })).rejects.toBe("invalid_url");
    }
    expect(open).not.toHaveBeenCalled();
    await webInvoke("open_link", { url: "https://tutio.online" });
    await webInvoke("open_link", { url: "mailto:contact@tutio.online" });
    expect(open).toHaveBeenCalledTimes(2);
    vi.unstubAllGlobals();
  });
});

describe("calls to the worker", () => {
  it("carry their arguments as JSON text, so $state proxies never stop a postMessage", async () => {
    const { callMessage } = await import("./web.svelte");
    // A Proxy stands for what `$state` hands out; structured clone (postMessage) refuses one.
    const subtitles = new Proxy([{ url: "https://subs.example.org/a.srt", lang: "por" }], {});
    expect(() => structuredClone({ subtitles })).toThrow();
    const msg = callMessage(7, "web_subtitles", { kind: "movie", stream: { subtitles } });
    expect(() => structuredClone(msg)).not.toThrow();
    expect(msg).toMatchObject({ type: "call", id: 7, cmd: "web_subtitles" });
    expect(JSON.parse(msg.args)).toEqual({
      kind: "movie",
      stream: { subtitles: [{ url: "https://subs.example.org/a.srt", lang: "por" }] },
    });
    expect(callMessage(8, "addons_list", undefined).args).toBe("{}");
  });
});
