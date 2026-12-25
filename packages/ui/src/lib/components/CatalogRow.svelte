<script lang="ts" module>
  // Rows that had nothing to show, by what they ask for: built again (going back to Home) they
  // keep no place until they are asked again, or the page would be longer than it was left.
  import { perCache } from "#lib/cache.ts";
  const emptyRows = perCache(() => new Set<string>());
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
  let sentinel: HTMLElement;

  function load() {
    const list = api.catalog(catalog, genre);
    Promise.all([list, hideSeen ? seenFilter(list) : null])
      .then(([r, hidden]) => {
        // Some add-ons list a title twice: the row shows it once.
        const once = r.filter((m, i) => m.id !== exclude && r.findIndex((x) => x.id === m.id) === i);
        const row = ranked ? once.slice(0, 10) : once.slice(from);
        items = hidden ? row.filter((m) => !hidden(m.id)) : row;
        if (items.length) cameEmpty.delete(asked);
        else cameEmpty.add(asked);
        // The cards in view ask anyway; asking for the first ones together saves calls.
        request(...items.slice(0, 14));
      })
      .catch((e) => (error = String(e)));
  }

  // Failed for want of internet, most likely: asked again once it is back.
  onBack(() => {
    if (!error) return;
    error = null;
    load();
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

<div class="slot" class:mounted class:ranked class:flat bind:this={sentinel}>
  {#if mounted && !(items && items.length === 0)}
    <Shelf title={title ?? catalog.name} note={note ?? typeLabel(catalog.type)} more={items?.length ? more : undefined}>
      {#if items}
        {#each items as meta, i (meta.id)}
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
</div>

<style>
  /* As tall as the row that will fill it (header, poster and its name, and the shelf's margin;
     see Shelf, PosterCard and RankCard), so the page keeps its length when it does. */
  .slot:not(.mounted) {
    height: calc(var(--poster-w) * 1.5 + 89px);
    margin-bottom: 40px;
  }
  .slot.ranked {
    --shelf-h: calc(var(--poster-w) * 1.5 + 59px);
  }
  .slot.ranked:not(.mounted) {
    height: calc(var(--poster-w) * 1.5 + 59px);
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
  .ph span {
    display: block;
    height: 12px;
    width: 70%;
    margin-top: 12px;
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
    margin: 0;
  }
</style>
