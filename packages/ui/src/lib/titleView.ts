import { lastView } from "./lastView";
import type { Meta, Stream, Video } from "./types";

/** One add-on's answer in the list of sources. */
export interface SourceGroup {
  addon: string;
  addonUrl?: string;
  streams: Stream[];
  error?: string;
  /** How many more it sent that only the apps play (in a browser). */
  onlyInApp?: number;
}

/**
 * A title's page left with its list of sources on screen: the person comes back from the player to
 * pick another one.
 */
export interface TitleView {
  /** Its address: the same title may be in the history twice, for different episodes. */
  address: string;
  meta: Meta;
  selected: Video | null;
  /** The episode selected was seen already, and where the series was: news of either on coming
   * back means that the person went on. */
  seen: boolean;
  continuing: string | null;
  season: number | null;
  openedAt: string | null;
  wholeSeason: number | null;
  manualOpen: boolean;
  /** Empty when the add-ons were still answering. */
  groups: SourceGroup[];
  /** When the add-ons were asked. */
  askedAt: number;
}

/** Null: left without the list, so it opens anew. */
export const openTitleView = lastView<TitleView | null>();

/** Debrid links expire: past this the add-ons are asked again. */
const LINKS_LAST_MS = 60 * 60 * 1000;

/** The sources `view` has of `videoId`, unless they have to be asked for (again). */
export function keptSources(view: TitleView | null, videoId: string, now = Date.now()): SourceGroup[] | null {
  if (!view?.groups.length || now - view.askedAt > LINKS_LAST_MS) return null;
  return (view.selected?.id ?? view.meta.id) === videoId ? view.groups : null;
}

/** The sources the player is leaving for ("Choose another source"), on the title's page behind it. */
let wanted: { path: string; videoId?: string } | null = null;

/** Before going back to the title's page at `path`: it opens with the sources of `videoId` (of the
 * film, without one). */
export function askForSources(path: string, videoId?: string) {
  wanted = { path, videoId };
}

/** What the player asked of the title's page at `path`, once. */
export function sourcesAsked(path: string): { videoId?: string } | null {
  const asked = wanted;
  wanted = null;
  return asked?.path === path ? { videoId: asked.videoId } : null;
}
