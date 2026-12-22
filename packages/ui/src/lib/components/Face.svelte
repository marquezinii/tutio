<script lang="ts">
  // Someone's face in a circle; their initial when there is no photo of them.
  let { name, photo }: { name: string; photo?: string | null } = $props();

  let failed = $state<string | null>(null);
  const initial = $derived(name.trim().charAt(0).toUpperCase());
</script>

<!-- Decoration: the name is always written beside it. -->
<span class="face" aria-hidden="true">
  {#if photo && failed !== photo}
    <img src={photo} alt="" loading="lazy" decoding="async" onerror={() => (failed = photo)} />
  {:else}
    {initial}
  {/if}
</span>

<style>
  .face {
    flex: 0 0 auto;
    width: var(--face, 48px);
    height: var(--face, 48px);
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: 50%;
    background: linear-gradient(160deg, var(--ink-4), var(--ink-3));
    color: var(--slate-2);
    font-family: var(--font-display);
    font-size: calc(var(--face, 48px) * 0.4);
    font-weight: 600;
    line-height: 1;
  }
  /* TMDB's portraits are upright: the circle keeps the face, near the top. */
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 20%;
  }
</style>
