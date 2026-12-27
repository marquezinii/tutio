// Which dub plays. Each player already starts a file in the languages Settings asks for, by the
// tracks' codes (mpv's `alang`, Media3's preferred languages). Two things a code doesn't say are
// settled here, once per file, for every player alike:
// - which Portuguese a track is in: most files tag both the Brazilian and the European dub "por",
//   and only the track's name tells them apart;
// - the track the person picked in the last file, which has other numbers and names in this one.
import { baseLang } from "#lib/langs.ts";

export interface AudioTrack {
  id: number;
  type: string;
  lang?: string | null;
  title?: string | null;
  selected?: boolean;
}

/** Whose Portuguese: Brazil's, Portugal's, or null when the track doesn't say. */
type Region = "BR" | "PT" | null;

/** A picked track, by what another file's tracks can be compared with. */
export interface PickedDub {
  lang: string | null;
  region: Region;
  title: string;
  aside: boolean;
}

const nameOf = (track: AudioTrack) => (track.title ?? "").trim().toLowerCase();

/** The director talking over the film, or a voice describing it: never what a language asks for. */
const isAside = (track: AudioTrack) => /[ck]omment|coment[aá]|des[ck]ri|\bad\b/.test(nameOf(track));

function regionOf(code: string | null | undefined, name = ""): Region {
  const tag = (code ?? "").trim().toLowerCase().replaceAll("_", "-");
  if (["pt-br", "pob", "pb"].includes(tag)) return "BR";
  if (tag === "pt-pt") return "PT";
  // The name only settles what the code left open: it never makes a track Portuguese.
  if (baseLang(tag) !== "pt") return null;
  if (/portugal|europe|\bpt[-_]?pt\b/.test(name)) return "PT";
  // "Dublado" is Brazil's word for it: Portugal says "dobrado".
  if (/brasil|brazil|\bbr\b|pt_?br|dublad|dublag/.test(name)) return "BR";
  return null;
}

/** The Portuguese asked for: the one Settings names, else the app language's. */
export function wantedRegion(audioLangs: string | undefined, locale: string): Region {
  const asked = (audioLangs ?? "").split(",").filter((code) => code.trim());
  return regionOf(asked.length ? asked.find((code) => baseLang(code) === "pt") : locale);
}

export class DubChoice {
  /** The Portuguese asked for (`wantedRegion`). */
  region: Region = null;
  /** Kept for the title's next source, and for the next episode. */
  picked: PickedDub | null;
  private settledFor = 0;

  constructor(picked: PickedDub | null = null) {
    this.picked = picked;
  }

  /** The person chose `track` in the file of this attempt. */
  pick(attempt: number, track: AudioTrack): void {
    this.settledFor = attempt;
    this.picked = { lang: baseLang(track.lang), region: regionOf(track.lang, nameOf(track)), title: nameOf(track), aside: isAside(track) };
  }

  /**
   * The track to change to in this attempt's file, or null to leave what plays. Answers once per
   * file, when the player has one selected: a later list (subtitles arriving) changes nothing.
   */
  settle<T extends AudioTrack>(attempt: number, tracks: T[]): T | null {
    const audio = tracks.filter((track) => track.type === "audio");
    const playing = audio.find((track) => track.selected);
    if (!playing || this.settledFor === attempt) return null;
    this.settledFor = attempt;
    const best = this.likePicked(audio, playing) ?? this.ofRegion(audio, playing);
    return best === playing ? null : best;
  }

  /** The closest to the picked track: same language, then the same kind, name and Portuguese. */
  private likePicked<T extends AudioTrack>(audio: T[], playing: T): T | null {
    const like = this.picked;
    if (!like) return null;
    // A track that names no language can only be known by its name.
    const region = like.region ?? this.region;
    const same = audio.filter((track) => baseLang(track.lang) === like.lang && (like.lang || (like.title && nameOf(track) === like.title)));
    return best(same, playing, (track) =>
      (isAside(track) === like.aside ? 4 : 0) + (nameOf(track) === like.title ? 2 : 0) + (regionOf(track.lang, nameOf(track)) === region ? 1 : 0));
  }

  /** Portuguese is playing, from the wrong side of the Atlantic (or no one knows), and there is better. */
  private ofRegion<T extends AudioTrack>(audio: T[], playing: T): T | null {
    if (!this.region || baseLang(playing.lang) !== "pt") return null;
    return best(audio.filter((track) => baseLang(track.lang) === "pt"), playing, (track) => {
      if (isAside(track)) return 0;
      const region = regionOf(track.lang, nameOf(track));
      return region === this.region ? 3 : region === null ? 2 : 1;
    });
  }
}

/** The highest score; between equals, the one playing (the player had its reasons), then the first. */
function best<T>(tracks: T[], playing: T, score: (track: T) => number): T | null {
  const top = Math.max(...tracks.map(score));
  const winners = tracks.filter((track) => score(track) === top);
  return winners.includes(playing) ? playing : (winners[0] ?? null);
}
