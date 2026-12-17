<script lang="ts">
  import { locale, t } from "$lib/i18n/index.svelte";
  import { genreLabel } from "$lib/genres";
  import { api } from "$lib/api";
  import type { MetaPreview } from "$lib/types";
  import { calm, ui } from "$lib/ui.svelte";
  import Icon from "./Icon.svelte";

  let { items }: { items: MetaPreview[] } = $props();

  const SLIDE_MS = 9000;
  let index = $state(0);
  let paused = $state(false);
  let loaded = $state<Record<string, boolean>>({});
  let saved = $state<Record<string, boolean>>({});
  let logoFailed = $state<Record<string, boolean>>({});
  // Rotation stops with reduced motion or when the person turned it off in Settings.
  const rotate = $derived(!calm() && ui.heroAutoplay);

  const current = $derived(items[index]);
  const near = (i: number) =>
    i === index || i === (index + 1) % items.length || i === (index - 1 + items.length) % items.length;

  $effect(() => {
    api
      .library()
      .then((l) => {
        saved = Object.fromEntries(l.map((x) => [x.metaId, true]));
      })
      .catch(() => {});
  });

  // A refresh (sync, add-on change) can shorten the list under the current slide.
  $effect(() => {
    if (index >= items.length && items.length) index = 0;
  });

  // Pause the rotation while the window is hidden, so it never burns cycles in the tray.
  $effect(() => {
    const onVis = () => (paused = document.hidden);
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  });

  function go(i: number) {
    index = (i + items.length) % items.length;
  }

  // The button flips at once and goes back if the call fails. Clicks while a call is out are
  // ignored, so a double click can't send add and remove in a race.
  const saving = new Set<string>();
  async function toggleSaved(m: MetaPreview) {
    if (saving.has(m.id)) return;
    saving.add(m.id);
    const next = !saved[m.id];
    saved = { ...saved, [m.id]: next };
    try {
      await (next ? api.addToLibrary(m) : api.removeFromLibrary(m.id));
    } catch {
      saved = { ...saved, [m.id]: !next };
    } finally {
      saving.delete(m.id);
    }
  }

  const href = (m: MetaPreview) => `/detail/${encodeURIComponent(m.type)}/${encodeURIComponent(m.id)}`;
  const year = (m: MetaPreview) => m.releaseInfo?.split(/[–-]/)[0];
</script>

{#if current}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <section
    class="hero"
    aria-roledescription={t("hero.carousel")}
    aria-label={t("hero.label")}
    onmouseenter={() => (paused = true)}
    onmouseleave={() => (paused = document.hidden)}
    onfocusin={() => (paused = true)}
    onfocusout={(e) => {
      if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null)) paused = document.hidden;
    }}
  >
    <div class="art" aria-hidden="true">
      {#each items as m, i (`${m.id}:${i}`)}
        {#if near(i) && m.background}
          <img
            src={m.background}
            alt=""
            decoding="async"
            fetchpriority={i === index ? "high" : "low"}
            class:show={i === index && loaded[m.id]}
            onload={() => (loaded = { ...loaded, [m.id]: true })}
          />
        {/if}
      {/each}
    </div>
    <div class="shade" aria-hidden="true"></div>

    {#key current.id}
      <div class="copy">
        {#if current.logo && !logoFailed[current.id]}
          <img
            class="logo"
            src={current.logo}
            alt={current.name}
            onerror={() => (logoFailed = { ...logoFailed, [current.id]: true })}
          />
        {:else}
          <h1 class="fallback-title">{current.name}</h1>
        {/if}
        <div class="facts">
          {#if current.imdbRating}<span class="rating"><Icon name="star" size={14} fill />{current.imdbRating}</span>{/if}
          {#if year(current)}<span>{year(current)}</span>{/if}
          {#each current.genres.slice(0, 2) as g, i (`${g}:${i}`)}<span class="genre">{genreLabel(g, locale())}</span>{/each}
        </div>
        {#if current.description}<p class="desc">{current.description}</p>{/if}
        <div class="actions">
          <a class="btn primary" href={href(current)}><Icon name="tplay" size={18} fill />{t("action.watch")}</a>
          <button class="btn glass" onclick={() => toggleSaved(current)}>
            <Icon name={saved[current.id] ? "check" : "plus"} size={18} />
            {saved[current.id] ? t("action.inLibrary") : t("action.library")}
          </button>
        </div>
      </div>
    {/key}

    {#if items.length > 1}
      <div class="dots" class:paused>
        {#each items as m, i (`${m.id}:${i}`)}
          <button
            class:active={i === index}
            aria-label={t("hero.slide", { n: i + 1, name: m.name })}
            aria-current={i === index}
            onclick={() => go(i)}
          >
            {#if i === index && rotate}
              <span
                class="fill"
                style:animation-duration={`${SLIDE_MS}ms`}
                onanimationend={() => go(index + 1)}
              ></span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </section>
{:else}
  <div class="hero placeholder skeleton"></div>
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
  .placeholder {
    background: var(--ink-2);
  }
  .art,
  .shade {
    position: absolute;
    inset: 0;
    z-index: -1;
  }
  .art img {
    position: absolute;
    inset: 0;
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
  /* Bottom fades into the page, the left side keeps the copy legible on any artwork. */
  .shade {
    background:
      linear-gradient(to top, var(--ink) 0%, rgba(13, 16, 25, 0.6) 22%, transparent 55%),
      linear-gradient(to right, rgba(13, 16, 25, 0.88) 0%, rgba(13, 16, 25, 0.45) 38%, transparent 68%);
  }
  .copy {
    width: min(620px, 52vw);
    padding: 0 0 clamp(64px, 11vh, 120px) var(--gutter);
    animation: rise 520ms var(--ease-out) both;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  .logo {
    max-width: min(440px, 100%);
    max-height: 150px;
    object-fit: contain;
    object-position: left bottom;
    filter: drop-shadow(0 4px 24px rgba(0, 0, 0, 0.45));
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
    gap: 12px;
    margin-top: 26px;
  }
  .actions .btn {
    height: 48px;
    padding: 0 26px;
  }
  .dots {
    position: absolute;
    right: var(--gutter);
    bottom: clamp(70px, 12vh, 126px);
    display: flex;
    gap: 8px;
  }
  .dots button {
    position: relative;
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: rgba(245, 245, 245, 0.35);
    overflow: hidden;
    transition:
      width var(--t-med) var(--ease-out),
      background var(--t-fast);
  }
  .dots button:hover {
    background: rgba(245, 245, 245, 0.6);
  }
  .dots button.active {
    width: 34px;
  }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--snow);
    transform-origin: left;
    animation: fill linear both;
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
  @media (prefers-reduced-motion: reduce) {
    .dots button.active {
      background: var(--snow);
    }
  }
  /* Phone: centred poster-style hero, copy at the bottom, dots underneath. */
  :global(html.mobile) .hero {
    height: min(74vh, 620px);
  }
  :global(html.mobile) .shade {
    background:
      linear-gradient(to top, var(--ink) 0%, rgba(13, 16, 25, 0.72) 30%, transparent 62%),
      linear-gradient(to bottom, rgba(8, 10, 16, 0.55) 0%, transparent calc(var(--topbar-h) + 40px));
  }
  :global(html.mobile) .copy {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 0 var(--gutter) 40px;
    text-align: center;
  }
  :global(html.mobile) .logo {
    max-width: 72%;
    max-height: 104px;
    object-position: center bottom;
  }
  :global(html.mobile) .fallback-title {
    font-size: 34px;
  }
  :global(html.mobile) .facts {
    justify-content: center;
    flex-wrap: nowrap;
    gap: 12px;
    margin-top: 14px;
    font-size: 13px;
    white-space: nowrap;
  }
  :global(html.mobile) .desc {
    display: none;
  }
  :global(html.mobile) .actions {
    width: 100%;
    max-width: 380px;
    margin-top: 18px;
    gap: 10px;
  }
  :global(html.mobile) .actions .btn {
    flex: 1;
    height: 44px;
    padding: 0 14px;
    justify-content: center;
  }
  :global(html.mobile) .dots {
    right: auto;
    left: 50%;
    bottom: 14px;
    transform: translateX(-50%);
    gap: 6px;
  }
</style>
