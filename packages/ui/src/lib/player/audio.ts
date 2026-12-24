// The file's real audio tracks, not a source's free-text language hint. `pt`/`por` may be either
// Brazilian or European Portuguese: never call them Brazilian without a regional code or label.
export interface AudioTrackInfo {
  id: number;
  type: "audio" | "sub" | "video";
  lang?: string;
  title?: string;
  selected?: boolean;
}

export interface AudioPreference {
  language?: string;
  label?: string;
}

const normalized = (value?: string) => value?.trim().toLowerCase() ?? "";
const aliases: Record<string, string> = {
  eng: "en", por: "pt", pob: "pt", pb: "pt", spa: "es", spl: "es", spn: "es", fre: "fr", fra: "fr", ger: "de", deu: "de",
  ita: "it", jpn: "ja", kor: "ko", chi: "zh", zho: "zh", rus: "ru", dut: "nl", nld: "nl", pol: "pl", tur: "tr", ara: "ar",
};
const base = (code: string) => aliases[code.split(/[-_]/)[0]] ?? code.split(/[-_]/)[0];
const regional = (code: string) => ["pt-br", "pt_br", "pob", "pb"].includes(code);
const generic = (code: string) => ["pt", "por", "pt-pt"].includes(code);

function brazilian(track: AudioTrackInfo): boolean {
  const code = normalized(track.lang);
  if (regional(code)) return true;
  // A regional label can disambiguate generic Portuguese, never an unknown or European track.
  if (!generic(code) || code === "pt-pt") return false;
  const label = normalized(track.title);
  return /portugu[êe]s \(brasil\)|portugu[êe]s brasileiro|brazilian portuguese|pt-br/.test(label);
}

const portuguese = (code: string) => regional(code) || generic(code);
const portugueseTrack = (track: AudioTrackInfo) => track.type === "audio" && generic(normalized(track.lang));

/** The best real track: regional PT first, generic PT next, other wishes in their listed order. */
export function bestAudioTrack<T extends AudioTrackInfo>(preferences: string, tracks: T[]): T | null {
  const wanted = preferences.split(",").map(normalized).filter(Boolean);
  const brazilWanted = wanted.some(regional);
  const genericWanted = wanted.some(generic);
  let portugueseDone = false;
  for (const code of wanted) {
    if (portuguese(code)) {
      if (portugueseDone) continue;
      portugueseDone = true;
      // Portuguese has two tiers, taken at the first Portuguese wish's position. If only a
      // regional code was requested, generic (especially European) Portuguese is not a match.
      const brazil = tracks.find(brazilian);
      if (brazilWanted && brazil) return brazil;
      const fallback = tracks.find(portugueseTrack);
      if (genericWanted && fallback) return fallback;
      continue;
    }
    const track = tracks.find((track) => track.type === "audio" && base(normalized(track.lang)) === base(code));
    if (track) return track;
  }
  return null;
}

/** A manual choice survives late track-list updates by meaning, not by an id another file reuses. */
export function rememberAudioChoice<T extends AudioTrackInfo>(tracks: T[], chosenId: number): AudioPreference | null {
  const chosen = tracks.find((track) => track.id === chosenId && track.type === "audio");
  return chosen ? { language: chosen.lang, label: chosen.title } : null;
}

/** The same default list the core gives each app language (subtitles::default_langs). */
export function defaultAudioLanguages(language: string): string {
  return ({ "pt-BR": "pt-BR,pob,pt,por,en,eng", es: "es,spa,en,eng", fr: "fr,fre,fra,en,eng", de: "de,ger,deu,en,eng" } as Record<string, string>)[language] ?? "en,eng";
}

/** One automatic selection per source attempt. Manual meaning survives across those attempts. */
export class AudioAutoChoice<T extends AudioTrackInfo> {
  private attempted = 0;
  private remembered: AudioPreference | null = null;

  constructor(public preferences: string) {}

  choose(attempt: number, tracks: T[]): T | null {
    if (attempt <= this.attempted || !tracks.some((track) => track.type === "audio")) return null;
    // Lock before the player answers: some engines report the selected list synchronously.
    // Only move forward: a late old-source event can never reopen the current attempt's gate.
    this.attempted = Math.max(this.attempted, attempt);
    if (this.remembered) {
      return tracks.find((track) => track.type === "audio" && normalized(track.lang) === normalized(this.remembered?.language) && normalized(track.title) === normalized(this.remembered?.label)) ?? null;
    }
    return bestAudioTrack(this.preferences, tracks);
  }

  manual(attempt: number, tracks: T[], id: number): void {
    this.attempted = attempt;
    this.remembered = rememberAudioChoice(tracks, id);
  }
}
