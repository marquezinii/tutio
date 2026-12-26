<script lang="ts">
  import type { Snippet } from "svelte";
  import { lengthText, reasonText, type NameOf } from "#lib/forYou.svelte.ts";
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { HOLD_MS, localized, request } from "#lib/localize.svelte.ts";
  import { episodeOf, playAuto, resume } from "#lib/playback.svelte.ts";
  import type { TonightPick } from "#lib/types.ts";
  import { artCandidates } from "#lib/ui.svelte.ts";
  import Icon from "./Icon.svelte";
  import TitleLogo from "./TitleLogo.svelte";

  /**
   * One answer for tonight: what it is, why it is here, and when it would be over. `label` is
   * what it stands for ("The safe bet"). `wide`: alone on the stage of "Surprise me".
   */
  let {
    pick,
    label,
    nameOf,
    now,
    direct,
    wide = false,
    children,
  }: {
    pick: TonightPick;
    label: string;
    nameOf: NameOf;
    /** The time on the clock (ms). */
    now: number;
    /** "Watch" plays a film at once: automatic mode, and an add-on to play it from. */
    direct: boolean;
    wide?: boolean;
    /** The buttons after "Watch". One that is `brief` is only its icon where there is no room. */
    children?: Snippet;
  } = $props();

  const meta = $derived(pick.meta);
  const id = $derived(meta.id);
  const loc = $derived(localized(meta));
  let gaveUp = $state(false);
  $effect(() => {
    gaveUp = false;
    request(meta);
    const timer = setTimeout(() => (gaveUp = true), HOLD_MS);
    return () => clearTimeout(timer);
  });
  const hold = $derived(loc === undefined && !gaveUp);
  const name = $derived(loc?.name ?? meta.name);
  let logoFailed = $state<string | null>(null);
  // As on the home: a translated title without a logo in that language is written out.
  const logo = $derived(loc?.logo ?? (loc?.name ? null : meta.logo));
  const description = $derived(loc?.description ?? meta.description);

  // The wide picture; a title without one (or whose doesn't load) shows its poster.
  const wides = $derived(meta.background ? [meta.background] : []);
  const pictures = $derived([...wides, ...artCandidates(loc?.poster ?? meta.poster, id)]);
  let tried = $state(0);
  let loaded = $state(false);
  const picture = $derived(pictures[tried]);
  const isPoster = $derived(tried >= wides.length);

  const why = $derived.by(() => {
    if (pick.reason.why === "popular") return { text: t("tonight.popular"), note: "" };
    const said = reasonText(pick.reason, pick.shares, nameOf);
    const v = pick.reason.why === "next" && pick.resume ? episodeOf(pick.resume.videoId) : undefined;
    return v ? { ...said, note: t("episode.short", { s: v.season ?? 0, e: v.episode ?? 0 }) } : said;
  });

  const begun = $derived((pick.resume?.positionSecs ?? 0) > 0);
  const isFilm = $derived(meta.type === "movie");
  const year = $derived(meta.releaseInfo?.split(/[–-]/)[0]);
  const length = $derived.by(() => {
    // What is left of it is its reason already.
    if (!pick.minutes || begun) return null;
    const time = lengthText(pick.minutes);
    return isFilm || pick.resume ? time : t("tonight.perEpisode", { time });
  });
  const ends = $derived(
    pick.minutes
      ? new Intl.DateTimeFormat(locale(), { hour: "numeric", minute: "2-digit" }).format(now + pick.minutes * 60_000)
      : null,
  );

  const page = $derived(`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(id)}`);
  // Where "Watch" goes when it can't play at once: the episode to go on with, or the sources to
  // choose from.
  const watchHref = $derived(
    pick.resume ? `${page}?video=${encodeURIComponent(pick.resume.videoId)}` : isFilm && !direct ? `${page}?pick=1` : page,
  );
  const watchText = $derived(
    begun
      ? t("tonight.continue")
      : isFilm || pick.resume
        ? t("action.watch")
        : t("tonight.episodes"),
  );
  function watch(e: MouseEvent) {
    // A new tab or window is the browser's to open.
    if (e.ctrlKey || e.metaKey || e.shiftKey || e.button !== 0) return;
    if (pick.resume) {
      if (resume(pick.resume)) e.preventDefault();
    } else if (isFilm && direct) {
      e.preventDefault();
      playAuto(meta, id);
    }
  }
</script>

<article class="card" class:wide data-tonight={id}>
  <div class="art" class:poster={isPoster} aria-hidden="true">
    {#if picture}
      {#if isPoster && wide}<img class="behind" src={picture} alt="" />{/if}
      {#key picture}
        <img
          class="picture"
          class:show={loaded}
          src={picture}
          alt=""
          decoding="async"
          onload={() => (loaded = true)}
          onerror={() => ((loaded = false), tried++)}
        />
      {/key}
    {/if}
  </div>
  <div class="copy">
    {#if wide}<p class="label">{label}</p>{/if}
    <h3 class:held={hold}>
      <a href={page}>
        {#if hold}
          <span class="name">&nbsp;</span>
        {:else if logo && logoFailed !== id}
          <TitleLogo src={logo} alt={name} onerror={() => (logoFailed = id)} />
        {:else}
          <span class="name">{name}</span>
        {/if}
      </a>
    </h3>
    <p class="why">{why.text}{#if why.note}<small>{why.note}</small>{/if}</p>
    {#if begun && pick.resume}
      <div class="bar" aria-hidden="true">
        <div style:transform={`scaleX(${Math.min(1, pick.resume.positionSecs / pick.resume.durationSecs)})`}></div>
      </div>
    {/if}
    <p class="facts">
      {#if length}<span>{length}</span>{/if}
      {#if ends}<span>{t("tonight.ends", { time: ends })}</span>{/if}
      {#if meta.imdbRating}<span class="rating"><Icon name="star" size={13} fill />{meta.imdbRating}</span>{/if}
      {#if year}<span>{year}</span>{/if}
    </p>
    {#if description}<p class="desc">{description}</p>{/if}
    <div class="actions">
      <a class="btn primary" href={watchHref} onclick={watch} aria-label={`${watchText}: ${name}`}>
        <Icon name="tplay" size={17} fill />{watchText}
      </a>
      {@render children?.()}
    </div>
  </div>
</article>

<style>
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    height: 100%;
    overflow: hidden;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    isolation: isolate;
    container-type: inline-size;
  }
  /* An edge to see the card by when its picture is as dark as the page. */
  .card::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px var(--line);
    pointer-events: none;
  }
  .art {
    position: absolute;
    inset: 0 0 auto;
    height: 72%;
    z-index: -1;
    mask-image: linear-gradient(to bottom, #000 30%, rgba(0, 0, 0, 0.34) 70%, transparent);
  }
  .picture {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 22%;
    opacity: 0;
    transition:
      opacity var(--t-slow) ease,
      transform var(--t-slow) var(--ease-out);
  }
  .picture.show {
    opacity: 1;
  }
  .poster .picture {
    object-position: center 12%;
  }
  @media (hover: hover) {
    .card:hover .picture {
      transform: scale(1.03);
    }
  }
  .copy {
    display: flex;
    flex-direction: column;
    /* As dark as it takes to be read, however far up a small card the words go. */
    padding: 64px 20px 20px;
    background: linear-gradient(
      to bottom,
      transparent,
      color-mix(in srgb, var(--ink-2) 58%, transparent) 38%,
      color-mix(in srgb, var(--ink-2) 86%, transparent) 62%,
      var(--ink-2)
    );
  }
  h3 {
    --logo-w: 74%;
    --logo-h: 76px;
    display: flex;
    line-height: 1;
  }
  h3 a {
    display: flex;
    align-items: flex-end;
    max-width: 100%;
    min-width: 0;
    flex: 1;
  }
  /* The whole card opens the title's page; the buttons stay on top of it. */
  h3 a::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: var(--radius-l);
  }
  h3 a:focus-visible {
    outline: none;
  }
  h3 a:focus-visible::before {
    outline: 2px solid var(--snow);
    outline-offset: -3px;
  }
  .held {
    visibility: hidden;
  }
  .name {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 28px;
    line-height: 1.12;
    letter-spacing: -0.02em;
    text-wrap: balance;
    text-shadow: 0 2px 20px rgba(0, 0, 0, 0.6);
  }
  .why {
    margin: 14px 0 0;
    font-size: 15px;
    font-weight: 600;
    line-height: 1.35;
  }
  .why small {
    display: block;
    margin-top: 1px;
    font-size: 13px;
    font-weight: 500;
    color: var(--slate-2);
  }
  .bar {
    height: 3px;
    margin-top: 10px;
    border-radius: 2px;
    background: rgba(245, 245, 245, 0.2);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--snow);
    transform-origin: left;
  }
  /* One line: what doesn't fit (the year first) stays out of sight. */
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    height: 1.5em;
    overflow: hidden;
    margin: 8px 0 0;
    font-size: 13.5px;
    line-height: 1.5;
    font-weight: 600;
    color: var(--slate-2);
    font-variant-numeric: tabular-nums;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .desc {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin: 8px 0 0;
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--slate-2);
  }
  .actions {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 16px;
    /* Between the buttons the card still opens the title. */
    pointer-events: none;
  }
  .actions :global(.btn) {
    height: 44px;
    padding: 0 18px;
    font-size: 14.5px;
    pointer-events: auto;
  }
  .actions :global(.brief) {
    width: 44px;
    margin-left: auto;
    padding: 0;
  }
  .actions :global(.brief span) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  /* No room for the three in a line: "Watch" gets its own, over the other two. */
  @container (max-width: 379px) {
    .actions :global(.btn:not(.brief)) {
      flex: 1 1 0;
      white-space: nowrap;
    }
    .actions .primary.primary {
      flex: 1 0 100%;
    }
    /* A finger has no tooltip to ask: words, and no icon. */
    :global(html.mobile) .actions :global(.btn) {
      flex: 1 1 auto;
      width: auto;
      height: 46px;
      padding: 0 8px;
      font-size: 14px;
      white-space: nowrap;
    }
    :global(html.mobile) .actions .primary.primary {
      flex: 1 0 100%;
      font-size: 15px;
    }
    :global(html.mobile) .actions :global(.brief svg) {
      display: none;
    }
    :global(html.mobile) .actions :global(.brief span) {
      position: static;
      width: auto;
      height: auto;
      clip-path: none;
    }
  }

  @container (max-width: 289px) {
    :global(html.mobile) .actions :global(.btn:not(.primary)) {
      font-size: 13px;
    }
  }
  /* A low window: the buttons before the synopsis. */
  @media (max-height: 680px) {
    .desc {
      display: none;
    }
  }

  /* Alone on the stage: the picture on the right, the words on the left. */
  .wide {
    justify-content: center;
  }
  .wide .art {
    inset: 0 0 0 auto;
    width: 74%;
    height: auto;
    mask-image: linear-gradient(to left, #000 45%, rgba(0, 0, 0, 0.45) 72%, transparent);
  }
  .wide .poster .picture,
  .wide .art.poster .picture {
    object-fit: contain;
    object-position: 76% center;
  }
  .behind {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(40px) brightness(0.5);
    transform: scale(1.2);
  }
  .wide .copy {
    width: min(560px, 62%);
    padding: 32px 0 32px 40px;
    background: none;
  }
  .label {
    margin: 0 0 18px;
    font-family: var(--font-display);
    font-size: 19px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--slate-2);
  }
  .wide h3 {
    --logo-w: 420px;
    --logo-h: 120px;
  }
  .wide .name {
    font-size: clamp(34px, 3.4vw, 52px);
    line-height: 1.05;
  }
  .wide .why {
    margin-top: 20px;
    font-size: 18px;
  }
  .wide .why small {
    font-size: 14.5px;
  }
  .wide .facts {
    font-size: 14.5px;
  }
  .wide .desc {
    -webkit-line-clamp: 3;
    line-clamp: 3;
    margin-top: 12px;
    font-size: 15px;
  }
  .wide .actions {
    margin-top: 24px;
  }
  @container (min-width: 380px) {
    .wide .actions :global(.btn) {
      height: 48px;
      padding: 0 24px;
      font-size: 15px;
    }
  }

  /* Phones: the picture on top, the words under it. */
  :global(html.mobile) .copy,
  :global(html.mobile) .wide .copy {
    width: auto;
    padding: 64px 18px 18px;
  }
  :global(html.mobile) .wide {
    justify-content: flex-end;
  }
  :global(html.mobile) .wide .art {
    inset: 0 0 auto;
    width: auto;
    height: 66%;
    mask-image: linear-gradient(to bottom, #000 40%, rgba(0, 0, 0, 0.36) 74%, transparent);
  }
  :global(html.mobile) .wide .art.poster .picture {
    object-position: center;
  }
  /* The posters just stopped on it, and there is a picture to read the title over. */
  :global(html.mobile) .label {
    display: none;
  }
  :global(html.mobile) .name,
  :global(html.mobile) .wide .name {
    font-size: 28px;
  }
  :global(html.mobile) h3,
  :global(html.mobile) .wide h3 {
    --logo-w: 78%;
    --logo-h: 76px;
  }
  :global(html.mobile) .wide .why {
    margin-top: 12px;
    font-size: 16px;
  }
  :global(html.mobile) .wide .facts {
    font-size: 13.5px;
  }
  :global(html.mobile) .wide .desc {
    font-size: 14px;
  }
</style>
