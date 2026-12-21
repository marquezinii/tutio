// Which arrangement of the screens is on: the phone's (bottom bar, three posters a row) or the
// desktop's. The Android app is always the phone's and the Windows app the desktop's; in a
// browser it follows the screen, whatever the phone's brand, and a window made narrow or wide
// changes it on the spot.
import { isAndroid, isDesktopApp } from "./platform";

/** Narrower than this, the desktop's top bar no longer holds its links, search and profile. */
export const PHONE_MAX = 720;

export interface Screen {
  /** The page's width, in CSS pixels. */
  width: number;
  /** The screen's shorter side: a phone held sideways is wide, but still a phone. */
  shortSide: number;
  /** The main pointer is a finger. */
  touch: boolean;
}

/** Whether a browser with this screen gets the phone's layout. */
export function phoneScreen({ width, shortSide, touch }: Screen): boolean {
  return width < PHONE_MAX || (touch && shortSide < 600);
}

const touchQuery = "(hover: none) and (pointer: coarse)";
const hasWindow = typeof window !== "undefined" && typeof window.matchMedia === "function";

/** `?mobile` forces it in the development preview (read once: the first click drops the address). */
const forced = import.meta.env.DEV && hasWindow && location.search.includes("mobile");

function read(): boolean {
  if (isAndroid || forced) return true;
  if (isDesktopApp || !hasWindow) return false;
  return phoneScreen({
    width: window.innerWidth,
    shortSide: Math.min(window.screen.width, window.screen.height),
    touch: window.matchMedia(touchQuery).matches,
  });
}

/** `layout.mobile`: the phone's layout is on. */
export const layout = $state({ mobile: read() });

/** A phone's own controls over the film (taps and drags): the app on Android, or a touch browser. */
export const touchPlayer = isAndroid || forced || (!isDesktopApp && layout.mobile && hasWindow && window.matchMedia(touchQuery).matches);

if (hasWindow && !isAndroid && !isDesktopApp && !forced) addEventListener("resize", () => (layout.mobile = read()));
