// What the account page's screens show, worked out from the server's rows. No DOM and no
// requests here: ui.mjs draws, account.mjs asks. Tests: scripts/account-page.test.mjs.

/** Share of a video after which it counts as watched (`FINISHED_AT` in crates/tutio-core/src/store/model.rs). */
export const FINISHED_AT = 0.92;

/**
 * "S1 E2" from an episode's id ("tt0944947:1:2", "tmdb:1399:1:2"), "E12" from one that counts
 * episodes alone ("kitsu:1376:12": the show, then the episode), or "" for anything else
 * (`episode_in_pack` in crates/tutio-core/src/autopick/mod.rs).
 */
export function episodeOf(videoId) {
  const parts = String(videoId ?? "").split(":");
  const [season, episode] = parts.slice(-2);
  const number = /^\d+$/;
  if (parts.length < 3 || !number.test(episode)) return "";
  if (parts.length === 3 && !parts[0].startsWith("tt")) return `E${episode}`;
  return number.test(season) ? `S${season} E${episode}` : "";
}

const fraction = (r) => (r.duration_secs > 0 ? Math.min(1, r.position_secs / r.duration_secs) : 0);

/**
 * What a profile watched, one entry per title, the latest first: a season marked as seen at once
 * is one line, not twenty. `episodes` counts what was watched to the end, `whole` is a series
 * marked as seen as a whole, and `stopped` is how far (0 to 1) the last unfinished video went.
 */
export function watchHistory({ progress, watched }) {
  const titles = new Map();
  const title = (r, at) => {
    let t = titles.get(r.meta_id);
    if (!t) titles.set(r.meta_id, (t = { metaId: r.meta_id, type: r.meta_type, name: r.name, at, seen: new Set(), stopped: null, stoppedAt: 0 }));
    if (at > t.at) Object.assign(t, { at, name: r.name || t.name });
    return t;
  };
  for (const r of watched) title(r, Number(r.marked_at)).seen.add(r.item_id);
  for (const r of progress) {
    const at = Number(r.updated_at);
    const t = title(r, at);
    if (fraction(r) >= FINISHED_AT) t.seen.add(r.video_id);
    else if (!t.seen.has(r.video_id) && at >= t.stoppedAt) Object.assign(t, { stopped: fraction(r), stoppedAt: at });
  }
  return [...titles.values()]
    .map(({ seen, stoppedAt: _, ...t }) => ({ ...t, whole: seen.has(t.metaId), episodes: [...seen].filter((id) => id !== t.metaId).length }))
    .sort((a, b) => b.at - a.at || (a.metaId < b.metaId ? -1 : 1));
}

/** A cell a spreadsheet reads as text: quoted, and never as a formula (names come from add-ons). */
function cell(value) {
  const text = String(value ?? "");
  return `"${(/^[=+\-@\t\r]/.test(text) ? `'${text}` : text).replaceAll('"', '""')}"`;
}

/** Seconds as "2026-12-23 21:40", in this browser's time. */
function stamp(secs) {
  const d = new Date(Number(secs) * 1000);
  const two = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}`;
}

/**
 * Every row of a profile's history as a CSV file's text, the latest first. `labels`: the page's
 * words for the columns and the states. The mark at the start is what makes Excel read UTF-8.
 */
export function historyCsv({ progress, watched }, labels) {
  const rows = [
    ...watched.map((r) => ({ r, at: Number(r.marked_at), id: r.item_id, state: labels.seen })),
    ...progress.map((r) => ({ r, at: Number(r.updated_at), id: r.video_id, state: fraction(r) >= FINISHED_AT ? labels.seen : `${Math.round(fraction(r) * 100)}%` })),
  ].sort((a, b) => b.at - a.at);
  const lines = [[labels.date, labels.title, labels.episode, labels.type, labels.state]];
  for (const { r, at, id, state } of rows) lines.push([stamp(at), r.name, episodeOf(id), labels.types[r.meta_type] ?? r.meta_type, state]);
  return `\ufeff${lines.map((l) => l.map(cell).join(",")).join("\r\n")}\r\n`;
}

const BROWSERS = [
  [/\bEdgA?\//, "Edge"],
  [/\bOPR\//, "Opera"],
  [/\bSamsungBrowser\//, "Samsung Internet"],
  [/\bFirefox\//, "Firefox"],
  [/\bChrome\//, "Chrome"],
  [/\bSafari\//, "Safari"],
];
const SYSTEMS = [
  [/\bAndroid\b/, "Android"],
  [/\b(iPhone|iPad)\b/, "iOS"],
  [/\bWindows\b/, "Windows"],
  [/\bMac OS X\b/, "macOS"],
  [/\bCrOS\b/, "ChromeOS"],
  [/\bLinux\b/, "Linux"],
];

/**
 * Which app and system a session's User-Agent names; `system` is "" when it doesn't say (apps from
 * before that only said "Tutio"), and `app` when nothing is known.
 */
export function deviceOf(userAgent) {
  const ua = String(userAgent ?? "");
  const tutio = /^Tutio\/\S+(?: \((\w+)\))?/.exec(ua);
  if (tutio) return { app: "Tutio", system: tutio[1] ?? "" };
  const first = (list) => list.find(([re]) => re.test(ua))?.[1] ?? "";
  return { app: first(BROWSERS), system: first(SYSTEMS) };
}
