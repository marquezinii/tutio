<script lang="ts">
  import { page } from "$app/state";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { inSection } from "#lib/nav.ts";
  import Icon from "./Icon.svelte";
  import { updateNeedsPerson } from "#lib/updater.svelte.ts";

  /** Phone navigation: five destinations within thumb reach (Android app). */
  const items = [
    { href: "/", icon: "home", label: () => t("nav.home") },
    { href: "/for-you", icon: "compass", label: () => t("nav.discover") },
    { href: "/search", icon: "search", label: () => t("nav.search") },
    { href: "/library", icon: "library", label: () => t("nav.library") },
    { href: "/settings", icon: "settings", label: () => t("nav.settings") },
  ];
  const isActive = (href: string) => inSection(page.url.pathname, href, true);

  // What sits over the bar (and the page's own foot) keeps clear of it by its real height: it is
  // taller with the system's letters enlarged, and lower with the phone held sideways. The height
  // stays while the bar is away ("Who's watching?"): the page under it would get shorter, and
  // come back scrolled to another place.
  function measured(nav: HTMLElement) {
    const measure = () => document.documentElement.style.setProperty("--bottomnav-real", `${nav.offsetHeight}px`);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(nav, { box: "border-box" });
    return { destroy: () => ro.disconnect() };
  }
</script>

<nav class="bottom" aria-label={t("nav.main")} use:measured>
  {#each items as item (item.href)}
    {@const on = isActive(item.href)}
    <a href={item.href} class:on aria-current={on ? "page" : undefined}>
      <span class="pill"
        ><Icon name={item.icon} size={22} />{#if item.href === "/settings" && updateNeedsPerson()}<span
            class="dot"
            aria-hidden="true"
          ></span>{/if}</span
      >
      <span class="label">{item.label()}</span>
    </a>
  {/each}
</nav>

<style>
  .bottom {
    position: fixed;
    inset: auto 0 0 0;
    z-index: 50;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    padding: 6px calc(6px + var(--safe-right)) calc(6px + var(--safe-bottom)) calc(6px + var(--safe-left));
    background: rgba(13, 16, 25, 0.86);
    backdrop-filter: blur(22px) saturate(170%);
    box-shadow: 0 -1px 0 var(--line);
  }
  a {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 4px 0;
    /* Not `--slate`: a bright picture passing under the bar would leave it at 3.9:1. */
    color: var(--slate-2);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.01em;
    -webkit-tap-highlight-color: transparent;
    transition: color var(--t-fast);
  }
  /* An update waits for the person (Settings > Updates): no card, only this. */
  .dot {
    position: absolute;
    top: 3px;
    right: 15px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--snow);
    box-shadow: 0 0 0 2px rgba(13, 16, 25, 0.86);
  }
  .pill {
    position: relative;
    display: grid;
    place-items: center;
    width: 56px;
    height: 30px;
    border-radius: 999px;
    transition:
      background var(--t-med) var(--ease-out),
      transform var(--t-fast) var(--ease-out);
  }
  a:active .pill {
    transform: scale(0.92);
  }
  a.on {
    color: var(--snow);
  }
  a.on .pill {
    background: rgba(245, 245, 245, 0.14);
  }
  .label {
    /* About its fifth of the bar: with the system's letters at twice the size the last name would
       be off the screen. */
    max-width: 21.5vw;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Held sideways there is little height: the name beside its icon, and the bar no taller than a
     thumb needs. */
  @media (orientation: landscape) and (max-height: 480px) {
    .bottom {
      padding-block: 0 var(--safe-bottom);
    }
    a {
      flex-direction: row;
      justify-content: center;
      gap: 6px;
      min-height: 44px;
      padding: 0 2px;
      font-size: 12.5px;
    }
    .pill {
      flex: none;
      width: 40px;
      height: 28px;
    }
    .dot {
      right: 7px;
    }
  }
  @media (prefers-reduced-transparency: reduce) {
    .bottom {
      background: var(--ink);
      backdrop-filter: none;
    }
  }
</style>
