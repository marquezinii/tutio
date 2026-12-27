// What a title's logo needs to be read on Tutio's dark pages. Add-ons and TMDB send whatever the
// studio drew: some logos are black letters made for a white poster, and many come with wide
// transparent margins that push them away from the text they should line up with. Both are read
// from the picture itself (components/TitleLogo.svelte).

export interface LogoLook {
  /** Drawn in colours the dark page swallows: shown with its lightness turned over. */
  dark: boolean;
  /** Transparent margins to leave out, in % of each side: top, right, bottom, left. */
  margins: [number, number, number, number] | null;
}

/** Fainter than this (of 255) is a shadow's tail or a stray pixel, not the drawing. */
const VISIBLE = 40;
/** Relative luminance under which a colour can't be told from the page… */
const DARK = 0.045;
/** …and a grey or muted colour: with little hue to help, it takes more light (3:1 over `--ink`). */
const DARK_GREY = 0.12;
/** A colour whose channels differ by less than this (of 255) has little hue. */
const MUTED = 72;
/** This much of the drawing unreadable makes the logo unreadable (a black outline doesn't). */
const MOSTLY = 0.6;
/** Margins under this share of the picture aren't worth a cut. */
const WORTH_CUTTING = 0.02;

const LINEAR = Float64Array.from({ length: 256 }, (_, i) => {
  const c = i / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
});

/** Reads a logo's pixels (RGBA, row by row). Null: nothing drawn in it. */
export function logoLook(data: ArrayLike<number>, width: number, height: number): LogoLook | null {
  let top = height;
  let left = width;
  let right = -1;
  let bottom = -1;
  let drawn = 0;
  let unreadable = 0;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      const alpha = data[i + 3];
      if (alpha < VISIBLE) continue;
      if (y < top) top = y;
      if (y > bottom) bottom = y;
      if (x < left) left = x;
      if (x > right) right = x;
      const [r, g, b] = [data[i], data[i + 1], data[i + 2]];
      const light = 0.2126 * LINEAR[r] + 0.7152 * LINEAR[g] + 0.0722 * LINEAR[b];
      const muted = Math.max(r, g, b) - Math.min(r, g, b) < MUTED;
      drawn += alpha;
      if (light < (muted ? DARK_GREY : DARK)) unreadable += alpha;
    }
  }
  if (!drawn) return null;
  const cut = [top / height, (width - 1 - right) / width, (height - 1 - bottom) / height, left / width];
  const margins = cut.map((c) => Math.round(c * 10000) / 100) as [number, number, number, number];
  return { dark: unreadable / drawn > MOSTLY, margins: cut.some((c) => c >= WORTH_CUTTING) ? margins : null };
}

/** The longest side a logo is read at: enough for both answers, and quick on a phone. */
const SAMPLE = 200;

/** Reads a loaded picture. Null when it can't be (another site's, sent without CORS; an SVG with no size). */
export function readLogo(img: HTMLImageElement): LogoLook | null {
  try {
    const scale = Math.min(1, SAMPLE / Math.max(img.naturalWidth, img.naturalHeight));
    const width = Math.round(img.naturalWidth * scale);
    const height = Math.round(img.naturalHeight * scale);
    if (!width || !height) return null;
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return null;
    ctx.drawImage(img, 0, 0, width, height);
    return logoLook(ctx.getImageData(0, 0, width, height).data, width, height);
  } catch {
    return null;
  }
}

/**
 * The address to ask for a logo with CORS, so its pixels can be read. TMDB only sends the header
 * when asked that way: a copy kept from a plain request (its images stay a year) would be
 * refused, so there the address differs from the plain one. metahub redirects the logos its
 * front host doesn't hold to `live.`, and the redirect itself carries no header: ask `live.`
 * directly. Either way a refusal falls back to the plain address (components/TitleLogo.svelte).
 */
export function readableLogo(src: string): string {
  if (/^https:\/\/image\.tmdb\.org\/[^?#]+$/.test(src)) return `${src}?cors`;
  return src.replace(/^https:\/\/images\.metahub\.space\/logo\//, "https://live.metahub.space/logo/");
}
