<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import { api } from "$lib/api";
  import { AVATARS } from "$lib/avatars";
  import Avatar from "$lib/components/Avatar.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import SyncSection from "$lib/components/SyncSection.svelte";
  import { LOCALES, errorText, locale, setLocale, t, type Locale } from "$lib/i18n/index.svelte";
  import { sourcePrefs, typeLabel } from "$lib/playback.svelte";
  import { PROFILE_COLORS, loadProfiles, session } from "$lib/session.svelte";
  import { autoUpdateEnabled, checkNow, setAutoUpdate } from "$lib/updater.svelte";
  import type { AddonsAccess, CatalogRef, PlayerPrefs, Profile, QualityPref, SourceMode } from "$lib/types";

  const MAX_PROFILES = 8;

  let version = $state("");
  let prefs = $state<PlayerPrefs>({});
  let hidden = $state<string[]>([]);
  let catalogs = $state<CatalogRef[]>([]);
  let note = $state<string | null>(null);
  let backupBusy = $state(false);
  let autoUpdate = $state(true);
  let checking = $state(false);
  let access = $state<AddonsAccess | null>(null);

  // Profile editor: null = closed, 0 = new profile.
  let editing = $state<number | null>(null);
  let draftName = $state("");
  let draftColor = $state(PROFILE_COLORS[0]);
  let draftAvatar = $state<string | null>(null);
  let profileError = $state<string | null>(null);
  let armed = $state(false);

  $effect(() => {
    getVersion()
      .then((v) => (version = v))
      .catch(() => {});
    api.playerPrefs().then((p) => (prefs = { hwdec: true, subScale: 1, ...p })).catch(() => {});
    api.homePrefs().then((h) => (hidden = h.hidden ?? [])).catch(() => {});
    api.board().then((b) => (catalogs = b)).catch(() => {});
    autoUpdateEnabled().then((v) => (autoUpdate = v)).catch(() => {});
    api.addonsAccess().then((a) => (access = a)).catch(() => {});
  });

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
    await api.clearSourceStats().catch(() => {});
    flash(t("settings.sourceHistoryCleared"));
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
    await api.savePlayerPrefs(prefs);
    flash(t("settings.playerSaved"));
  }

  const key = (c: CatalogRef) => `${c.transportUrl}|${c.type}|${c.id}`;
  async function toggleCatalog(c: CatalogRef) {
    const k = key(c);
    hidden = hidden.includes(k) ? hidden.filter((h) => h !== k) : [...hidden, k];
    await api.saveHomePrefs({ hidden });
  }

  async function changeLanguage(e: Event) {
    const code = (e.currentTarget as HTMLSelectElement).value as Locale;
    await api.setSetting("language", code);
    await setLocale(code);
  }

  async function toggleAutoUpdate() {
    autoUpdate = !autoUpdate;
    await setAutoUpdate(autoUpdate);
  }

  async function checkUpdates() {
    checking = true;
    try {
      if (!(await checkNow())) flash(t("settings.upToDate"));
    } catch {
      flash(t("settings.updateFailed"));
    } finally {
      checking = false;
    }
  }

  function edit(p: Profile | null) {
    profileError = null;
    armed = false;
    editing = p ? p.id : 0;
    draftName = p?.name ?? "";
    draftColor = p?.color ?? PROFILE_COLORS[session.profiles.length % PROFILE_COLORS.length];
    draftAvatar = p ? (p.avatar ?? null) : AVATARS[session.profiles.length % AVATARS.length].id;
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
      flash(t("settings.backupRestored", { profiles: r.profiles.length, addons: r.addonsAdded }));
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

  <section id="perfis">
    <header>
      <h2>{t("settings.profiles")}</h2>
      <p>{t("settings.profilesText", { max: MAX_PROFILES })}</p>
    </header>
    <ul class="profiles">
      {#each session.profiles as p (p.id)}
        <li class:current={p.id === session.active}>
          <Avatar name={p.name} color={p.color} avatar={p.avatar} size={46} />
          <div class="p-name">
            <b>{p.name}</b>
            {#if p.id === session.active}<span>{t("settings.inUse")}</span>{/if}
          </div>
          <button class="btn small" onclick={() => edit(p)}>{t("settings.edit")}</button>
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
          <input id="pname" class="field" bind:value={draftName} maxlength="24" placeholder={t("settings.namePlaceholder")} />

          <span class="lbl">{t("settings.avatar")}</span>
          <div class="avatars" role="radiogroup" aria-label={t("settings.avatar")}>
            {#each AVATARS as a (a.id)}
              <button role="radio" aria-checked={draftAvatar === a.id} aria-label={a.id} class:on={draftAvatar === a.id} onclick={() => (draftAvatar = a.id)}>
                <Avatar name={draftName || "?"} color={draftColor} avatar={a.id} size={52} />
              </button>
            {/each}
            <button role="radio" aria-checked={draftAvatar === null} class:on={draftAvatar === null} onclick={() => (draftAvatar = null)} title={t("settings.initial")} aria-label={t("settings.initial")}>
              <Avatar name={draftName || "?"} color={draftColor} size={52} />
            </button>
          </div>

          {#if draftAvatar === null}
            <span class="lbl">{t("settings.color")}</span>
            <div class="swatches" role="radiogroup" aria-label={t("settings.color")}>
              {#each PROFILE_COLORS as c (c)}
                <button role="radio" aria-checked={draftColor === c} aria-label={c} class:on={draftColor === c} style:background={c} onclick={() => (draftColor = c)}></button>
              {/each}
            </div>
          {/if}

          {#if profileError}<p class="err">{profileError}</p>{/if}
          <div class="row">
            <button class="btn primary" onclick={saveProfile} disabled={!draftName.trim()}>
              {editing === 0 ? t("settings.createProfile") : t("common.save")}
            </button>
            <button class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
            {#if editingProfile && session.profiles.length > 1}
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

    {#if access && session.profiles.length > 1}
      <div class="family">
        <h3>{t("settings.familyAddons")}</h3>
        <p class="muted small">{t("settings.familyAddonsText", { owner: access.ownerName })}</p>
        {#if access.isOwner}
          <label class="switch">
            <input type="checkbox" checked={access.locked} onchange={toggleAddonLock} />
            <span class="track" aria-hidden="true"></span>
            <span class="row-name">{t("settings.addonLock")}<small>{t("settings.addonLockHint")}</small></span>
          </label>
        {:else if access.locked}
          <p class="small lockinfo"><Icon name="check" size={14} />{t("settings.addonLockedBy", { owner: access.ownerName })}</p>
        {/if}
      </div>
    {/if}
  </section>

  <SyncSection />

  <section>
    <header>
      <h2>{t("settings.language")}</h2>
      <p>{t("settings.languageText")}</p>
    </header>
    <select class="field select" value={locale()} onchange={changeLanguage} aria-label={t("settings.language")}>
      {#each LOCALES as l (l.code)}
        <option value={l.code}>{l.label}</option>
      {/each}
    </select>
  </section>

  <section>
    <header>
      <h2>{t("settings.updates")}</h2>
    </header>
    <label class="switch">
      <input type="checkbox" checked={autoUpdate} onchange={toggleAutoUpdate} />
      <span class="track" aria-hidden="true"></span>
      <span class="row-name">{t("settings.autoUpdate")}<small>{t("settings.autoUpdateHint")}</small></span>
    </label>
    <div class="row top">
      <button class="btn" onclick={checkUpdates} disabled={checking}>
        {checking ? t("settings.checking") : t("settings.checkNow")}
      </button>
      {#if version}<span class="muted small ver">Tutio {version}</span>{/if}
    </div>
  </section>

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
    </div>
    <div class="row top">
      <button class="btn small" onclick={clearSourceHistory}>{t("settings.clearSourceHistory")}</button>
      <span class="muted small">{t("settings.sourceHistoryHint")}</span>
    </div>
  </section>

  <section>
    <header>
      <h2>{t("settings.playback")}</h2>
      <p>{t("settings.playbackText")}</p>
    </header>
    <div class="grid">
      <label for="alang">{t("settings.audioLangs")}</label>
      <input id="alang" class="field" bind:value={prefs.audioLangs} onchange={savePrefs} placeholder="pt-BR,pt,por,en" />
      <label for="slang">{t("settings.subLangs")}</label>
      <input id="slang" class="field" bind:value={prefs.subLangs} onchange={savePrefs} placeholder="pt-BR,pt,por,en" />
      <label for="sscale">{t("settings.subSize")}</label>
      <div class="range">
        <input id="sscale" type="range" min="0.6" max="2" step="0.1" bind:value={prefs.subScale} onchange={savePrefs} />
        <span>{Math.round((prefs.subScale ?? 1) * 100)}%</span>
      </div>
      <span class="grid-label">{t("settings.hwdec")}</span>
      <label class="switch">
        <input type="checkbox" bind:checked={prefs.hwdec} onchange={savePrefs} aria-label={t("settings.hwdec")} />
        <span class="track" aria-hidden="true"></span>
        <span class="hint">{t("settings.hwdecHint")}</span>
      </label>
    </div>
  </section>

  <section>
    <header>
      <h2>{t("settings.home")}</h2>
      <p>{t("settings.homeText")}</p>
    </header>
    {#if catalogs.length}
      <ul class="rows">
        {#each catalogs as c (key(c))}
          <li>
            <label class="switch">
              <input type="checkbox" checked={!hidden.includes(key(c))} onchange={() => toggleCatalog(c)} />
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

  <section>
    <header>
      <h2>{t("settings.data")}</h2>
      <p>{t("settings.dataText")}</p>
    </header>
    <div class="row wrap">
      <a class="btn primary" href="/import"><Icon name="plus" size={18} />{t("settings.importButton")}</a>
      <button class="btn" onclick={exportBackup} disabled={backupBusy}>{t("settings.exportBackup")}</button>
      <label class="btn file" class:disabled={backupBusy}>
        {t("settings.restoreBackup")}
        <input type="file" accept="application/json,.json" onchange={importBackup} disabled={backupBusy} />
      </label>
    </div>
  </section>

  <section>
    <header><h2>{t("settings.shortcuts")}</h2></header>
    <dl>
      <dt>{t("shortcut.space")}</dt><dd>{t("shortcut.spaceDo")}</dd>
      <dt>← / →</dt><dd>{t("shortcut.arrowsDo")}</dd>
      <dt>↑ / ↓</dt><dd>{t("shortcut.volumeDo")}</dd>
      <dt>M</dt><dd>{t("shortcut.muteDo")}</dd>
      <dt>{t("shortcut.full")}</dt><dd>{t("shortcut.fullDo")}</dd>
      <dt>Esc</dt><dd>{t("shortcut.escDo")}</dd>
    </dl>
  </section>

  <section class="about">
    <img src="/brand/mark-dark-bg.png" alt="" width="52" height="52" />
    <div>
      <h2>Tutio {version}</h2>
      <p>{t("settings.about")}</p>
      <p class="small">{t("settings.license")}</p>
    </div>
  </section>
</div>

{#if note}<div class="toast" role="status">{note}</div>{/if}

<style>
  .settings {
    max-width: 900px;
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
    gap: 8px;
  }
  .avatars button {
    padding: 3px;
    border-radius: 18px;
    transition:
      transform var(--t-fast) var(--ease-out),
      box-shadow var(--t-fast);
  }
  .avatars button:hover {
    transform: translateY(-2px);
  }
  .avatars button:active {
    transform: scale(0.94);
  }
  .avatars button.on {
    box-shadow: 0 0 0 2px var(--snow);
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
  .toast {
    position: fixed;
    left: 50%;
    bottom: 28px;
    z-index: 60;
    max-width: min(640px, 90vw);
    padding: 12px 20px;
    border-radius: 999px;
    background: rgba(245, 245, 245, 0.95);
    color: var(--ink);
    font-weight: 600;
    transform: translateX(-50%);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.4);
    animation: toast 220ms var(--ease-out) both;
  }
  @keyframes toast {
    from {
      opacity: 0;
      transform: translate(-50%, 10px);
    }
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
