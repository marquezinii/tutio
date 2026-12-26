import { expect, it } from "vitest";
import { MAX_FILE, MAX_ITEMS, readWatchlist, writeWatchlist } from "./watchlist";

const header = "Const,Title,Title Type";
const line = 'tt1234567,"Me, ""You""",Movie';

it("previews an IMDb file, skipping episodes, malformed rows and existing titles", () => {
  const csv = ["\uFEFF" + header, line, line, "tt1234568,One,TV Series", "tt1234569,Two,TV Episode", "bogus,Three,Movie"].join("\r\n");
  const result = readWatchlist(csv, []);
  expect(result.items.map((i) => i.name)).toEqual(['Me, "You"', "One"]);
  expect(result).toMatchObject({ skipped: 2, duplicates: 1 });
  expect(readWatchlist(csv, result.items)).toMatchObject({ items: [], duplicates: 3 });
});

it("reads reordered columns and quoted multiline fields, including semicolon lists", () => {
  const csv = 'Title Type;Year;Const;Title\nTV Mini Series;1991;tt1234567;"One\nTwo"';
  expect(readWatchlist(csv, []).items[0]).toMatchObject({ name: "One Two", metaType: "series" });
});

it("says what is wrong with a file it can't read", () => {
  for (const text of ["", "Title,Const", header + '\ntt1234567,"x,Movie']) expect(() => readWatchlist(text, [])).toThrow("csv.columns");
  expect(() => readWatchlist("x".repeat(MAX_FILE + 1), [])).toThrow("csv.tooBig");
});

it("takes a long list in rounds, saying how many titles are left for the next one", () => {
  const csv = header + Array.from({ length: MAX_ITEMS + 3 }, (_, i) => `\ntt${1234567 + i},One,Movie`).join("") + "\ntt1234567,One,Movie";
  const first = readWatchlist(csv, []);
  expect(first.items).toHaveLength(MAX_ITEMS);
  expect(first).toMatchObject({ left: 3, duplicates: 1 });
  // The same file again: what the first round saved counts as repeated.
  expect(readWatchlist(csv, first.items)).toMatchObject({ left: 0, duplicates: MAX_ITEMS + 1 });
  expect(readWatchlist(csv, first.items).items).toHaveLength(3);
});

it("shares only portable fields and protects spreadsheet readers", () => {
  const item = { ...readWatchlist(header + "\n" + line, []).items[0], poster: "private", addedAt: 1234 };
  const { text, count } = writeWatchlist([item, { ...item, metaId: "other" }]);
  expect(count).toBe(1);
  expect(text).toBe(header + "\r\n" + line);
  expect(readWatchlist(text, []).items[0].name).toBe(item.name);
  // The mark that keeps a spreadsheet from running a name stays out of the friend's library.
  for (const name of ["=1+1", "+1", "-30-", "@home", "'71"]) {
    const shared = writeWatchlist([{ ...item, name }]).text;
    expect(shared).not.toMatch(/"[=+\-@]/);
    expect(readWatchlist(shared, []).items[0].name).toBe(name);
  }
});
