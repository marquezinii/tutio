<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import { typeLabel } from "$lib/playback.svelte";
  import type { CatalogRef, MetaPreview } from "$lib/types";
  import PosterCard from "./PosterCard.svelte";
  import RankCard from "./RankCard.svelte";
  import { request } from "$lib/localize.svelte";
  import Shelf from "./Shelf.svelte";

  // `genre` filters the catalog (e.g. Cinemeta "New" for this year); `title` overrides its name.
  // `note` replaces the small type label next to the title ("" hides it).
  // `more`: where "See all" goes (the Explore page on this catalog and genre).
  // `ranked`: a "Top 10" row, the first ten titles with their rank in big numbers.
  let {
    catalog,
    genre,
    title,
    note,
    more,
    ranked = false,
    exclude,
    from = 0,
  }: {
    catalog: CatalogRef;
    genre?: string;
    title?: string;
    note?: string;
    more?: string;
    ranked?: boolean;
    /** A title to leave out (the one whose page shows "More like this"). */
    exclude?: string;
    /** Leave out the first titles (already shown above in a "Top 10" row of the same list). */
    from?: number;
  } = $props();

  // Raw: the add-on's answer is only ever replaced whole, never changed in place.
  let items = $state.raw<MetaPreview[] | null>(null);
  let error = $state<string | null>(null);
  let sentinel: HTMLElement;
  // The placeholders shimmer only once the row is near the screen (rows further down wait,
  // still, instead of keeping the page drawing frames).
  let near = $state(false);

  function load() {
    api
      .catalog(catalog, 0, genre)
      .then((r) => {
        // Some add-ons list a title twice: the row shows it once.
        const once = r.filter((m, i) => m.id !== exclude && r.findIndex((x) => x.id === m.id) === i);
        items = ranked ? once.slice(0, 10) : once.slice(from);
        // The cards in view ask anyway; asking for the first ones together saves calls.
        request(...items.slice(0, 14));
      })
      .catch((e) => (error = String(e)));
  }

  // Only fetch when the row is about to scroll into view.
  $effect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        io.disconnect();
        near = true;
        load();
      },
      { rootMargin: "600px 0px" },
    );
    io.observe(sentinel);
    return () => io.disconnect();
  });
</script>

<div bind:this={sentinel}>
  {#if !(items && items.length === 0)}
    <Shelf title={title ?? catalog.name} note={note ?? typeLabel(catalog.type)} more={items?.length ? more : undefined}>
      {#if items}
        {#each items as meta, i (`${meta.id}:${i}`)}
          {#if ranked}<RankCard {meta} rank={i + 1} />{:else}<PosterCard {meta} />{/if}
        {/each}
      {:else if error}
        <p class="muted err">{t("row.failed", { addon: catalog.addonName })}</p>
      {:else}
        {#each Array(9) as _, i (i)}
          <div class="ph" class:ranked>
            <div class="box" class:skeleton={near}></div>
            <span></span>
          </div>
        {/each}
      {/if}
    </Shelf>
  {/if}
</div>

<style>
  .ph {
    width: var(--poster-w);
    flex: 0 0 auto;
  }
  .ph.ranked {
    width: calc(var(--poster-w) * 1.5);
    padding-left: calc(var(--poster-w) * 0.5);
  }
  .ph .box {
    aspect-ratio: 2 / 3;
    background: var(--ink-2);
    border-radius: var(--radius-m);
  }
  .ph span {
    display: block;
    height: 12px;
    width: 70%;
    margin-top: 12px;
    border-radius: 6px;
    background: var(--ink-2);
  }
  .err {
    height: calc(var(--poster-w) * 1.5);
    display: flex;
    align-items: center;
    margin: 0;
  }
</style>
