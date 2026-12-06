<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { api } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import { playback } from "$lib/playback.svelte";
  import type { LibraryItem, Meta, Stream, Video } from "$lib/types";

  const type = $derived(page.params.type ?? "");
  const id = $derived(page.params.id ?? "");

  let meta = $state<Meta | null>(null);
  let error = $state<string | null>(null);
  let season = $state<number | null>(null);
  let selected = $state<Video | null>(null);
  let groups = $state<{ addon: string; streams: Stream[]; error?: string }[]>([]);
  let loadingStreams = $state(false);
  let inLibrary = $state(false);
  let playError = $state<string | null>(null);

  const seasons = $derived(
    meta ? [...new Set(meta.videos.map((v) => v.season ?? 0))].sort((a, b) => (a || 999) - (b || 999)) : [],
  );
  const episodes = $derived(meta ? meta.videos.filter((v) => (v.season ?? 0) === season) : []);
  const isSeries = $derived(!!meta && meta.videos.length > 0 && type !== "movie");

  $effect(() => {
    const [t, i] = [type, id];
    meta = null;
    error = null;
    groups = [];
    selected = null;
    api
      .meta(t, i)
      .then((m) => {
        meta = m;
        season = seasons.find((s) => s > 0) ?? seasons[0] ?? null;
        if (!isSeries) loadStreams(i);
      })
      .catch((e) => (error = String(e)));
    api.library().then((l: LibraryItem[]) => (inLibrary = l.some((x) => x.metaId === i)));
  });

  function loadStreams(videoId: string) {
    groups = [];
    loadingStreams = true;
    api
      .streams(type, videoId, (r) => {
        const entry =
          r.status === "ok"
            ? { addon: r.addonName, streams: r.data }
            : { addon: r.addonName, streams: [], error: r.message };
        groups = [...groups, entry];
      })
      .finally(() => (loadingStreams = false));
  }

  function pickEpisode(v: Video) {
    selected = v;
    loadStreams(v.id);
  }

  async function play(stream: Stream) {
    if (!meta) return;
    playError = null;
    const videoId = selected?.id ?? meta.id;
    playback.request = { stream, meta, video: selected ?? undefined, videoId };
    goto("/player");
  }

  async function toggleLibrary() {
    if (!meta) return;
    if (inLibrary) await api.removeFromLibrary(meta.id);
    else await api.addToLibrary(meta);
    inLibrary = !inLibrary;
  }

  const streamLabel = (s: Stream) => s.name ?? (s.infoHash ? "Torrent" : "Link");
  const streamInfo = (s: Stream) => s.description ?? s.title ?? s.behaviorHints.filename ?? "";
</script>

{#if error}
  <div class="state"><p class="muted">Não foi possível carregar: {error}</p></div>
{:else if !meta}
  <div class="state"><div class="hero-ph skeleton"></div></div>
{:else}
  <article class="detail">
    {#if meta.background}
      <div class="backdrop" style:background-image={`url("${meta.background}")`}></div>
    {/if}
    <div class="content">
      <button class="back" onclick={() => history.back()} aria-label="Voltar"><Icon name="back" /></button>

      <header>
        {#if meta.logo}
          <img class="logo" src={meta.logo} alt={meta.name} onerror={(e) => ((e.currentTarget as HTMLElement).style.display = "none")} />
        {:else}
          <h1>{meta.name}</h1>
        {/if}
        <div class="facts">
          {#if meta.imdbRating}<span><Icon name="star" size={14} fill /> {meta.imdbRating}</span>{/if}
          {#if meta.releaseInfo}<span>{meta.releaseInfo}</span>{/if}
          {#if meta.runtime}<span>{meta.runtime}</span>{/if}
          {#each meta.genres.slice(0, 3) as g (g)}<span class="chip">{g}</span>{/each}
        </div>
        {#if meta.description}<p class="desc">{meta.description}</p>{/if}
        <div class="actions">
          <button class="btn" onclick={toggleLibrary}>
            <Icon name={inLibrary ? "check" : "plus"} size={18} />
            {inLibrary ? "Na biblioteca" : "Biblioteca"}
          </button>
        </div>
      </header>

      <div class="columns" class:series={isSeries}>
        {#if isSeries}
          <section class="episodes">
            <div class="seasons scroll-x">
              {#each seasons as s (s)}
                <button class:active={s === season} onclick={() => (season = s)}>
                  {s === 0 ? "Extras" : `Temporada ${s}`}
                </button>
              {/each}
            </div>
            <ol>
              {#each episodes as v (v.id)}
                <li>
                  <button class:active={selected?.id === v.id} onclick={() => pickEpisode(v)}>
                    <span class="ep">{v.episode ?? "•"}</span>
                    <span class="ep-title">{v.title ?? `Episódio ${v.episode}`}</span>
                    {#if v.released}<span class="muted ep-date">{new Date(v.released).toLocaleDateString("pt-BR")}</span>{/if}
                  </button>
                </li>
              {/each}
            </ol>
          </section>
        {/if}

        <section class="streams">
          {#if isSeries && !selected}
            <p class="muted">Escolha um episódio.</p>
          {:else}
            {#if playError}<p class="err">{playError}</p>{/if}
            {#each groups as g (g.addon)}
              <h3>{g.addon}</h3>
              {#if g.error}
                <p class="muted small">Falhou: {g.error}</p>
              {/if}
              {#each g.streams as s, i (i)}
                <button class="stream" onclick={() => play(s)}>
                  <Icon name={s.infoHash ? "bolt" : "play"} size={18} />
                  <span class="s-name">{streamLabel(s)}</span>
                  <span class="s-info muted">{streamInfo(s)}</span>
                </button>
              {/each}
            {/each}
            {#if loadingStreams}
              <div class="stream-ph skeleton"></div>
              <div class="stream-ph skeleton"></div>
            {:else if groups.length === 0}
              <p class="muted">Nenhum addon de streams instalado oferece este título.
                <a href="/addons"><u>Gerenciar addons</u></a></p>
            {/if}
          {/if}
        </section>
      </div>
    </div>
  </article>
{/if}

<style>
  .state {
    padding: 40px;
  }
  .hero-ph {
    height: 340px;
    border-radius: var(--radius-l);
  }
  .detail {
    position: relative;
    min-height: 100%;
  }
  .backdrop {
    position: absolute;
    inset: 0 0 auto 0;
    height: 520px;
    background-size: cover;
    background-position: center top;
    mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.55), transparent);
    -webkit-mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.55), transparent);
    pointer-events: none;
  }
  .content {
    position: relative;
    padding: 24px 40px 48px;
  }
  .back {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: rgba(13, 16, 25, 0.6);
    display: grid;
    place-items: center;
    backdrop-filter: blur(8px);
  }
  header {
    max-width: 720px;
    padding: 40px 0 28px;
  }
  .logo {
    max-width: 420px;
    max-height: 140px;
    object-fit: contain;
  }
  h1 {
    font-size: 44px;
    line-height: 1.05;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    margin-top: 16px;
    color: var(--slate-2);
    font-weight: 600;
  }
  .facts span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .chip {
    padding: 3px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    font-weight: 500;
  }
  .desc {
    margin: 16px 0 0;
    color: #d6d9e0;
    font-size: 15px;
    line-height: 1.6;
    user-select: text;
  }
  .actions {
    margin-top: 22px;
    display: flex;
    gap: 10px;
  }
  .columns {
    display: grid;
    gap: 28px;
  }
  .columns.series {
    grid-template-columns: minmax(280px, 1fr) minmax(320px, 1.2fr);
  }
  .seasons {
    display: flex;
    gap: 8px;
    margin-bottom: 12px;
  }
  .seasons button {
    flex: 0 0 auto;
    padding: 8px 14px;
    border-radius: 999px;
    background: var(--ink-3);
    color: var(--slate-2);
    font-weight: 600;
  }
  .seasons button.active {
    background: var(--snow);
    color: var(--ink);
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 4px;
  }
  ol button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 14px;
    border-radius: var(--radius-m);
    text-align: left;
    transition: background var(--t-fast);
  }
  ol button:hover {
    background: var(--ink-3);
  }
  ol button.active {
    background: var(--ink-4);
  }
  .ep {
    width: 28px;
    color: var(--slate);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .ep-title {
    flex: 1;
  }
  .ep-date {
    font-size: 12px;
  }
  .streams h3 {
    font-size: 13px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--slate);
    margin: 18px 0 8px;
  }
  .streams h3:first-child {
    margin-top: 0;
  }
  .stream {
    width: 100%;
    display: grid;
    grid-template-columns: 20px auto 1fr;
    align-items: center;
    gap: 12px;
    padding: 12px 16px;
    margin-bottom: 6px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    text-align: left;
    transition:
      background var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .stream:hover {
    background: var(--ink-4);
    transform: translateX(3px);
  }
  .s-name {
    font-weight: 650;
    white-space: pre-line;
  }
  .s-info {
    font-size: 12.5px;
    white-space: pre-line;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
  }
  .stream-ph {
    height: 54px;
    border-radius: var(--radius-m);
    margin-bottom: 6px;
  }
  .small {
    font-size: 12px;
  }
  .err {
    color: var(--danger);
  }
</style>
