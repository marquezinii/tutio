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

/**
 * What the torrent engine says about the torrent being played: the peers connected now
 * (undefined until it has something to report) and the download speed as text. Null: no
 * torrent is live.
 */
export function liveStats(stats: unknown): { peers: number | undefined; speed: string } | null {
  const live = (stats as { live?: { snapshot?: { peer_stats?: { live?: number } }; download_speed?: { human_readable?: string } } } | null)?.live;
  return live ? { peers: live.snapshot?.peer_stats?.live, speed: live.download_speed?.human_readable ?? "" } : null;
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
