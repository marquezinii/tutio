// Playback Diagnostics: the lines of the player's technical panel, out of what the engine says of the
// film under mpv's names (apps/desktop `stats.rs`; webPlayer.ts says the few a browser knows). What
// isn't known has no line: a guess would send whoever reads it the wrong way.
import { codecName } from "../decoder";
import type { MessageKey } from "../i18n/en";
import { locale, t } from "../i18n/index.svelte";

export type Stats = Record<string, string | undefined>;

/** What the page knows by itself, in words. */
export interface Seen {
  source: string;
  /** The volume and the sound mode. */
  sound: string;
  /** The picture's place on the screen, in the screen's own pixels. */
  size: [number, number];
  /** Tutio's version, where there is one. */
  version: string;
}

export interface Line {
  label: MessageKey;
  value: string;
  /** What it was in the last minute, the newest last. */
  past?: number[];
}

/** How many seconds of the past a graph shows. */
export const PAST = 60;

/** `past` and one more; what the engine doesn't say isn't a zero. */
export const remember = (past: number[], stat: string | undefined) => {
  const now = Number(stat);
  return stat === undefined || !Number.isFinite(now) ? past : [...past, Math.max(0, now)].slice(-PAST);
};

/** The points of a graph `PAST - 1` wide and `height` tall, from zero to the most there was: the newest
 * at the right edge. */
export function points(past: number[], height: number): string {
  const most = Math.max(...past) || 1;
  return past.map((n, i) => `${PAST - past.length + i},${(height * (1 - n / most)).toFixed(1)}`).join(" ");
}

const row = (...parts: (string | undefined)[]) => parts.filter(Boolean).join(" · ");

export function diagnose(stats: Stats, seen: Seen, speeds: number[], ahead: number[]): Line[] {
  const say = (name: string, unit: string, digits = 0, per = 1) => {
    const n = Number(stats[name]);
    // No "-0".
    return stats[name] === undefined || !Number.isFinite(n) ? "" : `${(Number((n / per).toFixed(digits)) || 0).toLocaleString(locale())}${unit}`;
  };
  const codec = (kind: "video" | "audio") =>
    [codecName(stats[`current-tracks/${kind}/codec`] ?? ""), stats[`current-tracks/${kind}/codec-profile`]].filter(Boolean).join(" ");
  const sound = (from: string) => row(stats[`${from}/hr-channels`], say(`${from}/samplerate`, " kHz", 1, 1000));
  const colors = (from: string) => [stats[`${from}/primaries`], stats[`${from}/gamma`]].filter(Boolean).join(" / ");
  const into = (from: string, to: string) => [from, to].filter(Boolean).join(" → ");

  const { "video-params/w": w, "video-params/h": h, "hwdec-current": decoder, "file-format": format = "" } = stats;
  // Decoded by the graphics card the format is "d3d11": what is inside comes apart.
  const pixels = stats["video-params/hw-pixelformat"] ?? stats["video-params/pixelformat"];
  const lines: Line[] = [
    // mpv calls an MP4 "mov,mp4,m4a,3gp,3g2,mj2".
    { label: "diag.source", value: row(seen.source, format.includes("mp4") ? "mp4" : format.split(",")[0]) },
    { label: "diag.video", value: row(codec("video"), w && h && `${w}×${h}`, say("container-fps", " fps", 3), say("video-bitrate", " Mbps", 1, 1e6)) },
    { label: "diag.color", value: into(row(colors("video-params"), pixels), colors("video-target-params")) },
    { label: "diag.decoder", value: decoder === undefined ? "" : decoder === "no" ? t("diag.processor") : `${t("diag.card")} (${decoder})` },
    { label: "diag.dropped", value: say("frame-drop-count", "") },
    { label: "diag.screen", value: row(seen.size.map(Math.round).join("×"), say("display-fps", " Hz", 2)) },
    { label: "player.audio", value: into(row(codec("audio"), sound("audio-params"), say("audio-bitrate", " kbps", 0, 1000)), sound("audio-out-params")) },
    { label: "player.volume", value: seen.sound },
    { label: "diag.sync", value: say("avsync", " ms", 0, 0.001) },
    { label: "diag.connection", value: say("cache-speed", " Mbps", 1, 125_000), past: speeds },
    { label: "diag.buffer", value: say("demuxer-cache-duration", " s", 1), past: ahead },
    { label: "diag.version", value: row(seen.version && `Tutio ${seen.version}`, stats["mpv-version"]) },
  ];
  return lines.filter((l) => l.value);
}
