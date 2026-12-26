<script lang="ts">
  import { tick, untrack } from "svelte";
  import { goto } from "$app/navigation";
  import { page as location } from "$app/state";
  import { api, listen } from "#lib/api.ts";
  import { peopleOn } from "#lib/cast.ts";
  import Icon from "#lib/components/Icon.svelte";
  import ScrollRow from "#lib/components/ScrollRow.svelte";
  import TonightCard from "#lib/components/TonightCard.svelte";
  import TonightStage from "#lib/components/TonightStage.svelte";
  import { lengthText, type NameOf } from "#lib/forYou.svelte.ts";
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { localized, request } from "#lib/localize.svelte.ts";
  import { onDevice } from "#lib/pageStorage.ts";
  import { sourceMode } from "#lib/playback.svelte.ts";
  import { isKids, session, viewerStorageKey } from "#lib/session.svelte.ts";
  import { nothingPlays } from "#lib/sources.ts";
  import { forgetTonight, readWish, SEATS, TIMES, TonightVisit, type Wish } from "#lib/tonight.svelte.ts";
  import type { MetaPreview, TonightPick } from "#lib/types.ts";

  const TOAST_MS = 8000;

  // One visit, one profile, as it is (see "For you"). It opens on what was asked for last time,
  // or on the time a link says (Home's).
  const profile = $derived(session.active);
  const kids = $derived(isKids());
  const wishKey = $derived(viewerStorageKey("tonight"));
  const visit = $derived.by(() => {
    const kept = wishKey && onDevice.get(wishKey);
    const wish = readWish(kept, untrack(() => location.url.searchParams));
    return new TonightVisit({ tonight: api.tonight, mark: api.tasteMark, unmark: api.tasteUnmark }, profile, kids, wish);
  });
  const keep = (wish: Wish) => wishKey && onDevice.set(wishKey, JSON.stringify(wish));

  $effect(() => {
    const mine = visit;
    untrack(() => {
      toast = null;
      surprising = false;
      // Kept as if chosen here, and off the address: coming back finds the last choice.
      if (location.url.searchParams.has("time")) {
        keep(mine.wish);
        goto("/tonight", { replace: true });
      }
      mine.open();
    });
    // Another device's history, or other add-ons: read again when there was nothing to show.
    const reread = () => {
      if (mine.view !== "cards") mine.open();
    };
    const offs = [
      listen("sync-changed", reread),
      listen("addons-changed", () => {
        forgetTonight();
        reread();
        readAddons();
      }),
    ];
    return () => {
      mine.close();
      for (const off of offs) off.then((f) => f());
    };
  });

  // Whether anything would play: without an add-on that gives videos, a film opens its page.
  let plays = $state(true);
  function readAddons() {
    api.addons().then(
      (all) => (plays = !nothingPlays(all)),
      () => {},
    );
  }
  $effect(readAddons);
  const direct = $derived(plays && sourceMode() === "auto");

  let now = $state(Date.now());
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), 20_000);
    return () => clearInterval(timer);
  });
  const clock = (at: number) =>
    new Intl.DateTimeFormat(locale(), { hour: "numeric", minute: "2-digit" }).format(at);

  const times = [...TIMES, null];
  function ask(change: Partial<Wish>) {
    const wish = { ...visit.wish, ...change };
    keep(wish);
    surprising = false;
    visit.ask(wish);
  }

  // The titles reasons name, in the app's language as their cards are.
  const bare = (x: { id: string; type: string; name: string }): MetaPreview => ({ ...x, genres: [] });
  const nameOf: NameOf = (x) => localized(bare(x))?.name ?? x.name;
  $effect(() => {
    const named = visit.seats.flatMap((p) => {
      const r = p?.reason;
      return r?.why === "title" ? [r] : r?.why === "person" || r?.why === "unlike" ? r.titles : [];
    });
    if (named.length) request(...named.map((x) => bare({ id: x.id, type: x.type, name: x.name })));
  });

  let surprising = $state(false);
  let surpriseButton = $state<HTMLElement>();
  async function endSurprise() {
    surprising = false;
    await tick();
    if (document.activeElement === document.body) surpriseButton?.focus({ preventScroll: true });
  }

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

  // Said to who can't see the card change.
  let news = $state("");
  const titleOf = (p: TonightPick) => localized(p.meta)?.name ?? p.meta.name;

  /** The card in `seat` was turned down: the focus stays on the same button of the next one. */
  async function moved(seat: number, button: "next" | "hide") {
    await tick();
    const pick = visit.seats[seat];
    news = pick ? `${t(`tonight.place.${pick.place}`)}: ${titleOf(pick)}` : "";
    const lost = document.activeElement === document.body || !document.activeElement;
    if (!lost) return;
    const card = [...document.querySelectorAll("[data-tonight]")][Math.min(seat, visit.seats.length - 1)];
    (card?.querySelector<HTMLElement>(`[data-act=${button}]`) ?? document.querySelector<HTMLElement>(".empty .btn"))?.focus({
      preventScroll: true,
    });
  }
  function next(pick: TonightPick, seat: number) {
    visit.next(pick.meta.id);
    moved(seat, "next");
  }
  function refuse(pick: TonightPick, seat: number) {
    const saving = visit.refuse(pick.meta.id);
    say(t("forYou.hidden", { title: titleOf(pick) }), pick.meta.id);
    moved(seat, "hide");
    saving.catch(() => say(t("forYou.saveFailed")));
  }
  async function undo(id: string) {
    toast = null;
    try {
      await visit.undo(id);
    } catch {
      return say(t("forYou.saveFailed"));
    }
    await tick();
    document.querySelector<HTMLElement>(`[data-tonight="${CSS.escape(id)}"] .primary`)?.focus({ preventScroll: true });
  }

  const privacy = $derived(peopleOn() ? t("tonight.privateTmdb") : t("forYou.private"));
</script>

<svelte:head><title>{t("tonight.title")} | Tutio</title></svelte:head>

{#snippet empty(title: string, text: string, buttons?: import("svelte").Snippet)}
  <div class="empty">
    <h2>{title}</h2>
    <p class="muted">{text}</p>
    {#if buttons}<div class="buttons">{@render buttons()}</div>{/if}
  </div>
{/snippet}
{#snippet loosen()}
  {#if visit.wish.minutes}
    <button class="btn primary" onclick={() => ask({ minutes: null })}>{t("tonight.dropTime")}</button>
  {/if}
  {#if visit.wish.mood}
    <button class="btn" class:primary={!visit.wish.minutes} onclick={() => ask({ mood: null })}>{t("tonight.dropMood")}</button>
  {/if}
{/snippet}
{#snippet again()}<button class="btn primary" onclick={() => visit.startOver()}>{t("tonight.startOver")}</button>{/snippet}
{#snippet retry()}<button class="btn primary" onclick={() => visit.open()}>{t("common.retry")}</button>{/snippet}
{#snippet addons()}{#if !kids}<a class="btn primary" href="/addons">{t("home.installAddon")}</a>{/if}{/snippet}
{#snippet explore()}<a class="btn primary" href="/discover">{t("discover.title")}</a>{/snippet}

<div class="page tonight">
  <header>
    <h1>{t("tonight.title")}</h1>
    {#if visit.view === "cards" && visit.left.length > 1}
      <button class="btn glass surprise" bind:this={surpriseButton} aria-pressed={surprising} onclick={() => (surprising ? endSurprise() : (surprising = true))}>
        <Icon name="shuffle" size={18} />{t("tonight.surprise")}
      </button>
    {/if}
  </header>

  {#if visit.view === "blocked"}
    {@render empty(t("kids.blockedTitle"), t(`kids.blocked.${visit.answer?.blocked ?? "resting"}`))}
  {:else}
    <div class="wish">
      <span class="what" aria-hidden="true">{t("tonight.time")}</span>
      <div class="chips times">
        <ScrollRow label={t("tonight.time")} current={String(visit.wish.minutes)}>
          {#each times as minutes (minutes)}
            <button aria-pressed={visit.wish.minutes === minutes} onclick={() => ask({ minutes })}>
              {minutes ? lengthText(minutes) : t("tonight.noLimit")}
              {#if minutes}<small>{t("tonight.until", { time: clock(now + minutes * 60_000) })}</small>{/if}
            </button>
          {/each}
        </ScrollRow>
      </div>
      <span class="what" aria-hidden="true">{t("tonight.mood")}</span>
      <div class="chips">
        <!-- The moods come with the first answer: the last choice is looked for again then. -->
        <ScrollRow label={t("tonight.mood")} current={`${visit.wish.mood}|${visit.moods.length}`}>
          <button aria-pressed={visit.wish.mood === null} onclick={() => ask({ mood: null })}>{t("tonight.mood.any")}</button>
          {#each visit.moods as mood (mood)}
            <button aria-pressed={visit.wish.mood === mood} onclick={() => ask({ mood })}>{t(`tonight.mood.${mood}`)}</button>
          {/each}
        </ScrollRow>
      </div>
    </div>

    <p class="heard" class:shown={visit.view === "looking"} role="status">
      {visit.view === "looking" ? t("forYou.looking") : news}
    </p>

    {#if surprising && visit.view === "cards"}
      <div class="space">
        <TonightStage
          from={visit.left}
          draw={() => visit.surprise()}
          {nameOf}
          {now}
          {direct}
          onclose={endSurprise}
        />
      </div>
    {:else if visit.view === "cards"}
      <ul class="cards space scroll-x">
        <!-- By place, not by title: a phone stays on the card whose title was just turned down. -->
        {#each visit.seats as pick, seat (seat)}
          <li style:--seat={seat}>
            {#key pick?.meta.id}
              <div class="place">
                {#if pick}
                  <h2>{t(`tonight.place.${pick.place}`)}</h2>
                  <TonightCard {pick} label={t(`tonight.place.${pick.place}`)} {nameOf} {now} {direct}>
                    <button
                      class="btn glass"
                      data-act="next"
                      onclick={() => next(pick, seat)}
                      aria-label={`${t("tonight.next")}: ${titleOf(pick)}`}>{t("tonight.next")}</button
                    >
                    <button
                      class="btn glass brief"
                      data-act="hide"
                      onclick={() => refuse(pick, seat)}
                      aria-label={t("forYou.notInterestedIn", { title: titleOf(pick) })}
                      title={t("forYou.notInterested")}><Icon name="hide" size={18} /><span>{t("forYou.notInterested")}</span></button
                    >
                  </TonightCard>
                {:else}
                  <div class="ph skeleton" aria-hidden="true"></div>
                {/if}
              </div>
            {/key}
          </li>
        {/each}
      </ul>
    {:else if visit.view === "looking"}
      <ul class="cards space" aria-hidden="true">
        {#each Array(SEATS) as _, i (i)}
          <li style:--seat={i}><div class="place"><div class="ph skeleton"></div></div></li>
        {/each}
      </ul>
    {:else if visit.view === "allOut"}
      {@render empty(t("tonight.allOutTitle"), t("tonight.allOutText"), again)}
    {:else if visit.view === "noAddons"}
      {@render empty(t("forYou.noneTitle"), t("discover.noneText"), addons)}
    {:else if visit.view === "unreachable"}
      {@render empty(t("forYou.failedTitle"), t("forYou.failedText"), retry)}
    {:else if visit.wish.minutes || visit.wish.mood}
      {@render empty(t("tonight.nothingTitle"), t("tonight.nothingText"), loosen)}
    {:else}
      {@render empty(t("forYou.nothingTitle"), t("forYou.nothingText"), explore)}
    {/if}

    <footer>
      {#if visit.view === "cards" && visit.answer?.offline}<p>{t("forYou.offline")}</p>{/if}
      {#if visit.view === "cards" && visit.answer?.knows === "cold"}
        <p>{t("tonight.cold")} <a href="/for-you?taste">{t("forYou.pickMore")}</a></p>
      {/if}
      <p>{privacy}</p>
    </footer>
  {/if}
</div>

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
  .tonight {
    /* Everything above the cards, and the air under them. */
    --around: 316px;
    /* What a card needs for its words; less in a low window, where it leaves the synopsis out. */
    --least: 430px;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 24px;
    min-height: 44px;
    margin-bottom: 14px;
  }
  h1 {
    font-size: 34px;
    line-height: 44px;
  }
  .surprise[aria-pressed="true"] {
    background: rgba(245, 245, 245, 0.18);
  }
  .wish {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    align-items: center;
    gap: 8px 20px;
  }
  .what {
    color: var(--slate-2);
    font-weight: 600;
  }
  .chips {
    min-width: 0;
    padding: 3px 0;
  }
  .chips button {
    display: inline-flex;
    flex: none;
    align-items: baseline;
    gap: 7px;
    height: 40px;
    padding: 0 16px;
    border-radius: 999px;
    background: rgba(245, 245, 245, 0.08);
    font-size: 14.5px;
    font-weight: 600;
    line-height: 40px;
    white-space: nowrap;
    transition:
      background var(--t-fast),
      color var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .chips button:hover {
    background: rgba(245, 245, 245, 0.16);
  }
  .chips button:active {
    transform: scale(0.96);
  }
  .chips button[aria-pressed="true"] {
    background: var(--snow);
    color: var(--ink);
  }
  .chips small {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--slate-2);
    font-variant-numeric: tabular-nums;
  }
  .chips button[aria-pressed="true"] small {
    color: #4a5164;
  }
  .heard {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
  }
  /* Over the first empty card, where its words will be. */
  .heard.shown {
    width: auto;
    height: auto;
    margin-top: 21px;
    color: var(--slate-2);
    clip-path: none;
  }
  .space {
    height: clamp(var(--least), calc(100dvh - var(--around)), 700px);
    margin-top: 20px;
  }
  .cards {
    display: grid;
    grid-auto-flow: column;
    /* Three across; in a narrow window they keep a size to be read at, and go on to the side. */
    grid-auto-columns: max(264px, calc((100% - 44px) / 3));
    gap: 22px;
    padding: 0;
    margin-bottom: 0;
    list-style: none;
  }
  .cards li {
    min-width: 0;
    min-height: 0;
  }
  .place {
    display: flex;
    flex-direction: column;
    height: 100%;
    animation: rise 460ms var(--ease-out) both;
    animation-delay: calc(var(--seat) * 60ms);
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(14px);
    }
  }
  .cards h2 {
    margin-bottom: 10px;
    overflow: hidden;
    font-size: 19px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .place > :global(.card),
  .ph {
    flex: 1;
    height: auto;
    min-height: 0;
  }
  .ph {
    /* Where the words over a card go. */
    margin-top: 32px;
    border-radius: var(--radius-l);
  }
  footer {
    margin-top: 22px;
    color: var(--slate);
    font-size: 13px;
  }
  footer p {
    margin: 0 0 6px;
  }
  footer a {
    color: var(--snow);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 56px 0;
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
  /* Clear of the cards' buttons: turning down two in a row must not wait for it. */
  .toast {
    bottom: 10px;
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

  /* Phones: one card at a time, the next one showing its edge. */
  :global(html.mobile) .tonight {
    --around: calc(var(--topbar-h) + var(--bottomnav-h) + 206px);
    --least: 400px;
  }
  @media (max-height: 680px) {
    .tonight,
    :global(html.mobile) .tonight {
      --least: 330px;
    }
  }
  :global(html.mobile) header {
    flex-wrap: nowrap;
    margin-bottom: 10px;
  }
  :global(html.mobile) h1 {
    font-size: 28px;
  }
  :global(html.mobile) .surprise {
    flex: none;
    padding: 0 16px;
    font-size: 14px;
  }
  :global(html.mobile) .wish {
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
  }
  /* The choices say what they are. */
  :global(html.mobile) .what {
    display: none;
  }
  :global(html.mobile) .chips {
    padding: 2px 0;
  }
  :global(html.mobile) .chips button {
    height: 44px;
    line-height: 44px;
  }
  /* All four at a glance, sharing the width: when it would end is on the cards. */
  :global(html.mobile) .times button {
    flex: 1 0 auto;
    justify-content: center;
    padding: 0 9px;
  }
  :global(html.mobile) .chips small {
    display: none;
  }
  :global(html.mobile) .heard.shown {
    margin-top: 11px;
  }
  :global(html.mobile) .space {
    height: clamp(var(--least), calc(100dvh - var(--around)), 620px);
    margin-top: 12px;
  }
  :global(html.mobile) .cards {
    grid-auto-columns: min(86%, 420px);
    gap: 12px;
    margin-inline: calc(-1 * var(--gutter));
    padding-inline: var(--gutter);
    scroll-padding-inline: var(--gutter);
    scroll-snap-type: x mandatory;
  }
  :global(html.mobile) .cards li {
    scroll-snap-align: start;
  }
  :global(html.mobile) .toast {
    top: calc(var(--topbar-h) + 10px);
    bottom: auto;
  }
  :global(html.mobile) .cards h2 {
    margin-bottom: 8px;
    font-size: 17px;
  }
</style>
