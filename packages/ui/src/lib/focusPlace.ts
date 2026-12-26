// Going back to a page left by a link that was followed from the keyboard: the focus returns to that
// link, as the scroll does to its place (SvelteKit leaves it at the start of the page). From a
// component that outlives the pages.
import { snapshot } from "$app/navigation";

/** The link that was followed, and how far down the screen it was. */
interface Place {
  href: string;
  top: number;
}

/** Rows are built as they come near the screen, a moment after the page. */
const LOOK_MS = 1000;
/** The same title may be in another row: that one is further away than this. */
const NEAR_PX = 120;

function find({ href, top }: Place): HTMLElement | undefined {
  const away = (a: HTMLElement) => Math.abs(a.getBoundingClientRect().top - top);
  return [...document.querySelectorAll<HTMLElement>(`main a[href="${CSS.escape(href)}"]`)]
    .filter((a) => away(a) < NEAR_PX)
    .sort((a, b) => away(a) - away(b))[0];
}

/** Brings a card into its row's sight, without moving the page. */
function showInRow(link: HTMLElement) {
  const row = link.closest(".scroll-x");
  if (!row) return;
  const [card, seen] = [link.getBoundingClientRect(), row.getBoundingClientRect()];
  if (card.left >= seen.left && card.right <= seen.right) return;
  const left = row.scrollLeft + card.left - seen.left - (seen.width - card.width) / 2;
  row.scrollTo({ left, behavior: "instant" });
}

export function keepFocusPlace() {
  let frame = 0;
  function stop() {
    cancelAnimationFrame(frame);
    removeEventListener("keydown", stop, true);
    removeEventListener("pointerdown", stop, true);
  }
  function look(place: Place, until: number) {
    // Somebody is using the page already, or it put the focus somewhere itself (Search).
    if (document.activeElement !== document.body) return stop();
    const link = find(place);
    if (link) {
      link.focus({ preventScroll: true });
      showInRow(link);
    }
    if (link || performance.now() > until) return stop();
    frame = requestAnimationFrame(() => look(place, until));
  }
  snapshot<Place | null>({
    id: "focus",
    capture() {
      stop();
      const at = document.activeElement;
      const href = at?.matches("main a:focus-visible") ? at.getAttribute("href") : null;
      return at && href ? { href, top: at.getBoundingClientRect().top } : null;
    },
    restore(place) {
      if (!place) return;
      addEventListener("keydown", stop, true);
      addEventListener("pointerdown", stop, true);
      look(place, performance.now() + LOOK_MS);
    },
  });
}
