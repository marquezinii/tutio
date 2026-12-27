<script lang="ts" module>
  // Rows that had nothing to show, by what they ask for: built again (going back to Home) they
  // keep no place until they are asked again, or the page would be longer than it was left.
  import { perCache } from "#lib/cache.ts";
  const emptyRows = perCache(() => new Set<string>());
  // And the ones of wide pictures (channels, videos), which are not as tall as posters.
  const wideRows = perCache(() => new Set<string>());
  /** Titles drawn in a row with "See all": an add-on may send thousands at once. */
  const MAX_CARDS = 100;
</script>

<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { onBack } from "#lib/net.svelte.ts";
  import { api } from "#lib/api.ts";
  import { typeLabel } from "#lib/playback.svelte.ts";
  import type { CatalogRef, MetaPreview } from "#lib/types.ts";
  import { untrack } from "svelte";
  import PosterCard from "./PosterCard.svelte";
  import RankCard from "./RankCard.svelte";
  import { seenFilter } from "#lib/seenTitles.svelte.ts";
  import { request } from "#lib/localize.svelte.ts";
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
    hideSeen = false,
    places,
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
    /** Leave out what the profile has seen, when it asked for that (R-LIB-12). */
    hideSeen?: boolean;
    /** Where the page keeps how far its rows were scrolled (see Shelf). */
    places?: Map<string, number>;
  } = $props();

  // Raw: the add-on's answer is only ever replaced whole, never changed in place.
  let items = $state.raw<MetaPreview[] | null>(null);
  let error = $state<string | null>(null);
  // The shelf (header, arrows, observers, nine placeholders) is built only once the row comes
  // near the screen: a home has dozens of rows, most never scrolled to. Until then an empty slot
  // keeps the row's place.
  let mounted = $state(false);
  const asked = $derived([catalog.transportUrl, catalog.type, catalog.id, genre, ranked, from].join("|"));
  const cameEmpty = emptyRows();
  const flat = untrack(() => cameEmpty.has(asked));
  const cameWide = wideRows();
  // The cards of a ranked row are always posters.
  const isWide = (row: MetaPreview[]) => !ranked && row.every((m) => m.posterShape === "landscape");
  const wide = $derived(items?.length ? isWide(items) : cameWide.has(asked));
  let sentinel: HTMLElement;

  function load() {
    error = null;
    const list = api.catalog(catalog, genre);
    Promise.all([list, hideSeen ? seenFilter(list) : null])
      .then(([r, hidden]) => {
        // Some add-ons list a title twice: the row shows it once.
        const taken = new Set([exclude]);
        const once = r.filter((m) => !taken.has(m.id) && taken.add(m.id));
        const row = (ranked ? once.slice(0, 10) : once.slice(from)).filter((m) => !hidden?.(m.id));
        items = more ? row.slice(0, MAX_CARDS) : row;
        if (items.length) cameEmpty.delete(asked);
        else cameEmpty.add(asked);
        if (items.length && isWide(items)) cameWide.add(asked);
        else cameWide.delete(asked);
        // The cards in view ask anyway; asking for the first ones together saves calls.
        request(...items.slice(0, 14));
      })
      .catch((e) => (error = String(e)));
  }

  // Failed for want of internet, most likely: asked again once it is back.
  onBack(() => {
    if (error) load();
  });

  // Built and fetched shortly before the row scrolls into view. A wider margin (it was 600px)
  // also built the row after the next one, whose cards then stayed in memory unseen.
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

<div class="slot" class:mounted class:ranked class:wide class:flat bind:this={sentinel}>
  {#if mounted && !(items && items.length === 0)}
    <Shelf title={title ?? catalog.name} note={note ?? typeLabel(catalog.type)} more={items?.length ? more : undefined} {ranked} place={items ? asked : undefined} {places}>
      {#if items}
        {#each items as meta, i (meta.id)}
          {#if ranked}<RankCard {meta} rank={i + 1} />{:else}<PosterCard {meta} />{/if}
        {/each}
      {:else if error}
        <div class="err">
          <p class="muted">{t("row.failed", { addon: catalog.addonName })}</p>
          <button class="btn small" onclick={load}>{t("common.retry")}</button>
        </div>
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
</div>

<style>
  /* As tall as the row that will fill it (header, poster and its name, and the shelf's margin;
     see Shelf, PosterCard and RankCard), so the page keeps its length when it does. */
  .slot:not(.mounted) {
    height: calc(var(--poster-w) * 1.5 + 89px);
    margin-bottom: var(--row-gap);
  }
  .slot.ranked {
    --shelf-h: calc(var(--poster-w) * 1.5 + 59px);
  }
  .slot.ranked:not(.mounted) {
    height: calc(var(--poster-w) * 1.5 + 59px);
  }
  /* Wide pictures are about as tall as a poster is wide (16:9 at 1.78 times its width). */
  .slot.wide {
    --shelf-h: calc(var(--poster-w) + 89px);
  }
  .slot.wide:not(.mounted) {
    height: calc(var(--poster-w) + 89px);
  }
  .slot.flat:not(.mounted) {
    height: 0;
    margin: 0;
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
  .wide .ph {
    width: calc(var(--poster-w) * 1.78);
  }
  .wide .ph .skeleton {
    aspect-ratio: 16 / 9;
  }
  /* A name's line and the space over it (PosterCard), drawn thinner. */
  .ph span {
    display: block;
    height: 10px;
    width: 70%;
    margin: 14.5px 0 5px;
    border-radius: 6px;
    background: var(--ink-2);
  }
  /* A ranked row has no names under its posters: the page would jump as it fills. */
  .ph.ranked span {
    display: none;
  }
  .err {
    height: calc(var(--poster-w) * 1.5);
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .wide .err {
    height: var(--poster-w);
  }
  .err p {
    margin: 0;
  }
</style>
