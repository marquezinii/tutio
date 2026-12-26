// The time and the day as they pass, for a page left open: what a page works out from them is worked
// out again. It looks once a minute, and as the window comes back (a computer that slept).
import { createSubscriber } from "svelte/reactivity";
import { localKey } from "./calendar";

const LOOK_MS = 60_000;

const passes = createSubscriber((update) => {
  const timer = setInterval(update, LOOK_MS);
  document.addEventListener("visibilitychange", update);
  return () => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", update);
  };
});

/** Now, in milliseconds, to the minute. Read it in a `$derived`: an effect that reads it would run
 * again every minute. */
export function now(): number {
  passes();
  return Date.now();
}

/** Today on this device's calendar, `YYYY-MM-DD`. */
export const today = () => localKey(new Date(now()));
