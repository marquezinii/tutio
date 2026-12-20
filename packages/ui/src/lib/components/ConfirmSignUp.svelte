<script lang="ts">
  import { api } from "$lib/api";
  import { errorText, t } from "$lib/i18n/index.svelte";

  /**
   * Last step of creating an account: the code emailed to the address. The server answers
   * the same when the address already has an account (and then sends nothing), so the text
   * tells those people what to do instead.
   */
  let {
    email,
    password,
    ondone,
    onback,
  }: { email: string; password: string; ondone: () => void | Promise<void>; onback: () => void } = $props();

  let code = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  // The person goes to their email for the code: an update must not restart the app under this
  // screen meanwhile (Android). Renewed while it stays open; on leaving, the hold runs out by
  // itself instead of being lifted, which would also lift one a link just set.
  $effect(() => {
    const renew = () => api.holdUpdates(15 * 60 * 1000);
    renew();
    const timer = setInterval(renew, 10 * 60 * 1000);
    return () => clearInterval(timer);
  });
  let note = $state<string | null>(null);

  async function confirm(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      await api.syncConfirmSignUp(email, code, password);
      await ondone();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function resend() {
    busy = true;
    error = null;
    note = null;
    try {
      await api.syncSignUp(email, password);
      note = t("reset.resent");
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<form onsubmit={confirm}>
  <p class="lead">{t("signup.sentTo", { email })}</p>
  <label for="s-code">{t("reset.code")}</label>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    id="s-code"
    class="field code"
    inputmode="numeric"
    autocomplete="one-time-code"
    maxlength="10"
    bind:value={code}
    required
    autofocus
  />
  <small>{t("signup.already")}</small>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  {#if note}<p class="note" role="status">{note}</p>{/if}
  <div class="actions">
    <button class="btn primary" disabled={busy || !code.trim()}>
      {busy ? t("sync.syncing") : t("sync.signUp")}
    </button>
    <button type="button" class="btn" onclick={onback}>{t("welcome.back")}</button>
  </div>
  <button type="button" class="link" onclick={resend} disabled={busy}>{t("reset.resend")}</button>
</form>

<style>
  form {
    display: grid;
    gap: 6px;
    width: 100%;
    max-width: 420px;
  }
  .lead {
    margin: 0 0 8px;
    color: var(--slate-2);
    font-size: 14.5px;
    line-height: 1.5;
  }
  label {
    margin-top: 8px;
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .code {
    font-size: 20px;
    font-weight: 650;
    letter-spacing: 0.3em;
    font-variant-numeric: tabular-nums;
  }
  small {
    color: var(--slate);
    line-height: 1.45;
  }
  .err {
    margin: 6px 0 0;
    color: var(--danger);
  }
  .note {
    margin: 6px 0 0;
    color: var(--ok);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 16px 0 10px;
  }
  .link {
    justify-self: start;
    padding: 0;
    color: var(--slate-2);
    font-size: 13.5px;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .link:hover {
    color: var(--snow);
  }
</style>
