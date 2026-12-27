import { expect, it } from "vitest";
import { alike, stretched } from "./wideArt";

it("the_larger_file_is_for_where_the_first_is_stretched", () => {
  const drawn = (naturalWidth: number, clientWidth: number, clientHeight: number, density = 1) =>
    stretched({ naturalWidth, clientWidth, clientHeight }, density);
  expect(drawn(1280, 1280, 640)).toBe(false);
  expect(drawn(1280, 1920, 820)).toBe(true);
  expect(drawn(1920, 1920, 820)).toBe(false);
  // Tall and narrow, it is the height that stretches it.
  expect(drawn(1280, 1000, 860)).toBe(true);
  expect(drawn(1280, 1280, 640, 2)).toBe(true);
});

it("another_picture_is_told_from_the_same_one_in_another_size", () => {
  const picture = (...grey: number[]) => grey.flatMap((g) => [g, g, g, 255]);
  expect(alike(picture(10, 200, 90), picture(16, 192, 97))).toBe(true);
  expect(alike(picture(10, 200, 90), picture(90, 200, 10))).toBe(false);
});
