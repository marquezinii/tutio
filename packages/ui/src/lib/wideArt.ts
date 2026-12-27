// The artwork behind the top of a page, on a large screen (components/WideArt.svelte). metahub's
// `medium` file, the one the add-ons name, is 1280 px wide for half of the titles; `large` goes up
// to 3840, but for some titles it is another picture.

/** Whether a picture that covers its box (16:9) is stretched there past what the eye forgives. */
export function stretched(img: Pick<HTMLImageElement, "naturalWidth" | "clientWidth" | "clientHeight">, density: number): boolean {
  return img.naturalWidth < 0.9 * Math.max(img.clientWidth, (img.clientHeight * 16) / 9) * density;
}

/** Whether two thumbnails (RGBA) are of the same picture. Two sizes of one differ by up to 8 of 255
 * on average, two pictures by 35 or more. */
export function alike(a: ArrayLike<number>, b: ArrayLike<number>): boolean {
  let off = 0;
  for (let i = 0; i < a.length; i++) off += Math.abs(a[i] - b[i]);
  // Opacity, a quarter of the values, is the same in both.
  return off / (a.length * 0.75) < 16;
}

function thumbnail(img: HTMLImageElement) {
  const [width, height] = [32, 18];
  const ctx = Object.assign(document.createElement("canvas"), { width, height }).getContext("2d", { willReadFrequently: true })!;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, 0, 0, width, height);
  return ctx.getImageData(0, 0, width, height).data;
}

async function load(src: string) {
  const img = Object.assign(new Image(), { crossOrigin: "anonymous", fetchPriority: "low", src });
  await img.decode();
  return img;
}
/** To read its pixels. metahub's front host sends what it doesn't hold to `live.`, and that answer
 * can't be read: `live.` is then asked itself. */
const readable = (url: string) => load(url).catch(() => load(url.replace("//images.", "//live.")));

/** The address of a larger file of the same picture, once it is ready to be drawn. */
export async function largerArt(url: string): Promise<string | null> {
  if (!url.includes("metahub.space/background/medium/")) return null;
  try {
    const [shown, large] = await Promise.all([url, url.replace("/medium/", "/large/")].map(readable));
    return large.naturalWidth > shown.naturalWidth && alike(thumbnail(shown), thumbnail(large)) ? large.src : null;
  } catch {
    return null;
  }
}
