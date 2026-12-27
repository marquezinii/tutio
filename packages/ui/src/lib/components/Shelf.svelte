<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { rowStop } from "#lib/rowStop.ts";
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  /** A titled horizontal row with Netflix-style edge arrows that appear on hover. */
  let {
    title,
    note,
    children,
    tall = false,
    ranked = false,
    more,
    place,
    places,
  }: {
    title: string;
    note?: string;
    children: Snippet;
    tall?: boolean;
    /** Its cards have no name under them. */
    ranked?: boolean;
    more?: string;
    /** This row's key in `places`, once its titles are in it. */
    place?: string;
    /** How far each row of the page was scrolled: a page gone back to brings the ones it had. */
    places?: Map<string, number>;
  } = $props();

  let scroller: HTMLElement;
  let canBack = $state(false);
  let canForward = $state(false);

  function measure() {
    if (!scroller) return;
    canBack = scroller.scrollLeft > 4;
    canForward = scroller.scrollLeft + scroller.clientWidth < scroller.scrollWidth - 4;
  }

  $effect(() => {
    const left = place && places?.get(place);
    if (left) scroller.scrollTo({ left, behavior: "instant" });
  });
  function scrolled() {
    measure();
    if (place && scroller) places?.set(place, scroller.scrollLeft);
  }

  $effect(() => {
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(scroller);
    // Items arrive after mount; re-check when the content width changes.
    const mo = new MutationObserver(measure);
    mo.observe(scroller, { childList: true });
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  });

  function page(dir: 1 | -1) {
    const margin = parseFloat(getComputedStyle(scroller).paddingLeft);
    const cards = Array.from(scroller.children as HTMLCollectionOf<HTMLElement>, (c) => ({ left: c.offsetLeft, right: c.offsetLeft + c.offsetWidth }));
    const stop = rowStop(cards, { left: scroller.scrollLeft, right: scroller.scrollLeft + scroller.clientWidth }, margin, dir);
    if (stop) scroller.scrollTo({ left: stop.left - margin });
  }
</script>

<section class="shelf" class:tall class:ranked>
  <h2>
    {title}{#if note}<span class="note">{note}</span>{/if}
    {#if more}<a class="more" href={more} aria-label={t("row.seeAllNamed", { name: title })}>{t("row.seeAll")}<Icon name="right" size={14} /></a>{/if}
  </h2>
  <div class="track">
    <button class="edge back" class:on={canBack} onclick={() => page(-1)} aria-label={t("common.previous")} tabindex="-1">
      <Icon name="left" size={30} />
    </button>
    <div class="items scroll-x" bind:this={scroller} onscroll={scrolled}>
      {@render children()}
    </div>
    <button class="edge fwd" class:on={canForward} onclick={() => page(1)} aria-label={t("common.next")} tabindex="-1">
      <Icon name="right" size={30} />
    </button>
  </div>
</section>

<style>
  .shelf {
    margin-bottom: var(--row-gap);
    /* Off-screen rows skip layout and paint entirely. Until one is seen it counts as this tall
       (header, poster and its name; see CatalogRow's empty slot): a wrong guess moves the page
       under whoever goes back to it. */
    content-visibility: auto;
    contain-intrinsic-block-size: auto var(--shelf-h, calc(var(--poster-w) * 1.5 + 89px));
  }
  /* Wide pictures, as tall as a poster is wide, with their names over them. */
  .shelf.tall {
    --shelf-h: calc(var(--poster-w) + 59px);
  }
  h2 {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 0 var(--gutter) 4px;
    font-size: 21px;
  }
  .note {
    font-family: var(--font-ui);
    font-size: 13px;
    font-weight: 500;
    letter-spacing: 0;
    color: var(--slate);
  }
  .more {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    margin-left: auto;
    font-family: var(--font-ui);
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0;
    color: var(--slate);
    transition: color var(--t-fast);
  }
  .more:hover,
  .more:focus-visible {
    color: var(--snow);
  }
  .track {
    position: relative;
  }
  .items {
    display: flex;
    gap: 14px;
    /* Room for the hover lift so scaled cards are not clipped. */
    padding: 14px var(--gutter) 16px;
    scroll-padding: 0 var(--gutter);
  }
  /* The card of "Continue watching" is wider there (ResumeCard). */
  :global(html.mobile) .shelf.tall {
    --shelf-h: calc(var(--poster-w) * 1.153 + 59px);
  }
  :global(html.mobile) .items {
    gap: 12px;
  }
  .edge {
    position: absolute;
    top: 14px;
    bottom: 42px;
    z-index: 4;
    width: calc(var(--gutter) + 8px);
    display: grid;
    place-items: center;
    color: var(--snow);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--t-med) var(--ease-out);
  }
  .tall .edge,
  .ranked .edge {
    bottom: 16px;
  }
  .edge.back {
    left: 0;
    background: linear-gradient(to right, rgba(13, 16, 25, 0.92), transparent);
  }
  .edge.fwd {
    right: 0;
    background: linear-gradient(to left, rgba(13, 16, 25, 0.92), transparent);
  }
  .track:hover .edge.on {
    opacity: 1;
    pointer-events: auto;
  }
  .edge :global(svg) {
    /* Also over a pale poster. */
    filter: drop-shadow(0 1px 6px rgba(0, 0, 0, 0.7));
    transition: transform var(--t-fast) var(--ease-out);
  }
  .edge:hover :global(svg) {
    transform: scale(1.18);
  }
</style>
