<script lang="ts">
  import { onBack } from "#lib/net.svelte.ts";

  /**
   * An episode's picture, filling its box. Without one, or when the add-on names one it doesn't
   * have, the title's own artwork stands in, dark, with the episode's number: an empty box looks
   * like something that never loads. `--still` dims it (an episode seen).
   */
  let { src, backdrop, n }: { src?: string | null; backdrop?: string | null; n?: number | null } = $props();

  let failed = $state<string | null>(null);
  onBack(() => (failed = null));
</script>

{#if src && failed !== src}
  <img {src} alt="" loading="lazy" decoding="async" onerror={() => (failed = src)} />
{:else}
  <span class="none" aria-hidden="true">
    {#if backdrop}<img src={backdrop} alt="" loading="lazy" decoding="async" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />{/if}
    {#if n != null}<b>{n}</b>{/if}
  </span>
{/if}

<style>
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: var(--still, 1);
  }
  .none {
    position: absolute;
    inset: 0;
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
  }
  .none img {
    opacity: calc(0.32 * var(--still, 1));
  }
  b {
    position: absolute;
    left: 0.4em;
    bottom: 0.27em;
    font: 650 var(--n, 30px) / 1 var(--font-display);
    color: rgba(245, 245, 245, 0.85);
  }
</style>
