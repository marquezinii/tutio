<script lang="ts">
  // Android: what shows instead of the app when it couldn't open its data. (Windows says it in a
  // system box: crates/tutio-shell/src/start_box.rs.) Trying again is closing Tutio and opening
  // it; when it is this version that can't, a newer one is the way out, so looking for it is
  // offered here.
  import { t } from "#lib/i18n/index.svelte.ts";
  import { describeUpdate, tapInstalls } from "#lib/updateLine.ts";
  import { applyNow, checkNow, refreshUpdates, updates } from "#lib/updater.svelte.ts";

  let { reason }: { reason: string } = $props();
  // Only damaged data is worth starting without. A full disk, or an update that tripped over the
  // data, left it whole: nobody may be told to erase it.
  const damaged = $derived(reason.startsWith("storage_damaged"));

  const status = $derived(updates.status);
  let failed = $state<string | null>(null);
  const line = $derived(failed ?? describeUpdate(status, true));
  const allow = $derived(status?.blocked === "permission" || status?.blocked === "autoblocker");

  $effect(() => void refreshUpdates());
  // A download runs, or the person comes back from Android's install switch.
  $effect(() => {
    if (!status?.supported) return;
    const timer = setInterval(refreshUpdates, status.busy ? 1000 : 5000);
    return () => clearInterval(timer);
  });

  async function look() {
    failed = null;
    await checkNow().catch(() => (failed = t("settings.updateFailed")));
  }

  async function install() {
    failed = null;
    await applyNow().catch((e) => {
      failed = t(String(e).includes("update_busy") ? "settings.updateBusy" : "settings.updateApplyFailed");
    });
  }
</script>

<div class="start-error" role="alert">
  <img src="/brand/mark-dark-bg.png" alt="" width="56" height="56" />
  <h1>{t("start.failed")}</h1>
  <p>{t(damaged ? "start.failedHelp" : "err.storage_failed")}</p>
  {#if status?.supported}
    {#if tapInstalls(status)}
      <button class="btn primary" onclick={install} disabled={updates.applying}>
        {t(allow ? "settings.updateAllow" : "settings.updateInstall")}
      </button>
    {:else}
      <button class="btn" onclick={look} disabled={!!status.busy}>
        {status.busy ? t("settings.checking") : t("settings.checkNow")}
      </button>
    {/if}
    {#if line}<p class="small" role="status">{line}</p>{/if}
  {/if}
  <pre>{reason}</pre>
</div>

<style>
  .start-error {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 32px 24px;
    text-align: center;
  }
  p {
    max-width: 520px;
    color: #b8bcc6;
  }
  .small {
    font-size: 14px;
  }
  pre {
    max-width: 100%;
    white-space: pre-wrap;
    font-size: 13px;
    opacity: 0.7;
  }
</style>
