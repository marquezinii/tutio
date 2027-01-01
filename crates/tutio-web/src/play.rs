//! Playing in a browser (phase 2 of the design): the sources a `<video>` can play, automatic
//! mode over them, the attempt reports, the subtitles (as WebVTT, the only format a `<video>`
//! reads) and the parts to offer skipping. The `<video>` itself is the page's
//! (`packages/ui/src/lib/webPlayer.ts`); the rules are the core's, shared with the apps.

use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;
use tutio_core::aggregate::{self, Outcome};
use tutio_core::autopick::{self, Binge, BrowserCaps, Candidate, Prefs, Timing, Unplayable};
use tutio_core::health::AddonHealth;
use tutio_core::player_prefs::PlayerPrefs;
use tutio_core::rt::BoxFuture;
use tutio_core::skip::{Chapter, Segment, SkipTimes};
use tutio_core::sources::{Ask, Here, PickedFor, Report, Watched, Went};
use tutio_core::subtitles::{self, SubsChoice};
use tutio_core::types::{Stream, Subtitle};
use tutio_core::{Addon, keys, sources, subtitle_files};

use crate::{Web, arg, err};

/// Subtitle downloads at once: up to 24 arrive together.
const PARALLEL: usize = 4;
/// How long the subtitles may take in all, once the add-ons answered: the ones not here by then
/// are left out, so a few slow servers never keep those behind them from the player for minutes.
const SUBTITLES_WAIT: Duration = Duration::from_secs(25);

/// One subtitle for the `<video>`: its WebVTT text, the name in the player's menu and whether it
/// goes on as the title starts.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WebSubtitle {
    pub(crate) lang: String,
    pub(crate) title: String,
    pub(crate) select: bool,
    pub(crate) vtt: String,
}

/// The subtitles sent to the page for one source.
#[derive(Default)]
struct Sent {
    count: usize,
    one_is_on: bool,
}

/// How long until the add-ons that gave no subtitles are asked again (at once in the tests).
const ASK_AGAIN_AFTER: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    subtitle_files::ASK_AGAIN_AFTER
};

/// Whether the worker may download this subtitle: `autopick::browser_url_allowed`, the same
/// rule as for sources. The native tests' mock server lives on loopback, so there it may too.
fn fetchable(url: &str) -> bool {
    autopick::browser_url_allowed(url) || (cfg!(test) && url.starts_with("http://127.0.0.1:"))
}

impl Web {
    /// What this browser decodes, as the page measured it (`web_caps`).
    pub(crate) fn caps(&self) -> BrowserCaps {
        self.caps.lock().unwrap().clone()
    }

    /// The language of whoever is using Tutio (`Store::language`).
    fn language(&self) -> String {
        let active = self.profile();
        let store = self.store.lock().unwrap();
        store.language(active).ok().flatten().unwrap_or_default()
    }

    /// What whoever is using Tutio plays with.
    fn prefs(&self) -> PlayerPrefs {
        let active = self.profile();
        PlayerPrefs::read(&self.store.lock().unwrap(), active)
    }

    fn source_prefs(&self, id: &str, binge: Option<Binge>) -> Prefs {
        Prefs {
            hdr: self.caps().hdr,
            ..self
                .prefs()
                .source_prefs(&self.language(), id, binge, false)
        }
    }

    /// The manual list: every add-on's sources for `id`, sent to the page as each add-on answers
    /// (`streams` events under `channel`), only the ones this browser plays; `onlyInApp` is how
    /// many more of them the apps would (R-PLAY-12). Answers how many add-ons were asked.
    pub(crate) async fn streams(self: &Rc<Self>, a: &Value) -> Result<usize, String> {
        let (kind, id): (String, String) = (arg(a, "kind")?, arg(a, "id")?);
        let channel: String = arg(a, "channel")?;
        self.tmdb
            .check_kids_title(&self.store, self.profile(), &kind, &id)
            .await?;
        let addons = self.enabled_addons();
        let caps = self.caps();
        // What the title's page already gathered comes first: those aren't asked twice.
        let (kept, left) = self.sources.gathered(&addons, &kind, &id);
        let rest = aggregate::streams_from_all(&self.client, &left, &kind, &id);
        let mut results = std::pin::pin!(futures::stream::iter(kept).chain(rest));
        let mut count = 0;
        while let Some(mut result) = results.next().await {
            count += 1;
            self.sources.list(&addons, &kind, &id, &result);
            let mut only_in_app = 0;
            if let Outcome::Ok { data } = &mut result.outcome {
                data.retain(|s| {
                    let plays = autopick::browser_playable(s, &caps);
                    // What isn't a video (YouTube, a page of another site) plays in no app.
                    if plays.is_err_and(|why| why != Unplayable::NotVideo) {
                        only_in_app += 1;
                    }
                    plays.is_ok()
                });
            }
            let payload = serde_json::json!({ "channel": channel, "result": result, "onlyInApp": only_in_app });
            self.host.emit_with("streams", payload);
        }
        self.ask_behind(Box::pin(std::future::ready(())));
        Ok(count)
    }

    /// Automatic mode: the next batch of sources this browser plays, best first, without the
    /// ones in `exclude` (tried already).
    pub(crate) async fn auto_sources(self: &Rc<Self>, a: &Value) -> Result<Vec<Candidate>, String> {
        let (kind, id): (String, String) = (arg(a, "kind")?, arg(a, "id")?);
        let exclude: Option<Vec<String>> = arg(a, "exclude")?;
        let binge: Option<Binge> = arg(a, "binge")?;
        self.tmdb
            .check_kids_title(&self.store, self.profile(), &kind, &id)
            .await?;
        let minutes: Option<f64> = arg(a, "minutes")?;
        let beside: Option<Stream> = arg(a, "beside")?;
        let ahead = arg::<Option<bool>>(a, "ahead")?.unwrap_or(false);
        let mut prefs = self.source_prefs(&id, binge);
        prefs.secs = minutes.map(|m| m * 60.0);
        prefs.too_heavy = arg(a, "tooHeavy")?;
        let (addons, caps) = (self.enabled_addons(), self.caps());
        let down = sources::down(&self.store, &self.client, &addons);
        let ask = Ask {
            client: &self.client,
            addons: &addons,
            kind: &kind,
            id: &id,
            prefs: &prefs,
            browser: Some(&caps),
            timing: Timing::default(),
            down: &down,
        };
        let history = sources::history(&self.store.lock().unwrap(), &self.here());
        let exclude = exclude.unwrap_or_default();
        self.sources
            .auto_batch(ask, &exclude, beside.as_ref(), ahead, &history, |work| {
                self.ask_behind(work)
            })
            .await
            .map_err(|e| e.to_string())
    }

    /// Whether anything answers out there: asked when a source fails, before it is blamed.
    pub(crate) async fn addons_answer(&self) -> bool {
        let addons = self.enabled_addons();
        self.client.any_answers(&addons).await
    }

    /// The add-ons are asked in the background: whoever waits may stop before the last answers.
    /// Once it is over, how each of them answered is written down.
    fn ask_behind(self: &Rc<Self>, work: BoxFuture<()>) {
        let web = self.clone();
        self.host.spawn(Box::pin(async move {
            work.await;
            sources::keep_heard(&web.store, &web.client, &web.enabled_addons()).await;
        }));
    }

    /// Gathers `id`'s sources ahead of time (the title whose page is open, or the next episode
    /// during this one's credits): a play meanwhile joins it.
    /// Answers how many add-ons had any.
    pub(crate) async fn prefetch_sources(self: &Rc<Self>, a: &Value) -> Result<usize, String> {
        let (kind, id): (String, String) = (arg(a, "kind")?, arg(a, "id")?);
        self.tmdb
            .check_kids_title(&self.store, self.profile(), &kind, &id)
            .await?;
        let prefs = self.source_prefs(&id, None);
        let (addons, caps) = (self.enabled_addons(), self.caps());
        let down = sources::down(&self.store, &self.client, &addons);
        let ask = Ask {
            client: &self.client,
            addons: &addons,
            kind: &kind,
            id: &id,
            prefs: &prefs,
            browser: Some(&caps),
            timing: Timing::default(),
            down: &down,
        };
        let gathering = self.sources.gathering(&ask, |work| self.ask_behind(work));
        Ok(gathering.wait_for_all().await.len())
    }

    /// Who watches: what automatic mode learns is kept by them. A page isn't told which network
    /// it is on.
    fn here(&self) -> Here {
        Here {
            profile: self.profile(),
            network: None,
            mobile: false,
        }
    }

    /// The player reports how each attempt went, and for which title when the source was picked
    /// by hand (`pickedFor`): this is what makes automatic mode learn.
    pub(crate) fn source_report(&self, a: &Value) -> Result<(), String> {
        let source: Candidate = arg(a, "source")?;
        let (went, ms): (Went, u64) = (arg(a, "went")?, arg(a, "ms")?);
        let picked_for: Option<PickedFor> = arg(a, "pickedFor")?;
        let here = self.here();
        if let Some(title) = picked_for.filter(|_| went == Went::Played) {
            let prefs = self.source_prefs(&title.id, None);
            let (addons, caps) = (self.enabled_addons(), self.caps());
            let ask = Ask {
                client: &self.client,
                addons: &addons,
                kind: &title.kind,
                id: &title.id,
                prefs: &prefs,
                browser: Some(&caps),
                timing: Timing::default(),
                down: &[],
            };
            let store = self.store.lock().unwrap();
            let picked = self.sources.picked(&store, &here, &ask, &source);
            if let Err(e) = picked {
                tracing::warn!(error = %e, "a pick by hand taught nothing");
            }
        }
        let report = Report {
            source: &source,
            went,
            ms,
        };
        let store = self.store.lock().unwrap();
        self.sources.report(&store, &here, &report).map_err(err)
    }

    /// The player left a source that had played: how it went on teaches how heavy a film its
    /// server keeps up with.
    pub(crate) fn source_ran(&self, a: &Value) -> Result<(), String> {
        let (source, watched): (Candidate, Watched) = (arg(a, "source")?, arg(a, "watched")?);
        let store = self.store.lock().unwrap();
        let told = self.sources.ran(&store, &self.here(), &source, &watched);
        told.map_err(err)
    }

    pub(crate) fn source_stats_clear(&self) -> Result<(), String> {
        sources::forget_history(&self.store, &self.client, &self.sources).map_err(err)
    }

    /// How each installed add-on that gives sources has answered and played here (R-ADD-12).
    pub(crate) fn sources_health(&self, utc_offset: i32) -> Result<Vec<AddonHealth>, String> {
        let addons = self.addons.lock().unwrap().clone();
        sources::health(&self.store, &self.client, &addons, utc_offset).map_err(err)
    }

    /// The subtitles for the title playing: the source's own first, then the subtitle add-ons',
    /// each with the person's languages first, one maybe switched on (`tutio_core::subtitles`),
    /// downloaded and turned into WebVTT. Each is sent to the page once it and those before it are
    /// here (`subtitles` events under `channel`); those that fail to download or convert are left
    /// out. The add-ons that gave no answer are asked once more, a while later, unless another
    /// source plays by then. Answers how many were sent.
    pub(crate) async fn web_subtitles(&self, a: &Value) -> Result<usize, String> {
        let channel: String = arg(a, "channel")?;
        let kind: Option<String> = arg(a, "kind")?;
        let video_id: Option<String> = arg(a, "videoId")?;
        let stream: Stream = arg(a, "stream")?;
        let own = vec![(String::new(), stream.subtitles.clone())];
        let mut sent = Sent::default();
        let Some((kind, video_id)) = kind.zip(video_id) else {
            self.send_subtitles(&channel, &stream, vec![own], usize::MAX, &mut sent)
                .await;
            return Ok(sent.count);
        };
        let turn = self.subtitles_asked.get() + 1;
        self.subtitles_asked.set(turn);
        let ask = async |addons: &[Addon]| {
            let file_name = stream.behavior_hints.filename.as_deref();
            subtitle_files::from_addons(&self.client, addons, &kind, &video_id, file_name).await
        };
        let first = ask(&self.enabled_addons()).await;
        let groups = vec![own, first.given];
        self.send_subtitles(&channel, &stream, groups, usize::MAX, &mut sent)
            .await;
        if !first.silent.is_empty() {
            tutio_core::rt::sleep(ASK_AGAIN_AFTER).await;
            if self.subtitles_asked.get() == turn {
                let late = ask(&first.silent).await.given;
                let room = subtitles::MAX_ADDON_SUBTITLES.saturating_sub(sent.count);
                self.send_subtitles(&channel, &stream, vec![late], room, &mut sent)
                    .await;
            }
        }
        Ok(sent.count)
    }

    /// Ranks each of `groups` (each add-on's name and its subtitles), then downloads, converts and
    /// sends up to `room` of them for [`Self::web_subtitles`].
    async fn send_subtitles(
        &self,
        channel: &str,
        stream: &Stream,
        groups: Vec<Vec<(String, Vec<Subtitle>)>>,
        room: usize,
        sent: &mut Sent,
    ) {
        let language = self.language();
        let prefs = self.prefs();
        let choice = SubsChoice::from_setting(
            self.store
                .lock()
                .unwrap()
                .setting(&keys::subs_choice(self.profile()))
                .ok()
                .flatten()
                .as_deref(),
        );
        let wanted = subtitles::wanted_langs(&subtitles::sub_langs_for(
            prefs.sub_langs.as_deref(),
            &choice,
            &language,
        ));
        let mut ranked: Vec<_> = groups
            .into_iter()
            .flat_map(|answers| subtitles::rank_addon_subtitles(answers, &wanted))
            .take(room)
            .collect();
        // Only what a page may fetch (`autopick::browser_url_allowed`): an add-on's address
        // never reaches this computer or the home network from here.
        ranked.retain(|s| fetchable(&s.subtitle.url));
        // A `<video>` has no subtitle of its own on: one may go on unless the person said
        // no, or the audio is already in their language (`subtitles::switch_one_on`).
        let audio = subtitles::audio_lang(None, stream.label().as_deref(), &language);
        let may_select = subtitles::wants_subs(&choice, prefs.subs_off == Some(true));
        subtitles::switch_one_on(&mut ranked, &wanted, may_select, &audio);
        let client = &self.client;
        let deadline = tutio_core::rt::Instant::now() + SUBTITLES_WAIT;
        let mut converted = std::pin::pin!(
            futures::stream::iter(ranked)
                .map(|s| async move {
                    let url = &s.subtitle.url;
                    let fetch = subtitle_files::download(client, url, &[]);
                    let body = tutio_core::rt::timeout_at(deadline, fetch).await.ok()??;
                    let vtt =
                        subtitle_files::to_webvtt(&body, subtitle_files::format_of(url, &body))?;
                    Some((s, vtt))
                })
                .buffered(PARALLEL)
        );
        while let Some(here) = converted.next().await {
            let Some((s, vtt)) = here else { continue };
            // The first one allowed to go on that actually arrived does.
            let select = s.select && !sent.one_is_on;
            sent.one_is_on |= select;
            sent.count += 1;
            let lang = s.subtitle.lang;
            // The source's own have no add-on to be named after.
            let title = match s.addon_name {
                name if name.is_empty() => lang.clone(),
                name => name,
            };
            let subtitle = WebSubtitle {
                lang,
                title,
                select,
                vtt,
            };
            let payload = serde_json::json!({ "channel": channel, "subtitle": subtitle });
            self.host.emit_with("subtitles", payload);
        }
    }

    /// The parts to offer skipping (`tutio_core::skip`): a `<video>` reports no chapters, so
    /// these are AniSkip's, for anime. IntroDB answers no page but its own.
    pub(crate) async fn skip_segments(&self, a: &Value) -> Result<Vec<Segment>, String> {
        let (kind, video_id): (String, String) = (arg(a, "kind")?, arg(a, "videoId")?);
        let chapters: Vec<Chapter> =
            arg::<Option<Vec<Chapter>>>(a, "chapters")?.unwrap_or_default();
        let duration: f64 = arg(a, "duration")?;
        Ok(SkipTimes::new(self.client.clone())
            .without_introdb()
            .segments(&self.store, &kind, &video_id, &chapters, duration)
            .await)
    }
}
