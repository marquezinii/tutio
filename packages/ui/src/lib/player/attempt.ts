// What the player page works out about the source it is trying, kept apart from the page so
// each rule has a test: the label of what plays, when a source can be credited to its add-on,
// what the torrent engine reports, the progress row to save and the way back to the sources.
import type { Candidate, MetaPreview, Progress, Stream } from "../types";

const resolutionLabel = (lines: number) => (lines === 2160 ? "4K" : `${lines}p`);

/** What is playing, for the control bar: the add-on and the picture quality ("Add-on · 1080p"). */
export function candidateLabel(c: Candidate): string {
  // Resumed links carry no addon name: fall back to the link's own label ("Addon\n720p").
  const lines = (c.stream.name ?? "").split("\n").map((l) => l.trim());
  const name = c.addonName || lines[0];
  const quality = c.resolution ? resolutionLabel(c.resolution) : lines.slice(1).join(" ");
  return [name, quality].filter(Boolean).join(" · ");
}

/** A streamed playlist (HLS, DASH): a growing one starts short, so its length says nothing. */
export function isPlaylist(url: string): boolean {
  return /\.(m3u8|mpd)(\?|#|$)/i.test(url);
}

/**
 * Whether a source that showed its picture can no longer be a "downloading…" clip, so its
 * add-on can be credited. `limit`: below how many seconds a file is such a clip (0: none is).
 * `duration`: the file's length, 0 while the player hasn't said. `playedSecs`: how long it has
 * played since the picture, null until its position moves.
 */
export function pastClip(limit: number, duration: number, playedSecs: number | null): boolean {
  if (limit <= 0) return true;
  // Its length is known, and it is a clip's.
  if (duration > 0 && duration < limit) return false;
  // Never said how long it is: it has to play for longer than a clip lasts first.
  if (duration <= 0 && (playedSecs === null || playedSecs < limit)) return false;
  return true;
}

/** How long a source has to have played for a drop to be worth opening it again (see `reopens`). */
const PROVEN_MS = 2 * 60_000;

/**
 * Whether a source that ended early or broke is opened again, once, before another takes its
 * place: it played well for a while, so the connection dropped, not the source. `shownMs`: how long
 * ago its picture came, null when it never did. `before`: it was opened again already.
 */
export function reopens(shownMs: number | null, before: boolean): boolean {
  return !before && shownMs !== null && shownMs >= PROVEN_MS;
}

/**
 * Whether the player's `error` says that this device can't show what came: Android's own check and
 * its decoders' errors (not one another app took away), or the browser's. Any other may be the
 * source's.
 */
export function undecoded(error: string): boolean {
  return /format_unsupported|ERROR_CODE_DECODER_INIT_FAILED|ERROR_CODE_DECODING_F|can't decode the picture|could not be decoded/.test(error);
}

/**
 * What the error screen says once no source is left, as a text's key; null leaves the last
 * failure's own words. `noRoom`: how many of the `tried` didn't fit on this device.
 */
export function noneLeft(tried: number, noRoom: number, engineDown: boolean): "player.noneWorked" | "player.noneFit" | null {
  // Without the torrent engine, its reason says more than "none of n worked".
  if (tried < 2 || engineDown) return null;
  return noRoom ? "player.noneFit" : "player.noneWorked";
}

/**
 * Whether the place saved before is still worth more than where the film is: a source that only
 * plays from its start began at `from` seconds instead of at `savedAt`, and saving would write
 * its first seconds over the place. Until the person watched two minutes, went ahead as much, or
 * passed the place. `from`: null until the source has shown where it starts.
 */
export function keepsSavedPlace(savedAt: number | undefined, from: number | null, now: number): boolean {
  if (savedAt === undefined || now >= savedAt) return false;
  const start = from ?? now;
  return savedAt - start > 60 && now - start < 120;
}

/** Where the film was at a save: `finished` (R-LIB-3), and the key of the source playing, if one was. */
export interface SavedPlace {
  time: number;
  finished: boolean;
  stream: string | null;
}

/**
 * Whether the film is still where it was last `saved` from here (null: not saved yet). Saving it
 * again would only date the old place as new, over a later one another device saved meanwhile: a
 * film left paused here and watched further on the phone, then closed here.
 */
export function samePlace(saved: SavedPlace | null, now: SavedPlace): boolean {
  if (!saved || saved.finished !== now.finished || Math.abs(now.time - saved.time) >= 1) return false;
  // Another source is worth remembering for the next time; none has nothing to add.
  return now.stream === null || now.stream === saved.stream;
}

/**
 * The progress row of one video of a title, as the page hands it to the backend (`updatedAt`
 * 0: the core dates it). `stream`: the source worth resuming with, when one played.
 */
export function progressRow(
  meta: MetaPreview,
  videoId: string,
  { positionSecs, durationSecs, stream }: { positionSecs: number; durationSecs: number; stream: Stream | null },
): Progress {
  return {
    videoId,
    metaId: meta.id,
    metaType: meta.type,
    name: meta.name,
    poster: meta.poster ?? null,
    background: meta.background ?? null,
    positionSecs,
    durationSecs,
    updatedAt: 0,
    stream: stream ? JSON.stringify(stream) : null,
  };
}

/** The title page opened on its sources list, on one episode when `videoId` is given. */
export function sourcesPage(type: string, id: string, videoId?: string): string {
  const q = videoId !== undefined ? `?video=${encodeURIComponent(videoId)}&pick=1` : "?pick=1";
  return `/detail/${encodeURIComponent(type)}/${encodeURIComponent(id)}${q}`;
}
