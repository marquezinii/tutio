<script lang="ts">
  import { api } from "#lib/api.ts";
  import { activeProfile } from "#lib/session.svelte.ts";
  import { errorTextOr, t } from "#lib/i18n/index.svelte.ts";
  import { MAX_FILE, readWatchlist } from "#lib/watchlist.ts";

  let { oncontinue }: { oncontinue?: () => void } = $props();
  const owner = activeProfile();
  let preview = $state.raw<ReturnType<typeof readWatchlist> | null>(null);
  let busy = $state(false);
  let error = $state("");
  let added = $state<number | null>(null);
  let paste = $state("");

  async function review(data: File | string) {
    preview = null;
    added = null;
    error = "";
    busy = true;
    try {
      if (typeof data !== "string" && data.size > MAX_FILE) throw Error();
      const text = typeof data === "string" ? data : await data.text();
      const library = await api.library().catch(() => null);
      if (!library) error = t("library.readFailed");
      else preview = readWatchlist(text, library);
    } catch {
      error = t("csv.invalid");
    } finally {
      busy = false;
    }
  }

  async function save() {
    if (!owner || !preview || busy) return;
    busy = true;
    error = "";
    try {
      added = await api.importWatchlist(owner.uid, preview.items);
      preview = null;
      paste = "";
    } catch (e) {
      error = errorTextOr(e, "library.saveFailed");
    } finally {
      busy = false;
    }
  }
</script>

<h2>{t("csv.title")}</h2>
<p class="muted">{t("csv.help", { name: owner?.name ?? "" })}</p>
{#if added !== null}
  <p role="status">{t("csv.added", { n: added })}</p>
  {#if oncontinue}
    <button class="btn primary" onclick={oncontinue}>{t("onboarding.next")}</button>
  {:else}
    <a href="/library" class="btn primary">{t("library.title")}</a>
  {/if}
{:else if preview}
  <p role="status">{t("csv.summary", { n: preview.items.length, duplicates: preview.duplicates, skipped: preview.skipped })}</p>
  {#if preview.items.length}
    <ul>
      {#each preview.items as item (item.metaId)}<li>{item.name} <small class="muted">{item.metaId}</small></li>{/each}
    </ul>
    <button class="btn primary" onclick={save} disabled={busy || !owner}>{t("import.run")}</button>
  {/if}
  <button class="btn" disabled={busy} onclick={() => { preview = null; error = ""; }}>{t("common.cancel")}</button>
{:else}
  <input type="file" accept=".csv,text/csv" aria-label={t("csv.title")} disabled={busy}
    onchange={(e) => {
      const file = e.currentTarget.files?.[0];
      e.currentTarget.value = "";
      if (file) void review(file);
    }} />
  <textarea class="field" rows="3" disabled={busy} maxlength={MAX_FILE} bind:value={paste}
    placeholder={t("csv.paste")} aria-label={t("csv.paste")}></textarea>
  <button class="btn" disabled={busy || !paste.trim()} onclick={() => review(paste)}>{t("csv.review")}</button>
{/if}
{#if error}<p role="alert">{error}</p>{/if}

<style>
  h2 { font-size: 20px; }
  p, input, textarea, ul { display: block; margin: 14px 0; max-width: 100%; }
  textarea { width: 100%; resize: vertical; }
  ul { max-height: 30vh; overflow: auto; overflow-wrap: anywhere; }
  [role="alert"] { color: var(--danger); }
</style>
