// Events of Tutio in the browser, as `listen` delivers them: from the worker (`sync-changed`,
// `addons-changed`, `streams`) and from the page's own `<video>` (`player`, webPlayer.ts).
import type { EventCallback } from "@tauri-apps/api/event";

const listeners = new Map<string, Set<EventCallback<unknown>>>();

/** Hands `payload` to everyone listening to `event`. */
export function emitWeb(event: string, payload: unknown = undefined) {
  for (const cb of [...(listeners.get(event) ?? [])]) cb({ event, id: 0, payload });
}

/** `listen` for the browser. */
export function webListen<T>(event: string, cb: EventCallback<T>): Promise<() => void> {
  const set = listeners.get(event) ?? new Set();
  listeners.set(event, set);
  const handler = cb as EventCallback<unknown>;
  set.add(handler);
  return Promise.resolve(() => {
    set.delete(handler);
    if (set.size === 0) listeners.delete(event);
  });
}
