import { expect, it } from "vitest";
import { type FilmHdr, hdrName, hdrShown, nitsOf, screenHdr } from "./hdr";
import type { ScreenInfo } from "./types";

const tv: ScreenInfo = { name: "TV", hdr: true, on: false, nits: 800, gains: true, adapts: false };
const dim: ScreenInfo = { ...tv, nits: 248.38, gains: false };
const plain: ScreenInfo = { ...tv, hdr: false, nits: null, gains: false };
const film = (screen: ScreenInfo | null, shown = false): FilmHdr => ({ format: "hdr10Plus", shown, screen, offer: false });

it("says how the film is shown, and what keeps it from HDR", () => {
  expect(hdrName(film(tv))).toBe("HDR10+");
  expect(hdrShown(film({ ...tv, on: true }, true))).toBe("hdr.shown");
  expect(hdrShown(film(tv))).toBe("hdr.adaptedOff");
  expect(hdrShown(film(dim))).toBe("hdr.adaptedDim");
  expect(hdrShown(film(plain))).toBe("hdr.adaptedNone");
  // Between turning HDR on and the first picture in it, or with a screen nobody knows: no reason is made up.
  expect(hdrShown(film({ ...tv, on: true }))).toBe("hdr.adapted");
  expect(hdrShown(film(null))).toBe("hdr.adapted");
  expect(nitsOf(dim)).toEqual({ nits: 248 });
});

it("says what each screen does with HDR", () => {
  expect([tv, { ...tv, nits: null }, dim, plain].map(screenHdr)).toEqual(["hdr.screenNits", "hdr.screen", "hdr.screenDim", "hdr.screenNone"]);
});
