<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { api } from "$lib/api";
  import CatalogRow from "$lib/components/CatalogRow.svelte";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import type { CatalogRef, Progress } from "$lib/types";

  let catalogs = $state<CatalogRef[] | null>(null);
  let resume = $state<Progress[]>([]);

  async function load() {
    const [board, cw] = await Promise.all([api.board(), api.continueWatching()]);
    catalogs = board;
    resume = cw;
  }

  $effect(() => {
    load();
    // The default addon is installed in the background on first launch.
    const off = listen("addons-changed", load);
    return () => {
      off.then((f) => f());
    };
  });
</script>

<div class="home">
  {#if resume.length}
    <section class="resume">
      <h2>Continuar assistindo</h2>
      <div class="items scroll-x">
        {#each resume as p (p.videoId)}
          <PosterCard
            meta={{ id: p.metaId, type: p.metaType, name: p.name, poster: p.poster, genres: [] }}
            progress={p.positionSecs / p.durationSecs}
          />
        {/each}
      </div>
    </section>
  {/if}

  {#if catalogs === null}
    <div class="hero skeleton"></div>
  {:else if catalogs.length === 0}
    <div class="empty">
      <img src="/brand/mark-dark-bg.png" alt="" width="72" />
      <h1>Bem-vindo ao Tutio</h1>
      <p class="muted">Instale um addon para começar a explorar catálogos.</p>
      <a class="btn primary" href="/addons">Gerenciar addons</a>
    </div>
  {:else}
    {#each catalogs as catalog (`${catalog.transportUrl}|${catalog.type}|${catalog.id}`)}
      <CatalogRow {catalog} />
    {/each}
  {/if}
</div>

<style>
  .home {
    padding: 28px 0 40px;
  }
  .resume {
    margin-bottom: 34px;
  }
  .resume h2 {
    font-size: 19px;
    padding: 0 40px 12px;
  }
  .items {
    display: flex;
    gap: 16px;
    padding: 6px 40px 10px;
  }
  .hero {
    height: 260px;
    margin: 0 40px;
    border-radius: var(--radius-l);
  }
  .empty {
    height: 70vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    text-align: center;
  }
  .empty h1 {
    font-size: 28px;
  }
</style>
