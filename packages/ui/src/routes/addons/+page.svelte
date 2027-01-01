<script lang="ts">
  import { tick } from "svelte";
  import { afterNavigate } from "$app/navigation";
  import { errorTextOr, t } from "#lib/i18n/index.svelte.ts";
  import { needsApp, setupPage } from "#lib/addonSetup.ts";
  import { api, inWeb, listen } from "#lib/api.ts";
  import { addonLink } from "#lib/addonLink.svelte.ts";
  import { CINEMETA } from "#lib/catalogs.ts";
  import AddonHealth from "#lib/components/AddonHealth.svelte";
  import Icon from "#lib/components/Icon.svelte";
  import { typeLabel } from "#lib/playback.svelte.ts";
  import type { Addon, AddonHealth as Health, AddonsAccess } from "#lib/types.ts";
  import type { MessageKey } from "#lib/i18n/en.ts";

  let addons = $state<Addon[]>([]);
  let url = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let access = $state<AddonsAccess | null>(null);
  // Removing needs a second click: the URL often holds a personal key that is hard to find again.
  let armed = $state<string | null>(null);
  const editable = $derived(access?.editable ?? true);

  // Sent here by a title that found nothing to play: the way back to it.
  let fromTitle = $state(false);
  afterNavigate(({ from }) => (fromTitle = /^\/(detail\/|player)/.test(from?.url.pathname ?? "")));

  // Set once the list has answered: an empty list before that is "not here yet", not "none".
  let loaded = $state(false);
  // New orders on their way to the database: until they are there, the list on screen is right.
  let ordering = 0;
  // How each source add-on has been doing here (R-ADD-12), by its address; the page does without.
  let health = $state.raw<Record<string, Health>>({});
  const loadHealth = () =>
    api
      .sourcesHealth()
      .then((all) => (health = Object.fromEntries(all.map((h) => [h.addonUrl, h]))))
      .catch(() => {});
  const load = () => {
    loadHealth();
    return api
      .addons()
      .then((a) => {
        if (!ordering) addons = a;
        loaded = true;
      })
      .catch((e) => (error = String(e)));
  };
  // The add-on whose health is open: its buttons stay by its name.
  let opened = $state<Record<string, boolean>>({});
  const loadAccess = () => api.addonsAccess().then((a) => (access = a)).catch(() => {});
  $effect(() => {
    load();
    loadAccess();
    // Add-ons installed on another device, and the lock switched on the account's page.
    const offSync = listen("sync-changed", () => {
      load();
      loadAccess();
    });
    // The ones Tutio installs by itself (R-ADD-1), and what one gained since (R-ADD-10).
    const offAddons = listen("addons-changed", load);
    return () => {
      offSync.then((f) => f());
      offAddons.then((f) => f());
    };
  });

  async function attempt(work: () => Promise<unknown>) {
    error = null;
    try {
      await work();
    } catch (e) {
      error = String(e);
    }
    await load();
  }

  // An "Install" button on the web filled the address in (R-ADD-2). Any page can: who asks is
  // said while it is still that address, and only the person's own press installs it.
  let linked = $state<string | null>(null);
  $effect(() => {
    if (!addonLink.asked) return;
    url = linked = addonLink.asked;
    error = null;
    addonLink.asked = null;
  });
  const askedFrom = $derived(linked && url === linked ? new URL(linked).host : null);

  let tried = $state("");
  // The add-on just refused isn't set up yet: the page where that is done (R-ADD-11).
  const toSetUp = $derived(error?.includes("addon_needs_setup") ? setupPage(tried) : null);
  const unreachable = $derived(inWeb && !!error?.includes("request_failed") && needsApp(tried, location.protocol));
  let installed = $state<Addon | null>(null);
  async function add(address: string) {
    tried = address;
    installed = null;
    installed = await api.installAddon(address);
  }

  async function install(e: SubmitEvent) {
    e.preventDefault();
    if (!url.trim()) return;
    busy = true;
    error = null;
    const installing = url;
    try {
      await add(installing);
      // Another link may have come meanwhile.
      if (url === installing) url = "";
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  function remove(a: Addon) {
    if (armed !== a.transportUrl) {
      armed = a.transportUrl;
      return;
    }
    armed = null;
    if (installed?.transportUrl === a.transportUrl) installed = null;
    attempt(() => api.removeAddon(a.transportUrl));
  }

  // Free add-ons with no pirated content: catalogs, subtitles, public-domain films.
  const RECOMMENDED: { url: string; name: string; text: MessageKey }[] = [
    { url: CINEMETA, name: "Cinemeta", text: "addons.recCinemeta" },
    { url: "https://7a82163c306e-stremio-netflix-catalog-addon.baby-beamup.club/manifest.json", name: "Streaming Catalogs", text: "addons.recStreaming" },
    { url: "https://opensubtitles-v3.strem.io/manifest.json", name: "OpenSubtitles", text: "addons.recSubtitles" },
    { url: "https://caching.stremio.net/publicdomainmovies.now.sh/manifest.json", name: "Public Domain Movies", text: "addons.recPublicDomain" },
  ];
  const suggestions = $derived(RECOMMENDED.filter((r) => !addons.some((a) => a.transportUrl === r.url)));
  let adding = $state<string | null>(null);
  async function addRecommended(r: (typeof RECOMMENDED)[number]) {
    adding = r.url;
    await attempt(() => add(r.url));
    adding = null;
  }

  const toggle = (a: Addon) => attempt(() => api.setAddonEnabled(a.transportUrl, !a.enabled));

  function configure(url: string) {
    api.openLink(url).catch((e) => (error = String(e)));
  }

  // Where the add-on just moved is now, read out.
  let place = $state("");
  async function move(button: HTMLButtonElement, i: number, dir: -1 | 1) {
    const j = i + dir;
    if (j < 0 || j >= addons.length) return;
    const next = [...addons];
    [next[i], next[j]] = [next[j], next[i]];
    addons = next; // instant feedback, then persist and take what is there
    ordering++;
    api
      .reorderAddons(next.map((a) => a.transportUrl))
      .catch((e) => (error = String(e)))
      .finally(() => {
        if (--ordering === 0) load();
      });
    place = t("addons.place", { name: next[j].manifest.name, place: j + 1, total: next.length });
    // The row that moves takes the focus out of its button, and so does the end of the list.
    const focused = document.activeElement === button;
    await tick();
    if (focused) (button.disabled ? button.parentElement?.querySelector<HTMLElement>("button:enabled") : button)?.focus();
  }
</script>

<svelte:head><title>{t("addons.title")} | Tutio</title></svelte:head>

<div class="page addons">
  {#if fromTitle}
    <button class="icon-btn back" onclick={() => history.back()} aria-label={t("common.back")}><Icon name="back" size={22} /></button>
  {/if}
  <h1 class="page-title">{t("addons.title")}</h1>
  <p class="muted lead">
    {t("addons.lead")} <a class="inline" href="/import">{t("addons.importLink")}</a>
  </p>

  {#if !editable && access}
    <p class="locked"><Icon name="check" size={16} />{t("addons.lockedBy", { main: access.mainName })}</p>
  {:else}
  {#if askedFrom}<p class="asked" role="status">{t("addons.fromLink", { host: askedFrom })}</p>{/if}
  <form onsubmit={install}>
    <label for="addon-url">{t("addons.urlLabel")}</label>
    <small id="addon-url-hint" class="muted">{t("addons.urlHint")}</small>
    <div class="line">
      <input
        id="addon-url"
        class="field"
        type="text"
        inputmode="url"
        autocomplete="off"
        autocapitalize="none"
        spellcheck="false"
        placeholder="https://example.com/manifest.json"
        aria-describedby="addon-url-hint"
        bind:value={url}
        disabled={busy}
      />
      <button class="btn primary" disabled={busy || !url.trim()}>
        <Icon name="plus" size={18} />{busy ? t("addons.installing") : t("addons.install")}
      </button>
    </div>
  </form>
  {/if}
  <div role="status">
    {#if installed && !error}<p class="done"><Icon name="check" size={16} />{t("addons.installed", { name: installed.manifest.name })}</p>{/if}
  </div>
  {#if error}
    <p class="err" role="alert">{unreachable ? t("addons.needsApp") : errorTextOr(error, "err.unexpected")}</p>
    {#if unreachable}
      <a class="btn small" href="https://tutio.online/" target="_blank" rel="noopener noreferrer">{t("web.getApp")}</a>
    {/if}
    {#if toSetUp}
      {@const page = toSetUp}
      <button class="btn small" onclick={() => configure(page)} title={t("addons.configureHint")}>
        <Icon name="settings" size={16} />{t("addons.configure")}
      </button>
    {/if}
  {/if}

  {#if loaded && addons.length === 0}
    <p class="muted empty">
      {#if editable || !access}
        {t("addons.empty")} <a class="inline" href="/import">{t("addons.importLink")}</a>
      {:else}
        {t("addons.emptyLocked", { main: access.mainName })}
      {/if}
    </p>
  {/if}

  {#if addons.length}
    <h2 class="yours">{t("addons.yours")}</h2>
    {#if editable && addons.length > 1}<p class="muted order-hint">{t("addons.orderHint")}</p>{/if}
  {/if}
  <p class="said" role="status">{place}</p>
  <ul>
    {#each addons as a, i (a.transportUrl)}
      <li class:off={!a.enabled} class:wraps={armed === a.transportUrl} class:tall={opened[a.transportUrl]}>
        {#if editable}
        <div class="order">
          <button class="icon-btn mini" onclick={(e) => move(e.currentTarget, i, -1)} disabled={i === 0} aria-label={t("addons.moveUp", { name: a.manifest.name })}>
            <Icon name="left" size={16} />
          </button>
          <button class="icon-btn mini" onclick={(e) => move(e.currentTarget, i, 1)} disabled={i === addons.length - 1} aria-label={t("addons.moveDown", { name: a.manifest.name })}>
            <Icon name="right" size={16} />
          </button>
        </div>
        {/if}
        <div class="logo">
          {#if a.manifest.logo}
            <img src={a.manifest.logo} alt="" loading="lazy" />
          {:else}
            <Icon name="addons" />
          {/if}
        </div>
        <div class="info">
          <div class="name">{a.manifest.name} <span class="muted">v{a.manifest.version}</span></div>
          {#if a.manifest.description}<div class="muted desc">{a.manifest.description}</div>{/if}
          <div class="tags">
            {#each a.manifest.types as ty, i (`${ty}:${i}`)}<span>{typeLabel(ty)}</span>{/each}
            {#if a.manifest.behaviorHints.p2p}<span>p2p</span>{/if}
          </div>
          {#if health[a.transportUrl]}<AddonHealth health={health[a.transportUrl]} bind:open={() => opened[a.transportUrl] ?? false, (v) => (opened[a.transportUrl] = v)} />{/if}
        </div>
        {#if editable}
        {@const setup = a.manifest.behaviorHints.configurable ? setupPage(a.transportUrl) : null}
        {#if setup}
          <button class="btn small" onclick={() => configure(setup)} title={t("addons.configureHint")}>
            <Icon name="settings" size={16} /><span>{t("addons.configure")}</span>
          </button>
        {/if}
        <label class="switch" title={a.enabled ? t("addons.enabled") : t("addons.disabled")}>
          <input type="checkbox" checked={a.enabled} onchange={() => toggle(a)} aria-label={t("addons.enable", { name: a.manifest.name })} />
          <span class="track" aria-hidden="true"></span>
        </label>
        <button
          class="icon-btn"
          class:armed={armed === a.transportUrl}
          onclick={() => remove(a)}
          onblur={() => armed === a.transportUrl && (armed = null)}
          aria-label={armed === a.transportUrl ? t("addons.confirmRemove", { name: a.manifest.name }) : t("addons.removeNamed", { name: a.manifest.name })}
          title={armed === a.transportUrl ? t("addons.confirmRemove", { name: a.manifest.name }) : t("common.remove")}
        >
          <Icon name="trash" size={18} />
        </button>
        {#if armed === a.transportUrl}<p class="confirm">{t("addons.confirmRemove", { name: a.manifest.name })}</p>{/if}
        {/if}
      </li>
    {/each}
  </ul>

  {#if editable && suggestions.length}
    <section class="rec">
      <h2>{t("addons.recommended")}</h2>
      <p class="muted">{t("addons.recommendedText")}</p>
      <div class="rec-grid">
        {#each suggestions as r (r.url)}
          <div class="rec-card">
            <b>{r.name}</b>
            <span class="muted">{t(r.text)}</span>
            <button class="btn small" onclick={() => addRecommended(r)} disabled={adding !== null}>
              <Icon name="plus" size={16} />{adding === r.url ? t("addons.installing") : t("addons.install")}
            </button>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .empty {
    margin: 18px 0 0;
    max-width: 60ch;
  }
  .rec {
    margin-top: 36px;
  }
  .rec h2 {
    font-size: 20px;
  }
  .rec > p {
    margin: 4px 0 16px;
    font-size: 14px;
  }
  .rec-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 12px;
  }
  .rec-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 16px;
    border-radius: var(--radius-m);
    background: var(--ink-2);
  }
  .rec-card span {
    flex: 1;
    font-size: 13.5px;
    line-height: 1.4;
  }
  .rec-card .btn {
    align-self: flex-start;
    margin-top: 6px;
  }
  .addons {
    max-width: 900px;
  }
  .locked {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--ink-2);
    color: var(--slate);
    margin: 0 0 20px;
  }
  .icon-btn.armed {
    background: rgba(240, 122, 122, 0.2);
    color: var(--danger);
  }
  .asked {
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--ink-2);
    margin: 0 0 20px;
    overflow-wrap: anywhere;
  }
  .lead {
    margin: -12px 0 24px;
    font-size: 15px;
    /* About 78 characters a line. */
    max-width: 540px;
  }
  form {
    display: grid;
    gap: 8px;
  }
  form label {
    font-size: 13.5px;
    font-weight: 650;
    color: var(--slate-2);
  }
  form small {
    margin-top: -6px;
    font-size: 13.5px;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .yours {
    margin-top: 36px;
    font-size: 20px;
  }
  .order-hint {
    margin: 4px 0 0;
    font-size: 14px;
  }
  form .field {
    flex: 1 1 260px;
    min-width: 0;
  }
  form .btn {
    height: 46px;
  }
  .err {
    color: var(--danger);
  }
  .back {
    margin: 0 0 12px -8px;
  }
  .done {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 0;
    color: var(--ok);
    overflow-wrap: anywhere;
  }
  /* Read out, not drawn: the list shows it. */
  .said {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 14px 0 0;
    display: grid;
    gap: 10px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 16px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
  }
  li.tall {
    align-items: flex-start;
  }
  /* The words for the second tap, on a line of their own: the bin stays under the finger. */
  li.wraps {
    flex-wrap: wrap;
  }
  .confirm {
    flex-basis: 100%;
    margin: 0;
    text-align: right;
    font-size: 13.5px;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  /* Phones: what the add-on is on one line, what you can do with it on the next. */
  :global(html.mobile) li {
    flex-wrap: wrap;
    gap: 12px 8px;
    padding: 14px;
  }
  :global(html.mobile) .logo {
    order: -2;
    width: 44px;
    height: 44px;
  }
  :global(html.mobile) .info {
    order: -1;
    flex-basis: calc(100% - 60px);
    margin-left: 4px;
  }
  :global(html.mobile) .order {
    flex-direction: row;
    margin-right: auto;
  }
  :global(html.mobile) .mini {
    width: 44px;
    height: 40px;
  }
  .logo {
    width: 52px;
    height: 52px;
    flex: 0 0 auto;
    border-radius: 12px;
    background: var(--ink-4);
    display: grid;
    place-items: center;
    overflow: hidden;
  }
  .logo img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .info {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-weight: 650;
  }
  .desc {
    font-size: 13px;
    margin-top: 2px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
  }
  .inline {
    color: var(--snow);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  li.off .logo,
  li.off .info {
    opacity: 0.45;
  }
  .order {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .mini {
    width: 26px;
    height: 22px;
    border-radius: 6px;
  }
  .mini :global(svg) {
    transform: rotate(90deg);
  }
  .mini:disabled {
    opacity: 0.25;
    cursor: default;
  }
  /* As tall as the bin beside it, so the two stay level in a card with its health open. */
  .switch {
    display: flex;
    align-items: center;
    min-height: 40px;
    cursor: pointer;
  }
  .switch input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .track {
    position: relative;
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
  .tags span {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--ink-4);
    color: var(--slate-2);
  }
</style>
