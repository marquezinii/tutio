import { describe, expect, it } from "vitest";
import { errorTextOr, t } from "./index.svelte";

describe("errorTextOr", () => {
  it("a_known_code_reads_as_its_own_message", () => {
    expect(errorTextOr("sync_full", "library.saveFailed")).toBe(t("err.sync_full"));
  });

  it("an_error_without_a_known_code_reads_as_the_fallback", () => {
    expect(errorTextOr(new Error("database is locked"), "library.saveFailed")).toBe(t("library.saveFailed"));
  });
});
