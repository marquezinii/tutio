// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("$app/navigation", () => ({ goto: vi.fn(async () => {}) }));

/** A service worker as far as pwa.svelte.ts goes: a state that changes, and the messages it got. */
class FakeWorker extends EventTarget {
  asked: unknown[] = [];
  constructor(public state: string) {
    super();
  }
  postMessage(m: unknown) {
    this.asked.push(m);
  }
  become(state: string) {
    this.state = state;
    this.dispatchEvent(new Event("statechange"));
  }
}

const registration = { installing: null as FakeWorker | null, waiting: null as FakeWorker | null, active: null as FakeWorker | null, update: vi.fn(async () => {}) };
const workers = Object.assign(new EventTarget(), {
  controller: null as FakeWorker | null,
  register: vi.fn(async () => registration),
  getRegistration: vi.fn(async () => registration),
});
const reload = vi.fn();
let path = "/";
let hidden = false;

/** What each opened page listened to, for the next one to start alone. */
let listening: (() => void)[] = [];
/** The module anew, as a page that just opened has it. */
async function opened() {
  for (const target of [document, window, workers]) {
    const listen = target.addEventListener.bind(target);
    vi.spyOn(target as EventTarget, "addEventListener").mockImplementation((type, heard, options) => {
      listen(type, heard as EventListener, options);
      listening.push(() => target.removeEventListener(type, heard as EventListener));
    });
  }
  vi.resetModules();
  return import("./pwa.svelte");
}

function away(is: boolean) {
  hidden = is;
  document.dispatchEvent(new Event("visibilitychange"));
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  Object.assign(registration, { installing: null, waiting: null, active: new FakeWorker("activated") });
  workers.controller = registration.active;
  Object.defineProperty(navigator, "serviceWorker", { value: workers, configurable: true });
  Object.defineProperty(document, "hidden", { get: () => hidden, configurable: true });
  vi.stubGlobal("location", { get pathname() { return path; }, reload, origin: "https://app.example" });
  path = "/";
  hidden = false;
});
afterEach(() => {
  for (const stop of listening.splice(0)) stop();
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

describe("a version that waits", () => {
  it("comes in as the page opens, which then opens again with it", async () => {
    const { enterNewVersion } = await opened();
    const waiting = (registration.waiting = new FakeWorker("installed"));
    const entered = enterNewVersion();
    await vi.advanceTimersByTimeAsync(0);
    expect(waiting.asked).toEqual(["enter"]);
    expect(reload).not.toHaveBeenCalled();
    workers.dispatchEvent(new Event("controllerchange"));
    expect(await entered).toBe(true);
    expect(reload).toHaveBeenCalledOnce();
  });

  it("doesn't keep the page from opening when it can't come in", async () => {
    const { enterNewVersion } = await opened();
    // None waits.
    expect(await enterNewVersion()).toBe(false);
    // It never takes over.
    registration.waiting = new FakeWorker("installed");
    const entered = enterNewVersion();
    await vi.advanceTimersByTimeAsync(5000);
    expect(await entered).toBe(false);
    // A forced reload: the page didn't come from what is kept.
    workers.controller = null;
    expect(await enterNewVersion()).toBe(false);
    expect(reload).not.toHaveBeenCalled();
  });

  it("comes in after a minute away, never over a film, a text half written or a hold", async () => {
    const { holdProgram, keepProgram } = await opened();
    await keepProgram();
    const waiting = (registration.waiting = new FakeWorker("installed"));
    const minuteAway = async () => {
      away(true);
      await vi.advanceTimersByTimeAsync(60_000);
      away(false);
      return waiting.asked.splice(0).length > 0;
    };
    path = "/player";
    expect(await minuteAway()).toBe(false);
    path = "/";
    document.body.innerHTML = "<input>";
    document.querySelector("input")!.focus();
    expect(await minuteAway()).toBe(false);
    document.querySelector("input")!.blur();
    holdProgram(90_000);
    expect(await minuteAway()).toBe(false);
    // Back before the minute is over: being used.
    await vi.advanceTimersByTimeAsync(60_000);
    away(true);
    await vi.advanceTimersByTimeAsync(30_000);
    away(false);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(waiting.asked).toEqual([]);
    expect(await minuteAway()).toBe(true);
  });
});

describe("beside the tab that has Tutio open", () => {
  /** The core's worker as far as web.svelte.ts goes: what it says is said by the test. */
  class Core {
    static all: Core[] = [];
    onmessage: ((e: { data: { type: string } }) => void) | null = null;
    onerror = null;
    constructor() {
      Core.all.push(this);
    }
    postMessage() {}
    terminate() {}
  }
  /** Whether another page holds the database's lock: a request for it then times out. */
  let held = false;

  beforeEach(() => {
    Core.all = [];
    held = false;
    vi.stubGlobal("Worker", Core);
    const request = async (_name: string, _options: unknown, granted: () => unknown) => {
      if (held) throw new DOMException("The request was aborted.", "AbortError");
      return granted();
    };
    Object.defineProperty(navigator, "locks", { value: { request }, configurable: true });
  });

  /** The page opens with a version waiting, and asks its first thing of the core. */
  async function opening() {
    await opened();
    const waiting = (registration.waiting = new FakeWorker("installed"));
    const { webInvoke } = await import("./web.svelte");
    webInvoke("addons_list").catch(() => {});
    await vi.advanceTimersByTimeAsync(5000);
    return waiting;
  }

  it("a new tab leaves the waiting version waiting", async () => {
    held = true;
    const waiting = await opening();
    expect(waiting.asked).toEqual([]);
    expect(Core.all).toHaveLength(1);
  });

  it("the only tab lets it in as it opens", async () => {
    const waiting = await opening();
    expect(waiting.asked).toEqual(["enter"]);
  });

  it("a tab that was taken over doesn't let one in either", async () => {
    await opened();
    const { webInvoke } = await import("./web.svelte");
    webInvoke("addons_list").catch(() => {});
    await vi.advanceTimersByTimeAsync(0);
    Core.all[0].onmessage!({ data: { type: "ready" } });
    await vi.advanceTimersByTimeAsync(0);
    const waiting = (registration.waiting = new FakeWorker("installed"));
    // As the worker says when another tab has the database.
    Core.all[0].onmessage!({ data: { type: "busy" } });
    away(true);
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(waiting.asked).toEqual([]);
  });
});

describe("what Settings says of the versions", () => {
  it("nothing where the browser keeps no program", async () => {
    Object.defineProperty(navigator, "serviceWorker", { value: undefined, configurable: true });
    const { checkProgram, keepProgram, programStatus } = await opened();
    await keepProgram();
    expect(programStatus()).toMatchObject({ supported: false, ready: null });
    expect(await checkProgram()).toMatchObject({ supported: false });
  });

  it("up to date, downloading, ready, or that it couldn't look", async () => {
    const { checkProgram, keepProgram, programStatus } = await opened();
    await keepProgram();
    expect(programStatus()).toMatchObject({ supported: true, busy: null, ready: null, upToDate: true });
    expect(await checkProgram()).toMatchObject({ busy: null, upToDate: true, error: null });

    const coming = new FakeWorker("installing");
    registration.update.mockImplementationOnce(async () => void (registration.installing = coming));
    const looked = checkProgram();
    await vi.advanceTimersByTimeAsync(0);
    expect(programStatus()).toMatchObject({ busy: "downloading", upToDate: false });
    Object.assign(registration, { installing: null, waiting: coming });
    coming.become("installed");
    expect(await looked).toMatchObject({ busy: null, ready: "new", upToDate: false });

    registration.waiting = null;
    registration.update.mockRejectedValueOnce(new TypeError("offline"));
    expect(await checkProgram()).toMatchObject({ busy: null, error: "update_failed" });
  });

  it("the first time it is kept is no update", async () => {
    const { keepProgram, programStatus } = await opened();
    Object.assign(registration, { active: null, installing: new FakeWorker("installing") });
    await keepProgram();
    expect(programStatus()).toMatchObject({ busy: null, ready: null, upToDate: true });
  });

  it("a page left open looks again when it comes back, once an hour at most", async () => {
    const { keepProgram } = await opened();
    await keepProgram();
    away(true);
    away(false);
    expect(registration.update).not.toHaveBeenCalled();
    away(true);
    await vi.advanceTimersByTimeAsync(3_600_001);
    away(false);
    expect(registration.update).toHaveBeenCalledOnce();
  });
});

describe("installing", () => {
  it("is offered when the browser does, asked once, and gone once installed", async () => {
    const { install, pwa, watchInstall } = await opened();
    const installed = vi.fn();
    watchInstall(installed);
    expect(pwa.offer).toBeNull();
    const event = Object.assign(new Event("beforeinstallprompt", { cancelable: true }), { prompt: vi.fn(async () => {}) });
    dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(pwa.offer).toBe("ask");
    await install();
    await install();
    expect(event.prompt).toHaveBeenCalledOnce();
    expect(pwa.offer).toBeNull();
    dispatchEvent(new Event("appinstalled"));
    expect(installed).toHaveBeenCalledOnce();
  });

  it("is told by hand where only the browser's menu can", async () => {
    const { byHand } = await opened();
    const safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Safari/605.1.15";
    const iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Mobile/15E148 Safari/604.1";
    const chrome = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0.0.0 Safari/537.36";
    expect(byHand(iphone, 5)).toBe("ios");
    expect(byHand(safari, 5)).toBe("ios"); // an iPad
    expect(byHand(safari, 0)).toBe("mac");
    expect(byHand(chrome, 0)).toBeNull();
    expect(byHand("Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:148.0) Gecko/20100101 Firefox/148.0", 0)).toBeNull();
  });
});
