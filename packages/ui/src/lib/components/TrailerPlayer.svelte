<script lang="ts">
  // A title's trailer over its page, inside Tutio. YouTube's player in its no-cookie
  // form; when YouTube refuses one (embedding switched off, removed, not in this country) the
  // next trailer plays, and when none can, the trailer opens on YouTube instead. Ends, Esc,
  // the close button, a click beside it or the phone's Back: back to the page.
  import { onBackButtonPress } from "@tauri-apps/api/app";
  import { api, inTauri } from "#lib/api.ts";
  import { isAndroid } from "#lib/platform.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import { modal } from "#lib/a11y.ts";
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { YOUTUBE_EMBED, embedUrl, playerEvent, trailerHref, type Trailer } from "#lib/trailer.ts";
  import Icon from "./Icon.svelte";

  let {
    trailers,
    name,
    onclose,
  }: {
    /** Best first (see `trailerList`). */
    trailers: Trailer[];
    name: string;
    onclose: () => void;
  } = $props();

  let index = $state(0);
  const current = $derived<Trailer | undefined>(trailers[index]);
  let frame = $state<HTMLIFrameElement>();
  // The player has spoken: it is listening, no need to keep asking.
  let heard = false;
  let asking: ReturnType<typeof setInterval> | undefined;

  function next() {
    heard = false;
    clearInterval(asking);
    index++;
  }

  // YouTube's player reports errors and its end only to a page that said it is listening; it
  // may not be ready for that at `load`, so the page says it a few times until it answers.
  function listen() {
    heard = false;
    clearInterval(asking);
    let tries = 0;
    const say = () => {
      if (heard || ++tries > 20) return clearInterval(asking);
      frame?.contentWindow?.postMessage(JSON.stringify({ event: "listening", id: 1, channel: "widget" }), YOUTUBE_EMBED);
    };
    say();
    asking = setInterval(say, 250);
  }

  function onMessage(e: MessageEvent) {
    if (!frame || e.source !== frame.contentWindow) return;
    heard = true;
    const said = playerEvent(e.origin, e.data);
    if (!said) return;
    if ("error" in said) next();
    else onclose();
  }

  function openOutside() {
    const trailer = current ?? trailers[0];
    if (!trailer) return;
    api.openLink(trailerHref(trailer)).catch(() => {});
    onclose();
  }

  $effect(() => () => clearInterval(asking));

  // The phone's Back closes the trailer, not the title's page. While this listens the app no
  // longer goes back by itself, so it goes with the trailer.
  $effect(() => {
    if (!inTauri || !isAndroid) return;
    const back = onBackButtonPress(() => onclose()).catch(() => null);
    return () => {
      back.then((l) => l?.unregister()).catch(() => {});
    };
  });
</script>

<svelte:window onmessage={onMessage} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" class:mobile={layout.mobile} onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="box" role="dialog" aria-modal="true" aria-label={t("detail.trailerOf", { name })} tabindex="-1" use:modal={{ onEscape: onclose }}>
    <header>
      <span class="name">{name}</span>
      {#if trailers.length}
        <button class="btn glass small" onclick={openOutside}>
          <Icon name="external" size={16} />
          <span>{t("detail.openYouTube")}</span>
        </button>
      {/if}
      <button class="icon-btn" onclick={onclose} aria-label={t("win.close")}><Icon name="close" size={20} /></button>
    </header>
    <div class="screen">
      {#if !current}
        <div class="none" role="status">
          <p>{t("detail.trailerUnplayable")}</p>
          {#if trailers.length}
            <button class="btn primary" onclick={openOutside}>
              <Icon name="external" size={18} />
              <span>{t("detail.openYouTube")}</span>
            </button>
          {/if}
        </div>
      {:else if "youtube" in current}
        {#key current.youtube}
          <iframe
            bind:this={frame}
            src={embedUrl(current.youtube, location.origin, locale())}
            title={t("detail.trailerOf", { name })}
            allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
            allowfullscreen
            referrerpolicy="strict-origin-when-cross-origin"
            onload={listen}
          ></iframe>
        {/key}
      {:else}
        {#key current.link}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video src={current.link} controls autoplay playsinline onerror={next} onended={onclose}></video>
        {/key}
      {/if}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 45;
    display: grid;
    /* One column that never grows past the screen: the header's buttons and long title can't
       push the box wider than a phone (min-width: auto would). */
    grid-template-columns: minmax(0, 1fr);
    place-items: center;
    padding: calc(var(--topbar-h) + 8px) var(--gutter) 32px;
    background: rgba(6, 8, 13, 0.82);
    backdrop-filter: blur(6px);
    animation: fade var(--t-med) var(--ease-out) both;
  }
  /* A phone: over the whole screen, bottom bar included (it would cover the picture when the
     phone lies on its side). */
  .backdrop.mobile {
    z-index: 55;
    padding: calc(var(--safe-top) + 12px) calc(var(--safe-right) + 16px) calc(var(--safe-bottom) + 12px)
      calc(var(--safe-left) + 16px);
  }
  .mobile .box {
    width: min(100%, calc((100vh - var(--safe-top) - var(--safe-bottom) - 90px) * 16 / 9));
  }
  .box {
    /* As wide as fits while the 16:9 picture stays whole on short windows. */
    width: min(1120px, 100%, calc((100vh - var(--topbar-h) - 120px) * 16 / 9));
    min-width: 0;
    max-width: 100%;
    display: flex;
    flex-direction: column;
    gap: 12px;
    outline: none;
    animation: rise var(--t-med) var(--ease-out) both;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .name {
    flex: 1;
    min-width: 0;
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .btn.small {
    padding: 8px 14px;
    font-size: 14px;
  }
  .screen {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: #000;
    box-shadow: 0 24px 80px rgba(0, 0, 0, 0.6);
  }
  iframe,
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border: 0;
  }
  .none {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 18px;
    padding: 24px;
    text-align: center;
    color: var(--slate-2);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(12px) scale(0.98);
    }
  }
</style>
