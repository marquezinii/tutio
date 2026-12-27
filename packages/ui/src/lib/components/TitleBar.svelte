<script lang="ts">
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { accountPage } from "#lib/accountPage.ts";
  import { api, inTauri, inWeb } from "#lib/api.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import { watchMaximized } from "#lib/maximized.ts";
  import { inSection } from "#lib/nav.ts";
  import { isDesktopApp } from "#lib/platform.ts";
  import { activeProfile, askWhoIsWatching, isKids, session, switchProfile } from "#lib/session.svelte.ts";
  import { menuKey } from "#lib/a11y.ts";
  import { signInEnded } from "#lib/signIn.svelte.ts";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import ProfileMarks from "./ProfileMarks.svelte";

  /**
   * The window's only chrome: brand, navigation and window controls in one floating bar.
   * `solid` gives it a material background once content scrolls underneath;
   * `bare` (player) keeps just the drag area and window controls.
   */
  let { solid = false, bare = false }: { solid?: boolean; bare?: boolean } = $props();
  // Outside the desktop shell (browser preview) the window controls do nothing.
  const win = inTauri ? getCurrentWindow() : null;
  let maximized = $state(false);
  $effect(() => {
    if (win && isDesktopApp) return watchMaximized(win, (now) => (maximized = now));
  });

  // A kids profile has no add-ons to manage (R-PROF-10).
  const nav = $derived([
    { href: "/", label: () => t("nav.home") },
    // Opens "For you"; "Explore" is its other half, a switch away.
    { href: "/for-you", label: () => t("nav.discover") },
    { href: "/library", label: () => t("nav.library") },
    ...(isKids() ? [] : [{ href: "/addons", label: () => t("nav.addons") }]),
  ]);
  let menuOpen = $state(false);
  let meButton = $state<HTMLButtonElement>();
  let menuEl = $state<HTMLDivElement>();
  const me = $derived(activeProfile());

  // Opened from the keyboard or by click: the current profile (else the first item) takes focus.
  $effect(() => {
    if (menuOpen && menuEl) (menuEl.querySelector<HTMLElement>('[aria-checked="true"]') ?? menuEl.querySelector<HTMLElement>("button, a"))?.focus();
  });

  // Left behind, by a shortcut or by "who's watching?": it isn't there on the next page.
  $effect(() => {
    void [page.url.pathname, bare];
    menuOpen = false;
  });

  // "My account" is there only for who has one, and not for a child (R-PROF-10). Asked when the
  // menu opens: signing in or out happens on another screen.
  let hasAccount = $state(false);
  $effect(() => {
    if (menuOpen) api.syncStatus().then((s) => (hasAccount = !!s.email)).catch(() => {});
  });
  function openAccount() {
    menuOpen = false;
    api.openLink(accountPage(locale())).catch(() => {});
  }

  function closeMenu() {
    menuOpen = false;
    meButton?.focus();
  }

  let switchError = $state(false);

  async function pick(id: number) {
    switchError = false;
    if (id === session.active) {
      menuOpen = false;
      return;
    }
    try {
      if (!(await switchProfile(id))) return;
      menuOpen = false;
      goto("/");
    } catch {
      // The list was stale (the profile went away on another device): it is fresh now, and
      // the menu stays open to say so.
      switchError = true;
    }
  }

  const isActive = (href: string) => inSection(page.url.pathname, href);
  /** Artwork goes up under the bar on these pages. */
  const over = $derived(!bare && !layout.mobile && /^\/($|detail\/|for-you$)/.test(page.url.pathname));
</script>

<!-- The window has no other frame: under a dialog its buttons and the bar they sit on (the drag
     area) stay usable, and bare, under Welcome and "who's watching?", all of it does.
     Tucked away on a phone (html.bar-hidden), it comes back for a keyboard that reaches it. -->
<header class="bar" class:solid class:bare class:over class:mobile={layout.mobile} class:web={inWeb} data-tauri-drag-region data-modal-keep={bare || undefined} onfocusin={(e) => (e.target as Element).matches(":focus-visible") && document.documentElement.classList.remove("bar-hidden")}>
  {#if !bare && layout.mobile}
    <!-- Phone: brand and profile; search and the sections live in the bottom bar. -->
    <a class="brand" href="/" aria-label={t("nav.homeLink")}>
      <img src="/brand/mark-dark-bg.png" alt="" width="26" height="26" />
      <span>Tutio</span>
    </a>
    <div class="spacer"></div>
  {:else if !bare}
    <a class="brand" href="/" aria-label={t("nav.homeLink")}>
      <img src="/brand/mark-dark-bg.png" alt="" width="26" height="26" />
      <span>Tutio</span>
    </a>
    <!-- Narrow, the links scroll (below): the one Tab reaches comes into view whole. -->
    <nav
      aria-label={t("nav.main")}
      data-tauri-drag-region
      onfocusin={(e) => (e.target as Element).scrollIntoView({ inline: "nearest", block: "nearest" })}
    >
      {#each nav as item (item.href)}
        <a href={item.href} class:active={isActive(item.href)} aria-current={isActive(item.href) ? "page" : undefined}>
          {item.label()}
        </a>
      {/each}
    </nav>
    <div class="spacer" data-tauri-drag-region></div>
    <a
      class="icon-btn tool"
      class:on={isActive("/search")}
      href="/search"
      aria-label={t("nav.search")}
      aria-current={isActive("/search") ? "page" : undefined}
      title={t("nav.search")}><Icon name="search" size={19} /></a
    >
    <a
      class="icon-btn tool"
      class:on={isActive("/settings")}
      href="/settings"
      aria-label={t("nav.settings")}
      aria-current={isActive("/settings") ? "page" : undefined}
      title={t("nav.settings")}><Icon name="settings" size={19} /></a
    >
    {#if me}
      <!-- Tab leaving the menu closes it, so it never stays open behind the focus. On the
           wrapper, not the menu: clicking the avatar moves focus there and toggles it itself. -->
      <div
        class="who"
        onfocusout={(e) => {
          const to = e.relatedTarget as Node | null;
          if (to && !e.currentTarget.contains(to)) menuOpen = false;
        }}
      >
        <button
          class="me"
          aria-label={t("profile.current", { name: me.name })}
          aria-expanded={menuOpen}
          aria-haspopup="menu"
          bind:this={meButton}
          onclick={() => {
            switchError = false;
            menuOpen = !menuOpen;
          }}
          onkeydown={(e) => {
            if (e.key === "ArrowDown" && !menuOpen) {
              e.preventDefault();
              menuOpen = true;
            }
          }}
        >
          <Avatar name={me.name} color={me.color} avatar={me.avatar} size={30} />
        </button>
        {#if menuOpen}
          <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
          <div class="scrim" onclick={() => (menuOpen = false)}></div>
          <div class="menu" role="menu" tabindex="-1" bind:this={menuEl} onkeydown={(e) => menuEl && menuKey(e, menuEl, closeMenu)}>
            {#if switchError}<p class="menu-err" role="alert">{t("profile.switchFailed")}</p>{/if}
            {#each session.profiles as p (p.id)}
              <button role="menuitemradio" aria-checked={p.id === session.active} onclick={() => pick(p.id)}>
                <Avatar name={p.name} color={p.color} avatar={p.avatar} size={28} />
                <span>{p.name}</span>
                <ProfileMarks profile={p} />
                {#if p.id === session.active}<Icon name="check" size={16} />{/if}
              </button>
            {/each}
            {#if signInEnded()}
              <a role="menuitem" href="/settings#conta" onclick={() => (menuOpen = false)}>
                <Icon name="info" size={16} /><span>{t("sync.signInAgain")}</span>
              </a>
            {/if}
            <a role="menuitem" href="/settings#perfis" onclick={() => (menuOpen = false)}>
              <Icon name="settings" size={16} /><span>{t("profile.manage")}</span>
            </a>
            {#if hasAccount && !isKids()}
              <button role="menuitem" class="plain" onclick={openAccount}>
                <Icon name="external" size={16} /><span>{t("profile.account")}</span>
              </button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  {:else}
    <div class="spacer" data-tauri-drag-region></div>
  {/if}
  {#if layout.mobile && me && !bare}
    <!-- Phones: the avatar switches profile ("who's watching?"); with one profile it opens settings. -->
    <a
      class="me"
      href="/settings#perfis"
      aria-label={t("profile.current", { name: me.name })}
      onclick={(e) => {
        if (session.profiles.length > 1) {
          e.preventDefault();
          askWhoIsWatching(null, true);
        }
      }}
    >
      <Avatar name={me.name} color={me.color} avatar={me.avatar} size={30} />
    </a>
  {/if}
  <!-- A browser tab has its own: no window to minimise or close. -->
  {#if !layout.mobile && !inWeb}
  <div class="controls" data-modal-keep>
    <button aria-label={t("win.minimize")} onclick={() => win?.minimize()}><Icon name="minimize" size={16} /></button>
    <button aria-label={maximized ? t("win.restore") : t("win.maximize")} onclick={() => win?.toggleMaximize()}>
      <Icon name={maximized ? "restore" : "maximize"} size={maximized ? 15 : 13} />
    </button>
    <button class="close" aria-label={t("win.close")} onclick={() => win?.close()}><Icon name="close" size={16} /></button>
  </div>
  {/if}
</header>
{#if layout.mobile && !bare}
  <!-- While the bar is tucked away, the phone's status bar keeps a backing so scrolled content
       doesn't run under its clock and icons. -->
  <div class="statusfill" aria-hidden="true"></div>
{/if}

<style>
  .bar {
    position: fixed;
    inset: 0 0 auto 0;
    z-index: 50;
    height: var(--topbar-h);
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: var(--gutter);
    /* A soft scrim keeps the bar legible over bright artwork without a hard edge. */
    background: linear-gradient(rgba(8, 10, 16, 0.86), rgba(8, 10, 16, 0.62) 55%, rgba(8, 10, 16, 0));
    transition: background var(--t-med) var(--ease-out);
  }
  .bar::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    background: rgba(13, 16, 25, 0.78);
    backdrop-filter: blur(22px) saturate(170%);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  .bar.solid::before {
    opacity: 1;
  }
  /* Over artwork the scrim goes on past the bar and ends by degrees, or it reads as a dark band
     stuck to the window. */
  .bar.over:not(.solid) {
    background: none;
  }
  .bar.over::after {
    content: "";
    position: absolute;
    inset: 0 0 auto;
    z-index: -2;
    height: 120px;
    background: linear-gradient(
      rgba(8, 10, 16, 0.8),
      rgba(8, 10, 16, 0.7) 22%,
      rgba(8, 10, 16, 0.5) 42%,
      rgba(8, 10, 16, 0.26) 62%,
      rgba(8, 10, 16, 0.09) 82%,
      transparent
    );
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  .bar.over.solid::after {
    opacity: 0;
  }
  /* No window controls at the end: the profile lines up with the page. */
  .bar.web:not(.mobile) {
    padding-right: var(--gutter);
  }
  .bar.bare {
    padding-left: 0;
    /* Strong enough that the window buttons stay readable over bright video. */
    background: linear-gradient(rgba(0, 0, 0, 0.72), rgba(0, 0, 0, 0.3) 70%, transparent);
  }
  .bar.bare .controls button {
    color: #fff;
    filter: drop-shadow(0 1px 3px rgba(0, 0, 0, 0.8));
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-right: 22px;
    font-family: var(--font-display);
    font-weight: 700;
    font-size: 19px;
    letter-spacing: -0.02em;
  }
  .brand img {
    pointer-events: none;
  }
  nav {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 100%;
  }
  nav a {
    position: relative;
    padding: 8px 14px;
    border-radius: 999px;
    color: var(--slate-2);
    font-size: 14.5px;
    font-weight: 600;
    transition:
      color var(--t-fast),
      background var(--t-fast);
  }
  nav a:hover {
    color: var(--snow);
  }
  nav a.active {
    color: var(--snow);
    background: rgba(245, 245, 245, 0.12);
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
  .tool {
    color: var(--slate-2);
  }
  .tool:hover,
  .tool.on {
    color: var(--snow);
  }
  .who {
    position: relative;
    margin-left: 6px;
  }
  .me {
    display: grid;
    place-items: center;
    padding: 3px;
    border-radius: 12px;
    transition: box-shadow var(--t-fast);
  }
  .me:hover,
  .me[aria-expanded="true"] {
    box-shadow: 0 0 0 2px rgba(245, 245, 245, 0.7);
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 0;
  }
  .menu {
    position: absolute;
    top: calc(100% + 10px);
    right: 0;
    z-index: 1;
    min-width: 230px;
    padding: 6px;
    border-radius: var(--radius-m);
    background: rgba(24, 28, 40, 0.94);
    backdrop-filter: blur(20px) saturate(160%);
    box-shadow:
      0 0 0 1px var(--line),
      0 24px 50px rgba(0, 0, 0, 0.5);
    transform-origin: top right;
    animation: pop 160ms var(--ease-out) both;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
  }
  .menu button,
  .menu a {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border-radius: var(--radius-s);
    font-size: 14px;
    font-weight: 600;
    text-align: left;
  }
  .menu a {
    margin-top: 4px;
    border-top: 1px solid var(--line);
    border-radius: 0 0 var(--radius-s) var(--radius-s);
    padding-top: 12px;
    color: var(--slate-2);
  }
  .menu .plain {
    color: var(--slate-2);
  }
  .menu button:hover,
  .menu a:hover {
    background: rgba(245, 245, 245, 0.08);
    color: var(--snow);
  }
  .menu span {
    flex: 1;
  }
  .menu-err {
    margin: 4px 10px 8px;
    font-size: 13px;
    color: var(--danger);
  }
  .controls {
    display: flex;
    align-self: stretch;
    margin-left: 10px;
  }
  .controls button {
    width: 48px;
    display: grid;
    place-items: center;
    color: var(--slate-2);
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .controls button:hover {
    background: rgba(245, 245, 245, 0.1);
    color: var(--snow);
  }
  .controls .close:hover {
    background: #c42b1c;
    color: #fff;
  }
  /* Thin grey lines get lost in a bright picture. */
  .bar.over:not(.solid) :is(nav a:not(.active, :hover), .tool:not(:hover), .controls button:not(:hover)) {
    color: rgba(245, 245, 245, 0.84);
  }
  .bar.mobile {
    transition:
      background var(--t-med) var(--ease-out),
      transform var(--t-med) var(--ease-out);
  }
  :global(html.bar-hidden) .bar.mobile:not(.bare) {
    transform: translateY(-100%);
  }
  .statusfill {
    position: fixed;
    inset: 0 0 auto 0;
    z-index: 50;
    height: var(--safe-top);
    background: rgba(13, 16, 25, 0.92);
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  :global(html.bar-hidden) .statusfill {
    opacity: 1;
  }
  .bar.mobile {
    padding: var(--safe-top) calc(12px + var(--safe-right)) 0 calc(var(--gutter) + var(--safe-left));
    gap: 4px;
  }
  .bar.mobile .brand span {
    display: inline;
    margin-left: 2px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }
  .bar.mobile .me {
    margin-left: 4px;
  }
  @media (max-width: 1040px) {
    nav a {
      padding: 8px 10px;
    }
    .brand span {
      display: none;
    }
  }
  /* The Windows app enlarged in a small window (lib/windowInput.ts): the links scroll in what is
     left, and everything else keeps its size. The window's buttons never go past the edge. */
  @media (max-width: 860px) {
    .bar > :not(.spacer, nav),
    nav a {
      flex-shrink: 0;
    }
    nav {
      min-width: 0;
      overflow-x: auto;
      scrollbar-width: none;
    }
  }
  @media (prefers-reduced-transparency: reduce) {
    .bar::before {
      background: var(--ink);
      backdrop-filter: none;
    }
  }
</style>
