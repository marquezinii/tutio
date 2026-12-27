<script lang="ts" module>
  import { lastView } from "#lib/lastView.ts";

  type Choice = { type: string; catalog: string; genre: string };
  const openView = lastView<{ catalogs: DiscoverCatalog[] | null; choice: Choice; items: MetaPreview[]; hideSeen: boolean; hidden: ReadonlySet<string>; showSeen: boolean; hiddenPages: number; done: boolean; offset: number }>();
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { beforeNavigate, goto } from "$app/navigation";
  import { page } from "$app/state";
  import { api } from "#lib/api.ts";
  import { catalogName, exploreKey, typeRank } from "#lib/catalogs.ts";
  import DiscoverHead from "#lib/components/DiscoverHead.svelte";
  import GridPlaceholders from "#lib/components/GridPlaceholders.svelte";
  import Icon from "#lib/components/Icon.svelte";
  import KidsReason from "#lib/components/KidsReason.svelte";
  import PosterCard from "#lib/components/PosterCard.svelte";
  import ScrollRow from "#lib/components/ScrollRow.svelte";
  import { genreLabel } from "#lib/genres.ts";
  import { locale, t, tn } from "#lib/i18n/index.svelte.ts";
  import { inTab } from "#lib/pageStorage.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import { typeLabel } from "#lib/playback.svelte.ts";
  import { PosterGrid } from "#lib/posterGrid.svelte.ts";
  import { savedObject, text } from "#lib/saved.ts";
  import { seenFilter } from "#lib/seenTitles.svelte.ts";
  import { isKids, viewerStorageKey } from "#lib/session.svelte.ts";
  import type { DiscoverCatalog, MetaPreview } from "#lib/types.ts";
  import { ui } from "#lib/ui.svelte.ts";

  const savedKey = viewerStorageKey("discover");

  function savedChoice(): Choice | null {
    if (!savedKey) return null;
    try {
      const saved = savedObject(inTab.get(savedKey));
      const [type, catalog, genre] = [text(saved.type), text(saved.catalog), text(saved.genre)];
      if (type !== undefined && catalog !== undefined && genre !== undefined) return { type, catalog, genre };
    } catch {
      // A damaged choice doesn't stop the first available catalog from opening.
    }
    return null;
  }

  const { back: left, keep } = openView();
  // Left empty, it is asked again: a kids profile's titles may only have been hidden (R-PROF-10).
  // "Hide what I've seen" switched since (back from Settings): the grid starts over.
  const back = left?.items.length && left.hideSeen === ui.hideSeen ? left : null;
  let catalogs = $state.raw<DiscoverCatalog[] | null>(back?.catalogs ?? null);
  let choice = $state<Choice>(back?.choice ?? { type: "movie", catalog: "", genre: "" });
  let items = $state.raw<MetaPreview[]>(back?.items ?? []);
  // Which of them "Hide what I've seen" leaves out (R-LIB-12), told as each page came: a title
  // finished since then stays on screen until the next visit.
  let hidden = $state.raw<ReadonlySet<string>>(back?.hidden ?? new Set());
  // Shown after all, for this visit.
  let showSeen = $state(back?.showSeen ?? false);
  const shown = $derived(showSeen || !hidden.size ? items : items.filter((m) => !hidden.has(m.id)));
  let loading = $state(false);
  let done = $state(back?.done ?? false);
  let failed = $state(false);
  let sentinel = $state<HTMLElement | undefined>();
  // Bumped on every new selection so late pages from an old one are dropped.
  let generation = 0;
  // Items the add-on has sent so far, repeats included (the backend keeps them so this
  // count matches the add-on's own): the next page's `skip`.
  let offset = back?.offset ?? 0;
  beforeNavigate(() => keep({ catalogs, choice, items, hideSeen: ui.hideSeen, hidden, showSeen, hiddenPages, done, offset }));
  // Pages in a row with nothing to show: a kids profile sees none of it, or all of it was seen
  // (see loadMore).
  let hiddenPages = $state(back?.hiddenPages ?? 0);
  const MAX_HIDDEN_PAGES = 5;
  // There may be more past them: the person says whether to go on.
  const resting = $derived(!done && hiddenPages > MAX_HIDDEN_PAGES);

  const types = $derived([...new Set((catalogs ?? []).map((c) => c.type))].sort((a, b) => typeRank(a) - typeRank(b)));
  const forType = $derived((catalogs ?? []).filter((c) => c.type === choice.type));
  const current = $derived(forType.find((c) => exploreKey(c) === choice.catalog) ?? forType[0]);
  const multiAddon = $derived(new Set(forType.map((c) => c.transportUrl)).size > 1);

  // The list of catalogs couldn't be read (not the same as "no add-on installed").
  let listFailed = $state(false);
  function loadList() {
    listFailed = false;
    api
      .discoverCatalogs()
      .then((list) => {
        catalogs = list;
        // "See all" on a home row links here with the row's catalog and genre.
        const q = page.url.searchParams;
        const type = q.get("type");
        const saved = type ? { type, catalog: q.get("catalog") ?? "", genre: q.get("genre") ?? "" } : savedChoice();
        const match = list.find((c) => c.type === saved?.type && exploreKey(c) === saved?.catalog);
        const catalog = match ?? list.find((c) => c.type === (saved?.type ?? choice.type)) ?? list[0];
        if (catalog) {
          const genre = saved && catalog.genres.includes(saved.genre) ? saved.genre : "";
          choice = { type: catalog.type, catalog: exploreKey(catalog), genre };
        }
      })
      .catch(() => {
        listFailed = true;
        catalogs = [];
      });
  }
  // Back from a title: the list, the choice and the pages already read are all here.
  let returning = back?.catalogs != null;
  $effect(() => {
    if (!returning) loadList();
  });

  // A required genre (years in "New") always needs a value: default to the first option.
  const genre = $derived(
    current?.genreRequired && !current.genres.includes(choice.genre) ? (current.genres[0] ?? "") : choice.genre,
  );

  // Any change of type, catalog or genre starts the grid over.
  $effect(() => {
    const c = current;
    const g = genre;
    const saved = JSON.stringify(choice);
    if (!c) return;
    // Everything below only reacts to the selection, not to the grid it fills.
    untrack(() => {
      if (returning) {
        returning = false;
        return;
      }
      if (savedKey) inTab.set(savedKey, saved);
      // Back from a title returns to this choice, not to the one a "See all" link carried: the
      // link's address leaves the history (a shallow goto would keep it in page.url).
      if (page.url.searchParams.has("type")) {
        goto("/discover", { replace: true, reset: false }).catch(() => {});
      }
      generation++;
      offset = 0;
      hiddenPages = 0;
      items = [];
      hidden = new Set();
      done = false;
      failed = false;
      loading = false;
      loadMore(c, g);
    });
  });

  async function loadMore(c = current, g = genre) {
    // After a failure only the Retry button asks again (no request loop while offline).
    if (!c || loading || done || failed || resting) return;
    const gen = generation;
    loading = true;
    try {
      const list = api.catalogPage(c, offset, g || undefined);
      const [{ items: page, sent }, isHidden] = await Promise.all([list, seenFilter(list)]);
      if (gen !== generation) return;
      offset += sent;
      // Each title once, also when the add-on lists it twice in the same page.
      const seen = new Set(items.map((m) => m.id));
      const fresh: MetaPreview[] = [];
      for (const m of page) {
        if (seen.has(m.id)) continue;
        seen.add(m.id);
        fresh.push(m);
      }
      const left = isHidden ? fresh.filter((m) => isHidden(m.id)) : [];
      if (left.length) hidden = new Set([...hidden, ...left.map((m) => m.id)]);
      items = [...items, ...fresh];
      // Catalogs without paging answer once; an empty or repeated page means the end. A page a
      // kids profile sees none of goes on to the next, a few times at most (an add-on that
      // ignores `skip` would send the same page forever). So does one whose titles were all
      // seen, but there the end isn't known: it rests, and asks whether to go on.
      hiddenPages = sent > 0 && fresh.length === (showSeen ? 0 : left.length) ? hiddenPages + 1 : 0;
      const none = page.length === 0 && hiddenPages > MAX_HIDDEN_PAGES;
      if (!c.paged || sent === 0 || (page.length > 0 && fresh.length === 0) || none) done = true;
    } catch {
      if (gen === generation) failed = true;
    } finally {
      if (gen === generation) {
        loading = false;
        // The observer only fires on changes: if the end of the grid is still in reach
        // (tall window, short page), keep going.
        clearTimeout(moreTimer);
        moreTimer = setTimeout(() => {
          if (gen === generation && sentinel && sentinel.getBoundingClientRect().top < innerHeight + 1200) loadMore();
        }, 50);
      }
    }
  }

  function toggleSeen() {
    showSeen = !showSeen;
    keepLooking();
  }
  function keepLooking() {
    hiddenPages = 0;
    loadMore();
  }

  // Its button leaves as it is pressed. From the keyboard, the first title found takes the
  // focus, or what is said when there was none.
  let grid = $state<HTMLElement>();
  const fit = new PosterGrid();
  let lookedFrom = -1;
  function pressKeepLooking(e: MouseEvent) {
    lookedFrom = e.detail === 0 ? shown.length : -1;
    keepLooking();
  }
  $effect(() => {
    const found = shown.length > lookedFrom;
    const over = resting || done || failed;
    if (lookedFrom < 0 || !(found || over)) return;
    const first = grid?.querySelectorAll<HTMLElement>("a.card")[lookedFrom];
    const to = first ?? grid?.nextElementSibling?.querySelector("button");
    lookedFrom = -1;
    if (document.activeElement === document.body) to?.focus({ preventScroll: true });
  });

  let moreTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(moreTimer));

    // Load the next page a screen before the end of the grid.
  $effect(() => {
    if (!sentinel) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && loadMore(), {
      rootMargin: "1200px 0px",
    });
    io.observe(sentinel);
    // Backup for when the observer is throttled (e.g. a fast scroll to the bottom).
    let scrollTimer: ReturnType<typeof setTimeout> | undefined;
    const onScroll = () => {
      if (scrollTimer !== undefined) return;
      scrollTimer = setTimeout(() => {
        scrollTimer = undefined;
        if (sentinel && sentinel.getBoundingClientRect().top < innerHeight + 1200) loadMore();
      }, 150);
    };
    addEventListener("scroll", onScroll, { passive: true });
    return () => {
      io.disconnect();
      clearTimeout(scrollTimer);
      removeEventListener("scroll", onScroll);
    };
  });

  function pickType(type: string) {
    choice = { type, catalog: "", genre: "" };
  }
  function pickCatalog(c: DiscoverCatalog) {
    choice = { ...choice, catalog: exploreKey(c), genre: c.genres.includes(choice.genre) ? choice.genre : "" };
  }
  function pickGenre(g: string) {
    choice = { ...choice, genre: g };
  }
</script>

<svelte:head><title>{t("discover.title")} | Tutio</title></svelte:head>

{#snippet lists()}
  {#each forType as c, i (`${exploreKey(c)}:${i}`)}
    <button aria-pressed={current === c} class:active={current === c} onclick={() => pickCatalog(c)}>
      {catalogName(c)}{#if multiAddon}<small>{c.addonName}</small>{/if}
    </button>
  {/each}
{/snippet}

<div class="page">
  <DiscoverHead current="/discover">
    {#if types.length > 1}
      <div class="tabs" role="group" aria-label={t("discover.type")}>
        {#each types as type (type)}
          <button aria-pressed={choice.type === type} class:active={choice.type === type} onclick={() => pickType(type)}>
            {typeLabel(type)}
          </button>
        {/each}
      </div>
    {/if}
  </DiscoverHead>

  {#if catalogs === null}
    <div class="poster-grid" use:fit.watch><GridPlaceholders n={fit.screenful} /></div>
  {:else if listFailed}
    <div class="empty">
      <h2>{t("discover.loadFailed")}</h2>
      <button class="btn primary" onclick={() => ((catalogs = null), loadList())}>{t("common.retry")}</button>
    </div>
  {:else if catalogs.length === 0}
    <div class="empty">
      <h2>{t("discover.none")}</h2>
      {#if !isKids()}
        <p class="muted">{t("discover.noneText")}</p>
        <a class="btn primary" href="/addons">{t("home.installAddon")}</a>
      {/if}
    </div>
  {:else}
    {#if forType.length > 1}
      {#if layout.mobile}
        <!-- One line, which scrolls: the titles start higher. -->
        <div class="sorts">
          <ScrollRow label={t("discover.list")} current={current && exploreKey(current)}>{@render lists()}</ScrollRow>
        </div>
      {:else}
        <div class="sorts" role="group" aria-label={t("discover.list")}>{@render lists()}</div>
      {/if}
    {/if}

    {#if current && current.genres.length}
      <div class="chips">
      <ScrollRow label={current.genreRequired ? t("discover.year") : t("discover.genre")} current={`${exploreKey(current)}|${genre}`}>
        {#if !current.genreRequired}
          <button aria-pressed={genre === ""} class:active={genre === ""} onclick={() => pickGenre("")}>{t("discover.all")}</button>
        {/if}
        {#each current.genres as g, i (`${g}:${i}`)}
          <button aria-pressed={genre === g} class:active={genre === g} onclick={() => pickGenre(g)}>
            {genreLabel(g, locale())}
          </button>
        {/each}
      </ScrollRow>
      </div>
    {/if}

    {#if hidden.size}
      <p class="seen-note">
        <Icon name={showSeen ? "eye" : "hide"} size={15} />
        <span>{t(showSeen ? "seen.shownHere" : "seen.hiddenHere")}</span>
        <button onclick={toggleSeen}>{t(showSeen ? "seen.hideHere" : "seen.showHere")}</button>
      </p>
    {/if}

    <div class="poster-grid" bind:this={grid} use:fit.watch>
      {#each shown as meta (meta.id)}
        <PosterCard {meta} />
      {/each}
      <!-- Between two pages with nothing to show the placeholders stay, or they would blink. -->
      {#if loading || (hiddenPages > 0 && !resting && !done && !failed)}
        <GridPlaceholders n={shown.length ? fit.after(shown.length) : fit.screenful} />
      {/if}
    </div>

    {#if failed}
      <div class="end">
        <p class="muted">{t("row.failed", { addon: current?.addonName ?? "" })}</p>
        <button class="btn" onclick={() => { failed = false; loadMore(); }}>{t("common.retry")}</button>
      </div>
    {:else if resting}
      <div class="end">
        <p class="muted">{t("seen.manyHere")}</p>
        <button class="btn" onclick={pressKeepLooking}>{t("seen.keepLooking")}</button>
      </div>
    {:else if done && items.length && !shown.length}
      <p class="muted end">{t("seen.allHere")}</p>
    {:else if done && items.length === 0}
      <div class="end">
        <KidsReason>
          <p class="muted">{t("discover.empty")}</p>
          {#if genre !== "" && !current?.genreRequired}
            <button class="btn" onclick={() => pickGenre("")}>{t("discover.showAll")}</button>
          {/if}
        </KidsReason>
      </div>
    {:else if done}
      <p class="muted end">{tn("discover.end", shown.length)}</p>
    {/if}
    <div bind:this={sentinel} class="sentinel" aria-hidden="true"></div>
  {/if}
</div>

<style>
  /* Three levels, three looks: the kind is a switch, its lists are words, the genres chips. */
  .tabs {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 4px;
    border-radius: 22px;
    background: var(--ink-2);
  }
  .sorts {
    display: flex;
    gap: 4px 22px;
    flex-wrap: wrap;
  }
  .tabs button,
  .chips button {
    padding: 8px 16px;
    border-radius: 999px;
    color: var(--slate-2);
    font-weight: 650;
    white-space: nowrap;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .sorts button {
    position: relative;
    padding: 8px 0;
    color: var(--slate-2);
    font-size: 15px;
    font-weight: 650;
    transition: color var(--t-fast);
  }
  .sorts button.active {
    color: var(--snow);
  }
  .sorts button.active::after {
    content: "";
    position: absolute;
    inset: auto 0 2px;
    height: 2px;
    border-radius: 2px;
    background: var(--snow);
  }
  :global(html.mobile) .sorts {
    --gap: 22px;
    display: block;
    margin-bottom: 8px;
  }
  :global(html.mobile) .sorts button {
    flex: none;
    min-height: 44px;
    white-space: nowrap;
  }
  .tabs button:hover,
  .sorts button:hover,
  .chips button:hover {
    color: var(--snow);
  }
  .tabs button.active,
  .chips button.active {
    background: var(--snow);
    color: var(--ink);
  }
  .sorts {
    margin-bottom: 14px;
  }
  .sorts small {
    margin-left: 6px;
    font-weight: 500;
    opacity: 0.7;
  }
  .chips {
    margin: 0 0 26px;
  }
  :global(html.mobile) .chips {
    margin-bottom: 16px;
  }
  .chips button {
    padding: 6px 14px;
    font-size: 14px;
    border: 1px solid var(--ink-3);
  }
  .chips button.active {
    border-color: var(--snow);
  }
  .seen-note {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: -8px 0 18px;
    color: var(--slate);
    font-size: 13.5px;
  }
  .seen-note button {
    /* A thumb's worth of height, without a taller line. */
    margin: -12px 0;
    padding: 12px 4px;
    color: var(--slate-2);
    font-weight: 650;
    transition: color var(--t-fast);
  }
  .seen-note button:hover {
    color: var(--snow);
  }
  .end {
    display: flex;
    align-items: center;
    gap: 16px;
    justify-content: center;
    padding: 36px 0 12px;
    text-align: center;
  }
  .sentinel {
    height: 1px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 48px 0;
  }
  .empty h2 {
    font-size: 24px;
  }
  .empty p {
    margin: 0 0 8px;
    max-width: 52ch;
  }
</style>
