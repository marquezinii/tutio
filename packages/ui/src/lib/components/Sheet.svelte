<script lang="ts">
  import type { Snippet } from "svelte";
  import { modal } from "#lib/a11y.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import Icon from "./Icon.svelte";

  /**
   * On a phone, a choice about the page: a card from the bottom over a dimmed page, which goes
   * away pulled down by its head, as sheets do there. The page's Back is the caller's
   * (`closeOnBack`): it is also theirs where this is a box and not a sheet.
   */
  let { title, onclose, id, children }: { title: string; onclose: () => void; id?: string; children: Snippet } = $props();

  let card = $state<HTMLElement>();
  let pull = $state(0);
  let grabbed = $state<{ y: number; at: number } | null>(null);
  let leaving = $state(false);
  function grab(e: PointerEvent) {
    if (!e.isPrimary || leaving || (e.target as HTMLElement).closest("button")) return;
    grabbed = { y: e.clientY, at: e.timeStamp };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function drag(e: PointerEvent) {
    if (grabbed) pull = Math.max(0, e.clientY - grabbed.y);
  }
  function release(e: PointerEvent) {
    if (!grabbed) return;
    const speed = pull / Math.max(1, e.timeStamp - grabbed.at);
    grabbed = null;
    // Far enough, or a flick.
    if (e.type === "pointerup" && card && (pull > card.offsetHeight / 4 || (pull > 24 && speed > 0.5))) {
      leaving = true;
      pull = card.offsetHeight;
      setTimeout(onclose, 180);
    } else pull = 0;
  }

  /** Out of the page's own layers: from inside one of them no z-index goes over the bottom bar. */
  function onTop(node: HTMLElement) {
    document.body.append(node);
    return { destroy: () => node.remove() };
  }
</script>

<!-- What stays in the page, for the moved part to be taken out with it. -->
<div hidden>
  <div class="bottom-sheet" {id} role="dialog" aria-modal="true" aria-label={title} tabindex="-1" use:onTop use:modal={{ onEscape: onclose }}>
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
    <div class="dim" class:leaving onclick={onclose}></div>
    <div class="card" class:grabbed={!!grabbed} style:translate={pull ? `0 ${pull}px` : undefined} bind:this={card}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="card-head" onpointerdown={grab} onpointermove={drag} onpointerup={release} onpointercancel={release}>
        <span>{title}</span>
        <button class="icon-btn" onclick={onclose} aria-label={t("win.close")}><Icon name="close" size={20} /></button>
      </div>
      {@render children()}
    </div>
  </div>
</div>

<style>
  .bottom-sheet {
    position: fixed;
    inset: 0;
    /* Over the bottom bar (50), under a toast (60). */
    z-index: 55;
    display: flex;
    align-items: flex-end;
    justify-content: center;
  }
  .bottom-sheet:focus {
    outline: none;
  }
  .dim {
    position: absolute;
    inset: 0;
    background: rgba(5, 7, 12, 0.62);
    transition: opacity 180ms ease;
    animation: dim 200ms ease backwards;
  }
  .dim.leaving {
    opacity: 0;
  }
  @keyframes dim {
    from {
      opacity: 0;
    }
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(560px, 100%);
    max-height: min(580px, 78%);
    padding: 0 var(--safe-right) 0 var(--safe-left);
    border-radius: var(--radius-l) var(--radius-l) 0 0;
    background: var(--ink-2);
    box-shadow: 0 -18px 48px rgba(0, 0, 0, 0.5);
    transition: translate 180ms var(--ease-out);
    animation: rise 260ms var(--ease-out) both;
  }
  .card.grabbed {
    transition: none;
  }
  @keyframes rise {
    from {
      transform: translateY(100%);
    }
  }
  .card-head {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    position: relative;
    padding: 18px 8px 4px 24px;
    touch-action: none;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
  }
  .card-head::before {
    content: "";
    position: absolute;
    top: 8px;
    left: calc(50% - 18px);
    width: 36px;
    height: 4px;
    border-radius: 4px;
    background: rgba(245, 245, 245, 0.24);
  }
  .card-head .icon-btn {
    width: 44px;
    height: 44px;
    color: var(--slate-2);
  }
  /* With the keyboard up, or on its side, there is little height to share. */
  @media (max-height: 480px) {
    .card {
      max-height: calc(100% - 24px);
    }
  }
  /* The page behind keeps still. */
  :global(html:has(.bottom-sheet)) {
    overflow: hidden;
  }
</style>
