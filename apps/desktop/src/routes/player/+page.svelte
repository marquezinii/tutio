<script lang="ts">
  import { errorText, t } from "$lib/i18n/index.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { goto } from "$app/navigation";
  import { api, listen } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import { formatTime, playback } from "$lib/playback.svelte";
  import type { PlayerEvent } from "$lib/types";

  interface Track {
    id: number;
    type: "audio" | "sub" | "video";
    title?: string;
    lang?: string;
    selected?: boolean;
  }

  const request = playback.request;
  const win = getCurrentWindow();

  let status = $state<"opening" | "buffering" | "playing" | "error">("opening");
  let message = $state(t("player.preparing"));
  let time = $state(0);
  let duration = $state(0);
  let paused = $state(false);
  let volume = $state(100);
  let muted = $state(false);
  let tracks = $state<Track[]>([]);
  let showUi = $state(true);
  let menu = $state<"audio" | "sub" | null>(null);
  let fullscreen = $state(false);
  let peers = $state<string | null>(null);
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let lastSaved = 0;

  const audioTracks = $derived(tracks.filter((tr) => tr.type === "audio"));
  const subTracks = $derived(tracks.filter((tr) => tr.type === "sub"));
  const title = $derived(
    request
      ? request.video
        ? `${request.meta.name} · T${request.video.season ?? 0}E${request.video.episode ?? 0}`
        : request.meta.name
      : "",
  );

  function poke() {
    showUi = true;
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (!paused && !menu) showUi = false;
    }, 2600);
  }

  function saveProgress(force = false) {
    if (!request || duration <= 0) return;
    const now = Date.now();
    if (!force && now - lastSaved < 10_000) return; // debounce: every 10 s at most
    lastSaved = now;
    api.saveProgress({
      videoId: request.videoId,
      metaId: request.meta.id,
      metaType: request.meta.type,
      name: request.meta.name,
      poster: request.meta.poster ?? null,
      background: request.meta.background ?? null,
      positionSecs: time,
      durationSecs: duration,
      updatedAt: 0,
    });
  }

  function onEvent(e: PlayerEvent) {
    switch (e.type) {
      case "fileLoaded":
        status = "playing";
        break;
      case "endFile":
        if (e.reason === "error") {
          status = "error";
          message = t("player.failed", { error: e.error ?? t("player.unknownError") });
        } else if (e.reason === "eof") {
          saveProgress(true);
          exit();
        }
        break;
      case "property":
        switch (e.name) {
          case "time-pos":
            time = (e.value as number) ?? 0;
            saveProgress();
            break;
          case "duration":
            duration = (e.value as number) ?? 0;
            break;
          case "pause":
            paused = !!e.value;
            if (paused) {
              showUi = true;
              saveProgress(true);
            }
            break;
          case "paused-for-cache":
            if (status !== "error") status = e.value ? "buffering" : "playing";
            break;
          case "volume":
            volume = Math.round((e.value as number) ?? 100);
            break;
          case "mute":
            muted = !!e.value;
            break;
          case "track-list":
            tracks = Array.isArray(e.value) ? (e.value as Track[]) : [];
            break;
          case "eof-reached":
            // keep-open=yes means mpv pauses on the last frame instead of sending end-file.
            if (e.value === true && status !== "error") {
              saveProgress(true);
              exit();
            }
            break;
        }
    }
  }

  let exiting = false;
  async function exit() {
    if (exiting) return;
    exiting = true;
    saveProgress(true);
    await api.playerStop().catch(() => {});
    if (fullscreen) await win.setFullscreen(false);
    history.length > 1 ? history.back() : goto("/");
  }

  const togglePause = () => api.playerCommand("cycle", "pause");
  const seek = (secs: number) => api.playerCommand("seek", secs, "relative");
  async function toggleFullscreen() {
    fullscreen = !(await win.isFullscreen());
    await win.setFullscreen(fullscreen);
  }
  function scrub(e: Event) {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    api.playerCommand("seek", v, "absolute");
  }
  function setVolume(e: Event) {
    api.playerSet("volume", Number((e.currentTarget as HTMLInputElement).value));
  }
  function selectTrack(kind: "aid" | "sid", id: number | "no") {
    api.playerSet(kind, String(id));
    menu = null;
  }

  function onKey(e: KeyboardEvent) {
    poke();
    switch (e.key) {
      case " ":
      case "k":
        e.preventDefault();
        togglePause();
        break;
      case "ArrowRight":
        seek(e.shiftKey ? 60 : 10);
        break;
      case "ArrowLeft":
        seek(e.shiftKey ? -60 : -10);
        break;
      case "ArrowUp":
        api.playerSet("volume", Math.min(130, volume + 5));
        break;
      case "ArrowDown":
        api.playerSet("volume", Math.max(0, volume - 5));
        break;
      case "m":
        api.playerCommand("cycle", "mute");
        break;
      case "f":
        toggleFullscreen();
        break;
      case "Escape":
        if (menu) menu = null;
        else if (fullscreen) toggleFullscreen();
        else exit();
        break;
    }
  }

  $effect(() => {
    if (!request) {
      goto("/");
      return;
    }
    document.documentElement.classList.add("playing");
    const unlisten = listen<PlayerEvent>("player", (e) => onEvent(e.payload));
    const statsTimer = setInterval(async () => {
      const s = await api.torrentStats().catch(() => null);
      const live = (s as { live?: { snapshot?: { peer_stats?: { live?: number } }; download_speed?: { human_readable?: string } } } | null)?.live;
      peers = live
        ? t("player.peersStats", { peers: live.snapshot?.peer_stats?.live ?? 0, speed: live.download_speed?.human_readable ?? "" })
        : null;
    }, 2000);

    (async () => {
      try {
        const saved = await api.progress(request.videoId);
        const resumeAt = saved && saved.positionSecs / saved.durationSecs < 0.92 ? saved.positionSecs : undefined;
        if (request.stream.infoHash || request.stream.url?.startsWith("magnet:")) {
          message = t("player.peers");
        }
        await api.play(request.stream, resumeAt);
        status = "buffering";
        message = t("player.loading");
      } catch (e) {
        status = "error";
        message = errorText(e);
      }
    })();
    poke();

    return () => {
      document.documentElement.classList.remove("playing");
      clearInterval(statsTimer);
      clearTimeout(hideTimer);
      unlisten.then((f) => f());
    };
  });
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="player" class:hide-cursor={!showUi} onmousemove={poke} ondblclick={toggleFullscreen}>
  <div class="ui" class:visible={showUi || status !== "playing"}>
    {#if !fullscreen}<TitleBar bare />{/if}

    <div class="top">
      <button class="round" onclick={exit} aria-label={t("common.back")}><Icon name="back" /></button>
      <div class="title">{title}</div>
      {#if peers}<div class="peers muted">{peers}</div>{/if}
    </div>

    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="center" onclick={togglePause}>
      {#if status === "opening" || status === "buffering"}
        <div class="spinner" aria-label={message}></div>
        <p>{message}</p>
      {:else if status === "error"}
        <p class="err">{message}</p>
        <button class="btn" onclick={exit}>{t("common.back")}</button>
      {/if}
    </div>

    <div class="bottom">
      <div class="timeline">
        <span>{formatTime(time)}</span>
        <input type="range" min="0" max={duration || 0} step="1" value={time} oninput={scrub} aria-label={t("player.position")} />
        <span>{formatTime(duration)}</span>
      </div>
      <div class="bar">
        <button onclick={() => seek(-10)} aria-label={t("player.rewind")}><Icon name="rewind" /></button>
        <button class="play" onclick={togglePause} aria-label={paused ? t("player.play") : t("player.pause")}>
          <Icon name={paused ? "play" : "pause"} size={26} fill />
        </button>
        <button onclick={() => seek(10)} aria-label={t("player.forward")}><Icon name="forward" /></button>
        <div class="vol">
          <button onclick={() => api.playerCommand("cycle", "mute")} aria-label={t("player.mute")}>
            <Icon name={muted || volume === 0 ? "mute" : "volume"} />
          </button>
          <input type="range" min="0" max="130" value={volume} oninput={setVolume} aria-label={t("player.volume")} />
        </div>
        <div class="spacer"></div>
        <div class="menu-wrap">
          <button onclick={() => (menu = menu === "audio" ? null : "audio")} aria-label={t("player.audio")}>
            <Icon name="volume" /><span class="lbl">{t("player.audio")}</span>
          </button>
          {#if menu === "audio"}
            <div class="menu">
              {#each audioTracks as tr (tr.id)}
                <button class:sel={tr.selected} onclick={() => selectTrack("aid", tr.id)}>
                  {tr.title ?? tr.lang ?? t("player.track", { n: tr.id })}{tr.lang && tr.title ? ` (${tr.lang})` : ""}
                </button>
              {:else}<p class="muted">{t("player.noTracks")}</p>{/each}
            </div>
          {/if}
        </div>
        <div class="menu-wrap">
          <button onclick={() => (menu = menu === "sub" ? null : "sub")} aria-label={t("player.subtitles")}>
            <Icon name="subtitles" /><span class="lbl">{t("player.subtitles")}</span>
          </button>
          {#if menu === "sub"}
            <div class="menu">
              <button class:sel={!subTracks.some((tr) => tr.selected)} onclick={() => selectTrack("sid", "no")}>{t("player.subsOff")}</button>
              {#each subTracks as tr (tr.id)}
                <button class:sel={tr.selected} onclick={() => selectTrack("sid", tr.id)}>
                  {tr.title ?? tr.lang ?? t("player.subtitle", { n: tr.id })}{tr.lang && tr.title ? ` (${tr.lang})` : ""}
                </button>
              {/each}
            </div>
          {/if}
        </div>
        <button onclick={toggleFullscreen} aria-label={t("player.fullscreen")}><Icon name="fullscreen" /></button>
      </div>
    </div>
  </div>
</div>

<style>
  .player {
    position: fixed;
    inset: 0;
    background: transparent;
  }
  .hide-cursor {
    cursor: none;
  }
  .ui {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    opacity: 0;
    transition: opacity var(--t-med);
  }
  .ui.visible {
    opacity: 1;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: calc(var(--topbar-h) + 4px) 28px 0;
  }
  .round {
    width: 42px;
    height: 42px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: rgba(13, 16, 25, 0.55);
    backdrop-filter: blur(10px);
  }
  .title {
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: 650;
    text-shadow: 0 2px 12px rgba(0, 0, 0, 0.6);
  }
  .peers {
    margin-left: auto;
    font-size: 12px;
  }
  .center {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    text-shadow: 0 2px 12px rgba(0, 0, 0, 0.7);
  }
  .spinner {
    width: 54px;
    height: 54px;
    border-radius: 50%;
    border: 4px solid rgba(255, 255, 255, 0.2);
    border-top-color: var(--snow);
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .err {
    color: var(--danger);
    max-width: 560px;
    text-align: center;
  }
  .bottom {
    padding: 40px 28px 22px;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.75));
  }
  .timeline {
    display: flex;
    align-items: center;
    gap: 14px;
    font-variant-numeric: tabular-nums;
    font-size: 13px;
    color: var(--slate-2);
  }
  .timeline input {
    flex: 1;
  }
  input[type="range"] {
    appearance: none;
    height: 4px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.25);
    accent-color: var(--snow);
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--snow);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 12px;
  }
  .bar button {
    height: 42px;
    min-width: 42px;
    padding: 0 10px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    transition: background var(--t-fast);
  }
  .bar button:hover {
    background: rgba(255, 255, 255, 0.12);
  }
  .bar .play {
    width: 52px;
    height: 52px;
    background: var(--snow);
    color: var(--ink);
  }
  .bar .play:hover {
    background: #fff;
  }
  .vol {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .vol input {
    width: 96px;
  }
  .lbl {
    font-size: 13px;
    font-weight: 600;
  }
  .spacer {
    flex: 1;
  }
  .menu-wrap {
    position: relative;
  }
  .menu {
    position: absolute;
    right: 0;
    bottom: 52px;
    min-width: 220px;
    max-height: 320px;
    overflow-y: auto;
    padding: 6px;
    border-radius: var(--radius-m);
    background: rgba(20, 24, 36, 0.92);
    backdrop-filter: blur(16px);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.5);
  }
  .menu button {
    width: 100%;
    justify-content: flex-start;
    border-radius: var(--radius-s);
    font-size: 13px;
  }
  .menu button.sel {
    background: rgba(255, 255, 255, 0.14);
    font-weight: 700;
  }
  .menu p {
    padding: 8px 12px;
    margin: 0;
  }
</style>
