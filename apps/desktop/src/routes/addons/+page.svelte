<script lang="ts">
  import { errorText, t } from "$lib/i18n/index.svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import type { Addon } from "$lib/types";

  let addons = $state<Addon[]>([]);
  let url = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  const load = () => api.addons().then((a) => (addons = a));
  $effect(() => {
    load();
  });

  async function install(e: SubmitEvent) {
    e.preventDefault();
    if (!url.trim()) return;
    busy = true;
    error = null;
    try {
      await api.installAddon(url);
      url = "";
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function remove(a: Addon) {
    await api.removeAddon(a.transportUrl);
    await load();
  }

  async function toggle(a: Addon) {
    await api.setAddonEnabled(a.transportUrl, !a.enabled);
    await load();
  }

  async function move(i: number, dir: -1 | 1) {
    const j = i + dir;
    if (j < 0 || j >= addons.length) return;
    const next = [...addons];
    [next[i], next[j]] = [next[j], next[i]];
    addons = next; // instant feedback, then persist
    await api.reorderAddons(next.map((a) => a.transportUrl));
  }
</script>

<div class="page addons">
  <h1 class="page-title">{t("addons.title")}</h1>
  <p class="muted lead">
    {t("addons.lead")} <a class="inline" href="/import">{t("addons.importLink")}</a>
  </p>

  <form onsubmit={install}>
    <input class="field" placeholder="https://exemplo.com/manifest.json" bind:value={url} disabled={busy} />
    <button class="btn primary" disabled={busy}>
      <Icon name="plus" size={18} />{busy ? t("addons.installing") : t("addons.install")}
    </button>
  </form>
  {#if error}<p class="err">{errorText(error)}</p>{/if}

  <ul>
    {#each addons as a, i (a.transportUrl)}
      <li class:off={!a.enabled}>
        <div class="order">
          <button class="icon-btn mini" onclick={() => move(i, -1)} disabled={i === 0} aria-label={t("addons.moveUp", { name: a.manifest.name })}>
            <Icon name="left" size={16} />
          </button>
          <button class="icon-btn mini" onclick={() => move(i, 1)} disabled={i === addons.length - 1} aria-label={t("addons.moveDown", { name: a.manifest.name })}>
            <Icon name="right" size={16} />
          </button>
        </div>
        <div class="logo">
          {#if a.manifest.logo}
            <img src={a.manifest.logo} alt="" loading="lazy" />
          {:else}
            <Icon name="addons" />
          {/if}
        </div>
        <div class="info">
          <div class="name">{a.manifest.name} <span class="muted">v{a.manifest.version}</span></div>
          {#if a.manifest.description}<div class="muted desc">{a.manifest.description}</div>{/if}
          <div class="tags">
            {#each a.manifest.types as t (t)}<span>{t}</span>{/each}
            {#if a.manifest.behaviorHints.p2p}<span>p2p</span>{/if}
          </div>
        </div>
        <label class="switch" title={a.enabled ? t("addons.enabled") : t("addons.disabled")}>
          <input type="checkbox" checked={a.enabled} onchange={() => toggle(a)} aria-label={t("addons.enable", { name: a.manifest.name })} />
          <span class="track" aria-hidden="true"></span>
        </label>
        <button class="icon-btn" onclick={() => remove(a)} aria-label={t("addons.removeNamed", { name: a.manifest.name })} title={t("common.remove")}>
          <Icon name="trash" size={18} />
        </button>
      </li>
    {/each}
  </ul>
</div>

<style>
  .addons {
    max-width: 900px;
  }
  .lead {
    margin: -12px 0 24px;
    font-size: 15px;
    max-width: 640px;
  }
  form {
    display: flex;
    gap: 10px;
  }
  form .field {
    flex: 1;
  }
  form .btn {
    height: 46px;
  }
  .err {
    color: var(--danger);
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 28px 0 0;
    display: grid;
    gap: 10px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 16px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
  }
  .logo {
    width: 52px;
    height: 52px;
    flex: 0 0 auto;
    border-radius: 12px;
    background: var(--ink-4);
    display: grid;
    place-items: center;
    overflow: hidden;
  }
  .logo img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .info {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-weight: 650;
  }
  .desc {
    font-size: 13px;
    margin-top: 2px;
  }
  .tags {
    display: flex;
    gap: 6px;
    margin-top: 8px;
  }
  .inline {
    color: var(--snow);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  li.off .logo,
  li.off .info {
    opacity: 0.45;
  }
  .order {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .mini {
    width: 26px;
    height: 22px;
    border-radius: 6px;
  }
  .mini :global(svg) {
    transform: rotate(90deg);
  }
  .mini:disabled {
    opacity: 0.25;
    cursor: default;
  }
  .switch {
    display: flex;
    align-items: center;
    cursor: pointer;
  }
  .switch input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .track {
    position: relative;
    width: 42px;
    height: 24px;
    border-radius: 999px;
    background: var(--ink-4);
    transition: background var(--t-fast);
  }
  .track::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--slate-2);
    transition:
      transform var(--t-med) var(--ease-out),
      background var(--t-fast);
  }
  .switch input:checked + .track {
    background: var(--snow);
  }
  .switch input:checked + .track::after {
    transform: translateX(18px);
    background: var(--ink);
  }
  .switch input:focus-visible + .track {
    outline: 2px solid var(--snow);
    outline-offset: 3px;
  }
  .tags span {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--ink-4);
    color: var(--slate-2);
  }
</style>
