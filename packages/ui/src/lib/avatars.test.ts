import { describe, expect, it } from "vitest";
import { AVATARS, INITIAL_AVATAR, avatarArt, avatarSrc, profileAvatar } from "./avatars";

describe("profile avatars", () => {
  // The picture drawn for a profile without one is derived from its uid, so it is the same on
  // every launch and every device: a change here would reshuffle everybody's avatar.
  it("an_unpicked_avatar_is_the_same_for_the_same_uid_everywhere", () => {
    expect(profileAvatar(null, "0b1e7c9a-4f1d-4c39-9a52-2a1c0f8e1d11")).toBe("a38");
    expect(profileAvatar(undefined, "abc")).toBe("a06");
    expect(profileAvatar(null, "1")).toBe("a17");
    expect(profileAvatar(null, "")).toBe("a38");
  });

  it("a_picked_avatar_or_the_plain_letter_is_kept", () => {
    expect(profileAvatar("a07", "abc")).toBe("a07");
    expect(profileAvatar(INITIAL_AVATAR, "abc")).toBe("initial");
    // An id this version doesn't ship (older or newer app, typo) is drawn again from the uid.
    expect(profileAvatar("fox", "abc")).toBe("a06");
    expect(profileAvatar("", "abc")).toBe("a06");
  });

  it("the_set_of_shipped_avatars_never_shrinks_or_renames", () => {
    expect(AVATARS).toHaveLength(42);
    expect(AVATARS.map((a) => a.id)).toEqual(Array.from({ length: 42 }, (_, i) => `a${String(i + 1).padStart(2, "0")}`));
    expect(AVATARS.every((a) => /^#[0-9a-f]{6}$/.test(a.bg))).toBe(true);
    expect(avatarArt("a01")).toEqual({ id: "a01", bg: "#ee3d2c" });
    expect(avatarArt("initial")).toBeUndefined();
    expect(avatarArt(null)).toBeUndefined();
  });

  it("small_tiles_load_the_small_picture", () => {
    expect(avatarSrc("a01", 64)).toBe("/avatars/s/a01.webp");
    expect(avatarSrc("a01", 65)).toBe("/avatars/a01.webp");
    expect(avatarSrc("a01", 24)).toBe("/avatars/s/a01.webp");
  });
});
