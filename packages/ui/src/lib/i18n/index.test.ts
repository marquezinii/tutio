import { describe, expect, it } from "vitest";
import { errorText, errorTextOr, formatDate, t } from "./index.svelte";
import type { MessageKey } from "./en";

describe("errorTextOr", () => {
  it("a_known_code_reads_as_its_own_message", () => {
    expect(errorTextOr("sync_full", "library.saveFailed")).toBe(t("err.sync_full"));
  });

  it("an_error_without_a_known_code_reads_as_the_fallback", () => {
    expect(errorTextOr(new Error("database is locked"), "library.saveFailed")).toBe(t("library.saveFailed"));
  });
});

// The core's errors start with their code (crates/tutio-core/src/error.rs): what comes after it is
// for logs, even when it looks like a code.
describe("errorText", () => {
  it("the_core_s_errors_read_as_sentences", () => {
    for (const [raw, key] of [
      ["invalid_addon_url: my_host/manifest.json", "err.invalid_addon_url"],
      ["request_failed: https://my_host.example/…: error sending request", "err.request_failed"],
      ["bad_answer: HTTP 500 from https://a.example/…", "err.bad_answer"],
      ["no_details: tt1", "err.no_details"],
      ["stremio_refused: User not found", "err.stremio_refused"],
    ] satisfies [string, MessageKey][]) {
      expect(errorText(raw)).toBe(t(key));
    }
  });
});

describe("formatDate", () => {
  it("what_is_not_a_date_reads_as_nothing", () => {
    expect(formatDate("TBA", { year: "numeric" })).toBe("");
    expect(formatDate("2026-12-20", { year: "numeric" })).toBe("2026");
  });
});
