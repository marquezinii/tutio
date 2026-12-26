<script lang="ts">
  /** In a `.poster-grid`, the place of `n` posters still to come: as tall as they are (PosterCard),
   * so nothing moves when they do. */
  let { n }: { n: number } = $props();
</script>

{#each Array(n) as _, i (i)}
  <div aria-hidden="true"><div class="skeleton"></div><span></span></div>
{/each}

<style>
  .skeleton {
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
  }
  /* A name's line and the space over it, drawn thinner. */
  span {
    display: block;
    height: 10px;
    width: 60%;
    margin: 14.5px 0 5px;
    border-radius: 6px;
    background: var(--ink-2);
  }
</style>
