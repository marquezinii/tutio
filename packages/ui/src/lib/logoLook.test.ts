import { describe, expect, it } from "vitest";
import { logoLook, readableLogo } from "./logoLook";

type Rgba = [number, number, number, number];
const CLEAR: Rgba = [0, 0, 0, 0];

/** A picture `w`×`h` painted by a function of its pixels. */
function picture(w: number, h: number, paint: (x: number, y: number) => Rgba) {
  const data: number[] = [];
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) data.push(...paint(x, y));
  return logoLook(data, w, h);
}
const solid = (c: Rgba) => picture(20, 10, () => c);

describe("a logo the dark page would swallow", () => {
  it("is one in black, dark grey or navy letters", () => {
    expect(solid([0, 0, 0, 255])?.dark).toBe(true);
    expect(solid([70, 70, 72, 255])?.dark).toBe(true);
    expect(solid([0, 0, 110, 255])?.dark).toBe(true);
    // A muted slate blue (The Odyssey's) has too little hue to stand out by it.
    expect(solid([64, 80, 112, 255])?.dark).toBe(true);
  });

  it("isn't one in white, mid grey or a colour of its own", () => {
    expect(solid([255, 255, 255, 255])?.dark).toBe(false);
    expect(solid([140, 140, 140, 255])?.dark).toBe(false);
    // Netflix's red and a horror film's darker one keep their colour.
    expect(solid([229, 9, 20, 255])?.dark).toBe(false);
    expect(solid([150, 0, 0, 255])?.dark).toBe(false);
  });

  it("isn't one whose black is only the outline or the shadow of light letters", () => {
    expect(picture(20, 10, (x) => (x % 2 ? [255, 255, 255, 255] : [0, 0, 0, 255]))?.dark).toBe(false);
    expect(picture(20, 10, (x) => (x < 5 ? [255, 255, 255, 255] : [0, 0, 0, 60]))?.dark).toBe(false);
  });

  it("is one with a small light accent", () => {
    expect(picture(20, 10, (x) => (x < 3 ? [229, 9, 20, 255] : [0, 0, 0, 255]))?.dark).toBe(true);
  });
});

describe("a logo's transparent margins", () => {
  it("are cut on each side", () => {
    const look = picture(100, 50, (x, y) => (x >= 20 && x < 90 && y >= 5 && y < 40 ? [255, 255, 255, 255] : CLEAR));
    expect(look?.margins).toEqual([10, 10, 20, 20]);
  });

  it("are left alone when there are none to speak of", () => {
    expect(solid([255, 255, 255, 255])?.margins).toBeNull();
    expect(picture(200, 200, (x) => (x > 1 ? [255, 255, 255, 255] : CLEAR))?.margins).toBeNull();
  });

  it("don't count a shadow's faint tail as drawing", () => {
    const look = picture(100, 50, (x) => (x < 50 ? [255, 255, 255, 255] : [0, 0, 0, 12]));
    expect(look?.margins).toEqual([0, 50, 0, 0]);
  });

  it("have no answer in an empty picture", () => {
    expect(picture(10, 10, () => CLEAR)).toBeNull();
  });
});

describe("the address a logo is asked for with CORS", () => {
  it("differs from the plain one at TMDB, whose kept copies may lack the header", () => {
    expect(readableLogo("https://image.tmdb.org/t/p/w500/a.png")).toBe("https://image.tmdb.org/t/p/w500/a.png?cors");
    expect(readableLogo("https://example.com/image.tmdb.org/a.png?sig=1")).toBe("https://example.com/image.tmdb.org/a.png?sig=1");
  });

  it("goes straight to metahub's own host, whose redirect from the other one lacks the header", () => {
    expect(readableLogo("https://images.metahub.space/logo/medium/tt1/img")).toBe("https://live.metahub.space/logo/medium/tt1/img");
    expect(readableLogo("https://images.metahub.space/poster/small/tt1/img")).toBe("https://images.metahub.space/poster/small/tt1/img");
  });
});
