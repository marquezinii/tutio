<script lang="ts" module>
  import type { CatalogRef, MetaPreview } from "$lib/types";

  // Kept at module level so coming back from a title keeps the query and results; per profile,
  // so the next person doesn't find the last one's search.
  const memo = { profile: 0, query: "", rows: [] as { catalog: CatalogRef; items: MetaPreview[] }[], searched: false, failed: false };
  // What's popular, shown while the box is empty; read once per run of the app.
  let trendingCache: MetaPreview[] | null = null;
</script>

<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import { outcome } from "$lib/outcome";
  import Icon from "$lib/components/Icon.svelte";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import { typeLabel } from "$lib/playback.svelte";
  import { session } from "$lib/session.svelte";

  if (memo.profile !== session.active) Object.assign(memo, { profile: session.active, query: "", rows: [], searched: false, failed: false });
  let query = $state(memo.query);
  let rows = $state(memo.rows);
  let busy = $state(false);
  let searched = $state(memo.searched);
  // Every add-on failed (or the search itself did): not the same as "nothing found".
  let failed = $state(memo.failed);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  let input: HTMLInputElement;

  // Recent searches on this device, per profile (newest first), offered while the box is empty.
  const recentKey = () => `tutio.recentSearches.${session.active}`;
  const MAX_RECENT = 8;
  function readRecent(): string[] {
    try {
      const list = JSON.parse(localStorage.getItem(recentKey()) ?? "[]");
      return Array.isArray(list) ? list.filter((q) => typeof q === "string").slice(0, MAX_RECENT) : [];
    } catch {
      return [];
    }
  }
  let recent = $state<string[]>(readRecent());
  // Only a search the person meant (Enter, a recent chip, opening a result) is kept, and it
  // replaces what led up to it ("break" before "breaking bad").
  function remember(raw: string) {
    const q = raw.trim();
    if (!q) return;
    const lower = q.toLocaleLowerCase();
    recent = [q, ...recent.filter((r) => !lower.startsWith(r.toLocaleLowerCase()))].slice(0, MAX_RECENT);
    localStorage.setItem(recentKey(), JSON.stringify(recent));
  }
  function forget(q?: string) {
    recent = q === undefined ? [] : recent.filter((r) => r !== q);
    localStorage.setItem(recentKey(), JSON.stringify(recent));
  }
  function searchFor(q: string) {
    query = q;
    clearTimeout(timer);
    run(true);
  }

  $effect(() => {
    input.focus();
    input.select();
  });

  // The first movie catalog on the home screen (else the first one): its top titles.
  let trending = $state<MetaPreview[]>(trendingCache ?? []);
  $effect(() => {
    if (trendingCache) return;
    api
      .board()
      .then(async (board) => {
        const c = board.find((x) => x.type === "movie") ?? board[0];
        if (!c) return;
        const items = await api.catalog(c);
        trending = trendingCache = items.filter((m, i) => items.findIndex((x) => x.id === m.id) === i).slice(0, 18);
      })
      .catch(() => {});
  });

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(run, 300); // debounce typing
  }

  async function run(deliberate = false) {
    const q = query.trim();
    const mine = ++seq;
    memo.query = query;
    if (!q) {
      rows = memo.rows = [];
      busy = false;
      searched = memo.searched = false;
      return;
    }
    busy = true;
    const res = await api.search(q).catch(() => null);
    if (mine !== seq) return; // a newer search started meanwhile
    failed = memo.failed = res === null || outcome(res.map((r) => r.result)) === "failed";
    rows = memo.rows = (res ?? [])
      .filter((r) => r.result.status === "ok" && r.result.data.length > 0)
      .map((r) => ({ catalog: r.catalog, items: r.result.status === "ok" ? r.result.data : [] }));
    busy = false;
    searched = memo.searched = true;
    if (deliberate && rows.length) remember(q);
  }

  function clear() {
    query = "";
    run();
    input.focus();
  }
</script>

<div class="page">
  <div class="box" class:busy>
    <Icon name="search" size={22} />
    <input
      bind:this={input}
      placeholder={t("search.placeholder")}
      aria-label={t("nav.search")}
      bind:value={query}
      oninput={onInput}
      onkeydown={(e) => {
        if (e.key === "Enter") {
          clearTimeout(timer);
          run(true);
        } else if (e.key === "Escape" && query) {
          clear();
        }
      }}
    />
    {#if query}
      <button class="icon-btn" onclick={clear} aria-label={t("common.clear")}><Icon name="close" size={18} /></button>
    {/if}
  </div>

  {#if !searched && !busy && !query.trim() && recent.length}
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
  {:else if !searched && !busy}
    <p class="muted hint">{t("search.hint")}</p>
  {:else if searched && !busy && rows.length === 0}
    <p class="muted hint" role="status">{failed ? t("search.failed") : t("search.none", { q: query.trim() })}</p>
  {/if}

  {#if !searched && !busy && !query.trim() && trending.length}
    <section class="trending" aria-label={t("search.trending")}>
      <h2>{t("search.trending")}</h2>
      <div class="poster-grid">
        {#each trending as meta, i (`${meta.id}:${i}`)}
          <PosterCard {meta} />
        {/each}
      </div>
    </section>
  {/if}

  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="results" onclick={(e) => (e.target as Element).closest?.("a") && remember(query)}>
  {#each rows as r, i (`${r.catalog.transportUrl}|${r.catalog.type}|${r.catalog.id}|${i}`)}
    <section>
      <h2>{typeLabel(r.catalog.type)}<span class="note">{r.catalog.addonName}</span></h2>
      <div class="poster-grid">
        {#each r.items as meta, i (`${meta.id}:${i}`)}
          <PosterCard {meta} />
        {/each}
      </div>
    </section>
  {/each}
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
  .hint {
    margin-top: 22px;
    font-size: 15px;
    max-width: 60ch;
  }
  section {
    margin-top: 40px;
  }
  .trending {
    margin-top: 34px;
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
