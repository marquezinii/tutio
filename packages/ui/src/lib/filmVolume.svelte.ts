import { inWeb } from "./web.svelte";
import { byHand } from "./pwa.svelte";

/** iOS leaves a film's volume to the device's buttons: there a page that sets it changes nothing. */
const ios = inWeb && typeof document !== "undefined" && byHand(navigator.userAgent, navigator.maxTouchPoints) === "ios";

/** `fixed`: Tutio can't change how loud a film is here, so it offers nothing that would. */
export const filmVolume = $state({ fixed: ios });

/** Asked of the browser itself. Newer versions of iOS answer with the volume just set and take it
 * back a moment later, hence the wait. */
export async function tryVolume(video: Pick<HTMLVideoElement, "volume">) {
  video.volume = 0.5;
  await new Promise((done) => setTimeout(done));
  filmVolume.fixed = video.volume !== 0.5;
}

if (ios) void tryVolume(document.createElement("video"));
