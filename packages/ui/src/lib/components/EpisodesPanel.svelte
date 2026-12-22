<script lang="ts">
  // The series' episodes, season by season, over the player: go back one, or skip ahead a few,
  // without leaving the video. Picking one is the player's business (`onpick`).
  import { tick } from "svelte";
  import { api } from "#lib/api.ts";
  import { seasonEpisodes, seasonOf, seasonSummaries, upcoming } from "#lib/episodes.ts";
  import { formatDate, t } from "#lib/i18n/index.svelte.ts";
  import type { Video } from "#lib/types.ts";
  import Icon from "./Icon.svelte";
  import PlayerPanel from "./PlayerPanel.svelte";
  import SeasonPicker from "./SeasonPicker.svelte";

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
  let list = $state<HTMLElement>();
  let picker = $state<{ close: () => void }>();
  // The seasons are listed, over the episodes.
  let picking = $state(false);

  const seasons = $derived(videos ? seasonSummaries(videos, seen) : []);
  const episodes = $derived(videos && season !== null ? seasonEpisodes(videos, season) : []);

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

  /**
   * On the episode playing: shown in the middle of the list, and focused unless the person
   * already moved somewhere in the panel (the season's button keeps the focus after a pick).
   */
  function playing(node: HTMLElement, on: boolean) {
    if (!on) return;
    queueMicrotask(() => {
      node.scrollIntoView({ block: "center" });
      if (document.activeElement?.contains(node)) node.focus({ preventScroll: true });
    });
  }

  /** Esc and the phone's Back close the list of seasons before the panel. */
  export function back(): boolean {
    if (!picking) return false;
    picker?.close();
    return true;
  }

  /** On the season's button, Left/Right go to the season before or after. */
  function keys(e: KeyboardEvent): boolean {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return false;
    if (!(e.target as HTMLElement | null)?.closest?.("[data-season-button]")) return false;
    const at = seasons.findIndex((x) => x.season === season);
    const next = seasons[at + (e.key === "ArrowLeft" ? -1 : 1)];
    if (next) pickSeason(next.season);
    return true;
  }
</script>

<!-- `roomy`: a season of two or three episodes still leaves room to list the seasons. -->
<PlayerPanel label={t("detail.episodes")} roomy={seasons.length > 1} {onclose} {back} {keys}>
  {#snippet header()}
    {#if videos?.length}
      <SeasonPicker {seasons} {season} onpick={pickSeason} cover bind:open={picking} bind:this={picker} />
    {:else}
      <h2>{t("detail.episodes")}</h2>
    {/if}
  {/snippet}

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
    <ol class="list" bind:this={list} inert={picking}>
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
              {#if v.thumbnail}<img src={v.thumbnail} alt="" loading="lazy" decoding="async" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />{/if}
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
</PlayerPanel>

<style>
  h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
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
