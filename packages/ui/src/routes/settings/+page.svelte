<script lang="ts">
  import AccountManageNote from "$lib/components/AccountManageNote.svelte";
  import { switchLanguage } from "$lib/language";
  import { getVersion } from "@tauri-apps/api/app";
  import { AWAY_MS, api, inTauri } from "$lib/api";
  import { loadPlayerPrefs, playerPrefs, savePlayerPrefs } from "$lib/playerPrefs.svelte";
  import { AVATARS, INITIAL_AVATAR } from "$lib/avatars";
  import { loadHiddenRows, toggleHomeRow } from "$lib/homePrefs";
  import Avatar from "$lib/components/Avatar.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import SyncSection from "$lib/components/SyncSection.svelte";
  import { LOCALES, errorText, locale, setLocale, t, type Locale, tn } from "$lib/i18n/index.svelte";
  import { sourcePrefs, typeLabel } from "$lib/playback.svelte";
  import { MAX_PROFILES, PROFILE_COLORS, loadProfiles, session, switchProfile } from "$lib/session.svelte";
  import { page } from "$app/state";
  import { afterNavigate, goto } from "$app/navigation";
  import { isAndroid, isMobile } from "$lib/platform";
  import { applyNow, checkNow, refreshUpdates, updates } from "$lib/updater.svelte";
  import { saveUi, ui, type PosterSize, type UiPrefs } from "$lib/ui.svelte";
  import { canLocalize } from "$lib/localize.svelte";
  import { feedbackMailto, osLabel } from "$lib/feedback";
  import type { AddonsAccess, CatalogRef, PlayerPrefs, Profile, QualityPref, SourceMode, SubStyle, TorrentPolicy } from "$lib/types";
  import type { MessageKey } from "$lib/i18n/en";

  // mpv amplifies up to 130 %; Android's player stops at 100 %.
  const MAX_VOLUME = isAndroid ? 100 : 130;

  let version = $state("");
  // Only the version, the platform and the system's name: nothing about the person.
  const reportMail = $derived(
    feedbackMailto({
      version,
      platform: isAndroid ? "android" : inTauri ? "windows" : "web",
      os: osLabel(typeof navigator === "undefined" ? "" : navigator.userAgent),
    }),
  );
  const prefs = playerPrefs;
  let hidden = $state<string[]>([]);
  let catalogs = $state<CatalogRef[]>([]);
  let note = $state<string | null>(null);
  let backupBusy = $state(false);
  let access = $state<AddonsAccess | null>(null);
  let activeSection = $state("perfis");

  const SECTIONS: [string, MessageKey][] = [
    ["perfis", "settings.profiles"],
    ["conta", "settings.account"],
    ["fontes", "settings.sources"],
    ["reproducao", "settings.playback"],
    ["legendas", "settings.subtitles"],
    ["aparencia", "settings.appearance"],
    ["inicio", "settings.home"],
    ["idioma", "settings.language"],
    ["atualizacoes", "settings.updates"],
    ["dados", "settings.data"],
    // Keyboard shortcuts only mean something where there is a keyboard.
    ...(isAndroid ? [] : [["atalhos", "settings.shortcuts"] as [string, MessageKey]]),
    ["sobre", "settings.aboutTitle"],
  ];

  // Highlight the section being read in the side menu.
  $effect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        const top = entries.filter((e) => e.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
        if (top) activeSection = top.target.id;
      },
      { rootMargin: "-20% 0px -65% 0px" },
    );
    for (const [id] of SECTIONS) {
      const el = document.getElementById(id);
      if (el) io.observe(el);
    }
    return () => io.disconnect();
  });

  // Languages offered for audio and subtitles; English is always the fallback.
  const LANGS: [string, string][] = [
    ["pt-BR,pob,pt,por", "Português (Brasil)"],
    ["pt-PT,pt,por", "Português (Portugal)"],
    ["en,eng", "English"],
    ["es,spa,es-419", "Español"],
    ["fr,fre,fra", "Français"],
    ["de,ger,deu", "Deutsch"],
    ["it,ita", "Italiano"],
    ["ja,jpn", "日本語"],
    ["ko,kor", "한국어"],
    ["zh,chi,zho", "中文"],
  ];
  const withFallback = (codes: string) => (codes.includes("en,eng") ? codes : `${codes},en,eng`);
  // Older copies saved Brazilian Portuguese as "pt-BR,pt,por,pob": still the same choice.
  const normLang = (v: string) => v.replace("pt-BR,pt,por,pob", "pt-BR,pob,pt,por");
  const langValue = (v: string | undefined) => (v ? (LANGS.find(([codes]) => withFallback(codes) === normLang(v))?.[0] ?? v) : "");
  const isKnownLang = (v: string | undefined) => !v || LANGS.some(([codes]) => withFallback(codes) === normLang(v));

  async function setLang(field: "audioLangs" | "subLangs", e: Event) {
    const v = (e.currentTarget as HTMLSelectElement).value;
    prefs[field] = v ? withFallback(v) : "";
    await savePrefs();
  }

  async function setPref<K extends keyof PlayerPrefs>(k: K, v: PlayerPrefs[K]) {
    prefs[k] = v;
    await savePrefs();
  }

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
      flash(errorText(e));
    }
  }

  let clearArmed = $state(false);
  async function clearContinue() {
    if (!clearArmed) {
      clearArmed = true;
      setTimeout(() => (clearArmed = false), 4000);
      return;
    }
    clearArmed = false;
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
      flash(errorText(e));
      return;
    }
    flash(tn("settings.continueCleared", cleared));
  }

  // Profile editor: null = closed, 0 = new profile.
  let editing = $state<number | null>(null);
  let draftName = $state("");
  let draftColor = $state(PROFILE_COLORS[0]);
  let draftAvatar = $state<string>(INITIAL_AVATAR);
  let profileError = $state<string | null>(null);
  let armed = $state(false);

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
    // A tick later: SvelteKit's own focus reset after a link to #perfis puts back the address
    // it navigated to, on a timer queued just before this callback.
    setTimeout(() => goto(page.url.pathname + page.url.hash, { replaceState: true, keepFocus: true, noScroll: true }).catch(() => {}));
  });

  $effect(() => {
    getVersion()
      .then((v) => (version = v))
      .catch(() => {});
    loadPlayerPrefs().catch(() => {});
    loadHiddenRows()
      .then((h) => (hidden = h))
      .catch(() => {});
    api.board().then((b) => (catalogs = b)).catch(() => {});
    refreshUpdates();
    loadAccess();
  });

  // Who may change what: reloaded when the profile in use changes here.
  function loadAccess() {
    api.addonsAccess().then((a) => (access = a)).catch(() => {});
  }

  async function setSourceMode(mode: SourceMode) {
    prefs.sourceMode = mode;
    sourcePrefs.mode = mode;
    await savePrefs();
  }

  async function setQuality(e: Event) {
    prefs.quality = (e.currentTarget as HTMLSelectElement).value as QualityPref;
    await savePrefs();
  }

  async function clearSourceHistory() {
    try {
      await api.clearSourceStats();
      flash(t("settings.sourceHistoryCleared"));
    } catch (e) {
      flash(errorText(e));
    }
  }

  // What the core allows (tutio-core store/household.rs), so the page offers nothing it would
  // refuse. Until `access` loads, everything is offered and the backend still decides.
  function mayEdit(id: number) {
    return !access || access.isMain || id !== access.mainId;
  }
  function mayDelete(id: number) {
    if (!access) return true;
    if (id === access.mainId) return false;
    return !access.locked || access.isMain || id === session.active;
  }

  async function toggleAddonLock() {
    if (!access) return;
    try {
      await api.setSetting("account.addons_locked", access.locked ? "0" : "1");
      access = await api.addonsAccess();
    } catch (e) {
      flash(errorText(e));
    }
  }

  let noteTimer: ReturnType<typeof setTimeout> | undefined;
  function flash(text: string) {
    note = text;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => (note = null), 3000);
  }

  async function savePrefs() {
    if (await savePlayerPrefs()) flash(t("settings.playerSaved"));
  }

  const key = (c: CatalogRef) => `${c.transportUrl}|${c.type}|${c.id}`;
  // Saved on the saved copy, never on what this page drew: until that copy is read, the
  // switches show every row on, and saving that would drop every row hidden before (for every
  // profile on this device: the setting stays on the device and doesn't sync).
  async function toggleCatalog(c: CatalogRef, e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    try {
      const next = await toggleHomeRow(key(c));
      if (next) hidden = next;
      else flash(t("settings.homeNotSaved"));
    } catch (err) {
      flash(errorText(err));
    }
    // The switch flipped itself; when nothing was saved, `checked` doesn't change, so Svelte
    // wouldn't touch the box: set it to what the saved rows say.
    box.checked = !hidden.includes(key(c));
  }

  async function changeLanguage(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const code = select.value as Locale;
    const shown = await switchLanguage(code, locale(), setLocale, (l) => api.setSetting("language", l));
    if (!shown) flash(t("settings.languageFailed"));
    // The list changed itself: when the language didn't, `locale()` didn't either and Svelte
    // wouldn't put the list back.
    select.value = locale();
  }

  // Look-and-feel choices: a change that couldn't be saved goes back (lib/ui.svelte.ts) and is
  // told.
  async function saveLook(patch: Partial<UiPrefs>) {
    // Failed and "nothing saved" (the saved copy couldn't be read) read the same to the person.
    if (!(await saveUi(patch).catch(() => false))) flash(t("settings.notSaved"));
  }
  type Switch = { [K in keyof UiPrefs]: UiPrefs[K] extends boolean ? K : never }[keyof UiPrefs];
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
  const updateLine = $derived.by(() => {
    const s = upd;
    if (!s) return null;
    if (s.busy === "checking") return t("settings.checking");
    if (s.busy === "downloading") {
      return s.progress === null ? t("settings.updateDownloading") : `${t("settings.updateDownloading")} ${s.progress}%`;
    }
    if (s.ready) {
      const version = s.ready;
      if (s.blocked === "permission") return t("settings.updateNeedsPermission", { version });
      if (s.blocked === "restricted") return t("settings.updateRestricted", { version });
      if (s.blocked === "autoblocker") {
        return `${t("settings.updateNeedsPermission", { version })} ${t("settings.updateAutoBlocker")}`;
      }
      if (s.blocked === "confirm") return t("settings.updateNeedsConfirm", { version });
      if (s.blocked === "retry") {
        return t(isAndroid ? "settings.updateNeedsRetry" : "settings.updateNeedsRetryDesktop", { version });
      }
      if (s.blocked === "space") return t("settings.updateNoSpace", { version });
      if (s.blocked === "incompatible") return t("settings.updateIncompatible", { version });
      if (s.blocked === "device") return t("settings.updateNeedsDevice", { version });
      if (s.blocked === "unverified") return t("settings.updateUnverified", { version });
      if (s.error?.includes("update_install_failed")) return t("settings.updateInstallFailed", { version });
      return t(isAndroid ? "settings.updateReadyAndroid" : "settings.updateReadyDesktop", { version });
    }
    if (s.error?.includes("update_metered")) {
      return t(isAndroid ? "settings.updateWaitingWifi" : "settings.updateWaitingUnmetered");
    }
    if (s.error?.includes("update_watching")) return t("settings.updateWaitingPlayback");
    if (s.error?.includes("update_signature")) return t("settings.updateSignature");
    if (s.error?.includes("update_mismatch")) return t("settings.updateMismatch");
    if (s.error?.includes("update_device")) return t("settings.updateDevice");
    if (s.error?.includes("update_space")) return t(isAndroid ? "settings.updateNoRoom" : "settings.updateNoRoomDesktop");
    if (s.error?.includes("update_download") || s.error?.includes("update_corrupt")) {
      return t("settings.updateDownloadFailed");
    }
    if (s.error) return t("settings.updateFailed");
    if (s.upToDate) return t("settings.upToDate");
    return null;
  });

  async function checkUpdates() {
    await checkNow().catch(() => flash(t("settings.updateFailed")));
  }

  async function applyUpdate() {
    await applyNow().catch((e) =>
      flash(t(String(e).includes("update_busy") ? "settings.updateBusy" : "settings.updateApplyFailed")),
    );
  }

  /** A new profile starts on an avatar nobody at home is using yet. */
  function suggestAvatar(): string {
    const taken = new Set(session.profiles.map((p) => p.avatar));
    const free = AVATARS.filter((a) => !taken.has(a.id));
    const pool = free.length ? free : AVATARS;
    return pool[Math.floor(Math.random() * pool.length)].id;
  }

  function edit(p: Profile | null) {
    profileError = null;
    armed = false;
    editing = p ? p.id : 0;
    draftName = p?.name ?? "";
    draftColor = p?.color ?? PROFILE_COLORS[session.profiles.length % PROFILE_COLORS.length];
    draftAvatar = p?.avatar ?? suggestAvatar();
  }

  async function saveProfile() {
    profileError = null;
    try {
      if (editing === 0) await api.createProfile(draftName, draftColor, draftAvatar);
      else if (editing) await api.updateProfile(editing, draftName, draftColor, draftAvatar);
      editing = null;
      await loadProfiles();
    } catch (e) {
      profileError = errorText(e);
    }
  }

  async function removeProfile(p: Profile) {
    // First click arms, second click deletes: no blocking dialog.
    if (!armed) {
      armed = true;
      return;
    }
    try {
      await api.deleteProfile(p.id);
      editing = null;
      await loadProfiles();
    } catch (e) {
      profileError = errorText(e);
    }
  }

  async function exportBackup() {
    backupBusy = true;
    try {
      flash(t("settings.backupSaved", { path: await api.exportBackup() }));
    } catch (e) {
      flash(t("settings.backupFailed", { error: errorText(e) }));
    } finally {
      backupBusy = false;
    }
  }

  async function importBackup(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    backupBusy = true;
    try {
      const r = await api.importBackup(await file.text());
      await loadProfiles();
      flash(t("settings.backupRestored", { profiles: tn("count.profiles", r.profiles.length), addons: tn("count.addons", r.addonsAdded) }));
    } catch (err) {
      flash(errorText(err));
    } finally {
      backupBusy = false;
    }
  }

  const editingProfile = $derived(editing ? session.profiles.find((x) => x.id === editing) : undefined);
</script>

<div class="page settings">
  <h1 class="page-title">{t("settings.title")}</h1>

  <div class="layout">
  <nav class="side" aria-label={t("settings.title")}>
    {#each SECTIONS as [id, label] (id)}
      <a href={`#${id}`} class:active={activeSection === id} aria-current={activeSection === id ? "true" : undefined}>{t(label)}</a>
    {/each}
  </nav>

  <div class="sections">
  {#if isMobile}
    <!-- Phones have no top bar link to Add-ons: it starts here. -->
    <section id="complementos">
      <header>
        <h2>{t("nav.addons")}</h2>
        <p>{t("settings.addonsText")}</p>
      </header>
      <a class="btn" href="/addons"><Icon name="addons" size={18} />{t("detail.manageAddons")}</a>
    </section>
  {/if}
  <section id="perfis">
    <header>
      <h2>{t("settings.profiles")}</h2>
      <p>{t("settings.profilesText", { max: MAX_PROFILES })}</p>
    </header>
    <AccountManageNote />
    <ul class="profiles">
      {#each session.profiles as p (p.id)}
        <li class:current={p.id === session.active}>
          <Avatar name={p.name} color={p.color} avatar={p.avatar} size={46} />
          <div class="p-name">
            <b>{p.name}</b>
            {#if p.id === session.active}<span>{t("settings.inUse")}</span>{/if}
          </div>
          {#if p.id !== session.active}
            <button class="btn small" onclick={() => switchProfile(p.id).then((done) => done && loadAccess(), () => flash(t("profile.switchFailed")))}>{t("settings.useProfile")}</button>
          {/if}
          {#if mayEdit(p.id)}
            <button class="btn small" onclick={() => edit(p)}>{t("settings.edit")}</button>
          {/if}
        </li>
      {/each}
    </ul>

    {#if editing !== null}
      <div class="editor">
        <div class="preview">
          <Avatar name={draftName || "?"} color={draftColor} avatar={draftAvatar} size={96} />
        </div>
        <div class="fields">
          <label for="pname">{t("settings.name")}</label>
          <input id="pname" class="field" bind:value={draftName} maxlength="24" placeholder={t("settings.namePlaceholder")}
            onkeydown={(e) => e.key === "Enter" && draftName.trim() && saveProfile()} />

          <span class="lbl">{t("settings.avatar")}</span>
          <div class="avatars" role="radiogroup" aria-label={t("settings.avatar")}>
            {#each AVATARS as a, i (a.id)}
              {@const label = t("settings.avatarN", { n: i + 1 })}
              <button role="radio" aria-checked={draftAvatar === a.id} aria-label={label} title={label} class:on={draftAvatar === a.id} onclick={() => (draftAvatar = a.id)}>
                <Avatar name={draftName || "?"} color={draftColor} avatar={a.id} size={60} />
              </button>
            {/each}
            <button role="radio" aria-checked={draftAvatar === INITIAL_AVATAR} class:on={draftAvatar === INITIAL_AVATAR} onclick={() => (draftAvatar = INITIAL_AVATAR)} title={t("settings.initial")} aria-label={t("settings.initial")}>
              <Avatar name={draftName || "?"} color={draftColor} size={60} />
            </button>
          </div>

          {#if draftAvatar === INITIAL_AVATAR}
            <span class="lbl">{t("settings.color")}</span>
            <div class="swatches" role="radiogroup" aria-label={t("settings.color")}>
              {#each PROFILE_COLORS as c, i (c)}
                {@const label = t("settings.colorN", { n: i + 1 })}
                <button role="radio" aria-checked={draftColor === c} aria-label={label} title={label} class:on={draftColor === c} style:background={c} onclick={() => (draftColor = c)}></button>
              {/each}
            </div>
          {/if}

          {#if profileError}<p class="err">{profileError}</p>{/if}
          <div class="row">
            <button class="btn primary" onclick={saveProfile} disabled={!draftName.trim()}>
              {editing === 0 ? t("settings.createProfile") : t("common.save")}
            </button>
            <button class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
            {#if editingProfile && session.profiles.length > 1 && mayDelete(editingProfile.id)}
              <button class="btn danger" class:armed onclick={() => removeProfile(editingProfile)}>
                <Icon name="trash" size={16} />{armed ? t("settings.confirmDelete", { name: editingProfile.name }) : t("settings.deleteProfile")}
              </button>
            {/if}
          </div>
        </div>
      </div>
    {:else if session.profiles.length < MAX_PROFILES}
      <button class="btn" onclick={() => edit(null)}><Icon name="plus" size={18} />{t("settings.addProfile")}</button>
    {:else}
      <p class="muted small">{t("settings.profileLimit", { max: MAX_PROFILES })}</p>
    {/if}

    {#if access && (access.isMain || session.profiles.length > 1)}
      <div class="family">
        <h3>{t("settings.familyAddons")}</h3>
        <p class="muted small">{t("settings.familyAddonsText", { main: access.mainName })}</p>
        {#if access.isMain}
          <label class="switch">
            <input type="checkbox" checked={access.locked} onchange={toggleAddonLock} />
            <span class="track" aria-hidden="true"></span>
            <span class="row-name">{t("settings.addonLock")}<small>{t("settings.addonLockHint")}</small></span>
          </label>
        {:else if access.locked}
          <p class="small lockinfo"><Icon name="check" size={14} />{t("settings.addonLockedBy", { main: access.mainName })}</p>
        {/if}
      </div>
    {/if}
  </section>

  <div id="conta" class="anchor"><SyncSection mayDeleteAccount={!access || access.isMain} /></div>

  <section id="fontes">
    <header>
      <h2>{t("settings.sources")}</h2>
      <p>{t("settings.sourcesText")}</p>
    </header>
    <div class="modes" role="radiogroup" aria-label={t("settings.sources")}>
      <button role="radio" class="mode" aria-checked={(prefs.sourceMode ?? "auto") === "auto"} class:on={(prefs.sourceMode ?? "auto") === "auto"} onclick={() => setSourceMode("auto")}>
        <span class="mode-icon"><Icon name="bolt" size={18} fill /></span>
        <b>{t("settings.sourceAuto")}</b>
        <small>{t("settings.sourceAutoHint")}</small>
      </button>
      <button role="radio" class="mode" aria-checked={prefs.sourceMode === "manual"} class:on={prefs.sourceMode === "manual"} onclick={() => setSourceMode("manual")}>
        <span class="mode-icon"><Icon name="addons" size={18} /></span>
        <b>{t("settings.sourceManual")}</b>
        <small>{t("settings.sourceManualHint")}</small>
      </button>
    </div>
    <div class="grid top">
      <label for="quality">{t("settings.quality")}</label>
      <select id="quality" class="field select" value={prefs.quality ?? "fhd"} onchange={setQuality}>
        <option value="fhd">{t("settings.qualityFhd")}</option>
        <option value="best">{t("settings.qualityBest")}</option>
        <option value="hd">{t("settings.qualityHd")}</option>
      </select>
      <label for="torrents">{t("settings.torrents")}</label>
      <select id="torrents" class="field select" value={prefs.torrents ?? "allow"} onchange={(e) => setPref("torrents", e.currentTarget.value as TorrentPolicy)}>
        <option value="allow">{t("settings.torrentsAllow")}</option>
        <option value="avoid">{t("settings.torrentsAvoid")}</option>
        <option value="never">{t("settings.torrentsNever")}</option>
      </select>
      <label for="maxsize">{t("settings.maxSize")}</label>
      <select id="maxsize" class="field select" value={String(prefs.maxSizeGb ?? 0)} onchange={(e) => setPref("maxSizeGb", Number(e.currentTarget.value))}>
        <option value="0">{t("settings.noLimit")}</option>
        {#each [2, 4, 8, 15, 25, 40] as gb (gb)}<option value={String(gb)}>{t("settings.upToGb", { n: gb })}</option>{/each}
      </select>
      <label for="exclude">{t("settings.excludeWords")}</label>
      <input id="exclude" class="field" bind:value={prefs.excludeWords} onchange={savePrefs} placeholder={t("settings.excludeWordsPlaceholder")} />
      <span class="grid-label">{t("settings.hideCam")}</span>
      <label class="switch">
        <input type="checkbox" checked={prefs.hideCam ?? false} onchange={(e) => setPref("hideCam", e.currentTarget.checked)} aria-label={t("settings.hideCam")} />
        <span class="track" aria-hidden="true"></span>
        <span class="hint">{t("settings.hideCamHint")}</span>
      </label>
    </div>
    <div class="row top">
      <button class="btn small" onclick={clearSourceHistory}>{t("settings.clearSourceHistory")}</button>
      <span class="muted small">{t("settings.sourceHistoryHint")}</span>
    </div>
  </section>

  <section id="reproducao">
    <header>
      <h2>{t("settings.playback")}</h2>
      <p>{t("settings.playbackText")}</p>
    </header>
    <div class="grid">
      <label for="alang">{t("settings.audioLang")}</label>
      <select id="alang" class="field select" value={langValue(prefs.audioLangs)} onchange={(e) => setLang("audioLangs", e)}>
        <option value="">{t("settings.langApp")}</option>
        {#each LANGS as [codes, name] (codes)}<option value={codes}>{name}</option>{/each}
        {#if !isKnownLang(prefs.audioLangs)}<option value={prefs.audioLangs}>{prefs.audioLangs}</option>{/if}
      </select>

      <span class="grid-label">{t("settings.autoNext")}</span>
      <label class="switch">
        <input type="checkbox" checked={prefs.autoNext !== false} onchange={(e) => setPref("autoNext", e.currentTarget.checked)} aria-label={t("settings.autoNext")} />
        <span class="track" aria-hidden="true"></span>
        <span class="hint">{t("settings.autoNextHint")}</span>
      </label>

      <!-- Android always plays full screen, its player has no volume normaliser, chooses the
           decoder itself and can't go past 100 %: those options would do nothing there. -->
      {#if !isAndroid}
        <span class="grid-label">{t("settings.startFullscreen")}</span>
        <label class="switch">
          <input type="checkbox" checked={prefs.startFullscreen ?? false} onchange={(e) => setPref("startFullscreen", e.currentTarget.checked)} aria-label={t("settings.startFullscreen")} />
          <span class="track" aria-hidden="true"></span>
          <span class="hint">{t("settings.startFullscreenHint")}</span>
        </label>
      {/if}

      <label for="seekstep">{t("settings.seekStep")}</label>
      <select id="seekstep" class="field select" value={String(prefs.seekStep ?? 10)} onchange={(e) => setPref("seekStep", Number(e.currentTarget.value))}>
        {#each [5, 10, 15, 30] as n (n)}<option value={String(n)}>{t("settings.seconds", { n })}</option>{/each}
      </select>

      <label for="volume">{t("settings.startVolume")}</label>
      <div class="range">
        <input id="volume" type="range" min="10" max={MAX_VOLUME} step="5" bind:value={prefs.volume} onchange={savePrefs} />
        <span>{Math.min(prefs.volume ?? 100, MAX_VOLUME)}%</span>
      </div>

      {#if !isAndroid}
        <span class="grid-label">{t("settings.normalize")}</span>
        <label class="switch">
          <input type="checkbox" checked={prefs.normalize ?? false} onchange={(e) => setPref("normalize", e.currentTarget.checked)} aria-label={t("settings.normalize")} />
          <span class="track" aria-hidden="true"></span>
          <span class="hint">{t("settings.normalizeHint")}</span>
        </label>

        <span class="grid-label">{t("settings.hwdec")}</span>
        <label class="switch">
          <input type="checkbox" bind:checked={prefs.hwdec} onchange={savePrefs} aria-label={t("settings.hwdec")} />
          <span class="track" aria-hidden="true"></span>
          <span class="hint">{t("settings.hwdecHint")}</span>
        </label>
      {/if}
    </div>
  </section>

  <section id="legendas">
    <header>
      <h2>{t("settings.subtitles")}</h2>
      <p>{t("settings.subtitlesText")}</p>
    </header>
    <div class="sub-preview" aria-hidden="true">
      <span
        class:shadow={prefs.subStyle === "shadow"}
        class:box={prefs.subStyle === "box"}
        style:color={prefs.subColor ?? "#FFFFFF"}
        style:font-size={`${Math.round(22 * (prefs.subScale ?? 1))}px`}
        style:font-weight={prefs.subBold ? 750 : 550}
        style:bottom={`${(100 - (prefs.subPos ?? 100)) * 1.4 + 12}px`}
      >{t("settings.subSample")}</span>
    </div>
    <div class="grid">
      <span class="grid-label">{t("settings.subsOff")}</span>
      <label class="switch">
        <input type="checkbox" checked={prefs.subsOff ?? false} onchange={(e) => setPref("subsOff", e.currentTarget.checked)} aria-label={t("settings.subsOff")} />
        <span class="track" aria-hidden="true"></span>
        <span class="hint">{t("settings.subsOffHint")}</span>
      </label>

      <label for="slang">{t("settings.subLang")}</label>
      <select id="slang" class="field select" value={langValue(prefs.subLangs)} onchange={(e) => setLang("subLangs", e)} disabled={prefs.subsOff}>
        <option value="">{t("settings.langApp")}</option>
        {#each LANGS as [codes, name] (codes)}<option value={codes}>{name}</option>{/each}
        {#if !isKnownLang(prefs.subLangs)}<option value={prefs.subLangs}>{prefs.subLangs}</option>{/if}
      </select>

      <label for="sscale">{t("settings.subSize")}</label>
      <div class="range">
        <input id="sscale" type="range" min="0.6" max="2" step="0.1" bind:value={prefs.subScale} onchange={savePrefs} />
        <span>{Math.round((prefs.subScale ?? 1) * 100)}%</span>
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

      <label for="spos">{t("settings.subPos")}</label>
      <div class="range">
        <input id="spos" type="range" min="70" max="100" step="1" bind:value={prefs.subPos} onchange={savePrefs} />
        <span>{(prefs.subPos ?? 100) >= 100 ? t("settings.subPosBottom") : `${100 - (prefs.subPos ?? 100)}`}</span>
      </div>

      <span class="grid-label">{t("settings.subBold")}</span>
      <label class="switch">
        <input type="checkbox" checked={prefs.subBold ?? false} onchange={(e) => setPref("subBold", e.currentTarget.checked)} aria-label={t("settings.subBold")} />
        <span class="track" aria-hidden="true"></span>
      </label>
    </div>
  </section>

  <section id="aparencia">
    <header>
      <h2>{t("settings.appearance")}</h2>
      <p>{t("settings.appearanceText")}</p>
    </header>
    <div class="grid">
      <span class="grid-label">{t("settings.posterSize")}</span>
      <div class="seg" role="radiogroup" aria-label={t("settings.posterSize")}>
        {#each [["small", "settings.sizeSmall"], ["medium", "settings.sizeMedium"], ["large", "settings.sizeLarge"]] as [v, label] (v)}
          <button role="radio" aria-checked={ui.posterSize === v} class:on={ui.posterSize === v} onclick={() => saveLook({ posterSize: v as PosterSize })}>{t(label as MessageKey)}</button>
        {/each}
      </div>

      <span class="grid-label">{t("settings.heroAutoplay")}</span>
      <label class="switch">
        <input type="checkbox" checked={ui.heroAutoplay} onchange={(e) => saveSwitch("heroAutoplay", e)} aria-label={t("settings.heroAutoplay")} />
        <span class="track" aria-hidden="true"></span>
        <span class="hint">{t("settings.heroAutoplayHint")}</span>
      </label>

      <span class="grid-label">{t("settings.reduceMotion")}</span>
      <label class="switch">
        <input type="checkbox" checked={ui.reduceMotion} onchange={(e) => saveSwitch("reduceMotion", e)} aria-label={t("settings.reduceMotion")} />
        <span class="track" aria-hidden="true"></span>
        <span class="hint">{t("settings.reduceMotionHint")}</span>
      </label>
    </div>
  </section>

  <section id="inicio">
    <header>
      <h2>{t("settings.home")}</h2>
      <p>{t("settings.homeText")}</p>
    </header>
    <label class="switch spaced">
      <input type="checkbox" checked={ui.showContinue} onchange={(e) => saveSwitch("showContinue", e)} />
      <span class="track" aria-hidden="true"></span>
      <span class="row-name">{t("settings.showContinue")}<small>{t("settings.showContinueHint")}</small></span>
    </label>
    <label class="switch spaced">
      <input type="checkbox" checked={ui.showMyList} onchange={(e) => saveSwitch("showMyList", e)} />
      <span class="track" aria-hidden="true"></span>
      <span class="row-name">{t("settings.showMyList")}<small>{t("settings.showMyListHint")}</small></span>
    </label>
    <label class="switch spaced">
      <input type="checkbox" checked={ui.showTop10} onchange={(e) => saveSwitch("showTop10", e)} />
      <span class="track" aria-hidden="true"></span>
      <span class="row-name">{t("settings.showTop10")}<small>{t("settings.showTop10Hint")}</small></span>
    </label>
    <label class="switch spaced">
      <input type="checkbox" checked={ui.showReleases} onchange={(e) => saveSwitch("showReleases", e)} />
      <span class="track" aria-hidden="true"></span>
      <span class="row-name">{t("settings.showReleases")}<small>{t("settings.showReleasesHint")}</small></span>
    </label>
    <label class="switch spaced">
      <input type="checkbox" checked={ui.showGenres} onchange={(e) => saveSwitch("showGenres", e)} />
      <span class="track" aria-hidden="true"></span>
      <span class="row-name">{t("settings.showGenres")}<small>{t("settings.showGenresHint")}</small></span>
    </label>
    {#if catalogs.length}
      <ul class="rows">
        {#each catalogs as c, i (`${key(c)}:${i}`)}
          <li>
            <label class="switch">
              <input type="checkbox" checked={!hidden.includes(key(c))} onchange={(e) => toggleCatalog(c, e)} />
              <span class="track" aria-hidden="true"></span>
              <span class="row-name">{c.name}<small>{typeLabel(c.type)}, {c.addonName}</small></span>
            </label>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted">{t("settings.noCatalogs")}</p>
    {/if}
  </section>

  <section id="idioma">
    <header>
      <h2>{t("settings.language")}</h2>
      <p>{t("settings.languageText")}</p>
    </header>
    <select class="field select" value={locale()} onchange={changeLanguage} aria-label={t("settings.language")}>
      {#each LOCALES as l (l.code)}
        <option value={l.code}>{l.label}</option>
      {/each}
    </select>
    {#if canLocalize()}
      <label class="switch spaced">
        <input type="checkbox" checked={ui.localizedArt} onchange={(e) => saveSwitch("localizedArt", e)} />
        <span class="track" aria-hidden="true"></span>
        <span class="row-name">{t("settings.localizedArt")}<small>{t("settings.localizedArtHint")}</small></span>
      </label>
    {/if}
  </section>

  <section id="atualizacoes">
    <header>
      <h2>{t("settings.updates")}</h2>
      <p>{t(isAndroid ? "settings.updatesTextAndroid" : "settings.updatesText")}</p>
    </header>
    <div class="row top wrap">
      <!-- No button where a tap can't help (another key's copy, a phone that can't take it, a
           device policy): it would only fail again. -->
      {#if upd?.ready && !upd.busy && (upd.blocked || !isAndroid) && !["incompatible", "device", "restricted"].includes(upd.blocked ?? "")}
        {@const allow = upd.blocked === "permission" || upd.blocked === "autoblocker"}
        <button class="btn primary" onclick={applyUpdate} disabled={updates.applying}>
          {t(allow ? "settings.updateAllow" : isAndroid ? "settings.updateInstall" : "settings.updateRestart")}
        </button>
      {/if}
      {#if upd?.supported}
        <button class="btn" onclick={checkUpdates} disabled={!!upd.busy || updates.applying}>
          {upd.busy ? t("settings.checking") : t("settings.checkNow")}
        </button>
      {/if}
      {#if version}<span class="muted small ver">Tutio {version}</span>{/if}
    </div>
    {#if upd?.supported && updateLine}
      <p class="muted small update-line" role="status">{updateLine}</p>
    {/if}
  </section>

  <section id="dados">
    <header>
      <h2>{t("settings.data")}</h2>
      <p>{t("settings.dataText")}</p>
    </header>
    <div class="row wrap">
      <a class="btn primary" href="/import"><Icon name="plus" size={18} />{t("settings.importButton")}</a>
      <button class="btn" onclick={exportBackup} disabled={backupBusy}>{t("settings.exportBackup")}</button>
      <label class="btn file" class:disabled={backupBusy}>
        {t("settings.restoreBackup")}
        <input
          type="file"
          accept="application/json,.json"
          onclick={() => api.holdUpdates(AWAY_MS)}
          onchange={importBackup}
          disabled={backupBusy}
        />
      </label>
    </div>
    <div class="maint">
      <div>
        <b>{t("settings.clearCache")}</b>
        <small>{t("settings.clearCacheHint")}</small>
      </div>
      <button class="btn small" onclick={clearCache}>{t("common.clear")}</button>
    </div>
    <div class="maint">
      <div>
        <b>{t("settings.clearContinue")}</b>
        <small>{t("settings.clearContinueHint")}</small>
      </div>
      <button class="btn small danger" class:armed={clearArmed} onclick={clearContinue}>{clearArmed ? t("settings.confirmClear") : t("common.clear")}</button>
    </div>
  </section>

  {#if !isAndroid}
  <section id="atalhos">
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
      <dt>Shift + N</dt><dd>{t("shortcut.nextDo")}</dd>
      <dt>{t("shortcut.full")}</dt><dd>{t("shortcut.fullDo")}</dd>
      <dt>Esc</dt><dd>{t("shortcut.escDo")}</dd>
      <dt>/ · Ctrl + K</dt><dd>{t("shortcut.searchDo")}</dd>
    </dl>
  </section>
  {/if}

  <section class="about" id="sobre">
    <img src="/brand/mark-dark-bg.png" alt="" width="52" height="52" />
    <div>
      <h2>Tutio {version}</h2>
      <p>{t("settings.about")}</p>
      <p class="small">{t("settings.license")}</p>
      {#if canLocalize()}
        <!-- TMDB's terms ask apps using its API to say so, in these words. -->
        <p class="small tmdb">
          <a href="https://www.themoviedb.org" target="_blank" rel="noreferrer">TMDB</a> · {t("settings.tmdbNotice")}
        </p>
      {/if}
      <div class="row wrap links">
        <a class="btn small" href="https://github.com/marquezinii/tutio" target="_blank" rel="noreferrer">{t("settings.sourceCode")}</a>
        <a class="btn small" href={reportMail} target="_blank" rel="noreferrer">{t("settings.reportByEmail")}</a>
        <a class="btn small" href="https://github.com/marquezinii/tutio/issues/new/choose" target="_blank" rel="noreferrer">{t("settings.reportBug")}</a>
        <a class="btn small" href="https://github.com/marquezinii/tutio/releases" target="_blank" rel="noreferrer">{t("settings.whatsNew")}</a>
        <a class="btn small" href="/settings/licenses">{t("settings.notices")}</a>
      </div>
    </div>
  </section>
  </div>
  </div>
</div>

{#if note}<div class="toast" role="status">{note}</div>{/if}

<style>
  .settings {
    max-width: 1160px;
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
    gap: 2px;
  }
  .side a {
    padding: 9px 14px;
    border-radius: var(--radius-m);
    color: var(--slate-2);
    font-weight: 600;
    font-size: 14.5px;
    transition:
      background var(--t-fast),
      color var(--t-fast);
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
    scroll-margin-top: calc(var(--topbar-h) + 16px);
  }
  @media (max-width: 900px) {
    .layout {
      grid-template-columns: 1fr;
    }
    .side {
      display: none;
    }
  }
  .sub-preview {
    position: relative;
    height: 150px;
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
    white-space: nowrap;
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
  .spaced {
    margin-bottom: 16px;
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
  .links {
    margin-top: 12px;
  }
  .modes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px;
  }
  .mode {
    display: grid;
    grid-template-columns: auto 1fr;
    grid-template-rows: auto auto;
    column-gap: 12px;
    row-gap: 2px;
    align-items: center;
    text-align: left;
    padding: 16px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    border: 2px solid transparent;
    transition: border-color 0.15s ease, background 0.15s ease;
  }
  .mode:hover {
    background: rgba(255, 255, 255, 0.07);
  }
  .mode.on {
    border-color: var(--snow);
  }
  .mode-icon {
    grid-row: span 2;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.1);
  }
  .mode.on .mode-icon {
    background: var(--snow);
    color: var(--ink);
  }
  .mode small {
    color: var(--slate-2);
    font-size: 13px;
    line-height: 1.35;
  }
  .top {
    margin-top: 16px;
  }
  .family {
    margin-top: 22px;
    padding-top: 18px;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
  }
  .family h3 {
    font-size: 16px;
    margin: 0 0 4px;
  }
  .family .switch {
    margin-top: 12px;
  }
  .lockinfo {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--slate);
  }
  section {
    padding: 24px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    margin-bottom: 16px;
    scroll-margin-top: calc(var(--topbar-h) + 16px);
  }
  header {
    margin-bottom: 18px;
  }
  h2 {
    font-size: 20px;
  }
  header p {
    margin: 4px 0 0;
    color: var(--slate);
    font-size: 14px;
  }
  .profiles {
    list-style: none;
    margin: 0 0 14px;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
    gap: 8px;
  }
  .profiles li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 12px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .profiles li.current {
    box-shadow: inset 0 0 0 1px rgba(245, 245, 245, 0.25);
  }
  .p-name {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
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
  .btn.small {
    height: 34px;
    padding: 0 14px;
    font-size: 13.5px;
  }
  .btn.danger.armed,
  .btn.danger:hover {
    background: rgba(240, 122, 122, 0.2);
    color: var(--danger);
  }
  .editor {
    display: flex;
    gap: 24px;
    padding: 20px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .preview {
    flex: 0 0 auto;
  }
  .fields {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 8px;
    align-content: start;
  }
  .fields label,
  .lbl {
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .lbl {
    margin-top: 6px;
  }
  .fields .field {
    width: min(360px, 100%);
    background: var(--ink-2);
  }
  .avatars {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .avatars button {
    padding: 4px;
    border-radius: 23px;
    transition:
      transform var(--t-fast) var(--ease-out),
      box-shadow var(--t-fast);
  }
  .avatars button:hover {
    transform: translateY(-2px) scale(1.04);
  }
  .avatars button:active {
    transform: scale(0.94);
  }
  .avatars button.on {
    box-shadow: 0 0 0 2.5px var(--snow);
  }
  .swatches {
    display: flex;
    gap: 8px;
  }
  .swatches button {
    width: 30px;
    height: 30px;
    border-radius: 30%;
    transition: transform var(--t-fast) var(--ease-out);
  }
  .swatches button.on {
    box-shadow:
      0 0 0 2px var(--ink-3),
      0 0 0 4px var(--snow);
  }
  .swatches button:active {
    transform: scale(0.9);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
  }
  .row.top {
    margin-top: 18px;
  }
  .row.wrap {
    flex-wrap: wrap;
    margin: 0;
  }
  .ver {
    margin-left: 6px;
  }
  .update-line {
    margin: 10px 0 0;
    font-variant-numeric: tabular-nums;
  }
  .select {
    width: min(320px, 100%);
    appearance: none;
    padding-right: 40px;
    background:
      url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='8' viewBox='0 0 12 8'%3E%3Cpath d='M1 1l5 5 5-5' fill='none' stroke='%23aab0bd' stroke-width='1.8' stroke-linecap='round'/%3E%3C/svg%3E")
        no-repeat right 16px center,
      var(--ink-3);
    cursor: pointer;
  }
  .select option {
    background: var(--ink-2);
  }
  .grid {
    display: grid;
    grid-template-columns: minmax(200px, 260px) 1fr;
    gap: 14px 20px;
    align-items: center;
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
    accent-color: var(--snow);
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
    color: var(--slate);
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
    color: var(--slate);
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
  .about {
    display: flex;
    gap: 18px;
    align-items: flex-start;
  }
  .about p {
    margin: 6px 0 0;
    color: var(--slate-2);
  }
  .small {
    font-size: 12.5px;
  }
  .err {
    color: var(--danger);
    margin: 0;
  }
  @media (max-width: 760px) {
    .editor {
      flex-direction: column;
    }
    .grid {
      grid-template-columns: 1fr;
    }
  }
</style>
