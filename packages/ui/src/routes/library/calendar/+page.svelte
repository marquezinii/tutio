<script lang="ts">
  import { listen } from "#lib/api.ts";
  import { formatDate, t } from "#lib/i18n/index.svelte.ts";
  import { groupByDay, nearDay, type DayGroup } from "#lib/calendar.ts";
  import { localized, onVisible, request } from "#lib/localize.svelte.ts";
  import { refreshNewEpisodes } from "#lib/newEpisodes.svelte.ts";
  import { today as currentDay } from "#lib/today.svelte.ts";
  import { untrack } from "svelte";
  import Icon from "#lib/components/Icon.svelte";
  import type { Calendar, CalendarEpisode } from "#lib/types.ts";

  let calendar = $state.raw<Calendar | null>(null);
  let failed = $state(false);
  let turn = 0;
  // None of the followed series could be loaded: as good as no answer.
  const nothing = $derived(failed || (!!calendar && calendar.followed > 0 && calendar.missing >= calendar.followed));

  /** `quiet`: what is on screen stays until the answer comes, and stays when none does. */
  function load(retry = false, quiet = false) {
    const mine = ++turn;
    failed = false;
    if (!quiet) calendar = null;
    // Home may still be asking for the same: this shares its answer.
    refreshNewEpisodes(retry)
      .then((c) => {
        if (mine === turn) calendar = c;
      })
      .catch(() => {
        if (mine === turn && calendar === null) failed = true;
      });
  }
  // Days as this device counts them, so "Today" is the person's today, also the day after the page
  // was opened.
  const today = $derived(currentDay());
  $effect(() => {
    void today;
    untrack(() => load(false, calendar !== null));
    const off = listen("sync-changed", () => load(false, true));
    return () => void off.then((stop) => stop());
  });

  const days = $derived(groupByDay(calendar?.episodes ?? [], today));

  function dayName(key: string): string {
    const near = nearDay(key, today);
    if (near) return t(`calendar.${near}`);
    return formatDate(key, { weekday: "long", day: "numeric", month: "long" });
  }
  const code = (e: CalendarEpisode) =>
    (e.season ?? 0) > 0 ? t("episode.short", { s: e.season ?? 0, e: e.episode ?? 0 }) : t("detail.episode", { n: e.episode ?? "" });
  const href = (e: CalendarEpisode) =>
    `/detail/${encodeURIComponent(e.metaType)}/${encodeURIComponent(e.metaId)}?video=${encodeURIComponent(e.videoId)}`;
  const seriesName = (e: CalendarEpisode) => localized({ type: e.metaType, id: e.metaId })?.name ?? e.name;
</script>

<svelte:head><title>{t("calendar.title")} | Tutio</title></svelte:head>

{#snippet section(id: string, title: string, groups: DayGroup[])}
  {#if groups.length}
    <section aria-labelledby={id}>
      <h2 {id}>{title}</h2>
      {#each groups as g (g.key)}
        <div class="day">
        <h3 class:today={g.key === today}><time datetime={g.key}>{dayName(g.key)}</time></h3>
        <ul>
          <!-- One series followed under two ids (two metadata add-ons) repeats its video ids. -->
          {#each g.episodes as e, i (`${e.metaId} ${e.videoId} ${i}`)}
            <li use:onVisible={() => request({ type: e.metaType, id: e.metaId })}>
              <a class="ep" class:seen={e.seen} href={href(e)}>
                <span class="poster">{#if e.poster}<img src={e.poster} alt="" loading="lazy" decoding="async" />{/if}</span>
                <span class="text">
                  <span class="series">{seriesName(e)}</span>
                  <span class="what"><b>{code(e)}</b>{#if e.title}<span class="title">{e.title}</span>{/if}</span>
                </span>
                {#if e.seen}
                  <span class="seen-mark" title={t("action.seen")}><Icon name="check" size={16} /><span class="sr">{t("action.seen")}</span></span>
                {/if}
              </a>
            </li>
          {/each}
        </ul>
        </div>
      {/each}
    </section>
  {/if}
{/snippet}

<div class="page">
  <div class="head">
    <a class="icon-btn" href="/library" aria-label={t("nav.library")} title={t("nav.library")}><Icon name="back" size={22} /></a>
    <h1 class="page-title">{t("calendar.title")}</h1>
  </div>
  <p class="muted lead">{t("calendar.lead")}</p>

  {#if nothing}
    <div class="empty">
      <p role="status">{t("calendar.failed")}</p>
      <button class="btn" onclick={() => load(true)}>{t("common.retry")}</button>
    </div>
  {:else if !calendar}
    <div class="loading" aria-label={t("common.loading")} role="status">
      {#each [0, 1, 2, 3] as i (i)}<div class="skeleton row-ph"></div>{/each}
    </div>
  {:else if calendar.followed === 0}
    <div class="empty">
      <h2>{t("calendar.emptyTitle")}</h2>
      <p class="muted">{t("calendar.emptyText")}</p>
      <a class="btn primary" href="/discover">{t("library.explore")}</a>
    </div>
  {:else if !calendar.episodes.length && !calendar.missing}
    <div class="empty">
      <h2>{t("calendar.nothingTitle")}</h2>
      <p class="muted">{t("calendar.nothingText")}</p>
    </div>
  {:else}
    {#if calendar.missing}
      <div class="partial">
        <p class="muted" role="status">{t("calendar.partial")}</p>
        <button class="btn small" onclick={() => load(true)}>{t("common.retry")}</button>
      </div>
    {/if}
    {@render section("cal-upcoming", t("calendar.upcoming"), days.upcoming)}
    {@render section("cal-recent", t("calendar.recent"), days.recent)}
  {/if}
</div>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: -8px;
  }
  .head .page-title {
    margin: 0;
  }
  .lead {
    margin: 8px 0 28px;
    max-width: 60ch;
  }
  .partial {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 16px;
    margin-bottom: 28px;
  }
  .partial p {
    margin: 0;
    max-width: 60ch;
  }
  section + section {
    margin-top: 40px;
  }
  h2 {
    font-size: 22px;
    margin-bottom: 6px;
  }
  h3 {
    font-size: 14px;
    font-weight: 650;
    color: var(--slate-2);
  }
  h3 time {
    display: inline-block;
  }
  h3 time::first-letter {
    text-transform: uppercase;
  }
  .day {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: 0 24px;
    padding: 16px 0;
    border-top: 1px solid var(--line);
  }
  .day h3 {
    margin: 8px 0 0;
  }
  @media (max-width: 860px) {
    .day {
      grid-template-columns: minmax(0, 1fr);
      gap: 10px;
    }
    .day h3 {
      margin: 0;
    }
  }
  h3.today {
    color: var(--snow);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
    gap: 10px;
  }
  .ep {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px;
    border-radius: var(--radius-m);
    background: var(--ink-2);
    transition: background var(--t-fast);
  }
  .ep:hover,
  .ep:focus-visible {
    background: var(--ink-3);
  }
  .poster {
    flex: 0 0 auto;
    width: 48px;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-s);
    overflow: hidden;
    background: var(--ink-4);
  }
  .poster img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }
  .series {
    font-weight: 650;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .what {
    display: flex;
    gap: 8px;
    font-size: 13.5px;
    color: var(--slate-2);
    min-width: 0;
  }
  .what b {
    flex: 0 0 auto;
    font-weight: 650;
  }
  .title {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ep.seen .text {
    opacity: 0.6;
  }
  .seen-mark {
    flex: 0 0 auto;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: rgba(245, 245, 245, 0.12);
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .loading {
    display: grid;
    gap: 10px;
    max-width: 640px;
  }
  .row-ph {
    height: 88px;
    border-radius: var(--radius-m);
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 24px 0;
  }
  .empty h2 {
    font-size: 24px;
  }
  .empty p {
    margin: 0 0 8px;
    max-width: 52ch;
  }
  :global(html.mobile) ul {
    grid-template-columns: 1fr;
  }
</style>
