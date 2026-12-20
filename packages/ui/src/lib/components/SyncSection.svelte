<script lang="ts">
  import { api } from "$lib/api";
  import { errorText, t, timeAgo } from "$lib/i18n/index.svelte";
  import { loadProfiles } from "$lib/session.svelte";
  import type { SyncInfo } from "$lib/types";
  import Icon from "./Icon.svelte";
  import LegalNote from "./LegalNote.svelte";
  import ConfirmSignUp from "./ConfirmSignUp.svelte";
  import ResetPassword from "./ResetPassword.svelte";
  import CodeSignIn from "./CodeSignIn.svelte";

  // Deleting the household's account is the main profile's (R-PROF-6); the backend refuses
  // anyone else.
  let { mayDeleteAccount = true }: { mayDeleteAccount?: boolean } = $props();

  let info = $state<SyncInfo | null>(null);
  let mode = $state<"signIn" | "signUp" | "reset" | "confirm" | "code">("signIn");
  let email = $state("");
  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let note = $state<string | null>(null);
  let armed = $state(false);
  // Sign out: first click explains what leaves the device; "unsent" when changes didn't upload.
  let leaving = $state<"ask" | "unsent" | null>(null);
  let showServer = $state(false);
  let serverUrl = $state("");
  // Kept after saving: changing only the address doesn't mean typing the key again.
  let serverKey = $state("");
  let serverError = $state<string | null>(null);

  async function refresh() {
    info = await api.syncStatus().catch(() => null);
    // Not while the person is typing a server address.
    if (!showServer) serverUrl = info?.customUrl ?? "";
    // The server dropped this device's sign-in: the form to sign in again starts filled in.
    if (info?.needsSignIn && info.email && !email) email = info.email;
  }

  $effect(() => {
    refresh();
    const timer = setInterval(refresh, 30_000);
    return () => clearInterval(timer);
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      if (mode === "signUp") {
        const signedIn = await api.syncSignUp(email, password);
        // A code was emailed: the account is made once it's typed in (the password waits).
        if (!signedIn) {
          mode = "confirm";
          return;
        }
        info = signedIn;
      } else {
        info = await api.syncSignIn(email, password);
      }
      password = "";
      // Whoever has an account comes back to sign in, not to create another one.
      mode = "signIn";
      await loadProfiles();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  /** Another form (sign in, create, forgot password); the last one's error goes with it. */
  function show(next: typeof mode) {
    mode = next;
    error = null;
  }

  /** A code screen (new account, new password) ended signed in. */
  async function signedIn() {
    mode = "signIn";
    await refresh();
    await loadProfiles();
  }

  /** Same account again: keeps what this device hasn't sent yet (see `needsSignIn`). */
  function signInAgain(e: SubmitEvent) {
    mode = "signIn";
    return submit(e);
  }

  async function syncNow() {
    busy = true;
    error = null;
    try {
      await api.syncNow();
      await loadProfiles();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
      await refresh();
    }
  }

  async function signOut() {
    if (!leaving) {
      leaving = "ask";
      return;
    }
    busy = true;
    error = null;
    try {
      await api.syncSignOut(t("profile.default"), leaving === "unsent");
      leaving = null;
      armed = false;
      await loadProfiles();
    } catch (err) {
      if (String(err).includes("sync_unsent")) leaving = "unsent";
      else error = errorText(err);
    } finally {
      busy = false;
      await refresh();
    }
  }

  async function deleteAccount() {
    if (!armed) {
      armed = true;
      return;
    }
    busy = true;
    try {
      await api.syncDeleteAccount();
      note = t("sync.deleted");
      armed = false;
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
      await refresh();
    }
  }

  async function saveServer() {
    serverError = null;
    // An empty address goes back to Tutio's server, whatever is left in the key field.
    const official = !serverUrl.trim();
    try {
      info = await api.syncConfigure(serverUrl, official ? "" : serverKey);
      if (official) serverKey = "";
      showServer = false;
    } catch (err) {
      serverError = errorText(err);
    }
  }

  function ago(ts: number | null | undefined): string {
    if (!ts) return t("sync.never");
    return t("sync.lastSync", { time: timeAgo(ts) });
  }
</script>

<section id="sync">
  <header>
    <h2>{t("sync.title")}</h2>
    <p>{t("sync.text")}</p>
  </header>

  <!-- Signed in comes first even with no server to reach (a self-hosted address that is no
       longer accepted): signing out is the way back, and must stay on screen. -->
  {#if info?.email}
    <div class="account">
      <span class="dot" class:err={!!info.error || !info.available} aria-hidden="true"></span>
      <div class="who">
        <b>{t("sync.signedInAs", { email: info.email })}</b>
        <span>
          {#if !info.available}{t("sync.unavailable")}
          {:else if info.needsSignIn}{t("sync.needsSignIn")}
          {:else if info.error}{errorText(info.error)}
          {:else}{ago(info.lastSync)}{/if}
        </span>
      </div>
      <button class="btn" onclick={syncNow} disabled={busy || !info.available}>
        <Icon name="check" size={16} />{busy ? t("sync.syncing") : t("sync.now")}
      </button>
    </div>
    {#if info.needsSignIn && mode === "reset"}
      <ResetPassword bind:email ondone={signedIn} oncancel={() => show("signIn")} />
    {:else if info.needsSignIn}
      <form class="again" onsubmit={signInAgain}>
        <label for="sync-again-email">{t("sync.email")}</label>
        <input id="sync-again-email" class="field" type="email" autocomplete="username" bind:value={email} required />
        <label for="sync-again-pass">{t("sync.password")}</label>
        <input id="sync-again-pass" class="field" type="password" autocomplete="current-password" bind:value={password} required />
        <div class="row">
          <button class="btn primary" disabled={busy || !email || !password}>
            {busy ? t("sync.syncing") : t("sync.signInAgain")}
          </button>
          <button type="button" class="link" onclick={() => show("reset")}>{t("reset.forgot")}</button>
        </div>
      </form>
    {/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <!-- Another device of the family joins with an emailed code: nothing secret is shown here
         (no code, link or QR), only where to go on that device (R-SYNC-12). -->
    <details class="family">
      <summary>{t("invite.addDevice")}</summary>
      <p class="muted small">{t("invite.addDeviceText")}</p>
      <ol class="small">
        <li>{t("invite.step1")}</li>
        <li>{t("invite.step2", { email: info.email })}</li>
        <li>{t("invite.step3", { email: info.email })}</li>
      </ol>
      <p class="muted small">{t("invite.stepNote")}</p>
    </details>
    {#if leaving}
      <p class="muted small" role="alert">{leaving === "unsent" ? t("sync.signOutUnsent") : t("sync.signOutHint")}</p>
    {/if}
    <div class="row">
      <button class="btn small" class:armed={!!leaving} onclick={signOut} disabled={busy}>
        {leaving === "unsent" ? t("sync.signOutAnyway") : leaving ? t("sync.confirmSignOut") : t("sync.signOut")}
      </button>
      {#if leaving}<button class="btn small" onclick={() => (leaving = null)}>{t("common.cancel")}</button>{/if}
      {#if mayDeleteAccount}
        <button class="btn small danger" class:armed onclick={deleteAccount} disabled={busy}>
          <Icon name="trash" size={14} />{armed ? t("sync.confirmDelete") : t("sync.deleteAccount")}
        </button>
      {/if}
    </div>
  {:else if info && !info.available}
    <p class="muted">{t("sync.unavailable")}</p>
  {:else if info && mode === "confirm"}
    <ConfirmSignUp
      {email}
      {password}
      ondone={() => {
        password = "";
        return signedIn();
      }}
      onback={() => show("signUp")}
    />
  {:else if info && mode === "reset"}
    <ResetPassword bind:email ondone={signedIn} oncancel={() => show("signIn")} />
  {:else if info && mode === "code"}
    <CodeSignIn bind:email ondone={signedIn} oncancel={() => show("signIn")} />
  {:else if info}
    <form onsubmit={submit}>
      <label for="sync-email">{t("sync.email")}</label>
      <input id="sync-email" class="field" type="email" autocomplete="username" bind:value={email} required />
      <label for="sync-pass">{t("sync.password")}</label>
      <input
        id="sync-pass"
        class="field"
        type="password"
        autocomplete={mode === "signIn" ? "current-password" : "new-password"}
        minlength={mode === "signUp" ? 8 : undefined}
        bind:value={password}
        required
      />
      {#if mode === "signUp"}<small class="muted">{t("sync.passwordHint")}</small>{/if}
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      {#if mode === "signUp"}<LegalNote />{/if}
      <div class="row">
        <button class="btn primary" disabled={busy || !email || !password}>
          {busy ? t("sync.syncing") : mode === "signIn" ? t("sync.signIn") : t("sync.signUp")}
        </button>
        <button type="button" class="link" onclick={() => show(mode === "signIn" ? "signUp" : "signIn")}>
          {mode === "signIn" ? t("sync.noAccount") : t("sync.haveAccount")}
        </button>
        {#if mode === "signIn"}
          <button type="button" class="link" onclick={() => show("reset")}>{t("reset.forgot")}</button>
          <button type="button" class="link" onclick={() => show("code")}>{t("invite.codeInstead")}</button>
        {/if}
      </div>
    </form>
  {/if}

  {#if note}<p class="muted note">{note}</p>{/if}

  {#if info}
    <details bind:open={showServer}>
      <summary>{t("sync.selfHost")}</summary>
      <p class="muted small">{t("sync.selfHostText")}</p>
      <div class="server">
        <input class="field" placeholder={t("sync.serverUrl")} bind:value={serverUrl} aria-label={t("sync.serverUrl")} />
        <input class="field" placeholder={t("sync.serverKey")} bind:value={serverKey} aria-label={t("sync.serverKey")} />
        <button class="btn small" onclick={saveServer}>{t("sync.saveServer")}</button>
      </div>
      {#if serverError}<p class="err" role="alert">{serverError}</p>{/if}
    </details>
  {/if}
</section>

<style>
  section {
    padding: 24px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    margin-bottom: 16px;
    scroll-margin-top: calc(var(--topbar-h) + 16px);
  }
  header {
    margin-bottom: 18px;
  }
  h2 {
    font-size: 20px;
  }
  header p {
    margin: 4px 0 0;
    color: var(--slate);
    font-size: 14px;
    max-width: 70ch;
  }
  form {
    display: grid;
    gap: 6px;
    max-width: 380px;
  }
  label {
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
    margin-top: 6px;
  }
  .again {
    margin-top: 12px;
  }
  .account {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 0 4px rgba(107, 212, 154, 0.15);
  }
  .dot.err {
    background: var(--danger);
    box-shadow: 0 0 0 4px rgba(240, 122, 122, 0.15);
  }
  .who {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .who b {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .who span {
    font-size: 13px;
    color: var(--slate-2);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 12px;
  }
  .btn.small {
    height: 34px;
    padding: 0 14px;
    font-size: 13.5px;
  }
  .btn.danger.armed,
  .btn.danger:hover {
    background: rgba(240, 122, 122, 0.2);
    color: var(--danger);
  }
  .link {
    color: var(--slate-2);
    font-size: 13.5px;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .link:hover {
    color: var(--snow);
  }
  .err {
    color: var(--danger);
    margin: 8px 0 0;
  }
  .note {
    margin: 12px 0 0;
  }
  details {
    margin-top: 18px;
    color: var(--slate-2);
    font-size: 13.5px;
  }
  summary {
    cursor: pointer;
    width: fit-content;
  }
  .small {
    font-size: 12.5px;
  }
  .server {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 8px;
  }
  .server .field {
    flex: 1 1 240px;
    height: 38px;
  }
</style>
