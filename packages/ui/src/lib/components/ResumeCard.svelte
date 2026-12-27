<script lang="ts">
  import { formatDate, t } from "#lib/i18n/index.svelte.ts";
  import type { Progress, Video } from "#lib/types.ts";
  import { episodeLabel, leftText, resume } from "#lib/playback.svelte.ts";
  import Icon from "./Icon.svelte";
  import { ART_RETRY_MS, artCandidates, cardBackground } from "#lib/ui.svelte.ts";
  import { localized, onVisible, request } from "#lib/localize.svelte.ts";
  import { hasNewEpisode } from "#lib/newEpisodes.svelte.ts";
  import { onBack } from "#lib/net.svelte.ts";
  import { api } from "#lib/api.ts";
  import { upcoming } from "#lib/episodes.ts";
  import { now } from "#lib/today.svelte.ts";

  let { item, onremove }: { item: Progress; onremove?: () => void } = $props();
  const titled = $derived({ type: item.metaType, id: item.metaId });
  const name = $derived(localized(titled)?.name ?? item.name);
  let failed = $state(false);

  const pct = $derived(Math.min(100, (item.positionSecs / item.durationSecs) * 100));
  const left = $derived(Math.max(0, item.durationSecs - item.positionSecs));
  const episode = $derived(episodeLabel(item.videoId));
  // Queued by the player after the previous episode ended: nothing watched yet.
  const upNext = $derived(item.positionSecs <= 0);
  // A queued episode may only be announced: the card says when it comes and opens the title's
  // page instead of searching for it (R-LIB-5).
  let queued = $state.raw<Video | null>(null);
  const comes = $derived(queued && upcoming(queued, now()) ? (queued.released ?? null) : null);
  $effect(() => {
    const { metaType, metaId, videoId } = item;
    queued = null;
    if (!upNext || videoId === metaId) return;
    let stale = false;
    api
      .meta(metaType, metaId)
      .then((m) => {
        if (!stale) queued = m.videos.find((x) => x.id === videoId) ?? null;
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });
  // The wide background first; the poster when the title has none (or it never loads). No picture
  // is asked for before the card's size is known, which is before it is first drawn.
  let card: HTMLElement;
  let width = $state<number | null>(null);
  $effect(() => {
    width = card.clientWidth;
  });
  const wide = $derived(artCandidates(cardBackground(item.background, width ?? 0)));
  const sources = $derived(width === null ? [] : [...wide, ...artCandidates(item.poster, item.metaId)]);
  let attempt = $state(0);
  // Between one address and the next, the browser would draw its broken picture.
  let broken = $state(false);
  const art = $derived(sources[attempt]);
  const isPoster = $derived(attempt >= wide.length);
  function retry() {
    broken = true;
    if (attempt + 1 < sources.length) setTimeout(() => attempt++, ART_RETRY_MS);
    else failed = true;
  }
  onBack(() => {
    if (failed) [attempt, failed] = [0, false];
  });
  const href = $derived(
    `/detail/${encodeURIComponent(item.metaType)}/${encodeURIComponent(item.metaId)}?video=${encodeURIComponent(item.videoId)}`,
  );
</script>

<div class="wrap" use:onVisible={() => request(titled)}>
<a
  bind:this={card}
  class="card"
  {href}
  title={name}
  onclick={(e) => {
    // Netflix-style: one click resumes; without a saved source it opens the title page.
    if (!comes && resume(item)) e.preventDefault();
  }}
>
  <div class="art">
    {#if art && !failed}
      <img src={art} alt="" loading="lazy" decoding="async" class:poster={isPoster} class:broken onload={() => (broken = false)} onerror={retry} />
    {/if}
    <div class="shade"></div>
    {#if hasNewEpisode(item.metaId)}<span class="new-ep">{t("badge.newEpisode")}</span>{/if}
    <div class="play"><Icon name="tplay" size={22} fill /></div>
    <div class="meta">
      <span class="title">{name}</span>
      <span class="sub">{#if episode}<b>{episode}</b>{/if}{comes ? t("player.comingOn", { date: formatDate(comes, { day: "numeric", month: "short", year: "numeric" }) }) : upNext ? t("resume.upNext") : t("resume.left", { time: leftText(left) })}</span>
    </div>
    {#if !upNext}<div class="bar"><div style:transform={`scaleX(${pct / 100})`}></div></div>{/if}
  </div>
</a>
<!-- The card plays at once: with a mouse, this is the way to the title's page. -->
<a class="corner about" {href} aria-label={t("resume.aboutNamed", { name })} title={t("resume.about")}><Icon name="info" size={16} /></a>
{#if onremove}
  <button class="corner remove" onclick={onremove} aria-label={t("resume.remove", { name })} title={t("resume.removeShort")}>
    <Icon name="close" size={14} />
  </button>
{/if}
</div>

<style>
  .broken {
    visibility: hidden;
  }
  /* A new episode is out since it was last watched (R-DESC-2): part of the link's name. */
  .new-ep {
    position: absolute;
    top: 8px;
    left: 8px;
    z-index: 2;
    padding: 3px 8px;
    border-radius: 999px;
    background: var(--snow);
    color: var(--ink);
    font-size: 11px;
    font-weight: 700;
    line-height: 1.2;
    white-space: nowrap;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.45);
  }
  .wrap {
    position: relative;
    flex: 0 0 auto;
  }
  .corner {
    position: absolute;
    top: 8px;
    right: 8px;
    z-index: 5;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: rgba(13, 16, 25, 0.7);
    backdrop-filter: blur(8px);
    opacity: 0;
    transition:
      opacity var(--t-fast),
      background var(--t-fast);
  }
  .about {
    right: 44px;
  }
  .about:last-child {
    right: 8px;
  }
  .wrap:hover .corner,
  .corner:focus-visible {
    opacity: 1;
  }
  /* No hover on touch screens: shown, so it isn't removed by an unseen tap near the corner. */
  @media (hover: none) {
    .remove {
      opacity: 0.85;
    }
    .about {
      display: none;
    }
  }
  .corner:hover {
    background: var(--snow);
    color: var(--ink);
  }
  .card {
    width: calc(var(--poster-w) * 1.78);
    flex: 0 0 auto;
    display: block;
    outline: none;
  }
  /* Wide enough for most names, and for a part of the next one to show. */
  :global(html.mobile) .card {
    width: calc(var(--poster-w) * 2.05);
  }
  .art {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
    transition: transform var(--t-med) var(--ease-out);
  }
  .art::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 3;
    border-radius: inherit;
    box-shadow:
      inset 0 0 0 2px rgba(245, 245, 245, 0.9),
      0 18px 40px rgba(0, 0, 0, 0.55);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  .card:hover .art,
  .card:focus-visible .art {
    transform: scale(1.04);
  }
  .card:hover .art::before,
  .card:focus-visible .art::before {
    opacity: 1;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  img.poster {
    object-position: center 25%;
  }
  .shade {
    position: absolute;
    inset: 0;
    background: linear-gradient(to top, rgba(8, 10, 16, 0.92) 0%, rgba(8, 10, 16, 0.35) 45%, transparent 70%);
  }
  .play {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 52px;
    height: 52px;
    margin: -26px 0 0 -26px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    padding-left: 3px;
    color: var(--ink);
    background: rgba(245, 245, 245, 0.92);
    opacity: 0;
    transform: scale(0.85);
    transition:
      opacity var(--t-med) var(--ease-out),
      transform var(--t-med) var(--ease-out);
  }
  .card:hover .play,
  .card:focus-visible .play {
    opacity: 1;
    transform: scale(1);
  }
  /* Touch screens: always there (no hover to reveal it), smaller and see-through. */
  @media (hover: none) {
    .play {
      width: 42px;
      height: 42px;
      margin: -28px 0 0 -21px;
      color: var(--snow);
      background: rgba(13, 16, 25, 0.5);
      box-shadow: inset 0 0 0 1.5px rgba(245, 245, 245, 0.85);
      opacity: 1;
      transform: none;
    }
  }
  .meta {
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 18px;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .title {
    font-family: var(--font-display);
    font-size: 16px;
    font-weight: 650;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    font-size: 12.5px;
    color: var(--slate-2);
  }
  .sub b {
    font-weight: 650;
    color: var(--snow);
    margin-right: 10px;
  }
  :global(html.mobile) .title {
    font-size: 14px;
  }
  :global(html.mobile) .meta {
    left: 10px;
    right: 54px;
    bottom: 15px;
  }
  /* The small card has no room in the middle: the sign sits beside the name, never over it. */
  :global(html.mobile) .play {
    top: auto;
    left: auto;
    right: 10px;
    bottom: 16px;
    width: 34px;
    height: 34px;
    margin: 0;
  }
  :global(html.mobile) .play :global(svg) {
    width: 17px;
    height: 17px;
  }
  :global(html.mobile) .bar {
    left: 10px;
    right: 10px;
    bottom: 7px;
  }
  .bar {
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 9px;
    height: 3px;
    border-radius: 3px;
    background: rgba(245, 245, 245, 0.25);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--snow);
    transform-origin: left;
  }
  @media (forced-colors: active) {
    .bar {
      height: 5px;
      border: 1px solid CanvasText;
    }
    .bar div {
      background: Highlight;
    }
  }
</style>
