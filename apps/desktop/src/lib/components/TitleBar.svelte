<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Icon from "./Icon.svelte";

  let { overlay = false }: { overlay?: boolean } = $props();
  const win = getCurrentWindow();
</script>

<header class="titlebar" class:overlay data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <img src="/brand/mark-dark-bg.png" alt="" width="18" height="17" />
    <span>Tutio</span>
  </div>
  <div class="controls">
    <button aria-label="Minimizar" onclick={() => win.minimize()}><Icon name="minimize" size={16} /></button>
    <button aria-label="Maximizar" onclick={() => win.toggleMaximize()}><Icon name="maximize" size={14} /></button>
    <button class="close" aria-label="Fechar" onclick={() => win.close()}><Icon name="close" size={16} /></button>
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-h);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-left: 16px;
    position: relative;
    z-index: 50;
  }
  .titlebar.overlay {
    position: fixed;
    inset: 0 0 auto 0;
    background: linear-gradient(rgba(0, 0, 0, 0.55), transparent);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    font-family: var(--font-display);
    font-weight: 650;
    font-size: 15px;
    letter-spacing: -0.01em;
  }
  .brand img {
    pointer-events: none;
  }
  .controls {
    display: flex;
    height: 100%;
  }
  .controls button {
    width: 46px;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--slate-2);
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .controls button:hover {
    background: var(--ink-3);
    color: var(--snow);
  }
  .controls .close:hover {
    background: #c42b1c;
    color: #fff;
  }
</style>
