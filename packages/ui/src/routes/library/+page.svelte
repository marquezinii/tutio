<script lang="ts" module>
  import { lastView } from "#lib/lastView.ts";

  const openView = lastView<{ items: LibraryItem[] | null; lists: CustomList[]; source: string | null; filter: string; seen: LibrarySeen; query: string }>();
</script>

<script lang="ts">
  import { beforeNavigate } from "$app/navigation";
  import { errorTextOr, locale, t } from "#lib/i18n/index.svelte.ts";
  import { api, listen } from "#lib/api.ts";
  import { typeRank } from "#lib/catalogs.ts";
  import Icon from "#lib/components/Icon.svelte";
  import KidsReason from "#lib/components/KidsReason.svelte";
  import PosterCard from "#lib/components/PosterCard.svelte";
  import ScrollRow from "#lib/components/ScrollRow.svelte";
  import { shownTitles, type LibrarySeen, type LibrarySort as Sort } from "#lib/libraryView.ts";
  import { localized, request } from "#lib/localize.svelte.ts";
  import { refreshNewEpisodes } from "#lib/newEpisodes.svelte.ts";
  import { onDevice } from "#lib/pageStorage.ts";
  import { showsSeen } from "#lib/seenTitles.svelte.ts";
  import { typeLabel } from "#lib/playback.svelte.ts";
  import type { CustomList, LibraryItem } from "#lib/types.ts";

  const SORT_KEY = "tutio.librarySort";
  // More than this many titles keep the add-ons' names for finding and sorting: asking for them all
  // would keep the rest of the app waiting.
  const MAX_NAMES = 500;
  const SORTS: Sort[] = ["recent", "oldest", "name"];

  const { back, keep } = openView();
  // Left empty, it waits for the answer: a kids profile's titles may only have been hidden
  // (R-PROF-10).
  let items = $state.raw<LibraryItem[] | null>(back?.items?.length ? back.items : null);
  // The library (or list) couldn't be read, which isn't the same as empty.
  let failed = $state(false);
  let attempt = $state(0);
  let filter = $state(back?.filter ?? "all");
  let seen = $state<LibrarySeen>(back?.seen ?? "all");
  let query = $state(back?.query ?? "");
  let sort = $state<Sort>(SORTS.find((s) => s === onDevice.get(SORT_KEY)) ?? "recent");
  // The library, or one of the profile's own lists (R-LIB-8): `source` is that list's uid.
  let lists = $state.raw<CustomList[]>(back?.lists ?? []);
  let source = $state<string | null>(back?.source ?? null);
  beforeNavigate(() => keep({ items, lists, source, filter, seen, query }));
  const current = $derived(lists.find((l) => l.uid === source) ?? null);
  let naming = $state<"new" | "rename" | null>(null);
  let draft = $state("");
  let armed = $state(false);
  let note = $state<string | null>(null);

  let listRead = 0;
  function loadLists() {
    const read = ++listRead;
    api
      .lists()
      .then((l) => {
        if (read !== listRead) return;
        lists = l;
        // Deleted meanwhile (here or on another device): back to the library.
        if (source && !l.some((x) => x.uid === source)) pick(null);
      })
      .catch(() => {});
  }
  let itemRead = 0;
  function loadItems(from: string | null) {
    const read = ++itemRead;
    (from ? api.listItems(from) : api.library())
      .then((l) => {
        if (read !== itemRead) return;
        items = l;
        failed = false;
      })
      .catch(() => {
        // Not "empty": what was there stays, or the page says it couldn't read it.
        if (read === itemRead && items === null) failed = true;
      });
  }

  $effect(() => {
    const off = listen("sync-changed", () => {
      loadLists();
      loadItems(source);
      refreshNewEpisodes().catch(() => {});
    });
    loadLists();
    refreshNewEpisodes().catch(() => {});
    return () => void off.then((stop) => stop());
  });
  // Back from a title: what was there stays on screen while it is read again.
  let returning = back !== null;
  $effect(() => {
    void attempt; // asked again
    if (!returning) items = null;
    returning = false;
    failed = false;
    loadItems(source);
  });

  function pick(uid: string | null) {
    source = uid;
    filter = seen = "all";
    query = "";
    naming = null;
    armed = false;
  }

  let noteTimer: ReturnType<typeof setTimeout> | undefined;
  let busy = false;
  $effect(() => () => clearTimeout(noteTimer));
  function flash(text: string) {
    note = text;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => (note = null), 3000);
  }

  async function saveName(e: SubmitEvent) {
    e.preventDefault();
    if (busy || !draft.trim()) return;
    busy = true;
    try {
      if (naming === "new") {
        const made = await api.createList(draft);
        ++listRead;
        lists = [...lists, made];
        pick(made.uid);
      } else if (current) {
        await api.renameList(current.uid, draft);
        loadLists();
      }
      naming = null;
    } catch (err) {
      flash(errorTextOr(err, "lists.saveFailed"));
    } finally {
      busy = false;
    }
  }

  async function removeList() {
    if (busy || !current) return;
    if (!armed) {
      armed = true;
      return;
    }
    busy = true;
    try {
      const uid = current.uid;
      await api.deleteList(uid);
      ++listRead;
      lists = lists.filter((l) => l.uid !== uid);
      if (source === uid) pick(null);
    } catch (err) {
      flash(errorTextOr(err, "lists.saveFailed"));
    } finally {
      busy = false;
    }
  }

  // One chip per kind actually in the library (add-ons bring anime, channels…), movies first.
  const kinds = $derived([...new Set((items ?? []).map((i) => i.metaType))].sort((a, b) => typeRank(a) - typeRank(b)));
  const titled = (i: LibraryItem) => ({ type: i.metaType, id: i.metaId });
  const nameOf = (i: LibraryItem) => localized(titled(i))?.name ?? i.name;
  const shown = $derived(shownTitles(items ?? [], { kind: filter, seen, query, sort, nameOf, isSeen: showsSeen, locale: locale() }));
  // Worth telling apart when there are both; once picked, there to be put back.
  const bothSeen = $derived(seen !== "all" || new Set((items ?? []).map((i) => showsSeen(i.metaId))).size > 1);
  const unfiltered = $derived(filter === "all" && seen === "all");
  // The cards ask for their names as they come into view; finding and sorting need them all.
  $effect(() => {
    if (items && items.length <= MAX_NAMES && (query.trim() || sort === "name")) request(...items.map(titled));
  });

  function setSort(e: Event) {
    sort = (e.currentTarget as HTMLSelectElement).value as Sort;
    onDevice.set(SORT_KEY, sort);
  }
</script>

<svelte:head><title>{t("library.title")} | Tutio</title></svelte:head>

<div class="page">
  <div class="head">
    <h1 class="page-title">{current ? current.name : t("library.title")}</h1>
    {#if current}
      <div class="list-acts">
        <button class="btn small" onclick={() => ((naming = "rename"), (draft = current.name))}>{t("lists.rename")}</button>
        <button class="btn small danger" class:armed onclick={removeList}>
          <Icon name="trash" size={16} />{armed ? t("lists.confirmDelete", { name: current.name }) : t("lists.delete")}
        </button>
      </div>
    {:else}
      <!-- The followed series' next episodes: a page of the library, so the navigation keeps
           five destinations. -->
      <a class="btn small" href="/library/calendar"><Icon name="calendar" size={16} />{t("calendar.title")}</a>
    {/if}
  </div>
  <!-- The library first, then the profile's own lists, and a new one. -->
  <div class="sources" role="group" aria-label={t("lists.chooser")}>
    {#if lists.length}
      <button aria-pressed={source === null} class:active={source === null} onclick={() => pick(null)}>{t("library.title")}</button>
    {/if}
    {#each lists as l (l.uid)}
      <button aria-pressed={source === l.uid} class:active={source === l.uid} onclick={() => pick(l.uid)}>{l.name}</button>
    {/each}
    <button onclick={() => ((naming = "new"), (draft = ""))}><Icon name="plus" size={16} />{t("lists.new")}</button>
  </div>
  {#if naming}
    <form class="naming" onsubmit={saveName}>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="field" bind:value={draft} maxlength="40" placeholder={t("lists.namePlaceholder")} aria-label={t("lists.namePlaceholder")} autofocus />
      <button class="btn primary small" type="submit" disabled={!draft.trim()}>{naming === "new" ? t("lists.create") : t("common.save")}</button>
      <button class="btn small" type="button" onclick={() => (naming = null)}>{t("common.cancel")}</button>
    </form>
  {/if}
  {#if items && items.length}
  <div class="bar">
      {#if kinds.length > 1 || bothSeen}
        <!-- Toggle buttons, not tabs: tabs promise arrow keys and a tab panel this row doesn't have.
             "All" is no choice at all: it is on alone, and puts the others back. -->
        <div class="filters">
        <ScrollRow label={t("library.filter")} current={filter}>
          <button aria-pressed={unfiltered} class:active={unfiltered} onclick={() => (filter = seen = "all")}>{t("library.all")}</button>
          {#each kinds.length > 1 ? kinds.filter((k) => k !== "all") : [] as key (key)}
            <button aria-pressed={filter === key} class:active={filter === key} onclick={() => (filter = filter === key ? "all" : key)}>
              {typeLabel(key)}
            </button>
          {/each}
          {#if bothSeen}
            {#if kinds.length > 1}<span class="between" aria-hidden="true"></span>{/if}
            {#each [["toWatch", t("library.toWatch")], ["seen", t("library.seen")]] as const as [key, label] (key)}
              <button aria-pressed={seen === key} class:active={seen === key} onclick={() => (seen = seen === key ? "all" : key)}>{label}</button>
            {/each}
          {/if}
        </ScrollRow>
        </div>
      {/if}
      <div class="tools">
        {#if items.length > 12}
          <label class="find">
            <Icon name="search" size={16} />
            <input
              bind:value={query}
              placeholder={t("library.find")}
              aria-label={t("library.find")}
              onkeydown={(e) => e.key === "Escape" && (query = "")}
            />
          </label>
        {/if}
        <label class="sort">
          <Icon name="sort" size={16} />
          <select value={sort} onchange={setSort} aria-label={t("library.sort")}>
            <option value="recent">{t("library.sortRecent")}</option>
            <option value="oldest">{t("library.sortOldest")}</option>
            <option value="name">{t("library.sortName")}</option>
          </select>
        </label>
      </div>
  </div>
  {/if}

  {#if failed}
    <div class="empty" role="alert">
      <h2>{t("library.readFailed")}</h2>
      <button class="btn primary" onclick={() => attempt++}>{t("common.retry")}</button>
    </div>
  {:else if items === null}
    <div class="poster-grid" aria-hidden="true">
      {#each Array(12) as _, i (i)}<div class="ph skeleton"></div>{/each}
    </div>
  {:else if items.length === 0 && current}
    <div class="empty">
      <KidsReason about={items}>
        <h2>{t("lists.emptyTitle")}</h2>
        <p class="muted">{t("lists.emptyText")}</p>
        <a class="btn primary" href="/discover">{t("library.explore")}</a>
      </KidsReason>
    </div>
  {:else if items.length === 0}
    <div class="empty">
      <KidsReason about={items}>
        <h2>{t("library.emptyTitle")}</h2>
        <p class="muted">{t("library.emptyText")}</p>
        <a class="btn primary" href="/discover">{t("library.explore")}</a>
      </KidsReason>
    </div>
  {:else}
    {#if shown.length}
      <div class="poster-grid">
        {#each shown as it (it.metaId)}
          <PosterCard meta={{ id: it.metaId, type: it.metaType, name: it.name, poster: it.poster, genres: [] }} />
        {/each}
      </div>
    {:else if query.trim()}
      <p class="muted">{t("search.none", { q: query.trim() })}</p>
      <button class="btn" onclick={() => (query = "")}>{t("library.clearSearch")}</button>
    {:else}
      <p class="muted">{t("library.noneInCategory")}</p>
      <button class="btn" onclick={() => (filter = seen = "all")}>{t("library.showAll")}</button>
    {/if}
  {/if}
</div>
{#if note}<div class="toast" role="status">{note}</div>{/if}

<style>
  .sources {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 18px;
  }
  .sources button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--ink-2);
    border: 1px solid var(--line);
    color: var(--slate-2);
    font-weight: 600;
  }
  .sources button.active {
    background: var(--snow);
    color: var(--ink);
  }
  .naming {
    display: flex;
    gap: 8px;
    margin-bottom: 16px;
    max-width: 480px;
  }
  .naming .field {
    flex: 1;
    min-width: 0;
  }
  .list-acts {
    display: flex;
    gap: 8px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px 24px;
    margin-bottom: 18px;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 24px;
    margin-bottom: 24px;
  }
  .head .page-title {
    margin: 0;
  }
  .filters {
    /* One line, also on a phone: it scrolls instead of stacking. */
    min-width: 0;
  }
  .between {
    flex: 0 0 1px;
    align-self: center;
    height: 20px;
    margin: 0 4px;
    background: var(--line);
  }
  .filters button {
    flex: none;
    padding: 8px 16px;
    border-radius: 999px;
    background: var(--ink-3);
    color: var(--slate-2);
    font-weight: 650;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .filters button:hover {
    color: var(--snow);
  }
  .filters button.active {
    background: var(--snow);
    color: var(--ink);
  }
  .tools {
    display: flex;
    gap: 8px;
    margin-left: auto;
  }
  .find,
  .sort {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 38px;
    padding: 0 14px;
    border-radius: 999px;
    background: var(--ink-2);
    border: 1px solid var(--line);
    color: var(--slate);
  }
  .find:focus-within,
  .sort:focus-within {
    border-color: rgba(245, 245, 245, 0.3);
    color: var(--snow);
  }
  .find input,
  .sort select {
    border: 0;
    outline: none;
    background: none;
    color: var(--snow);
    font: inherit;
    font-size: 14px;
  }
  .find input {
    width: 160px;
  }
  .sort select {
    cursor: pointer;
  }
  .sort option {
    background: var(--ink-2);
  }
  :global(html.mobile) .tools {
    width: 100%;
    margin-left: 0;
  }
  :global(html.mobile) .find {
    flex: 1;
  }
  :global(html.mobile) .find input {
    width: 100%;
    min-width: 0;
  }
  .ph {
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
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
