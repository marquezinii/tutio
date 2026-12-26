import { expect, it } from "vitest";
import { rowStop } from "./rowStop";

// A row as the window's width makes it (`--gutter`, `--poster-w`), and the arrow pressed on it.
function row(width: number, count = 50) {
  const clamp = (lo: number, v: number, hi: number) => Math.min(hi, Math.max(lo, v));
  const [margin, card, gap] = [clamp(28, width * 0.04, 64), clamp(140, width * 0.11, 186), 14];
  const cards = Array.from({ length: count }, (_, i) => ({ i, left: margin + i * (card + gap), right: margin + i * (card + gap) + card }));
  const end = cards.at(-1)!.right + margin - width;
  let at = 0;
  return (dir: 1 | -1) => {
    const stop = rowStop(cards, { left: at, right: at + width }, margin, dir);
    // The browser stops at both ends, and at whole pixels.
    if (stop) at = Math.round(clamp(0, stop.left - margin, end));
    return { first: stop?.i, at };
  };
}

it.each([
  [1366, [7, 14, 21, 14, 7, 0]],
  [1920, [9, 18, 27, 18, 9, 0]],
  [2560, [12, 24, 36, 24, 12, 0]],
])("at_%i_wide_the_arrows_stop_at_whole_cards_and_find_the_same_ones_back", (width, stops) => {
  const press = row(width);
  expect(stops.map((_, i) => press(i < 3 ? 1 : -1).first)).toEqual(stops);
  expect(press(-1)).toEqual({ first: undefined, at: 0 });
});

it("the_last_page_ends_at_the_last_card_and_goes_back_to_whole_ones", () => {
  const press = row(1366, 12);
  press(1);
  const end = press(1).at;
  expect(press(1)).toEqual({ first: undefined, at: end });
  expect(press(-1)).toEqual({ first: 0, at: 0 });
});
