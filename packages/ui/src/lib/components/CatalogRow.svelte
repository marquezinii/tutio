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
  // Do not create the shelf's header, arrows, observers and nine skeletons until it is near.
  // The slot keeps its height so the rows below do not shift while they wait.
  let mounted = $state(false);
  let sentinel: HTMLElement;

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

  // Only mount and fetch shortly before the row scrolls into view. A wider margin (600px)
  // built the next shelf too, keeping its cards and localizers in memory on the home screen.
  $effect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        io.disconnect();
        mounted = true;
        load();
      },
      { rootMargin: "300px 0px" },
    );
    io.observe(sentinel);
    return () => io.disconnect();
  });
</script>

<div class="slot" class:mounted bind:this={sentinel}>
  {#if mounted}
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
              <div class="skeleton"></div>
              <span></span>
            </div>
          {/each}
        {/if}
      </Shelf>
    {/if}
  {/if}
</div>

<style>
  .slot {
    min-height: 340px;
  }
  .slot.mounted {
    min-height: 0;
  }
  .ph {
    width: var(--poster-w);
    flex: 0 0 auto;
  }
  .ph.ranked {
    width: calc(var(--poster-w) * 1.5);
    padding-left: calc(var(--poster-w) * 0.5);
  }
  .ph .skeleton {
    aspect-ratio: 2 / 3;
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
