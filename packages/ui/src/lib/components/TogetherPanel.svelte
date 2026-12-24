<script lang="ts">
  import { api } from "#lib/api.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { invitation, timeline } from "#lib/player/together.ts";
  import PlayerPanel from "./PlayerPanel.svelte";

  let { video, time, duration, code = $bindable(), onclose, normal }: {
    video: string; time: number; duration: number; code: string; onclose: () => void; normal: () => void;
  } = $props();

  let remaining = $state<number | null>(null);
  let pending = $state(false);
  let note = $state("");
  let timer: ReturnType<typeof setTimeout>;
  let closed = false;
  let sought = 0;
  $effect(() => () => {
    closed = true;
    clearTimeout(timer);
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(code);
      note = t("share.copied");
    } catch {
      note = t("share.manual");
    }
  }

  function fail(message: string) {
    remaining = null;
    pending = false;
    note = message;
  }

  // One seek while paused, then start on the shared second. A late arrival catches
  // up. Closing the panel cancels the countdown and never resumes a hidden player.
  async function align(first = true) {
    if (closed) return;
    const goal = timeline(code, video, duration, Date.now());
    if (!goal) return fail(t("together.invalid"));
    pending = true;
    try {
      if (first) {
        note = "";
        await api.playerSet("pause", true);
        if (closed) return;
        await api.playerSet("speed", 1);
        if (closed) return;
        normal();
        sought = goal.position;
        await api.playerCommand("seek", sought, "absolute");
        if (closed) return;
      }
      remaining = goal.remaining;
      if (remaining > 0) {
        timer = setTimeout(() => align(false), 150);
        return;
      }
      if (document.hidden) return fail(t("together.retry"));
      if (!first && goal.position > sought + 1) {
        await api.playerCommand("seek", goal.position, "absolute");
      }
      if (closed || document.hidden) return fail(t("together.retry"));
      await api.playerSet("pause", false);
      if (!closed) onclose();
    } catch {
      fail(t("player.changeFailed"));
    }
  }

  function create() {
    code = invitation(video, time, Date.now());
    void align();
  }
</script>

<PlayerPanel label={t("together.title")} from="top" {onclose} back={() => false}>
  {#snippet header()}<strong>{t("together.title")}</strong>{/snippet}
  <div class="body">
    <p>{t("together.help")}</p>
    {#if !pending}
      <button class="btn small" onclick={create}>{t("together.create")}</button>
    {/if}
    <input class="field" bind:value={code} readonly={pending} maxlength="80" aria-label={t("together.code")}
      placeholder={t("together.code")} onfocus={(e) => e.currentTarget.select()} />
    {#if code.trim()}
      <button class="btn small" onclick={copy}>{t("share.copy")}</button>
      {#if !pending}<button class="btn small primary" onclick={() => align()}>{t("together.join")}</button>{/if}
    {/if}
    {#if remaining !== null}
      <p class="count">{t("together.count", { n: remaining })}</p>
      <button class="btn small" onclick={onclose}>{t("common.cancel")}</button>
    {/if}
    <p role="status">{note}</p>
  </div>
</PlayerPanel>

<style>
  .body { overflow-y: auto; padding: 0 20px 18px; font-size: 14px; }
  p { margin: 0 0 12px; color: var(--slate-2); }
  .count { font-size: 17px; font-weight: 600; color: var(--snow); }
  input { display: block; width: 100%; margin: 6px 0 12px; }
  button { margin-bottom: 10px; }
</style>
