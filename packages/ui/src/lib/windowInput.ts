// The Windows app's window is a WebView with the browser's own keys switched off
// (`browserAcceleratorKeys` in tauri.conf.json): F5 or Ctrl+R in the middle of a film would
// reload the page and leave the film playing out of sight. The ones an app keeps come from here.

interface KeyLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

export type Zoom = "larger" | "smaller" | "normal";

/** What a key means to the window itself, whatever page is open. */
export function windowKey(e: KeyLike): "back" | "forward" | Zoom | null {
  if (e.key === "BrowserBack") return "back";
  if (e.key === "BrowserForward") return "forward";
  if (e.ctrlKey && !e.altKey && !e.metaKey) {
    if (e.key === "+" || e.key === "=") return "larger";
    if (e.key === "-") return "smaller";
    // By its place: a French keyboard types à there.
    if (e.key === "0" || e.code === "Digit0") return "normal";
  }
  if (!e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) return null;
  return e.key === "ArrowLeft" ? "back" : e.key === "ArrowRight" ? "forward" : null;
}

/** A browser's own steps. */
const ZOOMS = [0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

/** The size of everything on screen after one step from `now` (1: as designed). */
export function zoomed(now: number, how: Zoom): number {
  if (how === "normal") return 1;
  const larger = ZOOMS.filter((z) => z > now);
  const smaller = ZOOMS.filter((z) => z < now);
  return (how === "larger" ? larger[0] : smaller.at(-1)) ?? now;
}

/**
 * Whole notches of a mouse wheel, down counting up. Touchpads send many small steps per swipe:
 * the distance adds up first.
 */
export function wheelNotches(): (e: Pick<WheelEvent, "deltaY" | "deltaMode">) => number {
  let far = 0;
  return (e) => {
    far += e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
    const notches = Math.trunc(far / 100);
    far -= notches * 100;
    return notches;
  };
}

const NOT_TEXT = new Set(["button", "checkbox", "color", "file", "image", "radio", "range", "reset", "submit"]);

/**
 * Whether the WebView's right-click menu has something to offer at `target`: pasting an add-on's
 * address, copying a selected text. Elsewhere it is a browser's: "Refresh", "Save as", "Print".
 */
export function keepsMenu(target: Element | null): boolean {
  if (!target) return false;
  if (target instanceof HTMLInputElement) return !NOT_TEXT.has(target.type);
  if (target.closest("textarea, [contenteditable]")) return true;
  const selection = document.getSelection();
  return !!selection?.toString() && selection.getRangeAt(0).intersectsNode(target);
}
