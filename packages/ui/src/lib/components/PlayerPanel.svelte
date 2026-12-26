<script lang="ts">
  // The frame of a panel over the film (the episodes, the cast; on a phone, the audio and the
  // subtitles too): a dialog hanging from the button that opened it, or on a phone a sheet along
  // the right edge, with its own keyboard and a way to close it. The film goes on behind it.
  import type { Snippet } from "svelte";
  import { menuKey } from "#lib/a11y.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import Icon from "./Icon.svelte";

  let {
    label,
    header,
    children,
    from = "bottom",
    roomy = false,
    wide = false,
    onclose,
    back,
    keys,
  }: {
    /** What a screen reader calls the panel. */
    label: string;
    header: Snippet;
    children: Snippet;
    /** The edge of the window its button is at. */
    from?: "top" | "bottom";
    /** Keeps some height even with little to show. */
    roomy?: boolean;
    /** On a phone held sideways, room for two columns. */
    wide?: boolean;
    onclose: () => void;
    /** Closes what is open inside the panel; false when nothing is, and the panel itself closes. */
    back: () => boolean;
    /** The panel's own keys, before the ones every panel has: true when it took the key. */
    keys?: (e: KeyboardEvent) => boolean;
  } = $props();

  let panel = $state<HTMLElement>();

  /** The panel takes the keyboard as it opens, unless something in it already has. */
  function opened(node: HTMLElement) {
    queueMicrotask(() => {
      if (!node.contains(document.activeElement)) node.focus({ preventScroll: true });
    });
    node.addEventListener("keydown", onKey);
    return { destroy: () => node.removeEventListener("keydown", onKey) };
  }

  // Up/Down, Home/End walk through the panel and Esc goes one step back, instead of the volume
  // and seeking keys of the video behind.
  function onKey(e: KeyboardEvent) {
    if (!panel) return;
    const taken =
      keys?.(e) || menuKey(e, panel, () => back() || onclose()) || e.key === "ArrowLeft" || e.key === "ArrowRight";
    if (!taken) return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<!-- `menu`: the player leaves the wheel and double clicks over it to the list. -->
<div class="menu panel" class:mobile={layout.mobile} class:top={from === "top"} class:roomy class:wide role="dialog" aria-label={label} tabindex="-1" bind:this={panel} use:opened>
  <header>
    {@render header()}
    <button class="close" onclick={onclose} aria-label={t("win.close")} title={t("win.close")}><Icon name="close" size={18} /></button>
  </header>
  {@render children()}
</div>

<style>
  .panel {
    position: absolute;
    right: 0;
    bottom: 52px;
    z-index: 4;
    width: min(440px, calc(100vw - 56px));
    max-height: var(--tallest);
    --tallest: min(580px, calc(100vh - var(--topbar-h) - 200px));
    --head: 58px;
    /* Where a list that covers the panel starts (SeasonPicker): right below the header. */
    --cover-top: var(--head);
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-l);
    background: rgba(20, 24, 36, 0.94);
    backdrop-filter: blur(18px);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55);
    overflow: hidden;
    pointer-events: auto;
    text-align: left;
  }
  .panel:focus {
    outline: none;
  }
  /* From a button at the top: down to right above the timeline. */
  .panel.top {
    top: 52px;
    bottom: auto;
    --tallest: min(580px, calc(100vh - var(--topbar-h) - 164px));
  }
  .panel.roomy {
    min-height: min(340px, var(--tallest));
  }
  /* Phone: a sheet along the right edge, the whole height of the screen. */
  .panel.mobile {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: min(400px, 100vw);
    max-height: none;
    --head: 62px;
    --cover-top: calc(var(--safe-top) + var(--head));
    border-radius: var(--radius-l) 0 0 var(--radius-l);
    padding: var(--safe-top) var(--safe-right) var(--safe-bottom) 0;
  }
  .panel.mobile.wide {
    width: min(560px, 100vw);
  }
  header {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: var(--head);
    padding: 6px 12px 0 20px;
  }
  .close {
    flex: 0 0 auto;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: var(--slate-2);
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .panel.mobile .close {
    width: 44px;
    height: 44px;
  }
  .close:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--snow);
  }
</style>
