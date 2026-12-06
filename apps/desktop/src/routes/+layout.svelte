<script lang="ts">
  import "@fontsource-variable/outfit";
  import "../app.css";
  import { onNavigate } from "$app/navigation";
  import { page } from "$app/state";
  import Icon from "$lib/components/Icon.svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";

  let { children } = $props();

  const nav = [
    { href: "/", icon: "home", label: "Início" },
    { href: "/search", icon: "search", label: "Buscar" },
    { href: "/library", icon: "library", label: "Biblioteca" },
    { href: "/addons", icon: "addons", label: "Addons" },
  ];
  const isPlayer = $derived(page.url.pathname.startsWith("/player"));
  const active = (href: string) =>
    href === "/" ? page.url.pathname === "/" : page.url.pathname.startsWith(href);

  // Smooth cross-fade between pages (View Transitions API, GPU-composited).
  onNavigate((navigation) => {
    if (!document.startViewTransition || navigation.to?.url.pathname.startsWith("/player")) return;
    return new Promise((resolve) => {
      document.startViewTransition(async () => {
        resolve();
        await navigation.complete;
      });
    });
  });
</script>

{#if isPlayer}
  {@render children()}
{:else}
  <div class="shell">
    <TitleBar />
    <div class="body">
      <nav class="sidebar" aria-label="Principal">
        {#each nav as item (item.href)}
          <a href={item.href} class:active={active(item.href)} aria-label={item.label} title={item.label}>
            <Icon name={item.icon} size={22} />
            <span>{item.label}</span>
          </a>
        {/each}
        <div class="spacer"></div>
        <a href="/settings" class:active={active("/settings")} aria-label="Ajustes" title="Ajustes">
          <Icon name="settings" size={22} />
          <span>Ajustes</span>
        </a>
      </nav>
      <main>
        {@render children()}
      </main>
    </div>
  </div>
{/if}

<style>
  .shell {
    height: 100vh;
    display: flex;
    flex-direction: column;
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .sidebar {
    width: var(--sidebar-w);
    flex: 0 0 auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 12px 0 16px;
  }
  .sidebar a {
    width: 60px;
    padding: 10px 0 8px;
    border-radius: var(--radius-m);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    color: var(--slate);
    font-size: 10.5px;
    font-weight: 600;
    transition:
      color var(--t-fast),
      background var(--t-fast);
  }
  .sidebar a:hover {
    color: var(--snow);
    background: var(--ink-2);
  }
  .sidebar a.active {
    color: var(--snow);
    background: var(--ink-3);
  }
  .spacer {
    flex: 1;
  }
  main {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    overflow-x: hidden;
    border-top-left-radius: var(--radius-l);
    background: var(--ink-2);
    view-transition-name: main;
  }
  :global(::view-transition-old(main)),
  :global(::view-transition-new(main)) {
    animation-duration: 180ms;
  }
</style>
