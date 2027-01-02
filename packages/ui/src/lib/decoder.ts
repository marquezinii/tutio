// What Decoder AutoTune learned of this computer (docs/decoder-autotune.md), for Settings to show. The
// player writes it (crates/tutio-player/src/tune.rs) under this key (`tutio_core::keys`).
export const DECODER_KEY = "decoder";

/** Who decodes a kind of film here, and whether its picture is drawn lighter; `heavy`: nobody keeps up. */
export type Way = "card" | "cardLight" | "processor" | "processorLight" | "heavy";

export interface Decoded {
  /** "HEVC 4K 60 fps". */
  film: string;
  way: Way;
}

const CODECS: Record<string, string> = { h264: "H.264", hevc: "HEVC", mpeg2video: "MPEG-2", mpeg4: "MPEG-4" };
export const codecName = (codec: string) => CODECS[codec] ?? codec.toUpperCase();
const SIZES: Record<string, string> = { "2160": "4K" };

/** One line for each kind of film, the heaviest first. Left out: what can't be read, and another way than the
 * usual one that the next film has still to confirm (`sure`), since it won't open that way. */
export function decodedHere(saved: string | null): Decoded[] {
  let kinds: unknown;
  try {
    kinds = (JSON.parse(saved || "{}") as { kinds?: unknown } | null)?.kinds;
  } catch {
    return [];
  }
  if (!kinds || typeof kinds !== "object") return [];
  return Object.entries(kinds as Record<string, Partial<Record<"cpu" | "light" | "left" | "fits" | "sure", boolean>> | null>)
    .map(([kind, how]) => ({ parts: kind.split(" "), how }))
    .filter(({ parts, how }) => parts.length === 3 && !!how && typeof how === "object" && (how.sure || !(how.cpu || how.light || how.fits === false)))
    .sort((a, b) => Number(b.parts[1]) - Number(a.parts[1]) || Number(b.parts[2]) - Number(a.parts[2]) || a.parts[0].localeCompare(b.parts[0]))
    .map(({ parts: [codec, lines, fps], how }) => {
      const who = how!.cpu || how!.left ? "processor" : "card";
      return {
        film: [codecName(codec), SIZES[lines] ?? `${lines}p`, fps === "60" ? "60 fps" : ""].filter(Boolean).join(" "),
        way: how!.fits === false ? "heavy" : how!.light ? `${who}Light` : who,
      };
    });
}
