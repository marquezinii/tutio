<script lang="ts">
  import { tick } from "svelte";
  import WatchlistImport from "./WatchlistImport.svelte";
  import { api } from "#lib/api.ts";
  import { errorTextOr, t, tn } from "#lib/i18n/index.svelte.ts";
  import Icon from "./Icon.svelte";
  import { nuvioHere } from "#lib/platform.ts";
  import { isKids, loadProfiles } from "#lib/session.svelte.ts";
  import type { ImportPreview, ImportReport } from "#lib/types.ts";

  /**
   * Bringing data over from Nuvio or Stremio (J-4), and lists of titles (R-IMP-4): the Import
   * page, and step 1 of the first-launch guide. `oncontinue`: what the button after a finished
   * import does (the page leaves it out: the button goes home). `list`: opens on the lists.
   */
  let { oncontinue, list = false }: { oncontinue?: () => void; list?: boolean } = $props();

  // A list brings nothing that plays, which is what the guide's step is for.
  const lists = $derived(!oncontinue && !isKids());
  // svelte-ignore state_referenced_locally
  let source = $state<"nuvio" | "stremio" | "csv">(list && lists ? "csv" : nuvioHere ? "nuvio" : "stremio");
  let nuvio = $state<ImportPreview[] | null | undefined>(undefined);
  let separate = $state(true);
  let email = $state("");
  let password = $state("");
  let authKey = $state("");
  let useKey = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  // What came, in the form's place: under it, nobody saw that it was over.
  let report = $state<ImportReport | null>(null);
  let done = $state<HTMLElement>();

  $effect(() => {
    if (!nuvioHere) return;
    api
      .importOrigins()
      .then((s) => {
        nuvio = s.nuvio;
        if (!s.nuvio && source === "nuvio") source = "stremio";
      })
      .catch(() => (nuvio = null));
  });

  const totals = $derived(
    (nuvio ?? []).reduce(
      (sum, p) => ({ progress: sum.progress + p.progress, watched: sum.watched + p.watched, library: sum.library + p.library }),
      { progress: 0, watched: 0, library: 0 },
    ),
  );
  const addonCount = $derived(Math.max(0, ...(nuvio ?? []).map((p) => p.addons)));

  function from(origin: typeof source) {
    source = origin;
    report = null;
    error = null;
  }

  async function run(e: SubmitEvent) {
    e.preventDefault();
    if (!canRun) return;
    busy = true;
    error = null;
    report = null;
    try {
      report =
        source === "nuvio"
          ? await api.importNuvio(separate)
          : await api.importStremio(useKey ? { authKey } : { email, password });
      password = "";
      await tick();
      done?.focus();
      await loadProfiles();
    } catch (e) {
      error = errorTextOr(e, "err.unexpected");
    } finally {
      busy = false;
    }
  }

  const canRun = $derived.by(() => {
    if (busy) return false;
    if (source === "nuvio") return !!nuvio?.length;
    if (useKey) return authKey.trim().length > 8;
    return email.includes("@") && password.length > 0;
  });
</script>

<div>
  {#if nuvioHere || lists}
    <!-- Toggle buttons, not tabs: tabs promise arrow keys and a tab panel this row doesn't have. -->
    <div class="origins" role="group" aria-label={t("import.source")}>
      {#if nuvioHere}
        <button aria-pressed={source === "nuvio"} class:active={source === "nuvio"} disabled={busy} onclick={() => from("nuvio")}>
          <span class="src-name">Nuvio</span>
          <span class="src-note">
            {#if nuvio === undefined}{t("import.searching")}{:else if nuvio}{t("import.nuvioFound")}{:else}{t("import.nuvioMissing")}{/if}
          </span>
        </button>
      {/if}
      <button aria-pressed={source === "stremio"} class:active={source === "stremio"} disabled={busy} onclick={() => from("stremio")}>
        <span class="src-name">Stremio</span>
        <span class="src-note">{t("import.stremioNote")}</span>
      </button>
      {#if lists}
        <button disabled={busy} aria-pressed={source === "csv"} class={{ active: source === "csv" }} onclick={() => from("csv")}>
          <span class="src-name">IMDb CSV</span>
          <span class="src-note">{t("csv.title")}</span>
        </button>
      {/if}
    </div>
  {/if}

  {#if source === "csv" && lists}
    <section class="panel"><WatchlistImport /></section>
  {:else if report}
    <section class="panel" role="status">
      <h2 bind:this={done} tabindex="-1">{t("import.done")}</h2>
      <ul class="lines">
        {#each report.profiles as p, i (`${p.name}:${i}`)}
          <li>
            <b>{p.name}</b>
            <span>{t("import.profileLine", { progress: p.progress, seen: p.watched, library: p.library })}</span>
          </li>
        {/each}
        <li><b>{t("nav.addons")}</b><span>{t("import.addonsLine", { n: report.addonsAdded })}</span></li>
      </ul>
      {#if report.addonsFailed.length}
        <p class="muted small">
          {tn("import.addonsFailed", report.addonsFailed.length, { list: report.addonsFailed.join(", ") })}
        </p>
      {/if}
      {#if report.addonsLocked}<p class="muted small">{tn("import.addonsLocked", report.addonsLocked)}</p>{/if}
      {#if oncontinue}
        <button class="btn primary" onclick={oncontinue}>{t("onboarding.next")}</button>
      {:else}
        <a class="btn primary" href="/">{t("import.goHome")}</a>
      {/if}
    </section>
  {:else}
  <form class="panel" onsubmit={run}>
    {#if source === "nuvio"}
      {#if nuvio}
        <h2>{t("import.whatComes")}</h2>
        <ul class="stats">
          <li><b>{addonCount}</b><span>{t("import.addons")}</span></li>
          <li><b>{totals.progress}</b><span>{t("import.inProgress")}</span></li>
          <li><b>{totals.watched}</b><span>{t("import.seen")}</span></li>
          <li><b>{totals.library}</b><span>{t("import.inLibrary")}</span></li>
        </ul>
        {#if nuvio.length > 1}
          <fieldset>
            <legend>{t("import.nuvioProfiles")}: {nuvio.map((p) => p.name).join(", ")}</legend>
            <label class="opt">
              <input type="radio" bind:group={separate} value={true} />
              <span><b>{t("import.keepSeparate")}</b><small>{t("import.keepSeparateText")}</small></span>
            </label>
            <label class="opt">
              <input type="radio" bind:group={separate} value={false} />
              <span><b>{t("import.merge")}</b><small>{t("import.mergeText")}</small></span>
            </label>
          </fieldset>
        {/if}
        <p class="fine muted">{t("import.nuvioNote")}</p>
      {:else if nuvio === null}
        <h2>{t("import.nuvioNotFound")}</h2>
        <p class="muted">{t("import.nuvioNotFoundText")}</p>
      {/if}
    {:else}
      <h2>{t("import.stremioTitle")}</h2>
      <p class="muted small">{t("import.stremioText")}</p>
      {#if !useKey}
        <label class="field-label" for="st-email">{t("import.email")}</label>
        <input id="st-email" class="field" type="email" autocomplete="username" bind:value={email} placeholder={t("import.emailPlaceholder")} />
        <label class="field-label" for="st-pass">{t("import.password")}</label>
        <input id="st-pass" class="field" type="password" autocomplete="current-password" bind:value={password} />
        <p class="fine muted">{t("import.facebook")}</p>
      {:else}
        <label class="field-label" for="st-key">{t("import.authKey")}</label>
        <input id="st-key" class="field mono" bind:value={authKey} placeholder={t("import.authKeyPlaceholder")} />
        <p class="fine muted">
          {t("import.authKeyHelp")} <code>JSON.parse(localStorage.profile).auth.key</code>
        </p>
      {/if}
      <button type="button" class="link" onclick={() => (useKey = !useKey)}>
        {useKey ? t("import.useEmail") : t("import.useKey")}
      </button>
    {/if}

    {#if error}<p class="err" role="alert">{error}</p>{/if}

    <div class="go">
      <button class="btn primary" disabled={!canRun}>
        {#if busy}<span class="spin" aria-hidden="true"></span>{t("import.running")}{:else}<Icon name="check" size={18} />{t("import.run")}{/if}
      </button>
    </div>
  </form>
  {/if}
</div>

<style>
  .origins {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr));
    gap: 12px;
    margin-bottom: 14px;
  }
  .origins button {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 18px 20px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    box-shadow: inset 0 0 0 1px var(--line);
    text-align: left;
    transition:
      background var(--t-fast),
      box-shadow var(--t-fast);
  }
  .origins button:hover {
    background: var(--ink-3);
  }
  .origins button.active {
    background: var(--ink-3);
    box-shadow: inset 0 0 0 2px var(--snow);
  }
  .src-name {
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: 650;
  }
  .src-note {
    font-size: 13px;
    color: var(--slate-2);
  }
  .panel {
    padding: 24px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    margin-bottom: 14px;
  }
  .panel h2 {
    font-size: 20px;
    margin-bottom: 14px;
  }
  .stats {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 10px;
  }
  .stats li {
    display: flex;
    flex-direction: column;
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .stats b {
    font-family: var(--font-display);
    font-size: 28px;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
  }
  .stats span {
    font-size: 13px;
    color: var(--slate-2);
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 20px 0 0;
    display: grid;
    gap: 8px;
  }
  legend {
    font-weight: 650;
    margin-bottom: 8px;
  }
  .opt {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 12px 14px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    cursor: pointer;
  }
  .opt input {
    margin-top: 4px;
    accent-color: var(--snow);
  }
  .opt span {
    display: flex;
    flex-direction: column;
  }
  .opt small {
    color: var(--slate-2);
    font-size: 13px;
  }
  .fine {
    font-size: 12.5px;
    margin: 16px 0 0;
  }
  .small {
    font-size: 13.5px;
    margin: -6px 0 16px;
  }
  .field-label {
    display: block;
    margin: 12px 0 6px;
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .panel .field {
    width: min(420px, 100%);
  }
  .mono {
    font-family: ui-monospace, Consolas, monospace;
  }
  code {
    background: var(--ink-3);
    padding: 1px 6px;
    border-radius: 6px;
    user-select: text;
  }
  h2:focus {
    outline: none;
  }
  .link {
    display: block;
    margin-top: 14px;
    padding: 0;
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
    margin: 16px 0 0;
  }
  .go {
    margin-top: 22px;
  }
  .spin {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 2px solid rgba(13, 16, 25, 0.25);
    border-top-color: var(--ink);
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .lines {
    list-style: none;
    padding: 0;
    margin: 0 0 18px;
    display: grid;
    gap: 6px;
  }
  .lines li {
    display: flex;
    gap: 12px;
  }
  .lines span {
    color: var(--slate-2);
  }
  @media (max-width: 760px) {
    .stats {
      grid-template-columns: repeat(2, 1fr);
    }
  }
</style>
