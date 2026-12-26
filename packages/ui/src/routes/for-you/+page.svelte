<script lang="ts">
  import { tick, untrack } from "svelte";
  import { goto } from "$app/navigation";
  import { navigating, page as location } from "$app/state";
  import { api, listen } from "#lib/api.ts";
  import BestMatch from "#lib/components/BestMatch.svelte";
  import DiscoverHead from "#lib/components/DiscoverHead.svelte";
  import { peopleOn } from "#lib/cast.ts";
  import Icon from "#lib/components/Icon.svelte";
  import Shelf from "#lib/components/Shelf.svelte";
  import SuggestionCard from "#lib/components/SuggestionCard.svelte";
  import TastePicker from "#lib/components/TastePicker.svelte";
  import TitleFilters from "#lib/components/TitleFilters.svelte";
  import { ForYouVisit, forgetForYou, reasonText, type NameOf } from "#lib/forYou.svelte.ts";
  import { t, tn } from "#lib/i18n/index.svelte.ts";
  import { localized, request } from "#lib/localize.svelte.ts";
  import { isKids, session } from "#lib/session.svelte.ts";
  import type { MetaPreview, Reason } from "#lib/types.ts";

  /** Picks that give the page something to go by. */
  const PICKS = 3;
  const TOAST_MS = 8000;

  // One visit, one profile, as it is: another device can make it a kids profile (or no longer
  // one) with this page open, and what it may see changes.
  const profile = $derived(session.active);
  const kids = $derived(isKids());
  const back = untrack(() => navigating.type === "popstate");
  const visit = $derived(
    new ForYouVisit({ forYou: api.forYou, mark: api.tasteMark, unmark: api.tasteUnmark }, profile, kids, back),
  );
  $effect(() => {
    const mine = visit;
    untrack(() => {
      // Nothing said to the one before stays: a message names a title.
      toast = null;
      nothingToPick = false;
      mine.open();
    });
    // Another device's history, or other add-ons: read again when there was nothing to show.
    // A page being read doesn't move.
    const reread = () => {
      if (!mine.best) mine.open();
    };
    const offs = [
      listen("sync-changed", reread),
      listen("addons-changed", () => {
        forgetForYou();
        reread();
      }),
    ];
    return () => {
      mine.close();
      for (const off of offs) off.then((f) => f());
    };
  });

  const shown = $derived(visit.page);
  const all = $derived([...(shown?.best.map((b) => b.meta) ?? []), ...(shown?.rows.flatMap((r) => r.items) ?? [])]);
  const leftOut = $derived(
    [visit.highlight ? "" : t("forYou.noMatch"), visit.unrated ? tn("forYou.unrated", visit.unrated) : ""].filter(Boolean).join(" "),
  );
  const tuning = $derived(location.url.searchParams.has("taste"));
  // The titles to pick from couldn't be read either.
  let nothingToPick = $state(false);
  const view = $derived(visit.view(tuning));
  // What leaves the device for this page: nothing but what TMDB is asked, when it may be.
  const privacy = $derived(peopleOn() ? t("forYou.privateTmdb") : t("forYou.private"));

  // The titles reasons name, in the app's language as their cards are.
  const bare = (x: { id: string; type: string; name: string }): MetaPreview => ({
    id: x.id,
    type: x.type,
    name: x.name,
    genres: [],
  });
  const nameOf: NameOf = (x) => localized(bare(x))?.name ?? x.name;
  const named = (r: Reason) => (r.why === "title" ? [r] : r.why === "person" ? r.titles : []);
  $effect(() => {
    const all = [...(shown?.best ?? []), ...(shown?.rows ?? [])].flatMap((x) => named(x.reason));
    if (all.length) request(...all.map(bare));
  });

  let toast = $state<{ text: string; undo?: string } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  function say(text: string, undo?: string) {
    toast = { text, undo };
    holdToast(false);
  }
  /** Under the pointer or with the focus in it, it waits: "Undo" must not run away. */
  function holdToast(hold: boolean) {
    clearTimeout(timer);
    if (!hold) timer = setTimeout(() => (toast = null), TOAST_MS);
  }
  $effect(() => () => clearTimeout(timer));
  // The adjust view has its own way to take a title back.
  $effect(() => {
    if (tuning) toast = null;
  });

  const cardOf = (id: string) =>
    [...document.querySelectorAll<HTMLElement>("[data-suggestion]")].find((c) => c.dataset.suggestion === id);

  async function refuse(m: MetaPreview) {
    // From the keyboard, the next title's button takes the focus of the one that went away.
    const card = cardOf(m.id);
    const beside = (card?.nextElementSibling ?? card?.previousElementSibling) as HTMLElement | null | undefined;
    const next = card?.contains(document.activeElement) ? beside?.dataset.suggestion : undefined;
    const saving = visit.refuse(m);
    say(t("forYou.hidden", { title: localized(m)?.name ?? m.name }), m.id);
    await tick();
    if (next) cardOf(next)?.querySelector<HTMLElement>("button")?.focus();
    await saving.catch(() => say(t("forYou.saveFailed")));
  }

  async function undo(id: string) {
    toast = null;
    try {
      await visit.undo(id);
    } catch {
      say(t("forYou.saveFailed"));
      return;
    }
    await tick();
    // Back where it was, with the focus on it (a card, or the page's first title).
    const back = cardOf(id)?.querySelector<HTMLElement>("a") ?? document.querySelector<HTMLElement>(".best .primary");
    back?.focus({ preventScroll: true });
  }

  /** Picked, or adjusted: the page again, by what it goes by now. */
  async function picked() {
    if (tuning) await goto("/for-you", { replace: true });
    scrollTo(0, 0);
    visit.again();
  }
  function retry() {
    nothingToPick = false;
    visit.search();
  }
</script>

<svelte:head><title>{t("forYou.title")} | Tutio</title></svelte:head>

{#snippet empty(title: string, text: string, action?: "retry" | "addons" | "explore")}
  <div class="empty">
    <h2>{title}</h2>
    <p class="muted">{text}</p>
    {#if action === "retry"}
      <button class="btn primary" onclick={retry}>{t("common.retry")}</button>
    {:else if action === "addons" && !isKids()}
      <a class="btn primary" href="/addons">{t("home.installAddon")}</a>
    {:else if action === "explore"}
      <div class="buttons">
        <a class="btn primary" href="/discover">{t("discover.title")}</a>
        <a class="btn" href="/for-you?taste">{t("forYou.adjust")}</a>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet tonight()}
  <a class="btn glass tonight" href="/tonight"><Icon name="moon" size={18} />{t("tonight.title")}</a>
{/snippet}

{#if view === "pick" || view === "adjust"}
  <div class="page">
    <DiscoverHead current="/for-you" children={view === "pick" ? tonight : undefined} />
    {#if nothingToPick}
      {@render empty(t("forYou.failedTitle"), t("forYou.failedText"), "retry")}
    {:else}
      <div class="intro">
        <h2>{view === "pick" ? t("forYou.coldTitle") : t("forYou.tuneTitle")}</h2>
        <p class="muted">{view === "pick" ? t("forYou.coldText") : t("forYou.likedText")} {privacy}</p>
      </div>
      <!-- It reads its titles once: another visit, another picker, even with the same view. -->
      {#key visit}
        <TastePicker
          enough={view === "pick" ? PICKS : 0}
          ondone={picked}
          onerror={(text) => say(text)}
          onempty={() => (nothingToPick = true)}
        />
      {/key}
    {/if}
  </div>
{:else if view === "page" && visit.best}
  <!-- The page's title floats over the artwork of its first title. -->
  <div class="over">
    <DiscoverHead current="/for-you">
      <div class="ways">
        {@render tonight()}
        <a class="btn glass adjust" href="/for-you?taste"><Icon name="tune" size={18} /><span>{t("forYou.adjust")}</span></a>
      </div>
    </DiscoverHead>
  </div>
  {#if visit.highlight}
    <BestMatch match={visit.highlight} {nameOf} onrefuse={refuse} onerror={(text) => say(text)} />
  {/if}
  <div class={["rows", { "without-best": !visit.highlight }]}>
    <div class="filters">
      <TitleFilters items={all} bind:filters={visit.filters} />
      <p class="muted" role="status">{leftOut}</p>
    </div>
    {#if shown?.offline}
      <p class="note" role="status">{t("forYou.offline")}</p>
    {/if}
    {#if shown?.knows === "thin"}
      <aside class="note">
        <span>{t("forYou.thin", { n: shown.known })}</span>
        <a class="btn small" href="/for-you?taste">{t("forYou.pickMore")}</a>
      </aside>
    {/if}
    {#each visit.rows as row, i (i)}
      {@const why = reasonText(row.reason, row.shares, nameOf)}
      <Shelf title={why.text} note={why.note}>
        {#each row.items as meta (meta.id)}
          <SuggestionCard {meta} onrefuse={refuse} />
        {/each}
      </Shelf>
    {/each}
    <p class="muted end">{privacy}</p>
  </div>
{:else}
  <div class="page">
    <DiscoverHead current="/for-you" children={view === "nothing" ? tonight : undefined} />
    {#if view === "looking"}
      <p class="muted looking" role="status">{visit.searching ? t("forYou.looking") : ""}</p>
      <div aria-hidden="true">
        <div class="ph-best skeleton"></div>
        <div class="ph-row">
          {#each Array(9) as _, i (i)}<div class="ph skeleton"></div>{/each}
        </div>
      </div>
    {:else if view === "blocked"}
      {@render empty(t("kids.blockedTitle"), t(`kids.blocked.${visit.blocked ?? "resting"}`))}
    {:else if view === "noAddons"}
      {@render empty(t("forYou.noneTitle"), t("discover.noneText"), "addons")}
    {:else if view === "unreachable"}
      {@render empty(t("forYou.failedTitle"), t("forYou.failedText"), "retry")}
    {:else}
      {@render empty(t("forYou.nothingTitle"), t("forYou.nothingText"), "explore")}
    {/if}
  </div>
{/if}

{#if toast}
  {@const id = toast.undo}
  <div
    class="toast"
    class:acts={id}
    role="group"
    onpointerenter={() => holdToast(true)}
    onpointerleave={() => holdToast(false)}
    onfocusin={() => holdToast(true)}
    onfocusout={() => holdToast(false)}
  >
    <span role="status">{toast.text}</span>
    {#if id}<button onclick={() => undo(id)}>{t("forYou.undo")}</button>{/if}
  </div>
{/if}

<style>
  .over {
    position: absolute;
    inset: calc(var(--topbar-h) + 28px) var(--gutter) auto;
    z-index: 2;
  }
  .over :global(.head) {
    justify-content: space-between;
  }
  /* Over a picture the quiet half needs more light than on the plain page. */
  .over :global(.halves) {
    text-shadow: 0 1px 14px rgba(13, 16, 25, 0.9);
  }
  .over :global(.halves a) {
    color: rgba(245, 245, 245, 0.76);
  }
  .over :global(.halves a:hover) {
    color: var(--snow);
  }
  .ways {
    display: flex;
    gap: 10px;
  }
  .page .tonight {
    margin-left: auto;
  }
  .tonight,
  .adjust {
    height: 40px;
    padding: 0 18px;
    font-size: 14px;
  }
  .rows {
    position: relative;
    margin-top: -34px;
    padding-bottom: 48px;
  }
  .filters {
    padding: 0 var(--gutter);
  }
  .filters p {
    margin: 0;
    font-size: 14px;
  }
  .filters p:not(:empty) {
    margin: -10px 0 24px;
  }
  /* Nothing to open with: under the page's title instead of the artwork. */
  .without-best {
    margin-top: 0;
    padding-top: calc(var(--topbar-h) + 136px);
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 18px;
    margin: 0 var(--gutter) 30px;
    padding: 14px 18px;
    border-radius: var(--radius-m);
    background: var(--ink-2);
    color: var(--slate-2);
  }
  .note span {
    flex: 1 1 320px;
  }
  .end {
    margin: 0;
    padding: 0 var(--gutter);
    font-size: 13px;
  }
  .intro {
    margin: 4px 0 22px;
  }
  .intro h2 {
    font-size: 24px;
  }
  .intro p {
    margin: 6px 0 0;
    max-width: 64ch;
  }
  .looking {
    min-height: 21px;
    margin: 0 0 16px;
  }
  .ph-best {
    height: clamp(260px, 46vh, 440px);
    border-radius: var(--radius-l);
  }
  .ph-row {
    display: flex;
    gap: 14px;
    margin-top: 34px;
    overflow: hidden;
  }
  .ph {
    flex: 0 0 var(--poster-w);
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 48px 0;
  }
  .empty h2 {
    font-size: 24px;
  }
  .empty p {
    margin: 0 0 8px;
    max-width: 56ch;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }
  .toast.acts {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 20px;
    width: max-content;
  }
  .toast button {
    flex: 0 0 auto;
    height: 44px;
    padding: 0 16px;
    border-radius: 999px;
    font-weight: 750;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .toast button:focus-visible {
    outline-color: var(--ink);
    outline-offset: -4px;
  }
  /* "Adjust" stays beside the title, and "Tonight" goes under it. */
  :global(html.mobile) .ways {
    display: contents;
  }
  :global(html.mobile) .tonight {
    order: 1;
    height: 44px;
  }
  :global(html.mobile) .adjust {
    width: 44px;
    height: 44px;
    padding: 0;
  }
  /* The icon is enough on a phone; the word stays for screen readers. */
  :global(html.mobile) .adjust span {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  :global(html.mobile) .rows {
    margin-top: 0;
  }
  /* A long reason keeps its line; what the titles share goes under it. */
  :global(html.mobile) .rows :global(.shelf h2) {
    flex-wrap: wrap;
    row-gap: 2px;
  }
  :global(html.mobile) .note .btn {
    height: 44px;
  }
</style>
