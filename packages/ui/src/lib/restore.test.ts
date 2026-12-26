import { beforeEach, expect, it, vi } from "vitest";
import type { ImportReport } from "./types";

// What the device holds; a restore writes the backup's over it, as the backend does.
let saved: Record<string, string> = {};
let player: Record<string, unknown> = {};
let report: ImportReport;
const inBackup = {
  ui: JSON.stringify({ posterSize: "large", showTop10: false }),
  language: "pt-BR",
};
vi.mock("./api", () => ({
  api: {
    setting: async (k: string) => saved[k] ?? null,
    setSetting: async (k: string, v: string) => void (saved[k] = v),
    playerPrefs: async () => player,
    savePlayerPrefs: async (p: Record<string, unknown>) => void (player = { ...player, ...p }),
    language: async () => saved.language,
    profiles: async () => ({ profiles: [], active: 1 }),
    importBackup: async () => {
      saved = { ...saved, ...inBackup };
      player = { subScale: 1.5, sourceMode: "manual" };
      return report;
    },
  },
}));
vi.stubGlobal("sessionStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const { restoreBackup } = await import("./restore");
const { ui, loadUi, saveUi } = await import("./ui.svelte");
const { playerPrefs, loadPlayerPrefs } = await import("./playerPrefs.svelte");
const { sourceMode } = await import("./playback.svelte");
const { locale, setLocale } = await import("./i18n/index.svelte");
const file = { text: async () => "{}" } as File;

beforeEach(async () => {
  saved = { language: "en" };
  player = {};
  report = { profiles: [{ name: "Ana", library: 0, progress: 0, watched: 0, lists: 0, listsLeftOut: 0 }], addonsAdded: 2, addonsFailed: [], addonsLocked: 0 };
  await setLocale("en");
  await loadUi();
  await loadPlayerPrefs();
});

it("a_restored_backup_shows_at_once_and_the_next_change_keeps_it", async () => {
  await restoreBackup(file);
  expect(ui.posterSize).toBe("large");
  expect(playerPrefs.subScale).toBe(1.5);
  expect(sourceMode()).toBe("manual");
  expect(locale()).toBe("pt-BR");
  // Each change saves them all: over what came back, not over what was here before.
  await saveUi({ heroAutoplay: false });
  expect(JSON.parse(saved.ui)).toMatchObject({ posterSize: "large", showTop10: false, heroAutoplay: false });
});

it("says_what_did_not_come_back", async () => {
  saved.language = "pt-BR";
  expect(await restoreBackup(file)).toBe("Backup restaurado: 1 perfil, 2 addons");
  report.addonsFailed = ["example.com"];
  report.profiles[0].listsLeftOut = 2;
  const text = await restoreBackup(file);
  expect(text).toContain("example.com");
  expect(text).toContain("2 listas");
});

it("says_when_the_lock_kept_the_addons_out", async () => {
  report.addonsAdded = 0;
  report.addonsLocked = 6;
  expect(await restoreBackup(file)).toBe(
    "Backup restaurado: 1 perfil, 0 addon. 6 addons ficaram de fora: só o perfil principal pode mudar os addons.",
  );
});
