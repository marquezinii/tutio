<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { anyTitle, genresOf, ratingOf, yearOf, type Filters } from "#lib/refine.ts";
  import type { MetaPreview } from "#lib/types.ts";
  import Icon from "./Icon.svelte";

  let { items, filters = $bindable() }: { items: MetaPreview[]; filters: Filters } = $props();
  // What was chosen stays a choice, also when a new page no longer has any of it.
  const genres = $derived([...new Set([...genresOf(items), filters.genre].filter(Boolean))]);
  const years = $derived([...new Set([...items.map(yearOf), filters.year].filter(Boolean))].sort().reverse());
  const rated = $derived(items.some((m) => ratingOf(m) !== null));
</script>

{#if genres.length || years.length || rated || filters.rating}
  <div class="refine" role="group" aria-label={t("library.filter")}>
    {#if genres.length}
      <select class="field select" aria-label={t("discover.genre")} value={filters.genre}
        onchange={(e) => (filters = { ...filters, genre: e.currentTarget.value })}>
        <option value="">{t("discover.genre")}</option>
        {#each genres as genre (genre)}<option value={genre}>{genre}</option>{/each}
      </select>
    {/if}
    {#if years.length}
      <select class="field select" aria-label={t("discover.year")} value={filters.year}
        onchange={(e) => (filters = { ...filters, year: e.currentTarget.value })}>
        <option value="">{t("discover.year")}</option>
        {#each years as year (year)}<option value={year}>{year}</option>{/each}
      </select>
    {/if}
    {#if rated || filters.rating}
      <select class="field select" aria-label={t("forYou.rating")} value={filters.rating}
        onchange={(e) => (filters = { ...filters, rating: Number(e.currentTarget.value) })}>
        <option value={0}>{t("forYou.rating")}</option>
        {#each [6, 7, 8, 9] as score (score)}<option value={score}>IMDb {score}+</option>{/each}
      </select>
    {/if}
    {#if filters.genre || filters.year || filters.rating}
      <button class="btn small" onclick={() => (filters = anyTitle)}><Icon name="close" size={14} />{t("common.clear")}</button>
    {/if}
  </div>
{/if}

<style>
  .refine { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 12px 0 24px; }
  /* As wide as what it says, not as its longest choice: the three fit in a phone's line. */
  .select {
    field-sizing: content;
    max-width: 100%;
    height: 40px;
    font-size: 14px;
  }
  :global(html.mobile) .refine > * {
    min-height: 44px;
  }
  :global(html.mobile) .select {
    padding-left: 16px;
    padding-right: 34px;
    background-position: right 14px center;
  }
</style>
