<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "#lib/i18n/index.svelte.ts";

  /**
   * The top of the two halves of Discover: "For you" and "Explore", side by side as one title.
   * The one on screen is the page's heading, the other the way to it.
   */
  let { current, children }: { current: "/for-you" | "/discover"; children?: Snippet } = $props();
  const halves = [
    { href: "/for-you", label: () => t("forYou.title") },
    { href: "/discover", label: () => t("discover.title") },
  ] as const;
</script>

<div class="head">
  <nav class="halves" aria-label={t("nav.discover")}>
    {#each halves as half (half.href)}
      {#if half.href === current}
        <h1>{half.label()}</h1>
      {:else}
        <a href={half.href}>{half.label()}</a>
      {/if}
    {/each}
  </nav>
  {@render children?.()}
</div>

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 28px;
    margin-bottom: 18px;
  }
  .halves {
    display: flex;
    align-items: baseline;
    gap: 22px;
  }
  /* Same words, same size: only the light says which one is open. */
  h1,
  a {
    font-family: var(--font-display);
    font-size: 34px;
    font-weight: 650;
    letter-spacing: -0.025em;
    line-height: 44px;
    white-space: nowrap;
  }
  a {
    color: var(--slate);
    transition: color var(--t-fast);
  }
  a:hover {
    color: var(--snow);
  }
  :global(html.mobile) h1,
  :global(html.mobile) a {
    font-size: 28px;
  }
</style>
