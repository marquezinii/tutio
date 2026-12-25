<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import type { MetaPreview } from "#lib/types.ts";
  import { ART_RETRY_MS, artCandidates } from "#lib/ui.svelte.ts";
  import { HOLD_MS, localized, onVisible, request } from "#lib/localize.svelte.ts";
  import { onBack } from "#lib/net.svelte.ts";
  import { showsSeen } from "#lib/seenTitles.svelte.ts";
  import SeenCheck from "./SeenCheck.svelte";

  /** A "Top 10" entry: a big outlined rank number with the poster tucked against it. */
  let { meta, rank }: { meta: MetaPreview; rank: number } = $props();
  let loaded = $state(false);
  let failed = $state(false);
  let attempt = $state(0);
  const loc = $derived(localized(meta));
  let gaveUp = $state(false);
  // The loading shimmer only once the card is near the screen: a row's cards past its edge
  // wait there for a scroll, and an endless animation each kept the page drawing frames.
  let seen = $state(false);
  const hold = $derived(loc === undefined && !gaveUp);
  const sources = $derived([...(loc?.poster ? [loc.poster] : []), ...artCandidates(meta.poster, meta.id)]);
  const name = $derived(loc?.name ?? meta.name);
  let holdTimer: ReturnType<typeof setTimeout> | undefined;
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => {
    clearTimeout(holdTimer);
    clearTimeout(retryTimer);
  });
  function shown() {
    seen = true;
    request(meta);
    clearTimeout(holdTimer);
    holdTimer = setTimeout(() => (gaveUp = true), HOLD_MS);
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
  const watched = $derived(showsSeen(meta.id));
  const label = $derived(t("home.rank", { n: rank, name }));
  const link = $derived(`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`);
</script>

<a class="card rank" class:wide={rank >= 10} href={link} title={name} aria-label={watched ? `${label}, ${t("action.seen")}` : label} use:onVisible={shown}>
  <span class="n" aria-hidden="true">{rank}</span>
  <div class="art" class:skeleton={seen && !loaded && !failed && sources.length > 0}>
    {#if hold}
      <!-- Waiting for the title in the app's language. -->
    {:else if sources.length && !failed}
      <img src={sources[attempt]} alt="" loading="lazy" decoding="async" class:visible={loaded} onload={() => (loaded = true)} onerror={retry} />
    {:else}
      <span class="fallback">{name}</span>
    {/if}
    {#if watched}<SeenCheck />{/if}
  </div>
</a>

<style>
  .rank {
    --w: var(--poster-w);
    position: relative;
    flex: 0 0 auto;
    display: flex;
    align-items: flex-end;
    width: calc(var(--w) * 1.5);
    outline: none;
  }
  .rank.wide {
    width: calc(var(--w) * 1.82);
  }
  /* The numeral sits behind the poster's left edge, like the streaming services' charts. */
  .n {
    position: absolute;
    left: 0;
    bottom: -0.12em;
    z-index: 0;
    font-family: var(--font-display);
    font-size: calc(var(--w) * 1.18);
    font-weight: 800;
    line-height: 1;
    letter-spacing: -0.08em;
    color: var(--ink);
    -webkit-text-stroke: max(2px, calc(var(--w) * 0.018)) rgba(245, 245, 245, 0.55);
    paint-order: stroke;
    pointer-events: none;
    transition: -webkit-text-stroke-color var(--t-fast);
  }
  .rank:hover .n,
  .rank:focus-visible .n {
    -webkit-text-stroke-color: var(--snow);
  }
  .art {
    position: relative;
    z-index: 1;
    margin-left: auto;
    width: var(--w);
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: var(--ink-3);
    box-shadow: -10px 0 24px rgba(0, 0, 0, 0.45);
    transition: transform var(--t-med) var(--ease-out);
  }
  .art::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 2;
    border-radius: inherit;
    box-shadow: inset 0 0 0 2px rgba(245, 245, 245, 0.9);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  .rank:hover .art,
  .rank:focus-visible .art {
    transform: scale(1.05);
  }
  .rank:hover .art::before,
  .rank:focus-visible .art::before {
    opacity: 1;
  }
  .rank:active .art {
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
    padding: 12px;
    text-align: center;
    font-family: var(--font-display);
    font-weight: 600;
    color: var(--slate-2);
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
  }
</style>
