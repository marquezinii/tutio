/**
 * Counts `secs` seconds down: `tick` with what is left, once a second, then `done` once.
 * Returns how to call it off.
 *
 * The end has a timer of its own instead of being the last tick. Minimized for five minutes, a
 * page's repeating timers run only once a minute (the browser counts it as silent: mpv plays the
 * sound), so counting ticks turned eight seconds into several minutes. One timer set on its own
 * isn't slowed down like that.
 */
export function countdown(secs: number, tick: (left: number) => void, done: () => void): () => void {
  const until = Date.now() + secs * 1000;
  const ticks = setInterval(() => tick(Math.max(1, Math.round((until - Date.now()) / 1000))), 1000);
  const end = setTimeout(() => {
    clearInterval(ticks);
    done();
  }, secs * 1000);
  return () => {
    clearInterval(ticks);
    clearTimeout(end);
  };
}
