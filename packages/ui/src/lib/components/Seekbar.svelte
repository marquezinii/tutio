<script lang="ts">
  // The player's timeline, Netflix/YouTube-style: the watched part is filled, what is already
  // loaded shows lighter, hovering shows the time under the pointer, and dragging previews the
  // spot and seeks once on release (the knob no longer jumps back while the player catches up).
  // The parts Tutio knows (intro, credits, a scene after them) are drawn lighter, the bar is cut
  // where they and the chapters begin, and the time under the pointer comes with the place's name.
  import { untrack } from "svelte";
  import { formatTime } from "#lib/playback.svelte.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { onDevice } from "#lib/pageStorage.ts";
  import { cutMask, cuts, placeAt, tellPlace } from "#lib/player/timeline.ts";
  import type { Chapter, SkipSegment } from "#lib/types.ts";

  let {
    time,
    duration,
    paused = false,
    buffered = 0,
    parts = [],
    chapters = [],
    onseek,
  }: {
    time: number;
    duration: number;
    paused?: boolean;
    buffered?: number;
    parts?: SkipSegment[];
    chapters?: Chapter[];
    onseek: (secs: number) => void;
  } = $props();

  let track: HTMLDivElement;
  let hover = $state<number | null>(null);
  let hoverX = $state(0);
  let drag = $state<number | null>(null);
  // Where the last seek went, shown until the player reports a position near it.
  let pending = $state<{ at: number; since: number } | null>(null);
  let remaining = $state(onDevice.get("tutio.timeTotal") !== "1");

  const known = $derived(duration > 0);
  const shown = $derived.by(() => {
    if (drag != null) return drag;
    if (pending && (Math.abs(time - pending.at) > 3 && Date.now() - pending.since < 4000)) return pending.at;
    return time;
  });
  // What a screen reader is told, which isn't every second of a film running under the focus.
  let focused = $state(false);
  let told = $state(0);
  let seen = 0;
  $effect(() => {
    const now = shown;
    const quiet = focused && !paused && drag == null;
    told = tellPlace({ told: untrack(() => told), seen, now, quiet });
    seen = now;
  });
  const pct = (s: number) => (known ? Math.min(100, Math.max(0, (s / duration) * 100)) : 0);

  function at(e: PointerEvent): number {
    const r = track.getBoundingClientRect();
    const x = Math.min(r.width, Math.max(0, e.clientX - r.left));
    hoverX = x;
    return (x / r.width) * duration;
  }
  function down(e: PointerEvent) {
    if (!known || e.button > 0) return;
    track.setPointerCapture(e.pointerId);
    drag = at(e);
    e.preventDefault();
  }
  function move(e: PointerEvent) {
    if (!known) return;
    const s = at(e);
    if (drag != null) drag = s;
    else if (e.pointerType === "mouse") hover = s;
  }
  function up(e: PointerEvent) {
    if (drag == null) return;
    const s = Math.min(Math.max(0, drag), Math.max(0, duration - 1));
    drag = null;
    if (track.hasPointerCapture(e.pointerId)) track.releasePointerCapture(e.pointerId);
    pending = { at: s, since: Date.now() };
    onseek(s);
  }
  function toggleClock() {
    remaining = !remaining;
    onDevice.set("tutio.timeTotal", remaining ? "0" : "1");
  }
  const tip = $derived(drag ?? hover);

  let width = $state(0);
  const mask = $derived(cutMask(cuts({ parts, chapters, duration, width })));
  const place = $derived(tip == null ? null : placeAt(tip, parts, chapters));
  const placeName = $derived(place && ("part" in place ? t(`player.part.${place.part}`) : place.chapter));
  // A long name at either end of the bar goes no further than the clocks beside it.
  const BESIDE = 56;
  let tipWidth = $state(0);
  const tipX = $derived(Math.max(tipWidth / 2 - BESIDE, Math.min(width + BESIDE - tipWidth / 2, hoverX)));
</script>

<div class="seekbar" class:active={drag != null}>
  <span class="clock">{formatTime(shown)}</span>
  <!-- Reachable by Tab; arrow keys and J/L are handled by the player page for the whole screen. -->
  <div
    class="track"
    bind:this={track}
    bind:clientWidth={width}
    role="slider"
    tabindex="0"
    aria-label={t("player.position")}
    aria-valuemin={0}
    aria-valuemax={Math.round(duration)}
    aria-valuenow={Math.round(told)}
    aria-valuetext={`${formatTime(told)} / ${formatTime(duration)}`}
    onfocus={() => (focused = true)}
    onblur={() => (focused = false)}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={() => (drag = null)}
    onpointerleave={() => (hover = null)}
  >
    <div class="rail" style:mask-image={mask} style:-webkit-mask-image={mask}>
      <div class="loaded" style:width="{pct(buffered)}%"></div>
      {#each parts as part (part.start)}
        <div class="part" aria-hidden="true" data-part={part.kind} style:left="{pct(part.start)}%" style:width="{pct(part.end) - pct(part.start)}%"></div>
      {/each}
      <div class="played" style:width="{pct(shown)}%"></div>
      {#if hover != null && drag == null}<div class="ghost" style:width="{pct(hover)}%"></div>{/if}
    </div>
    <div class="knob" style:left="{pct(shown)}%"></div>
    {#if tip != null && known}
      <div class="tip" style:left="{tipX}px" bind:offsetWidth={tipWidth}>
        {#if placeName}<span class="place">{placeName}</span>{/if}<span>{formatTime(tip)}</span>
      </div>
    {/if}
  </div>
  <button class="clock end" onclick={toggleClock} title={t(remaining ? "player.showTotal" : "player.showRemaining")}>
    {remaining && known ? `-${formatTime(Math.max(0, duration - shown))}` : formatTime(duration)}
  </button>
</div>

<style>
  .track:focus-visible {
    outline: 2px solid var(--snow);
    outline-offset: 4px;
    border-radius: 4px;
  }
  .seekbar {
    display: flex;
    align-items: center;
    gap: 14px;
    font-variant-numeric: tabular-nums;
    font-size: 13px;
    /* From the player's page, for all the lesser text over the film. */
    color: var(--over-film);
  }
  .clock {
    min-width: 52px;
    text-align: right;
  }
  .clock.end {
    text-align: left;
    padding: 4px 6px;
    margin: -4px -6px;
    border-radius: 6px;
    color: inherit;
    font: inherit;
  }
  .clock.end:hover {
    color: var(--snow);
  }
  .track {
    position: relative;
    flex: 1;
    height: 26px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    outline: none;
  }
  .rail {
    position: relative;
    width: 100%;
    height: 4px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.2);
    overflow: hidden;
    transition: height var(--t-fast) var(--ease-out);
  }
  .rail > div {
    position: absolute;
    inset: 0 auto 0 0;
  }
  .loaded {
    background: rgba(255, 255, 255, 0.32);
  }
  .part {
    background: rgba(255, 255, 255, 0.26);
  }
  .ghost {
    background: rgba(255, 255, 255, 0.22);
  }
  .played {
    background: var(--snow);
  }
  .knob {
    position: absolute;
    top: 50%;
    width: 14px;
    height: 14px;
    margin-left: -7px;
    margin-top: -7px;
    border-radius: 50%;
    background: var(--snow);
    box-shadow: 0 1px 6px rgba(0, 0, 0, 0.5);
    transform: scale(0);
    transition: transform var(--t-fast) var(--ease-out);
    pointer-events: none;
  }
  .track:hover .rail,
  .active .rail {
    height: 7px;
  }
  .track:hover .knob,
  .active .knob {
    transform: scale(1);
  }
  .active .knob {
    transform: scale(1.25);
  }
  .tip {
    position: absolute;
    bottom: 28px;
    transform: translateX(-50%);
    /* One line: "Skip credits" is right above the end of the bar. */
    display: flex;
    gap: 8px;
    padding: 4px 8px;
    border-radius: 6px;
    background: rgba(13, 16, 25, 0.92);
    color: var(--snow);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    pointer-events: none;
  }
  .place {
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--slate-2);
  }
  /* Phones: a fatter rail and a knob that is always there to grab. */
  :global(html.mobile) .track {
    height: 34px;
  }
  :global(html.mobile) .rail {
    height: 5px;
  }
  :global(html.mobile) .knob {
    transform: scale(1.1);
  }
  :global(html.mobile) .active .rail {
    height: 8px;
  }
  :global(html.mobile) .clock {
    min-width: 44px;
    font-size: 12px;
  }
  /* A Windows contrast theme paints every background alike: how far the film is would not show. */
  @media (forced-colors: active) {
    .rail,
    .knob {
      forced-color-adjust: none;
    }
    .rail {
      height: 7px;
      background: Canvas;
    }
    .loaded,
    .ghost {
      background: none;
    }
    .part {
      background: GrayText;
    }
    .rail > .played {
      background: Highlight;
    }
    .knob {
      background: CanvasText;
    }
    .track:focus-visible .knob {
      transform: scale(1);
    }
  }
</style>
