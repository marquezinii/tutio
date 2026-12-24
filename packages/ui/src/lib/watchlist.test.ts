import { expect, it } from "vitest";
import { MAX_FILE, readWatchlist, writeWatchlist } from "./watchlist";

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

it("rejects files with missing columns, unclosed quotes or too many bytes or titles", () => {
  for (const text of ["", "Title,Const", header + '\ntt1234567,"x,Movie', "x".repeat(MAX_FILE + 1),
    header + Array.from({ length: 2501 }, (_, i) => "\ntt" + (1234567 + i) + ",One,Movie").join("")]) {
    expect(() => readWatchlist(text, [])).toThrow();
  }
});

it("shares only portable fields and protects spreadsheet readers", () => {
  const item = { ...readWatchlist(header + "\n" + line, []).items[0], poster: "private", addedAt: 1234 };
  const { text, count } = writeWatchlist([item, { ...item, metaId: "other" }]);
  expect(count).toBe(1);
  expect(text).toBe(header + "\r\n" + line);
  expect(readWatchlist(text, []).items[0].name).toBe(item.name);
  expect(writeWatchlist([{ ...item, name: " =1+1" }]).text).toContain("'=1+1");
});
