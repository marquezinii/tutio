// Tutio in the browser: the core (crates/tutio-web, built to ./pkg) in a dedicated worker, the
// one place a page can open the database in the browser's private storage (OPFS). The page
// (packages/ui/src/lib/web.svelte.ts) talks to it with messages:
//   page → worker  {type: "start", take}            open the database (take: wait for another tab to let go)
//                  {type: "call", id, cmd, args}    run one command (args: JSON text)
//   worker → page  {type: "ready"} | {type: "busy"}
//                  {type: "failed", error, database, program}    (database: it is there and doesn't
//                                                     open; program: the core didn't come)
//                  {type: "result", id, ok, value | error}
//                  {type: "event", name, payload}    sync-changed, addons-changed, streams, subtitles
//                                                     (payload: JSON text)
// One tab owns the database at a time: the worker holds a Web Lock for as long as it lives
// (closing the tab, or terminating the worker, lets go of it).
import init, { call, start } from "./pkg/tutio_web.js";

const LOCK = "tutio-database";
/** The files are still in somebody's hands: for a moment, not broken. */
const HELD = /NoModificationAllowed|InvalidState|access handle/i;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Opens the database. Right after a reload or a tab letting go, the old worker's file handles
 * can outlive it for a moment (NoModificationAllowedError): try again a few times. */
async function open() {
  for (let attempt = 1; ; attempt++) {
    try {
      await start((name, payload) => postMessage({ type: "event", name, payload }));
      return;
    } catch (e) {
      if (!HELD.test(String(e)) || attempt >= 20) throw e;
      await sleep(150 * attempt);
    }
  }
}

let starting = false;

function begin(take) {
  if (starting) return;
  if (!navigator.locks?.request) {
    postMessage({ type: "failed", error: "Web Locks API unavailable", database: false });
    return;
  }
  starting = true;
  navigator.locks
    .request(LOCK, { ifAvailable: !take }, async (lock) => {
      if (!lock) {
        starting = false;
        postMessage({ type: "busy" });
        return;
      }
      let loaded = false;
      try {
        await init();
        loaded = true;
        await open();
      } catch (e) {
        starting = false;
        postMessage({ type: "failed", error: String(e), database: loaded && !HELD.test(String(e)), program: !loaded });
        return;
      }
      postMessage({ type: "ready" });
      // Held until the worker ends.
      await new Promise(() => {});
    })
    .catch((e) => {
      starting = false;
      postMessage({ type: "failed", error: String(e), database: false });
    });
}

self.onmessage = async ({ data }) => {
  if (data.type === "start") return begin(Boolean(data.take));
  if (data.type !== "call") return;
  try {
    // The page sends the arguments as JSON text already (`callMessage` in web.svelte.ts).
    const value = await call(data.cmd, data.args ?? "{}");
    postMessage({ type: "result", id: data.id, ok: true, value });
  } catch (e) {
    postMessage({ type: "result", id: data.id, ok: false, error: String(e?.message ?? e) });
  }
};
