<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { goto } from "$app/navigation";
  import { MAX_PROFILES, isKids, session, switchProfile, viewer } from "#lib/session.svelte.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import { modal } from "#lib/a11y.ts";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  const size = $derived(layout.mobile ? 92 : 132);

  let failed = $state(false);

  /** Opens Tutio as profile `id`, asking its PIN when it has one. False: still here. */
  async function open(id: number): Promise<boolean> {
    failed = false;
    try {
      // Gave up on a locked profile's PIN: pick again.
      return await switchProfile(id);
    } catch {
      // The list is fresh again (switchProfile reloads it): pick from what is left.
      failed = true;
      return false;
    }
  }

  async function pick(id: number) {
    // Read first: choosing somebody clears it.
    const next = session.next;
    const was = viewer();
    if (!(await open(id))) return;
    if (next === null && viewer() === was) return;
    // Add-ons are not for a kids profile.
    goto(isKids() ? "/" : (next ?? "/"), { replace: true });
  }

  /** Settings opens as the profile in use, which nobody chose yet: its PIN is asked too. */
  async function manage(page: string) {
    if (await open(session.active)) goto(page);
  }
</script>

<!-- Opens by itself at launch: the dialog takes focus, not the first profile, so no focus ring
     shows until the keyboard is used (Tab reaches the profiles). -->
<div class="gate" role="dialog" aria-modal="true" aria-labelledby="gate-title" tabindex="-1" use:modal={{ focusSelf: true }}>
  <h1 id="gate-title">{t("profile.whoIsWatching")}</h1>
  {#if failed}<p class="err" role="alert">{t("profile.switchFailed")}</p>{/if}
  <ul>
    {#each session.profiles as p, i (p.id)}
      <li style:--i={i}>
        <button onclick={() => pick(p.id)}>
          <Avatar name={p.name} color={p.color} avatar={p.avatar} {size} />
          <span>{p.name}{#if p.kids}<span class="kids">{t("kids.badge")}</span>{/if}{#if p.locked}<span class="lock" aria-label={t("pin.locked")}><Icon name="lock" size={14} /></span>{/if}</span>
        </button>
      </li>
    {/each}
    {#if session.profiles.length < MAX_PROFILES && !isKids()}
      <li style:--i={session.profiles.length}>
        <button class="add" onclick={() => manage("/settings?new=1#perfis")}>
          <span class="plus" style:width="{size}px" style:height="{size}px"><Icon name="plus" size={Math.round(size / 3)} /></span>
          <span>{t("settings.addProfile")}</span>
        </button>
      </li>
    {/if}
  </ul>
  <button class="btn" onclick={() => manage("/settings#perfis")}>{t("profile.manage")}</button>
</div>

<style>
  .gate {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    flex-direction: column;
    align-items: center;
    /* "safe": with many profiles on a short screen the top stays reachable by scrolling. */
    justify-content: safe center;
    overflow-y: auto;
    gap: 40px;
    /* --topbar-h already holds the status bar on phones. */
    padding: var(--topbar-h) var(--gutter) calc(40px + var(--safe-bottom));
    background: radial-gradient(ellipse at 50% 30%, var(--ink-3), var(--ink) 70%);
    animation: in 320ms var(--ease-out) both;
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: scale(1.03);
    }
  }
  h1 {
    font-size: clamp(32px, 3.4vw, 48px);
  }
  .err {
    margin: -24px 0 0;
    color: var(--danger);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 28px;
  }
  li button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    color: var(--slate-2);
    font-size: 17px;
    font-weight: 600;
    transition: color var(--t-fast);
  }
  /* Profiles arrive one after the other. */
  li {
    animation: arrive 420ms var(--ease-out) both;
    animation-delay: calc(var(--i) * 55ms + 80ms);
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(14px) scale(0.94);
    }
  }
  li button :global(.avatar) {
    /* Each tile throws a glow of its own colour on the dark. */
    box-shadow: 0 22px 46px -22px var(--c);
    transition:
      transform var(--t-med) var(--ease-out),
      box-shadow var(--t-med) var(--ease-out);
  }
  li button :global(.avatar img) {
    transition: transform 420ms var(--ease-out);
  }
  .gate:focus {
    outline: none;
  }
  li button:hover,
  li button:focus-visible {
    color: var(--snow);
  }
  /* The ring around the portrait is the focus mark; no box around portrait and name. */
  li button:focus-visible {
    outline: none;
  }
  li button:hover :global(.avatar),
  li button:focus-visible :global(.avatar) {
    transform: scale(1.06);
    box-shadow:
      0 0 0 3px var(--snow),
      0 26px 54px -20px var(--c);
  }
  /* The portrait leans in a little when you point at it. */
  li button:hover :global(.avatar img),
  li button:focus-visible :global(.avatar img) {
    transform: scale(1.07);
  }
  li button:active :global(.avatar) {
    transform: scale(0.98);
  }
  .kids {
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.12);
    font-size: 0.75em;
    vertical-align: 1px;
  }
  .lock {
    display: inline-flex;
    margin-left: 6px;
    vertical-align: -1px;
    opacity: 0.75;
  }
  .plus {
    display: grid;
    place-items: center;
    border-radius: 22%;
    border: 2px dashed rgba(245, 245, 245, 0.25);
    color: var(--slate-2);
    transition:
      border-color var(--t-fast),
      color var(--t-fast),
      transform var(--t-med) var(--ease-out);
  }
  .add:hover .plus,
  .add:focus-visible .plus {
    border-color: var(--snow);
    color: var(--snow);
    transform: scale(1.06);
  }
  :global(html.mobile) .gate {
    gap: 28px;
  }
  :global(html.mobile) ul {
    gap: 18px 22px;
  }
</style>
