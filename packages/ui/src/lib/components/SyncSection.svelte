<script lang="ts">
  import { api, inWeb } from "#lib/api.ts";
  import { errorTextOr, t, timeAgo } from "#lib/i18n/index.svelte.ts";
  import { isDesktopApp } from "#lib/platform.ts";
  import { loadUi } from "#lib/ui.svelte.ts";
  import { loadPlayerPrefs } from "#lib/playerPrefs.svelte.ts";
  import { loadProfiles } from "#lib/session.svelte.ts";
  import type { SyncInfo } from "#lib/types.ts";
  import Icon from "./Icon.svelte";
  import LegalNote from "./LegalNote.svelte";
  import ConfirmSignUp from "./ConfirmSignUp.svelte";
  import ResetPassword from "./ResetPassword.svelte";
  import CodeSignIn from "./CodeSignIn.svelte";
  import AccountManageNote from "./AccountManageNote.svelte";

  // `hasAccount` tells the page around it, which shows the family lock only with an account.
  let { hasAccount = $bindable(false) }: { hasAccount?: boolean } = $props();
  let info = $state<SyncInfo | null>(null);
  $effect(() => {
    hasAccount = !!info?.email;
  });
  let mode = $state<"signIn" | "signUp" | "reset" | "confirm" | "code">("signIn");
  let email = $state("");
  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  // Sign out: first click explains what leaves the device; "unsent" when changes didn't upload.
  let leaving = $state<"ask" | "unsent" | null>(null);
  // Where the backup made before leaving went (or why it didn't).
  let exported = $state<string | null>(null);
  // Signed out of a deleted account: what was here stayed.
  let kept = $state(false);
  let showServer = $state(false);
  let serverUrl = $state("");
  // Kept after saving: changing only the address doesn't mean typing the key again.
  let serverKey = $state("");
  let serverError = $state<string | null>(null);

  let refreshSeq = 0;
  let alive = true;
  async function refresh() {
    const seq = ++refreshSeq;
    const next = await api.syncStatus().catch(() => null);
    if (!alive || seq !== refreshSeq) return;
    info = next;
    // Not while the person is typing a server address.
    if (!showServer) serverUrl = info?.customUrl ?? "";
    // The server dropped this device's sign-in: the form to sign in again starts filled in.
    if (info?.needsSignIn && info.email && !email) email = info.email;
  }

  /** What an action answered: newer than any `refresh` still on its way. */
  function setInfo(next: SyncInfo) {
    ++refreshSeq;
    info = next;
  }

  $effect(() => {
    alive = true;
    refresh();
    const timer = setInterval(refresh, 30_000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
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
        setInfo(signedIn);
      } else {
        setInfo(await api.syncSignIn(email, password));
      }
      password = "";
      // Whoever has an account comes back to sign in, not to create another one.
      mode = "signIn";
      await loadProfiles();
    } catch (err) {
      error = errorTextOr(err, "err.sync_auth_failed");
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
      error = errorTextOr(err, "err.sync_failed");
    } finally {
      busy = false;
      await refresh();
    }
  }

  async function exportBackup() {
    busy = true;
    try {
      exported = t("settings.backupSaved", { path: await api.exportBackup() });
    } catch (e) {
      exported = t("settings.backupFailed", { error: errorTextOr(e, "err.unexpected") });
    } finally {
      busy = false;
    }
  }

  async function signOut(keep = false) {
    if (!leaving) {
      leaving = "ask";
      exported = null;
      return;
    }
    busy = true;
    error = null;
    try {
      kept = await api.syncSignOut(t("profile.default"), { force: !keep && leaving === "unsent", keep });
      leaving = null;
      // The browser has a fresh database. The next edit must not save the old account's prefs.
      if (inWeb && !kept) await Promise.all([loadUi(), loadPlayerPrefs()]);
      await loadProfiles();
    } catch (err) {
      if (String(err).includes("sync_unsent")) leaving = "unsent";
      else error = errorTextOr(err, "err.unexpected");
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
      setInfo(await api.syncConfigure(serverUrl, official ? "" : serverKey));
      if (official) serverKey = "";
      showServer = false;
    } catch (err) {
      serverError = errorTextOr(err, "settings.notSaved");
    }
  }

  function ago(ts: number | null | undefined): string {
    if (!ts) return t("sync.never");
    return t("sync.lastSync", { time: timeAgo(ts) });
  }
</script>

<section id="sync">
  <header>
    <h2>{t("settings.account")}</h2>
    <p>{t(info?.email ? "sync.textSignedIn" : inWeb ? "sync.textWeb" : "sync.text")}</p>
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
          {:else if info.error}{errorTextOr(info.error, "err.sync_failed")}
          {:else if info.pending}{t("sync.pending")}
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
    <details>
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
      <p class="muted small" role="alert">
        {#if leaving === "unsent" && info.needsSignIn}{t("sync.signOutRefused")}{/if}
        {leaving === "unsent" ? t("sync.signOutUnsent") : t("sync.signOutHint")}
        {#if leaving === "ask" && isDesktopApp}{t("sync.signOutCopy")}{/if}
      </p>
      <div role="status">{#if exported}<p class="small exported">{exported}</p>{/if}</div>
    {/if}
    <div class="row">
      {#if leaving === "unsent" && info.needsSignIn}
        <button class="btn small" onclick={() => signOut(true)} disabled={busy}>{t("sync.keepHere")}</button>
      {/if}
      {#if leaving === "unsent"}
        <button class="btn small" onclick={exportBackup} disabled={busy}>{t("settings.exportBackup")}</button>
      {/if}
      <button class="btn small danger" class:armed={!!leaving} onclick={() => signOut()} disabled={busy}>
        {leaving === "unsent" ? t("sync.signOutAnyway") : leaving ? t("sync.confirmSignOut") : t("sync.signOut")}
      </button>
      {#if leaving}<button class="btn small" onclick={() => (leaving = null)}>{t("common.cancel")}</button>{/if}
    </div>
    <!-- The password, the family lock, PINs, kids profiles and deleting the account are managed
         on the account's web page, as on Netflix (ADR 0007, R-SYNC-13). -->
    <AccountManageNote />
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
    {#if kept}<p class="muted small" role="status">{t("sync.kept")}</p>{/if}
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
        {:else}
          <!-- The password goes along with the code, which may have come before Tutio was closed. -->
          <button type="button" class="link" onclick={() => show("confirm")} disabled={busy || !email || password.length < 8}>
            {t("reset.haveCode")}
          </button>
        {/if}
      </div>
    </form>
  {/if}

  <!-- Signed in, the core refuses another server: signing out comes first. -->
  {#if info && !info.email}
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
    color: var(--slate-2);
    font-size: 14px;
    max-width: 70ch;
  }
  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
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
  /* A file's whole path, on a narrow phone too. */
  .exported {
    overflow-wrap: anywhere;
  }
  /* On a narrow phone the button goes under the account: what it says can be a whole sentence. */
  .account {
    display: flex;
    flex-wrap: wrap;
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
    flex: 1 1 130px;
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
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 12px;
  }
  /* Over this section's own `.small`. */
  .btn.small {
    font-size: 13.5px;
  }
  .link {
    padding: 0;
    text-align: start;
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
