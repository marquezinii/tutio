<script lang="ts">
  import { errorText, t } from "$lib/i18n/index.svelte";
  import { deferOffer, install, updater } from "$lib/updater.svelte";
  import { isAndroid } from "$lib/platform";
  import { modal } from "$lib/a11y";
  import Icon from "./Icon.svelte";

  // Esc puts the offer off only when it isn't meant for something else (clearing a search
  // box, closing a menu): putting it off means the next launch installs by itself.
  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.defaultPrevented || !updater.offer || updater.installing) return;
    if ((e.target as Element | null)?.closest?.("input, textarea, select, [contenteditable], [role=menu]")) return;
    deferOffer();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if updater.installing}
  <div class="overlay" role="alertdialog" aria-modal="true" aria-live="polite" aria-label={t("update.installing")} tabindex="-1" use:modal>
    <img src="/brand/mark-dark-bg.png" alt="" width="72" height="72" />
    <h2>{t("update.installing")}</h2>
    <div class="bar" aria-hidden="true">
      <div class:indeterminate={updater.progress === null} style:transform={`scaleX(${(updater.progress ?? 30) / 100})`}></div>
    </div>
    <p class="muted">
      {updater.progress === null || updater.progress < 100
        ? t("update.downloading", { pct: updater.progress ?? 0 })
        : t(isAndroid ? "update.opening" : "update.restarting")}
    </p>
  </div>
{:else if updater.offer}
  <div class="card" role="dialog" aria-labelledby="upd-title" aria-describedby="upd-text">
    <button class="icon-btn close" onclick={deferOffer} aria-label={t("update.later")} title={t("update.later")}>
      <Icon name="close" size={18} />
    </button>
    <img src="/brand/mark-dark-bg.png" alt="" width="44" height="44" />
    <div class="text">
      <h2 id="upd-title">{t("update.available")}</h2>
      {#if updater.problem?.includes("install_permission")}
        <p id="upd-text">{t("err.install_permission")}</p>
      {:else if updater.problem}
        <p id="upd-text" class="problem">{t("update.failed", { error: errorText(updater.problem) })}</p>
      {:else}
        <p id="upd-text">{t(isAndroid ? "update.versionAndroid" : "update.version", { version: updater.offer.version })}</p>
      {/if}
      {#if !isAndroid}<p class="hint">{t("update.laterHint")}</p>{/if}
      <div class="actions">
        <button class="btn primary" onclick={install}><Icon name="check" size={18} />{t("update.now")}</button>
        <button class="btn" onclick={deferOffer}>{t("update.later")}</button>
      </div>
    </div>
  </div>
{/if}

{#if updater.handedOff}
  <div class="card" role="status">
    <button class="icon-btn close" onclick={() => (updater.handedOff = false)} aria-label={t("common.dismiss")}>
      <Icon name="close" size={18} />
    </button>
    <p>{t("update.confirmAndroid")}</p>
  </div>
{/if}

{#if updater.error}
  <div class="card error" role="alert">
    <button class="icon-btn close" onclick={() => (updater.error = null)} aria-label={t("common.dismiss")}>
      <Icon name="close" size={18} />
    </button>
    <p>{t("update.failed", { error: errorText(updater.error) })}</p>
  </div>
{/if}

<style>
  .card {
    position: fixed;
    right: 24px;
    bottom: 24px;
    z-index: 70;
    width: min(420px, calc(100vw - 48px));
    display: flex;
    gap: 16px;
    padding: 20px 22px 20px 20px;
    border-radius: var(--radius-l);
    background: rgba(24, 28, 40, 0.94);
    backdrop-filter: blur(22px) saturate(160%);
    box-shadow:
      0 0 0 1px var(--line),
      0 30px 60px rgba(0, 0, 0, 0.55);
    transform-origin: bottom right;
    animation: rise 260ms var(--ease-out) both;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(12px) scale(0.98);
    }
  }
  .card img {
    flex: 0 0 auto;
    border-radius: 12px;
  }
  .close {
    position: absolute;
    top: 10px;
    right: 10px;
    width: 32px;
    height: 32px;
    color: var(--slate-2);
  }
  h2 {
    font-size: 17px;
    padding-right: 28px;
  }
  .text p {
    margin: 6px 0 0;
    color: var(--slate-2);
    font-size: 14px;
  }
  .text .hint {
    font-size: 12.5px;
    color: var(--slate);
  }
  .actions {
    display: flex;
    gap: 8px;
    margin-top: 16px;
  }
  .actions .btn {
    height: 40px;
    padding: 0 18px;
    font-size: 14px;
  }
  .error {
    align-items: center;
  }
  .problem {
    color: var(--danger);
  }
  .error p {
    margin: 0;
    padding-right: 28px;
    color: var(--danger);
  }
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 16px;
    background: radial-gradient(ellipse at 50% 35%, var(--ink-3), var(--ink) 70%);
  }
  .overlay h2 {
    font-size: 26px;
    padding: 0;
  }
  .bar {
    width: 280px;
    height: 4px;
    border-radius: 4px;
    background: rgba(245, 245, 245, 0.15);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--snow);
    transform-origin: left;
    transition: transform var(--t-med) var(--ease-out);
  }
  .bar div.indeterminate {
    animation: slide 1.1s ease-in-out infinite;
  }
  @keyframes slide {
    from {
      transform: translateX(-100%) scaleX(0.3);
    }
    to {
      transform: translateX(100%) scaleX(0.3);
    }
  }
  .overlay p {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }
  /* Phones: above the bottom navigation, full width. */
  :global(html.mobile) .card {
    right: 12px;
    left: 12px;
    width: auto;
    bottom: calc(var(--bottomnav-h) + 12px);
  }
</style>
