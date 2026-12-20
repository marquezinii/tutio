import { describe, expect, it } from "vitest";
import { mayDeleteProfile, mayEditProfile } from "./household";
import type { AddonsAccess } from "./types";

const access = (over: Partial<AddonsAccess> = {}): AddonsAccess => ({
  editable: true,
  locked: false,
  isMain: false,
  mainName: "Main",
  mainId: 1,
  ...over,
});

describe("household", () => {
  it("only_the_main_profile_edits_the_main_profile", () => {
    expect(mayEditProfile(access(), 1)).toBe(false);
    expect(mayEditProfile(access(), 2)).toBe(true);
    expect(mayEditProfile(access({ isMain: true }), 1)).toBe(true);
  });

  it("nobody_deletes_the_main_profile", () => {
    expect(mayDeleteProfile(access({ isMain: true }), 1, 1)).toBe(false);
  });

  it("with_the_lock_on_only_the_main_profile_deletes_someone_else", () => {
    expect(mayDeleteProfile(access({ locked: true }), 3, 2)).toBe(false);
    expect(mayDeleteProfile(access({ locked: true }), 2, 2)).toBe(true);
    expect(mayDeleteProfile(access({ locked: true, isMain: true }), 3, 1)).toBe(true);
    expect(mayDeleteProfile(access(), 3, 2)).toBe(true);
  });

  it("an_unknown_answer_offers_everything", () => {
    expect(mayEditProfile(null, 1)).toBe(true);
    expect(mayDeleteProfile(null, 1, 1)).toBe(true);
  });
});
