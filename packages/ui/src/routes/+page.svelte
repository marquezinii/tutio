<script lang="ts" module>
  import { lastView } from "#lib/lastView.ts";

  const openView = lastView<{
    catalogs: CatalogRef[] | null;
    offered: number;
    discovered: DiscoverCatalog[];
    resume: Progress[];
    saved: LibraryItem[];
    featured: MetaPreview[] | null;
    importHint: boolean;
    noSources: boolean;
    sourcesHintDismissed: boolean;
    kidsBlocked: KidsStatus["blocked"];
    places: Map<string, number>;
  }>();
  // Report the launch time once, the first time Home has settled its hero (or that it has none).
  let reported = false;
  /** How often an emptied kids home looks whether TMDB may be asked again (it reads a clock). */
  const KIDS_CHECK_MS = 15_000;
  const TOAST_MS = 3000;
  /** With something to undo, there is that to decide too (as in For you). */
  const UNDO_MS = 8000;
</script>

<script lang="ts">
  import { beforeNavigate } from "$app/navigation";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { api, listen } from "#lib/api.ts";
  import { cacheClear } from "#lib/cache.ts";
  import { rowKey } from "#lib/catalogs.ts";
  import { pickFeatured } from "#lib/featured.ts";
  import { buildRows } from "#lib/homeRows.ts";
  import CatalogRow from "#lib/components/CatalogRow.svelte";
  import Hero from "#lib/components/Hero.svelte";
  import Icon from "#lib/components/Icon.svelte";
  import ResumeCard from "#lib/components/ResumeCard.svelte";
  import { refreshNewEpisodes } from "#lib/newEpisodes.svelte.ts";
  import { refreshSeen, seenFilter, seenNow } from "#lib/seenTitles.svelte.ts";
  import PosterCard from "#lib/components/PosterCard.svelte";
  import Shelf from "#lib/components/Shelf.svelte";
  import TonightRow from "#lib/components/TonightRow.svelte";
  import { layout } from "#lib/layout.svelte.ts";
  import { localized } from "#lib/localize.svelte.ts";
  import { nuvioHere } from "#lib/platform.ts";
  import { dismissHint as dismissInstall, hint as installHint, install, pwa } from "#lib/pwa.svelte.ts";
  import { nothingPlays } from "#lib/sources.ts";
  import type { CatalogRef, DiscoverCatalog, KidsStatus, LibraryItem, MetaPreview, Progress } from "#lib/types.ts";
  import { today } from "#lib/today.svelte.ts";
  import { ui } from "#lib/ui.svelte.ts";
  import { activeProfile, isKids } from "#lib/session.svelte.ts";

  const { back, keep } = openView();
  /** The highlights as they were left, without what was seen since (R-LIB-12). */
  function leftToSee(list: MetaPreview[] | null) {
    const hidden = seenNow();
    if (!list?.length || !hidden) return list;
    const left = list.filter((m) => !hidden(m.id));
    return left.length ? left : null;
  }
  let catalogs = $state.raw<CatalogRef[] | null>(back?.catalogs ?? null);
  // Rows the add-ons offer before the person hid some: none at all means "install one".
  let offered = $state(back?.offered ?? 0);
  let discovered = $state.raw<DiscoverCatalog[]>(back?.discovered ?? []);
  const day = $derived(today());
  const year = $derived(day.slice(0, 4));
  // Rebuilt when settings (genres, releases) or the language change.
  const rows = $derived(buildRows(catalogs ?? [], discovered, ui, year));
  let resume = $state.raw<Progress[]>(back?.resume ?? []);
  // Continue watching opens the rows when there is something to continue, else Tonight does. Said
  // once, by what is known when the rows are first drawn: what turns up later (a sync, another
  // device) takes the place below, and the two never swap under a finger.
  let continueFirst = $state(back?.catalogs ? back.resume.length > 0 : null);
  // The library as a row of posters, newest first.
  let saved = $state.raw<LibraryItem[]>(back?.saved ?? []);
  const savedMetas = $derived(
    saved.map((i): MetaPreview => ({ id: i.metaId, type: i.metaType, name: i.name, poster: i.poster, genres: [] })),
  );
  // The hero's titles. `null`: still looking (placeholder); `[]`: none of the rows has wide
  // artwork (or they failed), so there's no hero and the rows start at the top.
  let featured = $state.raw<MetaPreview[] | null>(leftToSee(back?.featured ?? null));
  let importHint = $state(back?.importHint ?? false);
  // None of the add-ons gives videos (a first launch brings only catalogs and subtitles): the
  // rows fill with posters, but Watch would find nothing. Said up front, with the way out.
  let noSources = $state(back?.noSources ?? false);
  let sourcesHintDismissed = $state(back?.sourcesHintDismissed ?? false);
  let pageY = $state(0);
  // A kids profile that can be shown nothing (no TMDB, the switch off, TMDB resting): said why.
  let kidsBlocked = $state<KidsStatus["blocked"]>(back?.kidsBlocked ?? null);
  const whyNothing = async () => (isKids() ? (await api.kidsStatus().catch(() => null))?.blocked ?? null : null);
  // Not over a hint of what is still to be set up, nor where nothing may show.
  const asksTonight = $derived(ui.showTonight && !!catalogs?.length && !kidsBlocked && !noSources);
  // Moves on when rows that came back empty are to be asked again.
  let rowsAsked = $state(0);
  // How far each row was scrolled. Not "Continue watching": what was just watched is its first card.
  const places = back?.places ?? new Map<string, number>();
  beforeNavigate(() =>
    keep({ catalogs, offered, discovered, resume, saved, featured, importHint, noSources, sourcesHintDismissed, kidsBlocked, places }),
  );
  const kids = $derived(isKids());

  const newestFirst = (l: LibraryItem[]) => [...l].sort((a, b) => b.addedAt - a.addedAt).slice(0, 30);
  function refreshSaved() {
    api.library().then((l) => (saved = newestFirst(l))).catch(() => {});
  }

  // Loads overlap (first launch installs add-ons, sync lands): only the newest one shows.
  let loadSeq = 0;
  // The add-on list itself couldn't be read: an error to retry, not "install an add-on".
  let boardFailed = $state(false);
  async function load() {
    const mine = ++loadSeq;
    const [all, cw, home, discover, lib, installed] = await Promise.all([
      api.board().catch(() => null),
      api.continueWatching().catch(() => [] as Progress[]),
      api.homePrefs().catch(() => ({ hidden: [] as string[] })),
      api.discoverCatalogs().catch(() => [] as DiscoverCatalog[]),
      api.library().catch(() => [] as LibraryItem[]),
      // Unknown (the list failed) is not "nothing plays": no hint then.
      api.addons().catch(() => null),
    ]);
    if (mine !== loadSeq) return;
    // A reason already up stays until the hero has been asked: only then is it known to be over.
    const blocked = (await whyNothing()) ?? kidsBlocked;
    if (mine !== loadSeq) return;
    kidsBlocked = blocked;
    noSources = installed !== null && nothingPlays(installed);
    boardFailed = all === null;
    if (all === null) return;
    const hidden = new Set(home.hidden ?? []);
    const board = all.filter((c) => !hidden.has(rowKey(c)));
    catalogs = board;
    offered = all.length;
    discovered = discover;
    resume = cw;
    continueFirst ??= cw.length > 0;
    saved = newestFirst(lib);
    // The hero shows the top of the first catalog that has wide artwork. A refresh keeps the
    // current one up until the new answer is in, so a sync doesn't flash the placeholder.
    const unseen = async (c: CatalogRef) => {
      const list = api.catalog(c);
      const [all, hidden] = await Promise.all([list, seenFilter(list)]);
      return hidden ? all.filter((m) => !hidden(m.id)) : all;
    };
    const picked = await pickFeatured(board, unseen, () => mine !== loadSeq);
    if (picked === undefined) return;
    featured = picked;
    // After the rows: the marks may ask add-ons for title pages older than 12 hours.
    // Those pages then say which series were seen whole.
    refreshNewEpisodes().then(() => refreshSeen(), () => {});
    if (!reported) {
      reported = true;
      requestAnimationFrame(() => api.appReady("home"));
    }
    // Asked again: TMDB may have gone to rest with this very load.
    const now = await whyNothing();
    if (mine !== loadSeq) return;
    if (kidsBlocked && !now) rowsAsked++;
    kidsBlocked = now;
  }

  // TMDB rests for a while, then may be asked again: so are the hero and the rows. The pages'
  // empty lists from meanwhile are no good either.
  $effect(() => {
    if (kidsBlocked !== "resting") return;
    let timer = setTimeout(check, KIDS_CHECK_MS);
    let over = false;
    async function check() {
      const still = await api.kidsStatus().then((s) => s.blocked === "resting", () => true);
      if (!still && !over) {
        cacheClear();
        await load();
      }
      if (!over) timer = setTimeout(check, KIDS_CHECK_MS);
    }
    return () => {
      over = true;
      clearTimeout(timer);
    };
  });

  // First run with Nuvio installed: offer to bring the data over, once.
  async function checkImportHint() {
    const [dismissed, sources, cw, sourcesDismissed] = await Promise.all([
      api.setting("import_hint_dismissed"),
      api.importOrigins(),
      api.continueWatching(),
      api.setting("sources_hint_dismissed").catch(() => null),
    ]);
    sourcesHintDismissed = !!sourcesDismissed;
    importHint = !dismissed && !!sources.nuvio?.length && cw.length === 0;
  }

  function dismissHint() {
    importHint = false;
    // Not told on purpose: the hint is gone for now, and if the choice didn't save it simply
    // shows again next time, where it can be dismissed again.
    api.setSetting("import_hint_dismissed", "1").catch(() => {});
  }

  function dismissSourcesHint() {
    sourcesHintDismissed = true;
    // As with the import hint: if this doesn't save, the hint simply shows again next time.
    api.setSetting("sources_hint_dismissed", "1").catch(() => {});
  }

  // A short message over the page: a one-tap action that didn't work, or that can be undone.
  let toast = $state<{ text: string; undo?: () => void } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(text: string, undo?: () => void) {
    toast = { text, undo };
    holdToast(false);
  }
  /** Under the pointer or with the focus in it, it waits: "Undo" must not run away. */
  function holdToast(hold: boolean) {
    clearTimeout(toastTimer);
    if (!hold) toastTimer = setTimeout(() => (toast = null), toast?.undo ? UNDO_MS : TOAST_MS);
  }
  $effect(() => () => clearTimeout(toastTimer));

  async function removeResume(p: Progress) {
    const who = activeProfile()?.uid ?? null;
    try {
      await api.removeProgress(p.metaId);
    } catch {
      notify(t("home.removeFailed"));
      return;
    }
    const title = localized({ type: p.metaType, id: p.metaId })?.name ?? p.name;
    notify(t("home.removed", { title }), () => putBack(p, who));
    await load();
  }
  /** The card again, where it was in its film or episode, for whoever took it away. */
  async function putBack(p: Progress, who: string | null) {
    toast = null;
    try {
      await api.saveProgress(p, null, who);
    } catch {
      notify(t("forYou.saveFailed"), () => putBack(p, who));
      return;
    }
    await load();
  }

  $effect(() => {
    // Left open overnight: another day has other new episodes.
    void day;
    checkImportHint().catch(() => {});
    load();
    // The default addon is installed in the background on first launch.
    const off = listen("addons-changed", load);
    // Another device changed progress, library or add-ons: refresh the rows.
    const offSync = listen("sync-changed", load);
    return () => {
      off.then((f) => f());
      offSync.then((f) => f());
    };
  });
</script>

<svelte:head><title>Tutio</title></svelte:head>

<svelte:window bind:scrollY={pageY} />

{#if boardFailed && catalogs === null}
  <div class="welcome">
    <h1>{t("home.loadFailed")}</h1>
    <button class="btn primary" onclick={() => ((boardFailed = false), load())}>{t("common.retry")}</button>
  </div>
{:else if catalogs !== null && offered === 0}
  <div class="welcome">
    <img src="/brand/mark-dark-bg.png" alt="" width="80" height="80" />
    <h1>{t("home.welcome")}</h1>
    <p class="muted">{t("home.welcomeText")}</p>
    {#if !kids}
      <div class="welcome-actions">
        <a class="btn primary" href="/addons">{t("home.installAddon")}</a>
        <a class="btn" href="/import">{t(nuvioHere ? "home.importOther" : "onboarding.importStremio")}</a>
      </div>
    {/if}
  </div>
{:else}
  {#if layout.mobile}
    <!-- Phone: quick ways into the catalog right under the top bar, as the streaming apps do. -->
    <nav class="chips" class:solid={pageY > 24} aria-label={t("home.browse")}>
      <a class="chip" href="/discover?type=movie">{t("type.movie")}</a>
      <a class="chip" href="/discover?type=series">{t("type.series")}</a>
      <a class="chip" href="/discover">{t("home.categories")}<Icon name="right" size={14} /></a>
    </nav>
  {/if}
  {#if featured === null || featured.length}
    <Hero items={featured ?? []} onlibrary={refreshSaved} onerror={notify} />
  {/if}

  <div class="rows" class:bare={featured?.length === 0}>
    {#if catalogs !== null && catalogs.length === 0}
      <p class="muted all-hidden">{t("home.allHidden")} <a href="/settings#inicio">{t("home.showRows")}</a></p>
    {/if}
    {#if kidsBlocked}
      <aside class="hint why" role="status">
        <div>
          <b>{t("kids.blockedTitle")}</b>
          <span>{t(`kids.blocked.${kidsBlocked}`)}</span>
        </div>
      </aside>
    {:else if kids}
      <!-- A kids profile isn't the one to set the app up: no import or add-on hints. -->
    {:else if noSources && !sourcesHintDismissed}
      <!-- Import first: whoever sets Tutio up usually has add-ons in another app already. -->
      <aside class="hint" aria-labelledby="no-sources-title">
        <div>
          <b id="no-sources-title">{t("home.noSources")}</b>
          <span>{t("home.noSourcesText")}</span>
        </div>
        <div class="hint-actions">
          <a class="btn primary" href="/import">{t("home.import")}</a>
          <a class="btn" href="/addons">{t("nav.addons")}</a>
        </div>
        <button class="icon-btn" onclick={dismissSourcesHint} aria-label={t("common.dismiss")}><Icon name="close" size={18} /></button>
      </aside>
    {:else if importHint}
      <aside class="hint">
        <div>
          <b>{t("home.nuvioFound")}</b>
          <span>{t("home.nuvioFoundText")}</span>
        </div>
        <a class="btn primary" href="/import">{t("home.import")}</a>
        <button class="icon-btn" onclick={dismissHint} aria-label={t("common.dismiss")}><Icon name="close" size={18} /></button>
      </aside>
    {:else if pwa.offer && resume.length && !installHint.dismissed}
      <!-- In a browser, to who already watches here: Tutio as an app of its own. Once. -->
      <aside class="hint" class:why={pwa.offer !== "ask"} aria-labelledby="install-title">
        <div>
          <b id="install-title">{t("install.title")}</b>
          <span>{t(`install.${pwa.offer}`)}</span>
        </div>
        {#if pwa.offer === "ask"}
          <button class="btn primary" onclick={install}>{t("install.button")}</button>
        {/if}
        <button class="icon-btn" onclick={dismissInstall} aria-label={t("common.dismiss")}><Icon name="close" size={18} /></button>
      </aside>
    {/if}
    {#if asksTonight && !continueFirst}
      <TonightRow />
    {/if}
    {#if resume.length && ui.showContinue}
      <Shelf title={t("home.continue")} tall>
        {#each resume as p (p.videoId)}
          <ResumeCard item={p} onremove={() => removeResume(p)} />
        {/each}
      </Shelf>
    {/if}
    {#if asksTonight && continueFirst}
      <TonightRow />
    {/if}

    {#if savedMetas.length && ui.showMyList}
      <Shelf title={t("home.myList")} more="/library" place="library" {places}>
        {#each savedMetas as meta (meta.id)}
          <PosterCard {meta} />
        {/each}
      </Shelf>
    {/if}

    {#each rows as row, i (`${row.key}:${i}:${rowsAsked}`)}
      <CatalogRow catalog={row.catalog} genre={row.genre} title={row.title} note={row.note} more={row.more} ranked={row.ranked} from={row.from} hideSeen={!row.ranked} {places} />
    {/each}
  </div>
{/if}
{#if toast}
  <div
    class="toast"
    class:acts={toast.undo}
    role="group"
    onpointerenter={() => holdToast(true)}
    onpointerleave={() => holdToast(false)}
    onfocusin={() => holdToast(true)}
    onfocusout={() => holdToast(false)}
  >
    <span role="status">{toast.text}</span>
    {#if toast.undo}<button onclick={toast.undo}>{t("forYou.undo")}</button>{/if}
  </div>
{/if}

<style>
  .all-hidden {
    padding: 0 var(--gutter);
  }
  .all-hidden a {
    color: var(--snow);
    text-decoration: underline;
  }
  /* Rows tuck up under the hero's fade, like a billboard. */
  .rows {
    position: relative;
    margin-top: -56px;
    padding-bottom: 48px;
  }
  :global(html.mobile) .rows {
    margin-top: 22px;
    padding-bottom: 24px;
  }
  /* No hero: the rows start below the top bar, like a page without one. */
  .rows.bare,
  :global(html.mobile) .rows.bare {
    margin-top: 0;
    padding-top: calc(var(--topbar-h) + 28px);
  }
  /* Phone: and below the category chips under it. */
  :global(html.mobile) .rows.bare {
    padding-top: calc(var(--topbar-h) + 64px);
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 16px;
    margin: 0 var(--gutter) 34px;
    padding: 16px 16px 16px 22px;
    border-radius: var(--radius-l);
    background: rgba(28, 33, 48, 0.82);
    backdrop-filter: blur(16px);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .hint div {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .hint .hint-actions {
    flex: none;
    flex-direction: row;
    gap: 8px;
  }
  .hint span {
    color: var(--slate-2);
    font-size: 13.5px;
  }
  /* Phone: one compact line, so the rows stay in view. The kids notice (`why`) keeps its text:
     there are no rows, and the reason is all it has to say. */
  :global(html.mobile) .hint {
    gap: 8px;
    margin-bottom: 26px;
    padding: 10px 6px 10px 14px;
    border-radius: var(--radius-m);
  }
  :global(html.mobile) .hint.why {
    padding: 14px 16px;
  }
  :global(html.mobile) .hint:not(.why) span {
    display: none;
  }
  :global(html.mobile) .hint b {
    font-size: 13.5px;
    line-height: 1.3;
  }
  :global(html.mobile) .hint .btn {
    height: 34px;
    padding: 0 14px;
    font-size: 13.5px;
  }
  .chips {
    position: fixed;
    top: var(--topbar-h);
    left: 0;
    right: 0;
    z-index: 45;
    display: flex;
    gap: 8px;
    padding: 4px calc(var(--gutter) + var(--safe-right)) 10px calc(var(--gutter) + var(--safe-left));
    transition: transform var(--t-med) var(--ease-out), opacity var(--t-med);
  }
  /* Hidden together with the top bar while scrolling down. */
  :global(html.bar-hidden) .chips {
    transform: translateY(calc(-1 * var(--topbar-h) - 48px));
    opacity: 0;
  }
  /* Scrolled: the same material as the top bar, so the two read as one header. */
  .chips::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    background: rgba(13, 16, 25, 0.78);
    backdrop-filter: blur(22px) saturate(170%);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
  }
  .chips.solid::before {
    opacity: 1;
  }
  .chips.solid .chip {
    background: transparent;
    backdrop-filter: none;
  }
  /* Held sideways there is no height for a line of their own: they are in the top bar. */
  @media (orientation: landscape) and (max-height: 480px) {
    :global(html.mobile) .rows.bare {
      padding-top: calc(var(--topbar-h) + 16px);
    }
    :global(html.mobile) .chips {
      top: 0;
      left: calc(120px + var(--safe-left));
      right: calc(64px + var(--safe-right));
      z-index: 51;
      align-items: center;
      height: var(--topbar-h);
      padding: var(--safe-top) 0 0;
    }
    .chips::before {
      display: none;
    }
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 32px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid rgba(245, 245, 245, 0.4);
    background: rgba(13, 16, 25, 0.35);
    backdrop-filter: blur(12px);
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
    transition:
      background var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .chip:active {
    transform: scale(0.95);
    background: rgba(245, 245, 245, 0.16);
  }
  .welcome {
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 0 var(--gutter);
    text-align: center;
  }
  .welcome h1 {
    font-size: 40px;
    margin-top: 10px;
  }
  .welcome p {
    margin: 0 0 10px;
    font-size: 16px;
  }
  .welcome-actions {
    display: flex;
    gap: 10px;
  }
</style>
