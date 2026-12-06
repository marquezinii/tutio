<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import { typeLabel } from "$lib/playback.svelte";
  import type { CatalogRef, MetaPreview } from "$lib/types";
  import PosterCard from "./PosterCard.svelte";
  import Shelf from "./Shelf.svelte";

  let { catalog }: { catalog: CatalogRef } = $props();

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
            .catalog(catalog)
            .then((r) => (items = r))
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
    <Shelf title={catalog.name} note={typeLabel(catalog.type)}>
      {#if items}
        {#each items as meta (meta.id)}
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
