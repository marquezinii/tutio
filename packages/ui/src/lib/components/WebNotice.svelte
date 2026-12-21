<script lang="ts">
  // Tutio in a browser: what shows instead of the app when this tab can't have it (another tab
  // has it open, or the browser won't keep a database), and in place of the player (watching
  // comes with phase 2 of docs/superpowers/specs/2026-12-20-tutio-no-navegador-design.md).
  import { t } from "$lib/i18n/index.svelte";
  import { useHere, web } from "$lib/web.svelte";

  let { kind }: { kind: "elsewhere" | "failed" | "play" } = $props();
  const APPS = "https://tutio.online/";
</script>

<div class="web-notice" role={kind === "failed" ? "alert" : "status"}>
  <img src="/brand/mark-dark-bg.png" alt="" width="56" height="56" />
  {#if kind === "elsewhere"}
    <h1>{t("web.elsewhereTitle")}</h1>
    <p>{t("web.elsewhereText")}</p>
    <button class="btn primary" onclick={useHere}>{t("web.useHere")}</button>
  {:else if kind === "failed"}
    <h1>{t("start.failed")}</h1>
    <p>{t("web.failedText")}</p>
    {#if web.error}<pre>{web.error}</pre>{/if}
  {:else}
    <h1>{t("web.playTitle")}</h1>
    <p>{t("web.playText")}</p>
    <div class="actions">
      <a class="btn primary" href={APPS} target="_blank" rel="noopener noreferrer">{t("web.getApp")}</a>
      <button class="btn" onclick={() => history.back()}>{t("common.back")}</button>
    </div>
  {/if}
</div>

<style>
  .web-notice {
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
    color: var(--muted, #b8bcc6);
  }
  pre {
    max-width: 100%;
    white-space: pre-wrap;
    font-size: 13px;
    opacity: 0.7;
  }
  .actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    justify-content: center;
  }
</style>
