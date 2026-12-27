<script lang="ts">
  import { tick } from "svelte";
  import { modal } from "#lib/a11y.ts";
  import { accountPage } from "#lib/accountPage.ts";
  import { closeOnBack } from "#lib/back.ts";
  import { goto } from "$app/navigation";
  import { AWAY_MS, api, inWeb, listen } from "#lib/api.ts";
  import { errorTextOr, locale, t } from "#lib/i18n/index.svelte.ts";
  import { mayDeleteProfile, mayEditProfile } from "#lib/household.ts";
  import { closeOnboarding, onboarding } from "#lib/onboarding.svelte.ts";
  import { nuvioHere } from "#lib/platform.ts";
  import { neighbour, position, settle, setupSteps, type SetupFacts, type Step, type StepId } from "#lib/onboardingSteps.ts";
  import { restoreBackup } from "#lib/restore.ts";
  import { MAX_PROFILES, askWhoIsWatching, loadProfiles, session } from "#lib/session.svelte.ts";
  import { nothingPlays } from "#lib/sources.ts";
  import type { AddonsAccess, CatalogRef, MetaPreview, Profile } from "#lib/types.ts";
  import AccountForm from "./AccountForm.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import ImportPanel from "./ImportPanel.svelte";
  import ProfileEditor from "./ProfileEditor.svelte";

  /**
   * The first-launch guide, for the person who sets Tutio up for the family (J-1): bring the
   * add-ons, make the profiles, put the family on every device. At most three steps, each one
   * skippable; what is already done turns into a quick confirmation (lib/onboardingSteps.ts).
   * Shown once per device (E-1) and again from Settings › About.
   */

  // Until the first read lands: nothing known plays, no server, so step 1 leads with the ways in.
  const unknown: SetupFacts = { plays: null, profiles: session.profiles.length, syncAvailable: false, signedIn: false };
  let facts = $state<SetupFacts>(unknown);
  let email = $state<string | null>(null);
  let access = $state<AddonsAccess | null>(null);
  let steps = $state<Step[]>(setupSteps(unknown));
  let current = $state<StepId>("addons");
  // What the step shows: its choices, or one of them opened in place.
  let view = $state<"choose" | "import" | "signIn" | "signUp">("choose");
  // "Add an add-on" picked: Add-ons opens when the guide ends, where the address is pasted.
  let openAddons = $state(false);
  // Signed in inside the guide: the account may have brought other people's profiles.
  let signedInHere = false;
  let editing = $state<number | null>(null);
  let restoring = $state(false);
  let note = $state<string | null>(null);
  let posters = $state<string[]>([]);
  let heading = $state<HTMLElement>();

  const step = $derived(steps.find((s) => s.id === current) ?? steps[0]);
  const where = $derived(position(steps, step.id));
  const last = $derived(neighbour(steps, step.id, 1) === null);
  // What the step itself offers leads, the account: "Next" steps back, being the way past it.
  const ownPrimary = $derived(step.id === "family" && step.account !== "signedIn");
  const editingProfile = $derived(editing ? session.profiles.find((p) => p.id === editing) : undefined);

  // The steps show once the first read is in: the count must not jump under the person's eyes.
  let loaded = $state(false);
  let readSeq = 0;

  /** Reads what the device has now and works out the steps again (the newest read wins). */
  async function replan() {
    const mine = ++readSeq;
    const [addons, sync, who] = await Promise.all([
      api.addons().catch(() => null),
      api.syncStatus().catch(() => null),
      api.addonsAccess().catch(() => null),
    ]);
    if (mine !== readSeq) return;
    facts = {
      plays: addons ? !nothingPlays(addons) : null,
      profiles: session.profiles.length,
      syncAvailable: !!sync?.available,
      signedIn: !!sync?.email,
    };
    email = sync?.email ?? null;
    access = who;
    steps = setupSteps(facts);
    current = settle(steps, current)?.id ?? steps[steps.length - 1].id;
    loaded = true;
  }

  // The backdrop is a wall of real posters from the catalog add-on (installed in the
  // background on first launch, so it may arrive a moment later).
  async function loadPosters() {
    if (posters.length) return;
    const board = await api.board().catch(() => [] as CatalogRef[]);
    for (const c of board.slice(0, 2)) {
      const items = await api.catalog(c).catch(() => [] as MetaPreview[]);
      const urls = items.map((m) => m.poster).filter((p): p is string => !!p);
      if (urls.length >= 12) {
        // Six rows of seven cover any window, even when the catalog page is short.
        posters = Array.from({ length: 42 }, (_, i) => urls[i % urls.length]);
        return;
      }
    }
  }

  $effect(() => {
    replan();
    loadPosters();
    // Add-ons and profiles also arrive on their own (first-launch installs, an account's sync).
    const offAddons = listen("addons-changed", () => {
      loadPosters();
      replan();
    });
    const offSync = listen("sync-changed", replan);
    return () => {
      offAddons.then((f) => f());
      offSync.then((f) => f());
    };
  });

  // Opened again from Settings, the phone's Back closes it as Esc does. The first one stays until
  // it is finished or skipped: Back leaves the app, as on its first screen.
  $effect(() => {
    if (!onboarding.first) return closeOnBack(closeOnboarding);
  });

  // A new step, or back to a step's choices: the button pressed is gone, so focus goes to the
  // heading (screen readers read where they are). An opened form focuses its own first field.
  let seen = "";
  $effect(() => {
    const at = `${current}:${view}`;
    if (!seen) {
      seen = at;
      return;
    }
    seen = at;
    if (view === "choose" || view === "import") tick().then(() => heading?.focus({ preventScroll: false }));
  });

  async function go(dir: 1 | -1) {
    await replan();
    const to = neighbour(steps, current, dir);
    if (to === null) {
      if (dir === 1) await finish();
      return;
    }
    view = "choose";
    editing = null;
    note = null;
    current = to;
  }

  /** Ends the guide (the last step, or "Skip setup") and lands on the home, or on Add-ons. */
  async function finish() {
    await api.setSetting("welcome_done", "1").catch(() => {});
    // The account may bring profiles from another device: then "who's watching?" follows. A
    // fresh install already counted itself as chosen (it had one profile), so ask again here.
    const ask = signedInHere && session.profiles.length > 1;
    const next = openAddons ? "/addons" : "/";
    closeOnboarding();
    if (ask) askWhoIsWatching(next);
    goto(next);
  }

  async function signedIn() {
    signedInHere = true;
    view = "choose";
    await loadProfiles();
    await replan();
  }

  async function restore(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    restoring = true;
    note = null;
    try {
      note = await restoreBackup(file);
      await replan();
    } catch (err) {
      note = errorTextOr(err, "err.unexpected");
    } finally {
      restoring = false;
    }
  }

  function edit(p: Profile | null) {
    editing = p ? p.id : 0;
  }

  // Saving, deleting or cancelling removes the button pressed: focus goes back to the heading.
  function editorClosed() {
    editing = null;
    tick().then(() => heading?.focus());
  }
</script>

<div
  class="welcome"
  role="dialog"
  aria-modal="true"
  aria-label={t("onboarding.dialog")}
  tabindex="-1"
  use:modal={{ focusSelf: true, onEscape: onboarding.first ? undefined : closeOnboarding }}
>
  <div class="wall" aria-hidden="true">
    {#each posters as src, i (i)}
      <img {src} alt="" loading="lazy" decoding="async" />
    {/each}
  </div>

  <div class="panel">
    <div class="top">
      <img src="/brand/mark-dark-bg.png" alt="" width="44" height="44" />
      <div class="where">
        {#if onboarding.first}<span class="hello">{t("onboarding.welcome")}</span>{/if}
        {#if loaded}<span>{t("onboarding.stepOf", { n: where.n, total: where.total })}</span>{/if}
      </div>
    </div>
    {#if loaded}
      <div class="bars" aria-hidden="true">
        {#each steps as s, i (s.id)}<span class:on={i < where.n}></span>{/each}
      </div>

      {#key step.id}
        <div class="step">
          {#if step.id === "addons"}
            <h1 bind:this={heading} tabindex="-1">{t("onboarding.addonsTitle")}</h1>
            {#if view === "import"}
              <div class="opened">
                <ImportPanel oncontinue={() => go(1)} />
                <button class="btn" onclick={() => (view = "choose")}>{t("common.back")}</button>
              </div>
            {:else if view === "signIn" || view === "signUp"}
              <div class="opened">
                <AccountForm start={view} ondone={signedIn} oncancel={() => (view = "choose")} />
              </div>
            {:else}
              <p class="lead">{step.mode === "ready" ? t("onboarding.addonsReady") : t("onboarding.addonsText")}</p>
              {#if facts.signedIn && email}<p class="ok" role="status"><Icon name="check" size={16} />{t("onboarding.signedIn", { email })}</p>{/if}
              <div class="choices">
                {#if inWeb && step.signIn}
                  <!-- In a browser most people arrive from a device that has it all: the account first. -->
                  <button class="choice lead-choice" onclick={() => (view = "signIn")}>
                    <Icon name="person" size={22} />
                    <span><b>{t("onboarding.webSignIn")}</b><small>{t("onboarding.webSignInText")}</small></span>
                  </button>
                {/if}
                <button class="choice" onclick={() => (view = "import")}>
                  <Icon name="plus" size={22} />
                  <span><b>{t(nuvioHere ? "onboarding.import" : "onboarding.importStremio")}</b><small>{t("onboarding.importText")}</small></span>
                </button>
                <button class="choice" aria-pressed={openAddons} class:on={openAddons} onclick={() => (openAddons = !openAddons)}>
                  <Icon name={openAddons ? "check" : "addons"} size={22} />
                  <span>
                    <b>{t("onboarding.addAddon")}</b>
                    <small>{openAddons ? t("onboarding.addAddonLater") : t("onboarding.addAddonText")}</small>
                  </span>
                </button>
              </div>
              <div class="more">
                {#if step.signIn && !inWeb}
                  <button class="link" onclick={() => (view = "signIn")}>{t("onboarding.haveAccount")}</button>
                {/if}
                <label class="link file" class:disabled={restoring}>
                  {restoring ? t("settings.restoring") : t("onboarding.restore")}
                  <input type="file" accept="application/json,.json" onclick={() => api.holdUpdates(AWAY_MS)} onchange={restore} disabled={restoring} />
                </label>
              </div>
              {#if note}<p class="note" role="status">{note}</p>{/if}
            {/if}
          {:else if step.id === "people"}
            <h1 bind:this={heading} tabindex="-1">{t("onboarding.peopleTitle")}</h1>
            <p class="lead">{step.mode === "confirm" ? t("onboarding.peopleConfirm") : t("onboarding.peopleText")}</p>
            <ul class="people">
              {#each session.profiles as p (p.id)}
                <li>
                  {#if mayEditProfile(access, p.id)}
                    <button class="person" class:on={editing === p.id} aria-label={t("onboarding.editProfile", { name: p.name })} onclick={() => edit(p)}>
                      <Avatar name={p.name} color={p.color} avatar={p.avatar} size={76} />
                      <span>{p.name}</span>
                    </button>
                  {:else}
                    <span class="person">
                      <Avatar name={p.name} color={p.color} avatar={p.avatar} size={76} />
                      <span>{p.name}</span>
                    </span>
                  {/if}
                </li>
              {/each}
              {#if session.profiles.length < MAX_PROFILES}
                <li>
                  <button class="person add" class:on={editing === 0} onclick={() => edit(null)}>
                    <span class="plus"><Icon name="plus" size={26} /></span>
                    <span>{t("settings.addProfile")}</span>
                  </button>
                </li>
              {/if}
            </ul>
            {#if editing !== null && (editing === 0 || editingProfile)}
              {#key editing}
                <ProfileEditor
                  profile={editingProfile ?? null}
                  tile={48}
                  canDelete={!!editingProfile && session.profiles.length > 1 && mayDeleteProfile(access, editingProfile.id, session.active)}
                  onclose={editorClosed}
                />
              {/key}
            {/if}
          {:else}
            <h1 bind:this={heading} tabindex="-1">{t("onboarding.familyTitle")}</h1>
            {#if view === "signIn" || view === "signUp"}
              <div class="opened">
                <AccountForm start={view} ondone={signedIn} oncancel={() => (view = "choose")} />
              </div>
            {:else if step.account === "signedIn" && email}
              <p class="lead">{t("onboarding.familySignedIn", { email })}</p>
            {:else}
              <p class="lead">{t("onboarding.familyText")}</p>
              <div class="actions">
                <button class="btn primary big" onclick={() => (view = "signUp")}>{t("onboarding.createAccount")}</button>
                <button class="btn big" onclick={() => (view = "signIn")}>{t("onboarding.signIn")}</button>
              </div>
            {/if}
            <!-- The family's own choices live in the account on the site (opens in the browser). -->
            <p class="site">
              {t("onboarding.accountSite")}
              <a href={accountPage(locale())} target="_blank" rel="noreferrer">{t("onboarding.accountSiteLink")}</a>
            </p>
          {/if}
        </div>
      {/key}

      <!-- An open form has its own way out: "Next" beside it would drop what was typed. -->
      {#if view === "choose" && editing === null}
        <div class="foot">
          <div class="actions">
            <button class="btn big" class:primary={!ownPrimary} onclick={() => go(1)}>{last ? t("onboarding.done") : t("onboarding.next")}</button>
            {#if where.n > 1}<button class="btn big" onclick={() => go(-1)}>{t("common.back")}</button>{/if}
          </div>
          {#if !last}<button class="link" onclick={finish}>{t("onboarding.skipAll")}</button>{/if}
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .welcome:focus {
    outline: none;
  }
  .welcome {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    /* From the top, so the steps change under a title and bars that stay put; about the middle of
       a tall window. A longer step scrolls. */
    align-items: flex-start;
    padding: max(calc(var(--topbar-h) + 24px), calc(50vh - 300px)) var(--gutter) calc(40px + var(--safe-bottom));
    overflow-x: hidden;
    overflow-y: auto;
    background: var(--ink);
  }
  /* Tilted poster wall, fading into the ink on the side where the text sits. Fixed, like the
     fade over it, so both stay put while the steps scroll. */
  .wall {
    position: fixed;
    inset: -20% -10% -20% 30%;
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 14px;
    align-content: center;
    transform: rotate(-8deg);
    opacity: 0.5;
    pointer-events: none;
  }
  .wall img {
    width: 100%;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--radius-m);
    background: var(--ink-2);
    animation: show var(--t-slow) var(--ease-out) both;
  }
  @keyframes show {
    from {
      opacity: 0;
    }
  }
  .welcome::before {
    content: "";
    position: fixed;
    inset: 0;
    z-index: 1;
    background:
      linear-gradient(90deg, var(--ink) 38%, rgba(13, 16, 25, 0.86) 60%, rgba(13, 16, 25, 0.25) 100%),
      linear-gradient(0deg, var(--ink) 0%, transparent 30%);
    pointer-events: none;
  }
  .panel {
    position: relative;
    z-index: 2;
    width: min(600px, 100%);
    /* Room for any step's choices: "Next" stays put as well. */
    min-height: min(560px, calc(100vh - var(--topbar-h) - 120px));
    display: flex;
    flex-direction: column;
    align-items: stretch;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .where {
    display: flex;
    flex-direction: column;
    font-size: 13px;
    font-weight: 600;
    color: var(--slate);
  }
  .hello {
    font-family: var(--font-display);
    font-size: 16px;
    color: var(--snow);
  }
  .bars {
    display: flex;
    gap: 6px;
    margin: 18px 0 28px;
  }
  .bars span {
    flex: 1;
    height: 4px;
    border-radius: 999px;
    background: var(--ink-4);
    transition: background var(--t-med) var(--ease-out);
  }
  .bars span.on {
    background: var(--snow);
  }
  .step {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    animation: rise var(--t-med) var(--ease-out) both;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  h1 {
    font-size: clamp(32px, 3.6vw, 48px);
  }
  h1:focus {
    outline: none;
  }
  .lead {
    margin: 12px 0 24px;
    font-size: 16.5px;
    line-height: 1.55;
    color: var(--slate-2);
    max-width: 48ch;
  }
  .ok {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    margin: -10px 0 20px;
    color: var(--ok);
    font-weight: 600;
  }
  .ok :global(svg) {
    flex: 0 0 auto;
    margin-top: 3px;
  }
  .choices {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    width: 100%;
  }
  .lead-choice {
    grid-column: 1 / -1;
  }
  .choice {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    padding: 18px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    box-shadow: inset 0 0 0 1px var(--line);
    text-align: left;
    transition:
      background var(--t-fast),
      box-shadow var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .choice:hover {
    background: var(--ink-3);
  }
  .choice:active {
    transform: scale(0.98);
  }
  .choice.on {
    background: var(--ink-3);
    box-shadow: inset 0 0 0 2px var(--snow);
  }
  .choice span {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .choice b {
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 650;
    line-height: 1.25;
  }
  .choice small {
    font-size: 13px;
    color: var(--slate-2);
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 10px 22px;
    margin-top: 18px;
  }
  .link {
    padding: 0;
    color: var(--slate-2);
    font-size: 14px;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
    text-decoration-color: rgba(245, 245, 245, 0.3);
    transition: color var(--t-fast);
    cursor: pointer;
  }
  .link:hover {
    color: var(--snow);
  }
  .file {
    position: relative;
  }
  .file input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  /* The hidden file input takes the focus: the ring goes on its label. */
  .file:focus-within {
    outline: 2px solid var(--snow);
    outline-offset: 3px;
    border-radius: var(--radius-s);
  }
  .file.disabled {
    opacity: 0.55;
    pointer-events: none;
  }
  .note {
    margin: 14px 0 0;
    color: var(--slate-2);
  }
  .opened {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 14px;
    width: 100%;
    margin-top: 22px;
  }
  .people {
    list-style: none;
    margin: 0 0 18px;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
  }
  .person {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    width: 92px;
    color: var(--slate-2);
    font-size: 14px;
    font-weight: 600;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .person :global(.avatar) {
    transition:
      transform var(--t-med) var(--ease-out),
      box-shadow var(--t-med) var(--ease-out);
  }
  button.person:hover,
  button.person:focus-visible,
  .person.on {
    color: var(--snow);
  }
  button.person:focus-visible {
    outline: none;
  }
  button.person:hover :global(.avatar),
  button.person:focus-visible :global(.avatar),
  .person.on :global(.avatar),
  .person.on .plus {
    box-shadow: 0 0 0 3px var(--snow);
  }
  button.person:hover :global(.avatar) {
    transform: scale(1.04);
  }
  .plus {
    display: grid;
    place-items: center;
    width: 76px;
    height: 76px;
    border-radius: 22%;
    border: 2px dashed rgba(245, 245, 245, 0.25);
    transition: border-color var(--t-fast);
  }
  .add:hover .plus,
  .add:focus-visible .plus {
    border-color: var(--snow);
  }
  .step :global(.editor) {
    width: 100%;
    /* Down to the window's edge: "bottom" counts from inside this page's own padding. */
    --editor-foot: calc(-40px - var(--safe-bottom));
  }
  .step :global(.editor .row) {
    padding-bottom: calc(14px + var(--safe-bottom));
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .btn.big {
    height: 50px;
    padding: 0 28px;
    font-size: 16px;
  }
  .site {
    margin: 26px 0 0;
    padding-top: 18px;
    border-top: 1px solid var(--line);
    width: 100%;
    font-size: 14px;
    color: var(--slate);
  }
  .site a {
    color: var(--snow);
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-top: auto;
    padding-top: 28px;
  }
  @media (max-width: 760px) {
    .welcome {
      padding-top: calc(var(--safe-top) + 40px);
    }
    .panel {
      min-height: 100%;
    }
    .wall {
      inset: -20% -40% -20% -10%;
      opacity: 0.25;
    }
    .choices {
      grid-template-columns: 1fr;
    }
    .person {
      width: 76px;
    }
  }
</style>
