<script lang="ts">
  import { api } from "#lib/api.ts";
  import { errorTextOr, t } from "#lib/i18n/index.svelte.ts";
  import LegalNote from "./LegalNote.svelte";
  import ConfirmSignUp from "./ConfirmSignUp.svelte";
  import ResetPassword from "./ResetPassword.svelte";

  /**
   * Sign in or create an account, with the emailed code and the forgotten password on the way.
   * `ondone` runs once this device is signed in; `oncancel` leaves the form.
   */
  let {
    start,
    ondone,
    oncancel,
  }: { start: "signIn" | "signUp"; ondone: () => void | Promise<void>; oncancel: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let step = $state<"signIn" | "signUp" | "reset" | "confirm">(start);
  let email = $state("");
  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  function open(next: "signIn" | "signUp" | "reset") {
    step = next;
    error = null;
    password = "";
  }

  async function done() {
    password = "";
    await ondone();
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
      await done();
    } catch (err) {
      error = errorTextOr(err, "err.sync_auth_failed");
    } finally {
      busy = false;
    }
  }
</script>

<div class="account-form">
  {#if step === "confirm"}
    <h2>{t("welcome.createTitle")}</h2>
    <ConfirmSignUp {email} {password} ondone={done} onback={() => ((step = "signUp"), (error = null))} />
  {:else if step === "reset"}
    <h2>{t("reset.title")}</h2>
    <ResetPassword bind:email ondone={done} oncancel={() => open("signIn")} />
  {:else}
    <h2>{step === "signIn" ? t("welcome.signInTitle") : t("welcome.createTitle")}</h2>
    <form onsubmit={submit}>
      <label for="af-email">{t("sync.email")}</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="af-email" class="field" type="email" autocomplete="username" bind:value={email} required autofocus />
      <label for="af-pass">{t("sync.password")}</label>
      <input
        id="af-pass"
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
        <button class="btn primary" disabled={busy || !email || !password}>
          {busy ? t("sync.syncing") : step === "signIn" ? t("sync.signIn") : t("sync.signUp")}
        </button>
        <button type="button" class="btn" onclick={oncancel}>{t("welcome.back")}</button>
      </div>
      <button type="button" class="link" onclick={() => open(step === "signIn" ? "signUp" : "signIn")}>
        {step === "signIn" ? t("sync.noAccount") : t("sync.haveAccount")}
      </button>
      {#if step === "signIn"}
        <button type="button" class="link" onclick={() => open("reset")}>{t("reset.forgot")}</button>
      {:else}
        <!-- The password goes along with the code, which may have come before Tutio was closed. -->
        <button
          type="button"
          class="link"
          onclick={() => ((step = "confirm"), (error = null))}
          disabled={busy || !email || password.length < 8}>{t("reset.haveCode")}</button
        >
      {/if}
    </form>
  {/if}
</div>

<style>
  .account-form {
    width: 100%;
    max-width: 420px;
  }
  h2 {
    font-size: 22px;
    margin-bottom: 14px;
  }
  form {
    display: grid;
    gap: 6px;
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
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 16px 0 12px;
  }
  .link {
    justify-self: start;
    padding: 0;
    color: var(--slate-2);
    font-size: 13.5px;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .link:hover {
    color: var(--snow);
  }
  .link + .link {
    margin-top: 6px;
  }
</style>
