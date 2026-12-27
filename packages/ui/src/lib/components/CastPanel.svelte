<script lang="ts">
  // Who is in what is playing (R-DESC-6), over the film: an episode's guests first, then the
  // cast. Someone picked opens their card in the same panel (a short biography, what else they
  // are known for), with a way back: nothing here leaves the film. A kids profile only reads the
  // list, since a biography has no age rating.
  import { tick, untrack } from "svelte";
  import { api } from "#lib/api.ts";
  import { titleRef } from "#lib/cast.ts";
  import { formatDate, locale, t } from "#lib/i18n/index.svelte.ts";
  import { localized, request, type Titled } from "#lib/localize.svelte.ts";
  import { isKids } from "#lib/session.svelte.ts";
  import type { CastMember, Person, PersonCredit, TitleCast } from "#lib/types.ts";
  import Face from "./Face.svelte";
  import Icon from "./Icon.svelte";
  import PlayerPanel from "./PlayerPanel.svelte";

  let { cast, title, onclose }: { cast: TitleCast; title: Titled; onclose: () => void } = $props();

  const kids = $derived(isKids());
  const castHeading = $derived(
    cast.of === "season" ? t("player.castSeason") : title.type === "series" ? t("player.castSeries") : "",
  );
  const lists = $derived(
    [
      { heading: t("player.castGuests"), people: cast.guests },
      { heading: castHeading, people: cast.cast },
    ].filter((l) => l.people.length),
  );

  let body = $state<HTMLElement>();
  let backButton = $state<HTMLElement>();
  // Whose card is open, and their page: undefined while it loads, null when it can't be had now.
  let who = $state.raw<CastMember | null>(null);
  let person = $state.raw<Person | null | undefined>(undefined);
  let photoFailed = $state(false);
  let bioEl = $state<HTMLElement>();
  let bioOpen = $state(false);
  let bioCut = $state(false);
  /** Where the list was when a card opened. */
  let listTop = 0;

  // The first person takes the keyboard as the panel opens.
  $effect(() => {
    untrack(() => body?.querySelector<HTMLElement>("button.row")?.focus({ preventScroll: true }));
  });

  async function openCard(m: CastMember) {
    listTop = body?.scrollTop ?? 0;
    who = m;
    photoFailed = false;
    load(m);
    await tick();
    if (body) body.scrollTop = 0;
    backButton?.focus({ preventScroll: true });
  }

  let loadSeq = 0;
  function load(m: CastMember) {
    const seq = ++loadSeq;
    person = undefined;
    bioOpen = false;
    api
      .person(m.name, titleRef(title), locale(), m.id)
      .then((p) => {
        if (seq === loadSeq && who === m) person = p;
      })
      .catch(() => {
        if (seq === loadSeq && who === m) person = null;
      });
  }

  /** Back to the list, where it was: the back button, Esc and the phone's Back. */
  export function back(): boolean {
    if (!who) return false;
    const { id } = who;
    who = null;
    tick().then(() => {
      if (body) body.scrollTop = listTop;
      body?.querySelector<HTMLElement>(`[data-person="${id}"]`)?.focus({ preventScroll: true });
    });
    return true;
  }

  const ROW = 60;
  /** Where there is nothing to walk through (a card, a kids profile's list), Up/Down scroll by a row. */
  function keys(e: KeyboardEvent): boolean {
    if (!body || (!who && !kids) || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return false;
    body.scrollBy({ top: e.key === "ArrowDown" ? ROW : -ROW });
    return true;
  }

  // "Read more" only when the biography is cut short.
  $effect(() => {
    if (bioEl && person?.bio && !bioOpen) bioCut = bioEl.scrollHeight > bioEl.clientHeight + 2;
  });

  const DEPARTMENTS: Record<string, "person.acting" | "person.directing" | "person.writing"> = {
    Acting: "person.acting",
    Directing: "person.directing",
    Writing: "person.writing",
  };
  const department = $derived(person?.department ? DEPARTMENTS[person.department] : undefined);
  const day = (iso: string) => formatDate(iso, { day: "numeric", month: "long", year: "numeric" });

  // What else they are known for, best known first, in the app's language like any card.
  const known = $derived((person?.credits ?? []).filter((c) => c.id !== title.id).slice(0, 4));
  const asTitle = (c: PersonCredit): Titled => ({ type: c.kind, id: c.id, moviedbId: String(c.tmdbId) });
  $effect(() => request(...known.map(asTitle)));
</script>

{#snippet member(m: CastMember)}
  <Face name={m.name} photo={m.photo} />
  <span class="text">
    <span class="name">{m.name}</span>
    {#if m.character}<span class="as">{m.character}</span>{/if}
  </span>
{/snippet}

<PlayerPanel label={t("detail.cast")} from="top" {onclose} {back} {keys}>
  {#snippet header()}
    {#if who}
      <div class="person">
        <button class="step" bind:this={backButton} onclick={back} aria-label={t("player.castBack")} title={t("player.castBack")}>
          <Icon name="back" size={20} />
        </button>
        <h2>{who.name}</h2>
      </div>
    {:else}
      <h2>{t("detail.cast")}</h2>
    {/if}
  {/snippet}

  <div class="body" class:card={!!who} bind:this={body}>
    {#if who}
      <div class="top">
        <span class="photo">
          {#if who.photo && !photoFailed}
            <img src={who.photo} alt="" decoding="async" onerror={() => (photoFailed = true)} />
          {:else}
            <span aria-hidden="true">{who.name.trim().charAt(0).toUpperCase()}</span>
          {/if}
        </span>
        <div class="facts">
          {#if who.character}<p class="role">{who.character}</p>{/if}
          {#if department}<p>{t(department)}</p>{/if}
          {#if person?.birthday}
            <p>
              {person.placeOfBirth
                ? t("person.bornIn", { date: day(person.birthday), place: person.placeOfBirth })
                : t("person.born", { date: day(person.birthday) })}
            </p>
          {/if}
          {#if person?.deathday}<p>{t("person.died", { date: day(person.deathday) })}</p>{/if}
        </div>
      </div>
      {#if person === undefined}
        <div class="lines" role="status" aria-label={t("common.loading")}>
          <div class="skeleton"></div>
          <div class="skeleton"></div>
          <div class="skeleton short"></div>
        </div>
      {:else if person === null}
        <div class="failed">
          <p role="status">{t("person.notFound", { name: who.name })}</p>
          <button class="btn small" onclick={() => who && load(who)}>{t("common.retry")}</button>
        </div>
      {:else}
        {#if person.bio}
          <p class="bio" id="cast-bio" class:open={bioOpen} bind:this={bioEl}>{person.bio}</p>
          {#if bioCut || bioOpen}
            <button class="more" aria-expanded={bioOpen} aria-controls="cast-bio" onclick={() => (bioOpen = !bioOpen)}>
              {bioOpen ? t("person.less") : t("person.more")}
            </button>
          {/if}
        {/if}
        {#if known.length}
          <h3>{t("player.castKnownFor")}</h3>
          <ul class="known">
            {#each known as c (`${c.kind}:${c.id}`)}
              {@const local = localized(asTitle(c))}
              {@const poster = local?.poster ?? c.poster}
              <li>
                <span class="poster">
                  {#if poster}<img src={poster} alt="" loading="lazy" decoding="async" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />{/if}
                </span>
                <span class="known-name">{local?.name ?? c.name}</span>
                {#if c.year}<span class="year">{c.year}</span>{/if}
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    {:else}
      {#each lists as l, i (i)}
        {#if l.heading}<h3 id="cast-list-{i}">{l.heading}</h3>{/if}
        <ul aria-labelledby={l.heading ? `cast-list-${i}` : undefined} aria-label={l.heading ? undefined : t("detail.cast")}>
          {#each l.people as m (m.id)}
            <li>
              {#if kids}
                <div class="row">{@render member(m)}</div>
              {:else}
                <button class="row" data-person={m.id} aria-label={[m.name, m.character].filter(Boolean).join(", ")} onclick={() => openCard(m)}>
                  {@render member(m)}
                  <span class="go"><Icon name="right" size={16} /></span>
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/each}
    {/if}
    <p class="from">{t("player.castSource")}</p>
  </div>
</PlayerPanel>

<style>
  h2 {
    min-width: 0;
    margin: 0;
    font-size: 18px;
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .person {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .step {
    flex: 0 0 auto;
    width: 44px;
    height: 44px;
    margin-left: -14px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    transition: background var(--t-fast);
  }
  .step:hover {
    background: rgba(255, 255, 255, 0.12);
  }
  .body {
    min-height: 0;
    padding: 0 8px 12px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: rgba(255, 255, 255, 0.22) transparent;
  }
  .body.card {
    padding: 4px 20px 16px;
  }

  /* --- the list --- */
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  h3 {
    margin: 0;
    font-family: var(--font-ui);
    font-size: 12.5px;
    font-weight: 650;
    letter-spacing: 0;
    color: var(--slate-2);
  }
  .body:not(.card) h3 {
    padding: 6px 12px 4px;
  }
  .body:not(.card) ul + h3 {
    padding-top: 16px;
  }
  .row {
    width: 100%;
    min-height: 60px;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 6px 12px;
    border-radius: var(--radius-m);
    text-align: left;
    transition: background var(--t-fast);
  }
  button.row:hover {
    background: rgba(255, 255, 255, 0.08);
  }
  .row:focus-visible {
    outline-offset: -2px;
  }
  .text {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .name,
  .as {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-size: 14.5px;
    font-weight: 650;
  }
  .as {
    font-size: 13px;
    color: var(--slate-2);
  }
  .go {
    flex: 0 0 auto;
    display: grid;
    color: var(--slate);
  }
  .from {
    margin: 0;
    padding: 12px 12px 0;
    font-size: 12px;
    color: var(--slate);
  }

  /* --- someone's card --- */
  .card .from {
    padding: 16px 0 0;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .photo {
    flex: 0 0 auto;
    width: 84px;
    aspect-ratio: 2 / 3;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: var(--radius-m);
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
    color: var(--slate-2);
    font-family: var(--font-display);
    font-size: 34px;
    font-weight: 600;
  }
  .photo img,
  .poster img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .facts {
    min-width: 0;
    display: grid;
    gap: 4px;
  }
  .facts p {
    margin: 0;
    font-size: 13px;
    line-height: 1.4;
    color: var(--slate-2);
  }
  .facts .role {
    font-size: 15px;
    font-weight: 650;
    color: var(--snow);
  }
  .bio {
    margin: 14px 0 0;
    font-size: 13.5px;
    line-height: 1.55;
    color: #d9dce2;
    white-space: pre-line;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    overflow: hidden;
  }
  .bio.open {
    display: block;
  }
  .more {
    min-height: 32px;
    padding: 4px 0;
    font-size: 13px;
    font-weight: 650;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .card h3 {
    margin-top: 16px;
  }
  .known {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
    margin-top: 8px;
  }
  .known li {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .poster {
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: var(--radius-s);
    background: var(--ink-3);
  }
  .known-name {
    margin-top: 6px;
    font-size: 12px;
    font-weight: 600;
    line-height: 1.3;
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .year {
    font-size: 12px;
    color: var(--slate);
    font-variant-numeric: tabular-nums;
  }
  .lines {
    display: grid;
    gap: 8px;
    margin-top: 16px;
  }
  .lines div {
    height: 14px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.07);
  }
  .lines .short {
    width: 60%;
  }
  .failed {
    display: grid;
    justify-items: start;
    gap: 10px;
    margin-top: 16px;
  }
  .failed p {
    margin: 0;
    font-size: 13.5px;
    color: var(--slate-2);
  }
  :global(html.mobile) .more {
    min-height: 44px;
  }
</style>
