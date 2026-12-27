<script lang="ts">
  import { api, listen } from "#lib/api.ts";
  import { reasonText, type NameOf } from "#lib/forYou.svelte.ts";
  import { genreLabel } from "#lib/genres.ts";
  import { errorTextOr, locale, t } from "#lib/i18n/index.svelte.ts";
  import { LibraryButton } from "#lib/libraryButton.svelte.ts";
  import { pageIdOf } from "#lib/titleIds.ts";
  import { HOLD_MS, localized, request } from "#lib/localize.svelte.ts";
  import type { Match, MetaPreview } from "#lib/types.ts";
  import { artCandidates } from "#lib/ui.svelte.ts";
  import Icon from "./Icon.svelte";
  import TitleLogo from "./TitleLogo.svelte";

  /**
   * How "For you" opens: one title, and the reason it is there, drawn from what the profile
   * watched (its poster) to what comes next (the artwork).
   */
  let {
    match,
    nameOf,
    onrefuse,
    onerror,
  }: {
    match: Match;
    nameOf: NameOf;
    onrefuse: (m: MetaPreview) => void;
    onerror: (text: string) => void;
  } = $props();

  const meta = $derived(match.meta);
  const id = $derived(meta.id);
  const loc = $derived(localized(meta));
  let gaveUp = $state(false);
  let loaded = $state<string | null>(null);
  let logoFailed = $state<string | null>(null);
  let seedFailed = $state<string | null>(null);
  $effect(() => {
    gaveUp = false;
    request(meta);
    const timer = setTimeout(() => (gaveUp = true), HOLD_MS);
    return () => clearTimeout(timer);
  });
  const hold = $derived(loc === undefined && !gaveUp);
  const name = $derived(loc?.name ?? meta.name);
  // As on the home: a translated title without a logo in that language is written out.
  const logo = $derived(loc?.logo ?? (loc?.name ? null : meta.logo));
  const description = $derived(loc?.description ?? meta.description);
  const why = $derived(reasonText(match.reason, match.shares, nameOf));
  // The poster of the title the reason names.
  const seed = $derived(match.reason.why === "title" ? match.reason : null);
  const seedPoster = $derived(seed ? (artCandidates(seed.poster, seed.id)[0] ?? null) : null);
  const year = $derived(meta.releaseInfo?.split(/[–-]/)[0]);

  const library = new LibraryButton(
    { list: () => api.library(), add: (m) => api.addToLibrary(m), remove: (x) => api.removeFromLibrary(x) },
    () => onerror(t("detail.libraryReadFailed")),
  );
  $effect(() => library.open(id, pageIdOf(id)));
  $effect(() => {
    const off = listen("sync-changed", () => library.refresh());
    return () => {
      off.then((f) => f());
    };
  });
  async function toggleSaved() {
    try {
      await library.press(meta);
    } catch (e) {
      onerror(errorTextOr(e, "library.saveFailed"));
    }
  }
</script>

<section class="best" aria-label={t("forYou.best")}>
  <div class="art" aria-hidden="true">
    {#if meta.background}
      {#key id}
        <img
          src={meta.background}
          alt=""
          decoding="async"
          fetchpriority="high"
          class:show={loaded === id}
          onload={() => (loaded = id)}
        />
      {/key}
    {/if}
  </div>
  <div class="shade" aria-hidden="true"></div>

  <div class="copy">
    <p class="why">
      {#if seedPoster && seedFailed !== seed?.id}
        <img src={seedPoster} alt="" width="44" height="66" onerror={() => (seedFailed = seed?.id ?? null)} />
      {/if}
      <span>
        <b>{why.text}</b>
        {#if why.note}<small>{why.note}</small>{/if}
      </span>
    </p>
    {#if hold}
      <div class="logo-ph" aria-hidden="true"></div>
    {:else if logo && logoFailed !== id}
      <h2 class="logo"><TitleLogo src={logo} alt={name} onerror={() => (logoFailed = id)} /></h2>
    {:else}
      <h2 class="name">{name}</h2>
    {/if}
    <div class="facts">
      {#if meta.imdbRating}<span class="rating"><Icon name="star" size={14} fill />{meta.imdbRating}</span>{/if}
      {#if year}<span>{year}</span>{/if}
      {#each meta.genres.slice(0, 3) as g, i (`${g}:${i}`)}<span class="genre">{genreLabel(g, locale())}</span>{/each}
    </div>
    {#if description}<p class="desc">{description}</p>{/if}
    <div class="actions">
      <a class="btn primary" href={`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`}>
        <Icon name="tplay" size={18} fill />{t("action.watch")}
      </a>
      <button
        class="btn glass"
        onclick={toggleSaved}
        aria-pressed={library.saved ?? undefined}
        disabled={library.saved === null && !library.failed}
      >
        <Icon name={library.saved ? "check" : "plus"} size={18} />
        {library.saved ? t("action.inLibrary") : t("action.library")}
      </button>
      <button class="btn glass" onclick={() => onrefuse(meta)} aria-label={t("forYou.notInterestedIn", { title: name })}>
        <Icon name="hide" size={18} />{t("forYou.notInterested")}
      </button>
    </div>
  </div>
</section>

<style>
  .best {
    position: relative;
    display: flex;
    align-items: flex-end;
    min-height: clamp(500px, 76vh, 780px);
    /* Room for the page's title, which floats over the artwork. */
    padding: calc(var(--topbar-h) + 96px) var(--gutter) 78px;
    isolation: isolate;
    overflow: hidden;
  }
  .art,
  .shade {
    position: absolute;
    inset: 0;
    z-index: -1;
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 20%;
    opacity: 0;
    transition: opacity var(--t-slow) ease;
  }
  .art img.show {
    opacity: 1;
  }
  .shade {
    background:
      linear-gradient(to top, var(--ink) 0%, rgba(13, 16, 25, 0.6) 24%, transparent 58%),
      linear-gradient(to right, rgba(13, 16, 25, 0.9) 0%, rgba(13, 16, 25, 0.5) 40%, transparent 72%),
      linear-gradient(to bottom, rgba(13, 16, 25, 0.62) 0%, transparent 30%);
  }
  .copy {
    width: min(640px, 100%);
  }
  .why {
    display: flex;
    align-items: center;
    gap: 14px;
    margin: 0 0 20px;
  }
  .why img {
    width: 44px;
    height: 66px;
    flex: 0 0 auto;
    object-fit: cover;
    border-radius: 6px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.5);
  }
  .why b {
    display: block;
    font-family: var(--font-display);
    font-size: 21px;
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 1.25;
    text-wrap: balance;
  }
  .why small {
    display: block;
    margin-top: 3px;
    font-size: 14px;
    color: var(--slate-2);
  }
  .logo-ph {
    height: 110px;
  }
  .logo {
    --logo-w: 420px;
    --logo-h: 140px;
    display: flex;
    align-items: flex-end;
  }
  .name {
    font-size: clamp(38px, 4.4vw, 64px);
    line-height: 1.05;
    letter-spacing: -0.025em;
    text-wrap: balance;
    text-shadow: 0 4px 28px rgba(0, 0, 0, 0.5);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 16px;
    margin-top: 18px;
    font-size: 15px;
    font-weight: 600;
    color: #dfe2e8;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--snow);
  }
  .genre {
    color: var(--slate-2);
    font-weight: 500;
  }
  .desc {
    margin: 12px 0 0;
    max-width: 58ch;
    font-size: 16px;
    line-height: 1.55;
    color: #d7dae1;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    text-shadow: 0 1px 12px rgba(0, 0, 0, 0.5);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    margin-top: 24px;
  }
  .actions .btn {
    height: 48px;
    padding: 0 24px;
  }
  /* Phones: the artwork on top, the words under it, the actions by the thumb. */
  :global(html.mobile) .best {
    min-height: 0;
    padding: calc(var(--topbar-h) + min(58vw, 34vh)) var(--gutter) 34px;
  }
  :global(html.mobile) .art,
  :global(html.mobile) .shade {
    bottom: auto;
    height: calc(var(--topbar-h) + min(82vw, 46vh));
  }
  :global(html.mobile) .shade {
    background:
      linear-gradient(to top, var(--ink) 4%, rgba(13, 16, 25, 0.55) 42%, transparent 74%),
      linear-gradient(to bottom, rgba(13, 16, 25, 0.88) 0%, rgba(13, 16, 25, 0.66) 34%, transparent 62%);
  }
  :global(html.mobile) .why {
    margin-bottom: 14px;
  }
  :global(html.mobile) .why b {
    font-size: 18px;
  }
  :global(html.mobile) .logo {
    --logo-w: 72vw;
    --logo-h: 96px;
  }
  :global(html.mobile) .logo-ph {
    height: 80px;
  }
  :global(html.mobile) .name {
    font-size: 34px;
  }
  :global(html.mobile) .facts {
    margin-top: 12px;
    font-size: 14px;
  }
  :global(html.mobile) .desc {
    font-size: 15px;
    text-shadow: none;
  }
  :global(html.mobile) .actions {
    gap: 10px;
    margin-top: 18px;
  }
  :global(html.mobile) .actions .primary {
    flex: 1 0 100%;
  }
  :global(html.mobile) .actions .glass {
    flex: 1 1 0;
    padding: 0 12px;
    font-size: 14px;
  }
</style>
