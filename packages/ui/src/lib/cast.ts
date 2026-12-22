// Who is in a title (R-DESC-6): when it can be asked, for which episode, and the way to a
// person's page. The answers are the backend's (crates/tutio-core/src/tmdb_service.rs).
import { api } from "./api";
import { canLocalize, type Titled } from "./localize.svelte";
import type { EpisodeRef, LocalizeItem, TitleCast, Video } from "./types";
import { ui } from "./ui.svelte";

/** TMDB can be asked about people: a token in the build, and "Titles and posters in your language" on. */
export function peopleOn(): boolean {
  return canLocalize() && ui.localizedArt;
}

export const titleRef = (m: Titled): LocalizeItem => ({ kind: m.type, id: m.id, tmdbId: m.moviedbId ?? null });

/** An episode as the add-on numbers and dates it; null for a movie, or without a number. */
export function episodeRef(v: Video | undefined): EpisodeRef | null {
  if (v?.season == null || v.episode == null) return null;
  return { season: v.season, episode: v.episode, released: v.released ?? null };
}

/** Who is in a movie or a whole series: null when there is nobody to show. */
export async function castOfTitle(m: Titled): Promise<TitleCast | null> {
  if (!peopleOn() || (m.type !== "movie" && m.type !== "series")) return null;
  return api.titleCast(titleRef(m)).catch(() => null);
}

/**
 * Who is in what is playing. The add-on's own page says when the episode came out, which is how
 * its guests are told from another numbering's; without the page, the season's cast.
 */
export async function castOfVideo(m: Titled, video: Video | undefined): Promise<TitleCast | null> {
  if (!peopleOn() || (m.type !== "movie" && m.type !== "series")) return null;
  const page = await api.meta(m.type, m.id).catch(() => null);
  const dated = page?.videos.find((v) => v.id === video?.id) ?? video;
  const title = titleRef({ ...m, moviedbId: m.moviedbId ?? page?.moviedbId });
  return api.titleCast(title, episodeRef(dated)).catch(() => null);
}

/** The address of `name`'s page, reached from `m`. */
export function personLink(name: string, m: Titled, personId?: number): string {
  const q = new URLSearchParams({ name, type: m.type, id: m.id });
  if (m.moviedbId) q.set("tmdb", m.moviedbId);
  if (personId) q.set("person", String(personId));
  return `/person?${q}`;
}
