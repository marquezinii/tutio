<script lang="ts">
  import "@fontsource-variable/outfit";
  import "../app.css";
  import { onNavigate } from "$app/navigation";
  import { page } from "$app/state";
  import ProfileGate from "$lib/components/ProfileGate.svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import UpdateDialog from "$lib/components/UpdateDialog.svelte";
  import { api } from "$lib/api";
  import { setLocale, systemLocale, LOCALES, type Locale } from "$lib/i18n/index.svelte";
  import { loadProfiles, session } from "$lib/session.svelte";
  import { startupCheck } from "$lib/updater.svelte";

  let { children } = $props();

  const isPlayer = $derived(page.url.pathname.startsWith("/player"));
  let scrollY = $state(0);
  // Only flips at the threshold, so scrolling does not re-render the bar every frame.
  const solid = $derived(scrollY > 24);

  let localeReady = $state(false);

  // First launch follows the system language (English when unsupported) and remembers it.
  async function initLocale() {
    try {
      const saved = (await api.setting("language")) as Locale | null;
      const known = LOCALES.some((l) => l.code === saved);
      const locale = known && saved ? saved : systemLocale();
      if (!known) await api.setSetting("language", locale);
      await setLocale(locale);
    } catch {
      await setLocale(systemLocale()).catch(() => {});
    } finally {
      localeReady = true;
    }
  }

  $effect(() => {
    initLocale();
    loadProfiles();
    startupCheck();
  });
  const ready = $derived(session.ready && localeReady);
  const showGate = $derived(ready && session.profiles.length > 1 && !session.chosen);

  // Quick cross-fade between pages (View Transitions API, GPU-composited).
  onNavigate((navigation) => {
    if (!document.startViewTransition || navigation.to?.url.pathname.startsWith("/player")) return;
    if (navigation.from?.url.pathname.startsWith("/player")) return;
    return new Promise((resolve) => {
      document.startViewTransition(async () => {
        resolve();
        await navigation.complete;
      });
    });
  });
</script>

<svelte:window bind:scrollY />

{#if isPlayer}
  {@render children()}
{:else if ready}
  <TitleBar {solid} />
  <UpdateDialog />
  {#if showGate}
    <ProfileGate />
  {:else}
    <!-- Keyed by profile so every page reloads its data after a switch. -->
    {#key session.active}
      <main>
        {@render children()}
      </main>
    {/key}
  {/if}
{/if}

<style>
  main {
    min-height: 100vh;
  }
  :global(::view-transition-old(root)),
  :global(::view-transition-new(root)) {
    animation-duration: 160ms;
  }
</style>
