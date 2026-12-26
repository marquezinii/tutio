import { beforeEach, describe, expect, it, vi } from "vitest";

const kept: Record<string, string | null> = {};
let email: string | null = null;
let seeded = { id: 1, name: "Principal", color: "#8CA0C8", avatar: null as string | null };
const setting = vi.fn(async (key: string) => kept[key] ?? null);
vi.mock("./api", () => ({
  api: {
    setting,
    syncStatus: async () => ({ email }),
    profiles: async () => ({ profiles: [seeded], active: 1 }),
    updateProfile: async (_: number, name: string) => void (seeded = { ...seeded, name }),
  },
}));
const { nameDefaultProfile, notSetUp } = await import("./onboarding.svelte");
const { setLocale } = await import("./i18n/index.svelte");

beforeEach(async () => {
  kept.welcome_done = null;
  email = null;
  seeded = { ...seeded, name: "Principal", avatar: null };
  await setLocale("en");
});

describe("a device nobody has set up", () => {
  it("is_one_until_the_guide_is_done_or_somebody_signs_in", async () => {
    // As it was left by a first launch cut short: the language is saved, the guide isn't done.
    kept.language = "de";
    expect(await notSetUp()).toBe(true);
    email = "ana@example.com";
    expect(await notSetUp()).toBe(false);
    email = null;
    kept.welcome_done = "1";
    expect(await notSetUp()).toBe(false);
  });

  it("is_not_one_when_the_storage_cannot_say", async () => {
    setting.mockRejectedValueOnce("storage_failed");
    expect(await notSetUp()).toBe(false);
  });

  it("gives_the_seeded_profile_a_name_in_the_language_on_screen", async () => {
    await setLocale("fr");
    await nameDefaultProfile();
    expect(seeded.name).toBe("Moi");
  });

  it("leaves_a_profile_somebody_changed", async () => {
    seeded.avatar = "a01";
    await nameDefaultProfile();
    expect(seeded.name).toBe("Principal");
    seeded = { ...seeded, name: "Bia", avatar: null };
    await nameDefaultProfile();
    expect(seeded.name).toBe("Bia");
  });
});
