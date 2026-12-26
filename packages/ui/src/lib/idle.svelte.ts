import { onDevice } from "./pageStorage";

const KEY = "tutio.askAfterIdle";
export const idleOptions = [0, 5, 15, 30, 60];
const stored = Number(onDevice.get(KEY));
export const idle = $state({ minutes: idleOptions.includes(stored) ? stored : 0 });

export function setIdle(minutes: number) {
  idle.minutes = minutes;
  return onDevice.set(KEY, String(minutes));
}

let last = 0;
let open = 0;

/**
 * For a trailer (its clicks never leave YouTube's frame) and a form that waits for an email or
 * holds something half done: no inactivity while it is open. Returns what to call as it closes.
 */
export function busyWhileOpen() {
  open++;
  return () => {
    open--;
    last = Date.now();
  };
}

/** Background timers can be suspended. Check elapsed wall time before accepting new input. */
export function watchIdle(minutes: number, expired: () => void) {
  last = Date.now();
  let done = false;
  const delay = minutes * 60_000;
  let timer: ReturnType<typeof setTimeout>;
  function check() {
    clearTimeout(timer);
    if (done) return;
    if (open) last = Date.now();
    const left = last + delay - Date.now();
    if (left > 0) timer = setTimeout(check, left);
    else {
      done = true;
      expired();
    }
  }
  function touch() {
    if (Date.now() - last >= delay) check();
    else last = Date.now();
  }
  const events = ["pointerdown", "pointermove", "keydown", "wheel", "input"];
  for (const event of events) document.addEventListener(event, touch, true);
  document.addEventListener("visibilitychange", check);
  check();
  return () => {
    clearTimeout(timer);
    for (const event of events) document.removeEventListener(event, touch, true);
    document.removeEventListener("visibilitychange", check);
  };
}
