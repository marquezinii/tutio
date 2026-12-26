<script lang="ts">
  import "@fontsource-variable/outfit";
  import "../app.css";
  import { goto, onNavigate } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import ProfileGate from "#lib/components/ProfileGate.svelte";
  import PinPrompt from "#lib/components/PinPrompt.svelte";
  import BottomNav from "#lib/components/BottomNav.svelte";
  import TitleBar from "#lib/components/TitleBar.svelte";
  import { addonLink } from "#lib/addonLink.svelte.ts";
  import { isAndroid, isDesktopApp } from "#lib/platform.ts";
  import { keepsMenu, wheelNotches, windowKey, zoomed, type Zoom } from "#lib/windowInput.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import Welcome from "#lib/components/Welcome.svelte";
  import { accountPageVisited } from "#lib/accountPage.ts";
  import { api, inTauri, inWeb, listen } from "#lib/api.ts";
  import { cacheClear, cacheExpire } from "#lib/cache.ts";
  import { web } from "#lib/web.svelte.ts";
  import WebNotice from "#lib/components/WebNotice.svelte";
  import { net } from "#lib/net.svelte.ts";
  import { CONTACT } from "#lib/feedback.ts";
  import { untrack } from "svelte";
  import { errorTextOr, locale, setLocale, systemLocale, t } from "#lib/i18n/index.svelte.ts";
  import { showSavedLanguage, startLanguage } from "#lib/savedLanguage.ts";
  import { idle, watchIdle } from "#lib/idle.svelte.ts";
  import { answerPin, pinPrompt } from "#lib/pin.svelte.ts";
  import { activeProfile, askWhoIsWatching, gateNeeded, loadProfiles, pageWaits, session, viewer } from "#lib/session.svelte.ts";
  import { refreshSeen } from "#lib/seenTitles.svelte.ts";
  import { onboarding, openOnboarding } from "#lib/onboarding.svelte.ts";
  import { loadPlayerPrefs } from "#lib/playerPrefs.svelte.ts";
  import { noticeDue, syncNotice, watchUpdates } from "#lib/updater.svelte.ts";
  import { readSignIn, signInNoticeDue, snoozeSignIn } from "#lib/signIn.svelte.ts";
  import HomeNotice from "#lib/components/HomeNotice.svelte";
  import UpdateNotice from "#lib/components/UpdateNotice.svelte";
  import { calm, loadUi } from "#lib/ui.svelte.ts";
  import { loadLocalize } from "#lib/localize.svelte.ts";

  let { children } = $props();

  // Whether the app updates itself the phone's way (its own card and notification): the Android
  // app, or the preview showing it. Not a browser that happens to be narrow.
  const phone = !inWeb && layout.mobile;

  const isPlayer = $derived(page.url.pathname.startsWith("/player"));
  let scrollY = $state(0);
  // Only flips at the threshold, so scrolling does not re-render the bar every frame.
  const solid = $derived(scrollY > 24);

  // Phones: the top bar slides away while scrolling down and comes back on the way up, so the
  // content gets the whole screen (a class on <html>, read by the bar and the home chips).
  let lastY = 0;
  $effect(() => {
    const y = scrollY;
    if (typeof document === "undefined") return;
    const root = document.documentElement;
    if (!layout.mobile || y < 80 || isPlayer) root.classList.remove("bar-hidden");
    else if (y > lastY + 6) root.classList.add("bar-hidden");
    else if (y < lastY - 6) root.classList.remove("bar-hidden");
    if (Math.abs(y - lastY) > 6 || y < 80) lastY = y;
  });

  let localeReady = $state(false);
  // First launch opens the guide for whoever sets Tutio up (add-ons, profiles, account).
  let welcomeChecked = $state(false);

  async function checkWelcome() {
    // A setting that can't be read counts as done: the welcome is never forced on someone who
    // may have used the app for months. A real first launch still gets the home's own guide
    // (no catalogs, nothing plays yet), so nobody is left without a way in.
    const [done, sync] = await Promise.all([
      api.setting("welcome_done").catch(() => "1"),
      api.syncStatus().catch(() => null),
    ]);
    if (!done && !sync?.email) openOnboarding(true);
    welcomeChecked = true;
  }

  // The database seeds one profile called "Principal"; on first launch give it a name in
  // the person's language. Its avatar is drawn at random until somebody picks one.
  async function nameDefaultProfile() {
    const { profiles } = await api.profiles();
    const first = profiles.find((p) => p.id === 1);
    if (first && first.name === "Principal" && !first.avatar) {
      await api.updateProfile(1, t("profile.default"), first.color, null);
    }
  }

  async function initLocale() {
    if (await startLanguage()) await nameDefaultProfile().catch(() => {});
    localeReady = true;
  }

  // What a profile keeps for itself (R-SET-6): read again when somebody else starts watching.
  const loadPersonal = () => Promise.all([loadPlayerPrefs(), showSavedLanguage()]);
  let personalOf: string | null = null;
  $effect(() => {
    if (!session.ready) return;
    const who = viewer();
    // The first one's was read at the start.
    if (personalOf !== null && personalOf !== who) untrack(loadPersonal);
    personalOf = who;
  });

  // Before the first paint, so the phone's sizes don't jump in; in a browser it follows the window.
  if (typeof document !== "undefined") document.documentElement.classList.toggle("mobile", layout.mobile);
  $effect.pre(() => {
    document.documentElement.classList.toggle("mobile", layout.mobile);
  });

  // Links meant for a new window (terms, GitHub, the email to report a problem) go to the system app: the Android
  // WebView ignores target="_blank", and on Windows it would open a bare WebView window.
  function openOutside(e: MouseEvent) {
    if (!inTauri || e.defaultPrevented) return;
    const a = (e.target as Element | null)?.closest?.("a[target=_blank]") as HTMLAnchorElement | null;
    // https pages, or the "report by email" link to the project's own address (Rust checks again).
    if (!a || !(a.href.startsWith("https://") || a.href.startsWith(`mailto:${CONTACT}`))) return;
    e.preventDefault();
    api.openLink(a.href).catch(() => {});
  }

  // A page nobody sees doesn't move: the guide, "who's watching?" or a PIN is asked over it.
  const covered = $derived(onboarding.open || gateNeeded() || !!pinPrompt.profile);

  // "/" or Ctrl+K (Ctrl+F too: the WebView's find bar is no use here) opens search from anywhere
  // but the player and text fields; on the search page it focuses the box.
  function searchShortcut(e: KeyboardEvent) {
    if (e.defaultPrevented || !ready || covered || page.url.pathname.startsWith("/player")) return;
    const typing = (e.target as Element | null)?.closest?.("input, textarea, select, [contenteditable]");
    // Not while typing: an add-on address or a profile name half written would be lost.
    if (typing) return;
    const combo = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (e.key === "k" || e.key === "K" || e.key === "f" || e.key === "F");
    const slash = e.key === "/" && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (!combo && !slash) return;
    e.preventDefault();
    if (page.url.pathname.startsWith("/search")) {
      const box = document.querySelector<HTMLInputElement>("main input");
      box?.focus();
      box?.select();
    } else goto("/search");
  }
  // The Windows app: the window is no browser tab (lib/windowInput.ts).
  $effect(() => {
    if (!isDesktopApp) return;
    let size = 1;
    const zoom = (how: Zoom) => {
      size = zoomed(size, how);
      getCurrentWebview().setZoom(size).catch(() => {});
    };
    const onKey = (e: KeyboardEvent) => {
      const action = windowKey(e);
      if (!action) return;
      e.preventDefault();
      if (covered && (action === "back" || action === "forward")) return;
      if (action === "back") history.back();
      else if (action === "forward") history.forward();
      else zoom(action);
    };
    // Ctrl + wheel, and a touchpad's pinch, which arrives as one.
    const notches = wheelNotches();
    const onWheel = (e: WheelEvent) => {
      const turned = e.ctrlKey ? notches(e) : 0;
      if (turned) zoom(turned > 0 ? "smaller" : "larger");
    };
    // While developing, the menu is how to inspect an element.
    const onMenu = (e: MouseEvent) => {
      if (!import.meta.env.DEV && !keepsMenu(e.target as Element | null)) e.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("wheel", onWheel, { passive: true });
    document.addEventListener("contextmenu", onMenu);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("wheel", onWheel);
      document.removeEventListener("contextmenu", onMenu);
    };
  });
  $effect(() => {
    document.addEventListener("click", openOutside);
    document.addEventListener("keydown", searchShortcut);
    return () => {
      document.removeEventListener("click", openOutside);
      document.removeEventListener("keydown", searchShortcut);
    };
  });
  // Edge to edge on Android: the system bars' real sizes (the page can reload, so ask each time).
  if (isAndroid) {
    api.deviceInsets().then(({ top, bottom, left, right }) => {
      const css = document.documentElement.style;
      css.setProperty("--safe-top", `${top}px`);
      css.setProperty("--safe-bottom", `${bottom}px`);
      css.setProperty("--safe-left", `${left}px`);
      css.setProperty("--safe-right", `${right}px`);
    }).catch(() => {});
  }

  // The app couldn't open its data (Android: no message box there): say why, nothing else.
  let startError = $state<string | null>(null);

  $effect(() => {
    let stopped = false;
    let cleanup: (() => void) | undefined;
    api.startError().then((reason) => {
      if (stopped) return;
      if (reason) {
        startError = reason;
        setLocale(systemLocale()).catch(() => {});
        return;
      }
      cleanup = start();
    });
    return () => {
      stopped = true;
      cleanup?.();
    };
  });

  function start() {
    api.appReady("ui");
    initLocale().then(loadProfiles).catch(() => {});
    checkWelcome();
    loadPlayerPrefs();
    loadUi();
    loadLocalize();
    // Another device's add-ons, library and places: asked again. A change of viewer that came
    // with it clears the rest (`loadProfiles`).
    const offSync = listen("sync-changed", () => {
      cacheExpire();
      void refreshSeen(true);
      void loadPersonal();
      loadProfiles().catch(() => {});
      void readSignIn();
    });
    void readSignIn();
    const offAddons = listen("addons-changed", cacheClear);
    // Leaving the app (Home on a phone, minimising on a PC) uploads where the person stopped, and
    // coming back pulls what other devices did meanwhile. Phones rarely get a clean exit: the
    // system freezes a backgrounded app. The short wait lets the player save its position first
    // (it does so on the pause that leaving causes). Not signed in: sync_now fails, ignored.
    let leaving: ReturnType<typeof setTimeout> | undefined;
    const onVisibility = () => {
      clearTimeout(leaving);
      const delay = document.hidden ? 1500 : 0;
      leaving = setTimeout(() => api.syncNow().catch(() => {}), delay);
    };
    document.addEventListener("visibilitychange", onVisibility);
    // On Windows the page only counts as hidden while the window is minimised. A profile, a PIN or a
    // kids mark set on the account's page is looked for as the person comes back from it (R-SYNC-1).
    const onFocus = () => {
      if (accountPageVisited()) api.syncNow().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    const stopUpdates = phone ? watchUpdates() : undefined;
    return () => {
      stopUpdates?.();
      offSync.then((f) => f(), () => {});
      offAddons.then((f) => f(), () => {});
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("focus", onFocus);
      clearTimeout(leaving);
    };
  }
  const ready = $derived(session.ready && localeReady && welcomeChecked);

  // What was seen, for the posters (R-LIB-11): asked again as each page opens, back from the
  // player too, and when somebody else starts watching. Before the page is there: its rows wait
  // a moment for this answer (R-LIB-12).
  $effect.pre(() => {
    if (!ready || isPlayer) return;
    void [page.url.pathname, viewer()];
    untrack(() => void refreshSeen());
  });

  // In a browser the page opens with a still screen of its own (apps/web/build.mjs) while the
  // program downloads: it leaves when there is something to show instead.
  let slow = $state(false);
  const opened = $derived(ready || !!startError || isPlayer || slow || web.status === "elsewhere" || web.status === "failed");
  $effect(() => {
    if (!inWeb) return;
    if (opened) {
      document.getElementById("boot")?.remove();
      return;
    }
    const timer = setTimeout(() => {
      // Nothing answered the saved language yet: the browser's own.
      if (!localeReady) setLocale(systemLocale()).catch(() => {});
      slow = true;
    }, 20_000);
    return () => clearTimeout(timer);
  });

  // Android: the update notification's words follow the app's language; this also picks up a
  // tap on that notification that started the app.
  $effect(() => {
    if (!phone || !localeReady) return;
    locale();
    void syncNotice();
  });
  const showGate = $derived(ready && gateNeeded());

  // One notice at a time over Home. Signing in again takes the internet: the offline one goes first.
  const homeNotice = $derived.by(() => {
    if (page.url.pathname !== "/") return null;
    if (phone && noticeDue()) return "update";
    return net.online && signInNoticeDue() ? "signIn" : null;
  });

  // Reading the profile list again on sync must not restart the inactivity timer.
  const canAsk = $derived(session.profiles.length > 1 || !!activeProfile()?.locked);
  $effect(() => {
    if (!idle.minutes || !ready || showGate || isPlayer || onboarding.open) return;
    if (!canAsk) return;
    void viewer();
    return watchIdle(idle.minutes, () => {
      answerPin(null);
      askWhoIsWatching(null);
    });
  });

  // A page gone back to opens as it was, scroll included (`lastView`): while it is still being
  // laid out, the browser's own keeping of the place (scroll anchoring) moves it a screen away.
  let cameBack = $state(false);
  // Quick cross-fade between pages (View Transitions API, GPU-composited).
  onNavigate((navigation) => {
    cameBack = navigation.type === "popstate";
    if (!document.startViewTransition || calm() || navigation.to?.url.pathname.startsWith("/player")) return;
    if (navigation.from?.url.pathname.startsWith("/player")) return;
    // Same page, new address (Explore dropping a link's filters): nothing to fade.
    if (navigation.from?.url.pathname === navigation.to?.url.pathname) return;
    return new Promise((resolve) => {
      document.startViewTransition(async () => {
        // Gone somewhere else before the fade began: SvelteKit would still draw this page, over
        // the address of the other one. Never answered, it stops here and the other goes on.
        if (navigating.to !== navigation.to) return;
        resolve();
        await navigation.complete;
      });
    });
  });

  // An "Install" button on the web opened the Windows app (R-ADD-2): its address goes to the
  // Add-ons page, for the person to confirm. Never over a film, nor before somebody said who is
  // watching: who that is decides whether add-ons may change.
  const takesLinks = !isAndroid && !inWeb;
  let linksHeard = $state(0);
  let linkRefused = $state<string | null>(null);
  $effect(() => {
    if (!takesLinks) return;
    const off = listen("addon-link", () => linksHeard++);
    // One that came between the first question and this has nobody else to tell of it.
    off.then(() => linksHeard++, () => {});
    return () => void off.then((f) => f());
  });
  $effect(() => {
    void linksHeard;
    if (!takesLinks || !ready || showGate || onboarding.open || isPlayer) return;
    api.takeAddonLink().then(
      (address) => {
        if (!address) return;
        addonLink.asked = address;
        return goto("/addons");
      },
      (e) => (linkRefused = errorTextOr(e, "err.unexpected")),
    );
  });
  $effect(() => {
    if (!linkRefused) return;
    const gone = setTimeout(() => (linkRefused = null), 6000);
    return () => clearTimeout(gone);
  });
</script>

<svelte:window bind:scrollY />

{#if inWeb && (web.status === "elsewhere" || web.status === "failed")}
  <WebNotice kind={web.status} />
{:else if startError}
  <div class="start-error" role="alert">
    <img src="/brand/mark-dark-bg.png" alt="" width="56" height="56" />
    <h1>{t("start.failed")}</h1>
    <p>{t("start.failedHelp")}</p>
    <pre>{startError}</pre>
  </div>
{:else if isPlayer}
  <!-- A new episode gets a fresh player. A viewer changed by sync ends the old playback. -->
  {#key viewer() + page.url.search}
    {@render children()}
  {/key}
{:else if ready}
  <!-- Bare under the two full-screen dialogs: only the drag area and window controls, which
       stay usable (nav links there would be dead behind them). -->
  <TitleBar {solid} bare={onboarding.open || showGate} />
  {#if onboarding.open}
    <Welcome />
  {:else}
    <!-- Keyed by who is watching so every page reloads its data after a switch, and when a sync
         makes the profile in use a kids one (or no longer). -->
    <!-- Asked again in the middle of a page, "who's watching?" leaves it there, out of sight:
         whoever comes back finds it as it was, scroll included (R-PROF-11). -->
    {#if !showGate || pageWaits()}
      {#key viewer()}
        <!-- Room below the last row for the notice, which floats over the page. -->
        <main class:with-notice={homeNotice} class:came-back={cameBack} class:waits={showGate}>
          {@render children()}
        </main>
      {/key}
    {/if}
    <!-- After the page: it is in sight again, and can take the focus back, as this leaves. -->
    {#if showGate}
      <ProfileGate />
    {:else}
      {#if layout.mobile}<BottomNav />{/if}
      {#if homeNotice === "update"}
        <UpdateNotice />
      {:else if homeNotice === "signIn"}
        <HomeNotice text={t("sync.endedNotice")} action={t("sync.signInAgain")} onaction={() => goto("/settings#conta")} onlater={snoozeSignIn} />
      {/if}
      {#if linkRefused}<p class="toast" role="alert">{linkRefused}</p>{/if}
      <!-- What is on this device still opens; what add-ons give waits for the internet (R-UPD-6). -->
      {#if !net.online && !homeNotice}<p class="offline" role="status">{t("net.offline")}</p>{/if}
    {/if}
  {/if}
  <PinPrompt />
{:else if slow}
  <WebNotice kind="slow" />
{/if}

<style>
  .start-error {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 32px 24px;
    text-align: center;
  }
  .start-error p {
    max-width: 520px;
    color: #b8bcc6;
  }
  .start-error pre {
    max-width: 100%;
    white-space: pre-wrap;
    font-size: 13px;
    opacity: 0.7;
  }
  main {
    min-height: 100vh;
    padding-bottom: var(--bottomnav-h);
  }
  .offline {
    position: fixed;
    left: 50%;
    bottom: calc(var(--bottomnav-h, 0px) + 14px);
    z-index: 48;
    width: max-content;
    max-width: calc(100vw - 32px);
    margin: 0;
    padding: 9px 18px;
    border-radius: 999px;
    background: rgba(24, 28, 40, 0.94);
    box-shadow:
      0 0 0 1px var(--line),
      0 12px 32px rgba(0, 0, 0, 0.45);
    color: var(--snow);
    font-size: 13.5px;
    text-align: center;
    transform: translateX(-50%);
    pointer-events: none;
  }
  main.came-back {
    overflow-anchor: none;
  }
  main.waits {
    visibility: hidden;
  }
  /* Nor does it scroll under the question. */
  :global(html:has(main.waits)) {
    overflow: hidden;
    scrollbar-gutter: stable;
  }
  main.with-notice {
    padding-bottom: calc(var(--bottomnav-h) + 84px);
  }
  :global(::view-transition-old(root)),
  :global(::view-transition-new(root)) {
    animation-duration: 160ms;
  }
</style>
