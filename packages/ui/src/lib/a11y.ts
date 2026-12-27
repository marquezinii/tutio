// Keyboard and screen-reader behaviour shared by the dialogs and menus.

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** Controls inside `root` that Tab can reach, in order. */
function focusables(root: ParentNode): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => !el.closest("[inert]"));
}

// How many open dialogs made each element inert, and which ones were inert before any did:
// dialogs can stack and close in any order.
const inertBy = new Map<HTMLElement, number>();
const inertBefore = new Set<HTMLElement>();

function makeInert(el: HTMLElement) {
  const n = inertBy.get(el) ?? 0;
  if (n === 0 && el.inert) inertBefore.add(el);
  inertBy.set(el, n + 1);
  el.inert = true;
}

function release(el: HTMLElement) {
  const n = (inertBy.get(el) ?? 1) - 1;
  if (n > 0) return void inertBy.set(el, n);
  inertBy.delete(el);
  if (inertBefore.delete(el)) return;
  el.inert = false;
}

/**
 * `use:modal` on a dialog that blocks the app: the rest of the page is inert (Tab and screen
 * readers stay inside), also what appears while it is open, the first control gets focus, Esc
 * calls `onEscape` when given, and focus goes back to whatever had it once the dialog closes.
 * `focusSelf` (a dialog with tabindex="-1" that opens on its own, e.g. at launch): the dialog
 * takes focus instead of its first control, so no focus ring is drawn before anyone touched
 * the keyboard; Tab still goes to the first control.
 */
export function modal(node: HTMLElement, opts: { onEscape?: () => void; focusSelf?: boolean } = {}) {
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const made = new Set<HTMLElement>();
  const chain: HTMLElement[] = [];
  for (let el: HTMLElement | null = node; el && el !== document.body; el = el.parentElement) chain.push(el);
  // `data-modal-keep` opts out: the window's own controls (close, minimise, drag) must keep
  // working under any dialog, and an inert element takes no clicks at all, nor does what is in
  // it: around a kept part, only the rest is covered.
  const cover = (sibling: Element, keep?: HTMLElement) => {
    if (sibling === keep || sibling.hasAttribute("data-modal-keep")) return;
    if (sibling.querySelector("[data-modal-keep]")) {
      for (const part of sibling.children) cover(part);
    } else if (sibling instanceof HTMLElement && !made.has(sibling)) {
      made.add(sibling);
      makeInert(sibling);
    }
  };
  for (const el of chain) for (const sibling of el.parentElement?.children ?? []) cover(sibling, el);
  // Siblings added later (a toast, the update card) are covered as they arrive.
  const observer = typeof MutationObserver === "undefined" ? null : new MutationObserver((records) => {
    for (const r of records) {
      const keep = chain.find((el) => el.parentElement === r.target);
      if (keep) for (const added of r.addedNodes) if (added instanceof Element) cover(added, keep);
    }
  });
  for (const el of chain) if (el.parentElement) observer?.observe(el.parentElement, { childList: true });
  queueMicrotask(() => {
    if (node.contains(document.activeElement)) return;
    const self = node.hasAttribute("tabindex") ? node : null;
    const first = opts.focusSelf && self ? self : (node.querySelector<HTMLElement>("[autofocus]") ?? focusables(node)[0]);
    (first ?? self)?.focus({ preventScroll: true });
  });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape" && opts.onEscape && !e.defaultPrevented) {
      e.preventDefault();
      opts.onEscape();
    }
  };
  node.addEventListener("keydown", onKey);
  return {
    update(next: { onEscape?: () => void; focusSelf?: boolean }) {
      opts = next ?? {};
    },
    destroy() {
      observer?.disconnect();
      node.removeEventListener("keydown", onKey);
      for (const el of made) release(el);
      // The page is where the person left it, also when what had the focus is out of sight there.
      if (opener?.isConnected) opener.focus({ preventScroll: true });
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
