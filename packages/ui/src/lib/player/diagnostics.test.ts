import { describe, expect, it } from "vitest";
import { PAST, type Seen, type Stats, diagnose, points, remember } from "./diagnostics";

const seen: Seen = { source: "Torrentio · 4K", sound: "80% · Original", size: [2560, 1440.4], version: "1.2.2027" };

// What the shipped libmpv said of an HDR10 file with 5.1 sound (2027-01-02).
const HDR: Stats = {
  "mpv-version": "mpv v0.42.0-303-gaf4a2cd74",
  "file-format": "mkv",
  "current-tracks/video/codec": "hevc",
  "current-tracks/video/codec-profile": "Main 10",
  "video-params/w": "3840",
  "video-params/h": "2160",
  "video-params/primaries": "bt.2020",
  "video-params/gamma": "pq",
  "video-params/pixelformat": "d3d11",
  "video-params/hw-pixelformat": "p010",
  "video-target-params/primaries": "bt.709",
  "video-target-params/gamma": "srgb",
  "container-fps": "23.976025",
  "video-bitrate": "24312000",
  "hwdec-current": "d3d11va",
  "display-fps": "59.951000",
  "frame-drop-count": "0",
  "current-tracks/audio/codec": "eac3",
  "audio-params/hr-channels": "5.1(side)",
  "audio-params/samplerate": "44100",
  "audio-bitrate": "448372",
  "audio-out-params/hr-channels": "stereo",
  "audio-out-params/samplerate": "48000",
  avsync: "-0.000011",
  "cache-speed": "1562500",
  "demuxer-cache-duration": "55.639000",
};
const told = (stats: Stats, who = seen) => Object.fromEntries(diagnose(stats, who, [], []).map((l) => [l.label, l.value]));

describe("the lines of the diagnostics panel", () => {
  it("says what the engine said, in units people compare", () => {
    expect(told(HDR)).toEqual({
      "diag.source": "Torrentio · 4K · mkv",
      "diag.video": "HEVC Main 10 · 3840×2160 · 23.976 fps · 24.3 Mbps",
      "diag.color": "bt.2020 / pq · p010 → bt.709 / srgb",
      "diag.decoder": "Graphics card (d3d11va)",
      "diag.dropped": "0",
      "diag.screen": "2560×1440 · 59.95 Hz",
      "player.audio": "EAC3 · 5.1(side) · 44.1 kHz · 448 kbps → stereo · 48 kHz",
      "player.volume": "80% · Original",
      "diag.sync": "0 ms",
      "diag.connection": "12.5 Mbps",
      "diag.buffer": "55.6 s",
      "diag.version": "Tutio 1.2.2027 · mpv v0.42.0-303-gaf4a2cd74",
    });
  });

  it("leaves out what nobody said, as in a browser or before the picture", () => {
    expect(Object.keys(told({}, { ...seen, version: "" }))).toEqual(["diag.source", "diag.screen", "player.volume"]);
    const web = told({ "video-params/w": "1920", "video-params/h": "1080", "frame-drop-count": "3", "demuxer-cache-duration": "0" });
    expect(web).toMatchObject({ "diag.video": "1920×1080", "diag.dropped": "3", "diag.buffer": "0 s" });
    expect(web).not.toHaveProperty("diag.decoder");
  });

  it("names the processor and the container of an MP4", () => {
    expect(told({ "hwdec-current": "no", "file-format": "mov,mp4,m4a,3gp,3g2,mj2" })).toMatchObject({
      "diag.decoder": "Processor",
      "diag.source": "Torrentio · 4K · mp4",
    });
  });
});

describe("its graphs", () => {
  it("keep the last minute, without making a zero of what wasn't said", () => {
    let past: number[] = [];
    for (let i = 0; i < PAST + 5; i++) past = remember(past, String(i));
    expect([past.length, past[0], past.at(-1)]).toEqual([PAST, 5, PAST + 4]);
    expect(remember(past, undefined)).toBe(past);
    expect(remember([], "0")).toEqual([0]);
  });

  it("go from zero to the most there was, the newest at the right edge", () => {
    expect(points([0, 5, 10], 20)).toBe("57,20.0 58,10.0 59,0.0");
    expect(points([0, 0], 20)).toBe("58,20.0 59,20.0");
  });
});
