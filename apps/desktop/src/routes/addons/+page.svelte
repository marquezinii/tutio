<script lang="ts">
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
</script>

<div class="addons">
  <h1>Addons</h1>
  <p class="muted lead">
    O Tutio é compatível com addons do Stremio. Cole a URL do <code>manifest.json</code> de um addon para instalá-lo.
    Você é responsável pelos addons que instala.
  </p>

  <form onsubmit={install}>
    <input class="field" placeholder="https://exemplo.com/manifest.json" bind:value={url} disabled={busy} />
    <button class="btn primary" disabled={busy}>
      <Icon name="plus" size={18} />{busy ? "Instalando…" : "Instalar"}
    </button>
  </form>
  {#if error}<p class="err">{error}</p>{/if}

  <ul>
    {#each addons as a (a.transportUrl)}
      <li>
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
        <button class="btn" onclick={() => remove(a)} aria-label={`Remover ${a.manifest.name}`}>
          <Icon name="trash" size={18} />Remover
        </button>
      </li>
    {/each}
  </ul>
</div>

<style>
  .addons {
    padding: 28px 40px 40px;
    max-width: 900px;
  }
  h1 {
    font-size: 28px;
  }
  .lead {
    margin: 8px 0 22px;
    max-width: 640px;
  }
  code {
    background: var(--ink-3);
    padding: 1px 6px;
    border-radius: 6px;
  }
  form {
    display: flex;
    gap: 10px;
  }
  form .field {
    flex: 1;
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
    border-radius: var(--radius-m);
    background: var(--ink-3);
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
  .tags span {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--ink-4);
    color: var(--slate-2);
  }
</style>
