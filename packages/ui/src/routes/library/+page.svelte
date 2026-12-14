<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import type { LibraryItem } from "$lib/types";

  let items = $state<LibraryItem[] | null>(null);
  let filter = $state<"all" | "movie" | "series">("all");
  $effect(() => {
    api
      .library()
      .then((l) => (items = l))
      .catch(() => (items = []));
  });
  const shown = $derived((items ?? []).filter((i) => filter === "all" || i.metaType === filter));
</script>

<div class="page">
  <div class="head">
    <h1 class="page-title">{t("library.title")}</h1>
    {#if items && items.length}
      <div class="filters" role="tablist" aria-label={t("library.filter")}>
        {#each [["all", t("library.all")], ["movie", t("type.movie")], ["series", t("type.series")]] as [key, label] (key)}
          <button role="tab" aria-selected={filter === key} class:active={filter === key} onclick={() => (filter = key as typeof filter)}>
            {label}
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if items && items.length === 0}
    <div class="empty">
      <h2>{t("library.emptyTitle")}</h2>
      <p class="muted">{t("library.emptyText")}</p>
      <a class="btn primary" href="/">{t("library.explore")}</a>
    </div>
  {:else if items}
    {#if shown.length}
      <div class="poster-grid">
        {#each shown as it (it.metaId)}
          <PosterCard meta={{ id: it.metaId, type: it.metaType, name: it.name, poster: it.poster, genres: [] }} />
        {/each}
      </div>
    {:else}
      <p class="muted">{t("library.noneInCategory")}</p>
    {/if}
  {/if}
</div>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 24px;
    margin-bottom: 24px;
  }
  .head .page-title {
    margin: 0;
  }
  .filters {
    display: flex;
    gap: 6px;
  }
  .filters button {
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
