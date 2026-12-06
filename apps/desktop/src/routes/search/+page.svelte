<script lang="ts">
  import { api } from "$lib/api";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import { typeLabel } from "$lib/playback.svelte";
  import type { CatalogRef, MetaPreview } from "$lib/types";

  let query = $state("");
  let rows = $state<{ catalog: CatalogRef; items: MetaPreview[] }[]>([]);
  let busy = $state(false);
  let searched = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(run, 350); // debounce typing
  }

  async function run() {
    const q = query.trim();
    const mine = ++seq;
    if (!q) {
      rows = [];
      searched = false;
      return;
    }
    busy = true;
    const res = await api.search(q).catch(() => []);
    if (mine !== seq) return; // a newer search started meanwhile
    rows = res
      .filter((r) => r.result.status === "ok" && r.result.data.length > 0)
      .map((r) => ({ catalog: r.catalog, items: r.result.status === "ok" ? r.result.data : [] }));
    busy = false;
    searched = true;
  }
</script>

<div class="search">
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="field big"
    placeholder="Buscar filmes, séries…"
    bind:value={query}
    oninput={onInput}
    onkeydown={(e) => e.key === "Enter" && run()}
    autofocus
  />

  {#if busy}
    <p class="muted pad">Buscando…</p>
  {:else if searched && rows.length === 0}
    <p class="muted pad">Nada encontrado para “{query}”.</p>
  {/if}

  {#each rows as r (`${r.catalog.transportUrl}|${r.catalog.type}|${r.catalog.id}`)}
    <section>
      <h2>{typeLabel(r.catalog.type)} <span class="muted">· {r.catalog.addonName}</span></h2>
      <div class="grid">
        {#each r.items as meta (meta.id)}
          <PosterCard {meta} />
        {/each}
      </div>
    </section>
  {/each}
</div>

<style>
  .search {
    padding: 28px 40px 40px;
  }
  .big {
    width: min(640px, 100%);
    height: 50px;
    font-size: 16px;
    padding: 0 22px;
  }
  .pad {
    margin-top: 24px;
  }
  section {
    margin-top: 32px;
  }
  h2 {
    font-size: 19px;
    margin-bottom: 14px;
  }
  h2 .muted {
    font-size: 15px;
    font-weight: 450;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, 158px);
    gap: 22px 16px;
  }
</style>
