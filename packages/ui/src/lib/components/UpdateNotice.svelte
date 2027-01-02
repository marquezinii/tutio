<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { isDesktopApp } from "#lib/platform.ts";
  import { applyNow, snoozeNotice, updateNeedsTap, updates } from "#lib/updater.svelte.ts";
  import HomeNotice from "./HomeNotice.svelte";

  /** Home page: an update waits for the person (see noticeDue). One line, one button, and
   * "later" for a week. */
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

<HomeNotice
  text={failed ? t("settings.updateApplyFailed") : t("update.noticeHome", { version: updates.status?.ready ?? "" })}
  action={t(allow ? "settings.updateAllow" : isDesktopApp ? "settings.updateRestart" : "settings.updateInstall")}
  busy={updates.applying}
  onaction={install}
  onlater={snoozeNotice}
/>
