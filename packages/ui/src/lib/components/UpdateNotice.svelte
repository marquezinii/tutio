<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { applyNow, snoozeNotice, updateNeedsTap, updates } from "#lib/updater.svelte.ts";
  import Icon from "./Icon.svelte";

  /** Android, home page: an update has waited days for a tap (see noticeDue). One line, one
   * button, and "later" for a week. */
  const allow = $derived(updateNeedsTap() === "allow");
  /** The last tap couldn't install: say so instead of a button that seems to do nothing. */
  let failed = $state(false);

  async function install() {
    failed = false;
    await applyNow().catch((e) => {
      console.warn("update from the home notice failed", e);
      failed = true;
    });
  }
</script>

<div class="notice" role="status">
  <p>
    {failed ? t("settings.updateApplyFailed") : t("update.noticeHome", { version: updates.status?.ready ?? "" })}
  </p>
  <button class="go" disabled={updates.applying} onclick={install}>
    {allow ? t("settings.updateAllow") : t("settings.updateInstall")}
  </button>
  <button class="later" aria-label={t("update.noticeLater")} title={t("update.noticeLater")} onclick={snoozeNotice}>
    <Icon name="close" size={18} />
  </button>
</div>

<style>
  .notice {
    position: fixed;
    left: calc(12px + var(--safe-left));
    right: calc(12px + var(--safe-right));
    bottom: calc(var(--bottomnav-h) + 10px);
    z-index: 49;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 8px 10px 16px;
    border-radius: 16px;
    background: rgba(13, 16, 25, 0.92);
    backdrop-filter: blur(22px) saturate(170%);
    box-shadow:
      0 0 0 1px var(--line),
      0 12px 32px rgba(0, 0, 0, 0.45);
    animation: rise var(--t-med, 0.25s) var(--ease-out, ease-out);
  }
  p {
    flex: 1;
    margin: 0;
    font-size: 14px;
    line-height: 1.35;
    color: var(--snow);
  }
  .go {
    flex: none;
    padding: 8px 14px;
    border-radius: 999px;
    background: var(--snow);
    color: #0d1019;
    font-size: 13px;
    font-weight: 700;
  }
  .go:disabled {
    opacity: 0.6;
  }
  .later {
    flex: none;
    display: grid;
    place-items: center;
    /* Android's 48 dp touch target, around an 18 px icon. */
    width: 44px;
    height: 44px;
    border-radius: 50%;
    color: var(--slate);
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(12px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .notice {
      animation: none;
    }
  }
</style>
