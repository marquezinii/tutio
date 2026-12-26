/** A card's edges and a row's window over them, in the row's own coordinates. */
interface Span {
  left: number;
  right: number;
}

/**
 * Where an arrow takes a row (components/Shelf.svelte): the card that comes to the margin, in line
 * with the row's title. Forward, the first one that wasn't whole; back, as far as keeps the one
 * before the first in sight, so the same stops are found both ways. Undefined: nothing that way.
 */
export function rowStop<T extends Span>(cards: T[], seen: Span, margin: number, dir: 1 | -1): T | undefined {
  // A pixel of room: a scroll stops at a whole pixel, a card may not.
  if (dir > 0) return cards.find((c) => c.right > seen.right - margin + 1);
  const before = cards.findLast((c) => c.left < seen.left + margin - 1);
  return before && cards.find((c) => c.left >= before.right - (seen.right - seen.left - 2 * margin) - 1);
}
