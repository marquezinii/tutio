<script lang="ts">
  import { modal } from "$lib/a11y";
  import { goto } from "$app/navigation";
  import { api, listen } from "$lib/api";
  import { errorText, t } from "$lib/i18n/index.svelte";
  import { askWhoIsWatching, loadProfiles, session } from "$lib/session.svelte";
  import type { CatalogRef, MetaPreview } from "$lib/types";
  import LegalNote from "./LegalNote.svelte";
  import ConfirmSignUp from "./ConfirmSignUp.svelte";
  import ResetPassword from "./ResetPassword.svelte";

  /**
   * First launch: sign in, create an account, or go straight to the films. Shown once;
   * an account can always be made later in Settings.
   */
  let { ondone }: { ondone: () => void } = $props();

  let available = $state(true);
  let step = $state<"choose" | "signIn" | "signUp" | "reset" | "confirm">("choose");
  let email = $state("");
  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let posters = $state<string[]>([]);

  // The backdrop is a wall of real posters from the catalog add-on (installed in the
  // background on first launch, so it may arrive a moment later).
  async function loadPosters() {
    if (posters.length) return;
    const board = await api.board().catch(() => [] as CatalogRef[]);
    for (const c of board.slice(0, 2)) {
      const items = await api.catalog(c).catch(() => [] as MetaPreview[]);
      const urls = items.map((m) => m.poster).filter((p): p is string => !!p);
      if (urls.length >= 12) {
        // Six rows of seven cover any window, even when the catalog page is short.
        posters = Array.from({ length: 42 }, (_, i) => urls[i % urls.length]);
        return;
      }
    }
  }

  $effect(() => {
    api
      .syncStatus()
      .then((s) => (available = s.available))
      .catch(() => (available = false));
    loadPosters();
    const off = listen("addons-changed", loadPosters);
    return () => {
      off.then((f) => f());
    };
  });

  async function finish(to?: string) {
    await api.setSetting("welcome_done", "1").catch(() => {});
    ondone();
    if (to) goto(to);
  }

  // The account may bring profiles from another computer: then "who's watching?" follows.
  // A fresh install already counted itself as chosen (it had one profile), so ask again here.
  async function signedIn() {
    password = "";
    await loadProfiles();
    if (session.profiles.length > 1) askWhoIsWatching();
    await finish();
  }

  function open(next: "signIn" | "signUp" | "reset") {
    step = next;
    error = null;
    password = "";
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      if (step === "signIn") await api.syncSignIn(email, password);
      else if (!(await api.syncSignUp(email, password))) {
        // A code was emailed: the account is made once it's typed in.
        step = "confirm";
        return;
      }
      await signedIn();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="welcome" role="dialog" aria-modal="true" aria-labelledby="welcome-title" tabindex="-1" use:modal={{ focusSelf: true }}>
  <div class="wall" aria-hidden="true">
    {#each posters as src, i (i)}
      <img {src} alt="" loading="lazy" decoding="async" />
    {/each}
  </div>

  <div class="panel">
    <img class="mark" src="/brand/mark-dark-bg.png" alt="" width="56" height="56" />

    {#if step === "choose"}
      <h1 id="welcome-title">{t("welcome.title")}</h1>
      <p class="lead">{available ? t("welcome.text") : t("welcome.textLocal")}</p>

      {#if available}
        <div class="actions">
          <button class="btn primary big" onclick={() => open("signUp")}>{t("welcome.create")}</button>
          <button class="btn big" onclick={() => open("signIn")}>{t("welcome.signIn")}</button>
        </div>
        <button class="link guest" onclick={() => finish()}>{t("welcome.guest")}</button>
        <p class="hint">{t("welcome.later")}</p>
      {:else}
        <div class="actions">
          <button class="btn primary big" onclick={() => finish()}>{t("welcome.start")}</button>
        </div>
      {/if}

      <button class="link import" onclick={() => finish("/import")}>{t("welcome.import")}</button>
    {:else if step === "confirm"}
      <h1 id="welcome-title">{t("welcome.createTitle")}</h1>
      <div class="reset">
        <ConfirmSignUp
          {email}
          {password}
          ondone={signedIn}
          onback={() => ((step = "signUp"), (error = null))}
        />
      </div>
    {:else if step === "reset"}
      <h1 id="welcome-title">{t("reset.title")}</h1>
      <div class="reset">
        <ResetPassword
          bind:email
          ondone={signedIn}
          oncancel={() => open("signIn")}
        />
      </div>
    {:else}
      <h1 id="welcome-title">{step === "signIn" ? t("welcome.signInTitle") : t("welcome.createTitle")}</h1>
      <form onsubmit={submit}>
        <label for="w-email">{t("sync.email")}</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="w-email" class="field" type="email" autocomplete="username" bind:value={email} required autofocus />
        <label for="w-pass">{t("sync.password")}</label>
        <input
          id="w-pass"
          class="field"
          type="password"
          autocomplete={step === "signIn" ? "current-password" : "new-password"}
          minlength={step === "signUp" ? 8 : undefined}
          bind:value={password}
          required
        />
        {#if step === "signUp"}<small>{t("sync.passwordHint")}</small>{/if}
        {#if error}<p class="err" role="alert">{error}</p>{/if}
        {#if step === "signUp"}<LegalNote />{/if}
        <div class="actions">
          <button class="btn primary big" disabled={busy || !email || !password}>
            {busy ? t("sync.syncing") : step === "signIn" ? t("sync.signIn") : t("sync.signUp")}
          </button>
          <button type="button" class="btn big" onclick={() => (step = "choose")}>{t("welcome.back")}</button>
        </div>
        <button type="button" class="link" onclick={() => open(step === "signIn" ? "signUp" : "signIn")}>
          {step === "signIn" ? t("sync.noAccount") : t("sync.haveAccount")}
        </button>
        {#if step === "signIn"}
          <button type="button" class="link" onclick={() => open("reset")}>{t("reset.forgot")}</button>
        {/if}
      </form>
    {/if}
  </div>
</div>

<style>
  .welcome:focus {
    outline: none;
  }
  .welcome {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    /* "safe": on a short screen (a phone with the keyboard open) the top stays reachable and
       the rest scrolls, instead of spilling above the edge. */
    align-items: safe center;
    padding: var(--topbar-h) var(--gutter) calc(40px + var(--safe-bottom));
    overflow-x: hidden;
    overflow-y: auto;
    background: var(--ink);
  }
  /* Tilted poster wall, fading into the ink on the side where the text sits. Fixed, like the
     fade over it, so both stay put while the form scrolls. */
  .wall {
    position: fixed;
    inset: -20% -10% -20% 30%;
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 14px;
    align-content: center;
    transform: rotate(-8deg);
    opacity: 0.5;
    pointer-events: none;
  }
  .wall img {
    width: 100%;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--radius-m);
    background: var(--ink-2);
    animation: show var(--t-slow) var(--ease-out) both;
  }
  @keyframes show {
    from {
      opacity: 0;
    }
  }
  .welcome::before {
    content: "";
    position: fixed;
    inset: 0;
    z-index: 1;
    background:
      linear-gradient(90deg, var(--ink) 30%, rgba(13, 16, 25, 0.82) 52%, rgba(13, 16, 25, 0.2) 100%),
      linear-gradient(0deg, var(--ink) 0%, transparent 30%);
    pointer-events: none;
  }
  .panel {
    position: relative;
    z-index: 2;
    width: min(480px, 100%);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    animation: rise var(--t-med) var(--ease-out) both;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  .mark {
    margin-bottom: 26px;
  }
  h1 {
    font-size: clamp(38px, 4vw, 56px);
  }
  .lead {
    margin: 14px 0 30px;
    font-size: 17px;
    line-height: 1.55;
    color: var(--slate-2);
    max-width: 42ch;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .btn.big {
    height: 50px;
    padding: 0 28px;
    font-size: 16px;
  }
  .link {
    padding: 0;
    color: var(--slate-2);
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
    text-decoration-color: rgba(245, 245, 245, 0.3);
    transition: color var(--t-fast);
  }
  .link:hover {
    color: var(--snow);
  }
  .guest {
    margin-top: 22px;
    font-size: 15px;
  }
  .hint {
    margin: 4px 0 0;
    font-size: 13px;
    color: var(--slate);
  }
  .import {
    margin-top: 40px;
    font-size: 13.5px;
    font-weight: 500;
    color: var(--slate);
  }
  form {
    display: grid;
    gap: 6px;
    width: 100%;
    margin-top: 24px;
  }
  label {
    margin-top: 8px;
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
  }
  small {
    color: var(--slate);
  }
  .err {
    margin: 6px 0 0;
    color: var(--danger);
  }
  form .actions {
    margin: 18px 0 14px;
  }
  form .link {
    justify-self: start;
    font-size: 14px;
  }
  form .link + .link {
    margin-top: 6px;
  }
  .reset {
    width: 100%;
    margin-top: 24px;
  }
  @media (max-width: 760px) {
    .wall {
      inset: -20% -40% -20% -10%;
      opacity: 0.25;
    }
  }
</style>
