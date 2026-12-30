<script lang="ts">
  import { errorTextOr, formatDate, locale, t, tn } from "#lib/i18n/index.svelte.ts";
  import type { MessageKey } from "#lib/i18n/en.ts";
  import { genreLabel } from "#lib/genres.ts";
  import { outcome } from "#lib/outcome.ts";
  import { trailerList, type Trailer } from "#lib/trailer.ts";
  import { lastSaga } from "#lib/lastSaga.ts";
  import { castOfTitle, peopleOn, personLink, titleRef } from "#lib/cast.ts";
  import { HOLD_MS, localized, request } from "#lib/localize.svelte.ts";
  import { layout } from "#lib/layout.svelte.ts";
  import { net, onBack } from "#lib/net.svelte.ts";
  import {
    FINISHED,
    airedEpisodes,
    episodeWindow,
    hasSeasons,
    resumeEpisode,
    seasonEpisodes,
    seasonSummaries,
    seriesEpisodes,
    sortEpisodes,
    upcoming,
  } from "#lib/episodes.ts";
  import { calm, ui } from "#lib/ui.svelte.ts";
  import { beforeNavigate, goto } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import { api, listen } from "#lib/api.ts";
  import { exploreLink, similarCatalog } from "#lib/catalogs.ts";
  import { LibraryButton } from "#lib/libraryButton.svelte.ts";
  import ListPicker from "#lib/components/ListPicker.svelte";
  import SeasonPicker from "#lib/components/SeasonPicker.svelte";
  import { TouchedMarks, landSeen, saveMarks } from "#lib/marks.ts";
  import { noteSeen, refreshSeen } from "#lib/seenTitles.svelte.ts";
  import { noteTitleId } from "#lib/titleIds.ts";
  import { now } from "#lib/today.svelte.ts";
  import { nothingPlays } from "#lib/sources.ts";
  import { type SourceGroup, keptSources, openTitleView, sourcesAsked } from "#lib/titleView.ts";
  import CatalogRow from "#lib/components/CatalogRow.svelte";
  import EpisodeStill from "#lib/components/EpisodeStill.svelte";
  import SagaRow from "#lib/components/SagaRow.svelte";
  import Face from "#lib/components/Face.svelte";
  import Icon from "#lib/components/Icon.svelte";
  import TitleLogo from "#lib/components/TitleLogo.svelte";
  import TrailerPlayer from "#lib/components/TrailerPlayer.svelte";
  import WideArt from "#lib/components/WideArt.svelte";
  import {
    formatTime,
    isOutsideLink,
    isTorrentStream,
    leftText,
    listedStreams,
    playAuto,
    queuePlayback,
    resume,
    runtimeText,
    sourceMode,
    typeLabelOne,
  } from "#lib/playback.svelte.ts";
  import { isKids } from "#lib/session.svelte.ts";
  import { tick, untrack } from "svelte";
  import type { Addon, CastMember, DiscoverCatalog, Meta, Progress, Saga, Stream, Trailers, Video, SeenMark } from "#lib/types.ts";

  const type = $derived(page.params.type ?? "");
  const id = $derived(page.params.id ?? "");

  // Raw, as the lists below: the add-on's title (hundreds of episodes for a long show) is only
  // ever replaced whole.
  let meta = $state.raw<Meta | null>(null);
  let error = $state<string | null>(null);
  // The sentences for these two speak of an address the person typed: nobody typed one here.
  const why = (e: string, fallback: MessageKey) =>
    /^(request_failed|bad_answer)\b/.test(e) ? t(fallback) : errorTextOr(e, fallback);
  let season = $state<number | null>(null);
  let selected = $state.raw<Video | null>(null);
  let groups = $state.raw<SourceGroup[]>([]);
  let loadingStreams = $state(false);
  let streamsAskedAt = 0;
  // In the library or not, per title: unknown (button disabled) until the library answers.
  const library = new LibraryButton(
    { list: () => api.library(), add: (m) => api.addToLibrary(m), remove: (id) => api.removeFromLibrary(id) },
    () => notify(t("detail.libraryReadFailed")),
  );
  // Another device changed the library, or what was watched: the page follows.
  $effect(() => {
    const off = listen("sync-changed", () => {
      library.refresh();
      readPlace();
      placesRead++;
    });
    return () => {
      off.then((f) => f());
    };
  });
  let logoFailed = $state(false);
  let sourcesEl = $state<HTMLElement | null>(null);
  let pickEl = $state<HTMLElement | null>(null);
  // A long synopsis is cut, with "Read more": it must not push the buttons off the screen.
  let descEl = $state<HTMLElement | null>(null);
  let descWidth = $state(0);
  let descOpen = $state(false);
  let descCut = $state(false);
  $effect(() => {
    void [shownDesc, descWidth];
    if (descEl && !descOpen) descCut = descEl.scrollHeight > descEl.clientHeight + 2;
  });
  let seen = $state<Set<string>>(new Set());
  // Items marked or unmarked on this title since its seen marks were asked for: the answer
  // can't overwrite them (lib/marks.ts `landSeen`).
  let touched = new TouchedMarks();
  // The episode Home's "Continue watching" has of this series (R-LIB-4). Marked as seen here, it
  // leaves that row, and this page goes on to the next; unmarked, it is back.
  let continuing = $state<string | null>(null);
  let continuingSeen = $state(false);
  const checkContinuing = () => (continuingSeen = !!continuing && touched.ids.has(continuing) && seen.has(continuing));
  /** Reads the marks and that episode (again): set as the title is opened. */
  let readPlace: () => void = () => {};
  /** Bumped to ask again where a video was left. */
  let placesRead = $state(0);
  // Where this movie / selected episode was left off, when it can resume in one click.
  let resumable = $state.raw<Progress | null>(null);
  /** The id in the address, when the page goes by another (`AddonClient::meta`): what was kept of
   * a film by that one is this film's too. */
  let cardId = $state<string | null>(null);
  // A film left halfway by its card's id goes on by it: one film, one place, one card on Home.
  const film = $derived(meta && cardId && resumable?.videoId === cardId ? { ...meta, id: cardId } : meta);
  // Automatic mode hides the links list until the person asks to pick by hand.
  let manualOpen = $state(false);
  const auto = $derived(sourceMode() === "auto");
  const showList = $derived(!auto || manualOpen);

  const seasons = $derived(meta ? seasonSummaries(meta.videos, seen) : []);
  // In episode order: add-ons that list the newest first would make "Watch" start at the end.
  const episodes = $derived(meta ? seasonEpisodes(meta.videos, season) : []);
  // Some add-ons (anime) number no seasons: their videos are episodes, not extras or "S0".
  const seasonless = $derived(!!meta && !hasSeasons(meta.videos));
  const isSeries = $derived(!!meta && meta.videos.length > 0 && type !== "movie");
  const streamCount = $derived(groups.reduce((n, g) => n + g.streams.length, 0));
  /** Some of its add-ons gave no answer: they can be asked again. */
  const someFailed = $derived(groups.some((g) => g.error));
  /** In a browser: how many sources play only in the apps. */
  const onlyInApp = $derived(groups.reduce((n, g) => n + (g.onlyInApp ?? 0), 0));
  const sourcesFailed = $derived(
    outcome(groups.map((g) => (g.error ? { status: "err" as const } : { status: "ok" as const, data: g.streams }))) === "failed",
  );
  /** "1994"; a series that ended says both ends, "2008–2013". */
  const years = $derived.by(() => {
    const [from, to] = (meta?.releaseInfo ?? "").split(/[–-]/).map((y) => y.trim());
    return isSeries && to && to !== from ? `${from}–${to}` : from;
  });
  /** Numbered seasons: extras aren't one. */
  const seasonCount = $derived(isSeries ? seasons.filter((s) => s.season > 0).length : 0);
  const genres = $derived((meta?.genres ?? []).slice(0, 3).map((g) => genreLabel(g, locale())));
  /** Episodes in watching order: seasons 1, 2…, extras (season 0) last. */
  const ordered = $derived(meta ? sortEpisodes(meta.videos) : []);
  const here = $derived(continuingSeen ? null : continuing);
  /** Where the person is in the series. */
  const toWatch = $derived((meta && isSeries && resumeEpisode(meta.videos, seen, here)) || null);
  /** Episode "Watch" starts: the selected one, else where to resume. */
  const nextEpisode = $derived(selected ?? toWatch);
  // What "Watch" would play: the movie, or the episode selected or next to see.
  // By its id: marking another episode as seen must not ask, and blink the button, again.
  const startId = $derived(selected?.id ?? (meta && !isSeries ? meta.id : nextEpisode?.id) ?? null);
  $effect(() => {
    const videoId = startId;
    void placesRead;
    const asCard = meta?.id === videoId ? cardId : null;
    // Asked again for the same video: the button stays until the answer.
    const shown = untrack(() => resumable)?.videoId;
    if (shown !== videoId && shown !== asCard) resumable = null;
    if (!videoId) return;
    let stale = false;
    api.progress(videoId).then((p) => p ?? (asCard ? api.progress(asCard) : null)).then((p) => {
      if (stale) return;
      // Without a saved link (started on another device: links never sync) automatic mode
      // finds one; manual mode opens the list, and the link picked there starts at this point.
      resumable = p && p.positionSecs > 0 && p.durationSecs > 0 && p.positionSecs / p.durationSecs < FINISHED ? p : null;
    }).catch(() => {});
    return () => {
      stale = true;
    };
  });
  // The episode to watch is only announced: Watch says when it comes and starts no search
  // (R-LIB-5). A saved place means it is out, whatever its date says.
  const waiting = $derived(!resumable && !!nextEpisode && upcoming(nextEpisode, now()));
  /** Whoever stays this long on a title's page may watch it... */
  const ASK_AHEAD_MS = 600;
  /** ...and this long after marking an episode as seen: others may be marked right after it. */
  const ASK_AFTER_MARKS_MS = 5000;
  let askedAhead = "";
  // The add-ons are asked as the page opens: Watch then starts at once, with even the slow ones
  // heard (a play before they all answered joins in, R-PLAY-2). Not with the list on screen,
  // which asks them itself, nor for an episode that isn't out.
  $effect(() => {
    const [kind, videoId] = [meta?.type, startId];
    if (!kind || !videoId || showList || waiting || !net.online) return;
    const title = `${kind}/${id}`;
    const marking = askedAhead === title && !selected;
    const timer = setTimeout(
      () => {
        askedAhead = title;
        void api.prefetchSources(kind, videoId);
      },
      marking ? ASK_AFTER_MARKS_MS : ASK_AHEAD_MS,
    );
    return () => clearTimeout(timer);
  });
  // The season was picked by hand: loading what was watched must not move it.
  let seasonPicked = false;
  function pickSeason(s: number) {
    season = s;
    seasonPicked = true;
    // It is about the season left.
    earlier = [];
  }

  // A long season draws only part of its episodes until the person asks for them all. Where that
  // part starts doesn't follow the marks made on the page: a row must not leave from under the
  // pointer. What comes next after them, and the episode selected, are always in it.
  let openedAt = $state<string | null>(null);
  let wholeSeason = $state<number | null>(null);
  let episodesEl = $state<HTMLElement | null>(null);
  let seasonSeenEl = $state<HTMLElement | null>(null);
  const inSight = $derived.by(() => {
    if (season === wholeSeason) return { from: 0, to: episodes.length };
    return episodeWindow(episodes, openedAt, [selected?.id, seen.size || here ? toWatch?.id : undefined]);
  });

  /** Draws the whole season; the keyboard goes to the first of the episodes that were hidden. */
  async function showWholeSeason(from: number) {
    wholeSeason = season;
    await tick();
    episodesEl?.children[from]?.querySelector<HTMLElement>(".ep")?.focus({ preventScroll: true });
  }
  // The episodes that are out: the others are never marked along with them.
  const aired = $derived(airedEpisodes(meta?.videos ?? [], now()));
  // After marking an episode, earlier ones still unmarked: offer to mark them too.
  let earlier = $state.raw<Video[]>([]);
  let earlierHeight = $state(0);

  // Bumped on every request so late answers for a previous episode/title are dropped.
  let streamSeq = 0;
  /** Bumped to ask for the title again after it failed. */
  let tries = $state(0);
  // It failed for want of internet, most likely: asked again once it is back.
  onBack(() => {
    if (error) tries++;
    else if (showList && !loadingStreams && sourcesFailed) askSources();
  });

  // Bumped when the title changes: a seen mark that fails to save for the previous one
  // mustn't touch this one's marks.
  let titleSeq = 0;

  // Gone back to from the player with its list on screen: the page is as it was left, unless the
  // person went on in the series meanwhile.
  let keepView: ReturnType<typeof openTitleView>["keep"] = () => {};
  beforeNavigate(() => {
    const address = page.url.pathname + page.url.search;
    keepView(
      meta && showList && (!isSeries || selected)
        ? {
            address,
            meta,
            selected,
            seen: seen.has(selected?.id ?? meta.id),
            continuing,
            season,
            openedAt,
            wholeSeason,
            manualOpen,
            groups: loadingStreams ? [] : groups,
            askedAt: streamsAskedAt,
          }
        : null,
    );
  });

  $effect(() => {
    const [metaType, metaId] = [type, id];
    void tries;
    const pick = page.url.searchParams.get("pick") === "1";
    const { back, keep } = openTitleView();
    keepView = keep;
    const left = back?.address === page.url.pathname + page.url.search ? back : null;
    // "Choose another source" in the player this page is behind.
    const asked = sourcesAsked(page.url.pathname);
    const wanted = asked ? asked.videoId : (left?.selected?.id ?? page.url.searchParams.get("video"));
    const arriving = !!asked || (pick && untrack(() => navigating.type) !== "popstate");
    let stale = false;
    manualOpen = !!asked || (left?.manualOpen ?? pick);
    meta = null;
    error = null;
    groups = [];
    selected = null;
    logoFailed = false;
    descOpen = false;
    streamSeq++;
    titleSeq++;
    loadingStreams = false;
    seasonPicked = false;
    openedAt = null;
    wholeSeason = null;
    earlier = [];
    // It was about the title before.
    toast = null;
    tmdbTrailers = null;
    playingTrailers = null;
    // What the person has of the title, by the id it is kept under (and its card's, if another).
    let kept = "";
    let keptToo: string | undefined;
    let placeLoad: Promise<unknown>;
    readPlace = () => {
      const [as, card] = [kept, keptToo];
      const marks = Promise.all([api.watchedFor(as), card ? api.watchedFor(card) : []]);
      const read = marks.then(([own, asCard]) => {
        if (stale || kept !== as) return;
        const w = [...own, ...asCard.map((item) => (item === card ? as : item))];
        touched.landed(w);
        seen = landSeen(w, seen, touched.ids);
      });
      const place = api.continueWatching().then((cards) => {
        if (stale || kept !== as) return;
        continuing = cards.find((p) => p.metaId === as || p.metaId === metaId)?.videoId ?? null;
      });
      placeLoad = Promise.allSettled([read, place]).then(() => {
        if (!stale && kept === as) checkContinuing();
      });
    };
    const lookUp = (as: string, alsoKnownAs?: string) => {
      [kept, keptToo] = [as, alsoKnownAs];
      cardId = alsoKnownAs ?? null;
      library.open(as, alsoKnownAs);
      seen = new Set();
      touched = new TouchedMarks();
      continuing = null;
      continuingSeen = false;
      readPlace();
    };
    lookUp(metaId);
    const metaLoad = (left ? Promise.resolve(left.meta) : api.meta(metaType, metaId))
      .then((m) => {
        if (stale) return false;
        meta = m;
        // Its IMDb id took the place of the one in the address (`AddonClient::meta`), which a
        // card saved it to the library by.
        if (m.id !== metaId) {
          noteTitleId(metaId, m.id);
          lookUp(m.id, metaId);
        }
        const target = wanted ? m.videos.find((v) => v.id === wanted) : undefined;
        season = target ? (target.season ?? 0) : (seasons[0]?.season ?? null);
        openedAt = target?.id ?? null;
        if (left && target?.id === left.selected?.id) ({ season, openedAt, wholeSeason } = left);
        const sources = keptSources(left, target?.id ?? m.id);
        if (sources && left) {
          selected = target ?? null;
          [groups, streamsAskedAt] = [sources, left.askedAt];
        } else if (target) selectEpisode(target);
        else if (!isSeries && untrack(() => showList)) loadStreams(m.id);
        if (arriving) void arrive();
        return !target;
      })
      .catch((e) => {
        if (!stale) error = String(e);
        return false;
      });
    // Trailers in the app's language (and English ones for titles whose add-on sends none),
    // from TMDB: only while the person lets Tutio ask TMDB (Settings › titles in your language).
    metaLoad.then(() => {
      const m = untrack(() => meta);
      if (stale || !m || (m.type !== "movie" && m.type !== "series") || !untrack(() => ui.localizedArt)) return;
      api
        .trailers({ kind: m.type, id: m.id, tmdbId: m.moviedbId ?? null }, locale())
        .then((found) => {
          if (!stale) tmdbTrailers = found;
        })
        .catch(() => {});
    });
    /** The list was asked for in the address: it is what the person came for, not the cover. */
    const arrive = async () => {
      // The navigation puts the page at the top as it ends.
      await untrack(() => navigating.complete)?.catch(() => {});
      if (!stale) await showSources("auto");
    };
    // A series opens on the season where the person is, once the answers are in.
    metaLoad.then(async (free) => {
      await placeLoad;
      if (stale || !isSeries) return;
      const was = asked ? null : left;
      if (was?.selected && untrack(() => selected?.id) === was.selected.id) {
        const over = !was.seen && seen.has(was.selected.id);
        if (over || (continuing && continuing !== was.continuing && continuing !== was.selected.id)) {
          startOver(pick);
          free = true;
        }
      }
      if (!free || !(seen.size || here)) return;
      const at = untrack(() => nextEpisode);
      if (!at) return;
      openedAt = at.id;
      if (!seasonPicked && (at.season ?? 0) > 0) season = at.season ?? 0;
    });
    return () => {
      stale = true;
    };
  });

  function loadStreams(videoId: string) {
    const mine = ++streamSeq;
    groups = [];
    loadingStreams = true;
    streamsAskedAt = Date.now();
    api
      .streams(type, videoId, (r, onlyInApp) => {
        if (mine !== streamSeq) return;
        const { addonName: addon, addonUrl } = r;
        const entry =
          r.status === "ok"
            ? { addon, addonUrl, streams: listedStreams(r.data, isKids()), onlyInApp }
            : { addon, addonUrl, streams: [], error: r.message };
        groups = [...groups, entry];
      })
      .catch((e) => {
        if (mine === streamSeq) groups = [...groups, { addon: "Tutio", streams: [], error: String(e) }];
      })
      .finally(() => {
        if (mine === streamSeq) loadingStreams = false;
      });
  }

  /** No list, for nothing selected: as the page opens. */
  function startOver(pick: boolean) {
    selected = null;
    manualOpen = pick;
    dropSources();
  }

  function dropSources() {
    streamSeq++;
    loadingStreams = false;
    groups = [];
  }

  /** Asks every add-on (again) for the list on screen. */
  function askSources() {
    if (meta) loadStreams(selected?.id ?? meta.id);
  }

  function tryAgain() {
    askSources();
    // The button leaves with the failure it was for.
    sourcesEl?.focus({ preventScroll: true });
  }

  function selectEpisode(v: Video) {
    selected = v;
    if (showList) loadStreams(v.id);
    else groups = [];
  }

  /** To the list, the keyboard too: what was pressed may be gone. */
  async function showSources(behavior: ScrollBehavior = "smooth") {
    await tick();
    sourcesEl?.focus({ preventScroll: true });
    sourcesEl?.scrollIntoView({ behavior: calm() ? "auto" : behavior, block: "start" });
  }

  async function onEpisode(v: Video) {
    if (auto && !manualOpen && meta) {
      if (nothingToPlay) return showNothing();
      selected = v;
      playAuto(meta, v.id, v);
      return;
    }
    selectEpisode(v);
    await tick();
    // Under all the episodes on a narrow screen; beside them it follows the scroll.
    const top = sourcesEl?.firstElementChild?.getBoundingClientRect().top ?? 0;
    if (top < 0 || top > innerHeight - 80) await showSources();
  }

  // None of the add-ons gives videos (R-ADD-6): the page says so where it would say that Tutio
  // picks the source, and Watch leads there instead of to a player that can only fail. Not before
  // the list is known.
  let installed = $state.raw<Addon[] | null>(null);
  const nothingToPlay = $derived(installed !== null && nothingPlays(installed));
  let nothingEl = $state<HTMLElement | null>(null);
  $effect(() => {
    const read = () => void api.addons().then((l) => (installed = l), () => {});
    read();
    const offs = [listen("addons-changed", read), listen("sync-changed", read)];
    return () => {
      for (const off of offs) off.then((f) => f());
    };
  });
  function showNothing() {
    nothingEl?.focus({ preventScroll: true });
    nothingEl?.scrollIntoView({ behavior: calm() ? "auto" : "smooth", block: "center" });
  }

  function watch() {
    if (!meta) return;
    if (auto && nothingToPlay) return manualOpen ? void showSources() : showNothing();
    if (auto) {
      // Next to a "Resume" button, "Watch" means from the beginning.
      const target = isSeries ? nextEpisode : null;
      const title = film ?? meta;
      const id = target?.id ?? title.id;
      if (isSeries && !target) return;
      playAuto(title, id, target ?? undefined, resumable?.videoId === id);
      return;
    }
    if (isSeries && !selected) {
      const first = nextEpisode ?? meta.videos[0];
      if (first) selectEpisode(first);
    }
    sourcesEl?.scrollIntoView({ behavior: calm() ? "auto" : "smooth", block: "start" });
  }

  /** Opens the list of sources: the movie's, or those of the episode "Watch" would play. */
  async function openManual() {
    if (!meta) return;
    if (isSeries && !selected) selected = nextEpisode;
    manualOpen = true;
    if (!isSeries || selected) askSources();
    await showSources();
  }

  /** Back from the list to Tutio picking the source. */
  async function closeManual() {
    manualOpen = false;
    dropSources();
    await tick();
    pickEl?.focus({ preventScroll: true });
  }

  function play(stream: Stream, addonUrl?: string, addonName?: string) {
    if (!meta) return;
    if (isOutsideLink(stream)) {
      api.openLink(stream.externalUrl!).catch((e) => notify(errorTextOr(e, "err.unexpected")));
      return;
    }
    const title = film ?? meta;
    const videoId = selected?.id ?? title.id;
    queuePlayback({ stream, addonUrl, addonName, picked: true, meta: title, video: selected ?? undefined, videoId });
    goto("/player");
  }

  /** Seen marks for items of a title (the movie itself, or episodes): each carries the title's name. */
  const seenMarks = (title: Meta, itemIds: string[]): SeenMark[] =>
    itemIds.map((itemId) => ({ itemId, metaId: title.id, metaType: title.type, name: title.name }));

  async function toggleSeen(itemId: string) {
    if (!meta) return;
    const prev = seen;
    const on = !seen.has(itemId);
    const next = new Set(seen);
    if (on) next.add(itemId);
    else next.delete(itemId);
    seen = next;
    // Catching up on a series: the episodes before this one were probably seen too.
    const main = seriesEpisodes(meta.videos);
    const at = main.findIndex((v) => v.id === itemId);
    earlier = on && at > 0 ? main.slice(0, at).filter((v) => !next.has(v.id) && aired.has(v.id)) : [];
    const marks = seenMarks(meta, [itemId]);
    // It may be marked by its card's id: unmarked, neither stays.
    if (!on && cardId && itemId === meta.id) marks.push(...seenMarks({ ...meta, id: cardId }, [cardId]));
    await saveSeen(marks, on, prev);
  }

  /** Saves seen marks; if that fails, those marks go back to what is really saved (only
   * those: another mark made meanwhile stays), unless the page moved on to another title. */
  async function saveSeen(items: SeenMark[], on: boolean, prev: Set<string>) {
    const ids = items.map((x) => x.itemId);
    const marks = touched;
    const rev = marks.touch(ids);
    const title = titleSeq;
    const screen = {
      current: () => title === titleSeq,
      get: () => seen,
      set: (marks: Set<string>) => ((seen = marks), (earlier = [])),
    };
    noteSeen(items, on);
    checkContinuing();
    try {
      // Back to what is saved: a read that landed after this change knows it better than
      // the screen before the change did.
      await saveMarks(() => api.setWatched(items, on), ids, () => marks.savedBefore(rev, prev), screen);
      marksSaved++;
    } catch (e) {
      // Those marks went back to what is saved: a read still out may set them again.
      marks.release(ids, rev);
      checkContinuing();
      notify(errorTextOr(e, "err.unexpected"));
    } finally {
      void refreshSeen(true);
    }
  }

  async function markEarlier() {
    if (!meta || !earlier.length) return;
    const list = earlier;
    const prev = seen;
    const ids = list.map((v) => v.id);
    earlier = [];
    seen = new Set([...seen, ...ids]);
    offerUndo(ids);
    await saveSeen(seenMarks(meta, ids), true, prev);
  }

  // Marking a season means what has come out of it; unmarking clears all of it, any mark made
  // by hand on an announced episode too.
  const markable = $derived(episodes.filter((v) => aired.has(v.id)));
  const seasonMarked = $derived(markable.every((v) => seen.has(v.id)));

  async function toggleSeasonSeen() {
    if (!meta) return;
    const all = seasonMarked;
    const targets = all ? episodes : markable;
    const prev = seen;
    const next = new Set(seen);
    for (const v of targets) {
      if (all) next.delete(v.id);
      else next.add(v.id);
    }
    seen = next;
    // Marking season 3 by hand: seasons 1 and 2 are likely seen too.
    const first = ordered.findIndex((v) => v.id === episodes[0]?.id);
    earlier = !all && season && first > 0 ? ordered.slice(0, first).filter((v) => (v.season ?? 0) > 0 && !next.has(v.id) && aired.has(v.id)) : [];
    // Unmarking needs none: the same button marks them all back.
    if (!all) offerUndo(targets.filter((v) => !prev.has(v.id)).map((v) => v.id));
    await saveSeen(seenMarks(meta, targets.map((v) => v.id)), !all, prev);
  }

  /** Many episodes marked in one press: a slip can be taken back, without touching the marks that
   * were there before. */
  function offerUndo(ids: string[]) {
    say(tn("detail.marked", ids.length), async () => {
      if (!meta) return;
      const prev = seen;
      const next = new Set(seen);
      for (const id of ids) next.delete(id);
      seen = next;
      earlier = [];
      await saveSeen(seenMarks(meta, ids), false, prev);
    });
  }

  // The button flips at once and goes back if the save fails (lib/libraryButton.svelte.ts).
  // While the library couldn't be read, a click asks again instead.
  async function toggleLibrary() {
    if (!meta) return;
    try {
      await library.press(meta);
    } catch (e) {
      notify(errorTextOr(e, "library.saveFailed"));
    }
  }

  let tmdbTrailers = $state<Trailers | null>(null);
  const trailers = $derived(trailerList(tmdbTrailers, meta?.trailerStreams));
  // The list as it was when the trailer opened: one arriving later doesn't swap what plays.
  let playingTrailers = $state<Trailer[] | null>(null);

  // Name, logo and synopsis in the app's language when official ones exist (display only:
  // the library, progress and seen marks keep the add-on's name). The title waits a moment
  // for the answer so the English logo doesn't flash first.
  const loc = $derived(meta ? localized(meta) : null);
  let locGaveUp = $state(false);
  $effect(() => {
    if (!meta) return;
    request(meta);
    locGaveUp = false;
    const timer = setTimeout(() => (locGaveUp = true), HOLD_MS);
    return () => clearTimeout(timer);
  });
  const holdTitle = $derived(loc === undefined && !locGaveUp);
  const shownName = $derived(loc?.name ?? meta?.name ?? "");
  // A translated title without a logo in that language is written out, not drawn in English.
  const shownLogo = $derived(loc?.logo ?? (loc?.name ? null : meta?.logo));
  /** The logo that is drawn. The first time, one can take seconds to come. */
  let drawnLogo = $state<string | null>(null);
  const shownDesc = $derived(loc?.description ?? meta?.description);

  // Who is in it, with faces and characters (R-DESC-6). Wherever they may come, their row has its
  // height from the start, and the add-on's names stand in it without them: nothing on the page
  // moves when the answer lands. Undefined while it is on its way, null when there is nobody.
  let cast = $state.raw<CastMember[] | null | undefined>(undefined);
  let castGaveUp = $state(false);
  const castRow = $derived(peopleOn() && (meta?.type === "movie" || meta?.type === "series"));
  // A phone's row scrolls sideways.
  const faces = $derived((cast ?? []).slice(0, layout.mobile ? 8 : 4));
  $effect(() => {
    cast = undefined;
    castGaveUp = false;
    if (!meta || !castRow) return;
    let stale = false;
    const timer = setTimeout(() => (castGaveUp = true), HOLD_MS);
    castOfTitle(meta).then((found) => {
      if (!stale) cast = found?.cast ?? null;
    });
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  // The trailer plays over the page, inside Tutio (YouTube's app is a button away in it).
  function openTrailer() {
    if (trailers.length) playingTrailers = [...trailers];
  }

  // The saga a film is part of (R-DESC-12). Its row comes when the answer does, and it is asked
  // again once a mark is saved: another film may be the next one. A film gone back to has the row
  // it had at once, or the scroll would stop short of where it was.
  let saga = $state.raw<Saga | null>(null);
  let marksSaved = $state(0);
  let similarEl = $state<HTMLElement>();
  $effect(() => {
    void marksSaved;
    if (meta?.type !== "movie" || !ui.localizedArt) {
      saga = null;
      return;
    }
    let stale = false;
    const last = lastSaga(meta.id, locale());
    if (last.saga) saga = last.saga;
    api
      .saga(titleRef(meta), locale())
      .then((found) => {
        if (!found) return;
        last.keep(found);
        if (!stale) showSaga(found);
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });

  /** The row goes in above "More like this": whoever has scrolled down to that one keeps it still. */
  async function showSaga(found: Saga) {
    const below = saga ? undefined : similarEl?.getBoundingClientRect();
    saga = found;
    if (!below || !scrollY || (below.top + below.bottom) / 2 > innerHeight) return;
    await tick();
    if (similarEl) scrollBy({ top: similarEl.getBoundingClientRect().top - below.top, behavior: "instant" });
  }

  // "More like this": the same kind of title in its first genre a catalog can filter by,
  // Cinemeta's popular list first. Loaded once; the row itself waits until it scrolls in.
  let browsable = $state.raw<DiscoverCatalog[]>([]);
  $effect(() => {
    api.discoverCatalogs().then((l) => (browsable = l)).catch(() => {});
  });
  const similar = $derived.by(() => {
    const found = meta && similarCatalog(meta, browsable);
    return found ? { ...found, more: exploreLink(found.catalog, found.genre) } : null;
  });

  /** A plain web address that another player (VLC, mpv…) can open; torrents have none. */
  const webLink = (s: Stream) => (s.url && /^https?:\/\//i.test(s.url) ? s.url : null);
  let toast = $state.raw<{ text: string; undo?: () => Promise<void> } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(toastTimer));
  function say(text: string, undo?: () => Promise<void>) {
    toast = { text, undo };
    holdToast(false);
  }
  const notify = (text: string) => say(text);
  /** Under the pointer or with the focus in it, it waits: "Undo" must not run away. */
  function holdToast(hold: boolean) {
    clearTimeout(toastTimer);
    if (!hold) toastTimer = setTimeout(() => (toast = null), toast?.undo ? 7000 : 2500);
  }
  async function undo() {
    const run = toast?.undo;
    toast = null;
    // Its button is gone: the keyboard goes back to the season's.
    seasonSeenEl?.focus({ preventScroll: true });
    await run?.();
  }
  async function copyLink(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      notify(t("detail.linkCopied"));
    } catch {
      notify(t("detail.copyFailed"));
    }
  }

  // Addon stream names often pack "Addon\nQuality" in one string; split them for layout.
  const streamName = (s: Stream) => (s.name ?? (isTorrentStream(s) ? t("detail.torrent") : t("detail.link"))).split("\n");
  /** "S1 E5", or "Episode 5" when the add-on numbers no seasons. */
  const epCode = (v: Video) =>
    seasonless ? t("detail.episode", { n: v.episode ?? "" }) : t("detail.sourcesFor", { s: v.season ?? 0, e: v.episode ?? 0 });
  const watchLabel = (v: Video) =>
    seasonless ? t("detail.watchEpisodeOnly", { n: v.episode ?? "" }) : t("detail.watchEpisode", { s: v.season ?? 0, e: v.episode ?? 0 });
  const streamInfo = (s: Stream) => s.description ?? s.title ?? s.behaviorHints.filename ?? "";
  const epDate = (v: Video) => (v.released ? formatDate(v.released, { day: "numeric", month: "short", year: "numeric" }) : "");
</script>

<svelte:head><title>{loc?.name || meta?.name ? `${loc?.name || meta?.name} | Tutio` : "Tutio"}</title></svelte:head>

<!-- Cast and directors open their page when TMDB can be asked (a token in the build and
     "Titles and posters in your language" on, as for trailers: R-DESC-3); plain names otherwise. -->
{#snippet names(list: string[])}
  {#each list as name, i (`${name}:${i}`)}{#if i > 0}{", "}{/if}{#if peopleOn() && meta}<a
        class="person"
        href={personLink(name, meta)}>{name}</a
      >{:else}{name}{/if}{/each}
{/snippet}

{#snippet getApp(look: string)}
  <a class={look} href="https://tutio.online/" target="_blank" rel="noopener noreferrer">{t("web.getApp")}</a>
{/snippet}

<!-- There from the start: a title that takes long to answer can be left. -->
{#snippet backButton()}
  <button class="icon-btn back" onclick={() => history.back()} aria-label={t("common.back")}><Icon name="back" size={22} /></button>
{/snippet}

{#snippet synopsis()}
  {#if shownDesc}
    <p class="desc" id="synopsis" class:open={descOpen} bind:this={descEl} bind:clientWidth={descWidth}>{shownDesc}</p>
    {#if descCut || descOpen}
      <button class="more" aria-expanded={descOpen} aria-controls="synopsis" onclick={() => (descOpen = !descOpen)}>
        {descOpen ? t("person.less") : t("person.more")}
      </button>
    {/if}
  {/if}
{/snippet}

<!-- What the page is now, heard and not seen: it is there before the title is, and stays when the
     title takes the place of the frame that waits for it. -->
<p class="said" role="status">{error ? t("detail.failedTitle") : meta && !holdTitle ? shownName : t("common.loading")}</p>

{#if error}
  <div class="page state">
    <h1>{t("detail.failedTitle")}</h1>
    <p class="muted">{why(error, "detail.failedText")}</p>
    <div class="ways">
      <button class="btn primary" onclick={() => tries++}>{t("common.retry")}</button>
      <button class="btn" onclick={() => history.back()}><Icon name="back" size={18} />{t("common.back")}</button>
    </div>
  </div>
{:else}
  <!-- One frame from the start: the title fills it when it comes, and nothing moves. -->
  <article aria-busy={!meta}>
    <section class="top" class:plain={meta && !meta.background}>
      <div class="art" class:skeleton={!meta} aria-hidden="true">
        {#if meta?.background}
          <WideArt src={meta.background} />
        {/if}
      </div>
      <div class="shade" aria-hidden="true"></div>

      {@render backButton()}
      <div class="copy" class:waiting-copy={!meta}>
        {#if meta}
        {#if holdTitle}
          <div class="logo-ph" aria-hidden="true"></div>
        {:else if shownLogo && !logoFailed}
          <h1 class="drawn">
            {#if drawnLogo !== shownLogo}<span class="written" aria-hidden="true">{shownName}</span>{/if}
            <TitleLogo src={shownLogo} alt={shownName} onerror={() => (logoFailed = true)} onshown={(src) => (drawnLogo = src)} />
          </h1>
        {:else}
          <h1>{shownName}</h1>
        {/if}
        <div class="facts">
          {#if meta.imdbRating}<span class="rating" title="IMDb"><Icon name="star" size={14} fill />{meta.imdbRating}</span>{/if}
          {#if years}<span>{years}</span>{/if}
          {#if seasonCount}<span>{tn("detail.seasonCount", seasonCount)}</span>{/if}
          {#if meta.runtime}<span>{runtimeText(meta.runtime)}</span>{/if}
          <!-- Its seasons already say it is a series. -->
          {#if !seasonCount}<span>{typeLabelOne(type)}</span>{/if}
          {#if genres.length}<span class="genres">{genres.join(", ")}</span>{/if}
        </div>
        {#if !layout.mobile}{@render synopsis()}{/if}
        {#if resumable}
          <div class="progress">
            <span class="bar"><span style:transform={`scaleX(${resumable.positionSecs / resumable.durationSecs})`}></span></span>
            <span>
              {#if isSeries}<b>{epCode(selected ?? nextEpisode ?? { id: resumable.videoId })}</b>{/if}
              {t("resume.left", { time: leftText(resumable.durationSecs - resumable.positionSecs) })}
            </span>
          </div>
        {/if}
        <div class="actions" class:compact={!layout.mobile}>
          <div class="main-acts">
          {#if resumable}
            <button class="btn primary" onclick={() => resumable && !resume(resumable) && openManual()}>
              <Icon name="tplay" size={18} fill />
              {t("action.resume", { time: formatTime(resumable.positionSecs) })}
            </button>
          {/if}
          {#if resumable && auto}
            <button class="btn glass tip" onclick={watch}>
              <Icon name="restart" size={20} />
              <span>{t("action.fromStart")}</span>
            </button>
          {:else if waiting && nextEpisode}
            <button class="btn" disabled>{t("player.comingOn", { date: epDate(nextEpisode) })}</button>
          {:else}
            <button class="btn" class:primary={!resumable} class:glass={!!resumable} onclick={watch}>
              <Icon name="tplay" size={18} fill />
              {#if nextEpisode}
                {watchLabel(nextEpisode)}
              {:else}
                {t("action.watch")}
              {/if}
            </button>
          {/if}
          </div>
          <!-- Desktop: one line, where the library's button says its name, as on Home and in For
               you; the rarer ones are round, their names under them with the mouse or the
               keyboard. Phone: icon-over-label tiles. -->
          <div class="more-acts">
            <button
              class="btn glass"
              onclick={toggleLibrary}
              aria-pressed={library.saved ?? undefined}
              disabled={library.saved === null && !library.failed}
            >
              <Icon name={library.saved ? "check" : "plus"} size={18} />
              <span>{library.saved ? t("action.inLibrary") : t("action.library")}</span>
            </button>
            <ListPicker {meta} onerror={notify} />
            {#if !isSeries}
              <button class="btn glass tip" onclick={() => toggleSeen(meta!.id)} aria-pressed={seen.has(meta.id)}>
                <Icon name="eye" size={20} />
                <span>{seen.has(meta.id) ? t("action.seen") : t("action.markSeen")}</span>
              </button>
            {/if}
            {#if trailers.length}
              <button class="btn glass" onclick={openTrailer}>
                <Icon name="film" size={18} />
                <span>{t("detail.trailer")}</span>
              </button>
            {/if}
          </div>
        </div>
        <!-- A phone has Watch in sight first. -->
        {#if layout.mobile}{@render synopsis()}{/if}
        {#if castRow}
          <div class="cast-row">
            {#if faces.length}
              <ul class="cast" aria-label={t("detail.cast")}>
                {#each faces as m (m.id)}
                  <li>
                    <a class="member" href={personLink(m.name, meta, m.id)} aria-label={[m.name, m.character].filter(Boolean).join(", ")} title={m.name}>
                      <Face name={m.name} photo={m.photo} />
                      <span class="who">
                        <span class="actor">{m.name}</span>
                        {#if m.character}<span class="character">{m.character}</span>{/if}
                      </span>
                    </a>
                  </li>
                {/each}
              </ul>
            {:else if cast === undefined && !castGaveUp}
              <div class="cast" aria-hidden="true">
                {#each [0, 1, 2] as i (i)}<span class="member waiting"><span class="blank"></span></span>{/each}
              </div>
            {:else if meta.cast.length}
              <dl class="credits"><dt>{t("detail.cast")}</dt><dd>{@render names(meta.cast.slice(0, 4))}</dd></dl>
            {/if}
          </div>
        {/if}
        {#if (meta.cast.length && !castRow) || meta.director.length}
          <dl class="credits">
            {#if meta.cast.length && !castRow}<dt>{t("detail.cast")}</dt><dd>{@render names(meta.cast.slice(0, 4))}</dd>{/if}
            {#if meta.director.length}<dt>{t("detail.director")}</dt><dd>{@render names(meta.director.slice(0, 2))}</dd>{/if}
          </dl>
        {/if}
        {:else}
          <div class="l1"></div>
          <div class="l2"></div>
          <div class="l4"></div>
          <div class="l3"></div>
          <div class="l3 short"></div>
        {/if}
      </div>
    </section>

    {#if meta}
    <div class="below" class:series={isSeries} class:split={isSeries && showList}>
      <!-- Automatic mode: how Watch finds a source is one quiet line, not a section. -->
      {#if !showList && nothingToPlay}
        <section class="nothing" aria-labelledby="nothing-plays" tabindex="-1" bind:this={nothingEl}>
          <h2 id="nothing-plays">{t("home.noSources")}</h2>
          {#if !isKids()}
            <p>{t("home.noSourcesText")}</p>
            <div class="ways">
              <a class="btn primary" href="/import">{t("home.import")}</a>
              <a class="btn" href="/addons">{t("nav.addons")}</a>
            </div>
          {/if}
        </section>
      {:else if !showList}
        <section class="auto-line" aria-label={t("detail.sources")}>
          <Icon name="bolt" size={15} fill />
          <p>{t("detail.autoText")} <button bind:this={pickEl} onclick={openManual}>{t("detail.pickManually")}</button></p>
        </section>
      {/if}
      {#if isSeries}
        <section aria-label={t("detail.episodes")}>
          <div class="season-bar">
            <SeasonPicker {seasons} {season} onpick={pickSeason} />
            {#if markable.length || episodes.some((v) => seen.has(v.id))}
              <button class="season-seen" bind:this={seasonSeenEl} onclick={toggleSeasonSeen}>
                <Icon name="check" size={16} />
                {seasonMarked ? t("detail.unmarkSeason") : t("detail.markSeason")}
              </button>
            {/if}
          </div>
          {#if earlier.length}
            <!-- At the foot of the window: in the list it would push the rows from under the pointer. -->
            <div class="earlier" role="status" bind:offsetHeight={earlierHeight}>
              <p>{earlier.length === 1 ? t("detail.earlierOne") : t("detail.earlierMany", { n: earlier.length })}</p>
              <button class="btn small" onclick={markEarlier}><Icon name="check" size={16} />{t("detail.markEarlier")}</button>
              <button class="icon-btn" onclick={() => (earlier = [])} aria-label={t("common.dismiss")}><Icon name="close" size={16} /></button>
            </div>
          {/if}
          {#snippet showAll(from: number)}
            <button class="show-all" onclick={() => showWholeSeason(from)}>{t("detail.showAllEpisodes", { n: episodes.length })}</button>
          {/snippet}
          {#if inSight.from > 0}{@render showAll(0)}{/if}
          <ol bind:this={episodesEl}>
            {#each episodes.slice(inSight.from, inSight.to) as v, i (`${v.id}:${inSight.from + i}`)}
              {@const soon = upcoming(v, now())}
              <li class="ep-row" class:seen={seen.has(v.id)} class:soon>
                <button
                  class="seen-btn"
                  onclick={() => toggleSeen(v.id)}
                  aria-pressed={seen.has(v.id)}
                  aria-label={seen.has(v.id) ? t("detail.unmarkEpisode", { n: v.episode ?? "" }) : t("detail.markEpisode", { n: v.episode ?? "" })}
                  title={seen.has(v.id) ? t("action.seen") : t("action.markSeen")}
                >
                  <Icon name="check" size={15} />
                </button>
                <button class="ep" class:active={selected?.id === v.id} onclick={() => onEpisode(v)} aria-pressed={selected?.id === v.id}>
                  <div class="thumb">
                    <EpisodeStill src={v.thumbnail} backdrop={meta.background} n={v.episode} />
                    <span class="thumb-play"><Icon name="tplay" size={18} fill /></span>
                  </div>
                  <div class="ep-text">
                    <div class="ep-head">
                      <span class="ep-n">{v.episode ?? "•"}</span>
                      <span class="ep-title">{v.title ?? t("detail.episode", { n: v.episode ?? "" })}</span>
                    </div>
                    {#if v.overview}<p class="ep-over">{v.overview}</p>{/if}
                    {#if v.released}<span class="ep-date">{soon ? t("player.comingOn", { date: epDate(v) }) : epDate(v)}</span>{/if}
                  </div>
                </button>
              </li>
            {/each}
          </ol>
          {#if inSight.to < episodes.length}{@render showAll(inSight.to)}{/if}
        </section>
      {/if}

      {#if showList}
      <section class="sources" bind:this={sourcesEl} aria-label={t("detail.sources")} tabindex="-1">
        <div class="sources-inner">
          <div class="sources-head">
            <h2>
              {t("detail.sources")}
              {#if selected}<span class="for">{epCode(selected)}{selected.title ? `, ${selected.title}` : ""}</span>{/if}
            </h2>
            {#if auto}<button class="btn small" onclick={closeManual}><Icon name="bolt" size={14} fill />{t("detail.backToAuto")}</button>{/if}
          </div>
          {#if isSeries && !selected}
            <p class="hint">{t("detail.pickEpisode")}</p>
          {:else}
            {#each groups as g, gi (gi)}
              {#if g.streams.length || g.error}
                <h3>{g.addon}</h3>
                {#if g.error}<p class="hint small">{why(g.error, "detail.addonFailed")}</p>{/if}
                {#each g.streams as s, i (i)}
                  {@const name = streamName(s)}
                  {@const link = webLink(s)}
                  {@const outside = isOutsideLink(s)}
                  <div class="stream-row" class:copyable={!!link}>
                    <button class="stream" onclick={() => play(s, g.addonUrl, g.addon)}>
                      <span class="s-icon">
                        <Icon name={outside ? "external" : isTorrentStream(s) ? "bolt" : "tplay"} size={16} fill={!outside && !isTorrentStream(s)} />
                      </span>
                      <span class="s-name">
                        <b>{name[0]}</b>
                        {#if name[1]}<span>{name.slice(1).join(" ")}</span>{/if}
                      </span>
                      <span class="s-info">{streamInfo(s)}{#if outside}<span class="said">{t("detail.opensOutside")}</span>{/if}</span>
                    </button>
                    {#if link}
                      <button class="icon-btn copy-link" onclick={() => copyLink(link)} aria-label={t("detail.copyLink")} title={t("detail.copyLinkHint")}>
                        <Icon name="copy" size={16} />
                      </button>
                    {/if}
                  </div>
                {/each}
              {/if}
            {/each}
            {#if loadingStreams}
              <div class="stream-ph skeleton"></div>
              <div class="stream-ph skeleton"></div>
              <div class="stream-ph skeleton"></div>
            {:else if streamCount === 0}
              <div class="empty">
                <p role="status">{sourcesFailed ? t("detail.sourcesFailed") : onlyInApp ? t("web.onlyInApp") : t("detail.noSources")}</p>
                <div class="ways">
                  {#if someFailed}<button class="btn primary" onclick={tryAgain}>{t("common.retry")}</button>{/if}
                  {#if onlyInApp}
                    {@render getApp("btn")}
                  {:else if !isKids()}
                    <a class="btn" href="/addons"><Icon name="addons" size={18} />{t("detail.manageAddons")}</a>
                  {/if}
                </div>
              </div>
            {:else}
              {#if onlyInApp}<p class="hint small more-in-app">{t("web.onlyInApp")} {@render getApp("in-text")}</p>{/if}
              {#if someFailed}<button class="btn small again" onclick={tryAgain}>{t("common.retry")}</button>{/if}
            {/if}
          {/if}
        </div>
      </section>
      {/if}
    </div>

    {#if saga}
      <div class="saga"><SagaRow {saga} /></div>
    {/if}
    {#if similar}
      {#key meta.id}
        <div class="similar" bind:this={similarEl}>
          <CatalogRow catalog={similar.catalog} genre={similar.genre} title={t("detail.moreLike")} note="" more={similar.more} exclude={meta.id} />
        </div>
      {/key}
    {/if}
    {/if}
  </article>
{/if}

{#if playingTrailers}
  <TrailerPlayer trailers={playingTrailers} name={shownName} onclose={() => (playingTrailers = null)} />
{/if}

{#if toast}
  <div
    class="toast"
    class:acts={toast.undo}
    style:margin-bottom={earlier.length ? `${earlierHeight + 12}px` : undefined}
    role="group"
    onpointerenter={() => holdToast(true)}
    onpointerleave={() => holdToast(false)}
    onfocusin={() => holdToast(true)}
    onfocusout={() => holdToast(false)}
  >
    <span role="status">{toast.text}</span>
    {#if toast.undo}<button onclick={undo}>{t("forYou.undo")}</button>{/if}
  </div>
{/if}

<style>
  .state {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
  }
  .state h1 {
    font-size: 30px;
  }
  .state p {
    margin: 0 0 8px;
    max-width: 70ch;
  }

  .ways {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .said {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  /* --- loading: the same frame as the page, so nothing jumps when the title arrives --- */
  .waiting-copy {
    display: flex;
    flex-direction: column;
  }
  .waiting-copy div {
    max-width: 100%;
    border-radius: 10px;
    background: rgba(245, 245, 245, 0.07);
  }
  .l1 {
    width: 380px;
    height: 96px;
  }
  .l2 {
    width: 260px;
    height: 18px;
    margin-top: 20px;
  }
  .l3 {
    width: 540px;
    height: 16px;
    margin-top: 18px;
  }
  .l3.short {
    width: 420px;
    margin-top: 10px;
  }
  .waiting-copy .l4 {
    /* After the synopsis, as Watch is; on a phone it is before it. */
    order: 1;
    width: 150px;
    height: 48px;
    margin-top: 28px;
    border-radius: 999px;
  }

  /* --- top --- */
  .top {
    position: relative;
    min-height: clamp(560px, 82vh, 860px);
    display: flex;
    align-items: flex-end;
    isolation: isolate;
  }
  .art,
  .shade {
    position: absolute;
    inset: 0;
    z-index: -1;
    overflow: hidden;
  }
  /* Dark under the words whatever the artwork is, in steps with no edge to notice. */
  .shade {
    background:
      linear-gradient(
        to top,
        var(--ink) 0%,
        rgba(13, 16, 25, 0.88) 12%,
        rgba(13, 16, 25, 0.62) 28%,
        rgba(13, 16, 25, 0.26) 46%,
        transparent 64%
      ),
      linear-gradient(
        to right,
        rgba(13, 16, 25, 0.94) 0%,
        rgba(13, 16, 25, 0.85) 24%,
        rgba(13, 16, 25, 0.6) 42%,
        rgba(13, 16, 25, 0.24) 58%,
        transparent 74%
      );
  }
  .copy {
    width: min(680px, 58vw);
    /* The Back button's row is left free over the words. */
    padding: calc(var(--topbar-h) + 68px) 0 56px var(--gutter);
  }
  .back {
    position: absolute;
    top: calc(var(--topbar-h) + 12px);
    left: calc(var(--gutter) - 8px);
    background: rgba(13, 16, 25, 0.5);
    backdrop-filter: blur(12px);
  }
  .logo-ph {
    height: 96px;
  }
  h1.drawn {
    position: relative;
    --logo-w: 460px;
    --logo-h: clamp(90px, 19vh, 160px);
    display: flex;
    align-items: flex-end;
    min-height: 96px;
  }
  h1 {
    text-wrap: balance;
    overflow-wrap: break-word;
    font-size: clamp(40px, 4.8vw, 72px);
    text-shadow: 0 4px 28px rgba(0, 0, 0, 0.5);
  }
  /* The name in the logo's place, once that is late. */
  .written {
    position: absolute;
    left: 0;
    bottom: 0;
    max-width: 100%;
    font-size: clamp(34px, 3.6vw, 52px);
    animation: written var(--t-med) ease 600ms both;
  }
  @keyframes written {
    from {
      opacity: 0;
    }
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    margin-top: 20px;
    font-size: 15px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: #dfe2e8;
  }
  .facts > span {
    white-space: nowrap;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--snow);
  }
  /* Lighter than `--slate-2`: it reaches the brightest part of the artwork. */
  .genres {
    color: #c6cbd5;
    font-weight: 500;
  }
  .desc {
    margin: 16px 0 0;
    max-width: 62ch;
    font-size: 16px;
    line-height: 1.6;
    color: #d9dce2;
    text-wrap: pretty;
    user-select: text;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    overflow: hidden;
  }
  .desc.open {
    display: block;
  }
  .more {
    margin-top: 4px;
    padding: 4px 0;
    font-size: 14px;
    font-weight: 650;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  /* Where it was left: the bar of "Continue watching", with what is left in words. */
  .progress {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-top: 22px;
    font-size: 13.5px;
    color: var(--slate-2);
    font-variant-numeric: tabular-nums;
  }
  .progress b {
    margin-right: 6px;
    font-weight: 650;
    color: var(--snow);
  }
  .bar {
    flex: 0 1 220px;
    height: 4px;
    border-radius: 4px;
    background: rgba(245, 245, 245, 0.25);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--snow);
    transform-origin: left;
  }
  @media (forced-colors: active) {
    .bar {
      height: 6px;
      border: 1px solid CanvasText;
    }
    .bar span {
      background: Highlight;
    }
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    margin-top: 26px;
  }
  .progress + .actions {
    margin-top: 16px;
  }
  /* One line of buttons: like the faces below, it may reach past the text above it. */
  .actions.compact {
    width: max-content;
    max-width: calc(100vw - 2 * var(--gutter));
  }
  /* :global: the list picker's button is another component's and must match its neighbours. */
  .actions .btn,
  .actions :global(.picker > .btn) {
    height: 48px;
    padding: 0 26px;
  }
  .main-acts,
  .more-acts {
    display: contents;
  }
  /* On: in the library, seen. */
  .actions .btn.glass[aria-pressed="true"] {
    background: rgba(245, 245, 245, 0.22);
    box-shadow: inset 0 0 0 1px rgba(245, 245, 245, 0.45);
  }
  /* With a mouse, what isn't "Watch" is a round button; its name shows under it. */
  @media (hover: hover) {
    .actions.compact :global(.tip) {
      position: relative;
      width: 48px;
      padding: 0;
    }
    .actions.compact :global(.tip > span) {
      position: absolute;
      /* Under it: over it are the words the button is about. */
      top: calc(100% + 6px);
      left: 50%;
      z-index: 5;
      padding: 5px 10px;
      border-radius: var(--radius-s);
      background: var(--ink-4);
      color: var(--snow);
      font-size: 12.5px;
      font-weight: 600;
      opacity: 0;
      transform: translate(-50%, -4px);
      transition:
        opacity var(--t-fast),
        transform var(--t-fast) var(--ease-out);
      pointer-events: none;
    }
    .actions.compact :global(.tip:hover > span),
    .actions.compact :global(.tip:focus-visible > span) {
      opacity: 1;
      transform: translate(-50%, 0);
      transition-delay: 200ms;
    }
    .actions.compact :global(.tip[aria-expanded="true"] > span) {
      opacity: 0;
    }
  }
  .saga,
  .similar {
    margin-top: -12px;
  }
  .saga:last-child,
  .similar {
    padding-bottom: 24px;
  }
  .credits {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 14px;
    margin: 26px 0 0;
    font-size: 13.5px;
  }
  /* The faces' row: one line of people, as tall without them. It may reach past the text above
     it, where the artwork's lower edge is dark all the way. */
  .cast-row {
    display: flex;
    align-items: center;
    height: 48px;
    margin-top: 24px;
    width: max-content;
    max-width: min(920px, 100vw - 2 * var(--gutter));
  }
  /* Clear of those names. */
  .actions.compact + .cast-row {
    margin-top: 32px;
  }
  .cast-row .credits,
  .cast-row + .credits {
    margin-top: 0;
  }
  .cast-row + .credits {
    margin-top: 12px;
  }
  .cast {
    display: flex;
    gap: 22px;
    min-width: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .cast li {
    min-width: 0;
  }
  .member {
    --face: 48px;
    display: flex;
    align-items: center;
    gap: 11px;
    border-radius: 24px;
  }
  .member:focus-visible {
    border-radius: 24px;
  }
  .who {
    min-width: 0;
    max-width: 160px;
    display: flex;
    flex-direction: column;
    line-height: 1.35;
    text-shadow: 0 1px 12px rgba(0, 0, 0, 0.5);
  }
  .actor,
  .character {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actor {
    font-size: 13.5px;
    font-weight: 650;
    text-decoration: underline transparent;
    text-underline-offset: 3px;
    transition: text-decoration-color var(--t-fast);
  }
  .member:hover .actor {
    text-decoration-color: currentColor;
  }
  .character {
    font-size: 12.5px;
    color: var(--slate-2);
  }
  .waiting .blank {
    width: var(--face);
    height: var(--face);
    margin-right: 90px;
    border-radius: 50%;
    background: rgba(245, 245, 245, 0.08);
  }
  .credits dt {
    color: var(--slate);
  }
  .credits dd {
    margin: 0;
    color: var(--slate-2);
  }
  .credits .person {
    color: var(--slate-2);
    text-decoration: underline;
    text-decoration-color: rgba(245, 245, 245, 0.25);
    text-underline-offset: 3px;
    transition:
      color var(--t-fast),
      text-decoration-color var(--t-fast);
  }
  .credits .person:hover,
  .credits .person:focus-visible {
    color: var(--snow);
    text-decoration-color: currentColor;
  }

  /* --- below the fold --- */
  .below {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 28px;
    padding: 0 var(--gutter) 72px;
  }
  .below:not(.series) {
    padding-bottom: 56px;
  }
  .below.split {
    grid-template-columns: minmax(0, 1.5fr) minmax(340px, 1fr);
    gap: 40px;
    align-items: start;
  }
  /* The list of sources follows the episodes down (`.sources-inner`): it needs the way to. */
  .below.split .sources {
    align-self: stretch;
  }
  /* Nothing to watch with: Home's notice, in the place of the line below. */
  .nothing {
    padding: 16px 18px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    outline: none;
  }
  .nothing h2 {
    font-family: var(--font-ui);
    font-size: 15px;
    font-weight: 650;
    letter-spacing: 0;
  }
  .nothing p {
    margin: 6px 0 14px;
    max-width: 70ch;
    color: var(--slate-2);
  }
  .auto-line {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    color: var(--slate);
    font-size: 13.5px;
    line-height: 1.6;
  }
  .auto-line :global(svg) {
    flex: none;
    margin-top: 3px;
  }
  .auto-line p {
    margin: 0;
  }
  .auto-line button {
    padding: 0 2px;
    color: var(--slate-2);
    font-weight: 600;
    text-align: left;
    text-decoration: underline;
    text-decoration-color: rgba(245, 245, 245, 0.3);
    text-underline-offset: 3px;
    transition:
      color var(--t-fast),
      text-decoration-color var(--t-fast);
  }
  .auto-line button:hover {
    color: var(--snow);
    text-decoration-color: currentColor;
  }
  .season-bar {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
    margin-bottom: 10px;
  }
  .season-seen {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 6px 14px;
    border-radius: 999px;
    color: var(--slate-2);
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.3;
    text-align: left;
    /* Long in some languages: it wraps on a phone, and its mark keeps its size. */
    min-width: 0;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .season-seen :global(svg) {
    flex: none;
  }
  .season-seen:hover {
    background: var(--ink-3);
    color: var(--snow);
  }
  .show-all {
    width: 100%;
    min-height: 44px;
    margin: 6px 0;
    border-radius: 999px;
    background: var(--ink-2);
    color: var(--slate-2);
    font-size: 14px;
    font-weight: 650;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  .show-all:hover {
    background: var(--ink-3);
    color: var(--snow);
  }
  .ep-row {
    position: relative;
  }
  .seen-btn {
    position: absolute;
    top: 18px;
    right: 14px;
    z-index: 2;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: var(--slate-2);
    background: var(--ink-3);
    opacity: 0;
    transition:
      opacity var(--t-fast),
      background var(--t-fast),
      color var(--t-fast);
  }
  .ep-row:hover .seen-btn,
  .seen-btn:focus-visible,
  .ep-row.seen .seen-btn {
    opacity: 1;
  }
  /* Touch screens have no hover: the button is always shown (an invisible one gets tapped by
     accident). */
  @media (hover: none) {
    .seen-btn {
      opacity: 0.75;
    }
  }
  .ep-row.seen .seen-btn {
    background: var(--snow);
    color: var(--ink);
  }
  .ep-row.seen .thumb,
  .ep-row.soon .thumb {
    --still: 0.55;
  }
  .ep-row.soon .ep-date {
    color: var(--slate-2);
    font-weight: 600;
  }
  .ep-row .ep {
    padding-right: 56px;
  }
  ol {
    list-style: none;
    /* The pictures line up with the season's button; a row's background goes past them. */
    margin: 0 -10px;
    padding: 0;
    display: grid;
    gap: 6px;
    /* The earlier episodes open below "Show all", not above what is on screen. */
    overflow-anchor: none;
  }
  /* The list alone on the page: two episodes a row where they fit. */
  @media (min-width: 1180px) {
    .below.series:not(.split) ol {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      column-gap: 24px;
    }
  }
  .ep {
    width: 100%;
    display: flex;
    gap: 18px;
    padding: 10px;
    border-radius: var(--radius-l);
    text-align: left;
    transition: background var(--t-fast);
  }
  .ep:hover {
    background: var(--ink-2);
  }
  .ep.active {
    background: var(--ink-3);
  }
  .thumb {
    position: relative;
    flex: 0 0 auto;
    /* Its own height, beside a name of two lines too. */
    align-self: flex-start;
    width: clamp(150px, 14vw, 220px);
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-m);
    overflow: hidden;
  }
  .thumb-play {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding-left: 2px;
    background: rgba(0, 0, 0, 0.35);
    opacity: 0;
    transition: opacity var(--t-fast);
  }
  .ep:hover .thumb-play,
  .ep.active .thumb-play {
    opacity: 1;
  }
  .ep-text {
    min-width: 0;
    padding-top: 4px;
  }
  .ep-head {
    display: flex;
    gap: 10px;
    align-items: baseline;
  }
  .ep-n {
    color: var(--slate);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .ep-title {
    min-width: 0;
    overflow-wrap: anywhere;
    font-weight: 650;
    font-size: 15px;
  }
  .ep-over {
    margin: 6px 0 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--slate-2);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .ep-date {
    display: block;
    margin-top: 6px;
    font-size: 12px;
    color: var(--slate);
  }

  .sources {
    scroll-margin-top: 8px;
    outline: none;
  }
  .series .sources-inner {
    position: sticky;
    top: calc(var(--topbar-h) + 16px);
    max-height: calc(100vh - var(--topbar-h) - 32px);
    overflow-y: auto;
    padding: 20px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    scrollbar-width: thin;
  }
  .sources-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 16px;
    margin-bottom: 14px;
  }
  .below:not(.series) .sources-head {
    max-width: 920px;
  }
  .sources h2 {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 12px;
    font-size: 22px;
  }
  .for {
    font-family: var(--font-ui);
    font-size: 13.5px;
    font-weight: 500;
    letter-spacing: 0;
    color: var(--slate-2);
  }
  .sources h3 {
    font-family: var(--font-ui);
    font-size: 13px;
    font-weight: 650;
    letter-spacing: 0;
    color: var(--slate);
    margin: 18px 0 8px;
  }
  .hint {
    color: var(--slate);
    margin: 0;
  }
  .hint.small {
    font-size: 12.5px;
  }
  .more-in-app {
    margin: 12px 0;
    line-height: 1.5;
  }
  .in-text {
    color: var(--slate-2);
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .again {
    margin-top: 6px;
  }
  .stream {
    width: 100%;
    display: grid;
    /* A long name leaves the other half to what tells the sources apart. */
    grid-template-columns: 30px fit-content(45%) 1fr;
    align-items: center;
    gap: 14px;
    padding: 12px 16px 12px 12px;
    margin-bottom: 6px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    text-align: left;
    transition:
      background var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .below:not(.series) .stream-row {
    max-width: 920px;
  }
  .stream-row {
    position: relative;
  }
  .stream-row.copyable .stream {
    padding-right: 52px;
  }
  .copy-link {
    position: absolute;
    top: 50%;
    right: 8px;
    width: 34px;
    height: 34px;
    transform: translateY(calc(-50% - 3px));
    color: var(--slate-2);
    opacity: 0;
    transition:
      opacity var(--t-fast),
      color var(--t-fast);
  }
  .stream-row:hover .copy-link,
  .copy-link:focus-visible {
    opacity: 1;
  }
  .copy-link:hover {
    color: var(--snow);
  }
  @media (hover: none) {
    .copy-link {
      opacity: 0.8;
    }
  }
  .earlier {
    position: fixed;
    left: 50%;
    bottom: 28px;
    z-index: 59;
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(640px, calc(100vw - 2 * var(--gutter)));
    padding: 10px 10px 10px 20px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    box-shadow:
      inset 0 0 0 1px var(--line),
      0 18px 40px rgba(0, 0, 0, 0.5);
    transform: translateX(-50%);
    animation: toast 220ms var(--ease-out) both;
  }
  .earlier p {
    flex: 1;
    margin: 0;
    font-size: 13.5px;
    color: var(--slate-2);
  }
  /* A long sentence takes the whole line, with the buttons under it. */
  :global(html.mobile) .earlier {
    bottom: calc(var(--bottomnav-h) + 16px);
    flex-wrap: wrap;
    padding-left: 16px;
  }
  :global(html.mobile) .earlier p {
    flex: 1 1 180px;
  }
  :global(html.mobile) .earlier .icon-btn {
    margin-left: auto;
  }
  .stream:hover {
    background: var(--ink-4);
  }
  .stream:active {
    transform: scale(0.985);
  }
  .s-icon {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: rgba(245, 245, 245, 0.1);
  }
  .stream:hover .s-icon {
    background: var(--snow);
    color: var(--ink);
  }
  /* Release names have no spaces to break at ("The.Film.2024.2160p.WEB-DL.DDP5.1…"). */
  .s-name,
  .s-info {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .s-name {
    /* Short names: what is beside them lines up. */
    min-width: 90px;
    display: flex;
    flex-direction: column;
    line-height: 1.3;
  }
  .s-name b {
    font-weight: 650;
  }
  .s-name span {
    font-size: 12.5px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .s-info {
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--slate-2);
    white-space: pre-line;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
  }
  /* Narrow, a wrapped name would push out the size and the languages. */
  .series .s-info,
  :global(html.mobile) .s-info {
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }
  .stream-ph {
    height: 58px;
    border-radius: var(--radius-m);
    margin-bottom: 6px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 14px;
    padding: 6px 0;
  }
  .empty p {
    margin: 0;
    color: var(--slate-2);
  }

  @media (max-width: 1100px) {
    .below.split {
      grid-template-columns: minmax(0, 1fr);
    }
    .series .sources-inner {
      position: static;
      max-height: none;
    }
  }
  /* Phone: artwork on top, everything else in one full-width column. Held sideways, the words lie
     over the artwork. */
  :global(html.mobile) .top {
    min-height: min(86vh, 720px);
  }
  :global(html.mobile) .shade {
    background: linear-gradient(to bottom, rgba(8, 10, 16, 0.4) 0%, transparent 18%);
  }
  /* The dark goes with the words, however many: from the page's own colour under the buttons to
     clear by the top of the logo. */
  :global(html.mobile) .copy {
    --over: calc(var(--topbar-h) + 60px);
    width: 100%;
    padding: var(--over) var(--gutter) 28px;
    background: linear-gradient(
      to top,
      var(--ink) 0%,
      rgba(13, 16, 25, 0.9) 34%,
      rgba(13, 16, 25, 0.8) calc(100% - var(--over) - 96px),
      rgba(13, 16, 25, 0.4) calc(100% - var(--over) - 24px),
      transparent calc(100% - var(--over) + 40px)
    );
  }
  :global(html.mobile) .waiting-copy .l4 {
    order: 0;
    width: 100%;
    height: 46px;
    margin-top: 45px;
  }
  :global(html.mobile) .waiting-copy .l1 {
    width: 60%;
    height: 72px;
  }
  :global(html.mobile) .back {
    top: calc(var(--topbar-h) + 4px);
  }
  :global(html.mobile) h1 {
    font-size: clamp(34px, 10vw, 40px);
  }
  :global(html.mobile) h1.drawn {
    --logo-w: 74vw;
    --logo-h: 96px;
    min-height: 72px;
  }
  :global(html.mobile) .logo-ph {
    height: 72px;
  }
  /* Upright, the picture ends where the words begin: only the logo is over its foot, clear of the
     faces, and most of its width shows. */
  @media (orientation: portrait), (max-width: 539px) {
    :global(html.mobile) .top {
      --art: calc(var(--topbar-h) + clamp(240px, 88vw, 46vh));
      min-height: 0;
    }
    :global(html.mobile) .top.plain {
      --art: calc(var(--topbar-h) + 184px);
    }
    :global(html.mobile) :is(.art, .shade) {
      bottom: auto;
      height: var(--art);
    }
    :global(html.mobile) .shade {
      background:
        linear-gradient(to bottom, rgba(8, 10, 16, 0.45) 0%, transparent 24%),
        linear-gradient(to top, var(--ink) 0%, rgba(13, 16, 25, 0.82) 16%, rgba(13, 16, 25, 0.4) 36%, transparent 58%);
    }
    :global(html.mobile) .copy {
      padding-top: calc(var(--art) - 128px);
      background: none;
    }
    /* As tall for any logo, and for a name of one line or two: what follows never moves. */
    :global(html.mobile) .copy h1 {
      display: flex;
      align-items: flex-end;
      min-height: 96px;
    }
    :global(html.mobile) .logo-ph {
      height: 96px;
    }
    :global(html.mobile) .waiting-copy .l1 {
      margin-top: 24px;
    }
  }
  :global(html.mobile) .desc {
    font-size: 15px;
    line-height: 1.55;
  }
  :global(html.mobile) .more {
    min-height: 40px;
    margin-top: 0;
  }
  :global(html.mobile) .bar {
    flex: 1 1 0;
  }
  :global(html.mobile) .actions {
    flex-flow: column nowrap;
    gap: 18px;
    margin-top: 20px;
  }
  /* The row of faces runs from edge to edge and scrolls sideways. */
  :global(html.mobile) .cast-row {
    width: auto;
    max-width: none;
    margin-top: 18px;
  }
  :global(html.mobile) .cast {
    margin: 0 calc(-1 * var(--gutter));
    padding: 0 var(--gutter);
    gap: 18px;
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scrollbar-width: none;
  }
  :global(html.mobile) .cast li {
    flex: none;
  }
  :global(html.mobile) .who {
    max-width: 136px;
  }
  /* Play (and Resume) take the whole width, one under the other. */
  :global(html.mobile) .main-acts {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  /* With the system's letters enlarged a long name takes two lines, and the tiles two rows. */
  :global(html.mobile) .main-acts .btn {
    width: 100%;
    height: auto;
    min-height: 46px;
    padding-block: 6px;
    white-space: normal;
  }
  /* The rest become a row of icon-over-label tiles, as in the streaming apps. */
  :global(html.mobile) .more-acts :global(.picker) {
    flex: 1 1 0;
  }
  :global(html.mobile) .more-acts :global(.picker > .btn) {
    width: 100%;
  }
  :global(html.mobile) .more-acts {
    display: flex;
    flex-wrap: wrap;
    /* Icons in one line, whatever the length of the names under them. */
    align-items: flex-start;
    justify-content: flex-start;
    gap: 6px;
  }
  :global(html.mobile) .more-acts .btn,
  :global(html.mobile) .more-acts :global(.picker > .btn) {
    flex: 1 1 0;
    flex-direction: column;
    gap: 6px;
    height: auto;
    padding: 6px 4px;
    border-radius: var(--radius-m);
    background: none;
    box-shadow: none;
    backdrop-filter: none;
    font-size: 12px;
    font-weight: 600;
    color: var(--slate-2);
    white-space: normal;
    text-align: center;
    line-height: 1.2;
  }
  :global(html.mobile) .more-acts .btn :global(svg),
  :global(html.mobile) .more-acts :global(.picker > .btn svg) {
    width: 24px;
    height: 24px;
    color: var(--snow);
  }
  :global(html.mobile) .actions .more-acts .btn[aria-pressed="true"] {
    background: none;
    box-shadow: none;
    color: var(--snow);
  }
  :global(html.mobile) .more-acts .btn:active,
  :global(html.mobile) .more-acts :global(.picker > .btn):active {
    background: rgba(245, 245, 245, 0.1);
  }
  :global(html.mobile) .saga,
  :global(html.mobile) .similar {
    margin-top: 0;
  }
  :global(html.mobile) .below {
    gap: 22px;
    padding: 0 var(--gutter) 40px;
  }
  :global(html.mobile) .below.split {
    grid-template-columns: minmax(0, 1fr);
    gap: 28px;
  }
  :global(html.mobile) .auto-line button {
    padding: 4px 2px;
  }
  :global(html.mobile) .season-bar {
    justify-content: space-between;
  }
  :global(html.mobile) .season-seen {
    min-height: 44px;
    padding: 6px 0;
  }
  /* The picture and the name side by side, the synopsis under both over the whole width. */
  :global(html.mobile) .ep-row .ep {
    display: grid;
    grid-template-columns: 132px minmax(0, 1fr);
    gap: 0 14px;
    padding-right: 10px;
  }
  :global(html.mobile) .thumb {
    grid-row: 1 / span 2;
    width: 132px;
  }
  :global(html.mobile) .ep-text {
    display: contents;
  }
  :global(html.mobile) .ep-head {
    grid-column: 2;
    align-self: end;
    padding-right: 40px;
  }
  :global(html.mobile) .ep-date {
    grid-area: 2 / 2;
    align-self: start;
    margin-top: 4px;
  }
  :global(html.mobile) .ep-over {
    grid-area: 3 / 1 / auto / -1;
    margin-top: 10px;
  }
  :global(html.mobile) .seen-btn {
    top: 27px;
    right: 4px;
    width: 40px;
    height: 40px;
  }
  :global(html.mobile) .stream {
    grid-template-columns: 26px 1fr;
  }
  :global(html.mobile) .s-info {
    grid-column: 2;
  }
</style>
