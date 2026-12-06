<script lang="ts">
  import { api } from "$lib/api";
  import { typeLabel } from "$lib/playback.svelte";
  import type { CatalogRef, MetaPreview } from "$lib/types";
  import PosterCard from "./PosterCard.svelte";

  let { catalog }: { catalog: CatalogRef } = $props();

  let items = $state<MetaPreview[] | null>(null);
  let error = $state<string | null>(null);
  let row: HTMLElement;
  let scroller: HTMLElement;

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
      { rootMargin: "400px 0px" },
    );
    io.observe(row);
    return () => io.disconnect();
  });

  function page(dir: number) {
    scroller.scrollBy({ left: dir * scroller.clientWidth * 0.85 });
  }
</script>

<section class="row" bind:this={row}>
  <header>
    <h2>{catalog.name} <span class="muted">· {typeLabel(catalog.type)}</span></h2>
    <div class="nav">
      <button aria-label="Anterior" onclick={() => page(-1)}>‹</button>
      <button aria-label="Próximo" onclick={() => page(1)}>›</button>
    </div>
  </header>
  <div class="items scroll-x" bind:this={scroller}>
    {#if items}
      {#each items as meta (meta.id)}
        <PosterCard {meta} />
      {:else}
        <p class="muted">Nada por aqui.</p>
      {/each}
    {:else if error}
      <p class="muted">Não foi possível carregar este catálogo ({catalog.addonName}).</p>
    {:else}
      {#each Array(8) as _, i (i)}
        <div class="ph skeleton"></div>
      {/each}
    {/if}
  </div>
</section>

<style>
  .row {
    margin-bottom: 34px;
    min-height: 290px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 40px 12px;
  }
  h2 {
    font-size: 19px;
  }
  h2 .muted {
    font-weight: 450;
    font-size: 15px;
  }
  .nav {
    display: flex;
    gap: 6px;
    opacity: 0;
    transition: opacity var(--t-fast);
  }
  .row:hover .nav {
    opacity: 1;
  }
  .nav button {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--ink-3);
    font-size: 20px;
    line-height: 1;
  }
  .nav button:hover {
    background: var(--ink-4);
  }
  .items {
    display: flex;
    gap: 16px;
    padding: 6px 40px 10px;
  }
  .ph {
    width: 158px;
    aspect-ratio: 2 / 3;
    flex: 0 0 auto;
    border-radius: var(--radius-m);
  }
</style>
