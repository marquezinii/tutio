<script lang="ts">
  // Settings › History and privacy: the time watched (R-LIB-14) of the profile in use, where it
  // stays, the switch that stops it and the button that erases it. Nothing here shows any of it.
  import type { Snippet } from "svelte";
  import { api } from "#lib/api.ts";
  import type { ViewingStatus } from "#lib/commands.ts";
  import { errorTextOr, t } from "#lib/i18n/index.svelte.ts";
  import { session } from "#lib/session.svelte.ts";

  // `say` shows the page's message; `more`: what else of the profile's the page lets erase.
  let { signedIn, say, more }: { signedIn: boolean; say: (text: string) => void; more?: Snippet } = $props();

  let status = $state<ViewingStatus | null>(null);
  let busy = $state(false);
  let armed = $state(false);
  let disarm: ReturnType<typeof setTimeout> | undefined;
  const inAccount = $derived(signedIn || !!status?.account);
  const nothing = $derived(!status || status.empty);
  const hint = $derived.by(() => {
    if (armed) return "settings.viewingConfirm";
    if (status?.empty) return "settings.viewingNone";
    return inAccount ? "settings.viewingAllHintAccount" : "settings.viewingAllHint";
  });

  let asked = 0;
  async function refresh() {
    const mine = ++asked;
    const now = await api.viewingStatus().catch(() => null);
    if (mine === asked) status = now;
  }
  // Again when the profile changes (each has its own) and on signing in or out.
  $effect(() => {
    void session.active;
    void signedIn;
    refresh();
    return () => {
      asked++;
      clearTimeout(disarm);
      armed = false;
    };
  });

  async function keep(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    try {
      await api.setViewing(box.checked);
      say(t("settings.playerSaved"));
    } catch {
      say(t("settings.notSaved"));
    }
    await refresh();
    // The switch flipped itself; a change that wasn't saved goes back.
    box.checked = status?.on ?? !box.checked;
  }

  async function erase() {
    clearTimeout(disarm);
    if (!armed) {
      armed = true;
      disarm = setTimeout(() => (armed = false), 4000);
      return;
    }
    armed = false;
    busy = true;
    try {
      await api.eraseViewing();
      say(t("settings.viewingErased"));
    } catch (e) {
      say(errorTextOr(e, "err.unexpected"));
    } finally {
      await refresh();
      busy = false;
    }
  }
</script>

<section id="tempo">
  <header>
    <h2>{t("settings.history")}</h2>
    {#if session.profiles.length > 1}<p>{t("settings.scopeMine")}</p>{/if}
  </header>
  <label class="line">
    <span class="what">
      <b>{t("settings.viewingKeep")}</b>
      <small id="viewing-keep">{t(inAccount ? "settings.viewingKeepHintAccount" : "settings.viewingKeepHint")}</small>
    </span>
    <input type="checkbox" checked={status?.on ?? true} disabled={!status} onchange={keep} aria-label={t("settings.viewingKeep")} aria-describedby="viewing-keep" />
    <span class="track" aria-hidden="true"></span>
  </label>
  <div class="line">
    <span class="what">
      <b>{t("settings.viewingAll")}</b>
      <!-- The question goes here, not on the button: longer, it would squeeze the text beside it. -->
      <small role="status">{t(hint)}</small>
    </span>
    <button class={["btn small danger", { armed }]} onclick={erase} disabled={busy || nothing}>{t("settings.viewingErase")}</button>
  </div>
  {@render more?.()}
</section>

<style>
  section {
    padding: 24px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    margin-bottom: 16px;
    scroll-margin-top: 8px;
  }
  header {
    margin-bottom: 18px;
  }
  h2 {
    font-size: 20px;
  }
  header p {
    margin: 4px 0 0;
    max-width: 70ch;
    color: var(--slate-2);
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  .line {
    position: relative;
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .line + .line {
    margin-top: 16px;
    padding-top: 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }
  label.line {
    cursor: pointer;
  }
  .what {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .what small {
    color: var(--slate-2);
    font-size: 13px;
  }
  .btn {
    flex: none;
    font-size: 13.5px;
  }
  /* The switch of Settings (routes/settings), here at the end of its line. */
  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .track {
    position: relative;
    flex: none;
    width: 42px;
    height: 24px;
    border-radius: 999px;
    background: var(--ink-4);
    transition: background var(--t-fast);
  }
  .track::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--slate-2);
    transition:
      transform var(--t-med) var(--ease-out),
      background var(--t-fast);
  }
  input:checked + .track {
    background: var(--snow);
  }
  input:checked + .track::after {
    transform: translateX(18px);
    background: var(--ink);
  }
  input:focus-visible + .track {
    outline: 2px solid var(--snow);
    outline-offset: 3px;
  }
  @media (max-width: 900px) {
    section {
      scroll-margin-top: 60px;
    }
  }
</style>
