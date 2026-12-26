<script lang="ts">
  // Tutio in a browser: what shows instead of the app when this tab can't have it (another tab
  // has it open, the browser won't keep a database, the program didn't come) or is taking long to
  // get it.
  import { t } from "#lib/i18n/index.svelte.ts";
  import { startOver, useHere, web } from "#lib/web.svelte.ts";

  let { kind }: { kind: "elsewhere" | "failed" | "slow" } = $props();
  const broken = $derived(kind === "failed" && web.broken);
  // Not the data itself, as far as anyone can tell (a full disk): say that before what erases it.
  const whole = $derived(broken && !web.error.startsWith("storage_damaged"));
  // First click arms, second click erases (as deleting a profile does).
  let armed = $state(false);
</script>

<main class="web-notice" role={kind === "failed" ? "alert" : "status"}>
  <img src="/brand/mark-dark-bg.png" alt="" width="56" height="56" />
  {#if kind === "elsewhere"}
    <h1>{t("web.elsewhereTitle")}</h1>
    <p>{t("web.elsewhereText")}</p>
    <button class="btn primary" onclick={useHere}>{t("web.useHere")}</button>
  {:else}
    <h1>{kind === "slow" ? t("web.slowTitle") : t("start.failed")}</h1>
    {#if whole}<p>{t("err.storage_failed")}</p>{/if}
    <p>{t(kind === "slow" ? "web.slowText" : broken ? "web.brokenText" : web.program ? "web.programText" : "web.failedText")}</p>
    <div class="ways">
      <button class="btn primary" onclick={() => location.reload()}>{t("web.reload")}</button>
      <a class="btn" href="https://tutio.online/">{t("web.getApp")}</a>
      {#if broken}
        <button class="btn danger" class:armed onclick={() => (armed ? startOver() : (armed = true))}>
          {armed ? t("web.startOverSure") : t("web.startOver")}
        </button>
      {/if}
    </div>
    {#if kind === "failed" && web.error}
      <!-- For a report, not for reading: closed until asked for. -->
      <details>
        <summary>{t("web.details")}</summary>
        <pre>{web.error}</pre>
      </details>
    {/if}
  {/if}
</main>

<style>
  .web-notice {
    min-height: 100vh;
    min-height: 100dvh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 32px 24px;
    text-align: center;
  }
  h1 {
    font-size: clamp(26px, 5vw, 34px);
    text-wrap: balance;
  }
  p {
    margin: 0 0 8px;
    max-width: 52ch;
    font-size: 15.5px;
    color: var(--slate-2);
    text-wrap: pretty;
  }
  .ways {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 10px;
  }
  details {
    max-width: min(640px, 100%);
    margin-top: 10px;
    color: var(--slate);
    font-size: 13.5px;
  }
  summary {
    cursor: pointer;
  }
  pre {
    margin: 10px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    text-align: left;
    font-size: 12.5px;
    user-select: text;
  }
</style>
