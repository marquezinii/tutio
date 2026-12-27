import type { Window } from "@tauri-apps/api/window";

/**
 * Tells whether the window is maximized: now, and each time that may have changed, whoever did it
 * (the bar's button, a double click on it, Win + ↑). Call what it returns to stop.
 */
export function watchMaximized(win: Pick<Window, "isMaximized" | "onResized">, tell: (maximized: boolean) => void): () => void {
  let over = false;
  const ask = () =>
    void win.isMaximized().then(
      (maximized) => {
        if (!over) tell(maximized);
      },
      () => {},
    );
  ask();
  const listening = win.onResized(ask);
  return () => {
    over = true;
    listening.then((off) => off(), () => {});
  };
}
