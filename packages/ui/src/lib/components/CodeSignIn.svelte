<script lang="ts">
  import { api } from "#lib/api.ts";
  import { errorTextOr, t } from "#lib/i18n/index.svelte.ts";
  import { holdUpdatesWhileOpen } from "#lib/updater.svelte.ts";

  /**
   * "Get a code by email instead" (R-SYNC-12): a one-time code goes to the account's address
   * and is typed here, so a family member's device joins without the password. The answer is
   * the same for an address with no account. Ends signed in.
   */
  let {
    email = $bindable(""),
    ondone,
    oncancel,
  }: { email?: string; ondone: () => void | Promise<void>; oncancel: () => void } = $props();

  let step = $state<"email" | "code">("email");
  let code = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let note = $state<string | null>(null);

  // The person goes to their email for the code: no update restarts the app under this screen.
  $effect(() => holdUpdatesWhileOpen());

  async function send(e?: SubmitEvent) {
    e?.preventDefault();
    busy = true;
    error = null;
    note = null;
    try {
      await api.syncRequestCode(email);
      if (step === "code") note = t("invite.resent");
      step = "code";
    } catch (err) {
      error = errorTextOr(err, "err.sync_auth_failed");
    } finally {
      busy = false;
    }
  }

  async function signIn(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      await api.syncSignInCode(email, code);
      code = "";
      await ondone();
    } catch (err) {
      error = errorTextOr(err, "err.sync_auth_failed");
    } finally {
      busy = false;
    }
  }
</script>

{#if step === "email"}
  <form onsubmit={send}>
    <p class="lead">{t("invite.text")}</p>
    <label for="c-email">{t("sync.email")}</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input id="c-email" class="field" type="email" autocomplete="username" bind:value={email} required autofocus />
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="actions">
      <button class="btn primary" disabled={busy || !email}>{t("invite.send")}</button>
      <button type="button" class="btn" onclick={oncancel}>{t("invite.back")}</button>
    </div>
    <!-- The system may have closed Tutio while the email was read: asking again would end that code. -->
    <button type="button" class="link" onclick={() => ((step = "code"), (error = null))} disabled={busy || !email}>
      {t("reset.haveCode")}
    </button>
  </form>
{:else}
  <form onsubmit={signIn}>
    <p class="lead">{t("invite.sentTo", { email })}</p>
    <label for="c-code">{t("invite.code")}</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="c-code"
      class="field code"
      inputmode="numeric"
      autocomplete="one-time-code"
      maxlength="10"
      bind:value={code}
      required
      autofocus
    />
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    {#if note}<p class="note" role="status">{note}</p>{/if}
    <div class="actions">
      <button class="btn primary" disabled={busy || !code.trim()}>
        {busy ? t("sync.syncing") : t("invite.signIn")}
      </button>
      <button type="button" class="btn" onclick={oncancel}>{t("invite.back")}</button>
    </div>
    <button type="button" class="link" onclick={() => send()} disabled={busy}>{t("invite.resend")}</button>
  </form>
{/if}

<style>
  form {
    display: grid;
    /* minmax: the buttons, in any language, make nothing wider than the screen. */
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    width: 100%;
    max-width: 420px;
  }
  .lead {
    margin: 0 0 8px;
    color: var(--slate-2);
    font-size: 14.5px;
  }
  label {
    margin-top: 8px;
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 16px 0 10px;
  }
  .code {
    letter-spacing: 4px;
    font-size: 20px;
  }
  .err {
    margin: 6px 0 0;
    color: var(--danger);
  }
  .note {
    margin: 0;
    color: var(--slate-2);
    font-size: 13.5px;
  }
  .link {
    justify-self: start;
    padding: 0;
    color: var(--slate-2);
    font-size: 13.5px;
    text-align: start;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .link:hover {
    color: var(--snow);
  }
</style>
