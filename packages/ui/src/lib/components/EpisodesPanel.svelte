<script lang="ts">
  // The series' episodes, season by season, over the player: go back one, or skip ahead a few,
  // without leaving the video. Picking one is the player's business (`onpick`).
  import { tick } from "svelte";
  import { api } from "#lib/api.ts";
  import { menuKey } from "#lib/a11y.ts";
  import { seasonEpisodes, seasonList, seasonOf, upcoming } from "#lib/episodes.ts";
  import { formatDate, t } from "#lib/i18n/index.svelte.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import type { Video } from "#lib/types.ts";
  import Icon from "./Icon.svelte";

  let {
    type,
    metaId,
    current,
    onpick,
    onclose,
  }: {
    type: string;
    metaId: string;
    /** The video playing now. */
    current: string;
    onpick: (v: Video) => void;
    onclose: () => void;
  } = $props();

  // Raw: the add-on's list (hundreds of episodes for a long show) is only ever replaced whole.
  let videos = $state.raw<Video[] | null>(null);
  let failed = $state(false);
  let seen = $state<Set<string>>(new Set());
  let season = $state<number | null>(null);
  // Bumped by "Try again".
  let tries = $state(0);
  let panel = $state<HTMLElement>();
  let list = $state<HTMLElement>();

  const seasons = $derived(videos ? seasonList(videos) : []);
  const episodes = $derived(videos && season !== null ? seasonEpisodes(videos, season) : []);
  // Some add-ons (anime) number no seasons: their one list is the episodes, not "extras".
  const seasonless = $derived(seasons.length === 1 && seasons[0] === 0);

  $effect(() => {
    void tries;
    let stale = false;
    failed = false;
    // The title page asked for these moments ago: both usually come from the cache.
    api
      .meta(type, metaId)
      .then((m) => {
        if (stale) return;
        videos = m.videos ?? [];
        season = seasonOf(videos, current);
      })
      .catch(() => {
        if (!stale) failed = true;
      });
    api
      .watchedFor(metaId)
      .then((ids) => {
        if (!stale) seen = new Set(ids);
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });

  function seasonLabel(s: number) {
    if (s > 0) return t("detail.season", { n: s });
    return seasonless ? t("detail.episodes") : t("detail.extras");
  }
  const epTitle = (v: Video) => v.title || t("detail.episode", { n: v.episode ?? "" });
  const epLabel = (v: Video) =>
    [
      `${t("detail.episode", { n: v.episode ?? "" })}: ${epTitle(v)}`,
      v.id === current ? t("player.watching") : "",
      seen.has(v.id) ? t("action.seen") : "",
    ]
      .filter(Boolean)
      .join(", ");
  /** Another season: its list starts at the top (the one playing scrolls to its episode). */
  async function pickSeason(s: number) {
    season = s;
    await tick();
    if (list && !episodes.some((v) => v.id === current)) list.scrollTop = 0;
  }

  const releaseDay = (v: Video) =>
    v.released ? formatDate(v.released, { day: "numeric", month: "short", year: "numeric" }) : "";

  /** The panel takes the keyboard as it opens; the episode playing takes it once listed. */
  function opened(node: HTMLElement) {
    queueMicrotask(() => {
      if (!node.contains(document.activeElement)) node.focus({ preventScroll: true });
    });
    node.addEventListener("keydown", onKey);
    return { destroy: () => node.removeEventListener("keydown", onKey) };
  }

  /**
   * On the episode playing: shown in the middle of the list, and focused unless the person
   * already moved somewhere in the panel (a season tab they just picked keeps the focus).
   */
  function playing(node: HTMLElement, on: boolean) {
    if (!on) return;
    queueMicrotask(() => {
      node.scrollIntoView({ block: "center" });
      if (document.activeElement === panel) node.focus({ preventScroll: true });
    });
  }

  /**
   * The season tabs keep to a row or two (a phone held sideways has little height for them, and
   * a long-running show has dozens): the one picked is scrolled into their view.
   */
  function showPicked(row: HTMLElement) {
    queueMicrotask(() => {
      const tab = row.querySelector<HTMLElement>('[aria-pressed="true"]');
      if (!tab) return;
      row.scrollLeft = tab.offsetLeft - (row.clientWidth - tab.offsetWidth) / 2;
      row.scrollTop = tab.offsetTop - (row.clientHeight - tab.offsetHeight) / 2;
    });
  }

  function onKey(e: KeyboardEvent) {
    if (!panel) return;
    // Up/Down, Home/End walk through the panel and Esc closes it, instead of the volume and
    // seeking keys of the video behind.
    if (menuKey(e, panel, onclose)) {
      e.stopPropagation();
      return;
    }
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    e.stopPropagation();
    // On the season tabs, Left/Right go to the season before or after.
    const tab = (e.target as HTMLElement | null)?.closest?.<HTMLElement>("[data-season]");
    if (!tab) return;
    const at = seasons.indexOf(Number(tab.dataset.season));
    const next = seasons[at + (e.key === "ArrowLeft" ? -1 : 1)];
    if (next === undefined) return;
    pickSeason(next);
    panel.querySelector<HTMLElement>(`[data-season="${next}"]`)?.focus();
  }
</script>

<!-- `menu`: the player leaves the wheel and double clicks over it to the list. -->
<div class="menu panel" class:mobile={layout.mobile} role="dialog" aria-label={t("detail.episodes")} tabindex="-1" bind:this={panel} use:opened>
  <header>
    <h2>{t("detail.episodes")}</h2>
    <button class="close" onclick={onclose} aria-label={t("win.close")} title={t("win.close")}><Icon name="close" size={18} /></button>
  </header>

  {#if videos === null}
    <div class="state" role="status">
      {#if failed}
        <p>{t("player.episodesFailed")}</p>
        <button class="btn small" onclick={() => tries++}>{t("common.retry")}</button>
      {:else}
        <span class="spinner" aria-label={t("common.loading")}></span>
      {/if}
    </div>
  {:else}
    {#if seasons.length > 1}
      <div class="seasons" role="group" aria-label={t("detail.seasons")} use:showPicked>
        {#each seasons as s (s)}
          <button data-season={s} class:active={s === season} aria-pressed={s === season} onclick={() => pickSeason(s)}>{seasonLabel(s)}</button>
        {/each}
      </div>
    {/if}
    <ol class="list" bind:this={list}>
      {#each episodes as v, i (`${v.id}:${i}`)}
        {@const now = v.id === current}
        {@const soon = !now && upcoming(v)}
        <li>
          <button
            class="ep"
            class:now
            class:seen={seen.has(v.id)}
            aria-current={now ? "true" : undefined}
            aria-label={epLabel(v)}
            disabled={soon}
            onclick={() => (now ? onclose() : onpick(v))}
            use:playing={now}
          >
            <span class="thumb">
              {#if v.thumbnail}<img src={v.thumbnail} alt="" loading="lazy" decoding="async" />{/if}
              {#if now}<span class="playing"><Icon name="play" size={16} fill /></span>{/if}
            </span>
            <span class="text">
              <span class="head">
                <span class="n">{v.episode ?? "•"}</span>
                <span class="name">{epTitle(v)}</span>
                {#if seen.has(v.id)}<span class="check" title={t("action.seen")}><Icon name="check" size={14} /></span>{/if}
              </span>
              {#if now}
                <span class="badge">{t("player.watching")}</span>
              {:else if soon}
                <span class="when">{t("player.comingOn", { date: releaseDay(v) })}</span>
              {/if}
              {#if v.overview}<span class="over">{v.overview}</span>{/if}
            </span>
          </button>
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .panel {
    position: absolute;
    right: 0;
    bottom: 52px;
    z-index: 4;
    width: min(440px, calc(100vw - 56px));
    max-height: min(580px, calc(100vh - var(--topbar-h) - 200px));
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-l);
    background: rgba(20, 24, 36, 0.94);
    backdrop-filter: blur(18px);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.55);
    overflow: hidden;
    pointer-events: auto;
    text-align: left;
  }
  .panel:focus {
    outline: none;
  }
  /* Phone: a sheet along the right edge, the whole height of the screen. */
  .panel.mobile {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: min(400px, 100vw);
    max-height: none;
    border-radius: var(--radius-l) 0 0 var(--radius-l);
    padding: var(--safe-top) var(--safe-right) var(--safe-bottom) 0;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 12px 8px 20px;
  }
  h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
  }
  .close {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: var(--slate-2);
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .close:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--snow);
  }
  .state {
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 28px 20px 32px;
    color: var(--slate-2);
    text-align: center;
  }
  .state p {
    margin: 0;
  }
  .spinner {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 3px solid rgba(255, 255, 255, 0.2);
    border-top-color: var(--snow);
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  /* Tabs wrap, two rows at most in sight (a show with dozens of seasons scrolls them). */
  .seasons {
    /* The tabs' offsets count from here (see `showPicked`). */
    position: relative;
    flex: 0 0 auto;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    max-height: 84px;
    overflow-y: auto;
    margin: 0 0 10px;
    padding: 4px 20px 0;
    scrollbar-width: thin;
    scrollbar-color: rgba(255, 255, 255, 0.22) transparent;
  }
  /* Phone held sideways: one row to swipe, so the episodes keep the height. */
  .panel.mobile .seasons {
    flex-wrap: nowrap;
    max-height: none;
    overflow: auto hidden;
    scrollbar-width: none;
  }
  .panel.mobile .seasons button {
    flex: 0 0 auto;
  }
  .seasons button {
    padding: 6px 12px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--slate-2);
    font-size: 13px;
    font-weight: 650;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .seasons button:hover {
    background: rgba(255, 255, 255, 0.14);
    color: var(--snow);
  }
  .seasons button.active {
    background: var(--snow);
    color: var(--ink);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0 8px 10px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: rgba(255, 255, 255, 0.22) transparent;
  }
  .ep {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 8px;
    border-radius: var(--radius-m);
    text-align: left;
    transition: background var(--t-fast);
  }
  .ep:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.08);
  }
  .ep.now {
    background: rgba(255, 255, 255, 0.12);
  }
  .ep:disabled {
    cursor: default;
    opacity: 0.55;
  }
  .thumb {
    position: relative;
    flex: 0 0 auto;
    width: 112px;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-s);
    overflow: hidden;
    background: var(--ink-3);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .ep.seen:not(.now) .thumb img {
    opacity: 0.6;
  }
  .playing {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgba(13, 16, 25, 0.45);
  }
  .text {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .n {
    flex: 0 0 auto;
    color: var(--slate-2);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .name {
    min-width: 0;
    flex: 1;
    font-weight: 650;
    font-size: 14px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .check {
    flex: 0 0 auto;
    align-self: center;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--snow);
    color: var(--ink);
  }
  .badge {
    align-self: flex-start;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--snow);
    color: var(--ink);
    font-size: 11px;
    font-weight: 700;
  }
  .when {
    color: var(--slate-2);
    font-size: 12px;
  }
  .over {
    color: var(--slate-2);
    font-size: 12px;
    line-height: 1.4;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
</style>
