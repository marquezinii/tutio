<script lang="ts">
  import type { MetaPreview } from "#lib/types.ts";
  import Icon from "./Icon.svelte";
  import SeenCheck from "./SeenCheck.svelte";
  import { ART_RETRY_MS, artCandidates } from "#lib/ui.svelte.ts";
  import { HOLD_MS, localized, onVisible, request } from "#lib/localize.svelte.ts";
  import { hasNewEpisode } from "#lib/newEpisodes.svelte.ts";
  import { showsSeen } from "#lib/seenTitles.svelte.ts";
  import { onBack } from "#lib/net.svelte.ts";
  import { locale, t } from "#lib/i18n/index.svelte.ts";

  let {
    meta,
    current = false,
    about,
  }: {
    meta: MetaPreview;
    /** The title whose page this is: shown among others, and no link. */
    current?: boolean;
    /** The id of the element that says more about it here (its place in a saga). */
    about?: string;
  } = $props();
  let loaded = $state(false);
  let failed = $state(false);
  let attempt = $state(0);
  // In the app's language when there is an official version; the add-on's poster stays as the
  // fallback. The art waits a moment for the answer so it doesn't switch under the eyes.
  const loc = $derived(localized(meta));
  /** The language it stopped waiting for. */
  let gaveUp = $state("");
  // The loading shimmer only once the card is near the screen: a row's cards past its edge
  // wait there for a scroll, and an endless animation each kept the page drawing frames.
  let seen = $state(false);
  const hold = $derived(loc === undefined && gaveUp !== locale());
  const sources = $derived([...(loc?.poster ? [loc.poster] : []), ...artCandidates(meta.poster, meta.id)]);
  const name = $derived(loc?.name ?? meta.name);
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(retryTimer));
  function shown() {
    seen = true;
    request(meta);
    const timer = setTimeout(() => (gaveUp = locale()), HOLD_MS);
    return () => clearTimeout(timer);
  }
  function retry() {
    if (attempt + 1 < sources.length) {
      clearTimeout(retryTimer);
      retryTimer = setTimeout(() => attempt++, ART_RETRY_MS);
    } else failed = true;
  }
  onBack(() => {
    if (failed) [attempt, failed] = [0, false];
  });
  const landscape = $derived(meta.posterShape === "landscape");
  const year = $derived(meta.releaseInfo?.split(/[–-]/)[0]?.trim());
  // A saga's row says it itself, on the line above the poster.
  const watched = $derived(!about && showsSeen(meta.id));
  const link = $derived(`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`);
</script>

<a
  class="card"
  class:landscape
  href={current ? undefined : link}
  aria-current={current ? "page" : undefined}
  aria-describedby={about}
  title={name}
  aria-label={watched ? `${name}, ${t("action.seen")}` : undefined}
  use:onVisible={shown}
>
  <div class="art" class:skeleton={seen && !loaded && !failed && sources.length > 0}>
    {#if hold}
      <!-- Waiting for the title in the app's language (a few milliseconds when known). -->
    {:else if sources.length && !failed}
      <img
        src={sources[attempt]}
        alt=""
        loading="lazy"
        decoding="async"
        class:visible={loaded}
        onload={() => (loaded = true)}
        onerror={retry}
      />
    {:else}
      <span class="fallback">{name}</span>
    {/if}
    {#if hasNewEpisode(meta.id)}<span class="new-ep">{t("badge.newEpisode")}</span>{/if}
    {#if meta.imdbRating || year}
      <!-- Pointer hover: the rating and year rise over the artwork's foot. -->
      <div class="peek" class:beside={watched} aria-hidden="true">
        {#if meta.imdbRating}<span class="rating"><Icon name="star" size={12} fill />{meta.imdbRating}</span>{/if}
        {#if year}<span>{year}</span>{/if}
      </div>
    {/if}
    {#if watched}<SeenCheck />{/if}
  </div>
  <div class="name">{name}</div>
</a>

<style>
  .card {
    --w: var(--poster-w);
    width: var(--w);
    flex: 0 0 auto;
    display: block;
    outline: none;
  }
  .card.landscape {
    --w: calc(var(--poster-w) * 1.78);
  }
  .art {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: var(--ink-3);
    transition: transform var(--t-med) var(--ease-out);
  }
  /* Lift ring + shadow live on a pseudo-element so only opacity animates (no repaint). */
  .art::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 2;
    border-radius: inherit;
    box-shadow:
      inset 0 0 0 2px rgba(245, 245, 245, 0.9),
      0 18px 40px rgba(0, 0, 0, 0.55);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  .landscape .art {
    aspect-ratio: 16 / 9;
  }
  .card:hover .art,
  .card:focus-visible .art {
    transform: scale(1.05);
  }
  .card:hover .art::before,
  .card:focus-visible .art::before {
    opacity: 1;
  }
  .card:active .art {
    transform: scale(1.02);
    transition-duration: 80ms;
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
    padding: 14px;
    text-align: center;
    font-family: var(--font-display);
    font-size: 16px;
    font-weight: 600;
    color: var(--slate-2);
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
  }
  /* A followed series has an episode out since it was last watched (R-DESC-2). Inside the
     link, so it is part of what a screen reader announces; it never moves. */
  .new-ep {
    position: absolute;
    top: 7px;
    left: 7px;
    z-index: 1;
    max-width: calc(100% - 14px);
    padding: 3px 7px;
    border-radius: 999px;
    background: var(--snow);
    color: var(--ink);
    font-size: 11px;
    font-weight: 700;
    line-height: 1.2;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.45);
  }
  :global(html.mobile) .new-ep {
    top: 5px;
    left: 5px;
    padding: 2px 6px;
  }
  .peek {
    position: absolute;
    inset: auto 0 0 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 34px 10px 9px;
    font-size: 12.5px;
    font-weight: 650;
    color: #e6e8ec;
    background: linear-gradient(to top, rgba(8, 10, 16, 0.92), rgba(8, 10, 16, 0.55) 55%, transparent);
    opacity: 0;
    transform: translateY(6px);
    transition:
      opacity var(--t-med) var(--ease-out),
      transform var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  /* The seen check has that corner. */
  .peek.beside {
    padding-right: 34px;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--snow);
  }
  @media (hover: hover) {
    .card:hover .peek,
    .card:focus-visible .peek {
      opacity: 1;
      transform: none;
    }
  }
  /* Phones and TVs never show it: there is no hover, and the card is too small. */
  :global(html.mobile) .peek {
    display: none;
  }
  .name {
    margin-top: 10px;
    font-size: 13px;
    font-weight: 500;
    color: var(--slate-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: color var(--t-fast);
  }
  .card:hover .name {
    color: var(--snow);
  }
</style>
