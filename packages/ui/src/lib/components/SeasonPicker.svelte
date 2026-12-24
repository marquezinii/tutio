<script lang="ts">
  // Which season a list of episodes shows: one button with its name, which opens the list of all
  // of them with the year, how long each is and how much of it is seen (or the day it comes).
  // With a single season (or an add-on that numbers none) it is only the heading.
  import { tick } from "svelte";
  import { menuKey, modal } from "#lib/a11y.ts";
  import { closeOnBack } from "#lib/back.ts";
  import type { SeasonSummary } from "#lib/episodes.ts";
  import { formatDate, t, tn } from "#lib/i18n/index.svelte.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import Icon from "./Icon.svelte";

  let {
    seasons,
    season,
    onpick,
    cover = false,
    open = $bindable(false),
  }: {
    /** In watching order (`seasonSummaries`). */
    seasons: SeasonSummary[];
    /** The one being shown. */
    season: number | null;
    onpick: (season: number) => void;
    /** Inside a small panel (the player's): the list covers it below its header, on every screen. */
    cover?: boolean;
    open?: boolean;
  } = $props();

  // Over the page it is a box under the button; on a phone, a sheet from the bottom.
  const sheet = $derived(!cover && layout.mobile);

  let button = $state<HTMLButtonElement>();
  let list = $state<HTMLElement>();

  function label(s: number | null) {
    if (s !== null && s > 0) return t("detail.season", { n: s });
    // Season 0 holds the extras, or every episode when the add-on numbers no seasons.
    return s === 0 && seasons.length > 1 ? t("detail.extras") : t("detail.episodes");
  }

  const allSeen = (s: SeasonSummary) => s.seen >= s.total;
  /** "13 episodes", "3 of 13 seen" once it was started, or the day a season still to come does. */
  const count = (s: SeasonSummary) =>
    s.soon && s.from
      ? t("player.comingOn", { date: formatDate(s.from, { day: "numeric", month: "short", year: "numeric" }) })
      : s.seen && !allSeen(s)
        ? t("detail.seasonSeen", { seen: s.seen, n: s.total })
        : tn("detail.episodeCount", s.total);
  /** "2008", or "2019–2020": which season is which, for someone who remembers when. Extras span them all. */
  function years(s: SeasonSummary) {
    if (s.season < 1 || s.soon || !s.from || !s.to) return "";
    const [from, to] = [s.from, s.to].map((d) => formatDate(d, { year: "numeric" }));
    return from === to ? from : `${from}–${to}`;
  }
  /** Once something is seen, every row keeps the room of its mark, so the counts line up. */
  const marks = $derived(seasons.some((s) => s.seen));

  /** Closes the list; the keyboard goes back to its button. */
  export function close() {
    open = false;
    pull = 0;
    button?.focus({ preventScroll: true });
  }

  function pick(s: number) {
    close();
    onpick(s);
  }

  // The box stays between the top bar and the window's edge: above the button when there is
  // more room there, scrolling inside when the seasons don't fit.
  const GAP = 8;
  /** The box's own padding above its first row. */
  const EDGE = 6;
  let up = $state(false);
  let room = $state<number | null>(null);
  function place() {
    if (!list || !button || sheet || cover) return;
    const at = button.getBoundingClientRect();
    const bar = document.querySelector("header.bar")?.getBoundingClientRect().bottom ?? 0;
    const below = window.innerHeight - at.bottom - 2 * GAP;
    const above = at.top - bar - 2 * GAP;
    up = below < Math.min(list.scrollHeight, 320) && above > below;
    const space = Math.min(440, up ? above : below);
    const row = list.querySelector("button")?.offsetHeight ?? 0;
    // A longer list ends in the middle of a row: what is cut says there is more below.
    const whole = list.scrollHeight <= space || !row || space < 3 * row;
    room = whole ? space : (Math.floor((space - EDGE) / row - 0.5) + 0.5) * row + EDGE;
  }

  // The phone's sheet goes away pulled down by its head, as sheets do there.
  let card = $state<HTMLElement>();
  let pull = $state(0);
  let grabbed = $state<{ y: number; at: number } | null>(null);
  let leaving = $state(false);
  function grab(e: PointerEvent) {
    if (!e.isPrimary || leaving || (e.target as HTMLElement).closest("button")) return;
    grabbed = { y: e.clientY, at: e.timeStamp };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function drag(e: PointerEvent) {
    if (grabbed) pull = Math.max(0, e.clientY - grabbed.y);
  }
  function release(e: PointerEvent) {
    if (!grabbed) return;
    const speed = pull / Math.max(1, e.timeStamp - grabbed.at);
    grabbed = null;
    // Far enough, or a flick.
    if (e.type === "pointerup" && card && (pull > card.offsetHeight / 4 || (pull > 24 && speed > 0.5))) {
      leaving = true;
      pull = card.offsetHeight;
      setTimeout(() => {
        leaving = false;
        close();
      }, 180);
    } else pull = 0;
  }

  /** Just opened: the season being shown is in the middle of the list, and has the keyboard. */
  function opened(node: HTMLElement) {
    place();
    tick().then(() => {
      const on = node.querySelector<HTMLElement>('[aria-checked="true"]') ?? node.querySelector<HTMLElement>("button");
      if (!on) return;
      node.scrollTop = on.offsetTop - (node.clientHeight - on.offsetHeight) / 2;
      on.focus({ preventScroll: true });
    });
  }

  /**
   * The open list's keys. A listener of its own, not `onkeydown`: Svelte hands those out from
   * the page's root, after the player's panel around this one has already acted on the key (Esc
   * would close both).
   */
  function keys(node: HTMLElement) {
    const onKey = (e: KeyboardEvent) => {
      if (!open) {
        // In a panel, Down walks on to the episodes.
        if (e.key !== "ArrowDown" || cover || e.target !== button) return;
        open = true;
      } else if (!list || (!menuKey(e, list, close) && e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
      e.preventDefault();
      e.stopPropagation();
    };
    node.addEventListener("keydown", onKey);
    return { destroy: () => node.removeEventListener("keydown", onKey) };
  }

  // The phone's Back closes the sheet, not the title's page (as the list picker does). In the
  // player, Back belongs to the player, which asks the panel around this one (`close`).
  $effect(() => {
    if (open && !cover) return closeOnBack(() => close());
  });
</script>

<svelte:window onresize={() => open && place()} />

{#snippet choices()}
  <div
    class="list"
    class:up
    style:max-height={room !== null && !sheet && !cover ? `${room}px` : undefined}
    role="menu"
    aria-label={t("detail.seasons")}
    tabindex="-1"
    bind:this={list}
    use:opened
  >
    {#each seasons as s (s.season)}
      <!-- Extras aren't one more season. -->
      {#if s.season < 1}<div class="line" role="separator"></div>{/if}
      <button
        role="menuitemradio"
        class:soon={s.soon}
        aria-checked={s.season === season}
        aria-label={[label(s.season), years(s), count(s), allSeen(s) ? t("detail.seasonAllSeen") : ""].filter(Boolean).join(", ")}
        tabindex="-1"
        onclick={() => pick(s.season)}
      >
        <span class="name">{label(s.season)}</span>
        <span class="years">{years(s)}</span>
        <span class="count">{count(s)}</span>
        {#if allSeen(s)}
          <span class="mark check" title={t("detail.seasonAllSeen")}><Icon name="check" size={13} /></span>
        {:else if s.seen}
          <span class="mark ring" style:--seen="{(s.seen / s.total) * 100}%"></span>
        {:else if marks}
          <span class="mark"></span>
        {/if}
      </button>
    {/each}
  </div>
{/snippet}

<!-- Tab leaving the list closes it, so it never stays open behind the focus. -->
<div
  class="season-picker"
  class:cover
  use:keys
  onfocusout={(e) => {
    const to = e.relatedTarget as Node | null;
    if (to && !e.currentTarget.contains(to)) open = false;
  }}
>
  <h2>
    {#if seasons.length > 1}
      <button
        class="trigger"
        data-season-button
        aria-haspopup={sheet ? "dialog" : "menu"}
        aria-expanded={open}
        bind:this={button}
        onclick={() => (open ? close() : (open = true))}
      >
        {label(season)}
        <span class="chevron" class:open><Icon name="right" size={16} /></span>
      </button>
    {:else}
      {label(season)}
    {/if}
  </h2>

  {#if open && seasons.length > 1}
    {#if sheet}
      <div class="sheet" role="dialog" aria-modal="true" aria-label={t("detail.seasons")} tabindex="-1" use:modal={{ onEscape: close }}>
        <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
        <div class="dim" class:leaving onclick={close}></div>
        <div class="card" class:grabbed={!!grabbed} style:translate={pull ? `0 ${pull}px` : undefined} bind:this={card}>
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="card-head" onpointerdown={grab} onpointermove={drag} onpointerup={release} onpointercancel={release}>
            <span>{t("detail.seasons")}</span>
            <button class="icon-btn" onclick={close} aria-label={t("win.close")}><Icon name="close" size={20} /></button>
          </div>
          {@render choices()}
        </div>
      </div>
    {:else}
      {#if !cover}
        <!-- A click beside the box only closes it: it doesn't also play the episode under it. -->
        <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
        <div class="outside" onclick={close}></div>
      {/if}
      {@render choices()}
    {/if}
  {/if}
</div>

<style>
  .season-picker {
    position: relative;
    flex: none;
  }
  h2 {
    font-size: 22px;
    letter-spacing: 0;
    /* The display font's space is thin: "Season 1" read as one word. */
    word-spacing: 0.12em;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    height: 44px;
    padding: 0 14px 0 20px;
    border-radius: 999px;
    background: var(--ink-3);
    font: inherit;
    font-size: 18px;
    word-spacing: inherit;
    white-space: nowrap;
    transition:
      background var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .trigger:hover,
  .trigger[aria-expanded="true"] {
    background: var(--ink-4);
  }
  .trigger:active {
    transform: scale(0.97);
    transition-duration: 60ms;
  }
  .chevron {
    display: grid;
    color: var(--slate-2);
    rotate: 90deg;
    transition: rotate var(--t-fast) var(--ease-out);
  }
  .chevron.open {
    rotate: -90deg;
  }

  /* --- the list --- */
  .outside {
    position: fixed;
    inset: 0;
    z-index: 19;
  }
  .list {
    position: absolute;
    z-index: 20;
    top: calc(100% + 8px);
    left: 0;
    /* As wide as its longest row ("Coming Jan 13, 2027"), within reason. */
    width: max-content;
    min-width: min(340px, calc(100vw - 2 * var(--gutter)));
    max-width: min(440px, calc(100vw - 2 * var(--gutter)));
    padding: 6px;
    overflow-y: auto;
    overscroll-behavior: contain;
    border: 1px solid var(--line);
    border-radius: var(--radius-m);
    background: var(--ink-2);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.55);
    scrollbar-width: thin;
    scrollbar-color: rgba(245, 245, 245, 0.22) transparent;
    outline: none;
    animation: drop 140ms var(--ease-out) both;
  }
  .list.up {
    top: auto;
    bottom: calc(100% + 8px);
  }
  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  .list button {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 42px;
    padding: 0 12px 0 16px;
    border-radius: var(--radius-s);
    text-align: left;
    transition: background var(--t-fast);
  }
  .list button:hover {
    background: rgba(245, 245, 245, 0.07);
  }
  .list button:focus-visible {
    outline-offset: -2px;
  }
  .name {
    color: var(--snow);
    font-size: 14.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  .soon .name {
    color: var(--slate-2);
  }
  .years,
  .count {
    color: var(--slate);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .years {
    flex: 1;
  }
  .line {
    height: 1px;
    margin: 6px 10px;
    background: var(--line);
  }
  /* How much of it is seen, in a column of its own: a ring that fills, then the same mark a
     seen episode has. */
  .mark {
    flex: none;
    width: 18px;
    height: 18px;
    border-radius: 50%;
  }
  .ring {
    background: conic-gradient(var(--snow) var(--seen), rgba(245, 245, 245, 0.2) 0);
    mask: radial-gradient(closest-side, transparent 66%, #000 70%);
  }
  .check {
    display: grid;
    place-items: center;
    background: var(--snow);
    color: var(--ink);
  }
  .list button[aria-checked="true"] {
    background: rgba(245, 245, 245, 0.1);
  }
  .list button[aria-checked="true"]::before {
    content: "";
    position: absolute;
    left: 5px;
    width: 3px;
    height: 18px;
    border-radius: 3px;
    background: var(--snow);
  }
  .list button[aria-checked="true"] .name {
    font-weight: 700;
  }
  .list button[aria-checked="true"] :is(.years, .count) {
    color: var(--slate-2);
  }

  /* --- phone: a sheet from the bottom --- */
  .sheet {
    position: fixed;
    inset: 0;
    /* Over the bottom bar (50), under a toast (60). */
    z-index: 55;
    display: flex;
    align-items: flex-end;
    justify-content: center;
  }
  .sheet:focus {
    outline: none;
  }
  .dim {
    position: absolute;
    inset: 0;
    background: rgba(5, 7, 12, 0.62);
    transition: opacity 180ms ease;
    animation: dim 200ms ease backwards;
  }
  .dim.leaving {
    opacity: 0;
  }
  @keyframes dim {
    from {
      opacity: 0;
    }
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(560px, 100%);
    max-height: min(580px, 78%);
    padding: 0 var(--safe-right) 0 var(--safe-left);
    border-radius: var(--radius-l) var(--radius-l) 0 0;
    background: var(--ink-2);
    box-shadow: 0 -18px 48px rgba(0, 0, 0, 0.5);
    transition: translate 180ms var(--ease-out);
    animation: rise 260ms var(--ease-out) both;
  }
  .card.grabbed {
    transition: none;
  }
  @keyframes rise {
    from {
      transform: translateY(100%);
    }
  }
  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    position: relative;
    padding: 18px 8px 4px 24px;
    touch-action: none;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
  }
  .card-head::before {
    content: "";
    position: absolute;
    top: 8px;
    left: calc(50% - 18px);
    width: 36px;
    height: 4px;
    border-radius: 4px;
    background: rgba(245, 245, 245, 0.24);
  }
  .card-head .icon-btn {
    width: 44px;
    height: 44px;
    color: var(--slate-2);
  }
  .card .list {
    position: relative;
    top: auto;
    width: auto;
    min-width: 0;
    max-width: none;
    min-height: 0;
    /* A longer list ends in the middle of a row here too. */
    max-height: calc(9.5 * 52px);
    /* The last row clears the phone's gesture bar; the ones passing under it don't stop short. */
    padding: 0 8px calc(12px + var(--safe-bottom));
    border: 0;
    border-radius: 0;
    background: none;
    box-shadow: none;
    animation: none;
  }
  .card .list button {
    min-height: 52px;
  }
  .card .name {
    font-size: 16px;
  }
  .card :is(.years, .count) {
    font-size: 13.5px;
  }
  /* On a narrow phone the day a season comes takes two lines. */
  .card .soon .count {
    text-align: right;
    text-wrap: balance;
    white-space: normal;
  }
  @media (max-width: 345px) {
    .card .list button {
      gap: 6px;
      padding: 0 8px 0 14px;
    }
    .card .name {
      font-size: 15px;
    }
    .card :is(.years, .count) {
      font-size: 12.5px;
    }
  }
  /* The page behind keeps still. */
  :global(html:has(.season-picker .sheet)) {
    overflow: hidden;
  }

  /* --- inside a panel: over its episodes, down to its lower edge --- */
  .cover {
    position: static;
  }
  .cover h2 {
    font-size: 18px;
  }
  .cover .trigger {
    height: 36px;
    margin-left: -8px;
    padding: 0 10px 0 14px;
    gap: 6px;
    background: rgba(255, 255, 255, 0.1);
    font-size: 16px;
  }
  .cover .trigger:hover,
  .cover .trigger[aria-expanded="true"] {
    background: rgba(255, 255, 255, 0.18);
  }
  .cover .list {
    top: var(--cover-top, 0);
    bottom: 0;
    width: 100%;
    max-width: none;
    padding: 0 12px 12px;
    border: 0;
    border-radius: 0;
    background: #141824;
    box-shadow: none;
  }
  :global(html.mobile) .cover .trigger {
    height: 44px;
  }
  :global(html.mobile) .cover .list button {
    min-height: 44px;
  }
</style>
