<script lang="ts">
  import { api } from "$lib/api";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import type { LibraryItem } from "$lib/types";

  let items = $state<LibraryItem[] | null>(null);
  $effect(() => {
    api.library().then((l) => (items = l));
  });
</script>

<div class="library">
  <h1>Biblioteca</h1>
  {#if items && items.length === 0}
    <p class="muted">Sua biblioteca está vazia. Adicione títulos pela página de detalhes.</p>
  {:else if items}
    <div class="grid">
      {#each items as it (it.metaId)}
        <PosterCard meta={{ id: it.metaId, type: it.metaType, name: it.name, poster: it.poster, genres: [] }} />
      {/each}
    </div>
  {/if}
</div>

<style>
  .library {
    padding: 28px 40px 40px;
  }
  h1 {
    font-size: 28px;
    margin-bottom: 20px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, 158px);
    gap: 22px 16px;
  }
</style>
