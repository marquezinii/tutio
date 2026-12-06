<script lang="ts">
  import "@fontsource-variable/outfit";
  import "../app.css";
  import { onNavigate } from "$app/navigation";
  import { page } from "$app/state";
  import ProfileGate from "$lib/components/ProfileGate.svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import UpdateDialog from "$lib/components/UpdateDialog.svelte";
  import { api, listen } from "$lib/api";
  import { setLocale, systemLocale, t, LOCALES, type Locale } from "$lib/i18n/index.svelte";
  import { loadProfiles, session } from "$lib/session.svelte";
  import { startupCheck } from "$lib/updater.svelte";
  import { loadSourcePrefs } from "$lib/playback.svelte";

  let { children } = $props();

  const isPlayer = $derived(page.url.pathname.startsWith("/player"));
  let scrollY = $state(0);
  // Only flips at the threshold, so scrolling does not re-render the bar every frame.
  const solid = $derived(scrollY > 24);

  let localeReady = $state(false);

  // The database seeds one profile called "Principal"; on first launch give it a name in
  // the person's language and a friendly avatar.
  async function nameDefaultProfile() {
    const { profiles } = await api.profiles();
    const first = profiles.find((p) => p.id === 1);
    if (first && first.name === "Principal" && !first.avatar) {
      await api.updateProfile(1, t("profile.default"), first.color, "fox");
    }
  }

  // First launch follows the system language (English when unsupported) and remembers it.
  async function initLocale() {
    try {
      const saved = (await api.setting("language")) as Locale | null;
      const known = LOCALES.some((l) => l.code === saved);
      const locale = known && saved ? saved : systemLocale();
      if (!known) await api.setSetting("language", locale);
      await setLocale(locale);
      if (!known) await nameDefaultProfile();
    } catch {
      await setLocale(systemLocale()).catch(() => {});
    } finally {
      localeReady = true;
    }
  }

  $effect(() => {
    api.appReady("ui");
    initLocale().then(loadProfiles);
    loadSourcePrefs();
    const offSync = listen("sync-changed", () => loadProfiles());
    startupCheck();
    return () => {
      offSync.then((f) => f());
    };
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
