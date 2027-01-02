<script lang="ts" module>
  import { api } from "#lib/api.ts";
  import { SmartBuffer } from "#lib/player/buffer.ts";

  // The player engine keeps volume and mute from one title to the next, but only reports them
  // when they change: the next page starts from what the last one saw. So with Android's
  // picture-in-picture: the next episode may start in the small window.
  const engine = { volume: 100, muted: false, pip: false, pipAvailable: false };
  // The technical panel stays open from one episode to the next, until Tutio closes.
  let diagnosed = false;
  // How much of the film is kept loaded. What it learned of the connection goes on to the next title.
  const smartBuffer = new SmartBuffer(
    (ask) => void api.playerSet("buffer", JSON.stringify(ask)).catch(() => {}),
    // In GB, up to 8, where the browser says: Windows' own does.
    ((navigator as { deviceMemory?: number }).deviceMemory ?? 8) <= 4,
  );
  // Whether the person was asked about HDR since Tutio opened: one question, not one a film.
  let askedHdr = false;
  const LIVE_TYPES = new Set(["tv", "channel"]);
  // Surely not live: with nowhere to resume they start at 0, named. Anything else is left to the
  // player, which opens a live stream at what is on now (R-PLAY-16).
  const ON_DEMAND_TYPES = new Set(["movie", "series", "anime"]);
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { errorText, errorTextOr, locale, t } from "#lib/i18n/index.svelte.ts";
  import { activeProfile, isKids, viewer } from "#lib/session.svelte.ts";
  import { numbered, trackLabel } from "#lib/langs.ts";
  import { onBackButtonPress } from "@tauri-apps/api/app";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow, type Window } from "@tauri-apps/api/window";
  import { goto } from "$app/navigation";
  import { navigating } from "$app/state";
  import { inTauri, inWeb, listen } from "#lib/api.ts";
  import { castOfVideo, peopleOn } from "#lib/cast.ts";
  import { localized, request as askLocalized } from "#lib/localize.svelte.ts";
  import { answerClosing, saveBeforeClosing } from "#lib/closing.ts";
  import { wheelNotches } from "#lib/windowInput.ts";
  import type { Playback } from "#lib/commands.ts";
  import { type Before, FINISHED, endOf, episodeToQueue, hasSeasons, nextEpisode, nextToPlay } from "#lib/episodes.ts";
  import { loadPlayerPrefs, playerPrefs, savePlayerPrefs } from "#lib/playerPrefs.svelte.ts";
  import { type FilmHdr, hdrName, hdrShown, nitsOf } from "#lib/hdr.ts";
  import { candidateLabel, isPlaylist, keepsSavedPlace, noneLeft, pastClip, progressRow, samePlace, type SavedPlace, sourcesPage, undecoded, wentBadly } from "#lib/player/attempt.ts";
  import { playerKeyAction } from "#lib/player/keys.ts";
  import { autoSkipper } from "#lib/player/autoSkip.ts";
  import { countdown } from "#lib/player/countdown.ts";
  import { creditsAt, offerNext, sceneAfter, skipTarget, staysOver } from "#lib/player/credits.ts";
  import { formatDelay, stepDelay } from "#lib/player/delay.ts";
  import { PlayedTime } from "#lib/player/played.ts";
  import { PredictivePreload } from "#lib/player/preload.ts";
  import { SOUND_MODES, dragCeiling, maxVolume, soundMode, soundPatch } from "#lib/player/sound.ts";
  import { RunWatch } from "#lib/player/run.ts";
  import { SeamlessFailover, onWait } from "#lib/player/failover.ts";
  import type { Overwhelmed } from "#lib/player/frames.ts";
  import { Runway, STALL_AFTER_MS, SWITCH_AFTER_MS, StallWatch } from "#lib/player/stall.ts";
  import { DubChoice, wantedRegion } from "#lib/player/audio.ts";
  import { sendToPlayer } from "#lib/playerSend.ts";
  import { askForSources } from "#lib/titleView.ts";
  import { focusIn, menuKey } from "#lib/a11y.ts";
  import { isAndroid, isDesktopApp } from "#lib/platform.ts";
  import { layout, touchPlayer } from "#lib/layout.svelte.ts";
  import { net, onBack } from "#lib/net.svelte.ts";
  import { type Controls, showToSystem } from "#lib/webMedia.ts";
  import { soundTaken, webFullscreenVideo, webVideoGoesFull } from "#lib/webPlayer.ts";
  import { filmVolume } from "#lib/filmVolume.svelte.ts";
  import Icon from "#lib/components/Icon.svelte";
  import CastPanel from "#lib/components/CastPanel.svelte";
  import EpisodesPanel from "#lib/components/EpisodesPanel.svelte";
  import PlaybackDiagnostics from "#lib/components/PlaybackDiagnostics.svelte";
  import PlayerPanel from "#lib/components/PlayerPanel.svelte";
  import Seekbar from "#lib/components/Seekbar.svelte";
  import TitleBar from "#lib/components/TitleBar.svelte";
  import { bingeOf, isTorrentStream, placeholderLimit, queuePlayback, takePlayback, runtimeMinutes, streamKey } from "#lib/playback.svelte.ts";
  import type { Candidate, Chapter, Meta, PlayerEvent, Progress, SkipSegment, SoundMode, TitleCast, Video } from "#lib/types.ts";

  interface Track {
    id: number;
    type: "audio" | "sub" | "video";
    title?: string;
    lang?: string;
    selected?: boolean;
  }

  const owner = viewer();
  // Whose place it is, whoever is using Tutio by the time it is saved: a profile changed during
  // the film (a sync, another tab) takes this page away, and its last save comes after that.
  const ownerUid = activeProfile()?.uid || null;
  const request = takePlayback();
  // The title's page this film was started from, right behind this one in the history: going for
  // its sources goes back to it.
  const opener = untrack(() => navigating.from);
  const fromTitle = request?.fromTitle ?? (opener?.route.id === "/detail/[type]/[id]" ? opener.url.pathname : undefined);
  // mpv can go past the file's own level; a <video> can't.
  const MAX_VOLUME = maxVolume(inWeb);
  // No window outside the app (the browser preview): full screen is the page's own then.
  const win = inTauri ? getCurrentWindow() : null;
  // Android: the player plugin turns the screen landscape and hides the system bars.
  const setFull = async (on: boolean) => {
    if (isAndroid) return api.playerSet("fullscreen", on);
    if (win) return win.setFullscreen(on);
    // An iPhone gives full screen to a video only, never to a page.
    if (!document.fullscreenEnabled) return on ? webFullscreenVideo() : undefined;
    if (on) {
      await document.documentElement.requestFullscreen();
      // A phone turns sideways for the film, where the browser lets a page ask.
      if (touchPlayer) await (screen.orientation as LockableOrientation).lock?.("landscape").catch(() => {});
    } else if (document.fullscreenElement) await document.exitFullscreen();
  };
  type LockableOrientation = ScreenOrientation & { lock?: (to: string) => Promise<void> };
  // The Android app is always full screen; a page only where the browser has a way to it.
  const canGoFull = !isAndroid && (!!win || document.fullscreenEnabled || webVideoGoesFull());
  // Esc and the phone's back gesture leave full screen without the button: the icon follows.
  $effect(() => {
    if (win || isAndroid) return;
    const follow = () => (fullscreen = !!document.fullscreenElement);
    document.addEventListener("fullscreenchange", follow);
    return () => document.removeEventListener("fullscreenchange", follow);
  });
  /**
   * Out of full screen (Android: the system's bars, turn and brightness are back too) as the
   * player is left; the next episode keeps it. Android is always told: this page may be left
   * before it learned that the last episode's was still on.
   */
  const leaveFull = async () => {
    if (fullscreen || isAndroid) await setFull(false).catch(() => {});
  };
  const isFull = () => (isAndroid ? Promise.resolve(fullscreen) : win ? win.isFullscreen() : Promise.resolve(!!document.fullscreenElement));

  let status = $state<"opening" | "buffering" | "playing" | "error">("opening");
  let message = $state(t("player.preparing"));
  let time = $state(0);
  let duration = $state(0);
  // How far the player has loaded ahead (seconds into the video).
  let buffered = $state(0);
  let paused = $state(false);
  let volume = $state(engine.volume);
  let muted = $state(engine.muted);
  let tracks = $state<Track[]>([]);
  let showUi = $state(true);
  // "episodes": the series' seasons and episodes, to go back one or skip ahead.
  // "cast": who is in it, from the button at the top.
  // "tracks": audio and subtitles side by side, in one panel.
  type Menu = "tracks" | "speed" | "episodes" | "cast";
  let menu = $state<Menu | null>(null);
  // The button that opened the menu from the keyboard (or a screen reader), which has the focus
  // again once it closes. Not after a click: Space would press the button instead of pausing.
  let menuOpener: HTMLElement | null = null;
  function toggleMenu(name: Menu, e: MouseEvent) {
    menuOpener = e.detail === 0 ? (e.currentTarget as HTMLElement) : null;
    menu = menu === name ? null : name;
  }
  /** Nothing without one open: the keys for speed and subtitles leave the focus where it is. */
  function closeMenu() {
    if (!menu) return;
    menu = null;
    menuOpener?.focus();
  }
  // The episodes' or the cast's panel, when open: it may have something open of its own (the
  // seasons, a person's card).
  let panel = $state<{ back: () => boolean }>();
  /** One step back in what is open, for Esc and Android's Back: inside the panel, then the menu. */
  function stepBack() {
    if (!panel?.back()) closeMenu();
  }
  /** Audio | Subtitles: Left/Right go to the other column (its choice, else its first item). */
  function otherColumn(e: KeyboardEvent): boolean {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return false;
    const groups = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>(".col")];
    const at = groups.findIndex((g) => g.contains(document.activeElement));
    const to = groups[at + (e.key === "ArrowLeft" ? -1 : 1)];
    e.preventDefault();
    (to?.querySelector<HTMLElement>('[aria-checked="true"]') ?? to?.querySelector<HTMLElement>("button"))?.focus();
    return true;
  }
  function onMenuKey(e: KeyboardEvent) {
    // Arrows move within the menu instead of seeking or changing the volume.
    if (otherColumn(e) || menuKey(e, e.currentTarget as HTMLElement, closeMenu)) e.stopPropagation();
  }
  // A click outside an open menu only closes it: it doesn't also pause the film.
  let swallowClick = false;
  function onPointerDown(e: PointerEvent) {
    const target = e.target as Element | null;
    // Not the card over the credits: the controls coming up would push it from under the finger.
    held = !!target?.closest?.(".top, .bottom, .transport, .up-next:not(.in-credits)");
    if (held) poke();
    swallowClick = false;
    if (!menu || target?.closest?.(".menu-wrap")) return;
    menu = null;
    swallowClick = true;
  }
  // A click leaves no focus on a button: the next Space pauses instead of pressing it again.
  // Tab still gets there, and Space then presses it.
  function onMouseDown(e: MouseEvent) {
    if (!(e.target as Element).closest("button")) return;
    e.preventDefault();
    // A slider used before gives it up too, or it stays open (the volume).
    const active = document.activeElement;
    if (active instanceof HTMLInputElement && active.type === "range") active.blur();
  }
  // The controls are being pressed (a finger on the timeline): they don't go away under it.
  let held = false;
  function onPointerUp() {
    if (!held) return;
    held = false;
    poke();
  }
  function onSurfaceClick(e: MouseEvent) {
    // A button in the middle (choose another source) is not a click on the picture.
    if ((e.target as Element | null)?.closest?.("button")) return;
    if (swallowClick) {
      swallowClick = false;
      return;
    }
    if (!touchPlayer && status !== "error") togglePause();
  }
  // The player engine keeps its speed between files, so every title sets it: 1×, or the
  // previous episode's speed when "next episode" carried it over. Only this page changes it,
  // so the engine's own "speed" reports are not followed (the previous page's reset to 1×
  // could arrive after this one started).
  const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];
  let speed = $state(request?.speed ?? 1);
  // Sync for the file playing, in seconds (lib/player/delay.ts): back to 0 with another source.
  // Android has no audio delay (Media3 keeps time by the audio), so it isn't offered there.
  let subDelay = $state(0);
  let audioDelay = $state(0);
  // Nor does a browser: a <video> plays its sound as it comes.
  const audioDelayOffered = !isAndroid && !inWeb;
  // How films sound: a preference, changed here for this film and the next ones. The browser can
  // only shape the sound of some sources and says so for each ("sound-available").
  const sound = $derived(soundMode(playerPrefs));
  let soundOffered = $state(!inWeb);
  // The technical panel. Android's player has nothing to say for it.
  let diagnosing = $state(diagnosed && !isAndroid);
  const showDiagnostics = (on: boolean) => void (diagnosing = diagnosed = on && !isAndroid);
  const soundNow = $derived(
    [`${muted ? 0 : volume}%`, ...SOUND_MODES.filter(([mode]) => soundOffered && mode === sound).map(([, name]) => t(name))].join(" · "),
  );
  // The film's HDR and what the screen makes of it (Windows, docs/smart-hdr.md), and the question
  // whether Tutio may turn HDR on, over the picture for a while.
  let hdr = $state.raw<FilmHdr | null>(null);
  let asksHdr = $state(false);
  const ASKS_HDR_MS = 20_000;
  // Android: the film in a small window over other apps (PlayerPlugin.kt). Nothing of the page
  // shows there (the app hides the WebView); its menus close and its controls rest.
  let pip = $state(engine.pip);
  let pipAvailable = $state(engine.pipAvailable);
  // "Skip intro / recap / credits" (crates/tutio-core/src/skip.rs): the file's chapters (mpv's
  // chapter-list; Media3 reads none, so Android has only the community's times) and the parts
  // they, AniSkip and IntroDB give, for the source playing.
  let chapters = $state.raw<Chapter[]>([]);
  let segments = $state.raw<SkipSegment[]>([]);
  // What was last asked for this source (its attempt and how many chapters it had then).
  let segmentsAsked = "";
  let segmentsTimer: ReturnType<typeof setTimeout> | undefined;
  // The episode after this one (series only), for the "Next episode" button and Shift+N.
  let following = $state<Video | null>(null);
  // The series' episodes, as its page lists them. Undefined until it has answered.
  let episodes: Video[] | undefined;
  // What was seen and where the person was, for what "Continue watching" goes on to.
  let before: Promise<Before> = Promise.resolve({ seen: new Set(), waiting: null });
  // Last subtitle track that was on, so C can switch subtitles back on.
  let lastSub: number | null = null;
  let fullscreen = $state(false);
  let peers = $state<string | null>(null);
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let lastSaved = 0;
  // The place the last save that went through left (see `samePlace`).
  let savedPlace: SavedPlace | null = null;
  // Preferences from Settings → Playback.
  let step = $state(10);
  let autoNext = $state(true);
  let autoSkip = false;
  const skipper = autoSkipper();
  // "Up next" card at the end of an episode: counts down, then plays the next one.
  /** `secs`: until it starts by itself; null, the person picks its source (manual mode). */
  let upNext = $state<{ video: Video; secs: number | null } | null>(null);
  let callOffUpNext = () => {};
  // "Watch the credits": the next episode isn't offered over them again, whatever source they go on from.
  let creditsChosen = $state(false);
  // The next episode's picture didn't load: its card goes without, instead of with a broken one.
  let thumbFailed = $state(false);

  // ---- Seamless Failover ------------------------------------------------------------
  // Automatic mode: sources are tried best-first; one that errors, shows no picture in time or
  // stops mid-film gives way to the next, which goes on from the same moment, and is reported, so
  // the ranking learns what works on this device. Who comes next is lib/player/failover.ts; this
  // page opens the sources and tells how they go (docs/seamless-failover.md).
  let current = $state<Candidate | null>(null);
  let attempt = 0;
  const failover = new SeamlessFailover(async (left, beside, ahead, tooHeavy) =>
    request ? api.autoSources(request.meta.type, request.videoId, left, request.binge ?? null, runtimeMins ?? null, beside, ahead, tooHeavy) : [],
  );
  // The last picture of the source that failed stays until the next one has its own: the player
  // was not stopped, only paused, and whoever opens the next source replaces it.
  let holding = false;
  // Where the film goes on from, and how long it was: what the bar shows until the next source has
  // both of its own. Nothing to jump in until then.
  let kept = $state<{ time: number; duration: number } | null>(null);
  // The first moments of a change look like any wait: most are over before anybody has to read why.
  let quiet = $state(false);
  let quietTimer: ReturnType<typeof setTimeout> | undefined;
  const QUIET_MS = 1500;
  // The source being opened hasn't answered yet: only a stop calls it off.
  let connecting = false;
  // The source whose picture came last, by its key: another one's is worth a word.
  let shownKey = "";
  // The title's length from its page ("45 min"): tells a "downloading…" clip from the episode.
  let runtimeMins = runtimeMinutes((request?.meta as Partial<Meta> | undefined)?.runtime);
  // Since when the torrent being tried has had no peer at all (before its first picture).
  let peerlessSince: number | null = null;
  let automatic = $state(true);
  let resumeAt: number | undefined;
  // Where another device may have left the film meanwhile (`newsOfOthers`): the first source waits
  // for it. Null once it did.
  let latest: Promise<Progress | null> | null = null;
  let attemptStart = 0;
  // Android was elsewhere while this source opened: how long it took says nothing of the source.
  let away = false;
  let gotPicture = $state(false);
  // The picture came (this many ms after the attempt started) but the add-on isn't credited
  // yet: the link could still be a "downloading…" clip (see `settleCredit`).
  let creditDue: number | null = null;
  // Where this link's position stood when it first moved after the picture: how long it has
  // played, for a link that never says how long it is.
  let creditFrom: number | null = null;
  // This link's last reported position. While its opening seek runs (resuming) the player
  // already reports the seek's target with no picture yet; only a position that moves on
  // means it plays.
  let lastPos: number | null = null;
  // Where this link started playing: its first position with a picture (see `keepsSavedPlace`).
  let playedFrom: number | null = null;
  // How long the person has watched and no save took yet, for the viewing log (R-LIB-14).
  const playedTime = new PlayedTime();
  // False while an attempt is being set up: mpv events in that window belong to the previous
  // link (its stop/unload) and must not be credited to, or blamed on, the new one.
  let attemptLive = false;
  let watchdog: ReturnType<typeof setTimeout> | undefined;
  // The wait for the first picture under way, in ms (0: none).
  let deadline = 0;
  // Android, off screen and not in the small window: the player opens a source paused and says
  // nothing of it, so no deadline runs there, or every source in turn would be blamed.
  const offScreen = () => isAndroid && document.hidden && !pip;
  // Once playing, the wait for more has a limit too.
  const stalled = new StallWatch(standsStill);
  // What is loaded ahead of the film, running out with nothing after it.
  const runway = new Runway();
  // How far the film was loaded as it stopped for data, or since it jumped: whether any came since.
  let loadedThen = 0;
  /** Data still comes for a film that stands still: its source is slow, not dead. */
  const sending = () => buffered > loadedThen + 0.5;
  /** There is enough to go on: standing still now is Smart Buffer waiting for more. Only what came
   * since counts: Chromium may say that more was loaded than there was (webPlayer.ts, `driedAt`).
   * Android's player has a rule of its own for that. */
  const enough = () => !isAndroid && buffered - Math.max(time, loadedThen) >= 1;
  /** The player holds as much of the film as it may (Windows and the browser say so). */
  let full = false;
  /** The source playing was picked in the list, by hand. */
  const pickedByHand = () => !!request?.picked && !!request.stream && !!current && streamKey(request.stream) === streamKey(current.stream);
  // The film stopped, and Smart Buffer has it wait for more than it needs to go on: said, once it
  // isn't a moment any more.
  let filling = $state(false);
  let dryAt = 0;
  const FILLING_MS = 2000;
  // Manual mode: the film has stood still for long, and automatic mode is offered.
  let stuck = $state(false);
  // The source picked by hand that automatic mode was told of: once, however often it is reopened.
  let pickTold = "";
  // How the source playing goes on, for automatic mode to learn what this network keeps up with.
  const run = new RunWatch();
  $effect(() => {
    stalled.hold("offline", !net.online);
    run.hold("offline", !net.online);
  });
  onBack(mindTorrent);
  // Android lets the screen go dark while nothing plays. Not while a source is being found: the
  // phone would lock, and the film (or the next episode, that nobody touched) open paused.
  $effect(() => {
    if (!isAndroid || !request || status !== "opening") return;
    api.playerSet("keep-awake", true).catch(() => {});
    return () => void api.playerSet("keep-awake", false).catch(() => {});
  });
  /** The source being tried is over with, one way or another: no clock may speak of it. Over once
   * what it taught is known. */
  function stopClocks(): Promise<void> {
    disarm();
    stalled.reset();
    runway.reset();
    smartBuffer.left();
    stuck = filling = false;
    return tellRun();
  }

  /** The film has stood still for `ms`, for want of data. */
  function standsStill(ms: number) {
    if (exiting || ending || !current) return;
    // In manual mode the source is never changed: the film goes on waiting, as asked, and the person
    // decides.
    if (!automatic) {
      stuck = ms >= (run.jumping ? STALL_AFTER_MS : SWITCH_AFTER_MS);
      return;
    }
    // Over before another source would take its place: this one still sends.
    if (ms < SWITCH_AFTER_MS && enough()) return;
    // One picked by hand is left only once it is over.
    const ready = failover.ready && !pickedByHand();
    const slow = failover.leavesSlow && run.struggling();
    switch (onWait(ms, { ready, jump: run.jumping, slow })) {
      case "prepare":
        return void failover.prepare(current);
      case "switch":
        return void takeOver(ms < SWITCH_AFTER_MS);
      case "fail":
        return stoodStill();
    }
  }

  /** Too slow is no failure: how it went is learned from its waits (`tellRun`). */
  function stoodStill(slow = sending()) {
    void failed(t("player.stalled"), { blame: slow ? "nobody" : "addon" });
  }

  let takingOver = false;
  /** Another source is ready: the film goes on with it. Not when it is the internet that is gone,
   * which no other source brings back. `struggles`: it stopped too often to be waited for. */
  async function takeOver(struggles: boolean) {
    // For being slow, only so many times: a network slower than any source is no reason to go on.
    const slow = struggles || sending();
    if (takingOver || (slow && !failover.leavesSlow)) return;
    takingOver = true;
    const mine = attempt;
    const reached = await connected();
    takingOver = false;
    // The film may have gone on by itself, or been paused, meanwhile.
    if (!reached || mine !== attempt || status !== "buffering" || paused || !failover.ready) return;
    if (slow) failover.slowChanges++;
    stoodStill(slow);
  }

  /** This device can't keep up with the picture, whoever decodes it (docs/decoder-autotune.md):
   * automatic mode goes on with a lighter one, if there is one. What was picked by hand stays. */
  async function tooHeavy({ lines, codec, sure }: Overwhelmed) {
    const source = current;
    const mine = attempt;
    if (!source || !request || !gotPicture || exiting || ending) return;
    await api.sourceReport(source, sure ? "too_heavy" : "maybe_too_heavy");
    if (automatic && !pickedByHand() && failover.leavesSlow && !LIVE_TYPES.has(request.meta.type)) {
      await failover.prepare(source, { lines, codec, stream: source.stream });
      if (mine !== attempt || exiting || ending) return;
      if (failover.ready) {
        failover.slowChanges++;
        return void failed(t("player.tooHeavy"), { blame: "nobody" });
      }
    }
    if (mine === attempt && !exiting) flash("info", t("player.tooHeavy"), 6000);
  }

  /** The player is let go of for good, with the picture it still held. */
  async function letGo() {
    if (!holding) return;
    holding = false;
    await api.playerStop().catch(() => {});
  }

  /** Told once for each source, and only of the title: not of a clip in its place, nor of a live
   * channel, which has no size to judge by. */
  async function tellRun() {
    const ran = run.take();
    if (!ran || !request || !current || creditDue !== null || LIVE_TYPES.has(request.meta.type)) return;
    await api.sourceRan(current, { episode: !!request.video, length: duration, ...ran });
  }
  const dub = new DubChoice(request?.dub);

  const audioTracks = $derived(tracks.filter((tr) => tr.type === "audio"));
  const subTracks = $derived(tracks.filter((tr) => tr.type === "sub"));
  // Some add-ons (anime) number no seasons: "Episode 5", not "S0 E5" (which is an extra). Null
  // until the title's page has answered.
  let seasonless = $state<boolean | null>(null);
  /** "S1 E2", or "Episode 2" without seasons; nothing while it can't be told which. */
  function epCode(v: Video): string {
    if (v.season == null && v.episode == null) return "";
    if (!v.season && seasonless !== false) return seasonless && v.episode != null ? t("detail.episode", { n: v.episode }) : "";
    return t("episode.short", { s: v.season ?? 0, e: v.episode ?? 0 });
  }
  // Called as its card and its page call it; what is saved keeps the add-on's own name.
  const shownName = $derived(request ? (localized(request.meta)?.name ?? request.meta.name) : "");
  $effect(() => {
    if (request) askLocalized(request.meta);
  });
  // Series: the show on top, the episode under it (its code, then its title when known). Resumed
  // from Home, only its id is known until the title's page answers.
  let episode = $state.raw(request?.video);
  const episodeCode = $derived(episode ? epCode(episode) : "");
  const episodeTitle = $derived(episode?.title ?? "");
  const subsOn = $derived(subTracks.some((tr) => tr.selected));
  const sourceLabel = $derived(current ? candidateLabel(current) : "");

  const isTorrent = (c: Candidate) => isTorrentStream(c.stream);

  function arm(ms: number) {
    deadline = ms;
    runClock();
  }

  function disarm() {
    clearTimeout(watchdog);
    deadline = 0;
  }

  /** Starts the deadline over, or holds it (and the wait for peers) while off screen. */
  function runClock() {
    clearTimeout(watchdog);
    if (offScreen()) {
      peerlessSince = null;
      away = true;
    } else if (deadline) watchdog = setTimeout(() => failed(t("player.timeout")), deadline);
  }

  /**
   * The torrent stops after a while off screen (the film is paused there) and goes on when the
   * person, or the network, is back: the peers lost meanwhile are looked for at once.
   */
  function mindTorrent() {
    if (current && isTorrent(current)) (offScreen() ? api.torrentRest() : api.torrentResume()).catch(() => {});
  }

  /** The app left the screen or is back on it (the small window counts as on it). */
  function onSight() {
    runClock();
    mindTorrent();
  }

  // Why the last link failed: shown when it was the only one ("Finding the best source…"
  // must not end up as the error text).
  let lastFailure = "";
  // The last search ran and found no link at all: "another source" leads nowhere, the add-ons do.
  let noLinks = $state(false);
  // Automatic mode leaves cinema recordings out, and a film just out may have nothing else: then
  // that is said, and the list, which has them, is one press away.
  const camsHidden = $derived(automatic && playerPrefs.hideCam !== false);
  // It ended with nothing to try because the add-ons didn't answer: worth trying again.
  let unanswered = $state(false);
  // How many of the sources tried didn't fit on this device.
  let noRoom = 0;
  // The device says that it is online and nothing answers (see `connected`): the offline screen.
  let cutOff = $state(false);
  // When the picture of the source playing came; whether it had played before tonight: opened
  // again after a drop, or gone back to when nothing else worked.
  let shownAt: number | null = null;
  let again = false;
  // The film was paused when its source broke: the one that takes its place only shows its picture.
  let stayPaused = false;
  // When it was last paused, by whoever it was.
  let pausedAt = 0;

  let answeredAt = 0;
  /** Whether the internet really answers. A yes holds for a moment, or a row of sources that
   * refuse at once would ask the add-ons each time. */
  async function connected(): Promise<boolean> {
    if (!net.online) return false;
    if (Date.now() - answeredAt < 3000) return true;
    if (!(await api.addonsAnswer())) return false;
    answeredAt = Date.now();
    return true;
  }

  /** Finds the next source to try and opens it, or says that none is left. */
  async function next() {
    if (!request || exiting) return;
    disarm();
    unanswered = false;
    // With nothing at hand this may take as long as the add-ons do: not under the last error.
    if (automatic && !failover.lined) message = t("player.finding");
    status = "opening";
    const [step, newer] = await Promise.all([failover.next(automatic, holding && current ? current.stream : null), latest]);
    const search = failover.searches;
    if (exiting || step === undefined) return;
    latest = null;
    resumeAt = placeIn(newer) ?? resumeAt;
    if (step) return open(step.source, step.back ? "back" : null);
    // Nobody goes on from here.
    await letGo();
    const tries = failover.tried.length;
    const searchFailure = failover.searchError === null ? "" : errorTextOr(failover.searchError, "err.unexpected");
    if (!tries && searchFailure) cutOff = !(await connected());
    if (exiting || search !== failover.searches) return;
    status = "error";
    // Not one link to try: no add-on gives videos for this title (often none gives any).
    noLinks = !tries && !searchFailure;
    unanswered = !tries && !!searchFailure;
    const none = noneLeft(tries, noRoom, failover.engineDown);
    message = none ? t(none, { n: tries }) : tries ? lastFailure || message : searchFailure || t(camsHidden ? "player.noSourcesCam" : "player.noSources");
  }

  /** Opens `c` where the film is. `before`: it played tonight already, a moment ago (it dropped), or
   * before the others failed. */
  async function open(c: Candidate, before: "dropped" | "back" | null = null) {
    if (!request) return;
    const same = !!current && streamKey(current.stream) === streamKey(c.stream);
    current = c;
    noLinks = false;
    again = before !== null;
    const tries = failover.tried.length;
    const mine = ++attempt;
    preload.reset();
    stalled.reset();
    // The previous link's tracks (and its last subtitle) mean nothing for this one.
    tracks = [];
    lastSub = null;
    // The same file opened again is as out of sync as it was.
    if (!same) subDelay = audioDelay = 0;
    stuck = torrentDone = false;
    chapters = [];
    hdr = null;
    segments = [];
    segmentsAsked = "";
    skipper.reset();
    gotPicture = false;
    shownAt = null;
    lastPos = null;
    playedFrom = null;
    playedTime.rest();
    attemptLive = false;
    peerlessSince = null;
    creditDue = null;
    creditFrom = null;
    // The previous link's length and position mean nothing for this one (a stale length would
    // pass a clip, or fail the title, before this link's own arrives).
    duration = 0;
    time = 0;
    buffered = 0;
    full = false;
    attemptStart = Date.now();
    away = false;
    status = "opening";
    // Counted in links, not attempts: a failure also bumps `attempt`.
    const changes = holding;
    message = before === "dropped" ? t("player.reopening") : changes ? t("player.switching") : tries > 1 ? t("player.tryingNext", { n: tries }) : isTorrent(c) ? t("player.peers") : t("player.preparing");
    // One that was playing a moment ago opens fast, or not at all.
    arm(isTorrent(c) ? 40_000 : before === "dropped" ? 12_000 : 25_000);
    // The browser's player says nothing of an earlier link, and may say how long this one is (or
    // that it broke) before `play` answers: with a sound mode on, it prepares the sound first.
    attemptLive = inWeb;
    try {
      const startAt = resumeAt ?? (ON_DEMAND_TYPES.has(request.meta.type) ? 0 : undefined);
      connecting = true;
      await api.play(c.stream, startAt, request.meta.type, request.videoId).finally(() => {
        if (mine === attempt) connecting = false;
      });
      if (mine !== attempt || exiting) return;
      attemptLive = true;
      holding = false;
      // Opened after the app was left: this one has to stop too.
      if (offScreen()) mindTorrent();
      api.playerSet("speed", speed).catch(() => {});
      smartBuffer.opened();
      // mpv keeps both delays from one file to the next, like the speed; the others forget them.
      api.playerSet("sub-delay", subDelay).catch(() => {});
      if (audioDelayOffered) api.playerSet("audio-delay", audioDelay).catch(() => {});
      // Android: the small window's buttons, named in the app's language, and how far back and
      // forward go. Here, once the player exists (before the first title it doesn't, and the
      // names would be lost).
      if (isAndroid) {
        const names = { play: t("player.play"), pause: t("player.pause"), back: t("player.rewindN", { n: step }), forward: t("player.forwardN", { n: step }), step };
        api.playerSet("pip-labels", JSON.stringify(names)).catch(() => {});
      }
      if (gotPicture) return;
      status = "buffering";
      // That another source is being tried, or this one again, is said until there is a picture.
      if (tries <= 1 && !again) message = t("player.loading");
      // Connected; now the first picture has to arrive.
      arm(isTorrent(c) ? 35_000 : 20_000);
    } catch (e) {
      if (mine !== attempt || exiting || String(e).includes("cancelled")) return;
      const why = String(e);
      if (why.includes("player_unavailable") || why.includes("engine_unavailable")) {
        cannotStart(errorTextOr(e, "err.unexpected"), why.includes("engine_unavailable"));
        return;
      }
      // This device's own doing: the add-on isn't blamed for it. A file too big for it keeps a
      // mark of its own, or it would come first again next time.
      const tooBig = why.includes("no_space");
      if (tooBig) noRoom++;
      failed(t("player.failed", { error: errorTextOr(e, "err.unexpected") }), { blame: tooBig ? "source" : why.includes("torrent_busy") ? "nobody" : "addon" });
    }
  }

  /**
   * The player (or the torrent engine) couldn't start: no fault of this link, and every other
   * one would fail the same way. No add-on is blamed; without the torrent engine, web links
   * are still tried.
   */
  function cannotStart(reason: string, engineOnly: boolean) {
    void stopClocks();
    failedAttempt = attempt;
    attempt++;
    attemptLive = false;
    lastFailure = reason;
    if (engineOnly && automatic) {
      failover.engineDown = true;
      next();
      return;
    }
    failover.forget();
    void letGo();
    status = "error";
    message = reason;
  }

  // The watchdog and a late error from the same link must not both move on: that would skip
  // a candidate and report the add-on twice.
  let failedAttempt = -1;
  interface Failure {
    /** It was a "downloading…" clip, whose position is no place in the title. */
    clip?: boolean;
    /** The connection ended or broke while it played: worth opening once more (`reopens`). */
    dropped?: boolean;
    /** Who the failure speaks of: the add-on behind the source too, the source alone, nobody. */
    blame?: "addon" | "source" | "nobody";
    /** The file came and this device can't show it: its format is to blame first. */
    unshown?: boolean;
  }
  async function failed(reason: string, { clip = false, dropped = false, blame = "addon", unshown = false }: Failure = {}) {
    const told = stopClocks();
    if (exiting || !request || failedAttempt === attempt) return;
    failedAttempt = attempt;
    lastFailure = reason;
    attemptLive = false;
    // Opened again, it had its credit before.
    const credited = again || (gotPicture && creditDue === null);
    creditDue = null;
    if (gotPicture) stayPaused = paused;
    if (clip) playedTime.drop();
    // Without a network no source is to blame (R-PLAY-14), and the next ones would fail the
    // same way: the offline screen waits, and starts again from here once there is one.
    const online = net.online;
    const source = current;
    const shown = shownAt === null || clip ? null : Date.now() - shownAt;
    if (source) failover.left(source, shown);
    const reopen = dropped && !!source && !LIVE_TYPES.has(request.meta.type) && failover.reopens(source, shown);
    const lostPlace = keepsSavedPlace(resumeAt, playedFrom, time);
    // A live channel has no place to go on from: the next link's window is another one.
    if (!LIVE_TYPES.has(request.meta.type) && time > 1 && !clip && !lostPlace) {
      resumeAt = time; // a link that died mid-film continues where it stopped
      // Saved now: the next link starts from zero until it plays, so leaving while it
      // connects would keep only the last periodic save (up to 10 s earlier).
      void saveProgress(true, "paused");
    }
    // The film's own last picture stays while somebody comes to go on with it, and so does its place.
    const goesOn = online && (automatic || reopen);
    const length = (clip ? 0 : duration) || kept?.duration;
    if (goesOn && resumeAt && length && !LIVE_TYPES.has(request.meta.type)) kept = { time: resumeAt, duration: length };
    // A torrent that dropped is let go of first: what broke it (a full disk) is its files' matter.
    const letsGo = reopen && !!source && isTorrent(source);
    const hold = goesOn && !letsGo && ((gotPicture && !clip && !lostPlace) || (holding && !connecting));
    if (hold && !holding) {
      holding = quiet = true;
      clearTimeout(quietTimer);
      quietTimer = setTimeout(() => (quiet = false), QUIET_MS);
      // Data may still come, and the film must not go on behind the change.
      api.playerSet("pause", true).catch(() => {});
    }
    // A play still connecting (a slow torrent the watchdog gave up on) must not come back:
    // it would play behind the error screen, or be credited after being blamed. A full stop
    // cancels it in the backend and lets its torrent go; `attempt` drops its late answer here.
    attempt++;
    connecting = false;
    if (!hold) holding = false;
    message = reason;
    // Until it is known what to do next, a few seconds at worst: not a film standing still.
    status = !goesOn && online ? "error" : "opening";
    const search = failover.searches;
    // A clip came from somewhere: the internet answers.
    const [reached] = await Promise.all([clip || connected(), hold ? null : api.playerStop().catch(() => {}), told]);
    // Waited for: the next choice counts with it.
    if (reached && source && !reopen && blame !== "nobody") await api.sourceReport(source, wentBadly({ onlyIt: blame === "source", unshown, credited }));
    // Left, or a button of the error screen already took over.
    if (exiting || search !== failover.searches) return;
    if (!reached) {
      failover.forget();
      void letGo();
      status = "error";
      cutOff = true;
    } else if (reopen && source) open(source, "dropped");
    else if (automatic) next();
  }

  function pictureArrived() {
    if (gotPicture) return;
    gotPicture = true;
    message = t("player.loading");
    shownAt = Date.now();
    disarm();
    stalled.hold("opening", false);
    run.shown();
    quiet = false;
    if (lastPos !== null) kept = null;
    const key = current ? streamKey(current.stream) : "";
    if (current && shownKey && shownKey !== key) flash("sources", t("player.switched", { source: candidateLabel(current) }), 3500);
    shownKey = key;
    // Opened again after a drop: its add-on had its credit. 0: played, in a time nobody knows, or that
    // says nothing of its server: it was opened before its turn.
    const ahead = !!request?.ready && streamKey(request.ready.stream) === key;
    creditDue = again ? null : away || ahead ? 0 : Date.now() - attemptStart;
    creditFrom = null;
    settleCredit();
    if (stayPaused) {
      // Before the player says so: a source that gives way at once was paused too.
      paused = true;
      api.playerSet("pause", true).catch(() => {});
    }
    stayPaused = false;
  }

  /**
   * Credit the add-on for the link playing once it can't be a "downloading…" clip: its length
   * is known and long enough, or it has played longer than a clip could (Android may send the
   * length after the first picture, or not at all). A clip is failed instead (no credit).
   */
  function settleCredit() {
    if (creditDue === null || !current) return;
    const played = creditFrom === null ? null : time - creditFrom;
    if (!pastClip(clipLimit(), duration, played)) return;
    const key = streamKey(current.stream);
    const byHand = pickedByHand() && pickTold !== key;
    if (byHand) pickTold = key;
    api.sourceReport(current, "played", creditDue, request && byHand ? { kind: request.meta.type, id: request.videoId } : null);
    creditDue = null;
  }

  /**
   * Below how many seconds the file playing is too short to be this title (a debrid
   * "downloading…" clip, or a torrent's sample); 0 when no file is. Streamed playlists are left
   * alone: a growing one starts short.
   */
  function clipLimit(): number {
    if (!request || !current) return 0;
    if (isPlaylist(current.stream.url ?? "")) return 0;
    return placeholderLimit(request.meta.type, runtimeMins);
  }

  function isPlaceholder(secs: number): boolean {
    return secs > 0 && secs < clipLimit();
  }

  /** Whether the source started over instead of where the film was, and another one, that takes the
   * place, is worth finding. When none does, it plays from its start. */
  const losesPlace = () => automatic && !!current && failover.losesPlace(current);

  /** From a long wait in manual mode: let Tutio find a source that goes on from here. */
  function findAnother() {
    automatic = true;
    stoodStill();
  }

  /** From the error screen in manual mode: let Tutio find a working source. */
  function tryAutomatically() {
    automatic = true;
    stayPaused = false;
    next();
  }

  /** The sources a title starts with: the one picked, or none yet (automatic mode looks for them). */
  const picked = (): Candidate[] =>
    request?.stream ? [{ stream: request.stream, addonUrl: request.addonUrl ?? "", addonName: request.addonName ?? "", score: 0, resolution: 0, servers: [] }] : [];

  /** Everything failed for want of internet: the same title again, from where it stopped, by
   * itself once there is. */
  const offline = $derived(status === "error" && (cutOff || !net.online));
  let wasOffline = false;
  /** The error screen's button: whoever presses it wants to watch, paused before or not. */
  function tryAgain() {
    stayPaused = false;
    startAgain();
  }
  function startAgain() {
    noRoom = 0;
    cutOff = false;
    // The torrent engine gets another chance too.
    failover.restart(picked());
    next();
  }
  // A network that comes back may still lead nowhere for a while (a tunnel, a login page): the
  // screen goes when something answers.
  $effect(() => {
    if (status === "error" && !net.online) cutOff = true;
  });
  $effect(() => {
    if (!cutOff || status !== "error" || !net.online) return;
    let asking = false;
    const ask = async () => {
      if (asking) return;
      asking = true;
      if (await connected()) cutOff = false;
      asking = false;
    };
    void ask();
    const timer = setInterval(ask, 5000);
    return () => clearInterval(timer);
  });
  $effect(() => {
    if (!offline && wasOffline && status === "error") untrack(startAgain);
    wasOffline = offline;
  });

  // Subtitles step up above the control bar while it is on screen, and back down after.
  // On phones the bar (seek row + big buttons) takes a larger share of the screen.
  $effect(() => {
    const up = showUi && !pip;
    if (inTauri || inWeb) api.playerSet("sub-margin-y", up ? (touchPlayer ? 210 : 120) : 22).catch(() => {});
  });

  function poke() {
    showUi = true;
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (!paused && !menu && !held) showUi = false;
    }, 2600);
  }
  // Closing a menu or playing again: the wait before the controls go starts over (it ran out
  // meanwhile, and a phone has no mouse whose next move would start it).
  $effect(() => {
    if (!menu && !paused) poke();
  });

  // ---- Predictive Preloading --------------------------------------------------------
  // Automatic mode, near the end of an episode: the next one's links are gathered, its source is
  // chosen and, once this one leaves the network to it, opened behind it, so it starts the moment it
  // is wanted. What is done when is lib/player/preload.ts.
  const preload = new PredictivePreload({
    gather: () => (request && following ? api.prefetchSources(request.meta.type, following.id) : Promise.resolve()),
    choose: () =>
      request && following
        ? api.autoSources(request.meta.type, following.id, [], current && bingeOf(current), runtimeMins ?? null, current?.stream ?? null, true)
        : Promise.resolve([]),
    open: (source, beside) =>
      following && !exiting ? api.preload(source.stream, following.id, beside ? (current?.stream ?? null) : null) : Promise.resolve(false),
    drop: () => api.preload(null, following?.id ?? "", null),
    broke: async (source, error) => {
      // This device's own doing: any other would fail the same way, or this one play later, with this
      // episode's room.
      if (/unavailable|no_space|torrent_busy/.test(String(error)) || !(await connected()) || exiting) return false;
      // As if it had been played and failed: the next choice counts with it.
      await api.sourceReport(source, wentBadly({ onlyIt: false, unshown: undecoded(String(error)), credited: false }));
      return !exiting;
    },
  });
  // The torrent playing is all here (`torrent_stats`).
  let torrentDone = false;
  /** Nothing of the film is still to come. The player may hold less than its length says (the sound
   * ends before the picture, say), and says itself that it loads no more. */
  const allHere = () => torrentDone || (duration > 0 && buffered >= duration - (full ? 10 : 1));
  /** The browser was told to spare the connection. */
  const sparing = (navigator as { connection?: { saveData?: boolean } }).connection?.saveData === true;
  function makeNextReady() {
    if (!automatic || !following || !gotPicture || exiting) return;
    const credits = segments.find((s) => s.kind === "credits")?.start;
    // Android's player opens nothing ahead.
    // Right after a jump, what the player last said of its buffer was about the place it left.
    const keepsUp = full && !run.struggling() && !run.jumping;
    const film = { time, duration, credits, loaded: allHere(), full: keepsUp, waiting: status === "buffering" };
    preload.follow(film, autoNext && !sparing && !isAndroid);
  }

  // The next episode was already queued for the credits the film is in now.
  let queuedAtCredits = false;
  // What these credits have in the queue, or on its way there (the episode picked, or "" for what
  // follows): put there again as this page is left, a film paused in them would bring it back over
  // what another device watched since.
  let queuedNext: string | null = null;
  // One at a time, in the order they were asked for: the title's latest is the last one saved.
  let queueing = Promise.resolve();

  // Saved every 10 s while playing, and immediately on pause, exit, end and window close.
  // `doing` tells Trakt and SIMKL, when the profile connected them, what the player is
  // doing (the backend tells them once per change). Nothing plays before the first picture:
  // a source still connecting is no "watching now".
  function saveProgress(force = false, doing: Playback = gotPicture && !paused ? "playing" : "paused"): Promise<void> {
    if (!request) return Promise.resolve();
    if (duration <= 0 || time <= 0) return saveTime(force);
    // A "downloading…" clip's few seconds are no place in the title.
    if (isPlaceholder(duration)) return Promise.resolve();
    // Live channels have no place to come back to (their "duration" is the live window).
    if (LIVE_TYPES.has(request.meta.type)) return saveTime(force);
    // This link started over from 0:00: the place the person left is worth more, for now.
    if (keepsSavedPlace(resumeAt, playedFrom, time)) return saveTime(force);
    const now = Date.now();
    const finished = time / duration >= FINISHED;
    // Into the credits: saved at once and the next episode queued right then, since closing the
    // app or the tab from here on runs nothing that could do it (R-LIB-5).
    const credits = finished && !queuedAtCredits && gotPicture && !!request.video;
    if (!force && !credits && now - lastSaved < 10_000) return Promise.resolve();
    // Only a link that actually played is worth resuming with.
    const stream = gotPicture && current ? current.stream : null;
    const row = progressRow(request.meta, request.videoId, { positionSecs: time, durationSecs: duration, stream });
    const place: SavedPlace = { time, finished, stream: stream && streamKey(stream) };
    if (!credits && samePlace(savedPlace, place)) {
      // The row stays as it is (it may be another device's by now). The services still hear that
      // the film plays again, or was left past what they count as seen; a browser has none to tell.
      const told = force && !inWeb ? api.saveProgress(row, doing, ownerUid, null, true).catch(() => {}) : null;
      // Going back over a scene ends where it was saved, with time watched since.
      return Promise.all([told, saveTime(force)]).then(() => {});
    }
    lastSaved = now;
    // Saved short of them, this episode is the title's latest again: the next time queues anew.
    queuedAtCredits = finished && (queuedAtCredits || credits);
    if (!finished) queuedNext = null;
    const played = playedTime.take();
    const saved = api.saveProgress(row, doing, ownerUid, played).then(
      () => void (savedPlace = place),
      () => playedTime.giveBack(played),
    );
    // This episode's own save first: a finished one keeps its date on the later saves, so the
    // next one stays the title's latest.
    if (credits) void saved.then(() => queueNext());
    return saved;
  }

  /** Time watched where there is no place to save with it, for the viewing log alone (R-LIB-14). */
  function saveTime(force: boolean): Promise<void> {
    // It may still turn out to be a "downloading…" clip (see `settleCredit`).
    if (!request || creditDue !== null || playedTime.secs < (force ? 1 : 10)) return Promise.resolve();
    const played = playedTime.take();
    return api.addViewing(request.meta, played, ownerUid).catch(() => playedTime.giveBack(played));
  }

  // The window stays opaque until mpv has drawn a frame, so nothing behind the app shows
  // through while a stream is still connecting.
  let videoVisible = $state(false);
  // The playback controls appear with the first picture: before it, on the error screen and
  // while another link is being tried (one dropped mid-film) there is nothing to pause or seek.
  const controls = $derived(videoVisible && status !== "error" && status !== "opening");
  // A menu goes with the controls it hangs from (it would come back by itself, and keep them up).
  $effect(() => {
    if (!controls) menu = null;
  });

  // Who is in it (R-DESC-6): asked once the picture is on screen, so it never holds the film
  // back. Until there is somebody to show, or when there is nobody, no button.
  let cast = $state.raw<TitleCast | null>(null);
  let castAsked = false;
  $effect(() => {
    if (!controls || castAsked || !request || !peopleOn()) return;
    castAsked = true;
    castOfVideo(request.meta, request.video).then((found) => (cast = found));
  });

  function showVideo() {
    pictureArrived();
    if (status !== "error") status = "playing";
    if (videoVisible) return;
    videoVisible = true;
    document.documentElement.classList.add("playing");
    // The window itself is opaque (it paints instantly at launch); only the WebView turns
    // see-through so mpv, drawing in the same window underneath, becomes visible.
    if (inTauri && !isAndroid) getCurrentWebview().setBackgroundColor({ red: 0, green: 0, blue: 0, alpha: 0 }).catch(() => {});
  }

  // Discord's "Watching" on the desktop (Settings › Playback, off unless switched on): what
  // plays and from where in it. Nothing while paused, after the end or once the player is
  // left. The backend decides whether anything goes out (the switch, never a kids profile) and
  // passes on only what changed (tutio_core::presence).
  let toldAt = 0;
  function tellDiscord() {
    if (isAndroid || !request) return;
    toldAt = Date.now();
    const playing = !exiting && !ending && gotPicture && (status === "playing" || status === "buffering");
    const now = playing
      ? {
          title: shownName,
          season: episode?.season ?? null,
          episode: episode?.episode ?? null,
          episodeTitle: episode?.title ?? null,
          poster: request.meta.poster ?? null,
          positionSecs: time,
          durationSecs: duration > 0 && !LIVE_TYPES.has(request.meta.type) ? duration : null,
          paused,
        }
      : null;
    api.discordPresence(now).catch(() => {});
  }

  function hideVideo() {
    videoVisible = false;
    document.documentElement.classList.remove("playing");
    if (inTauri && !isAndroid) getCurrentWebview().setBackgroundColor({ red: 13, green: 16, blue: 25, alpha: 255 }).catch(() => {});
  }

  const FILE_PROPS = ["time-pos", "seek-refused", "duration", "demuxer-cache-time", "demuxer-cache-idle", "paused-for-cache", "eof-reached", "track-list", "chapter-list", "decoder-overwhelmed", "hdr", "screen-rate"];
  function onEvent(e: PlayerEvent) {
    const aboutFile = e.type !== "property" || FILE_PROPS.includes(e.name);
    if (aboutFile && !attemptLive) return;
    switch (e.type) {
      case "playbackRestart":
        showVideo();
        stalled.moved();
        // Also after a seek: Discord's elapsed time starts from the new place.
        tellDiscord();
        break;
      case "endFile":
        if (e.reason === "error") {
          // The engines' own words, in English and in codes, are for whoever looks into it.
          console.warn("player:", e.error);
          failed(t(gotPicture ? "player.stalled" : "err.no_playable_source"), { dropped: gotPicture, unshown: !gotPicture && undecoded(e.error ?? "") });
        } else if (e.reason === "eof" && gotPicture) {
          ended();
        }
        break;
      case "property":
        switch (e.name) {
          case "time-pos":
            // null arrives while a file unloads; keep the last real position.
            if (typeof e.value !== "number") break;
            // The picture usually arrives as playbackRestart; a moving position also counts
            // (Android sends no playbackRestart for audio-only streams). A position that
            // doesn't move is only where a resume asked to start, maybe on a stalled link. After
            // the picture it says nothing new: Android reads the position twice a second, and the
            // last one comes once a wait has begun.
            if (!gotPicture && lastPos !== null && e.value > lastPos && e.value - lastPos < 5) showVideo();
            if (e.value !== lastPos) stalled.moved();
            lastPos = e.value;
            time = e.value;
            if (gotPicture && playedFrom === null) {
              playedFrom = e.value;
              if (keepsSavedPlace(resumeAt, playedFrom, e.value) && automatic) {
                if (losesPlace()) return void failed(t("player.seekRefused"), { blame: "source" });
                flash("info", t("player.seekRefused"), 4000);
              }
            }
            if (gotPicture) kept = null;
            playedTime.moved(e.value, status === "playing" && !paused, speed);
            run.moved(e.value, status === "playing" && !paused, speed);
            smartBuffer.moved(e.value, buffered, LIVE_TYPES.has(request?.meta.type ?? "") ? 0 : duration, status === "playing" && !paused, full);
            if (creditDue !== null) {
              creditFrom ??= e.value;
              settleCredit();
            }
            saveProgress();
            makeNextReady();
            // Little is left and nothing more comes: somebody to go on is found with the film still
            // playing.
            if (automatic && current && status === "playing" && !paused && !LIVE_TYPES.has(request?.meta.type ?? "") && runway.low(time, buffered, duration))
              void failover.prepare(current);
            // Now and then, so a long stall doesn't leave Discord's clock ahead.
            if (Date.now() - toldAt > 15_000) tellDiscord();
            break;
          case "duration":
            if (typeof e.value === "number") {
              duration = e.value;
              // A few seconds of "downloading…" instead of the title: move on (or say so).
              if (isPlaceholder(e.value)) failed(t("player.placeholder"), { clip: true });
              else {
                settleCredit();
                askSegmentsSoon();
              }
            }
            break;
          case "chapter-list":
            chapters = Array.isArray(e.value) ? (e.value as Chapter[]) : [];
            askSegmentsSoon();
            break;
          case "demuxer-cache-time":
            buffered = typeof e.value === "number" ? e.value : 0;
            loadedThen = Math.min(loadedThen, buffered);
            run.hold("filling", status === "buffering" && enough());
            if (!isAndroid && status === "buffering" && run.starved && sending() && performance.now() - dryAt >= FILLING_MS) filling = true;
            break;
          case "demuxer-cache-idle":
            full = e.value === true;
            break;
          case "pause":
            if (e.value && !paused) pausedAt = Date.now();
            paused = !!e.value;
            stalled.hold("paused", paused);
            run.hold("paused", paused);
            playedTime.rest();
            tellDiscord();
            if (paused) {
              showUi = true;
              saveProgress(true, "paused");
            } else if (gotPicture) saveProgress(true, "playing");
            break;
          case "paused-for-cache":
            if (typeof e.value !== "boolean") break;
            // After a jump, from where it lands.
            if (e.value) loadedThen = run.jumping ? Infinity : buffered;
            else stuck = filling = false;
            if (e.value) dryAt = performance.now();
            // Before the picture too: a player that starts out waiting doesn't say it again.
            stalled.buffering(e.value);
            run.buffering(e.value);
            if (!e.value) run.hold("filling", false);
            // Nobody else is coming when the film may not leave its source for being slow. In manual
            // mode, automatic mode is offered soon enough.
            smartBuffer.waiting(e.value, run.starved, automatic && (pickedByHand() || !failover.leavesSlow));
            playedTime.rest();
            if (status !== "error" && gotPicture) status = e.value ? "buffering" : "playing";
            // What is open behind it gives way at once: no second of the film passes until then.
            if (e.value) makeNextReady();
            break;
          case "volume":
            volume = engine.volume = Math.round((e.value as number) ?? 100);
            break;
          case "mute":
            muted = engine.muted = !!e.value;
            break;
          case "brightness":
            // Android, when the player screen opens: the screen's brightness, where the swipe
            // starts from (instead of jumping to the middle).
            if (typeof e.value === "number" && !drag) brightness = Math.min(1, Math.max(0.02, e.value));
            break;
          case "pip":
            // A browser's small window is its own: the tab keeps the page, controls and all.
            if (!isAndroid) break;
            pip = engine.pip = e.value === true;
            if (pip) menu = null;
            else poke();
            // Closing the small window can leave the page hidden with nothing else to say it.
            onSight();
            break;
          case "pip-available":
            pipAvailable = engine.pipAvailable = e.value === true;
            break;
          case "pip-refused":
            flash("info", t(inWeb ? "player.pipUnavailableWeb" : "player.pipUnavailable"), 4000);
            break;
          case "seek-refused":
            // The browser: this source only plays from its start. Resuming, automatic mode finds
            // one that takes the saved place; mid-film the jump is dropped, never the film.
            if (!gotPicture && losesPlace()) failed(t("player.seekRefused"), { blame: "source" });
            else flash("info", t("player.seekRefused"), 4000);
            break;
          case "call-audio":
            // Android: playing during a phone or WhatsApp call, through the call's speaker.
            if (e.value === true) flash("volume", t("player.callAudio"), 4000);
            break;
          case "sound-available":
            soundOffered = e.value === true;
            break;
          case "passthrough-refused":
            // Windows: this device didn't take Dolby or DTS as they are; the film goes on decoded.
            if (e.value === true) flash("volume", t("sound.passthroughRefused"), 4000);
            break;
          case "decoder-overwhelmed":
            if (e.value) void tooHeavy(e.value as Overwhelmed);
            break;
          case "hdr":
            hdr = e.value as FilmHdr | null;
            // What it costs (a dark moment, a setting of Windows) is for a grown-up to weigh.
            if (!hdr?.offer || askedHdr || isKids()) break;
            askedHdr = asksHdr = true;
            break;
          case "screen-rate":
            // Windows, docs/frame-rate-matching.md: it just went dark, and this is why.
            flash("info", t("rate.matched", { hz: Math.round(Number(e.value)) }), 4000);
            break;
          case "track-list": {
            tracks = Array.isArray(e.value) ? (e.value as Track[]) : [];
            const better = dub.settle(attempt, tracks);
            if (better) api.playerSet("aid", better.id).catch(() => {});
            lastSub = tracks.find((tr) => tr.type === "sub" && tr.selected)?.id ?? lastSub;
            break;
          }
          case "eof-reached":
            // mpv pauses on the last frame (keep-open) instead of sending end-file.
            if (e.value === true && status !== "error" && gotPicture) ended();
            // Seeking back from the end (← during the countdown) means "keep watching".
            else if (e.value === false && ending) {
              resumeAfterEnd();
              // mpv paused on the last frame and stays paused; a browser and Android go on by
              // themselves.
              if (!isAndroid && !inWeb && paused && !exiting) command("cycle", "pause");
            }
            break;
        }
    }
  }

  /**
   * An episode was watched to the credits: "Continue watching" moves on, to the next one or to
   * where the person was (`episodeToQueue`), like Netflix and Stremio, instead of dropping the
   * series. `picked`: the episode chosen to go on with. Asked as the credits start and again on
   * every way out, for one that isn't there yet: the last one asked is the one there.
   */
  async function queueNext(picked?: Video) {
    if (owner !== viewer() || !request?.video || duration <= 0 || time / duration < FINISHED) return;
    const asked = picked?.id ?? "";
    // Leaving in the credits asks twice, a moment apart: whoever waits, waits for the first.
    if (asked === queuedNext) return queueing;
    queuedNext = asked;
    queueing = queueing
      .then(() => putInQueue(picked))
      .catch(() => {
        if (queuedNext === asked) queuedNext = null;
      });
    return queueing;
  }

  async function putInQueue(picked?: Video) {
    if (!request) return;
    // One picked needs no list to go there.
    const videos = await (picked ? listed().catch(() => []) : listed());
    const to = await episodeToQueue(videos, request.videoId, await before, api.progress, picked);
    if (!to || owner !== viewer()) return;
    // A place it had is saved again as the title's latest, or the one that just finished would drop
    // the series.
    const row = to.at ?? progressRow(request.meta, to.video.id, { positionSecs: 0, durationSecs: duration, stream: null });
    await api.saveProgress(row, null, ownerUid);
  }

  /** The title finished: offer the next episode, or leave. */
  let ending = false;
  // Bumped when the end is undone, so a slow ended() from before stops where it is.
  let endSeq = 0;
  async function ended() {
    // mpv reports the end twice (eof-reached and end-file).
    if (ending || exiting) return;
    // Over before it could be told from a clip (it never said how long it is): a few seconds
    // of "downloading…", not the title.
    if (creditDue !== null) {
      failed(t("player.placeholder"), { clip: true });
      return;
    }
    // A link that drops mid-film often looks like an end: well before the credits, it is a
    // failure, and the next source picks up where this one stopped.
    if (endOf(time, duration) === "cutShort") {
      // mpv pauses itself at the end of a file, and says so first: nobody paused this film, and the
      // next source must not open paused.
      if (Date.now() - pausedAt < 1000) paused = false;
      failed(t("player.cutShort"), { dropped: true });
      return;
    }
    ending = true;
    tellDiscord();
    // The real end: saved as the very end, so the episode counts as seen and the next one is
    // queued even when the player last reported 91% (the credits were cut, say).
    if (duration > 0 && time < duration) time = duration;
    const seq = ++endSeq;
    await saveProgress(true, "stopped");
    const next = await nextVideo().catch(() => null);
    // Seeking back during the countdown undoes the end: nothing is queued then.
    if (seq !== endSeq) return;
    await queueNext();
    // Somebody is reading a panel (who was that?) or picking an episode: their film waits on its
    // last frame until they close it.
    await menuClosed();
    if (seq !== endSeq || exiting) return;
    const following = nextToPlay(next);
    if (!autoNext) {
      exit();
      return;
    }
    if (!following || exiting) {
      exit();
      return;
    }
    showUi = true;
    if (!automatic) {
      upNext = { video: following, secs: null };
      return;
    }
    upNext = { video: following, secs: 8 };
    callOffUpNext = countdown(
      8,
      (secs) => (upNext &&= { ...upNext, secs }),
      () => playNext(following),
    );
  }

  async function listed(): Promise<Video[]> {
    if (!request) return [];
    return (episodes ??= (await api.meta(request.meta.type, request.meta.id)).videos ?? []);
  }

  async function nextVideo(): Promise<Video | null> {
    if (!request?.video) return null;
    return nextEpisode(await listed(), request.videoId) ?? null;
  }

  let onMenuClosed = () => {};
  $effect(() => {
    if (!menu) onMenuClosed();
  });
  const menuClosed = () => (menu ? new Promise<void>((r) => (onMenuClosed = r)) : Promise.resolve());

  function resumeAfterEnd() {
    endSeq++;
    ending = false;
    callOffUpNext();
    upNext = null;
  }

  /** Esc and Android's Back on the card over the picture: it goes, and the film stays. */
  function closeCard() {
    if (hdrQuestion) return void (asksHdr = false);
    if (upNext) resumeAfterEnd();
    // Nor does the one over the credits take the place of the one at the end.
    creditsChosen = true;
  }

  function cancelUpNext() {
    callOffUpNext();
    upNext = null;
    exit();
  }

  /** Same window, next episode: the player page is keyed by URL, so this starts it fresh. */
  async function playNext(v: Video) {
    if (!request || exiting) return;
    callOffUpNext();
    upNext = null;
    exiting = true;
    stopClocks();
    if (!automatic) {
      // Manual mode: let the person pick the next episode's source.
      await api.playerStop().catch(() => {});
      await leaveFull();
      toSources(v.id);
      return;
    }
    // Paused, not stopped: stopping would close the torrent, and the next episode of the same
    // season pack would fetch it all again. The next play swaps it (or releases it).
    await api.playerSet("pause", true).catch(() => {});
    // Not from the start: an episode already begun (watched ahead, another device) resumes;
    // one never started or finished starts at 0 anyway (see `resumable`).
    // The release this episode played from: the next one prefers it (same language, picture,
    // and often the same season pack, already partly downloaded).
    const binge = gotPicture && current ? bingeOf(current) : undefined;
    if (owner !== viewer()) {
      await api.playerStop().catch(() => {});
      await leaveFull();
      return;
    }
    const ready = (v.id === following?.id && preload.source) || undefined;
    queuePlayback({ fromTitle, meta: request.meta, video: v, videoId: v.id, speed, binge, ready, dub: dub.picked ?? undefined });
    goto(`/player?v=${encodeURIComponent(v.id)}`, { replace: true });
  }

  /**
   * "Next episode" before the credits: this one keeps its place in the history. In them, the next
   * one is queued first: if it doesn't open, "Continue watching" still has the series.
   */
  async function skipToNext() {
    if (!following || exiting) return;
    const next = following;
    endInCredits();
    await saveProgress(true, "stopped");
    await queueNext();
    playNext(next);
  }

  /**
   * Leaving for another episode where the credits are known: this one is over in them, even at
   * 85%, and is saved as its end, like the real one. The film goes on for a moment, and its own
   * position must not undo that.
   */
  function endInCredits() {
    if (!creditsAt(segments, time, duration)) return;
    attemptLive = false;
    time = duration;
  }

  /**
   * An episode picked in the episodes panel (one back, a few ahead, another season): this one
   * keeps its place, and the picked one starts as "Next episode" would start it (where it was
   * left off, if it was begun).
   */
  async function pickEpisode(v: Video) {
    menu = null;
    if (!request || exiting || v.id === request.videoId) return;
    // Picked at the end: the panel closing is no longer what the end waits for.
    endSeq++;
    endInCredits();
    await saveProgress(true, "stopped");
    await queueNext(v);
    playNext(v);
  }

  function setSpeed(v: number) {
    const was = speed;
    speed = v;
    closeMenu();
    // Shown at once; put back (and told) when the player refused it.
    sendToPlayer(api.playerSet("speed", v), playerFailed, false, () => {
      if (speed === v) speed = was;
    });
    flash("speed", `${v}×`);
  }

  /** Another sound mode, at once. The panel stays open: modes are compared by ear. */
  function setSound(mode: SoundMode) {
    const was = sound;
    if (mode === was) return;
    // A browser loads the film again to take its sound.
    if (inWeb) fetchedAnew();
    const choose = (m: SoundMode) => savePlayerPrefs(soundPatch(m)).catch(() => false);
    choose(mode).then((saved) => {
      // It didn't save: the panel shows the mode from before, and the film goes back to it.
      if (saved || sound === mode) return;
      api.playerSet("sound-mode", sound).catch(() => {});
      flash("info", t("settings.notSaved"), 2500);
    });
    sendToPlayer(api.playerSet("sound-mode", mode), playerFailed, false, () => {
      if (sound === mode) choose(was);
    });
  }

  /** The answer to the question about HDR: for this film, and for the ones to come. */
  function answerHdr(on: boolean) {
    asksHdr = false;
    savePlayerPrefs({ smartHdr: on })
      .catch(() => false)
      .then((saved) => saved || flash("info", t("settings.notSaved"), 2500));
    sendToPlayer(api.playerSet("smart-hdr", on ? "yes" : "no"), playerFailed);
  }

  function stepSpeed(dir: -1 | 1) {
    const i = SPEEDS.findIndex((s) => s >= speed - 0.01);
    const at = i < 0 ? SPEEDS.length - 1 : i;
    setSpeed(SPEEDS[Math.min(SPEEDS.length - 1, Math.max(0, at + dir))]);
  }

  /**
   * Subtitles or audio a step earlier (-1), later (+1), or back in sync (0). Shown at once; put
   * back (and told) when the player refused it. `say`: from a key, so the picture shows the value.
   */
  function shiftDelay(kind: "sub" | "audio", dir: -1 | 0 | 1, say = false) {
    const sub = kind === "sub";
    const before = sub ? subDelay : audioDelay;
    const v = dir === 0 ? 0 : stepDelay(before, dir);
    if (sub) subDelay = v;
    else audioDelay = v;
    sendToPlayer(api.playerSet(sub ? "sub-delay" : "audio-delay", v), playerFailed, true, () => {
      if (sub && subDelay === v) subDelay = before;
      else if (!sub && audioDelay === v) audioDelay = before;
    });
    if (say) flash(sub ? "subtitles" : "volume", t(sub ? "player.delaySubsValue" : "player.delayAudioValue", { value: formatDelay(v, locale()) }));
  }

  /** The chapters come with the length or a moment after it: one question for both. */
  function askSegmentsSoon() {
    clearTimeout(segmentsTimer);
    segmentsTimer = setTimeout(askSegments, 300);
  }

  /**
   * The parts of this source to offer skipping, once its length is known; again when its
   * chapters arrive after that. An answer for an earlier source, or without its chapters, is dropped.
   */
  async function askSegments() {
    if (exiting || !request || duration <= 0 || LIVE_TYPES.has(request.meta.type) || isPlaceholder(duration)) return;
    const ask = `${attempt}|${chapters.length}`;
    if (ask === segmentsAsked) return;
    segmentsAsked = ask;
    const { type } = request.meta;
    const parts = (videoId: string) => api.skipSegments(type, videoId, chapters, duration).catch(() => []);
    const all = parts(request.videoId);
    const show = (list: SkipSegment[]) => {
      if (ask === segmentsAsked && !exiting) segments = list;
    };
    // The chapters alone (no title is named, nobody is asked) don't wait for the community's answer.
    if (chapters.length) show(await parts(""));
    show(await all);
  }

  // What is offered over the picture: not over the "Up next" card (which wins at the end), a
  // menu's choices or the small window.
  const mayOffer = $derived(controls && !upNext && !pip);
  // The part playing now, while its button is worth showing: not in its last second.
  const skippable = $derived(
    mayOffer ? (segments.find((s) => s.kind !== "scene" && time >= s.start && time < s.end - 1) ?? null) : null,
  );
  // In the credits (R-PLAY-18): the next episode, with no countdown, and a scene after them.
  const credits = $derived(mayOffer ? creditsAt(segments, time, duration) : null);
  const scene = $derived(credits && sceneAfter(segments, credits));
  const toScene = $derived(!!skippable && skipTarget(segments, skippable).scene);
  const nextInCredits = $derived(
    credits && offerNext({ segments, time, duration, following, autoNext, dismissed: creditsChosen }) ? following : null,
  );
  const hdrQuestion = $derived(asksHdr && !!hdr?.offer && mayOffer && !nextInCredits && !menu);
  // Its time runs while it is on the picture, not behind a menu.
  $effect(() => {
    if (!hdrQuestion) return;
    const goes = setTimeout(() => (asksHdr = false), ASKS_HDR_MS);
    return () => clearTimeout(goes);
  });
  // The controls are over the film, waiting for data too: what is offered sits above them.
  const barUp = $derived(showUi || status !== "playing" || !!upNext);
  const SKIP_LABEL = { intro: "player.skipIntro", recap: "player.skipRecap", credits: "player.skipCredits" } as const;

  // Openings and recaps go by themselves for whoever asked for it in Settings.
  $effect(() => {
    const now = time;
    if (!autoSkip || !gotPicture || upNext || !segments.length) return;
    const part = skipper.next(segments, now);
    if (part) untrack(() => command("seek", part.end, "absolute"));
  });

  /** To the end of the part playing, or the scene after the credits. Credits that run to the end
   * reach it, as watching would. */
  function skipSegment() {
    const s = skippable;
    if (!s) return;
    command("seek", skipTarget(segments, s).to, "absolute");
    poke();
  }

  /** Android's picture-in-picture, from the bar's button (leaving the app enters it by itself). */
  function enterPip() {
    menu = null;
    sendToPlayer(api.playerSet("pip", true), playerFailed);
  }

  /** C: subtitles off, or back on with the last track used (else the first one). */
  function toggleSubs() {
    const on = subTracks.find((tr) => tr.selected);
    if (on) {
      selectTrack("sid", "no");
      flash("subtitles", t("player.subsOff"));
      return;
    }
    const pick = subTracks.find((tr) => tr.id === lastSub) ?? subTracks[0];
    if (!pick) {
      flash("subtitles", t("player.noTracks"));
      return;
    }
    selectTrack("sid", pick.id);
    flash("subtitles", trackLabel(pick, locale(), t("player.subtitle", { n: pick.id })));
  }

  /** Double click on the picture: full screen. Not on a control (two quick +10 s clicks). */
  function onDoubleClick(e: MouseEvent) {
    if ((e.target as Element | null)?.closest?.("button, input, [role=slider], .menu, .up-next, .bottom, .top, .notice")) return;
    toggleFullscreen();
  }

  /**
   * Mouse wheel over the picture: 5% per notch (a menu's own list still scrolls). With Ctrl it
   * is the size of the interface, not the volume (the window's in the app, a browser's own).
   */
  const wheel = wheelNotches();
  function onWheel(e: WheelEvent) {
    if (e.ctrlKey || (e.target as Element | null)?.closest?.(".menu")) return;
    poke();
    const notches = wheel(e);
    if (notches) changeVolume(-notches * 5);
  }

  /**
   * Turned up, a muted film is heard again, as in any player; turned down it stays silent. A
   * browser that muted it by itself takes the sound back only from a click or a key, and pauses the
   * film otherwise (a phone's has its own button for that).
   */
  function hearAgain(up: boolean) {
    const touched = navigator.userActivation;
    if (!up || !muted || (inWeb && touched && !(touchPlayer ? touched.isActive : touched.hasBeenActive))) return;
    // Ahead of the player's own report, or the next notch of the wheel would mute it again.
    muted = engine.muted = false;
    sendToPlayer(api.playerCommand("cycle", "mute"), playerFailed, true, () => (muted = engine.muted = true));
  }
  const flashVolume = (v: number) => flash(v === 0 || muted ? "mute" : "volume", `${v}%`);

  function changeVolume(delta: number) {
    hearAgain(delta > 0);
    const v = Math.min(MAX_VOLUME, Math.max(0, volume + delta));
    // Ahead of the player's own report, so quick steps add up instead of repeating one value;
    // a step that didn't land is taken back (unless a newer one moved it on).
    const before = volume;
    volume = engine.volume = v;
    sendToPlayer(api.playerSet("volume", v), playerFailed, true, () => {
      if (volume === v) volume = engine.volume = before;
    });
    flashVolume(v);
  }

  /** Where to go on from, in a film left there; nowhere in one that was over (R-LIB-3). */
  const placeIn = (p: Progress | null) => (p && p.durationSecs > 0 && p.positionSecs / p.durationSecs < FINISHED ? p.positionSecs : undefined);

  /** How long the first source may wait for what other devices did. */
  const SYNC_WAIT_MS = 1500;
  /** How long the window, asked to close, waits for the player to stop. */
  const LAST_STOP_MS = 2000;
  /**
   * What this device doesn't know yet of a film watched further on another one (R-LIB-2): opened at
   * the older place, its first save would go over the newer one on every device. Without an account
   * it says so at once. What came is read even when the sync isn't over: it brings before it sends.
   */
  const newsOfOthers = () =>
    Promise.race([api.syncNow().catch(() => {}), new Promise((r) => setTimeout(r, SYNC_WAIT_MS))]);

  let exiting = false;
  async function exit() {
    if (exiting) return;
    exiting = true;
    stopClocks();
    await saveProgress(true, "stopped");
    await api.playerStop().catch(() => {});
    // Left during the credits: the next episode waits in "Continue watching". Not awaited:
    // looking it up can take a moment and Back must not wait for it.
    queueNext();
    await leaveFull();
    history.length > 1 ? history.back() : goto("/");
  }

  /** Leave for the title page (sources list), e.g. when every link failed. */
  async function otherSource() {
    if (!request || exiting) return;
    const videoId = request.video ? request.videoId : undefined;
    await leaveFor(() => toSources(videoId));
  }

  /** The list of sources of the film, or of episode `videoId`: on the title's page behind this one
   * (a second copy of it would take a second Back), else on one in place of the player. */
  function toSources(videoId?: string) {
    if (!request) return;
    if (!fromTitle) return void goto(sourcesPage(request.meta.type, request.meta.id, videoId), { replace: true });
    // Gone back already (the system's Back while the player was closing): once is enough.
    if (!location.pathname.startsWith("/player")) return;
    askForSources(fromTitle, videoId);
    history.back();
  }

  /** Leave for another page (`go`): the player is not a page to come back to. */
  async function leaveFor(go: () => unknown) {
    exiting = true;
    stopClocks();
    await saveProgress(true, "stopped");
    await api.playerStop().catch(() => {});
    await leaveFull();
    go();
  }

  /** A change the player didn't take, told on the picture (longer than a volume tick's). */
  function playerFailed(e: unknown) {
    flash("info", String(e).includes("player_busy") ? errorText(e) : t("player.changeFailed"), 2500);
  }
  const command = (...args: (string | number)[]) => {
    if (args[0] === "seek") {
      if (kept) return;
      // Where the film starts is somebody's word now, not a place the source ignored.
      playedFrom ??= resumeAt ?? null;
      stalled.moved();
      run.jumped();
      smartBuffer.jumped();
    }
    sendToPlayer(api.playerCommand(...args), playerFailed);
  };
  /** The person's choice has the player drop what it loaded and fetch it again (mpv, for another
   * track): that wait is no more the connection's doing than a jump's. One that was there before
   * stays whose it was. */
  function fetchedAnew() {
    if (status === "buffering") return;
    run.jumped();
    smartBuffer.jumped();
  }
  /** Another source is on its way to go on with the film. */
  const changing = () => (holding || !!kept) && (status === "opening" || (status === "buffering" && !gotPicture));
  /** Not before the first picture: a film paused while it loads never shows one, and the wait for
   * it would end up blaming the source. */
  const togglePause = () => {
    // Between two sources there is only a picture, of a file that is over with: this is for the
    // one that comes.
    if (changing()) {
      stayPaused = !stayPaused;
      return;
    }
    stayPaused = false;
    if (gotPicture || paused) command("cycle", "pause");
  };
  const seek = (secs: number) => command("seek", secs, "relative");

  // The system's own controls over the film. In a browser: lock screen, media keys, headphones,
  // the picture-in-picture window. In the Windows app: media keys, headphones, Windows' media
  // panel (apps/desktop `media.rs`). Android's work without this page, which sleeps while the
  // film is in the small window (PlayerPlugin.kt): it only learns what is playing.
  const nowPlaying = $derived.by(() => {
    if (!request) return null;
    const code = [episodeCode, episodeTitle].filter(Boolean).join(" · ");
    return code ? { title: code, show: shownName } : { title: shownName };
  });
  const systemControls: Controls = {
    play: () => (changing() ? stayPaused : paused) && togglePause(),
    pause: () => (changing() ? stayPaused : paused) || togglePause(),
    seekbackward: ({ seekOffset }) => seek(-(seekOffset ?? step)),
    seekforward: ({ seekOffset }) => seek(seekOffset ?? step),
    seekto: ({ seekTime }) => seekTime !== undefined && command("seek", seekTime, "absolute"),
    nexttrack: () => skipToNext(),
  };
  $effect(() => {
    if (!inWeb || !nowPlaying) return;
    return showToSystem({ ...nowPlaying, poster: request?.meta.poster }, { ...systemControls, nexttrack: following ? skipToNext : null });
  });
  $effect(() => {
    if (isAndroid && nowPlaying) api.playerSet("now-playing", JSON.stringify(nowPlaying)).catch(() => {});
  });
  $effect(() => {
    if (!isDesktopApp || !nowPlaying) return;
    // No source works: nothing is playing, and the keys are another app's again.
    const now = status === "error" ? null : { show: null, ...nowPlaying, poster: request?.meta.poster ?? null, next: !!following, paused };
    api.mediaControls(now).catch(() => {});
  });
  $effect(() => {
    if (!isDesktopApp || !request) return;
    const unlisten = listen<MediaSessionAction>("media-control", ({ payload: action }) => systemControls[action]?.({ action }));
    return () => {
      unlisten.then((f) => f(), () => {});
      api.mediaControls(null).catch(() => {});
    };
  });
  async function toggleFullscreen() {
    try {
      const next = !(await isFull());
      await setFull(next);
      fullscreen = next;
    } catch (e) {
      playerFailed(e);
    }
  }
  /** Where the volume was when the slider was taken: past 100% is another drag, as on a phone, or another key. */
  let volumeHeld = 100;
  function setVolume(e: Event) {
    const slider = e.currentTarget as HTMLInputElement;
    const v = Math.min(Number(slider.value), dragCeiling(volumeHeld, MAX_VOLUME));
    slider.value = String(v);
    hearAgain(v > volume);
    // The slider moved itself: one that didn't land goes back to what the player has.
    sendToPlayer(api.playerSet("volume", v), playerFailed, true, () => (slider.value = String(volume)));
    flashVolume(v);
  }
  const audioLabels = $derived(numbered(audioTracks.map((tr) => trackLabel(tr, locale(), t("player.track", { n: tr.id })))));
  const subLabels = $derived(numbered(subTracks.map((tr) => trackLabel(tr, locale(), t("player.subtitle", { n: tr.id })))));
  /** A long list opens at the one that is on. */
  function atChosen(list: HTMLElement) {
    const on = list.querySelector<HTMLElement>('[aria-checked="true"]');
    if (!on) return;
    const top = on.getBoundingClientRect().top - list.getBoundingClientRect().top;
    // One in sight from the start leaves the list there, with "Off" on top.
    if (top + on.offsetHeight > list.clientHeight) list.scrollTop = top - (list.clientHeight - on.offsetHeight) / 2;
  }
  function selectTrack(kind: "aid" | "sid", id: number | "no") {
    if (id !== "no") fetchedAnew();
    sendToPlayer(api.playerSet(kind, String(id)), playerFailed);
    const picked = kind === "aid" && audioTracks.find((tr) => tr.id === id);
    if (picked) dub.pick(attempt, picked);
    // An audio is checked by ear, and the subtitles beside it may be next: only they close it.
    if (kind === "sid") closeMenu();
    // Like Netflix: the profile's next titles start the way it left subtitles (off, or on in
    // that language) instead of switching them back on by themselves.
    if (kind === "sid") {
      if (id !== "no") lastSub = id;
      const lang = id === "no" ? null : (subTracks.find((tr) => tr.id === id)?.lang ?? "");
      api.rememberSubtitles(lang).catch(() => {});
    }
  }

  // ---- phone gestures ------------------------------------------------------------
  // Tap: show/hide controls. Double tap: left third back, right third forward, middle pause.
  // Vertical drag: left half brightness, right half volume.
  let lastTap = 0;
  let tapTimer: ReturnType<typeof setTimeout> | undefined;
  let drag: { x: number; y: number; left: boolean; base: number; moved: boolean; edge: boolean } | null = null;
  /** A drag from this close to the top or the bottom (px) pulls the phone's own bars in; the page
   * gets the same touch. */
  const EDGE = 32;
  let brightness = 0.5;
  let hint = $state<{ icon: string; text: string } | null>(null);
  let hintTimer: ReturnType<typeof setTimeout> | undefined;
  function flash(icon: string, text: string, ms = 700) {
    hint = { icon, text };
    clearTimeout(hintTimer);
    hintTimer = setTimeout(() => (hint = null), ms);
  }
  function touchDown(e: PointerEvent) {
    const left = e.clientX < innerWidth / 2;
    const edge = e.clientY < EDGE || e.clientY > innerHeight - EDGE;
    drag = { x: e.clientX, y: e.clientY, left, base: left ? brightness : volume, moved: false, edge };
  }
  function touchMove(e: PointerEvent) {
    if (!drag) return;
    const dy = drag.y - e.clientY;
    if (!drag.moved && (Math.abs(dy) < 14 || Math.abs(e.clientX - drag.x) > Math.abs(dy))) return;
    drag.moved = true;
    // A page can't change the screen's brightness, nor an iPhone's volume: that half does nothing there.
    if (drag.edge || (drag.left ? inWeb : filmVolume.fixed && !soundTaken())) return;
    const delta = dy / (innerHeight * 0.6);
    if (drag.left) {
      brightness = Math.min(1, Math.max(0.02, drag.base + delta));
      sendToPlayer(api.playerSet("brightness", brightness.toFixed(2)), playerFailed, true);
      flash("sun", `${Math.round(brightness * 100)}%`);
    } else {
      const v = Math.round(Math.min(dragCeiling(drag.base, MAX_VOLUME), Math.max(0, drag.base + delta * 100)));
      hearAgain(delta > 0);
      // Not ahead of the player here: its own report moves the slider once a step lands.
      sendToPlayer(api.playerSet("volume", v), playerFailed, true);
      flashVolume(v);
    }
  }
  function touchUp(e: PointerEvent) {
    const was = drag;
    drag = null;
    if (!was || was.moved || status === "error") return;
    // The tap that closed a menu does nothing else.
    if (swallowClick) {
      swallowClick = false;
      return;
    }
    const now = Date.now();
    if (now - lastTap < 280) {
      clearTimeout(tapTimer);
      lastTap = 0;
      const x = e.clientX / innerWidth;
      if (x < 0.35) {
        seek(-step);
        flash("rewind", `-${step}s`);
      } else if (x > 0.65) {
        seek(step);
        flash("forward", `+${step}s`);
      } else togglePause();
      poke();
      return;
    }
    lastTap = now;
    tapTimer = setTimeout(() => {
      if (showUi) {
        clearTimeout(hideTimer);
        showUi = false;
        menu = null;
      } else poke();
    }, 280);
  }

  function onKey(e: KeyboardEvent) {
    poke();
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    // A focused slider would also move by itself; the player shortcut is the one that counts.
    if (e.target instanceof HTMLInputElement && e.key.startsWith("Arrow")) e.preventDefault();
    const action = playerKeyAction(e, {
      step,
      duration,
      menuOpen: !!menu,
      cardOpen: !!nextInCredits || !!upNext || hdrQuestion,
      fullscreen,
      onButton: e.target instanceof HTMLButtonElement,
      f11: isDesktopApp,
    });
    switch (action?.kind) {
      case "toggle":
        e.preventDefault();
        togglePause();
        break;
      case "seek":
        seek(action.by);
        break;
      case "jump":
        command("seek", Math.round(action.fraction * 100), "absolute-percent");
        break;
      case "volume":
        e.preventDefault();
        changeVolume(action.by);
        break;
      case "mute":
        command("cycle", "mute");
        flash(muted ? "volume" : "mute", muted ? `${volume}%` : t("player.mute"));
        break;
      case "subtitles":
        toggleSubs();
        break;
      case "speed":
        stepSpeed(action.by);
        break;
      case "skip":
        if (skippable) {
          e.preventDefault();
          skipSegment();
        }
        break;
      case "subDelay":
        shiftDelay("sub", action.by, true);
        break;
      case "nextEpisode":
        skipToNext();
        break;
      case "fullscreen":
        toggleFullscreen();
        break;
      case "diagnostics":
        showDiagnostics(!diagnosing);
        break;
      case "closeMenu":
        stepBack();
        break;
      case "closeCard":
        closeCard();
        break;
      case "back":
        exit();
        break;
    }
  }

  /**
   * The Windows app's page was reloaded in the middle of a film (nothing in the app asks for it,
   * a WebView still can): the film would go on out of sight, and the window refuse to close.
   */
  function endWhatWasOn(win: Window) {
    answerClosing(win);
    api.playerStop().catch(() => {});
    api.discordPresence(null).catch(() => {});
    api.mediaControls(null).catch(() => {});
    hideVideo();
    win.isFullscreen().then((full) => (full ? win.setFullscreen(false) : undefined)).catch(() => {});
  }

  $effect(() => {
    if (!request) {
      if (win && !isAndroid) endWhatWasOn(win);
      // In this page's place: Back would come here again and be sent away again.
      goto("/", { replace: true });
      return;
    }
    const unlisten = listen<PlayerEvent>("player", (e) => onEvent(e.payload));
    // Closing the window (X, Alt+F4) mid-playback still records the exact position. Then the player
    // stops: mpv crashes if the window it draws in goes while it opens a film, and with it goes all
    // that Tutio does after its window (what is left to sync, an update to install).
    const unclose =
      win && !isAndroid
        ? saveBeforeClosing(win, async () => {
            await Promise.all([saveProgress(true, "stopped"), tellRun()]);
            await Promise.race([api.playerStop().catch(() => {}), new Promise((r) => setTimeout(r, LAST_STOP_MS))]);
          })
        : undefined;
    // A browser's tab waits for nobody: the place is saved as it goes out of sight (a phone may
    // end it there), and as it closes, sent too, if there is still time.
    const hiding = () => {
      if (document.hidden) saveProgress(true);
    };
    const closing = () => {
      saveProgress(true, "stopped");
      api.syncNow().catch(() => {});
      void tellRun();
    };
    // The worker goes with the tab: without this moment (60 ms were enough) it never got to the
    // save. A listener of its own, because what `closing` asked for leaves once that one is over.
    const lastMoment = () => {
      const until = performance.now() + 100;
      while (performance.now() < until);
    };
    if (isAndroid) document.addEventListener("visibilitychange", onSight);
    if (inWeb) {
      document.addEventListener("visibilitychange", hiding);
      addEventListener("pagehide", closing);
      addEventListener("pagehide", lastMoment);
    }
    // Android's Back button, like Esc: an open menu goes first (a step at a time), the "up next"
    // card goes away, at the end or over the credits (the film stays), and only then is the
    // player left. While this listens, the app no longer goes back by itself, so it must be
    // removed when the page goes.
    const unback = inTauri && isAndroid
      ? onBackButtonPress(() => {
          if (menu) stepBack();
          else if (upNext || nextInCredits) closeCard();
          else exit();
        }).catch(() => null)
      : Promise.resolve(null);
    const statsTimer = setInterval(async () => {
      if (exiting) return;
      if (!current || !isTorrent(current)) {
        peers = null;
        torrentDone = false;
        return;
      }
      const mine = attempt;
      const live = await api.torrentStats().catch(() => null);
      if (exiting || mine !== attempt) return;
      torrentDone = live?.done === true;
      peers = live ? t("player.peersStats", { peers: live.peers, speed: live.speed }) : null;
      // Nobody to download from: after 15 s with no peer at all (and no picture yet) the next
      // link is tried instead of waiting out the whole minute. Counted once the torrent is
      // open: before its metadata arrives the engine has nothing to report.
      if (live && !gotPicture && attemptLive && automatic && !offScreen()) {
        if (live.peers > 0) peerlessSince = null;
        else if (peerlessSince === null) peerlessSince = Date.now();
        else if (Date.now() - peerlessSince > 15_000) failed(t("player.noPeers"));
      }
    }, 2000);

    (async () => {
      const { meta, videoId } = request;
      const resumes = !request.fromStart && !LIVE_TYPES.has(meta.type);
      const news = resumes ? newsOfOthers() : Promise.resolve();
      if (request.video)
        before = news
          .then(() => Promise.all([api.watchedFor(meta.id), api.continueWatching()]))
          .then(
            ([seen, rows]) => ({ seen: new Set(seen), waiting: rows.find((r) => r.metaId === meta.id)?.videoId ?? null }),
            () => ({ seen: new Set(), waiting: null }),
          );
      const [prefs, saved] = await Promise.all([
        loadPlayerPrefs(),
        api.progress(videoId).catch(() => null),
      ]);
      if (exiting) return;
      if (resumes) {
        resumeAt = placeIn(saved);
        const known = saved?.updatedAt ?? 0;
        latest = news.then(() => api.progress(videoId)).then((p) => (p && p.updatedAt > known ? p : null), () => null);
      }
      automatic = prefs.sourceMode !== "manual";
      step = [5, 10, 15, 30].includes(prefs.seekStep ?? 0) ? (prefs.seekStep as number) : 10;
      autoNext = prefs.autoNext !== false;
      autoSkip = prefs.autoSkip === true;
      dub.region = wantedRegion(prefs.audioLangs, locale());
      fullscreen = await isFull().catch(() => false);
      if (exiting) return;
      if (inTauri && (prefs.startFullscreen || isAndroid) && !fullscreen) {
        await setFull(true).catch(() => {});
        fullscreen = true;
        // Back was pressed while the window was going fullscreen.
        if (exiting) {
          await setFull(false).catch(() => {});
          return;
        }
      }
      if (request.video)
        nextVideo()
          .then((v) => {
            if (!exiting) following = nextToPlay(v);
          })
          .catch(() => {});
      // The title's length, to tell a debrid service's "downloading…" clip from it.
      api
        .meta(request.meta.type, request.meta.id)
        .then((m) => {
          if (exiting) return;
          runtimeMins = runtimeMinutes(m.runtime);
          seasonless = !hasSeasons(m.videos ?? []);
          // Not for a film, which some add-ons list among its own videos.
          const own = request.video && m.videos?.find((v) => v.id === request.videoId);
          if (own) {
            episode = { ...own, title: own.title || request.video?.title };
            tellDiscord();
          }
          // The length may have come first and been judged without the runtime.
          if (attemptLive && isPlaceholder(duration)) failed(t("player.placeholder"), { clip: true });
          else settleCredit();
        })
        .catch(() => {});
      failover.restart(request.ready ? [request.ready] : picked());
      next();
    })();
    poke();

    return () => {
      // Left without the back button (mouse back key, Alt+←): still save, stop and restore.
      if (!exiting) {
        saveProgress(true, "stopped");
        queueNext();
        api.playerStop().catch(() => {});
        leaveFull();
      }
      exiting = true;
      document.removeEventListener("visibilitychange", onSight);
      document.removeEventListener("visibilitychange", hiding);
      removeEventListener("pagehide", closing);
      removeEventListener("pagehide", lastMoment);
      tellDiscord();
      stopClocks();
      hideVideo();
      clearInterval(statsTimer);
      callOffUpNext();
      clearTimeout(hideTimer);
      clearTimeout(tapTimer);
      clearTimeout(hintTimer);
      clearTimeout(segmentsTimer);
      clearTimeout(quietTimer);
      // The engine outlives the page: a title started from a menu must not inherit 1.5×.
      if (speed !== 1) api.playerSet("speed", 1).catch(() => {});
      // Nor this file's sync.
      if (subDelay !== 0) api.playerSet("sub-delay", 0).catch(() => {});
      if (audioDelay !== 0) api.playerSet("audio-delay", 0).catch(() => {});
      unlisten.then((f) => f(), () => {});
      unclose?.();
      unback.then((l) => l?.unregister()).catch(() => {});
    };
  });
</script>

<svelte:head><title>{shownName ? `${shownName} | Tutio` : "Tutio"}</title></svelte:head>

<!-- Sync at the foot of a column of the audio and subtitles panel: −, the delay, +, and back to
     0. Each tap leaves the panel open (several are usually needed). -->
{#snippet delayStepper(kind: "sub" | "audio", value: number)}
  {@const sub = kind === "sub"}
  <div class="sync" role="none">
    <p class="col-head" role="none">{t(sub ? "player.delaySubs" : "player.delayAudio")}</p>
    <div class="stepper" role="none">
      <button role="menuitem" onclick={() => shiftDelay(kind, -1)} aria-label={t(sub ? "player.delaySubsEarlier" : "player.delayAudioEarlier")} title={t(sub ? "player.delaySubsEarlier" : "player.delayAudioEarlier")}>
        <Icon name="minus" size={16} />
      </button>
      <span class="delay" class:shifted={value !== 0} aria-live="polite">{formatDelay(value, locale())}</span>
      <button role="menuitem" onclick={() => shiftDelay(kind, 1)} aria-label={t(sub ? "player.delaySubsLater" : "player.delayAudioLater")} title={t(sub ? "player.delaySubsLater" : "player.delayAudioLater")}>
        <Icon name="plus" size={16} />
      </button>
      <button role="menuitem" class="reset" disabled={value === 0} onclick={() => shiftDelay(kind, 0)} aria-label={t("player.delayReset")} title={t("player.delayReset")}>
        <Icon name="restart" size={16} />
      </button>
    </div>
  </div>
{/snippet}

<!-- What the next episode's button does: in manual mode its source is picked first. -->
{#snippet nextWord()}
  {#if automatic}<Icon name="play" size={16} fill />{t("player.playNow")}{:else}<Icon name="sources" size={16} />{t("player.pickSource")}{/if}
{/snippet}

<!-- The audio and subtitles, side by side. -->
{#snippet trackColumns()}
  <!-- A browser never says which audio a file has: no column that could only say "none". -->
  {#if !inWeb || audioTracks.length || soundOffered}
  <div class="col" role="none">
    {#if !inWeb || audioTracks.length}
      <div role="group" aria-labelledby="menu-audio">
        <p class="col-head" id="menu-audio" role="none">{t("player.audio")}</p>
        {#each audioTracks as tr, i (tr.id)}
          <button role="menuitemradio" aria-checked={!!tr.selected} onclick={() => selectTrack("aid", tr.id)}>
            <span class="tick"><Icon name="check" size={16} /></span>{audioLabels[i]}
          </button>
        {:else}
          <p class="empty" role="none">{t("player.noTracks")}</p>
        {/each}
      </div>
    {/if}
    {#if soundOffered}
      <div class="sync" role="group" aria-labelledby="menu-sound">
        <p class="col-head" id="menu-sound" role="none">{t("sound.title")}</p>
        {#each SOUND_MODES as [mode, name, hint] (mode)}
          <button role="menuitemradio" aria-checked={sound === mode} title={t(hint)} onclick={() => setSound(mode)}>
            <span class="tick"><Icon name="check" size={16} /></span>{t(name)}
          </button>
        {/each}
      </div>
    {/if}
    {#if audioDelayOffered && audioTracks.length}
      {@render delayStepper("audio", audioDelay)}
    {/if}
  </div>
  {/if}
  <div class="col subs" role="group" aria-labelledby="menu-subs">
    <p class="col-head" id="menu-subs" role="none">{t("player.subtitles")}</p>
    <div class="list" role="none" {@attach atChosen}>
      <button role="menuitemradio" aria-checked={!subsOn} onclick={() => selectTrack("sid", "no")}>
        <span class="tick"><Icon name="check" size={16} /></span>{t("player.subsOff")}
      </button>
      {#each subTracks as tr, i (tr.id)}
        <button role="menuitemradio" aria-checked={!!tr.selected} onclick={() => selectTrack("sid", tr.id)}>
          <span class="tick"><Icon name="check" size={16} /></span>{subLabels[i]}
        </button>
      {/each}
    </div>
    {#if subsOn}
      {@render delayStepper("sub", subDelay)}
    {/if}
  </div>
{/snippet}

<svelte:window onkeydown={onKey} onpointerdowncapture={onPointerDown} onpointerup={onPointerUp} onpointercancel={onPointerUp} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="player"
  class:mobile={touchPlayer}
  class:pip
  class:hide-cursor={!showUi}
  onmousedown={onMouseDown}
  onmousemove={touchPlayer ? undefined : poke}
  ondblclick={touchPlayer ? undefined : onDoubleClick}
  onwheel={touchPlayer ? undefined : onWheel}
>
  <!-- Until the first picture, the title's artwork stands in for the video (never over it). -->
  {#if !videoVisible && request?.meta.background}
    <div class="backdrop" style:background-image="url({JSON.stringify(request.meta.background)})" aria-hidden="true"></div>
  {/if}
  {#if touchPlayer}
    <!-- Gesture surface under the controls: taps, double taps and vertical drags. -->
    <div class="gestures" onpointerdown={touchDown} onpointermove={touchMove} onpointerup={touchUp} onpointercancel={() => (drag = null)}></div>
  {/if}
  {#if diagnosing}
    <PlaybackDiagnostics source={[sourceLabel, peers].filter(Boolean).join(" · ")} sound={soundNow} say={flash} onclose={() => showDiagnostics(false)} />
  {/if}
  {#if hint}<div class="hint" role="status"><Icon name={hint.icon} size={20} /><span>{hint.text}</span></div>{/if}
  <div class="ui" class:visible={barUp}>
    {#if !fullscreen && !touchPlayer}<TitleBar bare />{/if}

    <div class="top">
      <button class="ctl" onclick={exit} aria-label={t("common.back")}><Icon name="back" size={22} /></button>
      {#if request}
        <div class="heading">
          <h1 class="show">{shownName}</h1>
          {#if episodeCode || episodeTitle}
            <p class="episode">
              {#if episodeCode}<span class="code">{episodeCode}</span>{/if}
              {#if episodeTitle}<span class="ep-title">{episodeTitle}</span>{/if}
            </p>
          {/if}
        </div>
      {/if}
      <!-- Opposite Back, not in the bar below: a phone's bar is already full. -->
      {#if controls && request && cast}
        <div class="menu-wrap cast">
          <button class="ctl tip-end tip-below" onclick={(e) => toggleMenu("cast", e)} aria-label={t("detail.cast")} data-tip={t("detail.cast")} aria-haspopup="dialog" aria-expanded={menu === "cast"}>
            <Icon name="people" />
          </button>
          {#if menu === "cast"}
            <CastPanel {cast} title={request.meta} onclose={closeMenu} bind:this={panel} />
          {/if}
        </div>
      {/if}
    </div>

    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="center" onclick={onSurfaceClick}>
      {#if status === "error"}
        <div class="notice" class:over={videoVisible} role="alert">
          <span class="notice-icon"><Icon name="info" size={26} /></span>
          <p>{!offline ? message : net.online ? t("net.cutOff") : t("net.offlineWatch")}</p>
          {#if inWeb && !offline && !unanswered}
            <!-- The browser was offered only what it plays: the rest is in the apps. -->
            <p class="stats">
              {t("web.onlyInApp")}
              <a href="https://tutio.online/" target="_blank" rel="noopener noreferrer">{t("web.getApp")}</a>
            </p>
          {/if}
          <div class="err-actions">
            {#if offline}
              <button class="btn primary" onclick={tryAgain}>{t("common.retry")}</button>
            {:else}
              <!-- What is likeliest to help comes first. -->
              {#if !request}
                <button class="btn" onclick={exit}>{t("common.back")}</button>
              {:else if !unanswered && (!noLinks || camsHidden)}
                <button class="btn" class:primary={!noLinks} onclick={otherSource}>{t("player.otherSource")}</button>
              {/if}
              {#if request && !noLinks}
                <button class="btn" class:primary={unanswered} onclick={tryAgain}>{t("common.retry")}</button>
              {/if}
              {#if request && (noLinks || unanswered)}
                <button class="btn" class:primary={noLinks} onclick={() => leaveFor(() => goto("/addons", { replace: true }))}>{t("detail.manageAddons")}</button>
              {/if}
              {#if request && !automatic}
                <button class="btn" onclick={tryAutomatically}>{t("player.tryAuto")}</button>
              {/if}
            {/if}
          </div>
        </div>
      {:else if !videoVisible || ((status === "opening" || (!gotPicture && net.online)) && !quiet)}
        <div class="notice" class:over={videoVisible}>
          <span class="spinner" aria-hidden="true"></span>
          <p role="status">{message}</p>
          {#if peers}<p class="stats">{peers}</p>{/if}
          {#if request}
            <button class="link" onclick={otherSource}>{t("player.otherSource")}</button>
          {/if}
        </div>
      {:else if status === "buffering" && !net.online}
        <div class="notice over">
          <span class="spinner" aria-hidden="true"></span>
          <p role="status">{t("net.offlineWait")}</p>
        </div>
      {:else if status === "buffering" && stuck}
        <!-- Manual mode: never changed by itself, only offered. The button is part of the news. -->
        <div class="notice over" role="status">
          <span class="spinner" aria-hidden="true"></span>
          <p>{t("player.stalled")}</p>
          <button class="btn" onclick={findAnother}>{t("player.tryAuto")}</button>
        </div>
      {:else if status === "buffering" && filling}
        <div class="notice over">
          <span class="spinner" aria-hidden="true"></span>
          <p role="status">{t("player.filling")}</p>
        </div>
      {:else if status === "buffering" || status === "opening"}
        <div class="waits" role="status" aria-label={message}><span class="spinner" aria-hidden="true"></span></div>
      {:else if touchPlayer && controls && !menu}
        <!-- Phone: the main controls sit in the middle, under the thumb. -->
        <div class="transport">
          <button class="ctl big" onclick={() => seek(-step)} aria-label={t("player.rewindN", { n: step })}><Icon name="rewind" size={26} /></button>
          <button class="ctl huge" onclick={togglePause} aria-label={paused ? t("player.play") : t("player.pause")}>
            <Icon name={paused ? "play" : "pause"} size={34} fill />
          </button>
          <button class="ctl big" onclick={() => seek(step)} aria-label={t("player.forwardN", { n: step })}><Icon name="forward" size={26} /></button>
        </div>
      {/if}
    </div>

    {#if upNext}
      <div class="up-next" role="dialog" aria-label={t("player.upNext")}>
        {#if upNext.video.thumbnail && !thumbFailed}<img class="up-thumb" src={upNext.video.thumbnail} alt="" onerror={() => (thumbFailed = true)} />{/if}
        <div class="up-text">
          <small>{upNext.secs === null ? t("player.upNext") : t("player.upNextIn", { n: upNext.secs })}</small>
          <b>
            <span class="code">{epCode(upNext.video)}</span>
            {#if upNext.video.title}<span class="ep-title">{upNext.video.title}</span>{/if}
          </b>
          <div class="up-actions">
            <button class="btn primary small" class:countdown={upNext.secs !== null} style:--left={(upNext.secs ?? 0) / 8} onclick={() => upNext && playNext(upNext.video)}>
              {@render nextWord()}
            </button>
            <button class="btn small" onclick={cancelUpNext}>{t("player.stopHere")}</button>
          </div>
        </div>
      </div>
    {/if}

    {#if controls}
      <div class="bottom">
        <Seekbar time={kept?.time ?? time} duration={kept?.duration ?? duration} locked={!!kept} {paused} {buffered} parts={segments} {chapters} onseek={(s) => command("seek", s, "absolute")} />
        <div class="bar">
          {#if !touchPlayer}
            <button class="ctl play" onclick={togglePause} aria-label={paused ? t("player.play") : t("player.pause")} data-tip={paused ? t("player.play") : t("player.pause")}>
              <Icon name={paused ? "play" : "pause"} size={26} fill />
            </button>
            <button class="ctl" onclick={() => seek(-step)} aria-label={t("player.rewindN", { n: step })} data-tip={t("player.rewindN", { n: step })}><Icon name="rewind" /></button>
            <button class="ctl" onclick={() => seek(step)} aria-label={t("player.forwardN", { n: step })} data-tip={t("player.forwardN", { n: step })}><Icon name="forward" /></button>
            <div class="vol">
              <button
                class="ctl"
                onclick={() => command("cycle", "mute")}
                aria-label={muted ? t("player.unmute") : t("player.mute")}
                data-tip={muted ? t("player.unmute") : t("player.mute")}
              >
                <Icon name={muted || volume === 0 ? "mute" : "volume"} />
              </button>
              <input
                type="range"
                min="0"
                max={MAX_VOLUME}
                value={volume}
                style:--fill="{(Math.min(volume, MAX_VOLUME) / MAX_VOLUME) * 100}%"
                onpointerdown={() => (volumeHeld = volume)}
                onkeydown={() => (volumeHeld = volume)}
                oninput={setVolume}
                aria-label={t("player.volume")}
                aria-valuetext="{volume}%"
              />
            </div>
          {/if}
          <button class="ctl source" onclick={otherSource} aria-label={sourceLabel ? `${t("player.otherSource")}: ${sourceLabel}` : t("player.otherSource")} data-tip={t("player.otherSource")}>
            <Icon name="sources" />
            {#if sourceLabel}<span>{sourceLabel}</span>{/if}
          </button>
          {#if hdr}
            {@const how = t(hdrShown(hdr), nitsOf(hdr.screen))}
            <!-- A button, so that the keyboard and a finger get to the reason too. -->
            <button class="ctl hdr" class:adapted={!hdr.shown} onclick={() => flash("info", how, 4000)} aria-label="{hdrName(hdr)}: {how}" data-tip={how}>{hdrName(hdr)}</button>
          {/if}
          {#if peers}<p class="peers">{peers}</p>{/if}
          <div class="spacer"></div>
          {#if following && !upNext && !nextInCredits}
            <button class="pill" onclick={skipToNext} aria-label={t("player.nextEpisode")} title={seasonless ? t("detail.watchEpisodeOnly", { n: following.episode ?? "" }) : t("detail.watchEpisode", { s: following.season ?? 0, e: following.episode ?? 0 })}>
              <Icon name="next" size={18} /><span>{t("player.nextEpisode")}</span>
            </button>
          {/if}
          {#if request?.video}
            <div class="menu-wrap">
              <button class="ctl" onclick={(e) => toggleMenu("episodes", e)} aria-label={t("detail.episodes")} data-tip={t("detail.episodes")} aria-haspopup="dialog" aria-expanded={menu === "episodes"}>
                <Icon name="episodes" />
              </button>
              {#if menu === "episodes"}
                <EpisodesPanel type={request.meta.type} metaId={request.meta.id} current={request.videoId} onpick={pickEpisode} onclose={closeMenu} bind:this={panel} />
              {/if}
            </div>
          {/if}
          <div class="menu-wrap">
            <button class="ctl" class:on={subsOn} onclick={(e) => toggleMenu("tracks", e)} aria-label={t("player.audioSubs")} data-tip={t("player.audioSubs")} aria-haspopup={layout.mobile ? "dialog" : "menu"} aria-expanded={menu === "tracks"}>
              <Icon name="subtitles" />
            </button>
            {#if menu === "tracks"}
              {#if layout.mobile}
                <!-- A sheet, as the episodes' and the cast's: a popover showed half of it. -->
                <PlayerPanel label={t("player.audioSubs")} wide onclose={closeMenu} back={() => false} keys={otherColumn}>
                  {#snippet header()}<h2 class="sheet-name">{t("player.audioSubs")}</h2>{/snippet}
                  <div class="choices tracks sheet" role="menu" aria-label={t("player.audioSubs")} tabindex="-1" use:focusIn>{@render trackColumns()}</div>
                </PlayerPanel>
              {:else}
                <div class="menu choices tracks" role="menu" aria-label={t("player.audioSubs")} tabindex="-1" onkeydown={onMenuKey} use:focusIn>{@render trackColumns()}</div>
              {/if}
            {/if}
          </div>
          <div class="menu-wrap">
            <button class="ctl" class:wide={speed !== 1} onclick={(e) => toggleMenu("speed", e)} aria-label={t("player.speed")} data-tip={t("player.speed")} aria-haspopup="menu" aria-expanded={menu === "speed"}>
              {#if speed === 1}<Icon name="speed" />{:else}<span class="rate">{speed}×</span>{/if}
            </button>
            {#if menu === "speed"}
              <div class="menu choices narrow" role="menu" aria-label={t("player.speed")} tabindex="-1" onkeydown={onMenuKey} use:focusIn>
                {#each SPEEDS as s (s)}
                  <button role="menuitemradio" aria-checked={Math.abs(speed - s) < 0.01} onclick={() => setSpeed(s)}>
                    <span class="tick"><Icon name="check" size={16} /></span>{s === 1 ? t("player.speedNormal") : `${s}×`}
                  </button>
                {/each}
                {#if !isAndroid}
                  <div class="sync" role="none">
                    <button role="menuitemcheckbox" aria-checked={diagnosing} aria-keyshortcuts="I" onclick={() => (showDiagnostics(!diagnosing), closeMenu())}>
                      <span class="tick"><Icon name="check" size={16} /></span>{t("diag.title")}
                    </button>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
          {#if (isAndroid || inWeb) && pipAvailable}
            <button class="ctl" onclick={enterPip} aria-label={t("player.pip")} data-tip={t("player.pip")}><Icon name="pip" /></button>
          {/if}
          {#if canGoFull}
            <button
              class="ctl tip-end"
              onclick={toggleFullscreen}
              aria-label={fullscreen ? t("player.exitFullscreen") : t("player.fullscreen")}
              data-tip={fullscreen ? t("player.exitFullscreen") : t("player.fullscreen")}
            >
              <Icon name={fullscreen ? "shrink" : "fullscreen"} />
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
  <!-- Over the picture even with the controls hidden (as streaming apps do), above them when
       they show (and not over the cast's panel or the audio's and speed's menus, whose buttons
       it would cover).
       Outside `.ui`, which fades and, on phones, lets taps through. -->
  {#if nextInCredits}
    {#if !menu}
      <section class="up-next in-credits" class:raised={barUp} class:bare={!nextInCredits.thumbnail || thumbFailed} aria-label={t("player.upNext")}>
        {#if nextInCredits.thumbnail && !thumbFailed}<img class="up-thumb" src={nextInCredits.thumbnail} alt="" onerror={() => (thumbFailed = true)} />{/if}
        <div class="up-text">
          <small>{t("player.upNext")}</small>
          <b>
            <span class="code">{epCode(nextInCredits)}</span>
            {#if nextInCredits.title}<span class="ep-title">{nextInCredits.title}</span>{/if}
          </b>
          <div class="up-actions">
            <button class="btn primary small" onclick={skipToNext} aria-keyshortcuts="Shift+N">{@render nextWord()}</button>
            <button class="btn small" onclick={() => (creditsChosen = true)}>{t("player.watchCredits")}</button>
          </div>
        </div>
        {#if scene}
          <div class="up-scene">
            <span>{t("player.sceneAfter")}</span>
            {#if toScene}<button onclick={skipSegment} aria-keyshortcuts="S">{t("player.goToScene")}<Icon name="next" size={16} /></button>{/if}
          </div>
        {/if}
      </section>
    {/if}
  {:else if hdr && hdrQuestion}
    <section class="up-next in-credits bare ask" class:raised={barUp} aria-label="Smart HDR">
      <div class="up-text">
        <b>{t("hdr.ask", { format: hdrName(hdr) })}</b>
        <small>{t("hdr.askText")}</small>
        <div class="up-actions">
          <button class="btn primary small" onclick={() => answerHdr(true)}>{t("hdr.turnOn")}</button>
          <button class="btn small" onclick={() => answerHdr(false)}>{t("hdr.keepOff")}</button>
        </div>
      </div>
    </section>
  {:else if skippable && skippable.kind !== "scene" && (barUp || staysOver(skippable, time, creditsChosen)) && menu !== "cast" && menu !== "tracks" && menu !== "speed"}
    <button class="skip" class:raised={barUp} class:told={scene} onclick={skipSegment} aria-keyshortcuts="S">
      <span>
        {#if scene}<small>{t("player.sceneAfter")}</small>{/if}
        {t(toScene ? "player.goToScene" : SKIP_LABEL[skippable.kind])}
      </span>
      <Icon name="next" size={18} />
    </button>
  {/if}
  <!-- None of them takes the focus: a screen reader hears of them here. The countdown is left out,
       or it would be read every second. -->
  <div class="sr" role="status">
    {#if upNext}{t("player.upNext")}: {epCode(upNext.video)} {upNext.video.title ?? ""}.{/if}
    {#if nextInCredits}{t("player.upNext")}: {epCode(nextInCredits)} {nextInCredits.title ?? ""}.{/if}
    {#if scene && !creditsChosen}{t("player.sceneAfter")}{/if}
    {#if hdr && hdrQuestion}{t("hdr.ask", { format: hdrName(hdr) })} {t("hdr.askText")}{/if}
  </div>
  <!-- A phone's controls have no volume. An iPhone starts a film muted when nobody touched the
       page lately: this is how its sound comes on (a tap, which is what the browser wants). -->
  {#if touchPlayer && muted && controls && !menu}
    <button class="skip unmute" onclick={() => command("cycle", "mute")}>
      <Icon name="mute" size={18} />{t("player.unmute")}
    </button>
  {/if}
</div>

<style>
  /* Everything sits on the film: glyphs without boxes, one quiet glass for what pops up, and
     two scrims that only darken where text is. The chrome stays monochrome (see app.css). */
  .player {
    position: fixed;
    inset: 0;
    background: transparent;
    --glass: rgba(16, 19, 28, 0.82);
    /* The lesser text on the picture itself: the greys of the panels fade over a bright one. */
    --over-film: rgba(245, 245, 245, 0.86);
  }
  .hide-cursor {
    cursor: none;
  }
  .backdrop {
    position: absolute;
    inset: -24px;
    background: center / cover no-repeat;
    filter: blur(14px) brightness(0.38) saturate(1.1);
    transform: scale(1.04);
  }
  .ui {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    opacity: 0;
    transition: opacity var(--t-med) var(--ease-out);
  }
  .ui.visible {
    opacity: 1;
  }

  /* ---- top: back, and what is playing --------------------------------------------- */
  .top {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: calc(var(--topbar-h) + 2px) 24px 72px;
    /* Dark as far down as the text goes, over a bright picture too (snow, a white sky). */
    background: linear-gradient(
      rgba(0, 0, 0, 0.8),
      rgba(0, 0, 0, 0.68) 42%,
      rgba(0, 0, 0, 0.62) 60%,
      rgba(0, 0, 0, 0.42) 73%,
      rgba(0, 0, 0, 0.2) 86%,
      rgba(0, 0, 0, 0.06) 95%,
      transparent
    );
  }
  /* The one above covers the window's buttons too: two would leave a step where the bar ends. */
  .ui > :global(.bar.bare) {
    background: none;
  }
  .heading {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .show {
    font-size: 20px;
    line-height: 1.2;
    letter-spacing: -0.01em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .episode {
    display: flex;
    gap: 8px;
    margin: 0;
    min-width: 0;
    font-size: 13.5px;
    color: var(--over-film);
    white-space: nowrap;
  }
  .code {
    flex: 0 0 auto;
    color: var(--snow);
    font-weight: 650;
    font-variant-numeric: tabular-nums;
  }
  .ep-title {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* ---- buttons ----------------------------------------------------------------------- */
  /* A glyph, and a soft disc behind it on hover: no outline boxes on the picture. */
  .ctl {
    position: relative;
    flex: 0 0 auto;
    width: 44px;
    height: 44px;
    display: inline-grid;
    place-items: center;
    border-radius: 50%;
    color: rgba(245, 245, 245, 0.88);
    transition:
      background var(--t-fast),
      color var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .ctl:hover,
  .ctl[aria-expanded="true"] {
    color: var(--snow);
    background: rgba(245, 245, 245, 0.12);
  }
  .ctl:active {
    transform: scale(0.92);
    transition-duration: 60ms;
  }
  .ctl:focus-visible,
  .pill:focus-visible {
    border-radius: 999px;
    outline-offset: 2px;
  }
  .ctl.play {
    width: 48px;
    height: 48px;
    color: var(--snow);
  }
  /* Subtitles on: a small bar under the glyph says so without a label. */
  .ctl.on::before {
    content: "";
    position: absolute;
    left: 50%;
    bottom: 7px;
    width: 14px;
    height: 2px;
    margin-left: -7px;
    border-radius: 2px;
    background: var(--snow);
  }
  .ctl.wide {
    width: auto;
    min-width: 44px;
    padding: 0 10px;
    border-radius: 999px;
  }
  .rate {
    font-size: 14px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .pill {
    flex: 0 0 auto;
    height: 38px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 0 16px 0 12px;
    margin-right: 6px;
    border-radius: 999px;
    background: rgba(245, 245, 245, 0.14);
    font-size: 13.5px;
    font-weight: 650;
    white-space: nowrap;
    transition: background var(--t-fast);
  }
  .pill:hover {
    background: rgba(245, 245, 245, 0.24);
  }

  /* Labels appear on hover or keyboard focus, above the glyph (never while its menu is open). */
  [data-tip]::after {
    content: attr(data-tip);
    position: absolute;
    bottom: calc(100% + 10px);
    left: 50%;
    padding: 5px 10px;
    border-radius: var(--radius-s);
    background: var(--glass);
    color: var(--snow);
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    opacity: 0;
    transform: translate(-50%, 4px);
    transition:
      opacity var(--t-fast),
      transform var(--t-fast) var(--ease-out);
    pointer-events: none;
  }
  /* Over the time line: the tip of the button just pressed was over the time it shows. */
  .bar [data-tip]::after {
    bottom: calc(100% + 38px);
  }
  [data-tip].tip-end::after {
    left: auto;
    right: 0;
    transform: translateY(4px);
  }
  [data-tip].tip-below::after {
    top: calc(100% + 6px);
    bottom: auto;
  }
  [data-tip]:hover::after,
  [data-tip]:focus-visible::after {
    opacity: 1;
    transform: translate(-50%, 0);
    transition-delay: 350ms;
  }
  [data-tip].tip-end:hover::after,
  [data-tip].tip-end:focus-visible::after {
    transform: none;
  }
  [data-tip][aria-expanded="true"]::after {
    display: none;
  }

  /* ---- middle: loading, errors, the phone's transport ----------------------------------- */
  .center {
    flex: 1;
    display: grid;
    place-items: center;
    padding: 0 24px;
  }
  .notice {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    max-width: 520px;
    text-align: center;
    text-shadow: 0 1px 12px rgba(0, 0, 0, 0.6);
  }
  /* Over the film's last frame (a link dropped mid-film) instead of the blurred artwork. */
  .notice.over {
    padding: 22px 26px;
    border-radius: var(--radius-l);
    background: var(--glass);
    backdrop-filter: blur(16px);
    text-shadow: none;
  }
  .notice p {
    margin: 0;
    font-size: 15px;
    line-height: 1.45;
    text-wrap: balance;
  }
  .notice .stats {
    margin-top: -8px;
    font-size: 13px;
    color: var(--slate-2);
    font-variant-numeric: tabular-nums;
  }
  .notice-icon {
    width: 52px;
    height: 52px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: rgba(240, 122, 122, 0.16);
    color: var(--danger);
  }
  .err-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 10px;
    margin-top: 6px;
  }
  .stats a {
    color: var(--snow);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  @media (max-width: 480px) {
    .err-actions {
      flex-direction: column;
      align-self: stretch;
    }
  }
  .link {
    padding: 6px 10px;
    border-radius: var(--radius-s);
    color: var(--over-film);
    font-size: 13.5px;
    text-decoration: underline;
    text-underline-offset: 3px;
    text-decoration-color: rgba(170, 176, 189, 0.5);
  }
  .link:hover {
    color: var(--snow);
  }
  /* Alone over the film, on a disc of its own: a white ring is lost on a bright picture. */
  .waits {
    display: grid;
    place-items: center;
    width: 72px;
    height: 72px;
    border-radius: 50%;
    background: rgba(13, 16, 25, 0.6);
  }
  .spinner {
    width: 44px;
    height: 44px;
    border-radius: 50%;
    border: 3px solid rgba(255, 255, 255, 0.18);
    border-top-color: var(--snow);
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .transport {
    display: flex;
    align-items: center;
    gap: 36px;
  }
  .ctl.big,
  .ctl.huge {
    background: rgba(13, 16, 25, 0.6);
    color: var(--snow);
  }
  .ctl.big {
    width: 56px;
    height: 56px;
  }
  .ctl.huge {
    width: 72px;
    height: 72px;
  }

  /* ---- up next ----------------------------------------------------------------------- */
  /* "Skip intro": bottom right, where the eye already is for "Up next". */
  .skip {
    position: absolute;
    right: 24px;
    bottom: 40px;
    z-index: 3;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 16px 0 20px;
    border-radius: var(--radius-s);
    background: var(--glass);
    backdrop-filter: blur(16px);
    border: 1px solid rgba(245, 245, 245, 0.28);
    color: var(--snow);
    font-size: 14.5px;
    font-weight: 650;
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.4);
    transition:
      bottom var(--t-med) var(--ease-out),
      background var(--t-fast);
  }
  .skip.raised {
    bottom: 128px;
  }
  .skip:hover {
    background: rgba(40, 44, 56, 0.9);
  }
  /* What it says first (a scene is coming) above what it does. */
  .skip.told {
    height: auto;
    padding-block: 9px 10px;
    text-align: left;
  }
  .skip small {
    display: block;
    margin-bottom: 2px;
    color: var(--slate-2);
    font-size: 12.5px;
    font-weight: 500;
  }
  .player.mobile .skip {
    right: max(14px, var(--safe-right));
    bottom: calc(24px + var(--safe-bottom));
  }
  .player.mobile .skip.raised {
    bottom: calc(110px + var(--safe-bottom));
  }
  /* The corner under Back: both can show at once. */
  .player.mobile .skip.unmute {
    top: calc(76px + var(--safe-top));
    bottom: auto;
    right: auto;
    left: max(14px, var(--safe-left));
    padding: 0 20px 0 16px;
  }

  .up-next {
    position: absolute;
    right: 24px;
    bottom: 128px;
    display: flex;
    gap: 14px;
    max-width: 440px;
    padding: 12px;
    border-radius: var(--radius-m);
    background: var(--glass);
    backdrop-filter: blur(16px);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.45);
    pointer-events: auto;
  }
  .up-thumb {
    width: 136px;
    aspect-ratio: 16 / 9;
    object-fit: cover;
    border-radius: var(--radius-s);
    background: var(--ink-3);
  }
  .up-text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 2px 4px 0 0;
  }
  .up-text small {
    color: var(--slate-2);
    font-size: 12.5px;
  }
  .up-text b {
    display: flex;
    gap: 8px;
    font-size: 15px;
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .up-actions {
    display: flex;
    gap: 8px;
    margin-top: auto;
    padding-top: 8px;
  }
  /* The same card over the credits: it follows the controls up and down like "Skip intro", and
     says on a line of its own that a scene comes after them. */
  .in-credits {
    z-index: 3;
    bottom: 40px;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    max-width: min(600px, calc(100vw - 48px));
    transition: bottom var(--t-med) var(--ease-out);
    animation: offered var(--t-med) var(--ease-out);
  }
  .in-credits.raised {
    bottom: 128px;
  }
  .in-credits.bare {
    grid-template-columns: minmax(0, 1fr);
  }
  .in-credits .up-thumb {
    height: 100%;
  }
  /* As wide as its buttons, whatever the episode is called. */
  .in-credits b {
    width: 0;
    min-width: 100%;
  }
  .in-credits .up-actions {
    flex-wrap: wrap;
  }
  /* A question, not a title: read whole. */
  .ask {
    max-width: min(400px, calc(100vw - 48px));
  }
  .ask b {
    white-space: normal;
  }
  .up-scene {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 16px;
    padding: 10px 4px 0 0;
    border-top: 1px solid var(--line);
    color: var(--slate-2);
    font-size: 13px;
  }
  .up-scene button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
    padding: 0 8px;
    margin: 0 -8px;
    border-radius: var(--radius-s);
    color: var(--snow);
    font-weight: 650;
    transition: background var(--t-fast);
  }
  .up-scene button:hover {
    background: rgba(245, 245, 245, 0.12);
  }
  @keyframes offered {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  /* "Play now" empties as the countdown runs out. */
  .countdown {
    position: relative;
    overflow: hidden;
    isolation: isolate;
  }
  .countdown::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    background: rgba(13, 16, 25, 0.2);
    transform-origin: left;
    transform: scaleX(calc(1 - var(--left, 1)));
    transition: transform 1s linear;
  }

  /* ---- bottom: timeline and controls ------------------------------------------------------ */
  .bottom {
    padding: 64px 24px 16px;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.32) 20%, rgba(0, 0, 0, 0.64) 40%, rgba(0, 0, 0, 0.84));
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-top: 6px;
  }
  .vol {
    display: flex;
    align-items: center;
  }
  /* The slider opens out of the speaker on hover or focus, so it isn't always in the way. */
  .vol input {
    width: 0;
    opacity: 0;
    margin: 0;
    transition:
      width var(--t-med) var(--ease-out),
      opacity var(--t-fast),
      margin var(--t-med) var(--ease-out);
  }
  .vol:hover input,
  .vol:focus-within input {
    width: 92px;
    opacity: 1;
    margin: 0 10px 0 4px;
  }
  input[type="range"] {
    appearance: none;
    height: 4px;
    border-radius: 4px;
    background: linear-gradient(to right, var(--snow) var(--fill, 0%), rgba(255, 255, 255, 0.25) var(--fill, 0%));
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-thumb {
    appearance: none;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--snow);
  }
  input[type="range"]:focus-visible {
    outline-offset: 6px;
  }
  /* What plays, and the way to another: away from full screen, for it leaves the film. */
  .ctl.source {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 8px;
    width: auto;
    min-width: 44px;
    padding: 0 14px 0 11px;
    border-radius: 999px;
    font-size: 13px;
  }
  .ctl.source:not(:has(span)) {
    padding: 0 11px;
  }
  .ctl.hdr {
    width: auto;
    padding: 0 10px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 700;
    white-space: nowrap;
  }
  /* In HDR it is as bright as the other buttons; adapted to the screen, it steps back. */
  .ctl.hdr.adapted:not(:hover, :focus-visible) {
    color: rgba(245, 245, 245, 0.62);
  }
  .source :global(svg) {
    flex: 0 0 auto;
  }
  .source span,
  .peers {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .peers {
    margin: 0 0 0 4px;
    color: var(--over-film);
    font-size: 12.5px;
  }
  .spacer {
    flex: 1;
  }

  /* ---- menus ----------------------------------------------------------------------- */
  .menu-wrap {
    position: relative;
  }
  .menu-wrap.cast {
    flex: 0 0 auto;
    margin-left: auto;
  }
  .menu {
    position: absolute;
    right: 0;
    bottom: 52px;
    z-index: 2;
    min-width: 200px;
    max-height: min(340px, calc(100vh - var(--topbar-h) - 160px));
    overflow-y: auto;
    padding: 6px;
    border-radius: var(--radius-m);
    background: var(--glass);
    backdrop-filter: blur(16px);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.5);
    scrollbar-width: thin;
  }
  .menu.narrow {
    min-width: 140px;
    white-space: nowrap;
  }
  .tracks {
    display: grid;
    grid-template-columns: repeat(2, minmax(180px, 1fr));
    gap: 6px;
  }
  .menu.tracks {
    min-width: 424px;
    max-height: min(458px, calc(100vh - var(--topbar-h) - 160px));
    grid-template-rows: minmax(0, 1fr);
    overflow: hidden;
  }
  /* Each scrolls by itself, and the subtitles' timing stays under their list. */
  .col {
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    scrollbar-width: thin;
  }
  .col.subs {
    overflow: hidden;
  }
  .list {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }
  .col + .col {
    padding-left: 6px;
    border-left: 1px solid var(--line);
  }
  .col-head {
    margin: 0;
    padding: 8px 10px 6px;
    font-size: 12.5px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .choices button {
    width: 100%;
    min-height: 38px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px 6px 8px;
    border-radius: var(--radius-s);
    color: var(--slate-2);
    font-size: 13.5px;
    text-align: left;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .choices button:hover {
    background: rgba(245, 245, 245, 0.08);
    color: var(--snow);
  }
  .choices button[aria-checked="true"] {
    color: var(--snow);
    font-weight: 650;
  }
  .tick {
    flex: 0 0 16px;
    display: grid;
    opacity: 0;
  }
  [aria-checked="true"] > .tick {
    opacity: 1;
  }
  /* Sync: a compact row under the tracks, apart from them by a line. */
  .sync:not(:first-child) {
    margin-top: 6px;
    padding-top: 2px;
    border-top: 1px solid var(--line);
  }
  .stepper {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 4px 4px;
  }
  .choices .stepper button {
    width: 34px;
    min-height: 34px;
    flex: 0 0 auto;
    justify-content: center;
    padding: 0;
  }
  .choices .stepper .reset {
    margin-left: auto;
  }
  .choices .stepper .reset:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .delay {
    min-width: 58px;
    text-align: center;
    font-size: 13.5px;
    font-variant-numeric: tabular-nums;
    color: var(--slate-2);
  }
  .delay.shifted {
    color: var(--snow);
    font-weight: 650;
  }
  .choices .empty {
    margin: 0;
    padding: 8px 10px;
    color: var(--slate);
    font-size: 13px;
  }

  /* ---- phone ------------------------------------------------------------------------- */
  /* Touch layer below the controls; the controls themselves stay tappable. */
  .gestures {
    position: absolute;
    inset: 0;
    touch-action: none;
  }
  .player.mobile .ui {
    pointer-events: none;
  }
  .player.mobile .ui.visible .top > *,
  .player.mobile .ui.visible .bottom > :global(*),
  .player.mobile .ui.visible .up-next,
  .player.mobile .ui.visible .transport,
  .player.mobile .ui .notice {
    pointer-events: auto;
  }
  .player.mobile .top {
    padding: max(12px, var(--safe-top)) max(14px, var(--safe-right)) 48px max(14px, var(--safe-left));
  }
  .player.mobile .bottom {
    padding: 48px max(14px, var(--safe-right)) max(10px, var(--safe-bottom)) max(14px, var(--safe-left));
  }
  .player.mobile .show {
    font-size: 17px;
  }
  .player.mobile .up-next {
    right: max(14px, var(--safe-right));
    bottom: calc(110px + var(--safe-bottom));
  }
  .player.mobile .in-credits {
    left: max(14px, var(--safe-left));
    grid-template-columns: minmax(0, 1fr);
    margin-left: auto;
    width: fit-content;
    max-width: 440px;
    bottom: calc(24px + var(--safe-bottom));
  }
  .player.mobile .in-credits.raised {
    bottom: calc(110px + var(--safe-bottom));
  }
  /* A finger's size, side by side or one under the other. */
  .player.mobile .in-credits :is(.btn, .up-scene button) {
    min-height: 44px;
  }
  .player.mobile .in-credits .btn {
    flex: 1 1 auto;
  }
  /* A phone on its side, with its controls up: only what fits beside the ones in the middle. The
     rest is back when they go. */
  @media (max-height: 500px) {
    .player.mobile .in-credits.raised :is(.btn:not(.primary), .up-scene) {
      display: none;
    }
  }
  .player.mobile .up-thumb {
    display: none;
  }
  .player.mobile [data-tip]::after {
    display: none;
  }
  /* Over the button in the middle otherwise. */
  .player.mobile .hint {
    top: 24%;
  }
  .player.mobile .menu {
    max-height: calc(100vh - 110px - var(--safe-top));
  }
  /* A finger's size. */
  .player.mobile .choices button {
    min-height: 44px;
  }
  .player.mobile .choices .stepper button {
    width: 44px;
  }
  /* The audio and the subtitles on a phone: each column scrolls by itself. */
  .sheet-name {
    margin: 0;
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
  }
  .sheet {
    flex: 1;
    min-height: 0;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: none;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    gap: 0;
  }
  .sheet .col {
    padding: 0 3px 16px;
    overscroll-behavior: contain;
  }
  /* Under the sheet's name. */
  .sheet .col:first-child {
    padding-left: 10px;
  }
  /* Its four fit in half of a narrow phone. */
  .sheet .stepper {
    gap: 0;
    padding: 0;
  }
  .sheet .stepper button {
    flex-shrink: 1;
  }
  .sheet .delay {
    min-width: 48px;
  }
  @media (max-width: 600px) {
    /* The next episode's icon says enough (its name stays for screen readers): with the words the
       last button, full screen, was off the screen. */
    .bar .pill {
      padding-inline: 12px;
    }
    .bar .pill span,
    .bar .source span {
      display: none;
    }
    .ctl.source {
      flex: 0 0 auto;
      padding: 0 11px;
    }
    /* The Windows app much enlarged in a small window: the two columns take its width, wherever
       the button is. */
    .menu.tracks {
      position: fixed;
      left: 16px;
      right: 16px;
      bottom: 72px;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      min-width: 0;
    }
  }

  /* Picture-in-picture: the film alone (the app hides the WebView too; this keeps the page from
     coming back with controls or a menu up). */
  .player.pip .ui,
  .player.pip .skip,
  .player.pip .in-credits,
  .player.pip .hint {
    display: none;
  }

  .hint {
    position: absolute;
    top: 50%;
    left: 50%;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 16px;
    border-radius: 999px;
    background: var(--glass);
    backdrop-filter: blur(12px);
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    transform: translate(-50%, -50%);
    pointer-events: none;
  }
</style>
