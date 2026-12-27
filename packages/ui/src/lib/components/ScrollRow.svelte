<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "#lib/i18n/index.svelte.ts";
  import Icon from "./Icon.svelte";

  /**
   * One line of choices that may be longer than the screen: the ends fade where there is more,
   * a mouse gets arrows, and the choice that is on (`aria-pressed`) is brought into view.
   * `--gap` is the space between two of them.
   */
  let { label, current, children }: { label: string; current?: string; children: Snippet } = $props();

  let scroller: HTMLElement;
  let back = $state(false);
  let more = $state(false);

  function measure() {
    if (!scroller) return;
    back = scroller.scrollLeft > 4;
    more = scroller.scrollLeft + scroller.clientWidth < scroller.scrollWidth - 4;
  }

  $effect(() => {
    const ro = new ResizeObserver(measure);
    ro.observe(scroller);
    const mo = new MutationObserver(measure);
    mo.observe(scroller, { childList: true });
    measure();
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  });

  // Picked elsewhere (a "See all" link, coming back): the choice may start out of sight.
  $effect(() => {
    void current;
    const on = scroller.querySelector<HTMLElement>('[aria-pressed="true"]');
    if (!on) return;
    const left = on.offsetLeft - scroller.offsetLeft;
    if (left < scroller.scrollLeft + 40 || left + on.offsetWidth > scroller.scrollLeft + scroller.clientWidth - 40)
      scroller.scrollTo({ left: left - scroller.clientWidth / 2 + on.offsetWidth / 2 });
  });

  const page = (dir: number) => scroller.scrollBy({ left: dir * (scroller.clientWidth - 120) });
</script>

<div class="row" class:back class:more>
  <!-- The keyboard reaches every choice by itself: the arrows are the mouse's. -->
  <button class="edge prev" onclick={() => page(-1)} aria-label={t("common.previous")} tabindex="-1" disabled={!back}><Icon name="left" size={18} /></button>
  <div class="line scroll-x" role="group" aria-label={label} bind:this={scroller} onscroll={measure}>
    {@render children()}
  </div>
  <button class="edge next" onclick={() => page(1)} aria-label={t("common.next")} tabindex="-1" disabled={!more}><Icon name="right" size={18} /></button>
</div>

<style>
  .row {
    position: relative;
    --l: 0px;
    --r: 0px;
  }
  .row.back {
    --l: 56px;
  }
  .row.more {
    --r: 56px;
  }
  .line {
    display: flex;
    gap: var(--gap, 8px);
    /* Room for the focus ring, which scrolling would clip. */
    margin: -5px;
    padding: 5px;
    scroll-padding: 0 60px;
    mask-image: linear-gradient(to right, transparent, #000 var(--l), #000 calc(100% - var(--r)), transparent);
  }
  .edge {
    position: absolute;
    top: 50%;
    z-index: 1;
    display: none;
    place-items: center;
    width: 32px;
    height: 32px;
    margin-top: -16px;
    border-radius: 50%;
    background: var(--ink-4);
    transition:
      opacity var(--t-fast),
      background var(--t-fast);
  }
  .edge:hover {
    background: #343b50;
  }
  .prev {
    left: 0;
  }
  .next {
    right: 0;
  }
  .edge:disabled {
    opacity: 0;
    pointer-events: none;
  }
  @media (hover: hover) and (pointer: fine) {
    .edge {
      display: grid;
    }
  }
</style>
