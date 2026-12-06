<script lang="ts">
  import type { MetaPreview } from "$lib/types";

  let { meta, progress }: { meta: MetaPreview; progress?: number } = $props();
  let loaded = $state(false);
  let failed = $state(false);
  const landscape = $derived(meta.posterShape === "landscape");
</script>

<a class="card" class:landscape href={`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`} title={meta.name}>
  <div class="art" class:skeleton={!loaded && !failed}>
    {#if meta.poster && !failed}
      <img
        src={meta.poster}
        alt=""
        loading="lazy"
        decoding="async"
        class:visible={loaded}
        onload={() => (loaded = true)}
        onerror={() => (failed = true)}
      />
    {:else}
      <span class="fallback">{meta.name}</span>
    {/if}
    {#if progress != null}
      <div class="progress"><div style:width={`${Math.min(100, progress * 100)}%`}></div></div>
    {/if}
  </div>
  <div class="name">{meta.name}</div>
</a>

<style>
  .card {
    --w: 158px;
    width: var(--w);
    flex: 0 0 auto;
    display: block;
    contain: layout paint;
  }
  .card.landscape {
    --w: 280px;
  }
  .art {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: var(--ink-2);
    transition:
      transform var(--t-med) var(--ease-out),
      box-shadow var(--t-med) var(--ease-out);
  }
  .landscape .art {
    aspect-ratio: 16 / 9;
  }
  .card:hover .art,
  .card:focus-visible .art {
    transform: translateY(-4px) scale(1.03);
    box-shadow:
      0 0 0 2px var(--snow),
      0 18px 40px rgba(0, 0, 0, 0.5);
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
    padding: 12px;
    text-align: center;
    font-family: var(--font-display);
    color: var(--slate-2);
  }
  .progress {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 10px;
    height: 4px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.25);
    overflow: hidden;
  }
  .progress div {
    height: 100%;
    background: var(--snow);
  }
  .name {
    margin-top: 8px;
    font-size: 13px;
    color: var(--slate-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
