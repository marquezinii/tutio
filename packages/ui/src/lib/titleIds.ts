// A film's card and its page can go by different ids (ADR 0006): a TMDB catalog lists `tmdb:603`,
// and the title's own page names `tt0133093`, which what the person does there is kept under. The
// pairs this device has met, so that the card knows what is the film's too: no add-on is asked.
import { onDevice } from "./pageStorage";

const KEY = "tutio.titleIds";
const MAX = 300;

function pairs(): [string, string][] {
  try {
    const kept: unknown = JSON.parse(onDevice.get(KEY) ?? "[]");
    return Array.isArray(kept) ? kept.filter((p) => Array.isArray(p) && p.length === 2) : [];
  } catch {
    return [];
  }
}
let known: Map<string, string> | null = null;
/** What `known` was read from: another tab, or signing out, may have changed it. */
let read: string | null = null;
function byCard(): Map<string, string> {
  const now = onDevice.get(KEY);
  if (!known || now !== read) [known, read] = [new Map(pairs()), now];
  return known;
}

/** The title opened from the card `card` goes by `page`. */
export function noteTitleId(card: string, page: string) {
  if (card === page || byCard().get(card) === page) return;
  const others = pairs().filter(([id]) => id !== card);
  onDevice.set(KEY, JSON.stringify([...others, [card, page]].slice(-MAX)));
}

/** The other id the title of this card goes by, when its page has been open here. */
export const pageIdOf = (card: string): string | undefined => byCard().get(card);
