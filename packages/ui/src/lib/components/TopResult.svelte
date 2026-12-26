<script lang="ts">
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { HOLD_MS, localized, onVisible, request } from "#lib/localize.svelte.ts";
  import { hasNewEpisode } from "#lib/newEpisodes.svelte.ts";
  import { typeLabelOne } from "#lib/playback.svelte.ts";
  import { showsSeen } from "#lib/seenTitles.svelte.ts";
  import type { MetaPreview } from "#lib/types.ts";
  import { ART_RETRY_MS, artCandidates } from "#lib/ui.svelte.ts";
  import Icon from "./Icon.svelte";

  /**
   * The title that stands out in a search, as one wide link over its own artwork. `alone`: it
   * has the whole width; otherwise it shares it with another (a film and a series that tie).
   */
  let { meta, alone }: { meta: MetaPreview; alone: boolean } = $props();

  // The official name in the app's language, like the cards; the text waits a moment for it so
  // it doesn't change under the eyes.
  const loc = $derived(localized(meta));
  /** The language it stopped waiting for. */
  let gaveUp = $state("");
  const hold = $derived(loc === undefined && gaveUp !== locale());
  const name = $derived(loc?.name ?? meta.name);
  const year = $derived(meta.releaseInfo?.split(/[–-]/)[0]?.trim());

  // The wide artwork (twice: the server may still be fetching it), then the poster, then none.
  const wide = $derived(artCandidates(meta.background).slice(0, 2));
  const sources = $derived([...wide, ...(loc?.poster ? [loc.poster] : []), ...artCandidates(meta.poster, meta.id)]);
  let attempt = $state(0);
  let loaded = $state(false);
  let failed = $state(false);
  const art = $derived(failed ? undefined : sources[attempt]);
  const isPoster = $derived(attempt >= wide.length);
  function retry() {
    if (attempt + 1 >= sources.length) failed = true;
    // Straight to the poster once the wide artwork is known to be missing.
    else if (attempt + 1 === wide.length) attempt++;
    else setTimeout(() => attempt++, ART_RETRY_MS);
  }

  function shown() {
    request(meta);
    const timer = setTimeout(() => (gaveUp = locale()), HOLD_MS);
    return () => clearTimeout(timer);
  }
  const href = $derived(`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`);
</script>

<a class="top" class:alone class:poster={isPoster} {href} title={name} use:onVisible={shown}>
  {#if art}
    <!-- The artwork's own colours, blurred, fill what the picture leaves free. -->
    <img class="ambient" src={art} alt="" aria-hidden="true" decoding="async" class:visible={loaded} />
    <img class="art" src={art} alt="" decoding="async" class:visible={loaded} onload={() => (loaded = true)} onerror={retry} />
  {/if}
  <span class="shade" aria-hidden="true"></span>
  <div class="copy" class:held={hold}>
    <h3>{name}</h3>
    <p class="facts">
      <span>{typeLabelOne(meta.type)}</span>
      {#if year}<span>{year}</span>{/if}
      {#if meta.imdbRating}<span class="rating"><Icon name="star" size={13} fill />{meta.imdbRating}</span>{/if}
      {#if hasNewEpisode(meta.id)}<span class="new-ep">{t("badge.newEpisode")}</span>{/if}
      {#if showsSeen(meta.id)}<span class="rating"><Icon name="check" size={13} />{t("action.seen")}</span>{/if}
    </p>
    <span class="btn primary go"><Icon name="tplay" size={16} fill />{t("action.watch")}</span>
  </div>
</a>

<style>
  .top {
    position: relative;
    isolation: isolate;
    display: flex;
    align-items: flex-end;
    min-width: 0;
    height: clamp(220px, 34vh, 300px);
    border-radius: var(--radius-l);
    overflow: hidden;
    background: linear-gradient(150deg, var(--ink-4), var(--ink-2));
    outline: none;
  }
  /* The same ring as the poster cards, over the artwork. */
  .top::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 3;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px rgba(245, 245, 245, 0.08);
    pointer-events: none;
    transition: box-shadow var(--t-fast);
  }
  .top:hover::after,
  .top:focus-visible::after {
    box-shadow: inset 0 0 0 2px rgba(245, 245, 245, 0.9);
  }
  .art,
  .ambient {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 22%;
    opacity: 0;
    transition: opacity var(--t-med);
  }
  .art {
    z-index: -1;
  }
  .art.visible {
    opacity: 1;
  }
  .ambient {
    z-index: -2;
    transform: scale(1.25);
    filter: blur(36px) saturate(140%);
  }
  .ambient.visible {
    opacity: 0.55;
  }
  /* Dark enough behind the name for white artwork too (3:1): a shadow on the name itself would
     be cut into a box by its line clamp. */
  .shade {
    position: absolute;
    inset: 0;
    background: linear-gradient(
      to top,
      rgba(8, 10, 16, 0.92) 0%,
      rgba(8, 10, 16, 0.72) 45%,
      rgba(8, 10, 16, 0.45) 62%,
      rgba(8, 10, 16, 0.05) 90%
    );
  }
  .copy {
    position: relative;
    z-index: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    width: 100%;
    padding: 22px 26px;
  }
  .copy.held {
    visibility: hidden;
  }
  h3 {
    max-width: 100%;
    font-size: clamp(22px, 2.2vw, 30px);
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1.12;
    overflow-wrap: anywhere;
    text-wrap: balance;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    margin: 8px 0 16px;
    font-size: 14.5px;
    font-weight: 600;
    color: #dfe2e8;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .new-ep {
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--snow);
    color: var(--ink);
    font-size: 11.5px;
    font-weight: 700;
  }
  .go {
    height: 40px;
    padding: 0 20px;
    font-size: 14.5px;
  }
  .top:hover .go {
    background: #fff;
  }
  .top:active .go {
    transform: scale(0.96);
    transition-duration: 60ms;
  }

  /* Alone on a wide screen: the picture whole on the right, the words on its colours. */
  :global(html:not(.mobile)) .alone:not(.poster) .art {
    left: auto;
    width: auto;
    aspect-ratio: 16 / 9;
    max-width: 68%;
    mask-image: linear-gradient(to right, transparent, #000 42%);
  }
  :global(html:not(.mobile)) .alone .shade {
    background: linear-gradient(to right, rgba(8, 10, 16, 0.82) 0%, rgba(8, 10, 16, 0.55) 45%, transparent 72%);
  }
  :global(html:not(.mobile)) .alone .copy {
    width: min(56%, 640px);
    padding: 30px 34px;
  }
  :global(html:not(.mobile)) .alone h3 {
    font-size: clamp(28px, 3vw, 42px);
  }

  /* No wide artwork: the poster stands whole at the end, over its own colours. */
  .top.poster .art {
    /* Over the shade: it has no words on it. */
    z-index: 1;
    inset: 18px 20px 18px auto;
    width: auto;
    height: calc(100% - 36px);
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
  }
  .top.poster .copy {
    padding-right: 220px;
  }

  :global(html.mobile) .top {
    height: 150px;
    border-radius: var(--radius-m);
  }
  :global(html.mobile) .top.alone {
    height: clamp(190px, 54vw, 260px);
  }
  :global(html.mobile) .copy {
    padding: 14px 16px;
  }
  :global(html.mobile) h3 {
    font-size: 21px;
  }
  :global(html.mobile) .facts {
    margin: 5px 0 0;
    font-size: 13px;
  }
  /* The whole card is the button on a phone: with two of them there is room for the words only. */
  :global(html.mobile) .go {
    display: none;
  }
  :global(html.mobile) .alone .go {
    display: inline-flex;
    height: 38px;
    margin-top: 12px;
    padding: 0 18px;
    font-size: 14px;
  }
  :global(html.mobile) .top.poster .art {
    inset: 14px 14px 14px auto;
    height: calc(100% - 28px);
  }
  :global(html.mobile) .top.poster .copy {
    padding-right: 118px;
  }
  :global(html.mobile) .top.alone.poster .copy {
    padding-right: 150px;
  }
</style>
