<script lang="ts" module>
  import { lastView } from "#lib/lastView.ts";
  import type { Person } from "#lib/types.ts";

  const openView = lastView<{ asked: string; person: Person | null | undefined; open: boolean }>();
</script>

<script lang="ts">
  // A person's page (R-DESC-3): photo, name, a short biography and the movies and series they
  // are known for, each opening its title page. Reached from a name on a title page.
  import { untrack } from "svelte";
  import { beforeNavigate } from "$app/navigation";
  import { page } from "$app/state";
  import { formatDate, locale, t } from "#lib/i18n/index.svelte.ts";
  import { api } from "#lib/api.ts";
  import Icon from "#lib/components/Icon.svelte";
  import PosterCard from "#lib/components/PosterCard.svelte";

  const name = $derived(page.url.searchParams.get("name") ?? "");
  const title = $derived({
    kind: page.url.searchParams.get("type") ?? "",
    id: page.url.searchParams.get("id") ?? "",
    tmdbId: page.url.searchParams.get("tmdb"),
  });
  /** TMDB's id for them, when the title's cast gave it: no search by name. */
  const personId = $derived(Number(page.url.searchParams.get("person")) || null);

  // Gone back to from one of their titles: as it was left, so the scroll finds its place.
  const asked = $derived(page.url.search + locale());
  const { back, keep } = openView();
  let left = back?.person && back.asked === untrack(() => asked) ? back : null;
  beforeNavigate(() => keep({ asked, person, open }));

  /** undefined: loading; null: nothing to show now. */
  let person = $state<Person | null | undefined>(left?.person);
  let photoFailed = $state(false);
  let longBio = $state(false);
  let open = $state(left?.open ?? false);
  let bioEl = $state<HTMLElement | null>(null);

  let loadSeq = 0;
  function load() {
    const seq = ++loadSeq;
    person = undefined;
    photoFailed = false;
    open = false;
    api
      .person(name, title, locale(), personId)
      .then((p) => {
        if (seq === loadSeq) person = p;
      })
      .catch(() => {
        if (seq === loadSeq) person = null;
      });
  }
  $effect(() => {
    void asked;
    if (left) left = null;
    else load();
    return () => {
      loadSeq++;
    };
  });

  // "More" only when the biography is cut short.
  $effect(() => {
    if (!bioEl || !person?.bio) return;
    longBio = bioEl.scrollHeight > bioEl.clientHeight + 2;
  });

  const DEPARTMENTS: Record<string, "person.acting" | "person.directing" | "person.writing"> = {
    Acting: "person.acting",
    Directing: "person.directing",
    Writing: "person.writing",
  };
  const department = $derived(person?.department ? DEPARTMENTS[person.department] : undefined);
  const day = (iso: string) => formatDate(iso, { day: "numeric", month: "long", year: "numeric" });
  const initial = $derived((person?.name || name).trim().charAt(0).toUpperCase());
</script>

<svelte:head><title>{name ? `${name} | Tutio` : "Tutio"}</title></svelte:head>

<div class="page">
  <button class="icon-btn back" onclick={() => history.back()} aria-label={t("common.back")}><Icon name="back" size={22} /></button>

  {#if person === undefined}
    <div class="head" role="status" aria-label={t("common.loading")}>
      <div class="photo skeleton"></div>
      <div class="lines"><div class="skeleton l1"></div><div class="skeleton"></div><div class="skeleton l3"></div></div>
    </div>
  {:else if person === null}
    <div class="empty">
      <h1>{name}</h1>
      <p class="muted" role="status">{t("person.notFound", { name })}</p>
      <button class="btn" onclick={load}>{t("common.retry")}</button>
    </div>
  {:else}
    <article>
      <header class="head">
        <div class="photo">
          {#if person.photo && !photoFailed}
            <img src={person.photo} alt="" decoding="async" onerror={() => (photoFailed = true)} />
          {:else}
            <span class="initial" aria-hidden="true">{initial}</span>
          {/if}
        </div>
        <div class="who">
          <h1>{person.name || name}</h1>
          {#if department}<p class="dept">{t(department)}</p>{/if}
          {#if person.birthday}
            <p class="muted">
              {person.placeOfBirth
                ? t("person.bornIn", { date: day(person.birthday), place: person.placeOfBirth })
                : t("person.born", { date: day(person.birthday) })}
            </p>
          {/if}
          {#if person.deathday}<p class="muted">{t("person.died", { date: day(person.deathday) })}</p>{/if}
        </div>
      </header>

      {#if person.bio}
        <div class="bio">
          <p id="person-bio" bind:this={bioEl} class:open>{person.bio}</p>
          {#if longBio || open}
            <button class="more" aria-expanded={open} aria-controls="person-bio" onclick={() => (open = !open)}>
              {open ? t("person.less") : t("person.more")}
            </button>
          {/if}
        </div>
      {/if}

      <section aria-labelledby="person-titles">
        <h2 id="person-titles">{t("person.filmography")}</h2>
        {#if person.credits.length}
          <div class="poster-grid">
            {#each person.credits as c (`${c.kind}:${c.id}`)}
              <PosterCard
                meta={{ id: c.id, type: c.kind, name: c.name, poster: c.poster, releaseInfo: c.year, genres: [], moviedbId: String(c.tmdbId) }}
              />
            {/each}
          </div>
        {:else}
          <p class="muted">{t("person.noTitles")}</p>
        {/if}
      </section>
    </article>
  {/if}
</div>

<style>
  .back {
    margin: 0 0 12px -8px;
  }
  .head {
    display: flex;
    align-items: flex-end;
    gap: 24px;
    margin-bottom: 24px;
  }
  .photo {
    flex: 0 0 auto;
    width: 160px;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: linear-gradient(160deg, var(--ink-4), var(--ink-2));
    display: grid;
    place-items: center;
  }
  .photo img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .initial {
    font-family: var(--font-display);
    font-size: 56px;
    font-weight: 600;
    color: var(--slate-2);
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  h1 {
    font-size: 34px;
    line-height: 1.1;
  }
  .who p {
    margin: 0;
  }
  .dept {
    color: var(--slate-2);
    font-weight: 650;
  }
  .lines {
    display: grid;
    gap: 10px;
    flex: 1;
    max-width: 360px;
  }
  .lines div {
    height: 18px;
    border-radius: 6px;
  }
  .lines .l1 {
    height: 34px;
    width: 80%;
  }
  .lines .l3 {
    width: 60%;
  }
  .bio {
    max-width: 72ch;
    margin-bottom: 36px;
  }
  .bio p {
    margin: 0;
    color: var(--slate-2);
    line-height: 1.6;
    white-space: pre-line;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    overflow: hidden;
  }
  .bio p.open {
    display: block;
  }
  .more {
    margin-top: 8px;
    padding: 4px 0;
    font-weight: 650;
    color: var(--snow);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  h2 {
    font-size: 22px;
    margin-bottom: 16px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
  }
  .empty p {
    margin: 0 0 8px;
    max-width: 52ch;
  }
  :global(html.mobile) .head {
    gap: 16px;
  }
  :global(html.mobile) .photo {
    width: 104px;
  }
  :global(html.mobile) h1 {
    font-size: 26px;
  }
</style>
