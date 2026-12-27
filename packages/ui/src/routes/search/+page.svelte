<script lang="ts" module>
  import type { Answer } from "#lib/searchView.ts";
  import type { LibraryItem, MetaPreview } from "#lib/types.ts";

  // Kept at module level so coming back from a title finds the search as it was left: the words,
  // the results, the kind picked, how far each row was scrolled, the card that was opened (one of
  // the popular titles too, so they are there at once), and the profile's own titles, whose row
  // counts among the ones scrolled.
  // Per profile, so the next person doesn't find the last one's search.
  const blank = { query: "", answer: null as Answer | null, kind: "", scrolls: [] as number[], opened: "", trending: [] as MetaPreview[], own: [] as LibraryItem[] };
  let previous = { who: "", revision: -1, ...blank };
  // A search still on its way when the page was left must not land on a newer one.
  let seq = 0;
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import { beforeNavigate } from "$app/navigation";
  import { navigating } from "$app/state";
  import { locale, t, tn } from "#lib/i18n/index.svelte.ts";
  import { MAX_NAMES } from "#lib/libraryView.ts";
  import { localized, request } from "#lib/localize.svelte.ts";
  import { net } from "#lib/net.svelte.ts";
  import { api } from "#lib/api.ts";
  import { loadTrending } from "#lib/trending.ts";
  import Icon from "#lib/components/Icon.svelte";
  import KidsReason from "#lib/components/KidsReason.svelte";
  import PosterCard from "#lib/components/PosterCard.svelte";
  import Shelf from "#lib/components/Shelf.svelte";
  import TopResult from "#lib/components/TopResult.svelte";
  import { layout } from "#lib/layout.svelte.ts";
  import { onDevice } from "#lib/pageStorage.ts";
  import { typeLabel } from "#lib/playback.svelte.ts";
  import { PlaysNow } from "#lib/playsNow.svelte.ts";
  import { PosterGrid } from "#lib/posterGrid.svelte.ts";
  import { texts } from "#lib/saved.ts";
  import { kindsOf, ofKind, savedMatches, toAnswer } from "#lib/searchView.ts";
  import { viewRevision } from "#lib/cache.ts";
  import { isKids, viewerStorageKey, viewer } from "#lib/session.svelte.ts";

  const who = viewer();
  const revision = viewRevision();
  if (previous.who !== who || previous.revision !== revision) previous = { who, revision, ...blank };
  const memo = previous;
  // Back from a title (not a link to Search): the page goes on where it was.
  const returning = untrack(() => navigating.type === "popstate") && memo.opened !== "";

  let query = $state(memo.query);
  // Raw: an answer is only ever replaced whole. It stays on screen while the next one is asked
  // for, so the page doesn't empty and fill at every letter.
  let answer = $state.raw(memo.answer);
  let picked = $state(memo.kind);
  let busy = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let input: HTMLInputElement;
  let results: HTMLElement;

  const typed = $derived(query.trim() !== "");
  const kinds = $derived(answer ? kindsOf(answer.rows) : []);
  const view = $derived(answer && ofKind(answer, picked));
  // Every kind at a glance: one line per row. One list only (or one kind picked): all of it.
  const lines = $derived(!!view && view.kind === "" && view.rows.length > 1);

  // The library and the watch history, found by name on this device (R-DESC-14): what the catalogs
  // leave out, and all there is when none of them answers.
  let own = $state.raw(memo.own);
  $effect(() => {
    Promise.all([api.library().catch(() => []), api.watchHistory().catch(() => [])]).then(([library, seen]) => {
      if (who !== viewer()) return;
      const known = new Set(library.map((i) => i.metaId));
      own = memo.own = [...library, ...seen.filter((i) => !known.has(i.metaId))];
    });
  });
  const titled = (i: LibraryItem) => ({ type: i.metaType, id: i.metaId });
  // By the name on its card, which a title no card showed yet doesn't have here.
  $effect(() => {
    if (typed) request(...own.slice(0, MAX_NAMES).map(titled));
  });
  // Without a network no catalog will answer: these don't wait for them to say so.
  const settled = $derived(answer ?? (net.online ? null : toAnswer(query.trim(), null)));
  const saved = $derived(
    typed && settled
      ? savedMatches(own, settled, picked, { nameOf: (i) => localized(titled(i))?.name ?? i.name, locale: locale() })
      : [],
  );
  /** Something to show for it, from the catalogs or from here. */
  const found = $derived(answer?.state === "found" || (answer?.state === "empty" && saved.length > 0));
  const count = $derived((view?.rows.reduce((n, r) => n + r.items.length, 0) ?? 0) + saved.length);

  // Recent searches on this device, per profile (newest first), offered while the box is empty.
  const recentKey = viewerStorageKey("recentSearches");
  const MAX_RECENT = 8;
  function readRecent(): string[] {
    try {
      const words = texts(JSON.parse((recentKey && onDevice.get(recentKey)) ?? "[]")) ?? [];
      return [...new Set(words.filter((q) => q.trim() !== ""))].slice(0, MAX_RECENT);
    } catch {
      return [];
    }
  }
  let recent = $state.raw(readRecent());
  // Only a search the person meant (Enter, a recent chip, opening a result) is kept, and it
  // replaces what led up to it ("break" before "breaking bad").
  function remember(raw: string) {
    const q = raw.trim();
    if (!q) return;
    const lower = q.toLocaleLowerCase();
    recent = [q, ...recent.filter((r) => !lower.startsWith(r.toLocaleLowerCase()))].slice(0, MAX_RECENT);
    if (recentKey) onDevice.set(recentKey, JSON.stringify(recent));
  }
  function forget(q?: string) {
    recent = q === undefined ? [] : recent.filter((r) => r !== q);
    if (recentKey) onDevice.set(recentKey, JSON.stringify(recent));
  }
  function searchFor(q: string) {
    query = q;
    clearTimeout(timer);
    run(true);
  }

  /** Each row at its own place in `lefts`; the others at their start. */
  function scrollRows(lefts: number[]) {
    results.querySelectorAll(".scroll-x").forEach((el, i) => el.scrollTo({ left: lefts[i] ?? 0, behavior: "instant" }));
  }

  $effect(() => {
    if (!returning) {
      input.focus();
      input.select();
      return;
    }
    // On a phone the keyboard stays down, and nobody has to find the card again.
    scrollRows(memo.scrolls);
    document.querySelector<HTMLElement>(`a[href="${CSS.escape(memo.opened)}"]`)?.focus({ preventScroll: true });
  });
  // Left before its answer came, or even before it was asked for: asked now. So is what found
  // nothing: that may have changed (a kids profile's titles may only have been hidden, R-PROF-10).
  $effect(() => {
    untrack(() => typed && (memo.answer?.query !== query.trim() || !found) && run());
    return () => {
      ++seq;
      clearTimeout(timer);
    };
  });
  beforeNavigate(() => {
    memo.query = query;
    memo.scrolls = [...results.querySelectorAll(".scroll-x")].map((el) => el.scrollLeft);
  });
  function open(e: MouseEvent) {
    const link = (e.target as Element).closest?.("a");
    if (!link) return;
    memo.opened = link.getAttribute("href") ?? "";
    // A popular title picked after a search that found nothing says nothing of its words.
    if (found || saved.length) remember(query);
  }

  const watching = new PlaysNow();

  // What's popular, shown while the box is empty and where nothing was found (cached: read again
  // after add-on changes).
  let trending = $state.raw(memo.trending);
  const fit = new PosterGrid();
  $effect(() => {
    // Only a suggestion: if it can't be read the page simply goes without it.
    loadTrending()
      .then((l) => (trending = memo.trending = l))
      .catch(() => {});
  });

  function onInput() {
    clearTimeout(timer);
    // An emptied box shows the suggestions at once; typing waits for a pause.
    if (!typed) run();
    else timer = setTimeout(run, 300);
  }

  function pick(kind: string) {
    picked = memo.kind = kind;
  }

  async function run(deliberate = false) {
    const q = query.trim();
    const mine = ++seq;
    memo.query = query;
    if (!q) {
      answer = memo.answer = null;
      busy = false;
      // The next search starts from everything again.
      pick("");
      return;
    }
    busy = true;
    const got = toAnswer(q, await api.search(q).catch(() => null));
    if (mine !== seq || who !== viewer()) return;
    busy = false;
    const before = answer?.query;
    // Asked again and now out of reach altogether: what was found stays.
    if (got.state === "failed" && before === q && answer?.state === "found") return;
    answer = got;
    // What nobody answered isn't worth coming back to.
    memo.answer = found || got.state === "empty" ? got : null;
    if (deliberate && got.state === "found") remember(q);
    if (before === undefined || before === q) return;
    // The rows on screen are the last search's, filled anew: the best titles are at their start.
    await tick();
    if (mine === seq) scrollRows([]);
  }

  function onKeydown(e: KeyboardEvent) {
    // Still putting a word together (Japanese, Chinese…): the key is the keyboard's. Not
    // `isComposing`: Android holds every word that way, also when its search key is pressed.
    if (e.keyCode === 229) return;
    if (e.key === "Enter") {
      clearTimeout(timer);
      // Typing already brought these results: nothing to ask again, or to lose offline.
      if (!busy && answer?.state === "found" && answer.query === query.trim()) remember(query);
      else run(true);
      // A phone's keyboard would stay over them.
      if (layout.mobile) input.blur();
    } else if (e.key === "Escape" && query) {
      clear();
    }
  }

  function clear() {
    query = "";
    clearTimeout(timer);
    run();
    input.focus();
  }
</script>

<svelte:head><title>{t("nav.search")} | Tutio</title></svelte:head>

<!-- Part of the search never answered, which isn't the same as finding nothing there. -->
{#snippet missing(catalogs: Answer["failed"])}
  {#if catalogs.length}
    <div class="missing">
      {#each catalogs as c (c.transportUrl)}
        <p class="muted">{t("row.failed", { addon: c.addonName })}</p>
      {/each}
      <button class="link" onclick={() => run(true)}>{t("common.retry")}</button>
    </div>
  {/if}
{/snippet}

{#snippet popular()}
  {#if trending.length}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <section class="trending" aria-label={t("search.trending")} onclick={open}>
      <h2>{t("search.trending")}</h2>
      <div class="poster-grid" use:fit.watch>
        {#each trending.slice(0, layout.mobile ? 18 : fit.whole(trending.length)) as meta, i (`${meta.id}:${i}`)}
          <PosterCard {meta} />
        {/each}
      </div>
    </section>
  {/if}
{/snippet}

<div class="page">
  <div class="box" class:busy>
    <Icon name="search" size={22} />
    <input
      bind:this={input}
      placeholder={t("search.placeholder")}
      aria-label={t("nav.search")}
      enterkeyhint="search"
      autocapitalize="none"
      autocorrect="off"
      spellcheck="false"
      bind:value={query}
      oninput={onInput}
      onkeydown={onKeydown}
    />
    {#if query}
      <button class="icon-btn" onclick={clear} aria-label={t("common.clear")}><Icon name="close" size={18} /></button>
    {/if}
  </div>

  {#if !typed}
    {#if recent.length}
      <section class="recent" aria-label={t("search.recent")}>
        <h2 class="recent-title">
          {t("search.recent")}
          <button class="link" onclick={() => forget()}>{t("search.clearRecent")}</button>
        </h2>
        <ul>
          {#each recent as q (q)}
            <li>
              <button class="chip" onclick={() => searchFor(q)}><Icon name="history" size={15} />{q}</button>
              <button class="icon-btn mini" onclick={() => forget(q)} aria-label={t("search.forget", { q })}><Icon name="close" size={14} /></button>
            </li>
          {/each}
        </ul>
      </section>
    {:else}
      <p class="muted hint">{t("search.hint")}</p>
    {/if}
    {@render popular()}
  {:else if answer && !found}
    <div class="empty" role="status">
      {#if answer.state === "empty"}
        <KidsReason about={answer}>
          <p class="muted hint">{t("search.none", { q: answer.query })}</p>
        </KidsReason>
      {:else}
        <p class="muted hint">{answer.state === "nobody" ? t("search.noSearch") : t("search.failed")}</p>
      {/if}
      {#if answer.state === "nobody" && !isKids()}
        <a class="btn" href="/addons">{t("detail.manageAddons")}</a>
      {:else if answer.state === "failed"}
        <button class="btn" onclick={() => run(true)}>{t("common.retry")}</button>
      {/if}
      {@render missing(answer.failed)}
    </div>
    {#if answer.state === "empty"}{@render popular()}{/if}
  {:else if !answer && !saved.length}
    <!-- The first answer lands where these stand, so nothing jumps when it does. -->
    <div class="waiting" aria-hidden="true">
      <div class="ph-title"></div>
      <div class="ph-top skeleton"></div>
      <div class="ph-title"></div>
      <div class="ph-line">
        {#each Array(9) as _, i (i)}<div class="ph skeleton"></div>{/each}
      </div>
    </div>
  {/if}

  <!-- Said once an answer settles; the messages above speak for themselves. -->
  <p class="said" role="status">{typed && !busy && answer && found ? tn("search.found", count, { q: answer.query }) : ""}</p>

  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="results" bind:this={results} onclick={open}>
    {#if typed && view && view.rows.length}
      {#if kinds.length > 1}
        <div class="tabs" role="group" aria-label={t("discover.type")}>
          {#each ["", ...kinds.filter(Boolean)] as kind (kind)}
            <button aria-pressed={view.kind === kind} class:active={view.kind === kind} onclick={() => pick(kind)}>
              {kind ? typeLabel(kind) : t("discover.all")}
            </button>
          {/each}
        </div>
      {/if}

      {#if view.top.length}
        <section class="best">
          <h2>{tn("search.top", view.top.length)}</h2>
          <div class="tops" class:two={view.top.length > 1}>
            {#each view.top as meta (`${meta.type}|${meta.id}`)}
              <TopResult {meta} alone={view.top.length === 1} now={watching.films} />
            {/each}
          </div>
        </section>
      {/if}

      {#each view.rows as r (r.key)}
        {#if lines}
          <div class="line">
            <Shelf title={typeLabel(r.catalog.type)} note={r.catalog.addonName}>
              {#each r.items as meta (meta.id)}
                <PosterCard {meta} />
              {/each}
            </Shelf>
          </div>
        {:else}
          <section class="list">
            <h2>{typeLabel(r.catalog.type)}<span class="note">{r.catalog.addonName}</span></h2>
            <div class="poster-grid">
              {#each r.items as meta (meta.id)}
                <PosterCard {meta} />
              {/each}
            </div>
          </section>
        {/if}
      {/each}
    {/if}
    {#if typed && answer && found}{@render missing(answer.failed)}{/if}
    <!-- Under the catalogs' rows: what the person is after comes first (R-DESC-4), and a title that
         comes or goes here moves nothing above it. -->
    {#if saved.length}
      <div class="line">
        <Shelf title={t("search.saved")}>
          {#each saved as it (it.metaId)}
            <PosterCard meta={{ ...titled(it), name: it.name, poster: it.poster, genres: [] }} />
          {/each}
        </Shelf>
      </div>
    {/if}
  </div>
</div>

<style>
  .box {
    position: relative;
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: 760px;
    height: 60px;
    padding: 0 10px 0 22px;
    border-radius: 999px;
    background: var(--ink-2);
    border: 1px solid var(--line);
    color: var(--slate);
    transition:
      border-color var(--t-fast),
      background var(--t-fast);
  }
  .box:focus-within {
    border-color: rgba(245, 245, 245, 0.3);
    background: var(--ink-3);
    color: var(--snow);
  }
  /* Thin indeterminate bar along the bottom edge while a search runs. */
  .box.busy::after {
    content: "";
    position: absolute;
    left: 28px;
    right: 28px;
    bottom: -1px;
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--snow), transparent);
    animation: sweep 1s linear infinite;
  }
  @keyframes sweep {
    from {
      transform: translateX(-30%) scaleX(0.4);
    }
    to {
      transform: translateX(30%) scaleX(0.4);
    }
  }
  input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    outline: none;
    background: none;
    font-size: 18px;
    color: var(--snow);
  }
  input::placeholder {
    color: var(--slate);
  }
  .empty {
    margin-top: 22px;
  }
  .empty .hint {
    margin-top: 0;
  }
  .empty .btn {
    margin-top: 14px;
  }
  .hint {
    margin-top: 22px;
    font-size: 15px;
    /* The box's own. */
    max-width: 760px;
  }
  .missing {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    margin-top: 28px;
    font-size: 13px;
  }
  .missing p {
    margin: 0;
  }
  :global(html.mobile) .missing .link {
    min-height: 44px;
  }
  .list {
    margin-top: 34px;
  }
  .trending {
    margin-top: 34px;
  }
  /* Heard, not seen. */
  .said {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  /* The kind of title is a switch, as on Explore. */
  .tabs {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 22px;
    padding: 4px;
    border-radius: 22px;
    background: var(--ink-2);
  }
  .tabs button {
    padding: 8px 16px;
    border-radius: 999px;
    color: var(--slate-2);
    font-weight: 650;
    white-space: nowrap;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .tabs button:hover {
    color: var(--snow);
  }
  .tabs button.active {
    background: var(--snow);
    color: var(--ink);
  }
  :global(html.mobile) .tabs {
    display: flex;
    margin-top: 16px;
    border-radius: 26px;
  }
  :global(html.mobile) .tabs button {
    flex: 1 0 auto;
    min-height: 44px;
  }
  .best,
  .waiting {
    margin-top: 26px;
  }
  .best h2 {
    margin-bottom: 14px;
  }
  .tops {
    display: grid;
    gap: 16px;
  }
  .tops.two {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  :global(html.mobile) .tops.two {
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
  }
  /* A row runs to the window's edges, past the page's own margin. */
  .line {
    margin: 32px calc(-1 * var(--gutter)) 0;
  }
  .line :global(.shelf) {
    margin-bottom: 0;
    /* Few rows, and coming back to this page scrolls to where it was: their real height counts
       from the start. */
    content-visibility: visible;
  }
  .ph-title {
    width: 180px;
    height: 24px;
    border-radius: 8px;
    background: var(--ink-2);
  }
  .ph-top {
    height: clamp(220px, 34vh, 300px);
    margin: 16px 0 34px;
    border-radius: var(--radius-l);
  }
  :global(html.mobile) .ph-top {
    height: clamp(190px, 54vw, 260px);
    border-radius: var(--radius-m);
  }
  .ph-line {
    display: flex;
    gap: 14px;
    margin-top: 18px;
    overflow: hidden;
  }
  .ph {
    flex: 0 0 var(--poster-w);
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
  }
  .recent {
    margin-top: 28px;
    max-width: 760px;
  }
  .recent-title {
    font-size: 15px;
    font-family: var(--font-ui);
    letter-spacing: 0;
    color: var(--slate);
    margin-bottom: 12px;
  }
  .link {
    font-size: 13px;
    font-weight: 600;
    color: var(--slate-2);
    text-decoration: underline;
  }
  .link:hover {
    color: var(--snow);
  }
  .recent ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .recent li {
    display: flex;
    align-items: center;
    border-radius: 999px;
    background: var(--ink-2);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 8px 6px 8px 14px;
    font-weight: 600;
    color: var(--slate-2);
  }
  .chip:hover {
    color: var(--snow);
  }
  .recent .mini {
    width: 28px;
    height: 28px;
    margin-right: 4px;
  }
  h2 {
    display: flex;
    align-items: baseline;
    gap: 12px;
    font-size: 22px;
    margin-bottom: 18px;
  }
  .note {
    font-family: var(--font-ui);
    font-size: 13px;
    font-weight: 500;
    letter-spacing: 0;
    color: var(--slate);
  }
</style>
