<script lang="ts">
  import { errorTextOr, locale, t } from "#lib/i18n/index.svelte.ts";
  import { genreLabel } from "#lib/genres.ts";
  import { api, listen } from "#lib/api.ts";
  import { HeroPause } from "#lib/heroPause.svelte.ts";
  import { LibraryButton } from "#lib/libraryButton.svelte.ts";
  import { pageIdOf } from "#lib/titleIds.ts";
  import type { MetaPreview } from "#lib/types.ts";
  import { PlaysNow } from "#lib/playsNow.svelte.ts";
  import { calm, saveUi, ui } from "#lib/ui.svelte.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import { HOLD_MS, localized, request } from "#lib/localize.svelte.ts";
  import Icon from "./Icon.svelte";
  import TitleLogo from "./TitleLogo.svelte";
  import WatchLink from "./WatchLink.svelte";
  import WideArt from "./WideArt.svelte";

  // `onlibrary`: a title was added to or removed from the library from here. `onerror`: a
  // short message for the person (the page shows it).
  let {
    items,
    onlibrary,
    onerror,
  }: { items: MetaPreview[]; onlibrary?: () => void; onerror?: (text: string) => void } = $props();

  const SLIDE_MS = 9000;
  let index = $state(0);
  // Mouse over it, keyboard focus in it or a hidden window hold the slide (never a tap).
  const pause = new HeroPause();
  let logoFailed = $state<Record<string, boolean>>({});
  // Rotation stops with reduced motion or when the person turned it off in Settings.
  const rotate = $derived(!calm() && ui.heroAutoplay);

  const current = $derived(items[index]);
  // Name, logo and synopsis in the app's language when official ones exist. The copy waits a
  // moment for them, so the English logo doesn't flash before the localized one.
  const loc = $derived(current ? localized(current) : null);
  let gaveUp = $state(false);
  $effect(() => {
    if (!items.length) return;
    request(...items);
    const timer = setTimeout(() => (gaveUp = true), HOLD_MS);
    return () => clearTimeout(timer);
  });
  const holdCopy = $derived(loc === undefined && !gaveUp);
  const name = $derived(loc?.name ?? current?.name ?? "");
  // A translated title without a logo in that language is written out: the English logo would
  // contradict it.
  const logo = $derived(loc?.logo ?? (loc?.name ? null : current?.logo));
  const description = $derived(loc?.description ?? current?.description);
  const near = (i: number) =>
    i === index || i === (index + 1) % items.length || i === (index - 1 + items.length) % items.length;

  // The Library button follows the title on screen, with the title page's rules
  // (lib/libraryButton.svelte.ts): unknown until the library answers for it, a late answer
  // can't undo a newer click, a failed read or save is told.
  const library = new LibraryButton(
    { list: () => api.library(), add: (m) => api.addToLibrary(m), remove: (id) => api.removeFromLibrary(id) },
    () => onerror?.(t("detail.libraryReadFailed")),
    // Read once, not on every slide: the button follows its own clicks and sync.
    { remember: true },
  );
  const currentId = $derived(current?.id);
  const watching = new PlaysNow();
  $effect(() => {
    if (currentId) library.open(currentId, pageIdOf(currentId));
  });
  // Another device changed the library: the button follows, like the My List row below.
  $effect(() => {
    const off = listen("sync-changed", () => library.refresh());
    return () => {
      off.then((f) => f());
    };
  });

  // A refresh (sync, add-on change) can shorten the list under the current slide.
  $effect(() => {
    if (index >= items.length && items.length) index = 0;
  });

  // Pause the rotation while the window is hidden, so it never burns cycles in the tray.
  $effect(() => {
    const onVis = () => pause.visibility(document.hidden);
    onVis();
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  });

  // Scrolled past it (reading the rows below): the slide holds, so its progress bar stops
  // animating out of sight, and picks up where it was on the way back.
  let section = $state<HTMLElement>();
  $effect(() => {
    if (!section || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) pause.inView(e.isIntersecting);
    });
    io.observe(section);
    return () => {
      io.disconnect();
      pause.inView(true);
    };
  });

  // The switch in Settings, here where the titles move (some follow the page with a reading cursor,
  // which holds nothing).
  async function toggleRotation() {
    const saved = await saveUi({ heroAutoplay: !ui.heroAutoplay }).catch(() => false);
    if (!saved) onerror?.(t("settings.notSaved"));
  }

  function go(i: number) {
    index = (i + items.length) % items.length;
  }

  // The button flips at once and goes back, with a message, if the save fails.
  async function toggleSaved(m: MetaPreview) {
    const known = library.saved !== null;
    try {
      await library.press(m);
      if (known) onlibrary?.();
    } catch (e) {
      onerror?.(errorTextOr(e, "library.saveFailed"));
    }
  }

  // Phones: a sideways swipe moves between titles (vertical moves still scroll the page).
  let swipe: { x: number; y: number; id: number } | null = null;
  function swipeStart(e: PointerEvent) {
    if (e.pointerType === "mouse" || items.length < 2) return;
    swipe = { x: e.clientX, y: e.clientY, id: e.pointerId };
  }
  function swipeEnd(e: PointerEvent) {
    if (!swipe || swipe.id !== e.pointerId) return;
    const dx = e.clientX - swipe.x;
    const dy = e.clientY - swipe.y;
    swipe = null;
    if (Math.abs(dx) > 48 && Math.abs(dx) > Math.abs(dy) * 1.4) go(index + (dx < 0 ? 1 : -1));
  }

  const href = (m: MetaPreview) => `/detail/${encodeURIComponent(m.type)}/${encodeURIComponent(m.id)}`;
  const year = (m: MetaPreview) => m.releaseInfo?.split(/[–-]/)[0];
</script>

{#if current}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <section
    bind:this={section}
    class="hero"
    class:mobile={layout.mobile}
    onpointerdown={swipeStart}
    onpointerup={swipeEnd}
    onpointercancel={() => (swipe = null)}
    aria-roledescription={t("hero.carousel")}
    aria-label={t("hero.label")}
    onpointerenter={(e) => pause.pointerEnter(e.pointerType)}
    onpointerleave={(e) => pause.pointerLeave(e.pointerType)}
    onfocusin={(e) => pause.focusIn((e.target as Element).matches(":focus-visible"))}
    onfocusout={(e) => pause.focusOut(!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null))}
  >
    {#if layout.mobile && current.background}
      <!-- The artwork's colours, blurred, glow behind the card (static: drawn once per slide). -->
      <img class="ambient" src={current.background} alt="" aria-hidden="true" decoding="async" />
    {/if}
    {#if items.length > 1 && !calm()}
      <button class="rotation" onclick={toggleRotation} aria-pressed={ui.heroAutoplay} aria-label={t("settings.heroAutoplay")} title={t("settings.heroAutoplay")}>
        <Icon name={ui.heroAutoplay ? "pause" : "tplay"} size={14} fill />
      </button>
    {/if}
    <div class="stage">
      <div class="art" aria-hidden="true">
        {#each items as m, i (`${m.id}:${i}`)}
          {#if near(i) && m.background}
            <WideArt src={m.background} show={i === index} wait={pause.unseen} priority={i === index ? "high" : "low"} />
          {/if}
        {/each}
      </div>
      <div class="shade" aria-hidden="true"></div>

      {#key `${current.id}|${holdCopy}`}
        <div class="copy" class:held={holdCopy}>
          {#if holdCopy}
            <div class="logo-ph" aria-hidden="true"></div>
          {:else}
            <a class="open" href={href(current)}>
              {#if logo && !logoFailed[current.id]}
                <div class="logo">
                  <TitleLogo src={logo} alt={name} onerror={() => (logoFailed = { ...logoFailed, [current.id]: true })} />
                </div>
              {:else}
                <h1 class="fallback-title">{name}</h1>
              {/if}
            </a>
          {/if}
          <div class="facts">
            {#if current.imdbRating}<span class="rating"><Icon name="star" size={14} fill />{current.imdbRating}</span>{/if}
            {#if year(current)}<span>{year(current)}</span>{/if}
            {#each current.genres.slice(0, 2) as g, i (`${g}:${i}`)}<span class="genre">{genreLabel(g, locale())}</span>{/each}
          </div>
          {#if description}<p class="desc">{description}</p>{/if}
          <div class="actions">
            <WatchLink meta={current} {name} now={watching.films} />
            <button
              class="btn glass"
              onclick={() => toggleSaved(current)}
              aria-pressed={library.saved ?? undefined}
              disabled={library.saved === null && !library.failed}
            >
              <Icon name={library.saved ? "check" : "plus"} size={18} />
              {library.saved ? t("action.inLibrary") : t("action.library")}
            </button>
            {#if !layout.mobile && current.type === "movie"}
              <a class="btn glass" href={href(current)} aria-label={`${t("action.details")}: ${name}`}>
                <Icon name="info" size={18} />{t("action.details")}
              </a>
            {/if}
          </div>
        </div>
      {/key}
    </div>

    {#if items.length > 1}
      <div class="dots" class:paused={pause.paused} class:beside={!calm()}>
        {#each items as m, i (`${m.id}:${i}`)}
          <button
            class:active={i === index}
            aria-label={t("hero.slide", { n: i + 1, name: localized(m)?.name ?? m.name })}
            aria-current={i === index}
            onclick={() => go(i)}
          >
            <span class="dot" class:still={i === index && !rotate}>
              {#if i === index && rotate}
                <span
                  class="fill"
                  style:animation-duration={`${SLIDE_MS}ms`}
                  onanimationend={() => !calm() && go(index + 1)}
                ></span>
              {/if}
            </span>
          </button>
        {/each}
      </div>
    {/if}
  </section>
{:else if layout.mobile}
  <!-- Built as the highlight is, so it takes the same room: the rows below don't move when it comes. -->
  <div class="hero mobile placeholder">
    <div class="stage skeleton"></div>
    <div class="dots"></div>
  </div>
{:else}
  <div class="hero placeholder skeleton"><div class="shade"></div></div>
{/if}

<style>
  .hero {
    position: relative;
    height: clamp(520px, 80vh, 820px);
    display: flex;
    align-items: flex-end;
    overflow: hidden;
    isolation: isolate;
  }
  .art,
  .shade {
    position: absolute;
    inset: 0;
    z-index: -1;
  }
  /* The bottom fades into the page, in steps with no edge to notice, and the left side keeps the
     copy legible on any artwork. */
  .shade {
    --foot: linear-gradient(
      to top,
      var(--ink) 0%,
      rgba(13, 16, 25, 0.6) 22%,
      rgba(13, 16, 25, 0.36) 34%,
      rgba(13, 16, 25, 0.16) 46%,
      rgba(13, 16, 25, 0.05) 57%,
      transparent 68%
    );
    background: var(--foot), linear-gradient(to right, rgba(13, 16, 25, 0.88) 0%, rgba(13, 16, 25, 0.45) 38%, transparent 68%);
  }
  .placeholder .shade {
    z-index: 1;
    background: var(--foot);
  }
  .copy {
    width: min(620px, 52vw);
    padding: 0 0 clamp(64px, 11vh, 120px) var(--gutter);
    animation: rise 520ms var(--ease-out) backwards;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  /* Keeps the logo's room while its language is settled (well under a second). */
  .logo-ph {
    height: 110px;
  }
  .copy.held {
    animation: none;
  }
  .open {
    display: block;
    width: fit-content;
    max-width: 100%;
  }
  .logo {
    --logo-w: 440px;
    --logo-h: 150px;
    display: flex;
    align-items: flex-end;
  }
  .fallback-title {
    font-size: clamp(40px, 4.6vw, 68px);
    text-shadow: 0 4px 28px rgba(0, 0, 0, 0.5);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    margin-top: 20px;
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
    margin: 14px 0 0;
    max-width: 56ch;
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
    margin-top: 26px;
  }
  .actions :global(.btn) {
    height: 48px;
    padding: 0 26px;
  }
  .dots {
    position: absolute;
    right: var(--gutter);
    bottom: clamp(58px, calc(12vh - 12px), 114px);
    display: flex;
  }
  /* At the end of the dots' line, as quiet as they are. */
  .rotation {
    position: absolute;
    right: var(--gutter);
    bottom: clamp(58px, calc(12vh - 12px), 114px);
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    padding: 0;
    color: rgba(245, 245, 245, 0.55);
    transition: color var(--t-fast);
  }
  .rotation:hover {
    color: var(--snow);
  }
  .dots.beside {
    right: calc(var(--gutter) + 32px);
  }
  /* An 8px mark in a target a finger can hit: the button is the room around it. */
  .dots button {
    display: grid;
    place-items: center;
    height: 32px;
    min-width: 24px;
    padding: 0 4px;
  }
  .dot {
    position: relative;
    display: block;
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: rgba(245, 245, 245, 0.4);
    overflow: hidden;
    transition:
      width var(--t-med) var(--ease-out),
      background var(--t-fast);
  }
  .dots button:hover .dot {
    background: rgba(245, 245, 245, 0.7);
  }
  .dots button.active .dot {
    width: 34px;
  }
  /* Not turning by itself: the current one is simply full. */
  .dot.still {
    background: var(--snow);
  }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--snow);
    transform-origin: left;
    /* One step per pixel of the 34 px bar: it looks the same as a smooth fill, but the page
       draws about four frames a second for it instead of sixty (half the home's idle CPU). */
    animation: fill steps(34) both;
  }
  .dots.paused .fill {
    animation-play-state: paused;
  }
  @keyframes fill {
    from {
      transform: scaleX(0);
    }
    to {
      transform: scaleX(1);
    }
  }
  /* Desktop: the stage is only a grouping, the art fills the whole billboard. */
  .stage {
    display: contents;
  }
  /* A very wide window would leave a strip of the picture, half of it under the shade: the words
     keep to the page's own colour on the left, and the picture has the rest. */
  @media (min-width: 2100px) {
    .hero {
      height: clamp(520px, 80vh, max(820px, 32vw));
    }
    .art {
      left: auto;
      width: 72%;
      mask-image: linear-gradient(to right, transparent, rgba(0, 0, 0, 0.35) 14%, #000 38%);
    }
    .shade {
      background: var(--foot), linear-gradient(to right, rgba(13, 16, 25, 0.88) 0, rgba(13, 16, 25, 0.45) 720px, transparent 1240px);
    }
  }
  /* Phone: the title as a rounded card over a glow of its own colours, like the streaming
     apps; swiping sideways changes title, the dots sit under the card. */
  :global(html.mobile) .hero {
    height: auto;
    flex-direction: column;
    align-items: stretch;
    padding: calc(var(--topbar-h) + 48px) var(--gutter) 6px;
    touch-action: pan-y;
  }
  :global(html.mobile) .hero::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    background: linear-gradient(to bottom, rgba(13, 16, 25, 0.25), var(--ink) 94%);
    pointer-events: none;
  }
  .hero.mobile .ambient {
    position: absolute;
    inset: -12%;
    z-index: -2;
    width: 124%;
    height: 124%;
    object-fit: cover;
    filter: blur(42px) saturate(150%);
    opacity: 0.55;
    transform: translateZ(0);
    animation: glow var(--t-slow) ease both;
  }
  @keyframes glow {
    from {
      opacity: 0;
    }
  }
  :global(html.mobile) .stage {
    position: relative;
    isolation: isolate;
    display: flex;
    align-items: flex-end;
    width: min(100%, calc(66vh * 0.75));
    aspect-ratio: 3 / 4;
    margin: 0 auto;
    border-radius: var(--radius-l);
    overflow: hidden;
    background: var(--ink-2);
    box-shadow:
      0 0 0 1px rgba(245, 245, 245, 0.08),
      0 24px 50px rgba(0, 0, 0, 0.55);
  }
  :global(html.mobile) .shade {
    background: linear-gradient(to top, rgba(8, 10, 16, 0.94) 0%, rgba(8, 10, 16, 0.55) 34%, transparent 62%);
  }
  :global(html.mobile) .copy {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 0 16px 18px;
    text-align: center;
    /* It fades in without moving: while it moved, the link over the whole card covered only it. */
    animation-name: glow;
  }
  /* The whole card opens the title; its buttons are over that. */
  :global(html.mobile) .open {
    width: 100%;
  }
  :global(html.mobile) .open::after {
    content: "";
    position: absolute;
    inset: 0;
  }
  :global(html.mobile) .logo {
    --logo-w: 78%;
    --logo-h: 92px;
    --logo-x: center;
    width: 100%;
    justify-content: center;
  }
  :global(html.mobile) .fallback-title {
    font-size: 32px;
  }
  :global(html.mobile) .facts {
    justify-content: center;
    gap: 4px 12px;
    margin-top: 12px;
    font-size: 13px;
    white-space: nowrap;
  }
  :global(html.mobile) .desc {
    display: none;
  }
  /* With the system's letters enlarged the two buttons take a line each. */
  :global(html.mobile) .actions {
    position: relative;
    width: 100%;
    margin-top: 16px;
    gap: 10px;
  }
  :global(html.mobile) .actions :global(.btn) {
    flex: 1;
    height: auto;
    min-height: 42px;
    padding: 6px 12px;
    justify-content: center;
    font-size: 14.5px;
  }
  :global(html.mobile) .dots {
    position: static;
    justify-content: center;
    min-height: 32px;
    margin-top: 4px;
  }
  :global(html.mobile) .rotation {
    bottom: 6px;
  }
  /* Held sideways: the card is as wide as the screen, with the words on its left and the dots in
     its corner. */
  @media (orientation: landscape) and (max-height: 480px) {
    :global(html.mobile) .hero {
      padding-top: calc(var(--topbar-h) + 4px);
    }
    :global(html.mobile) .stage {
      width: 100%;
      height: calc(100vh - var(--topbar-h) - var(--bottomnav-h) - 20px);
      aspect-ratio: auto;
    }
    :global(html.mobile) .shade {
      background:
        linear-gradient(to right, rgba(8, 10, 16, 0.9), rgba(8, 10, 16, 0.5) 38%, transparent 68%),
        linear-gradient(to top, rgba(8, 10, 16, 0.6), transparent 50%);
    }
    :global(html.mobile) .copy {
      align-items: flex-start;
      width: min(400px, 56%);
      padding: 0 0 20px 24px;
      text-align: left;
    }
    :global(html.mobile) .logo {
      --logo-x: left;
      --logo-w: 300px;
      --logo-h: 84px;
      justify-content: flex-start;
    }
    :global(html.mobile) .facts {
      justify-content: flex-start;
    }
    :global(html.mobile) .actions {
      width: 300px;
    }
    :global(html.mobile) .dots {
      position: absolute;
      right: calc(var(--gutter) + 14px);
      bottom: 16px;
      margin: 0;
    }
    :global(html.mobile) .dots.beside {
      right: calc(var(--gutter) + 46px);
    }
    :global(html.mobile) .rotation {
      z-index: 1;
      right: calc(var(--gutter) + 14px);
      bottom: 16px;
    }
  }
</style>
