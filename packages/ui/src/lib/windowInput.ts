// The Windows app's window is a WebView with the browser's own keys switched off
// (`browserAcceleratorKeys` in tauri.conf.json): F5 or Ctrl+R in the middle of a film would
// reload the page and leave the film playing out of sight. The ones an app keeps come from here.

interface KeyLike {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

/** What a key means to the window itself, whatever page is open. */
export function windowKey(e: KeyLike): "back" | "forward" | null {
  if (e.key === "BrowserBack") return "back";
  if (e.key === "BrowserForward") return "forward";
  if (!e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) return null;
  return e.key === "ArrowLeft" ? "back" : e.key === "ArrowRight" ? "forward" : null;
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
