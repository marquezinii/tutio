<script lang="ts">
  import { tick } from "svelte";
  import { AWAY_MS, api } from "#lib/api.ts";
  import { activeProfile } from "#lib/session.svelte.ts";
  import { busyWhileOpen } from "#lib/idle.svelte.ts";
  import { errorTextOr, t, tn } from "#lib/i18n/index.svelte.ts";
  import { MAX_FILE, readWatchlist } from "#lib/watchlist.ts";

  // A list of titles, from IMDb or from another Tutio, into the library of whoever is watching:
  // what is in it first, then the import (R-IMP-4).
  const ROUND = 200;
  const owner = activeProfile();
  let preview = $state.raw<ReturnType<typeof readWatchlist> | null>(null);
  let busy = $state(false);
  let error = $state("");
  let done = $state<{ added: number; left: number } | null>(null);
  let paste = $state("");
  let shown = $state(ROUND);
  // Each step takes the place of the one before it: the keyboard and the screen reader go along.
  let told = $state<HTMLElement>();
  let picker = $state<HTMLInputElement>();

  const begun = $derived(!!preview || !!paste.trim());
  $effect(() => (begun ? busyWhileOpen() : undefined));

  const summary = $derived(
    preview &&
      [
        tn("csv.new", preview.items.length),
        preview.duplicates && tn("csv.duplicates", preview.duplicates),
        preview.skipped && tn("csv.skipped", preview.skipped),
      ]
        .filter(Boolean)
        .join(" · "),
  );

  async function review(data: File | string) {
    done = null;
    error = "";
    busy = true;
    shown = ROUND;
    try {
      if (typeof data !== "string" && data.size > MAX_FILE) throw Error("csv.tooBig");
      const text = typeof data === "string" ? data : await data.text();
      const library = await api.library().catch(() => null);
      if (!library) error = t("library.readFailed");
      else preview = readWatchlist(text, library);
    } catch (e) {
      error = t((e as Error).message === "csv.tooBig" ? "csv.tooBig" : "csv.columns");
    } finally {
      busy = false;
    }
    if (!preview) return;
    await tick();
    told?.focus();
  }

  async function save() {
    if (!owner || !preview || busy) return;
    busy = true;
    error = "";
    try {
      done = { added: await api.importWatchlist(owner.uid, preview.items), left: preview.left };
      preview = null;
      paste = "";
      await tick();
      told?.focus();
    } catch (e) {
      error = errorTextOr(e, "library.saveFailed");
    } finally {
      busy = false;
    }
  }

  async function cancel() {
    preview = null;
    error = "";
    await tick();
    picker?.focus();
  }
</script>

<h2>{t("csv.title")}</h2>
{#if done}
  <p bind:this={told} tabindex="-1">
    {tn("csv.added", done.added)}
    {#if done.left}{tn("csv.left", done.left)}{/if}
  </p>
  <a href="/library" class="btn primary">{t("library.title")}</a>
  {#if done.left}<button class="btn" onclick={() => (done = null)}>{t("csv.import")}</button>{/if}
{:else if preview}
  <p bind:this={told} tabindex="-1">
    {summary}
    {#if preview.left}<br />{tn("csv.left", preview.left)}{/if}
  </p>
  {#if preview.items.length}
    <ul>
      {#each preview.items.slice(0, shown) as item (item.metaId)}<li>{item.name} <small class="muted">{item.metaId}</small></li>{/each}
      {#if preview.items.length > shown}
        <li><button class="btn small" onclick={() => (shown += ROUND)}>{t("common.more")}</button></li>
      {/if}
    </ul>
    <button class="btn primary" onclick={save} disabled={busy || !owner}>{t("import.run")}</button>
  {/if}
  <button class="btn" disabled={busy} onclick={cancel}>{t("common.cancel")}</button>
{:else}
  <p class="muted">{t("csv.help", { name: owner?.name ?? "" })}</p>
  <label class={["btn file", { disabled: busy }]}>
    {t("csv.choose")}
    <input
      bind:this={picker}
      type="file"
      accept=".csv,text/csv"
      disabled={busy}
      onclick={() => api.holdUpdates(AWAY_MS)}
      onchange={(e) => {
        const file = e.currentTarget.files?.[0];
        e.currentTarget.value = "";
        if (file) void review(file);
      }}
    />
  </label>
  <textarea class="field" rows="3" disabled={busy} bind:value={paste} placeholder={t("csv.paste")} aria-label={t("csv.paste")}></textarea>
  <button class="btn" disabled={busy || !paste.trim()} onclick={() => review(paste)}>{t("csv.review")}</button>
{/if}
{#if error}<p class="err" role="alert">{error}</p>{/if}

<style>
  h2 {
    font-size: 20px;
  }
  p,
  ul {
    margin: 14px 0;
    overflow-wrap: anywhere;
  }
  p:focus {
    outline: none;
  }
  textarea {
    width: 100%;
    margin: 14px 0;
    resize: vertical;
  }
  ul {
    max-height: 30vh;
    overflow: auto;
  }
  .file {
    position: relative;
  }
  .file input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .file:focus-within {
    outline: 2px solid var(--snow);
    outline-offset: 3px;
  }
  .file.disabled {
    opacity: 0.55;
    pointer-events: none;
  }
  .err {
    color: var(--danger);
  }
</style>
