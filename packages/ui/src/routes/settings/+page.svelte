<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import { accountPage } from "#lib/accountPage.ts";
  import { chooseLanguage } from "#lib/savedLanguage.ts";
  import { getVersion } from "@tauri-apps/api/app";
  import { AWAY_MS, api, inTauri, inWeb, listen } from "#lib/api.ts";
  import { loadPlayerPrefs, playerPrefs, savePlayerPrefs } from "#lib/playerPrefs.svelte.ts";
  import { catalogName, rowKey } from "#lib/catalogs.ts";
  import { loadHiddenRows, toggleHomeRow } from "#lib/homePrefs.ts";
  import Avatar from "#lib/components/Avatar.svelte";
  import Icon from "#lib/components/Icon.svelte";
  import ProfileEditor from "#lib/components/ProfileEditor.svelte";
  import SyncSection from "#lib/components/SyncSection.svelte";
  import ConnectedServices from "#lib/components/ConnectedServices.svelte";
  import ViewingTime from "#lib/components/ViewingTime.svelte";
  import { LOCALES, errorTextOr, locale, t, type Locale, tn } from "#lib/i18n/index.svelte.ts";
  import { typeLabel } from "#lib/playback.svelte.ts";
  import { idle, idleOptions, setIdle } from "#lib/idle.svelte.ts";
  import { MAX_PROFILES, activeProfile, isKids, session, switchProfile } from "#lib/session.svelte.ts";
  import { openOnboarding } from "#lib/onboarding.svelte.ts";
  import { restoreBackup } from "#lib/restore.ts";
  import { mayDeleteProfile, mayEditProfile } from "#lib/household.ts";
  import { page } from "$app/state";
  import { afterNavigate, goto } from "$app/navigation";
  import { isAndroid, nuvioHere } from "#lib/platform.ts";
  import { layout, touchPlayer } from "#lib/layout.svelte.ts";
  import { applyNow, checkNow, refreshUpdates, updateNeedsPerson, updates } from "#lib/updater.svelte.ts";
  import { calm, saveUi, ui, type PosterSize, type UiPrefs } from "#lib/ui.svelte.ts";
  import { canLocalize } from "#lib/localize.svelte.ts";
  import { feedbackMailto, osLabel } from "#lib/feedback.ts";
  import { LANG_CHOICES, isKnownLang, langValue, withFallback } from "#lib/langChoices.ts";
  import { describeUpdate, tapInstalls } from "#lib/updateLine.ts";
  import { install, pwa } from "#lib/pwa.svelte.ts";
  import { SOUND_MODES, maxVolume, soundMode, soundPatch } from "#lib/player/sound.ts";
  import { filmVolume } from "#lib/filmVolume.svelte.ts";
  import { nitsOf, screenHdr } from "#lib/hdr.ts";
  import { DECODER_KEY, decodedHere, type Decoded, type Way } from "#lib/decoder.ts";
  import type { AddonsAccess, CatalogRef, PlayerPrefs, Profile, QualityPref, ScreenInfo, SubStyle, TorrentPolicy } from "#lib/types.ts";
  import type { MessageKey } from "#lib/i18n/en.ts";

  const MAX_VOLUME = maxVolume(inWeb);

  let version = $state("");
  // Only the version, the platform and the system's name: nothing about the person.
  const reportMail = $derived(
    feedbackMailto({
      version,
      platform: isAndroid ? "android" : inTauri ? "windows" : "web",
      os: osLabel(typeof navigator === "undefined" ? "" : navigator.userAgent),
    }),
  );
  let prefs = $derived({ ...playerPrefs });
  // Preview a drag locally. Only the value at release belongs in the device setting.
  let volume = $derived(prefs.volume);
  /** How far along a slider is, for its groove. */
  const fill = (at: number, min: number, max: number) => `${((Math.min(at, max) - min) / (max - min)) * 100}%`;
  let subScale = $derived(prefs.subScale);
  let subPos = $derived(prefs.subPos);
  let hidden = $state<string[]>([]);
  let catalogs = $state<CatalogRef[]>([]);
  let note = $state<string | null>(null);
  let backupBusy = $state<"export" | "restore" | null>(null);
  let access = $state<AddonsAccess | null>(null);
  // Signed in to an account (SyncSection keeps it current): only then is there a family lock
  // to speak of (R-ADD-4).
  let signedIn = $state(false);
  let activeSection = $state("perfis");

  // A kids profile manages no account, add-ons or data, nor what is everybody's on this device
  // (R-PROF-10): those sections stay out.
  const kids = $derived(isKids());
  // Somebody to choose, or a PIN to ask, and a grown-up to decide it.
  const asksWho = $derived(!kids && (session.profiles.length > 1 || !!activeProfile()?.locked));
  const minutes = $derived(new Intl.NumberFormat(locale(), { style: "unit", unit: "minute" }));
  let servicesShown = $state(false);
  // The Windows app can open the "Install" links of add-on pages (R-ADD-2): offered to who may
  // change add-ons. Windows keeps the choice, so it is asked, not read from the settings.
  const linksShown = $derived(!isAndroid && !inWeb && !layout.mobile && !kids && !!access?.editable);
  let links = $state(false);
  async function setLinks(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    const on = box.checked;
    try {
      await api.setAddonLinks(on);
      links = on;
      flash(t("settings.playerSaved"));
    } catch {
      box.checked = links;
      flash(t("settings.notSaved"));
    }
  }
  type Section = [string, MessageKey];
  const grownUps = (...sections: Section[]) => (kids ? [] : sections);
  // The sound is the device's: a kids profile has none of it there.
  const playback: MessageKey = $derived(kids ? "settings.playback" : "settings.playbackSound");
  // By subject, as people look for things; whose a choice is, the section says itself (R-SET-6).
  const GROUPS: { label: string; sections: Section[] }[] = $derived([
    {
      label: t("settings.groupAccount"),
      sections: [
        ["perfis", "settings.profiles"],
        ...grownUps(["conta", "settings.account"]),
        ["tempo", "settings.history"],
        // Trakt and SIMKL, only when this build can reach one and the profile may connect
        // (R-TRK-6), and Discord.
        ...(servicesShown ? ([["servicos", "services.title"]] as Section[]) : []),
      ],
    },
    {
      label: t("settings.groupWatch"),
      sections: [
        ["idioma", "settings.languages"],
        ["legendas", "settings.subtitles"],
        ["reproducao", playback],
        ...grownUps(["fontes", "settings.qualityData"]),
      ],
    },
    {
      label: "Tutio",
      sections: [
        ...grownUps(["inicio", "settings.home"], ["aparencia", "settings.appearance"], ["complementos", "nav.addons"], ["dados", "settings.data"]),
        // Keyboard shortcuts only mean something where there is a keyboard.
        ...(isAndroid || touchPlayer ? [] : ([["atalhos", "settings.shortcuts"]] as Section[])),
        ["sobre", "settings.aboutTitle"],
      ],
    },
  ]);

  const ids = $derived(GROUPS.flatMap((g) => g.sections.map(([id]) => id)));

  // A phone has no room for the menu beside the sections: the page is the menu, and what is
  // picked opens in its place, alone (R-SET-6). The address says which, so Back closes it.
  const opened = $derived(
    layout.mobile ? (ids.find((id) => id === page.url.hash.slice(1) && id !== "complementos") ?? null) : null,
  );
  const away = (id: string) => layout.mobile && opened !== id;
  let listAt = 0;
  let fromList = false;
  function openSection() {
    listAt = scrollY;
    fromList = true;
  }
  function closeSection(e: MouseEvent) {
    e.preventDefault();
    // Opened from the list: the way back is the phone's own, so that it isn't walked twice.
    if (fromList) history.back();
    else goto("/settings", { replace: true }).catch(() => {});
  }
  let before: string | null | undefined;
  $effect(() => {
    const [was, now] = [before, opened];
    before = now;
    if (was === undefined || was === now || !layout.mobile) return;
    // Where the list was, on the line that was opened; a section, from its top.
    scrollTo(0, now ? 0 : listAt);
    const line = now ? sectionsEl?.querySelector<HTMLElement>(`#${now} h2`) : side?.querySelector<HTMLElement>(`a[href="#${was}"]`);
    if (now) line?.setAttribute("tabindex", "-1");
    if (!now) fromList = false;
    // After the browser is done with the address: going to a `#` takes the focus off everything.
    const frame = requestAnimationFrame(() => line?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  // Highlight the section being read in the side menu: the last one that reached the top. The
  // last ones never do: at the end of the page it is the one picked, or the last.
  const READ_AT = 160;
  let picked: string | null = null;
  function follow() {
    const end = Math.ceil(scrollY + innerHeight) >= document.documentElement.scrollHeight - 1;
    if (!end) picked = null;
    const top = (id: string) => document.getElementById(id)?.getBoundingClientRect().top ?? Infinity;
    activeSection = (end && (picked ?? ids.at(-1))) || (ids.findLast((id) => top(id) <= READ_AT) ?? ids[0]);
  }
  function pick(id: string) {
    if (layout.mobile) return openSection();
    activeSection = picked = id;
  }
  $effect(() => {
    if (layout.mobile) return;
    void ids;
    addEventListener("scroll", follow, { passive: true });
    return () => removeEventListener("scroll", follow);
  });

  // Audio and subtitle language (lib/langChoices.ts): a choice is saved with English as its fallback.
  async function setLang(field: "audioLangs" | "subLangs", e: Event) {
    const v = (e.currentTarget as HTMLSelectElement).value;
    await setPref(field, v ? withFallback(v) : "");
  }

  async function setPref<K extends keyof PlayerPrefs>(k: K, v: PlayerPrefs[K]) {
    await savePrefs({ [k]: v });
  }

  const sound = $derived(soundMode(prefs));

  const QUALITIES: [QualityPref, MessageKey][] = [
    ["fhd", "settings.qualityFhd"],
    ["best", "settings.qualityBest"],
    ["hd", "settings.qualityHd"],
  ];

  const SUB_COLORS: [string, MessageKey][] = [
    ["#FFFFFF", "settings.colorWhite"],
    ["#FFE14D", "settings.colorYellow"],
    ["#7FE3FF", "settings.colorCyan"],
    ["#9BF59B", "settings.colorGreen"],
  ];

  async function clearCache() {
    try {
      flash(tn("settings.cacheCleared", await api.clearCache()));
    } catch (e) {
      flash(errorTextOr(e, "err.unexpected"));
    }
  }

  let clearArmed = $state(false);
  let clearArmTimer: ReturnType<typeof setTimeout> | undefined;
  let clearingContinue = false;
  async function clearContinue() {
    if (clearingContinue) return;
    if (!clearArmed) {
      clearArmed = true;
      clearTimeout(clearArmTimer);
      clearArmTimer = setTimeout(() => (clearArmed = false), 4000);
      return;
    }
    clearTimeout(clearArmTimer);
    clearArmed = false;
    clearingContinue = true;
    // The row lists 20 at a time: keep going until it is empty. The first failure stops it
    // and is told: counting failed removals as cleared went round the same list 50 times and
    // reported a thousand cleared.
    let cleared = 0;
    try {
      for (let round = 0; round < 50; round++) {
        const list = await api.continueWatching();
        if (!list.length) break;
        for (const p of list) {
          await api.removeProgress(p.metaId);
          cleared += 1;
        }
      }
    } catch (e) {
      flash(errorTextOr(e, "err.unexpected"));
      return;
    } finally {
      clearingContinue = false;
    }
    flash(cleared ? tn("settings.continueCleared", cleared) : t("settings.continueNone"));
  }

  // Profile editor: null = closed, 0 = new profile.
  let editing = $state<number | null>(null);

  // "Add profile" from "who's watching?" opens the editor straight away, once: switching or
  // deleting a profile remounts this page, and a ?new=1 still in the address would open an
  // empty editor again. So it is read once here and then dropped from the address.
  let openNew = page.url.searchParams.get("new") === "1";
  $effect(() => {
    if (openNew && session.ready && session.profiles.length < MAX_PROFILES) {
      openNew = false;
      edit(null);
    }
  });
  afterNavigate(() => {
    if (!page.url.searchParams.has("new")) return;
    goto(page.url.pathname + page.url.hash, { replace: true, reset: false }).catch(() => {});
  });

  $effect(() => {
    getVersion()
      .then((v) => (version = v))
      .catch(() => {});
    loadPlayerPrefs().catch(() => {});
    if (!isAndroid) {
      api.discordAvailable().then((ok) => (discordOffered = ok)).catch(() => {});
      api.setting(DISCORD_KEY).then((v) => (discord = v === "1")).catch(() => {});
      api.addonLinksOn().then((on) => (links = on)).catch(() => {});
      api.screens().then((all) => (screens = all)).catch(() => {});
    }
    loadSaved();
    refreshUpdates();
  });

  // What only this page keeps a copy of; a restored backup may have changed it.
  function loadSaved() {
    api.setting(ANISKIP_KEY).then((v) => (aniskip = v !== "0")).catch(() => {});
    if (!isAndroid && !inWeb) api.setting(DECODER_KEY).then((v) => (decoded = decodedHere(v))).catch(() => {});
    loadHiddenRows()
      .then((h) => (hidden = h))
      .catch(() => {});
    api.board().then((b) => (catalogs = b)).catch(() => {});
  }

  // Who may change what: read again when the profile in use changes here, on signing in or out,
  // and when a sync brings the lock switched on the account's page.
  function loadAccess() {
    api.addonsAccess().then((a) => (access = a)).catch(() => {});
  }
  $effect(() => {
    void signedIn;
    loadAccess();
  });
  $effect(() => {
    const off = listen("sync-changed", loadAccess);
    return () => void off.then((f) => f());
  });

  async function clearSourceHistory() {
    try {
      await api.clearSourceStats();
      flash(t("settings.sourceHistoryCleared"));
    } catch (e) {
      flash(errorTextOr(e, "err.unexpected"));
    }
  }

  // What the core allows (lib/household.ts), so the page offers nothing it would refuse.
  const mayEdit = (id: number) => !kids && mayEditProfile(access, id);
  const mayDelete = (id: number) => mayDeleteProfile(access, id, session.active);

  let noteTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => {
    clearTimeout(noteTimer);
    clearTimeout(clearArmTimer);
  });
  function flash(text: string) {
    note = text;
    clearTimeout(noteTimer);
    // "Saved" comes with every change, over what is being read: gone as soon as it is seen.
    noteTimer = setTimeout(() => (note = null), text === t("settings.playerSaved") ? 1500 : 3000);
  }

  // The community's times ("Skip intro"): AniSkip's for anime and, but for the browser, IntroDB's
  // for films and series. A key of its own, read by the core (tutio_core::keys ANISKIP), on unless
  // set to "0". A switch that didn't save flips back and says so.
  const ANISKIP_KEY = "skip.aniskip";
  // What Decoder AutoTune found out about this computer.
  let decoded = $state.raw<Decoded[]>([]);
  // What this computer's screens do with HDR, and whether another rate would suit some films.
  let screens = $state.raw<ScreenInfo[]>([]);
  const DECODED: Record<Way, MessageKey> = {
    card: "settings.decodedCard",
    cardLight: "settings.decodedCardLight",
    processor: "settings.decodedProcessor",
    processorLight: "settings.decodedProcessorLight",
    heavy: "settings.decodedHeavy",
  };
  async function decodeAnew() {
    try {
      await api.setSetting(DECODER_KEY, "");
      decoded = [];
      flash(t("settings.decodedCleared"));
    } catch (e) {
      flash(errorTextOr(e, "err.unexpected"));
    }
  }

  let aniskip = $state(true);
  async function setAniskip(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    const on = box.checked;
    try {
      await api.setSetting(ANISKIP_KEY, on ? "1" : "0");
      aniskip = on;
      flash(t("settings.playerSaved"));
    } catch {
      box.checked = aniskip;
      flash(t("settings.notSaved"));
    }
  }

  // Discord's "Watching" (tutio_core::keys DISCORD_PRESENCE): this computer only, off unless
  // set to "1". Offered when the build has a Discord app ID, never on Android or to a kids
  // profile (the core refuses it too). Switched off, whatever Discord shows goes away.
  const DISCORD_KEY = "discord.presence";
  let discordOffered = $state(false);
  let discord = $state(false);
  async function setDiscord(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    const on = box.checked;
    try {
      await api.setSetting(DISCORD_KEY, on ? "1" : "0");
      discord = on;
      if (!on) api.discordPresence(null).catch(() => {});
      flash(t("settings.playerSaved"));
    } catch {
      box.checked = discord;
      flash(t("settings.notSaved"));
    }
  }

  async function savePrefs(patch: Partial<PlayerPrefs>) {
    // Keep the native control and its displayed value together even while waiting for the
    // initial read. If that read fails the shared object never changed, so undo the draft here.
    prefs = { ...prefs, ...patch };
    const saved = await savePlayerPrefs(patch).catch(() => false);
    if (!saved) prefs = { ...playerPrefs };
    flash(t(saved ? "settings.playerSaved" : "settings.notSaved"));
  }

  // Saved on the saved copy, never on what this page drew: until that copy is read, the
  // switches show every row on, and saving that would drop every row hidden before (for every
  // profile on this device: the setting stays on the device and doesn't sync).
  async function toggleCatalog(c: CatalogRef, e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    try {
      const next = await toggleHomeRow(rowKey(c));
      if (next) hidden = next;
      flash(t(next ? "settings.playerSaved" : "settings.homeNotSaved"));
    } catch (err) {
      flash(errorTextOr(err, "err.unexpected"));
    }
    // The switch flipped itself; when nothing was saved, `checked` doesn't change, so Svelte
    // wouldn't touch the box: set it to what the saved rows say.
    box.checked = !hidden.includes(rowKey(c));
  }

  async function changeLanguage(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    if (!(await chooseLanguage(select.value as Locale))) flash(t("settings.languageFailed"));
    // The list changed itself: when the language didn't, `locale()` didn't either and Svelte
    // wouldn't put the list back.
    select.value = locale();
  }

  // Look-and-feel choices: a change that couldn't be saved goes back (lib/ui.svelte.ts) and is
  // told.
  async function saveLook(patch: Partial<UiPrefs>) {
    // Failed and "nothing saved" (the saved copy couldn't be read) read the same to the person.
    const saved = await saveUi(patch).catch(() => false);
    flash(t(saved ? "settings.playerSaved" : "settings.notSaved"));
  }
  const on = (e: Event) => (e.currentTarget as HTMLInputElement).checked;
  type Switch = { [K in keyof UiPrefs]: UiPrefs[K] extends boolean ? K : never }[keyof UiPrefs];
  // Home's own rows, by the names they have there, in their order.
  const ROWS: [Switch, () => string][] = [
    ["showContinue", () => t("home.continue")],
    ["showTonight", () => t("tonight.lead")],
    ["showMyList", () => t("home.myList")],
    ["showTop10", () => "Top 10"],
    ["showReleases", () => t("catalog.year")],
    ["showGenres", () => t("settings.rowGenres")],
  ];
  async function saveSwitch(k: Switch, e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    await saveLook({ [k]: box.checked });
    // The switch flipped itself; when the change went back, `ui[k]` ends where it started and
    // Svelte wouldn't touch the box: set it to what is kept.
    box.checked = ui[k];
  }

  // Keep the update line current while Settings is open: a download runs, a background look
  // starts, or the person flips Android's install switch in the system's settings.
  $effect(() => {
    const status = updates.status;
    if (!status?.supported) return;
    const timer = setInterval(refreshUpdates, status.busy ? 1000 : 5000);
    return () => clearInterval(timer);
  });

  const upd = $derived(updates.status);
  const updateLine = $derived(describeUpdate(upd, isAndroid, inWeb));

  async function checkUpdates() {
    await checkNow().catch(() => flash(t("settings.updateFailed")));
  }

  async function applyUpdate() {
    await applyNow().catch((e) =>
      flash(t(String(e).includes("update_busy") ? "settings.updateBusy" : "settings.updateApplyFailed")),
    );
  }

  let profilesEl = $state<HTMLElement>();
  /** Opens the editor under the profile (a new one's under the list) and brings the two into view. */
  async function edit(p: Profile | null) {
    editing = p ? p.id : 0;
    await tick();
    const editor = profilesEl?.querySelector<HTMLElement>(".editor");
    // The editor itself, not its first field: that would raise a phone's keyboard over it.
    editor?.focus({ preventScroll: true });
    const top = editor?.closest("li")?.previousElementSibling ?? editor;
    top?.scrollIntoView({ block: "start", behavior: calm() ? "auto" : "smooth" });
  }
  async function closeEditor() {
    const opener = `#edit-${editing}`;
    editing = null;
    await tick();
    // A profile just deleted has no button left, nor has "Add profile" once there are enough.
    (profilesEl?.querySelector<HTMLElement>(opener) ?? profilesEl?.querySelector<HTMLElement>("#edit-0"))?.focus();
  }

  // What an export or a restore did, a folder's path or what stayed out: it stays on screen,
  // longer to read than a passing note.
  let backupSaid = $state<string | null>(null);

  async function exportBackup() {
    backupBusy = "export";
    backupSaid = null;
    try {
      backupSaid = t("settings.backupSaved", { path: await api.exportBackup() });
    } catch (e) {
      backupSaid = t("settings.backupFailed", { error: errorTextOr(e, "err.unexpected") });
    } finally {
      backupBusy = null;
    }
  }

  async function importBackup(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    backupBusy = "restore";
    backupSaid = null;
    try {
      backupSaid = await restoreBackup(file);
      loadSaved();
    } catch (err) {
      backupSaid = errorTextOr(err, "err.unexpected");
    } finally {
      backupBusy = null;
    }
  }

  // Narrow windows show the sections as one line, low ones don't fit the whole column: the one being
  // read stays in sight.
  let side = $state<HTMLElement>();
  let sectionsEl = $state<HTMLElement>();
  $effect(() => {
    const on = side?.querySelector<HTMLElement>(`a[href="#${activeSection}"]`);
    if (layout.mobile || !side || !on) return;
    side.scrollTo({
      left: on.offsetLeft - side.clientWidth / 2 + on.offsetWidth / 2,
      top: on.offsetTop - side.clientHeight / 2 + on.offsetHeight / 2,
      behavior: calm() ? "auto" : "smooth",
    });
  });

</script>

<svelte:head><title>{t("settings.title")} | Tutio</title></svelte:head>

<!-- Every choice that is on or off: its name and what it does, and the switch at the end of the row. -->
{#snippet option(label: MessageKey, hint: MessageKey | null, checked: boolean | undefined, onchange: (e: Event) => void)}
  <label class="switch option">
    <span class="option-text">
      <b>{t(label)}</b>
      {#if hint}<small id="{label}-hint">{t(hint)}</small>{/if}
    </span>
    <input type="checkbox" {checked} {onchange} aria-label={t(label)} aria-describedby={hint ? `${label}-hint` : undefined} />
    <span class="track" aria-hidden="true"></span>
  </label>
{/snippet}
{#snippet lookSwitch(k: Switch, label: MessageKey, hint: MessageKey | null)}
  {@render option(label, hint, ui[k], (e) => saveSwitch(k, e))}
{/snippet}
<!-- One of a few ways, all in sight: nobody opens a list to find out what it holds. -->
{#snippet card(on: boolean, pick: () => void, label: MessageKey, hint: MessageKey | null)}
  <button role="radio" class="mode" aria-checked={on} class:on onclick={pick}>
    <b>{t(label)}</b>
    {#if hint}<small>{t(hint)}</small>{/if}
  </button>
{/snippet}
<!-- Whose a choice is (R-SET-6), where there is somebody else it could be for. -->
{#snippet scope(mine: boolean)}
  {#if session.profiles.length > 1}<p class="scope">{t(mine ? "settings.scopeMine" : "settings.scopeDevice")}</p>{/if}
{/snippet}
{#snippet advanced(text: MessageKey, body: Snippet)}
  <details class="more">
    <summary><b>{t("settings.advanced")}</b><small>{t(text)}</small></summary>
    <div class="grid">{@render body()}</div>
  </details>
{/snippet}

<!-- PINs and kids profiles are the account's (R-PROF-9, R-PROF-10): said where people look for them. -->
{#snippet locks()}
  <p class="small locks">
    {#if signedIn}
      {t("onboarding.accountSite")}
      <button class="link" onclick={() => api.openLink(accountPage(locale())).catch(() => {})}>{t("onboarding.accountSiteLink")}</button>
    {:else}
      {t("settings.locksNeedAccount")}
      <a class="link" href="#conta" onclick={() => pick("conta")}>{t("settings.account")}</a>
    {/if}
  </p>
{/snippet}

{#snippet discordSwitch()}
  {@render option("settings.discord", "settings.discordHint", discord, setDiscord)}
{/snippet}

{#snippet clearRow()}
  <div class="maint">
    <div>
      <b>{t("settings.clearContinue")}</b>
      <!-- The question goes here, not on the button: longer, it would squeeze the text beside it. -->
      <small role="status">{t(clearArmed ? "settings.confirmClear" : signedIn ? "settings.clearContinueHintAccount" : "settings.clearContinueHint")}</small>
    </div>
    <button class="btn small danger" class:armed={clearArmed} onclick={clearContinue}>{t("common.clear")}</button>
  </div>
{/snippet}

{#snippet playAdvanced()}
  {@render option("sound.passthrough", "sound.passthroughHint", prefs.passthrough ?? false, (e) => setPref("passthrough", on(e)))}
  {@render option("settings.hwdec", "settings.hwdecHint", prefs.hwdec, (e) => setPref("hwdec", on(e)))}
  {#if prefs.hwdec && decoded.length}
    <div class="option">
      <div class="option-text">
        <b>{t("settings.decoded")}</b>
        {#each decoded as d (d.film)}<small>{t(DECODED[d.way], { film: d.film })}</small>{/each}
      </div>
      <button class="btn small" onclick={decodeAnew}>{t("settings.decodedAgain")}</button>
    </div>
  {/if}
  {#if screens.some((s) => s.gains)}
    {@render option("hdr.smart", "hdr.smartHint", prefs.smartHdr ?? false, (e) => setPref("smartHdr", on(e)))}
  {/if}
  {#if screens.some((s) => s.adapts)}
    {@render option("rate.match", "rate.matchHint", prefs.matchRate ?? false, (e) => setPref("matchRate", on(e)))}
  {/if}
  {#if screens.length}
    <div class="option">
      <div class="option-text">
        <b>{t("hdr.screens")}</b>
        {#each screens as s, i (i)}<small>{t(screenHdr(s), { name: s.name || t("hdr.thisScreen"), ...nitsOf(s) })}</small>{/each}
      </div>
    </div>
  {/if}
{/snippet}

{#snippet pickAdvanced()}
  {@render option("settings.hideCam", "settings.hideCamHint", prefs.hideCam, (e) => setPref("hideCam", on(e)))}
  <label for="maxsize">{t("settings.maxSize")}</label>
  <select id="maxsize" class="field select" value={String(prefs.maxSizeGb ?? 0)} onchange={(e) => setPref("maxSizeGb", Number(e.currentTarget.value))}>
    <option value="0">{t("settings.noLimit")}</option>
    {#each [2, 4, 8, 15, 25, 40] as gb (gb)}<option value={String(gb)}>{t("settings.upToGb", { n: gb })}</option>{/each}
  </select>
  <label for="exclude">{t("settings.excludeWords")}</label>
  <input id="exclude" class="field" value={prefs.excludeWords ?? ""} onchange={(e) => setPref("excludeWords", e.currentTarget.value)} placeholder={t("settings.excludeWordsPlaceholder")} />
  <div class="option">
    <div class="option-text">
      <b>{t("settings.clearSourceHistory")}</b>
      <small>{t("settings.sourceHistoryHint")}</small>
    </div>
    <button class="btn small" onclick={clearSourceHistory}>{t("common.clear")}</button>
  </div>
{/snippet}

<div class="page settings">
  <div class="head">
    {#if opened}
      <a class="icon-btn" href="/settings" onclick={closeSection} aria-label={t("common.back")}><Icon name="back" size={22} /></a>
    {/if}
    <h1 class="page-title">{t("settings.title")}</h1>
  </div>

  <div class="layout">
  {#if !opened}
  <nav class="side" aria-label={t("settings.title")} bind:this={side}>
    {#each GROUPS as group (group.sections[0][0])}
      <span class="side-group">{group.label}</span>
      {#each group.sections as [id, label] (id)}
        {@const on = !layout.mobile && activeSection === id}
        <!-- A phone's way to Add-ons, which its bar has no room for: straight to them. -->
        <a href={layout.mobile && id === "complementos" ? "/addons" : `#${id}`} class:active={on} aria-current={on ? "true" : undefined} onclick={() => pick(id)}>
          {t(label)}
          {#if layout.mobile}
            {#if id === "sobre" && updateNeedsPerson()}<span class="dot" aria-hidden="true"></span>{/if}
            <Icon name="right" size={16} />
          {/if}
        </a>
      {/each}
    {/each}
  </nav>
  {/if}

  <div class="sections" bind:this={sectionsEl}>
  <section id="perfis" bind:this={profilesEl} hidden={away("perfis")}>
    <header>
      <h2>{t("settings.profiles")}</h2>
      <p>{t("settings.profilesText")}</p>
    </header>
    {#if kids}<p class="small kidsnote">{t("kids.note")}</p>{/if}
    <ul class="profiles">
      {#each session.profiles as p (p.id)}
        {@const open = editing === p.id}
        <li class:current={p.id === session.active} class:open>
          <Avatar name={p.name} color={p.color} avatar={p.avatar} size={46} />
          <div class="p-name">
            <b>{p.name}</b>
            {#if p.kids}<span>{t("kids.badge")}</span>{/if}
            {#if p.locked}<span><Icon name="lock" size={12} /> {t("pin.locked")}</span>{/if}
            {#if p.id === session.active}<span>{t("settings.inUse")}</span>{/if}
          </div>
          <div class="p-actions">
            {#if p.id !== session.active}
              <button class="btn small" onclick={() => switchProfile(p.id).then((done) => done && loadAccess(), () => flash(t("profile.switchFailed")))}>{t("settings.useProfile")}</button>
            {/if}
            {#if mayEdit(p.id)}
              <button class="btn small" id="edit-{p.id}" aria-expanded={open} onclick={() => (open ? closeEditor() : edit(p))}>{t("settings.edit")}</button>
            {/if}
          </div>
        </li>
        {#if open}
          <li class="editing">
            <ProfileEditor profile={p} canDelete={session.profiles.length > 1 && mayDelete(p.id)} onclose={closeEditor} note={locks} />
          </li>
        {/if}
      {/each}
    </ul>

    {#if editing === 0}
      <ProfileEditor profile={null} onclose={closeEditor} note={locks} />
    {:else if kids}
      <!-- Nothing to add or change from a kids profile. -->
    {:else if session.profiles.length < MAX_PROFILES}
      <button class="btn" id="edit-0" onclick={() => edit(null)}><Icon name="plus" size={18} />{t("settings.addProfile")}</button>
    {:else}
      <p class="muted small">{t("settings.profileLimit", { max: MAX_PROFILES })}</p>
    {/if}

    {#if asksWho}
      <div class="grid top">
        <label for="who">{t("settings.whoAfter")}</label>
        <select id="who" class="field select" value={idle.minutes} onchange={(e) => flash(t(setIdle(Number(e.currentTarget.value)) ? "settings.playerSaved" : "settings.whoNotKept"))} aria-describedby="who-hint">
          {#each idleOptions as n (n)}<option value={n}>{n ? minutes.format(n) : t("settings.whoNever")}</option>{/each}
        </select>
        <span class="hint under-hint" id="who-hint">{t("settings.whoText")}</span>
      </div>
    {/if}
  </section>

  {#if !kids}
    <div id="conta" class="anchor" hidden={away("conta")}><SyncSection bind:hasAccount={signedIn} /></div>
  {/if}

  <div hidden={away("tempo")}><ViewingTime {signedIn} say={flash} more={kids ? undefined : clearRow} /></div>

  <div hidden={away("servicos")}><ConnectedServices bind:shown={servicesShown} more={discordOffered && !kids ? discordSwitch : undefined} /></div>

  <section id="idioma" hidden={away("idioma")}>
    <header>
      <h2>{t("settings.languages")}</h2>
      {@render scope(true)}
    </header>
    <div class="grid">
      <!-- The language's country rates a kids profile's titles: not its choice (R-PROF-10). -->
      <label for="lang">{t("settings.language")}</label>
      <select id="lang" class="field select" value={locale()} onchange={changeLanguage} disabled={kids}>
        {#each LOCALES as l (l.code)}
          <option value={l.code}>{l.label}</option>
        {/each}
      </select>
      {#if kids}<span class="hint under-hint">{t("kids.languageNote")}</span>{/if}

      <label for="alang">{t("settings.audioLang")}</label>
      <select id="alang" class="field select" value={langValue(prefs.audioLangs)} onchange={(e) => setLang("audioLangs", e)} aria-describedby="alang-hint">
        <option value="">{t("settings.langApp")}</option>
        {#each LANG_CHOICES as [codes, name] (codes)}<option value={codes}>{name}</option>{/each}
        {#if !isKnownLang(prefs.audioLangs)}<option value={prefs.audioLangs}>{prefs.audioLangs}</option>{/if}
      </select>
      <span class="hint under-hint" id="alang-hint">{t("settings.audioLangHint")}</span>

      <label for="slang">{t("settings.subLang")}</label>
      <select id="slang" class="field select" value={langValue(prefs.subLangs)} onchange={(e) => setLang("subLangs", e)}>
        <option value="">{t("settings.langApp")}</option>
        {#each LANG_CHOICES as [codes, name] (codes)}<option value={codes}>{name}</option>{/each}
        {#if !isKnownLang(prefs.subLangs)}<option value={prefs.subLangs}>{prefs.subLangs}</option>{/if}
      </select>
    </div>
  </section>

  <section id="legendas" hidden={away("legendas")}>
    <header>
      <h2>{t("settings.subtitles")}</h2>
      {@render scope(true)}
    </header>
    <div class="sub-preview" aria-hidden="true">
      <span
        class:shadow={prefs.subStyle === "shadow"}
        class:box={prefs.subStyle === "box"}
        style:color={prefs.subColor ?? "#FFFFFF"}
        style:font-size={`${Math.round(22 * (subScale ?? 1))}px`}
        style:font-weight={prefs.subBold ? 750 : 550}
        style:bottom={`${(100 - (subPos ?? 100)) * 1.4 + 12}px`}
      >{t("settings.subSample")}</span>
    </div>
    <div class="grid">
      {@render option("settings.subsShow", "settings.subsShowHint", !prefs.subsOff, (e) => setPref("subsOff", !on(e)))}

      <label for="sscale">{t("settings.subSize")}</label>
      <div class="range">
        <input id="sscale" class="slider" style:--fill={fill(subScale ?? 1, 0.6, 2)} type="range" min="0.6" max="2" step="0.1" bind:value={subScale} onchange={(e) => setPref("subScale", e.currentTarget.valueAsNumber)} />
        <span>{Math.round((subScale ?? 1) * 100)}%</span>
      </div>

      <span class="grid-label">{t("settings.subColor")}</span>
      <div class="swatch-row" role="radiogroup" aria-label={t("settings.subColor")}>
        {#each SUB_COLORS as [c, label] (c)}
          <button role="radio" aria-checked={(prefs.subColor ?? "#FFFFFF") === c} class:on={(prefs.subColor ?? "#FFFFFF") === c} style:background={c} title={t(label)} aria-label={t(label)} onclick={() => setPref("subColor", c)}></button>
        {/each}
      </div>

      <label for="sstyle">{t("settings.subStyle")}</label>
      <select id="sstyle" class="field select" value={prefs.subStyle ?? "outline"} onchange={(e) => setPref("subStyle", e.currentTarget.value as SubStyle)}>
        <option value="outline">{t("settings.subStyleOutline")}</option>
        <option value="shadow">{t("settings.subStyleShadow")}</option>
        <option value="box">{t("settings.subStyleBox")}</option>
      </select>

      {#if !inWeb}
      <label for="spos">{t("settings.subPos")}</label>
      <div class="range">
        <input id="spos" class="slider" style:--fill={fill(subPos ?? 100, 70, 100)} type="range" min="70" max="100" step="1" bind:value={subPos} onchange={(e) => setPref("subPos", e.currentTarget.valueAsNumber)} />
        <span>{(subPos ?? 100) >= 100 ? t("settings.subPosBottom") : `${100 - (subPos ?? 100)}`}</span>
      </div>
      {/if}

      {@render option("settings.subBold", null, prefs.subBold ?? false, (e) => setPref("subBold", on(e)))}
    </div>
  </section>

  <section id="reproducao" hidden={away("reproducao")}>
    <header>
      <h2>{t(playback)}</h2>
      {@render scope(true)}
    </header>
    <div class="grid">
      {@render option("settings.autoNext", "settings.autoNextHint", prefs.autoNext !== false, (e) => setPref("autoNext", on(e)))}
      {@render option("settings.autoSkip", "settings.autoSkipHint", prefs.autoSkip ?? false, (e) => setPref("autoSkip", on(e)))}
    </div>
    {#if !kids}
      <div class="device">
        {@render scope(false)}
        <div class="grid">
          {@render option("player.skipAniSkip", "player.skipAniSkipHint", aniskip, setAniskip)}
          <!-- Android always plays full screen, chooses the decoder itself and what a receiver gets:
               those options would do nothing there. The same goes for a browser's <video>, whose
               full screen also needs a click. -->
          {#if !isAndroid && !inWeb}
            {@render option("settings.startFullscreen", null, prefs.startFullscreen ?? false, (e) => setPref("startFullscreen", on(e)))}
          {/if}

          <label for="seekstep">{t("settings.seekStep")}</label>
          <select id="seekstep" class="field select" value={String(prefs.seekStep ?? 10)} onchange={(e) => setPref("seekStep", Number(e.currentTarget.value))}>
            {#each [5, 10, 15, 30] as n (n)}<option value={String(n)}>{t("settings.seconds", { n })}</option>{/each}
          </select>

          {#if !filmVolume.fixed}
            <label for="volume">{t("settings.startVolume")}</label>
            <div class="range">
              <input id="volume" class="slider" style:--fill={fill(volume ?? 100, 10, MAX_VOLUME)} type="range" min="10" max={MAX_VOLUME} step="5" bind:value={volume} onchange={(e) => setPref("volume", e.currentTarget.valueAsNumber)} />
              <span>{Math.min(volume ?? 100, MAX_VOLUME)}%</span>
            </div>
          {/if}
        </div>

        <h3 id="sound">{t("sound.title")}</h3>
        <div class="modes" role="radiogroup" aria-labelledby="sound">
          {#each SOUND_MODES as [mode, name, hint] (mode)}
            {@render card(sound === mode, () => savePrefs(soundPatch(mode)), name, hint)}
          {/each}
        </div>
        {#if inWeb}<p class="hint">{t("sound.webHint")}</p>{/if}

        {#if !isAndroid && !inWeb}{@render advanced("settings.advancedPlay", playAdvanced)}{/if}
      </div>
    {/if}
  </section>

  {#if !kids}
  <section id="fontes" hidden={away("fontes")}>
    <header>
      <h2>{t("settings.qualityData")}</h2>
      {@render scope(false)}
    </header>
    <h3 id="quality">{t("settings.quality")}</h3>
    <div class="modes" role="radiogroup" aria-labelledby="quality">
      {#each QUALITIES as [quality, label] (quality)}
        {@render card((prefs.quality ?? "fhd") === quality, () => setPref("quality", quality), label, null)}
      {/each}
    </div>
    <h3 id="onwatch">{t("settings.onWatch")}</h3>
    <div class="modes" role="radiogroup" aria-labelledby="onwatch">
      {@render card((prefs.sourceMode ?? "auto") === "auto", () => setPref("sourceMode", "auto"), "settings.sourceAuto", "settings.sourceAutoHint")}
      {@render card(prefs.sourceMode === "manual", () => setPref("sourceMode", "manual"), "settings.sourceManual", "settings.sourceManualHint")}
    </div>
    <!-- A browser reaches no torrent, so there is nothing to choose there. -->
    {#if !inWeb}
      <div class="grid top">
        <label for="torrents">{t("settings.torrents")}</label>
        <select id="torrents" class="field select" value={prefs.torrents ?? "allow"} onchange={(e) => setPref("torrents", e.currentTarget.value as TorrentPolicy)} aria-describedby="torrents-hint">
          <option value="allow">{t("settings.torrentsAllow")}</option>
          <option value="avoid">{t("settings.torrentsAvoid")}</option>
          <option value="never">{t("settings.torrentsNever")}</option>
        </select>
        <span class="hint under-hint" id="torrents-hint">{t("settings.torrentsHint")}</span>
      </div>
    {/if}
    {@render advanced("settings.advancedPick", pickAdvanced)}
  </section>

  <section id="inicio" hidden={away("inicio")}>
    <header>
      <h2>{t("settings.home")}</h2>
      {@render scope(false)}
    </header>
    {@render lookSwitch("heroAutoplay", "settings.heroAutoplay", "settings.heroAutoplayHint")}
    {@render lookSwitch("hideSeen", "settings.hideSeen", "settings.hideSeenHint")}
    <h3>{t("settings.rows")}</h3>
    <ul class="rows">
      {#each ROWS as [k, name] (k)}
        <li>
          <label class="switch">
            <input type="checkbox" checked={ui[k]} onchange={(e) => saveSwitch(k, e)} />
            <span class="track" aria-hidden="true"></span>
            <span class="row-name">{name()}</span>
          </label>
        </li>
      {/each}
      {#each catalogs as c, i (`${rowKey(c)}:${i}`)}
        <li>
          <label class="switch">
            <input type="checkbox" checked={!hidden.includes(rowKey(c))} onchange={(e) => toggleCatalog(c, e)} />
            <span class="track" aria-hidden="true"></span>
            <span class="row-name">{typeLabel(c.type)}: {catalogName(c)}<small>{c.addonName}</small></span>
          </label>
        </li>
      {/each}
    </ul>
    {#if !catalogs.length}<p class="muted">{t("settings.noCatalogs")}</p>{/if}
  </section>

  <section id="aparencia" hidden={away("aparencia")}>
    <header>
      <h2>{t("settings.appearance")}</h2>
      {@render scope(false)}
    </header>
    <div class="grid">
      <span class="grid-label">{t("settings.posterSize")}</span>
      <div class="seg" role="radiogroup" aria-label={t("settings.posterSize")}>
        {#each [["small", "settings.sizeSmall"], ["medium", "settings.sizeMedium"], ["large", "settings.sizeLarge"]] as [v, label] (v)}
          <button role="radio" aria-checked={ui.posterSize === v} class:on={ui.posterSize === v} onclick={() => saveLook({ posterSize: v as PosterSize })}>{t(label as MessageKey)}</button>
        {/each}
      </div>
      {@render lookSwitch("reduceMotion", "settings.reduceMotion", null)}
      {#if canLocalize()}{@render lookSwitch("localizedArt", "settings.localizedArt", "settings.localizedArtHint")}{/if}
    </div>
  </section>

  <section id="complementos" hidden={layout.mobile}>
    <header>
      <h2>{t("nav.addons")}</h2>
      <p>{t("settings.addonsText")}</p>
    </header>
    <a class="btn" href="/addons"><Icon name="addons" size={18} />{t("detail.manageAddons")}</a>
    <!-- The lock is the account's, switched on its web page (R-ADD-4); the app shows and
         enforces it. -->
    {#if access?.locked}
      <p class="small lockinfo"><Icon name="lock" size={14} />{t("settings.addonLockedBy", { main: access.mainName })}</p>
    {:else if access && signedIn && (access.isMain || session.profiles.length > 1)}
      <p class="small lockinfo">{t("settings.addonLockOff")}</p>
    {/if}
    {#if linksShown}
      <div class="grid links-switch">
        {@render option("settings.addonLinks", "settings.addonLinksHint", links, setLinks)}
      </div>
    {/if}
  </section>

  <section id="dados" hidden={away("dados")}>
    <header>
      <h2>{t("settings.data")}</h2>
      <p>{t("settings.dataText")}</p>
    </header>
    <div class="row wrap">
      <a class="btn primary" href="/import"><Icon name="plus" size={18} />{t(nuvioHere ? "settings.importButton" : "onboarding.importStremio")}</a>
      <button class="btn" onclick={exportBackup} disabled={!!backupBusy}>{t("settings.exportBackup")}</button>
      <label class="btn file" class:disabled={!!backupBusy}>
        {backupBusy === "restore" ? t("settings.restoring") : t("settings.restoreBackup")}
        <input
          type="file"
          accept="application/json,.json"
          onclick={() => api.holdUpdates(AWAY_MS)}
          onchange={importBackup}
          disabled={!!backupBusy}
        />
      </label>
    </div>
    <div role="status">{#if backupSaid}<p class="small said">{backupSaid}</p>{/if}</div>
  </section>
  {/if}

  {#if !isAndroid && !touchPlayer}
  <section id="atalhos" hidden={away("atalhos")}>
    <header><h2>{t("settings.shortcuts")}</h2></header>
    <dl>
      <dt>{t("shortcut.space")}</dt><dd>{t("shortcut.spaceDo")}</dd>
      <dt>← / → · J / L</dt><dd>{t("shortcut.arrowsStep", { n: prefs.seekStep ?? 10 })}</dd>
      <dt>Shift + ← / →</dt><dd>{t("shortcut.arrowsBig")}</dd>
      <dt>0 – 9</dt><dd>{t("shortcut.percentDo")}</dd>
      <dt>↑ / ↓ · {t("shortcut.wheel")}</dt><dd>{t("shortcut.volumeDo")}</dd>
      <dt>M</dt><dd>{t("shortcut.muteDo")}</dd>
      <dt>C</dt><dd>{t("shortcut.subsDo")}</dd>
      <dt>&lt; / &gt;</dt><dd>{t("shortcut.speedDo")}</dd>
      <dt>Z / X</dt><dd>{t("player.delayShortcutDo")}</dd>
      <dt>S</dt><dd>{t("player.skipShortcutDo")}</dd>
      <dt>Shift + N</dt><dd>{t("shortcut.nextDo")}</dd>
      <dt>{inWeb ? "" : "F11 · "}{t("shortcut.full")}</dt><dd>{t("shortcut.fullDo")}</dd>
      <dt>I</dt><dd>{t("diag.title")}</dd>
      <dt>Esc</dt><dd>{t("shortcut.escDo")}</dd>
      <dt>/ · Ctrl + K</dt><dd>{t("shortcut.searchDo")}</dd>
      <!-- The Windows app's own; a browser has its keys for it. -->
      {#if !inWeb}<dt>Ctrl + (+ / −)</dt><dd>{t("shortcut.zoomDo")}</dd>{/if}
    </dl>
  </section>
  {/if}

  <section id="sobre" hidden={away("sobre")}>
    <header>
      <h2>{t("settings.aboutTitle")}</h2>
    </header>
    <div class="row wrap links">
      <a class="btn" href={reportMail} target="_blank" rel="noreferrer">{t("settings.reportByEmail")}</a>
      {#if !kids}<button class="btn" onclick={() => openOnboarding()}>{t("onboarding.reopenButton")}</button>{/if}
    </div>
    {#if !kids}
      <div class="maint">
        <div>
          <b>{t("settings.clearCache")}</b>
          <small>{t("settings.clearCacheHint")}</small>
        </div>
        <button class="btn small" onclick={clearCache}>{t("common.clear")}</button>
      </div>
    {/if}
    {#if pwa.offer}
      <div class="maint">
        <div>
          <b>{t("install.title")}</b>
          <small>{t(`install.${pwa.offer}`)}</small>
        </div>
        {#if pwa.offer === "ask"}<button class="btn small primary" onclick={install}>{t("install.button")}</button>{/if}
      </div>
    {/if}
    <div class="maint about">
      <img src="/brand/mark-dark-bg.png" alt="" width="44" height="44" />
      <div>
        <b>Tutio {version}</b>
        {#if upd?.supported && updateLine}
          <small role="status">{updateLine}</small>
        {:else}
          <small>{t(isAndroid ? "settings.updatesTextAndroid" : "settings.updatesText")}</small>
        {/if}
      </div>
      {#if upd && tapInstalls(upd) && (upd.blocked || !isAndroid)}
        {@const allow = upd.blocked === "permission" || upd.blocked === "autoblocker"}
        <button class="btn small primary" onclick={applyUpdate} disabled={updates.applying}>
          {t(allow ? "settings.updateAllow" : isAndroid ? "settings.updateInstall" : inWeb ? "settings.updateReload" : "settings.updateRestart")}
        </button>
      {/if}
      {#if upd?.supported}
        <button class="btn small" onclick={checkUpdates} disabled={!!upd.busy || updates.applying}>
          {upd.busy ? t("settings.checking") : t("settings.checkNow")}
        </button>
      {/if}
    </div>
    <p class="small legal">{t("settings.about")} {t("settings.license")}</p>
    {#if canLocalize()}
      <!-- TMDB's terms ask apps using its API to say so, in these words. -->
      <p class="small legal">
        <a href="https://www.themoviedb.org" target="_blank" rel="noreferrer">TMDB</a> · {t("settings.tmdbNotice")}
      </p>
    {/if}
    <p class="small legal foot">
      <a href="https://github.com/marquezinii/tutio/releases" target="_blank" rel="noreferrer">{t("settings.whatsNew")}</a>
      <!-- Tutio is free; support is voluntary and buys cosmetic perks only (README). Ko-fi needs no GitHub account. -->
      <a href="https://ko-fi.com/vemryx" target="_blank" rel="noreferrer">{t("settings.support")}</a>
      <a href="https://github.com/marquezinii/tutio/issues/new/choose" target="_blank" rel="noreferrer">{t("settings.reportBug")}</a>
      <a href="https://github.com/marquezinii/tutio" target="_blank" rel="noreferrer">{t("settings.sourceCode")}</a>
      <a href="/settings/licenses">{t("settings.notices")}</a>
    </p>
  </section>
  </div>
  </div>
</div>

{#if note}<div class="toast" role="status">{note}</div>{/if}

<style>
  .settings {
    max-width: 1160px;
  }
  .settings [hidden] {
    display: none;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 22px;
  }
  .head .page-title {
    margin: 0;
  }
  .head .icon-btn {
    margin-left: -8px;
  }
  .layout {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: 28px;
    align-items: start;
  }
  .side {
    position: sticky;
    top: calc(var(--topbar-h) + 16px);
    display: flex;
    flex-direction: column;
    gap: 1px;
    max-height: calc(100vh - var(--topbar-h) - 32px);
    overflow-y: auto;
    scrollbar-width: thin;
  }
  .side a {
    flex: none;
    padding: 7px 14px;
    border-radius: var(--radius-m);
    color: var(--slate-2);
    font-weight: 600;
    font-size: 14.5px;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .side-group {
    flex: none;
    padding: 0 14px 6px;
    overflow: hidden;
    color: var(--slate);
    font-size: 12.5px;
    font-weight: 650;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .side a + .side-group {
    margin-top: 18px;
  }
  .side a:hover {
    color: var(--snow);
    background: var(--ink-2);
  }
  .side a.active {
    color: var(--snow);
    background: var(--ink-3);
  }
  .anchor {
    scroll-margin-top: 8px;
  }
  /* The app's smallest window still shows every section's name. */
  @media (max-height: 740px) {
    .side a {
      padding-block: 5px;
    }
  }
  @media (max-width: 900px) {
    /* minmax: no word or row of buttons, in any language, makes the page wider than the screen. */
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
    /* No room for a column: the sections become one line that stays under the top bar. */
    .side {
      z-index: 5;
      top: var(--topbar-h);
      flex-direction: row;
      gap: 4px;
      min-width: 0;
      margin: 0 calc(-1 * var(--gutter));
      padding: 8px var(--gutter);
      max-height: none;
      overflow: auto hidden;
      scrollbar-width: none;
      background: var(--ink);
      transition: top var(--t-med) var(--ease-out);
    }
    .side-group {
      display: none;
    }
    .side a {
      flex: 0 0 auto;
      border-radius: 999px;
      white-space: nowrap;
    }
    .layout {
      gap: 12px;
    }
    .settings section,
    .settings .profiles li:not(.editing),
    .settings :global(.editor),
    .anchor,
    .sections :global(:is(a, button, input, select, textarea)) {
      scroll-margin-top: 60px;
    }
    :global(html.bar-hidden) .side {
      top: var(--safe-top);
    }
  }
  /* The phone's: the sections by group, a line each. */
  :global(html.mobile) .side {
    position: static;
    flex-direction: column;
    gap: 0;
    max-height: none;
    margin: 0;
    padding: 0;
    overflow: visible;
    background: none;
  }
  :global(html.mobile) .side-group {
    display: block;
    padding: 0 0 6px;
    color: var(--snow);
    font-family: var(--font-display);
    font-size: 18px;
    white-space: normal;
  }
  :global(html.mobile) .side a {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 8px 0;
    border-radius: 0;
    box-shadow: 0 1px 0 var(--line);
    color: var(--snow);
    font-size: 16px;
    white-space: normal;
  }
  :global(html.mobile) .side a:hover {
    background: none;
  }
  :global(html.mobile) .side a:active {
    color: var(--slate-2);
  }
  :global(html.mobile) .side a + .side-group {
    margin-top: 28px;
  }
  .side :global(svg) {
    flex: 0 0 auto;
    margin-left: auto;
    color: var(--slate);
  }
  /* An update waits for the person: the same mark as on the bar below. */
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--snow);
  }
  /* A section opened by a link starts at the way back, not under it. */
  :global(html.mobile) .settings :is(section, .anchor) {
    scroll-margin-top: 100vh;
  }
  .sections :global(h2:focus) {
    outline: none;
  }
  .sub-preview {
    position: relative;
    height: 170px;
    margin-bottom: 20px;
    border-radius: var(--radius-m);
    overflow: hidden;
    background:
      linear-gradient(180deg, rgba(0, 0, 0, 0) 40%, rgba(0, 0, 0, 0.35)),
      linear-gradient(135deg, #3b4a6b, #1d2433 60%, #2c2a3f);
  }
  .sub-preview span {
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    /* On two lines where the screen is narrow, as a player does. */
    width: max-content;
    max-width: 100%;
    text-align: center;
    line-height: 1.25;
    padding: 2px 8px;
    text-shadow:
      -1.5px -1.5px 0 #000,
      1.5px -1.5px 0 #000,
      -1.5px 1.5px 0 #000,
      1.5px 1.5px 0 #000;
  }
  .sub-preview span.shadow {
    text-shadow: 2px 3px 4px rgba(0, 0, 0, 0.85);
  }
  .sub-preview span.box {
    text-shadow: none;
    background: rgba(0, 0, 0, 0.7);
    border-radius: 4px;
  }
  .swatch-row {
    display: flex;
    gap: 10px;
  }
  .swatch-row button {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: 2px solid transparent;
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.3);
  }
  .swatch-row button.on {
    border-color: var(--snow);
    outline: 2px solid var(--ink-2);
    outline-offset: -4px;
  }
  .seg {
    display: inline-flex;
    padding: 4px;
    gap: 4px;
    border-radius: 999px;
    background: var(--ink-3);
    justify-self: start;
  }
  .seg button {
    padding: 7px 16px;
    border-radius: 999px;
    color: var(--slate-2);
    font-weight: 650;
    font-size: 14px;
  }
  .seg button.on {
    background: var(--snow);
    color: var(--ink);
  }
  .maint {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-top: 16px;
    padding-top: 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }
  .maint div {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .maint small {
    color: var(--slate-2);
    font-size: 13px;
  }
  .modes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: 10px;
  }
  /* Four go two by two: three and one left over look like a mistake. */
  .modes:has(> :nth-child(4)) {
    grid-template-columns: repeat(auto-fit, minmax(max(210px, 40%), 1fr));
  }
  .mode {
    display: grid;
    align-content: center;
    gap: 2px;
    min-height: 52px;
    padding: 12px 16px;
    border: 2px solid transparent;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    text-align: left;
    transition:
      border-color var(--t-fast),
      background var(--t-fast);
  }
  .mode:hover {
    background: rgba(255, 255, 255, 0.07);
  }
  .mode.on {
    border-color: var(--snow);
  }
  .mode small {
    color: var(--slate-2);
    font-size: 13px;
    line-height: 1.35;
  }
  .top {
    margin-top: 20px;
  }
  .kidsnote {
    margin: 0 0 12px;
    color: #a0a0a0;
  }
  .lockinfo {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 14px 0 0;
    color: var(--slate-2);
  }
  .links-switch {
    margin-top: 18px;
  }
  .locks {
    margin: 0;
    color: var(--slate-2);
  }
  .link {
    padding: 0;
    color: var(--snow);
    font-size: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  section {
    padding: 24px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    margin-bottom: 16px;
    scroll-margin-top: 8px;
  }
  header {
    margin-bottom: 18px;
  }
  h2 {
    font-size: 20px;
  }
  h3 {
    margin: 24px 0 10px;
    font-family: var(--font-ui);
    font-size: 15px;
    font-weight: 600;
  }
  header + h3 {
    margin-top: 0;
  }
  header p,
  .scope {
    margin: 4px 0 0;
    max-width: 70ch;
    color: var(--slate-2);
    font-size: 14px;
  }
  /* What is everybody's on this device, after what is the person's. */
  .device {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--line);
  }
  .device .scope {
    margin: 4px 0 8px;
    color: var(--snow);
    font-weight: 600;
  }
  .more {
    margin-top: 24px;
    border-top: 1px solid var(--line);
  }
  .more summary {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 10px;
    padding: 18px 0 0;
    cursor: pointer;
    list-style: none;
  }
  .more summary::-webkit-details-marker {
    display: none;
  }
  .more summary b {
    font-weight: 600;
  }
  .more summary b::after {
    content: "";
    display: inline-block;
    width: 7px;
    height: 7px;
    margin: 0 4px 3px 10px;
    border: solid var(--slate-2);
    border-width: 0 2px 2px 0;
    transform: rotate(45deg);
    transition: transform var(--t-fast) var(--ease-out);
  }
  .more[open] summary b::after {
    margin-bottom: 0;
    transform: rotate(-135deg);
  }
  .more summary small {
    color: var(--slate-2);
    font-size: 13px;
  }
  .more .grid {
    margin-top: 16px;
  }
  .profiles {
    list-style: none;
    margin: 0 0 14px;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr));
    /* The next profile takes the place beside the one whose editor is open. */
    grid-auto-flow: dense;
    gap: 8px;
  }
  .profiles li:not(.editing) {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 12px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    scroll-margin-top: 8px;
  }
  .profiles li.current {
    box-shadow: inset 0 0 0 1px rgba(245, 245, 245, 0.25);
  }
  .profiles li.open {
    box-shadow: inset 0 0 0 2px var(--snow);
  }
  .editing {
    grid-column: 1 / -1;
  }
  section :global(.editor) {
    scroll-margin-top: 8px;
  }
  .p-name {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .p-actions {
    display: flex;
    gap: 14px;
  }
  .p-name b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .p-name span {
    font-size: 12.5px;
    color: var(--slate-2);
  }
  /* Over this page's own `.small`. */
  .btn.small {
    font-size: 13.5px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
  }
  .row.wrap {
    flex-wrap: wrap;
    margin: 0;
  }
  .select {
    width: min(320px, 100%);
  }
  .grid {
    display: grid;
    grid-template-columns: minmax(200px, 260px) 1fr;
    gap: 14px 20px;
    align-items: center;
  }
  .btn + .grid {
    margin-top: 18px;
  }
  .grid > label:not(.switch),
  .grid-label {
    font-weight: 600;
  }
  .grid .field {
    width: min(360px, 100%);
  }
  .range {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .range input {
    width: 220px;
  }
  .range span {
    font-variant-numeric: tabular-nums;
    color: var(--slate-2);
  }
  .switch {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    cursor: pointer;
  }
  .option {
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 24px;
    min-height: 56px;
    padding: 12px 0;
  }
  .grid > .option {
    /* Its own padding stands for the grid's gap. */
    margin: -7px 0;
  }
  .option + .option {
    border-top: 1px solid var(--line);
  }
  .option-text {
    display: grid;
    gap: 2px;
  }
  .option-text b {
    font-weight: 600;
  }
  .option-text small {
    max-width: 62ch;
    font-size: 13px;
    line-height: 1.45;
    color: var(--slate-2);
  }
  .rows .switch {
    flex-direction: row-reverse;
    justify-content: space-between;
  }
  .switch input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .track {
    position: relative;
    flex: 0 0 auto;
    width: 42px;
    height: 24px;
    border-radius: 999px;
    background: var(--ink-4);
    transition: background var(--t-fast);
  }
  .track::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--slate-2);
    transition:
      transform var(--t-med) var(--ease-out),
      background var(--t-fast);
  }
  .switch input:checked + .track {
    background: var(--snow);
  }
  .switch input:checked + .track::after {
    transform: translateX(18px);
    background: var(--ink);
  }
  .switch input:focus-visible + .track {
    outline: 2px solid var(--snow);
    outline-offset: 3px;
  }
  .hint {
    font-size: 13px;
    color: var(--slate-2);
  }
  /* Under its choice: the last column, which on a phone is the only one. */
  .under-hint {
    grid-column-end: -1;
    max-width: 52ch;
    margin-top: -8px;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 8px;
  }
  .rows li {
    padding: 12px 14px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .row-name {
    display: flex;
    flex-direction: column;
    font-weight: 600;
  }
  .row-name small {
    font-weight: 500;
    font-size: 12.5px;
    color: var(--slate-2);
  }
  .file {
    position: relative;
    cursor: pointer;
  }
  .file input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .file.disabled {
    opacity: 0.55;
    pointer-events: none;
  }
  dl {
    display: grid;
    grid-template-columns: 170px 1fr;
    gap: 8px 16px;
    margin: 0;
  }
  dt {
    font-weight: 650;
  }
  dd {
    margin: 0;
    color: var(--slate-2);
  }
  .about small {
    font-variant-numeric: tabular-nums;
  }
  .legal {
    margin: 16px 0 0;
    max-width: 80ch;
    color: var(--slate-2);
  }
  .legal + .legal {
    margin-top: 8px;
  }
  .foot {
    max-width: none;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 18px;
  }
  .foot a {
    padding: 4px 0;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .small {
    font-size: 12.5px;
  }
  /* A folder's path is one long word. */
  .said {
    overflow-wrap: anywhere;
  }
  @media (max-width: 760px) {
    .grid {
      grid-template-columns: minmax(0, 1fr);
    }
    /* The buttons go under the name when there isn't room for both. */
    .profiles li:not(.editing) {
      flex-wrap: wrap;
      gap: 8px 10px;
    }
    /* Narrow enough that "Use" and "Edit" stay beside a short name on a 375 px phone. */
    .p-name {
      flex-basis: 72px;
    }
    .p-actions {
      flex-wrap: wrap;
      gap: 8px;
      margin-left: auto;
    }
    .about {
      flex-wrap: wrap;
    }
    .row .btn:not(.small) {
      height: auto;
      min-height: 44px;
      padding-block: 8px;
      white-space: normal;
    }
  }
</style>
