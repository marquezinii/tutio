<script lang="ts">
  import { t, errorTextOr } from "#lib/i18n/index.svelte.ts";
  import { api } from "#lib/api.ts";
  import { closeOnBack } from "#lib/back.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import type { CustomList, MetaPreview } from "#lib/types.ts";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";

  // "Lists" on a title page: which of the profile's own lists hold this title (R-LIB-8), a
  // box to put it in or take it out of each, and a new list made on the spot.
  let { meta, onerror }: { meta: MetaPreview; onerror: (text: string) => void } = $props();

  let open = $state(false);
  let lists = $state<CustomList[] | null>(null);
  let holding = $state(new Set<string>());
  let name = $state("");
  let busy = $state(false);
  // The phone's sheet: its last row became the new list's name.
  let naming = $state(false);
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
    naming = false;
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
      // It exists from here on: trying again after a failed add must not make a second one.
      name = "";
      try {
        await api.addToList(list.uid, meta);
      } finally {
        await load();
        naming = false;
      }
    } catch (err) {
      onerror(errorTextOr(err, "lists.saveFailed"));
    } finally {
      busy = false;
    }
  }

  // The phone's Back closes the open picker, not the title's page (as the trailer does).
  $effect(() => {
    if (open) return closeOnBack(() => (open = false));
  });

  // Kept on screen: opens upwards when the space below is taken (a phone's bottom bar, the
  // window's edge) and slides left when it would leave the screen on the right. The title page
  // is its own stacking context, so a z-index alone can't lift it over the bottom bar.
  let panel = $state<HTMLElement | null>(null);
  let up = $state(false);
  let shift = $state(0);
  $effect(() => {
    // Measured again when the lists arrive or one is made: the panel grows with them.
    void lists;
    if (!open || !panel || !root) return;
    // Measured from the button (which never moves) and the panel's own size, so a position
    // left over from the last time it opened can't skew the answer.
    const trigger = root.getBoundingClientRect();
    const h = panel.offsetHeight;
    const w = panel.offsetWidth;
    const bar = document.querySelector("nav.bottom")?.getBoundingClientRect();
    const floor = Math.min(window.innerHeight, bar?.top ?? window.innerHeight) - 8;
    up = trigger.bottom + 8 + h > floor && h + 16 < trigger.top;
    shift = Math.min(0, window.innerWidth - 8 - (trigger.left + w));
  });

  // Closes on Escape (the button that opened it has the focus at first) and on a click outside.
  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || !open) return;
    e.preventDefault();
    open = false;
    root?.querySelector("button")?.focus();
  }
  $effect(() => {
    // Over a sheet the page is dimmed, and a tap there closes it.
    if (!open || layout.mobile) return;
    const away = (e: PointerEvent) => {
      if (root && !root.contains(e.target as Node)) open = false;
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  });
</script>

{#snippet choices()}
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
{/snippet}

{#snippet making()}
  <form onsubmit={create}>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field" bind:value={name} maxlength="40" placeholder={t("lists.namePlaceholder")} aria-label={t("lists.new")} autofocus={naming} />
    <button class="btn" class:primary={naming} type="submit" disabled={!name.trim() || busy}>{t("lists.create")}</button>
  </form>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="picker" bind:this={root} onkeydown={onKey}>
  <button class="btn glass tip" aria-expanded={open} aria-controls="list-picker" onclick={toggleOpen}>
    <Icon name="library" size={20} />
    <span>{t("lists.button")}</span>
  </button>
  {#if open && layout.mobile}
    <Sheet id="list-picker" title={t("lists.pickerTitle")} onclose={() => (open = false)}>
      <div class="rows">
        {@render choices()}
        {#if naming}
          {@render making()}
        {:else}
          <button class="new" onclick={() => (naming = true)}><Icon name="plus" size={20} />{t("lists.new")}</button>
        {/if}
      </div>
    </Sheet>
  {:else if open}
    <div id="list-picker" class="panel" class:up bind:this={panel} style:translate="{shift}px 0">
      <b>{t("lists.pickerTitle")}</b>
      {@render choices()}
      {@render making()}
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
    width: min(280px, calc(100vw - 16px));
    padding: 14px;
    border-radius: 12px;
    background: var(--ink-2);
    border: 1px solid var(--line);
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
  }
  .panel.up {
    top: auto;
    bottom: calc(100% + 8px);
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
  .boxes input {
    flex: none;
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--snow);
  }
  form {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  form .field {
    flex: 1;
    min-width: 0;
    height: 40px;
  }
  form .btn {
    height: 40px;
    padding: 0 16px;
  }

  /* --- phone: rows a thumb can hit, in a sheet --- */
  .rows {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 4px 0 calc(12px + var(--safe-bottom));
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .rows p {
    margin: 0;
    padding: 8px 24px 12px;
  }
  .rows .boxes {
    flex: none;
    gap: 0;
    max-height: none;
    overflow: visible;
  }
  .rows label,
  .new {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 52px;
    padding: 6px 24px;
    font-size: 16px;
    font-weight: 600;
    text-align: left;
  }
  .rows label span {
    order: -1;
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .rows label:active,
  .new:active {
    background: rgba(245, 245, 245, 0.07);
  }
  .rows .boxes input {
    appearance: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1.5px rgba(245, 245, 245, 0.4);
    transition: background 140ms ease;
  }
  .rows .boxes input:checked {
    background: var(--snow);
    box-shadow: none;
  }
  .rows .boxes input:checked::after {
    content: "";
    width: 6px;
    height: 11px;
    border: solid var(--ink);
    border-width: 0 2.2px 2.2px 0;
    translate: 0 -1.5px;
    rotate: 45deg;
  }
  /* A contrast theme takes away what these are drawn with. */
  @media (forced-colors: active) {
    .rows .boxes input {
      appearance: auto;
    }
    .rows .boxes input:checked::after {
      display: none;
    }
  }
  .new {
    flex: none;
    color: var(--slate-2);
  }
  .rows form {
    flex: none;
    padding: 6px 24px;
  }
  .rows form :is(.field, .btn) {
    height: 46px;
  }
</style>
