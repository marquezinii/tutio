<script lang="ts">
  import type { MetaPreview } from "$lib/types";
  import { ART_RETRY_MS, artCandidates } from "$lib/ui.svelte";

  let { meta, href }: { meta: MetaPreview; href?: string } = $props();
  let loaded = $state(false);
  let failed = $state(false);
  let attempt = $state(0);
  const sources = $derived(artCandidates(meta.poster, meta.id));
  function retry() {
    if (attempt + 1 < sources.length) setTimeout(() => attempt++, ART_RETRY_MS);
    else failed = true;
  }
  const landscape = $derived(meta.posterShape === "landscape");
  const link = $derived(href ?? `/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`);
</script>

<a class="card" class:landscape href={link} title={meta.name}>
  <div class="art" class:skeleton={!loaded && !failed && sources.length > 0}>
    {#if sources.length && !failed}
      <img
        src={sources[attempt]}
        alt=""
        loading="lazy"
        decoding="async"
        class:visible={loaded}
        onload={() => (loaded = true)}
        onerror={retry}
      />
    {:else}
      <span class="fallback">{meta.name}</span>
    {/if}
  </div>
  <div class="name">{meta.name}</div>
</a>

<style>
  .card {
    --w: var(--poster-w);
    width: var(--w);
    flex: 0 0 auto;
    display: block;
    outline: none;
  }
  .card.landscape {
    --w: calc(var(--poster-w) * 1.78);
  }
  .art {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: var(--ink-3);
    transition: transform var(--t-med) var(--ease-out);
  }
  /* Lift ring + shadow live on a pseudo-element so only opacity animates (no repaint). */
  .art::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 2;
    border-radius: inherit;
    box-shadow:
      inset 0 0 0 2px rgba(245, 245, 245, 0.9),
      0 18px 40px rgba(0, 0, 0, 0.55);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  .landscape .art {
    aspect-ratio: 16 / 9;
  }
  .card:hover .art,
  .card:focus-visible .art {
    transform: scale(1.05);
  }
  .card:hover .art::before,
  .card:focus-visible .art::before {
    opacity: 1;
  }
  .card:active .art {
    transform: scale(1.02);
    transition-duration: 80ms;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--t-med);
  }
  img.visible {
    opacity: 1;
  }
  .fallback {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 14px;
    text-align: center;
    font-family: var(--font-display);
    font-size: 16px;
    font-weight: 600;
    color: var(--slate-2);
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
  }
  .name {
    margin-top: 10px;
    font-size: 13px;
    font-weight: 500;
    color: var(--slate-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: color var(--t-fast);
  }
  .card:hover .name {
    color: var(--snow);
  }
</style>
