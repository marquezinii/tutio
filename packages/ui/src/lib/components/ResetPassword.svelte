<script lang="ts">
  import { api } from "$lib/api";
  import { errorText, t } from "$lib/i18n/index.svelte";

  /**
   * "Forgot password": a one-time code arrives by email and is typed here, so the whole
   * flow stays inside the app (no links that open a browser). Ends signed in.
   */
  let {
    email = $bindable(""),
    ondone,
    oncancel,
  }: { email?: string; ondone: () => void | Promise<void>; oncancel: () => void } = $props();

  let step = $state<"email" | "code">("email");
  let code = $state("");
  let password = $state("");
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

  async function send(e?: SubmitEvent) {
    e?.preventDefault();
    busy = true;
    error = null;
    note = null;
    try {
      await api.syncRequestReset(email);
      if (step === "code") note = t("reset.resent");
      step = "code";
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      await api.syncResetPassword(email, code, password);
      password = "";
      await ondone();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

{#if step === "email"}
  <form onsubmit={send}>
    <p class="lead">{t("reset.text")}</p>
    <label for="r-email">{t("sync.email")}</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input id="r-email" class="field" type="email" autocomplete="username" bind:value={email} required autofocus />
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="actions">
      <button class="btn primary" disabled={busy || !email}>{t("reset.send")}</button>
      <button type="button" class="btn" onclick={oncancel}>{t("reset.back")}</button>
    </div>
  </form>
{:else}
  <form onsubmit={save}>
    <p class="lead">{t("reset.sentTo", { email })}</p>
    <label for="r-code">{t("reset.code")}</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="r-code"
      class="field code"
      inputmode="numeric"
      autocomplete="one-time-code"
      maxlength="10"
      bind:value={code}
      required
      autofocus
    />
    <label for="r-pass">{t("reset.newPassword")}</label>
    <input id="r-pass" class="field" type="password" autocomplete="new-password" minlength="8" bind:value={password} required />
    <small>{t("sync.passwordHint")}</small>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    {#if note}<p class="note" role="status">{note}</p>{/if}
    <div class="actions">
      <button class="btn primary" disabled={busy || !code.trim() || password.length < 8}>
        {busy ? t("sync.syncing") : t("reset.save")}
      </button>
      <button type="button" class="btn" onclick={oncancel}>{t("reset.back")}</button>
    </div>
    <button type="button" class="link" onclick={() => send()} disabled={busy}>{t("reset.resend")}</button>
  </form>
{/if}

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
