<script lang="ts">
  import { t, errorTextOr } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import type { CustomList, MetaPreview } from "$lib/types";
  import Icon from "./Icon.svelte";

  // "Lists" on a title page: which of the profile's own lists hold this title (R-LIB-8), a
  // box to put it in or take it out of each, and a new list made on the spot.
  let { meta, onerror }: { meta: MetaPreview; onerror: (text: string) => void } = $props();

  let open = $state(false);
  let lists = $state<CustomList[] | null>(null);
  let holding = $state(new Set<string>());
  let name = $state("");
  let busy = $state(false);
  let root = $state<HTMLDivElement>();

  async function load() {
    try {
      const [all, with_] = await Promise.all([api.lists(), api.listsWith(meta.id)]);
      lists = all;
      holding = new Set(with_);
    } catch (e) {
      lists = [];
      onerror(errorTextOr(e, "lists.saveFailed"));
    }
  }

  function toggleOpen() {
    open = !open;
    if (open) load();
  }

  async function toggle(uid: string) {
    const had = holding.has(uid);
    const next = new Set(holding);
    if (had) next.delete(uid);
    else next.add(uid);
    holding = next;
    try {
      if (had) await api.removeFromList(uid, meta.id);
      else await api.addToList(uid, meta);
    } catch (e) {
      // Back as it was: the box shows what the list holds.
      const back = new Set(holding);
      if (had) back.add(uid);
      else back.delete(uid);
      holding = back;
      onerror(errorTextOr(e, "lists.saveFailed"));
    }
  }

  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim() || busy) return;
    busy = true;
    try {
      const list = await api.createList(name);
      await api.addToList(list.uid, meta);
      name = "";
      await load();
    } catch (err) {
      onerror(errorTextOr(err, "lists.saveFailed"));
    } finally {
      busy = false;
    }
  }

  // Closes on Escape and on a click outside.
  $effect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (root && !root.contains(e.target as Node)) open = false;
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  });
</script>

<div class="picker" bind:this={root}>
  <button class="btn glass" aria-expanded={open} aria-controls="list-picker" onclick={toggleOpen}>
    <Icon name="library" size={18} />
    <span>{t("lists.button")}</span>
  </button>
  {#if open}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div id="list-picker" class="panel" onkeydown={(e) => e.key === "Escape" && (open = false)}>
      <b>{t("lists.pickerTitle")}</b>
      {#if lists === null}
        <p class="muted small">…</p>
      {:else if lists.length === 0}
        <p class="muted small">{t("lists.none")}</p>
      {:else}
        <div class="boxes" role="group" aria-label={t("lists.pickerTitle")}>
          {#each lists as l (l.uid)}
            <label>
              <input type="checkbox" checked={holding.has(l.uid)} onchange={() => toggle(l.uid)} />
              <span>{l.name}</span>
            </label>
          {/each}
        </div>
      {/if}
      <form onsubmit={create}>
        <input class="field" bind:value={name} maxlength="40" placeholder={t("lists.namePlaceholder")} aria-label={t("lists.new")} />
        <button class="btn small" type="submit" disabled={!name.trim() || busy}>{t("lists.create")}</button>
      </form>
    </div>
  {/if}
</div>

<style>
  .picker {
    position: relative;
    display: inline-flex;
  }
  .panel {
    position: absolute;
    z-index: 20;
    top: calc(100% + 8px);
    left: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: 280px;
    padding: 14px;
    border-radius: 12px;
    background: var(--ink-2);
    border: 1px solid var(--line);
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
  }
  .boxes {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 240px;
    overflow: auto;
  }
  .boxes label {
    display: flex;
    align-items: center;
    gap: 10px;
    cursor: pointer;
  }
  form {
    display: flex;
    gap: 8px;
  }
  form .field {
    flex: 1;
    min-width: 0;
  }
</style>
