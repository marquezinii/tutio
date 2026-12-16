<script lang="ts">
  import { api } from "$lib/api";
  import { errorText, t } from "$lib/i18n/index.svelte";
  import { loadProfiles } from "$lib/session.svelte";
  import type { SyncInfo } from "$lib/types";
  import Icon from "./Icon.svelte";
  import LegalNote from "./LegalNote.svelte";
  import ConfirmSignUp from "./ConfirmSignUp.svelte";
  import ResetPassword from "./ResetPassword.svelte";

  let info = $state<SyncInfo | null>(null);
  let mode = $state<"signIn" | "signUp" | "reset" | "confirm">("signIn");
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
  let serverKey = $state("");

  async function refresh() {
    info = await api.syncStatus().catch(() => null);
    // Not while the person is typing a server address.
    if (!showServer) serverUrl = info?.customUrl ?? "";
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
    error = null;
    try {
      info = await api.syncConfigure(serverUrl, serverKey);
      serverKey = "";
      showServer = false;
    } catch (err) {
      error = errorText(err);
    }
  }

  function ago(ts: number | null | undefined): string {
    if (!ts) return t("sync.never");
    const mins = Math.floor((Date.now() / 1000 - ts) / 60);
    return t("sync.lastSync", { time: mins < 1 ? t("sync.justNow") : t("sync.minutesAgo", { n: mins }) });
  }
</script>

<section id="sync">
  <header>
    <h2>{t("sync.title")}</h2>
    <p>{t("sync.text")}</p>
  </header>

  {#if info && !info.available}
    <p class="muted">{t("sync.unavailable")}</p>
  {:else if info?.email}
    <div class="account">
      <span class="dot" class:err={!!info.error} aria-hidden="true"></span>
      <div class="who">
        <b>{t("sync.signedInAs", { email: info.email })}</b>
        <span>{info.error ? errorText(info.error) : ago(info.lastSync)}</span>
      </div>
      <button class="btn" onclick={syncNow} disabled={busy}>
        <Icon name="check" size={16} />{busy ? t("sync.syncing") : t("sync.now")}
      </button>
    </div>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    {#if leaving}
      <p class="muted small" role="alert">{leaving === "unsent" ? t("sync.signOutUnsent") : t("sync.signOutHint")}</p>
    {/if}
    <div class="row">
      <button class="btn small" class:armed={!!leaving} onclick={signOut} disabled={busy}>
        {leaving === "unsent" ? t("sync.signOutAnyway") : leaving ? t("sync.confirmSignOut") : t("sync.signOut")}
      </button>
      {#if leaving}<button class="btn small" onclick={() => (leaving = null)}>{t("common.cancel")}</button>{/if}
      <button class="btn small danger" class:armed onclick={deleteAccount} disabled={busy}>
        <Icon name="trash" size={14} />{armed ? t("sync.confirmDelete") : t("sync.deleteAccount")}
      </button>
    </div>
  {:else if info && mode === "confirm"}
    <ConfirmSignUp
      {email}
      {password}
      ondone={async () => {
        password = "";
        mode = "signIn";
        await refresh();
        await loadProfiles();
      }}
      onback={() => ((mode = "signUp"), (error = null))}
    />
  {:else if info && mode === "reset"}
    <ResetPassword
      bind:email
      ondone={async () => {
        mode = "signIn";
        await refresh();
        await loadProfiles();
      }}
      oncancel={() => ((mode = "signIn"), (error = null))}
    />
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
        <button type="button" class="link" onclick={() => ((mode = mode === "signIn" ? "signUp" : "signIn"), (error = null))}>
          {mode === "signIn" ? t("sync.noAccount") : t("sync.haveAccount")}
        </button>
        {#if mode === "signIn"}
          <button type="button" class="link" onclick={() => ((mode = "reset"), (error = null))}>{t("reset.forgot")}</button>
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
