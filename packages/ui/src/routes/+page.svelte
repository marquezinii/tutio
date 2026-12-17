<script lang="ts" module>
  // Report the launch time once, the first time Home has its hero.
  let reported = false;
</script>

<script lang="ts">
  import { locale, t } from "$lib/i18n/index.svelte";
  import { genreLabel } from "$lib/genres";
  import { typeLabel } from "$lib/playback.svelte";
  import { api, listen } from "$lib/api";
  import CatalogRow from "$lib/components/CatalogRow.svelte";
  import Hero from "$lib/components/Hero.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ResumeCard from "$lib/components/ResumeCard.svelte";
  import Shelf from "$lib/components/Shelf.svelte";
  import type { CatalogRef, DiscoverCatalog, MetaPreview, Progress } from "$lib/types";
  import { ui } from "$lib/ui.svelte";

  let catalogs = $state<CatalogRef[] | null>(null);
  // Rows the add-ons offer before the person hid some: none at all means "install one".
  let offered = $state(0);
  let discovered = $state<DiscoverCatalog[]>([]);
  // Rebuilt when settings (genres, releases) or the language change.
  const rows = $derived(buildRows(catalogs ?? [], discovered));
  const year = String(new Date().getFullYear());

  type Row = { key: string; catalog: CatalogRef; genre?: string; title?: string; note?: string; more?: string };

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
    const add = (c: DiscoverCatalog | undefined, title: string, genre?: string, note = "") => {
      if (c && (!genre || c.genres.includes(genre)))
        out.push({ key: `${c.type}|${c.id}|${genre ?? ""}`, catalog: c, genre, title, note, more: exploreLink(c, genre) });
    };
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
      if (ui.showReleases) add(find("movie", "year"), t("home.newMovies", { year }), year);
      if (visible("movie", "top")) add(find("movie", "top"), t("home.popularMovies"));
      if (ui.showReleases) add(find("series", "year"), t("home.newSeries", { year }), year);
      if (visible("series", "top")) add(find("series", "top"), t("home.popularSeries"));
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
  let featured = $state<MetaPreview[]>([]);
  let importHint = $state(false);

  // Loads overlap (first launch installs add-ons, sync lands): only the newest one shows.
  let loadSeq = 0;
  // The add-on list itself couldn't be read: an error to retry, not "install an add-on".
  let boardFailed = $state(false);
  async function load() {
    const mine = ++loadSeq;
    const [all, cw, home, discover] = await Promise.all([
      api.board().catch(() => null),
      api.continueWatching().catch(() => [] as Progress[]),
      api.homePrefs().catch(() => ({ hidden: [] as string[] })),
      api.discoverCatalogs().catch(() => [] as DiscoverCatalog[]),
    ]);
    if (mine !== loadSeq) return;
    boardFailed = all === null;
    if (all === null) return;
    const hidden = new Set(home.hidden ?? []);
    const board = all.filter((c) => !hidden.has(`${c.transportUrl}|${c.type}|${c.id}`));
    catalogs = board;
    offered = all.length;
    discovered = discover;
    resume = cw;
    // The hero shows the top of the first catalog that has wide artwork.
    for (const c of board.slice(0, 3)) {
      const items = await api.catalog(c).catch(() => [] as MetaPreview[]);
      if (mine !== loadSeq) return;
      // Each title once: some add-ons list one twice.
      const wide = items.filter((m, i) => m.background && items.findIndex((x) => x.id === m.id) === i).slice(0, 6);
      if (wide.length) {
        featured = wide;
        if (!reported) {
          reported = true;
          requestAnimationFrame(() => api.appReady("home"));
        }
        break;
      }
    }
  }

  // First run with Nuvio installed: offer to bring the data over, once.
  async function checkImportHint() {
    const [dismissed, sources, cw] = await Promise.all([
      api.setting("import_hint_dismissed"),
      api.importSources(),
      api.continueWatching(),
    ]);
    importHint = !dismissed && !!sources.nuvio?.length && cw.length === 0;
  }

  function dismissHint() {
    importHint = false;
    api.setSetting("import_hint_dismissed", "1");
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
  <Hero items={featured} />

  <div class="rows">
    {#if catalogs !== null && catalogs.length === 0}
      <p class="muted all-hidden">{t("home.allHidden")} <a href="/settings#inicio">{t("home.showRows")}</a></p>
    {/if}
    {#if importHint}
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
          <ResumeCard item={p} onremove={() => api.removeProgress(p.metaId).then(load)} />
        {/each}
      </Shelf>
    {/if}

    {#each rows as row, i (`${row.key}:${i}`)}
      <CatalogRow catalog={row.catalog} genre={row.genre} title={row.title} note={row.note} more={row.more} />
    {/each}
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
    margin-top: 8px;
    padding-bottom: 24px;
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
  .hint span {
    color: var(--slate-2);
    font-size: 13.5px;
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
