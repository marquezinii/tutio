<script lang="ts" module>
  import type { CatalogRef, MetaPreview } from "$lib/types";

  // Kept at module level so coming back from a title keeps the query and results.
  const memo = { query: "", rows: [] as { catalog: CatalogRef; items: MetaPreview[] }[], searched: false };
</script>

<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import { typeLabel } from "$lib/playback.svelte";

  let query = $state(memo.query);
  let rows = $state(memo.rows);
  let busy = $state(false);
  let searched = $state(memo.searched);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  let input: HTMLInputElement;

  $effect(() => {
    input.focus();
    input.select();
  });

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(run, 300); // debounce typing
  }

  async function run() {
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
    const res = await api.search(q).catch(() => []);
    if (mine !== seq) return; // a newer search started meanwhile
    rows = memo.rows = res
      .filter((r) => r.result.status === "ok" && r.result.data.length > 0)
      .map((r) => ({ catalog: r.catalog, items: r.result.status === "ok" ? r.result.data : [] }));
    busy = false;
    searched = memo.searched = true;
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
          run();
        } else if (e.key === "Escape" && query) {
          clear();
        }
      }}
    />
    {#if query}
      <button class="icon-btn" onclick={clear} aria-label={t("common.clear")}><Icon name="close" size={18} /></button>
    {/if}
  </div>

  {#if !searched && !busy}
    <p class="muted hint">{t("search.hint")}</p>
  {:else if searched && !busy && rows.length === 0}
    <p class="muted hint">{t("search.none", { q: query.trim() })}</p>
  {/if}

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
