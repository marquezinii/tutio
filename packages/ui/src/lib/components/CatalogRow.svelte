<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import { typeLabel } from "$lib/playback.svelte";
  import type { CatalogRef, MetaPreview } from "$lib/types";
  import PosterCard from "./PosterCard.svelte";
  import Shelf from "./Shelf.svelte";

  // `genre` filters the catalog (e.g. Cinemeta "New" for this year); `title` overrides its name.
  // `note` replaces the small type label next to the title ("" hides it).
  // `more`: where "See all" goes (the Explore page on this catalog and genre).
  let {
    catalog,
    genre,
    title,
    note,
    more,
  }: { catalog: CatalogRef; genre?: string; title?: string; note?: string; more?: string } = $props();

  let items = $state<MetaPreview[] | null>(null);
  let error = $state<string | null>(null);
  let sentinel: HTMLElement;

  // Only fetch when the row is about to scroll into view.
  $effect(() => {
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          io.disconnect();
          api
            .catalog(catalog, 0, genre)
            // Some add-ons list a title twice: the row shows it once.
            .then((r) => (items = r.filter((m, i) => r.findIndex((x) => x.id === m.id) === i)))
            .catch((e) => (error = String(e)));
        }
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
          <PosterCard {meta} />
        {/each}
      {:else if error}
        <p class="muted err">{t("row.failed", { addon: catalog.addonName })}</p>
      {:else}
        {#each Array(9) as _, i (i)}
          <div class="ph">
            <div class="skeleton"></div>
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
