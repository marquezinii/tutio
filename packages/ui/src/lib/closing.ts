import type { Window } from "@tauri-apps/api/window";

// While a film is on, the window's X waits for its place to be saved: Tauri holds the window
// open for whoever listens, and closes it once the listener is done. It keeps the listener of a
// page that was reloaded, too, and that one never answers: the page after it has to.
type Closable = Pick<Window, "onCloseRequested">;

let save: (() => Promise<unknown>) | null = null;
let saving: Promise<unknown> | null = null;
/** One save for a close, however many listeners it reaches. */
const finish = async () => {
  await (saving ??= save?.() ?? null);
};

/** The film on screen is saved before the window closes. Call what it returns when it is left. */
export function saveBeforeClosing(win: Closable, last: () => Promise<unknown>): () => void {
  save = last;
  const listening = win.onCloseRequested(finish);
  return () => {
    if (save === last) save = null;
    listening.then((off) => off(), () => {});
  };
}

let answering = false;
/** The page was reloaded in the middle of a film: the close button works again, for good. */
export function answerClosing(win: Closable) {
  if (answering) return;
  answering = true;
  win.onCloseRequested(finish).catch(() => (answering = false));
}
