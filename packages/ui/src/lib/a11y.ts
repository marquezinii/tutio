// Keyboard and screen-reader behaviour shared by the dialogs and menus.

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** Controls inside `root` that Tab can reach, in order. */
export function focusables(root: ParentNode): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => !el.closest("[inert]"));
}

/**
 * `use:modal` on a dialog that blocks the app: the rest of the page is inert (Tab and screen
 * readers stay inside), the first control gets focus, Esc calls `onEscape` when given, and
 * focus goes back to whatever had it once the dialog closes.
 */
export function modal(node: HTMLElement, opts: { onEscape?: () => void } = {}) {
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const made: HTMLElement[] = [];
  for (let el: HTMLElement | null = node; el && el !== document.body; el = el.parentElement) {
    for (const sibling of el.parentElement?.children ?? []) {
      if (sibling !== el && sibling instanceof HTMLElement && !sibling.inert) {
        sibling.inert = true;
        made.push(sibling);
      }
    }
  }
  queueMicrotask(() => {
    if (node.contains(document.activeElement)) return;
    const first = node.querySelector<HTMLElement>("[autofocus]") ?? focusables(node)[0];
    (first ?? (node.hasAttribute("tabindex") ? node : null))?.focus();
  });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape" && opts.onEscape && !e.defaultPrevented) {
      e.preventDefault();
      opts.onEscape();
    }
  };
  node.addEventListener("keydown", onKey);
  return {
    update(next: { onEscape?: () => void }) {
      opts = next ?? {};
    },
    destroy() {
      node.removeEventListener("keydown", onKey);
      for (const el of made) el.inert = false;
      if (opener?.isConnected) opener.focus();
    },
  };
}

/**
 * Arrow keys, Home and End move between the items of a menu (`[role=menuitem]`, or any
 * button inside `menu`); Esc calls `close`. Returns true when it handled the key.
 */
export function menuKey(e: KeyboardEvent, menu: HTMLElement, close: () => void): boolean {
  const items = [...menu.querySelectorAll<HTMLElement>('[role^="menuitem"], button')].filter(
    (el) => !(el as HTMLButtonElement).disabled,
  );
  const at = items.indexOf(document.activeElement as HTMLElement);
  const go = (i: number) => items[(i + items.length) % items.length]?.focus();
  switch (e.key) {
    case "ArrowDown":
      go(at + 1);
      break;
    case "ArrowUp":
      go(at < 0 ? items.length - 1 : at - 1);
      break;
    case "Home":
      go(0);
      break;
    case "End":
      go(items.length - 1);
      break;
    case "Escape":
      close();
      break;
    default:
      return false;
  }
  e.preventDefault();
  return true;
}

/** `use:focusIn` on a menu that just opened: its chosen item (else the first) takes focus. */
export function focusIn(node: HTMLElement) {
  queueMicrotask(() =>
    (node.querySelector<HTMLElement>('[aria-checked="true"]') ?? focusables(node)[0])?.focus(),
  );
}
