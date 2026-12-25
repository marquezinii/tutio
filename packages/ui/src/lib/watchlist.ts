import type { LibraryItem } from "./types";

export const MAX_FILE = 2_000_000;
const MAX_ITEMS = 2500;
const imdb = /^tt\d{7,12}$/;

// Quoted commas, escaped quotes, embedded newlines and either common line ending.
// Bound columns and records as well as bytes so malformed files cannot inflate the preview.
function* records(text: string, delimiter: string) {
  let row: string[] = [];
  let cell = "";
  let quoted = false;
  let closed = false;
  let count = 0;
  for (let i = 0; i <= text.length; i++) {
    const c = text[i] ?? "\n";
    if (quoted) {
      if (c !== '"') cell += c;
      else if (text[i + 1] === '"') {
        cell += '"';
        i++;
      } else {
        quoted = false;
        closed = true;
      }
    } else if (c === delimiter || c === "\n" || c === "\r") {
      row.push(cell.trim());
      if (row.length > 100) throw Error();
      closed = false;
      cell = "";
      if (c !== delimiter) {
        if (row.some(Boolean)) {
          if (++count > 10001) throw Error();
          yield row;
        }
        row = [];
      }
    } else if (c === '"' && !cell && !closed) quoted = true;
    else if (closed || c === '"') throw Error();
    else cell += c;
  }
  if (quoted) throw Error();
}

function kind(label: string) {
  switch (label.toLowerCase().replace(/[ _-]/g, "")) {
    case "movie": case "tvmovie": case "short": case "tvshort": case "video": return "movie";
    case "series": case "tvseries": case "tvminiseries": case "miniseries": return "series";
    default: return null;
  }
}

export function readWatchlist(raw: string, saved: LibraryItem[]) {
  if (raw.length > MAX_FILE || new TextEncoder().encode(raw).length > MAX_FILE) throw Error();
  const text = raw.replace(/^\uFEFF/, "");
  const delimiter = text.split(/\r?\n/, 1)[0].includes(";") ? ";" : ",";
  const rows = records(text, delimiter);
  const header = rows.next().value?.map((s) => s.toLowerCase());
  if (!header) throw Error();
  const id = header.indexOf("const");
  const title = header.indexOf("title");
  const type = header.indexOf("title type");
  if ([id, title, type].includes(-1)) throw Error();

  const known = new Set(saved.map((i) => i.metaId));
  const items: LibraryItem[] = [];
  let duplicates = 0;
  let skipped = 0;
  for (const row of rows) {
    const metaId = row[id];
    const metaType = kind(row[type] ?? "");
    const name = row[title]?.replace(/\s+/g, " ");
    if (row.length !== header.length || !imdb.test(metaId) || !name || [...name].length > 512 || /\p{Cc}/u.test(name) || !metaType) {
      skipped++;
    } else if (known.has(metaId)) duplicates++;
    else {
      if (items.length === MAX_ITEMS) throw Error();
      items.push({ metaId, metaType, name, poster: null, addedAt: 0 });
      known.add(metaId);
    }
  }
  return { items, duplicates, skipped };
}

/** A watchlist for a friend, without add-ons, posters, watched dates or profile information. */
export function writeWatchlist(items: LibraryItem[]) {
  const lines = ["Const,Title,Title Type"];
  for (const { metaId, name, metaType } of items) {
    if (!imdb.test(metaId) || !["series", "movie"].includes(metaType)) continue;
    // Avoid formulas when opening a shared file in a spreadsheet.
    const title = name.replace(/\s+/g, " ").trim().replace(/^[=+\-@]/, "'$&").replaceAll('"', '""');
    lines.push(metaId + ',"' + title + '",' + (metaType === "series" ? "TV Series" : "Movie"));
  }
  return { text: lines.join("\r\n"), count: lines.length - 1 };
}
