<script lang="ts">
  import { genreLabel } from "#lib/genres.ts";
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { anyTitle, yearOf, type Filters } from "#lib/refine.ts";
  import type { MetaPreview } from "#lib/types.ts";
  import Icon from "./Icon.svelte";

  let { items, filters = $bindable() }: { items: MetaPreview[]; filters: Filters } = $props();
  const genres = $derived([...new Set([...items.flatMap((m) => m.genres), filters.genre].filter(Boolean))]
    .sort((a, b) => genreLabel(a, locale()).localeCompare(genreLabel(b, locale()), locale())));
  const years = $derived([...new Set([...items.map(yearOf), filters.year].filter(Boolean))].sort().reverse());
  const rated = $derived(items.some((m) => m.imdbRating));
</script>

{#if genres.length || years.length || rated || filters.rating}
  <div class="refine" role="group" aria-label={t("library.filter")}>
    {#if genres.length}
      <select aria-label={t("discover.genre")} value={filters.genre}
        onchange={(e) => (filters = { ...filters, genre: e.currentTarget.value })}>
        <option value="">{t("discover.genre")}</option>
        {#each genres as genre (genre)}<option value={genre}>{genreLabel(genre, locale())}</option>{/each}
      </select>
    {/if}
    {#if years.length}
      <select aria-label={t("discover.year")} value={filters.year}
        onchange={(e) => (filters = { ...filters, year: e.currentTarget.value })}>
        <option value="">{t("discover.year")}</option>
        {#each years as year (year)}<option value={year}>{year}</option>{/each}
      </select>
    {/if}
    {#if rated || filters.rating}
      <select aria-label={t("filter.rating")} value={filters.rating}
        onchange={(e) => (filters = { ...filters, rating: Number(e.currentTarget.value) })}>
        <option value={0}>{t("filter.rating")}</option>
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
  select {
    background: var(--ink-2);
    color: var(--snow);
    border: 1px solid var(--line);
    border-radius: 999px;
    padding: 8px 12px;
    font: inherit;
    font-size: 14px;
    max-width: 100%;
    cursor: pointer;
  }
</style>
