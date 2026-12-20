<script lang="ts" module>
  // Report the launch time once, the first time Home has settled its hero (or that it has none).
  let reported = false;
</script>

<script lang="ts">
  import { locale, t } from "$lib/i18n/index.svelte";
  import { genreLabel } from "$lib/genres";
  import { typeLabel } from "$lib/playback.svelte";
  import { api, listen } from "$lib/api";
  import { pickFeatured } from "$lib/featured";
  import CatalogRow from "$lib/components/CatalogRow.svelte";
  import Hero from "$lib/components/Hero.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ResumeCard from "$lib/components/ResumeCard.svelte";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import Shelf from "$lib/components/Shelf.svelte";
  import { isMobile } from "$lib/platform";
  import { nothingPlays } from "$lib/sources";
  import type { CatalogRef, DiscoverCatalog, LibraryItem, MetaPreview, Progress } from "$lib/types";
  import { ui } from "$lib/ui.svelte";

  let catalogs = $state<CatalogRef[] | null>(null);
  // Rows the add-ons offer before the person hid some: none at all means "install one".
  let offered = $state(0);
  let discovered = $state<DiscoverCatalog[]>([]);
  // Rebuilt when settings (genres, releases) or the language change.
  const rows = $derived(buildRows(catalogs ?? [], discovered));
  const year = String(new Date().getFullYear());

  type Row = {
    key: string;
    catalog: CatalogRef;
    genre?: string;
    title?: string;
    note?: string;
    more?: string;
    ranked?: boolean;
    from?: number;
  };

  /** The Explore page opened on this catalog (and genre or year), for a row's "See all". */
  function exploreLink(c: CatalogRef, genre?: string): string {
    const q = new URLSearchParams({ type: c.type, catalog: `${c.transportUrl}|${c.id}` });
    if (genre) q.set("genre", genre);
    return `/discover?${q}`;
  }
  const CINEMETA = "https://v3-cinemeta.strem.io/manifest.json";
  const MOVIE_GENRES = ["Action", "Comedy", "Horror", "Animation", "Sci-Fi", "Thriller", "Romance", "Documentary", "Family"];
  const SERIES_GENRES = ["Crime", "Comedy", "Animation", "Documentary", "Reality-TV"];

  /**
   * Cinemeta's three lists (Popular, New by year, Featured) become the rows people expect
   * from a streaming app: new and popular movies and series, top rated, then genres.
   * Other add-ons keep their own rows, in add-on order.
   */
  function buildRows(board: CatalogRef[], discover: DiscoverCatalog[]): Row[] {
    const out: Row[] = [];
    const find = (type: string, id: string) => discover.find((c) => c.transportUrl === CINEMETA && c.type === type && c.id === id);
    const visible = (type: string, id: string) => board.some((c) => c.transportUrl === CINEMETA && c.type === type && c.id === id);
    const add = (c: DiscoverCatalog | undefined, title: string, genre?: string, note = "", ranked = false, from = 0) => {
      if (c && (!genre || c.genres.includes(genre)))
        out.push({ key: `${c.type}|${c.id}|${genre ?? ""}${ranked ? "|top10" : ""}`, catalog: c, genre, title, note, more: exploreLink(c, genre), ranked, from });
    };
    // With the Top 10 on, the popular row goes on from number 11 instead of repeating it.
    const after = ui.showTop10 ? 10 : 0;
    let cinemetaDone = false;
    for (const c of board) {
      if (c.transportUrl !== CINEMETA) {
        // Only catalogs Explore can browse (no required filter it can't fill) get "See all".
        const browsable = discover.find((d) => d.transportUrl === c.transportUrl && d.type === c.type && d.id === c.id);
        out.push({ key: `${c.transportUrl}|${c.type}|${c.id}`, catalog: c, more: browsable ? exploreLink(c) : undefined });
        continue;
      }
      if (cinemetaDone) continue;
      cinemetaDone = true;
      // Like the streaming services: a ranked "Top 10" after the first row of each kind.
      if (ui.showReleases) add(find("movie", "year"), t("home.newMovies", { year }), year);
      if (ui.showTop10 && visible("movie", "top")) add(find("movie", "top"), t("home.top10Movies"), undefined, "", true);
      if (visible("movie", "top")) add(find("movie", "top"), t("home.popularMovies"), undefined, "", false, after);
      if (ui.showReleases) add(find("series", "year"), t("home.newSeries", { year }), year);
      if (ui.showTop10 && visible("series", "top")) add(find("series", "top"), t("home.top10Series"), undefined, "", true);
      if (visible("series", "top")) add(find("series", "top"), t("home.popularSeries"), undefined, "", false, after);
      if (visible("movie", "imdbRating")) add(find("movie", "imdbRating"), t("home.topMovies"));
      if (visible("series", "imdbRating")) add(find("series", "imdbRating"), t("home.topSeries"));
      if (ui.showGenres) {
        for (const g of MOVIE_GENRES) add(find("movie", "top"), genreLabel(g, locale()), g, typeLabel("movie"));
        for (const g of SERIES_GENRES) add(find("series", "top"), genreLabel(g, locale()), g, typeLabel("series"));
      }
    }
    return out;
  }
  let resume = $state<Progress[]>([]);
  // The library as a row of posters, newest first.
  let saved = $state<LibraryItem[]>([]);
  const savedMetas = $derived(
    saved.map((i): MetaPreview => ({ id: i.metaId, type: i.metaType, name: i.name, poster: i.poster, genres: [] })),
  );
  // The hero's titles. `null`: still looking (placeholder); `[]`: none of the rows has wide
  // artwork (or they failed), so there's no hero and the rows start at the top.
  let featured = $state<MetaPreview[] | null>(null);
  let importHint = $state(false);
  // None of the add-ons gives videos (a first launch brings only catalogs and subtitles): the
  // rows fill with posters, but Watch would find nothing. Said up front, with the way out.
  let noSources = $state(false);
  let sourcesHintDismissed = $state(false);
  let pageY = $state(0);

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
    noSources = installed !== null && nothingPlays(installed);
    boardFailed = all === null;
    if (all === null) return;
    const hidden = new Set(home.hidden ?? []);
    const board = all.filter((c) => !hidden.has(`${c.transportUrl}|${c.type}|${c.id}`));
    catalogs = board;
    offered = all.length;
    discovered = discover;
    resume = cw;
    saved = newestFirst(lib);
    // The hero shows the top of the first catalog that has wide artwork. A refresh keeps the
    // current one up until the new answer is in, so a sync doesn't flash the placeholder.
    const picked = await pickFeatured(board, (c) => api.catalog(c), () => mine !== loadSeq);
    if (picked === undefined) return;
    featured = picked;
    if (!reported) {
      reported = true;
      requestAnimationFrame(() => api.appReady("home"));
    }
  }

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

  // A short message over the page (a one-tap action that didn't work).
  let toast = $state<string | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(text: string) {
    toast = text;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), 3000);
  }
  $effect(() => () => clearTimeout(toastTimer));

  async function removeResume(p: Progress) {
    try {
      await api.removeProgress(p.metaId);
    } catch {
      notify(t("home.removeFailed"));
      return;
    }
    await load();
  }

  $effect(() => {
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
    <div class="welcome-actions">
      <a class="btn primary" href="/addons">{t("home.installAddon")}</a>
      <a class="btn" href="/import">{t("home.importOther")}</a>
    </div>
  </div>
{:else}
  {#if isMobile}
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
    {#if noSources && !sourcesHintDismissed}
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
    {/if}
    {#if resume.length && ui.showContinue}
      <Shelf title={t("home.continue")} tall>
        {#each resume as p (p.videoId)}
          <ResumeCard item={p} onremove={() => removeResume(p)} />
        {/each}
      </Shelf>
    {/if}

    {#if savedMetas.length && ui.showMyList}
      <Shelf title={t("home.myList")} more="/library">
        {#each savedMetas as meta (meta.id)}
          <PosterCard {meta} />
        {/each}
      </Shelf>
    {/if}

    {#each rows as row, i (`${row.key}:${i}`)}
      <CatalogRow catalog={row.catalog} genre={row.genre} title={row.title} note={row.note} more={row.more} ranked={row.ranked} from={row.from} />
    {/each}
  </div>
{/if}
{#if toast}<div class="toast" role="status">{toast}</div>{/if}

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
  /* Phone: one compact line, so the rows stay in view. */
  :global(html.mobile) .hint {
    gap: 8px;
    margin-bottom: 26px;
    padding: 10px 6px 10px 14px;
    border-radius: var(--radius-m);
  }
  :global(html.mobile) .hint span {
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
