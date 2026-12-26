//! Trakt and SIMKL: what a profile watches goes to the services it connected, and their history
//! and positions come back (requirements F-12, F-13; the integrations design, decisions C-1 to
//! C-8; rules R-TRK-* in `docs/product/jornadas-regras-estados.md`).
//!
//! - Only titles known by an IMDb (`tt…`) or TMDB (`tmdb:…`) id go out or come in ([`Target`],
//!   C-5): the rest is skipped in silence.
//! - The player tells the services when it starts, pauses and stops, with the percentage
//!   ([`Scrobbler`]): a stop at 80% or more counts as watched there. Marking a video seen by hand
//!   sends it as watched. A stop or a mark that can't be sent waits in the store's queue (C-7);
//!   a start or a pause that can't is dropped, since saying "watching now" hours later is wrong.
//! - Their history joins this profile's (union), positions follow the newest side, and
//!   unmarking here never deletes there (C-6, `store/trackers.rs`).
//! - A service failing never gets in the way of playing: every call here is best effort.
//!
//! Each client function is one request and one answer; when to poll and how often to import is
//! the shell's.

mod simkl;
mod trakt;

use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

pub use simkl::Simkl;
pub use trakt::Trakt;

use crate::addon::read_capped;
use crate::clock::{iso_from_secs, iso8601_secs, now};
use crate::error::{Error, Result};
use crate::store::{FINISHED_AT, Imported, Progress, SeenMark, Store};

/// A service a profile can connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    Trakt,
    Simkl,
}

impl Service {
    pub const ALL: [Service; 2] = [Service::Trakt, Service::Simkl];

    /// The name the store and the interface use (serde writes the same one).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trakt => "trakt",
            Self::Simkl => "simkl",
        }
    }

    pub fn parse(name: &str) -> Option<Service> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }
}

/// The percentage from which a stop counts as watched on both services (their own rule).
pub const SCROBBLE_AT: f64 = 0.8;

// ---- what goes out and comes in (C-5) ------------------------------------------------------

/// An id both services understand.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Id {
    /// `tt0903747`.
    Imdb(String),
    /// TMDB's number (a movie's or a series').
    Tmdb(u64),
}

impl Id {
    fn parse_imdb(s: &str) -> Option<Id> {
        let digits = s.strip_prefix("tt")?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| Id::Imdb(s.to_owned()))
    }

    /// The title's id as Tutio's add-ons write it (`tt…`, `tmdb:…`).
    fn local(&self) -> String {
        match self {
            Self::Imdb(id) => id.clone(),
            Self::Tmdb(n) => format!("tmdb:{n}"),
        }
    }

    /// The `ids` object of a request. Trakt wants TMDB's as a number, SIMKL as text.
    fn ids(&self, service: Service) -> Value {
        match (self, service) {
            (Self::Imdb(id), _) => json!({ "imdb": id }),
            (Self::Tmdb(n), Service::Trakt) => json!({ "tmdb": n }),
            (Self::Tmdb(n), Service::Simkl) => json!({ "tmdb": n.to_string() }),
        }
    }

    /// The id a service answered with: IMDb's first (what Cinemeta, the default catalog, keys
    /// by), else TMDB's. `None` when it has neither.
    pub(crate) fn from_remote(ids: &Value) -> Option<Id> {
        if let Some(id) = ids
            .get("imdb")
            .and_then(Value::as_str)
            .and_then(Id::parse_imdb)
        {
            return Some(id);
        }
        let tmdb = ids.get("tmdb")?;
        tmdb.as_u64()
            .or_else(|| tmdb.as_str().and_then(|s| s.parse().ok()))
            .filter(|n| *n > 0)
            .map(Id::Tmdb)
    }
}

/// A movie or an episode a service can be told about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    Movie(Id),
    Episode { show: Id, season: u32, number: u32 },
}

impl Target {
    /// The video `video_id` of a title of type `meta_type`, when both services can know it:
    /// a movie `tt…` or `tmdb:N`, an episode `tt…:S:E` or `tmdb:N:S:E` of a series. Any other
    /// id (an add-on's own: `kitsu:…`, a channel) is `None` and stays on this device (C-5).
    pub fn parse(video_id: &str, meta_type: &str) -> Option<Target> {
        let parts: Vec<&str> = video_id.split(':').collect();
        let (id, rest) = match parts.as_slice() {
            ["tmdb", n, rest @ ..] => (Id::Tmdb(n.parse().ok().filter(|n| *n > 0)?), rest),
            [id, rest @ ..] => (Id::parse_imdb(id)?, rest),
            [] => return None,
        };
        match (meta_type, rest) {
            ("movie", []) => Some(Target::Movie(id)),
            ("series", [season, number]) => Some(Target::Episode {
                show: id,
                season: season.parse().ok()?,
                number: number.parse().ok()?,
            }),
            _ => None,
        }
    }

    /// The video's id here (the inverse of [`Target::parse`]).
    pub fn video_id(&self) -> String {
        match self {
            Self::Movie(id) => id.local(),
            Self::Episode {
                show,
                season,
                number,
            } => format!("{}:{season}:{number}", show.local()),
        }
    }

    /// The title's id here: the movie's, or the episode's series'.
    pub fn meta_id(&self) -> String {
        match self {
            Self::Movie(id) | Self::Episode { show: id, .. } => id.local(),
        }
    }

    pub fn meta_type(&self) -> &'static str {
        match self {
            Self::Movie(_) => "movie",
            Self::Episode { .. } => "series",
        }
    }

    /// A scrobble's body: the movie, or the series and the episode's numbers.
    fn scrobble_body(&self, service: Service, percent: f64) -> Value {
        let percent = (percent * 100.0).clamp(0.0, 100.0);
        let percent = (percent * 100.0).round() / 100.0;
        match self {
            Self::Movie(id) => json!({ "movie": { "ids": id.ids(service) }, "progress": percent }),
            Self::Episode {
                show,
                season,
                number,
            } => json!({
                "show": { "ids": show.ids(service) },
                "episode": { "season": season, "number": number },
                "progress": percent,
            }),
        }
    }
}

/// The body that adds `items` (a video and when it was watched) to a service's history: movies
/// by their ids, episodes under their series and season. Both services take this shape.
fn history_body(service: Service, items: &[(Target, i64)]) -> Value {
    let mut movies = Vec::new();
    // Series in the order they first appear, each with its seasons in that order.
    type Seasons = Vec<(u32, Vec<Value>)>;
    let mut shows: Vec<(Id, Seasons)> = Vec::new();
    for (target, at) in items {
        let watched_at = iso_from_secs(*at);
        match target {
            Target::Movie(id) => {
                movies.push(json!({ "ids": id.ids(service), "watched_at": watched_at }));
            }
            Target::Episode {
                show,
                season,
                number,
            } => {
                let seasons = match shows.iter().position(|(s, _)| s == show) {
                    Some(i) => &mut shows[i].1,
                    None => {
                        shows.push((show.clone(), Vec::new()));
                        &mut shows.last_mut().expect("just pushed").1
                    }
                };
                let episodes = match seasons.iter().position(|(n, _)| n == season) {
                    Some(i) => &mut seasons[i].1,
                    None => {
                        seasons.push((*season, Vec::new()));
                        &mut seasons.last_mut().expect("just pushed").1
                    }
                };
                episodes.push(json!({ "number": number, "watched_at": watched_at }));
            }
        }
    }
    let shows: Vec<Value> = shows
        .into_iter()
        .map(|(id, seasons)| {
            let seasons: Vec<Value> = seasons
                .into_iter()
                .map(|(number, episodes)| json!({ "number": number, "episodes": episodes }))
                .collect();
            let mut show = json!({ "ids": id.ids(service), "seasons": seasons });
            // Whose numbers these are, for SIMKL to find the right title of an anime it splits
            // (it changes nothing for the other series).
            if service == Service::Simkl {
                let numbering = match id {
                    Id::Imdb(_) => "use_tvdb_anime_seasons",
                    Id::Tmdb(_) => "use_tmdb_seasons",
                };
                show[numbering] = json!(true);
            }
            show
        })
        .collect();
    json!({ "movies": movies, "shows": shows })
}

/// What a service knows of a profile: what it watched and where it stopped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remote {
    pub watched: Vec<RemoteWatch>,
    pub playback: Vec<RemotePlayback>,
}

/// A video the service has as watched.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteWatch {
    pub target: Target,
    /// The title's name (the series' for an episode).
    pub name: String,
    /// When it was last watched there (Unix seconds).
    pub at: i64,
}

/// Where the service says a video was paused.
#[derive(Debug, Clone, PartialEq)]
pub struct RemotePlayback {
    pub target: Target,
    pub name: String,
    /// How far, from 0 to 1.
    pub fraction: f64,
    /// The video's length there, when the service says.
    pub runtime_secs: Option<f64>,
    /// When it was paused there.
    pub at: i64,
}

/// What an import brought in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCounts {
    pub watched: usize,
    pub progress: usize,
    /// Older items left on the service to keep the account under its sync caps (R-TRK-4).
    pub left_out: usize,
}

/// Bring a service's history and positions into `profile` (C-6, see `Store::import_seen_mark`
/// and `Store::import_progress`), newest first, and only while the account stays
/// `IMPORT_HEADROOM` under the sync server's caps (`Store::import_budget`, R-TRK-4): what would
/// come past that stays on the service and is counted in `left_out` (only what would have been
/// added: what is already here, or older than a change here, is not). A position already here
/// still takes a newer one from the service, as that adds no row. One transaction: an import
/// that fails halfway leaves nothing.
pub fn apply_remote(store: &Store, profile: i64, remote: &Remote) -> Result<ImportCounts> {
    let mut watched: Vec<&RemoteWatch> = remote.watched.iter().collect();
    watched.sort_by_key(|w| std::cmp::Reverse(w.at));
    let mut playback: Vec<&RemotePlayback> = remote.playback.iter().collect();
    playback.sort_by_key(|p| std::cmp::Reverse(p.at));
    store.atomically(|| {
        let (mut seen_room, mut progress_room) = store.import_budget()?;
        let mut counts = ImportCounts::default();
        for w in watched {
            let mark = SeenMark {
                item_id: w.target.video_id(),
                meta_id: w.target.meta_id(),
                meta_type: w.target.meta_type().into(),
                name: w.name.clone(),
                marked_at: w.at,
            };
            match store.import_seen_mark(profile, &mark, seen_room > 0)? {
                Imported::Added => {
                    counts.watched += 1;
                    seen_room -= 1;
                }
                Imported::Updated => counts.watched += 1,
                Imported::NoRoom => counts.left_out += 1,
                Imported::Skipped => {}
            }
        }
        for p in playback {
            let row = Progress {
                video_id: p.target.video_id(),
                meta_id: p.target.meta_id(),
                meta_type: p.target.meta_type().into(),
                name: p.name.clone(),
                poster: None,
                background: None,
                position_secs: 0.0,
                duration_secs: p.runtime_secs.unwrap_or(0.0),
                updated_at: p.at,
                stream: None,
            };
            match store.import_progress(profile, &row, p.fraction, progress_room > 0)? {
                Imported::Added => {
                    counts.progress += 1;
                    progress_room -= 1;
                }
                Imported::Updated => counts.progress += 1,
                Imported::NoRoom => counts.left_out += 1,
                Imported::Skipped => {}
            }
        }
        Ok(counts)
    })
}

// ---- the player's side ---------------------------------------------------------------------

/// What the player is doing when it saves a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playback {
    Playing,
    Paused,
    /// Left the video: closed, finished, or moved on to another.
    Stopped,
}

impl Playback {
    pub fn parse(s: &str) -> Option<Playback> {
        match s {
            "playing" => Some(Self::Playing),
            "paused" => Some(Self::Paused),
            "stopped" => Some(Self::Stopped),
            _ => None,
        }
    }
}

/// What to tell the services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scrobble {
    Start,
    Pause,
    Stop,
    /// Left long after it was paused past [`SCROBBLE_AT`]: seen when it was paused (Unix seconds).
    /// The services would date a stop now.
    SeenAt(i64),
}

impl Scrobble {
    fn path(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Pause => "pause",
            Self::Stop | Self::SeenAt(_) => "stop",
        }
    }
}

/// Turns the player's saves into what the services are told, once per change: a start when a
/// video plays (or plays again), a pause when it pauses, a stop when it is left. Saves that
/// change nothing (the periodic ones while playing), saves at the very start (the player
/// queuing the next episode at 0) and a second stop of a video already finished say nothing.
#[derive(Debug, Default)]
pub struct Scrobbler {
    current: Option<Told>,
    /// The last video stopped past [`SCROBBLE_AT`]: the services have it as watched.
    finished: Option<(i64, String)>,
}

/// What the services were last told: about which video, for which profile, where it was (a
/// fraction of it) and when (Unix seconds).
#[derive(Debug)]
struct Told {
    profile: i64,
    video_id: String,
    what: Scrobble,
    fraction: f64,
    at: i64,
}

/// A pause older than this (seconds) is what a film left where it was paused is dated by: well
/// within what an import still takes for this app's own stop (`SAME_STOP_AFTER`).
const PAUSED_LONG: i64 = 300;

impl Scrobbler {
    /// [`Self::step`] for a film that is where it was last saved. Left while paused, it has a
    /// place the services know, dated by the pause: a stop would date it now, and the next import
    /// would bring it back over what was watched on another device since. From [`SCROBBLE_AT`] on
    /// it still counts as watched, but back then.
    pub fn step_unmoved(
        &mut self,
        profile: i64,
        video_id: &str,
        fraction: f64,
        playback: Playback,
    ) -> Option<Scrobble> {
        let paused_at = self
            .current
            .as_ref()
            .filter(|t| t.profile == profile && t.video_id == video_id)
            .filter(|t| t.what == Scrobble::Pause)
            .map(|t| t.at);
        let what = self.step(profile, video_id, fraction, playback)?;
        match paused_at {
            Some(at) if what == Scrobble::Stop => {
                if fraction < SCROBBLE_AT {
                    None
                } else if now() - at > PAUSED_LONG {
                    Some(Scrobble::SeenAt(at))
                } else {
                    Some(what)
                }
            }
            _ => Some(what),
        }
    }

    pub fn step(
        &mut self,
        profile: i64,
        video_id: &str,
        fraction: f64,
        playback: Playback,
    ) -> Option<Scrobble> {
        if !fraction.is_finite() || fraction <= 0.0 {
            return None;
        }
        let last = self
            .current
            .as_ref()
            .filter(|t| t.profile == profile && t.video_id == video_id);
        let told = last.map(|t| t.what);
        let elsewhere = last.is_some_and(|t| t.fraction != fraction);
        let mut tell = |s: Option<Scrobble>| {
            self.current = s.map(|what| Told {
                profile,
                video_id: video_id.to_owned(),
                what,
                fraction,
                at: now(),
            });
        };
        match playback {
            Playback::Playing => {
                if told == Some(Scrobble::Start) {
                    return None;
                }
                tell(Some(Scrobble::Start));
                // Playing it again: a later stop counts as another viewing.
                if self.finished.as_ref() == Some(&(profile, video_id.to_owned())) {
                    self.finished = None;
                }
                Some(Scrobble::Start)
            }
            Playback::Paused => {
                // Moved while paused: that place too, as leaving it there says nothing more.
                let moved = told == Some(Scrobble::Pause) && elsewhere;
                if told != Some(Scrobble::Start) && !moved {
                    return None;
                }
                tell(Some(Scrobble::Pause));
                Some(Scrobble::Pause)
            }
            Playback::Stopped => {
                let watched = fraction >= SCROBBLE_AT;
                let already = self.finished.as_ref() == Some(&(profile, video_id.to_owned()));
                let open = told.is_some();
                if open {
                    tell(None);
                }
                // Finished without being seen to play (skipped to the end): still watched.
                if !(open || watched) || (watched && already) {
                    return None;
                }
                if watched {
                    self.finished = Some((profile, video_id.to_owned()));
                }
                Some(Scrobble::Stop)
            }
        }
    }
}

// ---- talking to them -----------------------------------------------------------------------

/// Each request's time limit.
const REQUEST_LIMIT: Duration = Duration::from_secs(15);
/// The largest answer read: a long history fits well within it.
const MAX_BODY: usize = 32 * 1024 * 1024;

/// A status and a body.
struct Answer {
    status: u16,
    body: Vec<u8>,
    /// How many pages a paginated answer has (Trakt's `X-Pagination-Page-Count`).
    pages: Option<u32>,
}

impl Answer {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    fn json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|e| Error::Parse(url.to_owned(), e))
    }

    /// What sending something to a service came to.
    fn outcome(&self) -> Outcome {
        match self.status {
            200..=299 | 409 => Outcome::Done,
            401 => Outcome::Unauthorized,
            400 | 404 | 422 => Outcome::Refused,
            // Down or busy, or it turns the app or the account away for now (412, 420, 423). 403
            // is about the app's key or a wall in front of the service (a VPN's address), and
            // connecting again wouldn't help.
            _ => Outcome::Retry,
        }
    }
}

async fn send(req: reqwest::RequestBuilder, url: &str) -> Result<Answer> {
    let res = req
        .timeout(REQUEST_LIMIT)
        .send()
        .await
        .map_err(|e| Error::http(url.to_owned(), e))?;
    let status = res.status().as_u16();
    let pages = res
        .headers()
        .get("x-pagination-page-count")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok());
    let body = read_capped(res, url, MAX_BODY).await?;
    Ok(Answer {
        status,
        body,
        pages,
    })
}

/// What sending something came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Taken (or already there: a second stop of the same video is answered with 409).
    Done,
    /// The token is no good: refresh it, or connect again.
    Unauthorized,
    /// The service is down, busy or not taking this account's changes now: try again later.
    Retry,
    /// It will never take this (an id it doesn't know, a stop under 1%).
    Refused,
}

/// A code to show while connecting: the person types `user_code` at `verification_url`.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceCode {
    /// What polling asks about. Not shown.
    pub device_code: String,
    pub user_code: String,
    pub verification_url: String,
    /// Seconds between polls.
    pub interval: u64,
    /// Seconds before the code stops working.
    pub expires_in: u64,
}

/// A service's tokens. No `Debug`: they never reach a log.
#[derive(Clone, PartialEq)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>,
}

/// Where a connection stands after one poll.
#[derive(Clone, PartialEq)]
pub enum Poll {
    /// Not approved yet.
    Pending,
    /// Approved: connected.
    Done(Tokens),
    /// Polled too fast: wait longer.
    SlowDown,
    /// The code ran out (or was used): start again.
    Expired,
    /// The person said no.
    Denied,
}

/// Where a connection attempt stands, as Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Connecting {
    Pending,
    SlowDown,
    Connected,
    Expired,
    Denied,
}

/// The services this build can reach (each needs its client id, built in), and what the
/// app needs from both. Cheap to share.
pub struct Trackers {
    pub trakt: Option<Trakt>,
    pub simkl: Option<Simkl>,
    /// Held while a token is refreshed: Trakt hands out a new refresh token each time, and on
    /// SIMKL each refresh ends the access token before it; two at once would undo each other.
    refreshing: futures::lock::Mutex<()>,
    /// Held while a service's waiting marks are sent: two at once would send the same ones, and
    /// Trakt counts each as another viewing.
    sending: [futures::lock::Mutex<()>; Service::ALL.len()],
}

/// Seconds before an access token runs out from which it is renewed.
const RENEW_BEFORE: i64 = 24 * 3600;
/// Seen marks sent in one request.
const MARKS_PER_REQUEST: usize = 100;
/// How long a watched stop has to reach the service before the mark kept in its place may go.
const STOP_HAS: i64 = 60;

impl Trackers {
    pub fn new(trakt: Option<Trakt>, simkl: Option<Simkl>) -> Self {
        Self {
            trakt,
            simkl,
            refreshing: futures::lock::Mutex::new(()),
            sending: Default::default(),
        }
    }

    pub fn available(&self, service: Service) -> bool {
        match service {
            Service::Trakt => self.trakt.is_some(),
            Service::Simkl => self.simkl.is_some(),
        }
    }

    fn unavailable() -> Error {
        Error::Invalid("tracker_unavailable".into())
    }

    /// A new code to connect `service` with.
    pub async fn device_code(&self, service: Service) -> Result<DeviceCode> {
        match service {
            Service::Trakt => {
                self.trakt
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .device_code()
                    .await
            }
            Service::Simkl => {
                self.simkl
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .device_code()
                    .await
            }
        }
    }

    /// Ask whether `code` was approved; when it was, `profile` is connected (a kids profile
    /// never is: R-TRK-6).
    pub async fn poll(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        service: Service,
        code: &str,
    ) -> Result<Connecting> {
        if !lock(store)?.may_connect_services(profile)? {
            return Err(Error::Invalid("kids_profile".into()));
        }
        let poll = match service {
            Service::Trakt => {
                self.trakt
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .poll(code)
                    .await?
            }
            Service::Simkl => {
                self.simkl
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .poll(code)
                    .await?
            }
        };
        let tokens = match poll {
            Poll::Pending => return Ok(Connecting::Pending),
            Poll::SlowDown => return Ok(Connecting::SlowDown),
            Poll::Expired => return Ok(Connecting::Expired),
            Poll::Denied => return Ok(Connecting::Denied),
            Poll::Done(tokens) => tokens,
        };
        // The name is a nicety: a connection without it still works.
        let username = match service {
            Service::Trakt => {
                self.trakt
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .username(&tokens.access_token)
                    .await
            }
            Service::Simkl => {
                self.simkl
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .username(&tokens.access_token)
                    .await
            }
        }
        .ok()
        .flatten();
        let s = lock(store)?;
        if !s.may_connect_services(profile)? {
            return Err(Error::Invalid("kids_profile".into()));
        }
        s.connect_tracker(
            profile,
            service.as_str(),
            &tokens.access_token,
            tokens.refresh_token.as_deref(),
            tokens.expires_at,
            username.as_deref(),
        )?;
        Ok(Connecting::Connected)
    }

    /// A working access token for `profile` on `service`, renewed first when it is about to
    /// run out. `None`: not connected, a kids profile, or waiting to be connected again.
    async fn token(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        service: Service,
    ) -> Result<Option<String>> {
        let account = {
            let s = lock(store)?;
            if !s.may_connect_services(profile)? {
                return Ok(None);
            }
            s.tracker_account(profile, service.as_str())?
        };
        let Some(account) = account else {
            return Ok(None);
        };
        if account.needs_reconnect {
            return Ok(None);
        }
        let due = account
            .expires_at
            .is_some_and(|at| now() >= at - RENEW_BEFORE);
        if due {
            return self
                .renew(store, profile, service, &account.access_token)
                .await;
        }
        Ok(Some(account.access_token))
    }

    /// Renew `service`'s token (`stale` is the one that stopped working). A refusal leaves the
    /// connection waiting to be made again (C-7); a failure to reach the service keeps the old
    /// token.
    async fn renew(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        service: Service,
        stale: &str,
    ) -> Result<Option<String>> {
        if !self.available(service) {
            return Ok(None);
        }
        let _turn = self.refreshing.lock().await;
        // Another call may have renewed it while this one waited.
        let account = lock(store)?.tracker_account(profile, service.as_str())?;
        let Some(account) = account.filter(|a| !a.needs_reconnect) else {
            return Ok(None);
        };
        if account.access_token != stale
            && account
                .expires_at
                .is_none_or(|at| now() < at - RENEW_BEFORE)
        {
            return Ok(Some(account.access_token));
        }
        let Some(refresh) = account.refresh_token else {
            lock(store)?.tracker_needs_reconnect(profile, service.as_str())?;
            return Ok(None);
        };
        let renewed = match (service, &self.trakt, &self.simkl) {
            (Service::Trakt, Some(trakt), _) => trakt.refresh(&refresh).await?,
            (Service::Simkl, _, Some(simkl)) => simkl.refresh(&refresh).await?,
            _ => return Ok(None),
        };
        match renewed {
            Some(tokens) => {
                lock(store)?.renew_tracker_tokens(
                    profile,
                    service.as_str(),
                    &tokens.access_token,
                    tokens.refresh_token.as_deref(),
                    tokens.expires_at,
                )?;
                Ok(Some(tokens.access_token))
            }
            None => {
                lock(store)?.tracker_needs_reconnect(profile, service.as_str())?;
                Ok(None)
            }
        }
    }

    /// Run `op` with a token; a token refused once is renewed and tried again, and
    /// refused for good marks the connection for reconnecting. `None`: no token to try.
    async fn with_token<F, Fut>(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        service: Service,
        op: F,
    ) -> Result<Option<Outcome>>
    where
        F: Fn(String) -> Fut,
        Fut: std::future::Future<Output = Result<Outcome>>,
    {
        let Some(token) = self.token(store, profile, service).await? else {
            return Ok(None);
        };
        let outcome = op(token.clone()).await?;
        if outcome != Outcome::Unauthorized {
            return Ok(Some(outcome));
        }
        if let Some(fresh) = self.renew(store, profile, service, &token).await? {
            let again = op(fresh).await?;
            if again != Outcome::Unauthorized {
                return Ok(Some(again));
            }
        }
        lock(store)?.tracker_needs_reconnect(profile, service.as_str())?;
        Ok(Some(Outcome::Unauthorized))
    }

    /// Forget `profile`'s connection to `service` on this device, with what waited to be sent.
    /// The service is also asked to end the session (best effort: nothing on it is deleted, and
    /// the local forget never waits on it working).
    pub async fn disconnect(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        service: Service,
    ) -> Result<()> {
        let account = {
            let s = lock(store)?;
            let account = s.tracker_account(profile, service.as_str())?;
            s.disconnect_tracker(profile, service.as_str())?;
            account
        };
        let Some(account) = account else {
            return Ok(());
        };
        // Trakt revokes by access token; SIMKL takes either half and ends both.
        let _ = match (service, &self.trakt, &self.simkl) {
            (Service::Trakt, Some(trakt), _) => trakt.revoke(&account.access_token).await,
            (Service::Simkl, _, Some(simkl)) => {
                let token = account.refresh_token.unwrap_or(account.access_token);
                simkl.revoke(&token).await
            }
            _ => Ok(()),
        };
        Ok(())
    }

    /// The services `profile` is connected to on this device.
    fn connected(&self, store: &Mutex<Store>, profile: i64) -> Result<Vec<Service>> {
        let s = lock(store)?;
        if !s.may_connect_services(profile)? {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for service in Service::ALL {
            if self.available(service) && s.tracker_account(profile, service.as_str())?.is_some() {
                out.push(service);
            }
        }
        Ok(out)
    }

    /// Tell every service `profile` connected what the player did with `video_id`. A stop that
    /// counts as watched is first kept in the queue as a seen mark, dated now, which goes when
    /// the service has taken the stop: closing the app halfway loses nothing. The rest is
    /// dropped when it fails (C-7). Never fails: playing goes on whatever happens.
    pub async fn scrobble(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        video_id: &str,
        meta_type: &str,
        fraction: f64,
        what: Scrobble,
    ) {
        let Some(target) = Target::parse(video_id, meta_type) else {
            return;
        };
        if let Scrobble::SeenAt(at) = what {
            let mark = SeenMark {
                item_id: video_id.to_owned(),
                meta_id: String::new(),
                meta_type: meta_type.to_owned(),
                name: String::new(),
                marked_at: at,
            };
            return self.mark_seen(store, profile, &[mark]).await;
        }
        let services = self.connected(store, profile).unwrap_or_default();
        let watched = what == Scrobble::Stop && fraction >= SCROBBLE_AT;
        if watched && let Ok(s) = lock(store) {
            for service in &services {
                let (service, at) = (service.as_str(), now());
                let _ =
                    s.hold_tracker_mark(profile, service, video_id, meta_type, at, at + STOP_HAS);
            }
        }
        for service in services {
            let body = target.scrobble_body(service, fraction);
            let sent = self
                .with_token(store, profile, service, |token| {
                    let body = body.clone();
                    async move {
                        match service {
                            Service::Trakt => {
                                self.trakt
                                    .as_ref()
                                    .ok_or_else(Self::unavailable)?
                                    .scrobble(&token, what, &body)
                                    .await
                            }
                            Service::Simkl => {
                                self.simkl
                                    .as_ref()
                                    .ok_or_else(Self::unavailable)?
                                    .scrobble(&token, what, &body)
                                    .await
                            }
                        }
                    }
                })
                .await;
            let taken = matches!(sent, Ok(Some(Outcome::Done | Outcome::Refused)));
            if watched && let Ok(s) = lock(store) {
                let mark = [video_id.to_owned()];
                let _ = if taken {
                    s.tracker_marks_done(profile, service.as_str(), &mark)
                } else {
                    s.tracker_marks_failed(profile, service.as_str(), &mark, 0, false)
                };
            }
            if let Err(e) = sent {
                tracing::debug!(service = service.as_str(), error = %e, "scrobble not sent");
            }
        }
    }

    /// Queue `marks` (seen by hand, or [`Scrobble::SeenAt`]) for every service `profile`
    /// connected, then send what is due. Marks of titles the services can't know are skipped (C-5).
    pub async fn mark_seen(&self, store: &Mutex<Store>, profile: i64, marks: &[SeenMark]) {
        let services = self.connected(store, profile).unwrap_or_default();
        if services.is_empty() {
            return;
        }
        if let Ok(s) = lock(store) {
            for mark in marks {
                if Target::parse(&mark.item_id, &mark.meta_type).is_none() {
                    continue;
                }
                let at = if mark.marked_at > 0 {
                    mark.marked_at
                } else {
                    now()
                };
                for service in &services {
                    let _ = s.queue_tracker_mark(
                        profile,
                        service.as_str(),
                        &mark.item_id,
                        &mark.meta_type,
                        at,
                    );
                }
            }
        }
        for service in services {
            let _ = self.flush(store, profile, service).await;
        }
    }

    /// Send the seen marks waiting for `service`. Ones it refuses for good leave the queue;
    /// ones it can't take now wait longer after each try.
    pub async fn flush(&self, store: &Mutex<Store>, profile: i64, service: Service) -> Result<()> {
        let _turn = self.sending[service as usize].lock().await;
        loop {
            let due =
                lock(store)?.due_tracker_marks(profile, service.as_str(), MARKS_PER_REQUEST)?;
            if due.is_empty() {
                return Ok(());
            }
            let ids: Vec<String> = due.iter().map(|m| m.item_id.clone()).collect();
            let items: Vec<(Target, i64)> = due
                .iter()
                .filter_map(|m| Some((Target::parse(&m.item_id, &m.meta_type)?, m.watched_at)))
                .collect();
            let body = history_body(service, &items);
            let sent = self
                .with_token(store, profile, service, |token| {
                    let body = body.clone();
                    async move {
                        match service {
                            Service::Trakt => {
                                self.trakt
                                    .as_ref()
                                    .ok_or_else(Self::unavailable)?
                                    .add_history(&token, &body)
                                    .await
                            }
                            Service::Simkl => {
                                self.simkl
                                    .as_ref()
                                    .ok_or_else(Self::unavailable)?
                                    .add_history(&token, &body)
                                    .await
                            }
                        }
                    }
                })
                .await;
            let tries = due.iter().map(|m| m.tries).max().unwrap_or(0);
            let s = lock(store)?;
            match sent {
                Ok(Some(Outcome::Done | Outcome::Refused)) => {
                    s.tracker_marks_done(profile, service.as_str(), &ids)?
                }
                // Not connected, or waiting to be connected again: the marks wait as they are.
                Ok(None | Some(Outcome::Unauthorized)) => {
                    s.tracker_marks_failed(profile, service.as_str(), &ids, 0, false)?;
                    return Ok(());
                }
                Ok(Some(Outcome::Retry)) | Err(_) => {
                    s.tracker_marks_failed(profile, service.as_str(), &ids, backoff(tries), true)?;
                    return sent.map(|_| ());
                }
            }
        }
    }

    /// Bring `service`'s history and positions into `profile` (F-13). Skipped while the
    /// service's own "last change" marker hasn't moved since the last import, unless `always`.
    pub async fn import(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        service: Service,
        always: bool,
    ) -> Result<ImportCounts> {
        let Some(mut token) = self.token(store, profile, service).await? else {
            return Err(Error::Invalid("tracker_not_connected".into()));
        };
        let account = lock(store)?.tracker_account(profile, service.as_str())?;
        let connected_at = account.as_ref().map(|a| a.connected_at);
        let left_out = account.as_ref().map_or(0, |a| a.left_out);
        let last = account.and_then(|a| a.imported_at.and(a.activity));
        // Not 403 (see `Answer::outcome`): it passes by itself, and the next import tries again.
        let is_unauth = |e: &Error| matches!(e, Error::Status(_, 401));
        let mut renewed = false;
        let mut activity = self.activity(service, &token).await;
        if activity.as_ref().is_err_and(is_unauth) {
            token = self
                .renew(store, profile, service, &token)
                .await?
                .ok_or_else(|| Error::Invalid("tracker_reconnect".into()))?;
            renewed = true;
            activity = self.activity(service, &token).await;
        }
        let activity = match activity {
            Ok(a) => a,
            Err(e) if is_unauth(&e) => {
                lock(store)?.tracker_needs_reconnect(profile, service.as_str())?;
                return Err(Error::Invalid("tracker_reconnect".into()));
            }
            Err(e) => return Err(e),
        };
        if !always && activity.is_some() && activity == last {
            return Ok(ImportCounts::default());
        }
        let mut remote = self.remote(service, &token, last.as_deref()).await;
        if remote.as_ref().is_err_and(is_unauth) && !renewed {
            token = self
                .renew(store, profile, service, &token)
                .await?
                .ok_or_else(|| Error::Invalid("tracker_reconnect".into()))?;
            remote = self.remote(service, &token, last.as_deref()).await;
        }
        let remote = match remote {
            Ok(r) => r,
            Err(e) if is_unauth(&e) => {
                lock(store)?.tracker_needs_reconnect(profile, service.as_str())?;
                return Err(Error::Invalid("tracker_reconnect".into()));
            }
            Err(e) => return Err(e),
        };
        let s = lock(store)?;
        // Disconnected, signed out or made a kids profile while the history was on its way.
        let still = s
            .tracker_account(profile, service.as_str())?
            .map(|a| a.connected_at);
        if still.is_none() || still != connected_at || !s.may_connect_services(profile)? {
            return Err(Error::Invalid("tracker_not_connected".into()));
        }
        let mut counts = apply_remote(&s, profile, &remote)?;
        // SIMKL told only what changed: what it kept before is still there.
        if service == Service::Simkl && last.is_some() {
            counts.left_out += usize::try_from(left_out).unwrap_or(0);
        }
        s.tracker_imported(
            profile,
            service.as_str(),
            now(),
            activity.as_deref(),
            counts.left_out,
        )?;
        Ok(counts)
    }

    async fn remote(&self, service: Service, token: &str, last: Option<&str>) -> Result<Remote> {
        match service {
            Service::Trakt => {
                self.trakt
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .remote(token)
                    .await
            }
            Service::Simkl => {
                self.simkl
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .remote(token, last)
                    .await
            }
        }
    }

    async fn activity(&self, service: Service, token: &str) -> Result<Option<String>> {
        match service {
            Service::Trakt => {
                self.trakt
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .activity(token)
                    .await
            }
            Service::Simkl => {
                self.simkl
                    .as_ref()
                    .ok_or_else(Self::unavailable)?
                    .activity(token)
                    .await
            }
        }
    }
}

/// How long a seen mark waits after its `tries`-th failure: a minute, doubling up to six hours.
fn backoff(tries: i64) -> i64 {
    (60_i64 << tries.clamp(0, 9)).min(6 * 3600)
}

fn lock(store: &Mutex<Store>) -> Result<std::sync::MutexGuard<'_, Store>> {
    store
        .lock()
        .map_err(|_| Error::Invalid("store_unavailable".into()))
}

/// The tokens in an OAuth answer (Trakt's and SIMKL's look alike). Trakt dates them; SIMKL
/// doesn't, so they count from now.
fn tokens(answer: &Answer, url: &str) -> Result<Tokens> {
    let v: Value = answer.json(url)?;
    let access_token = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "bad_answer: {} gave no token",
                crate::error::redact(url)
            ))
        })?
        .to_owned();
    let created = v["created_at"].as_i64().unwrap_or_else(now);
    Ok(Tokens {
        access_token,
        // An empty one is none: kept, it would replace the one that works.
        refresh_token: v["refresh_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(str::to_owned),
        expires_at: v["expires_in"].as_i64().map(|s| created.saturating_add(s)),
    })
}

/// The `error` an OAuth answer names (`authorization_pending`, `slow_down`...), if any.
fn error_code(answer: &Answer, url: &str) -> Option<String> {
    answer
        .json::<Value>(url)
        .ok()?
        .get("error")?
        .as_str()
        .map(str::to_owned)
}

/// An answer that came without what it should carry.
fn bad(url: &str) -> Error {
    Error::Invalid(format!(
        "bad_answer: {} left out what was asked",
        crate::error::redact(url)
    ))
}

/// A date from a service, in Unix seconds.
fn date(v: &Value) -> Option<i64> {
    v.as_str().and_then(iso8601_secs)
}

/// A season's or an episode's number.
fn number(v: &Value) -> Option<u32> {
    u32::try_from(v.as_u64()?).ok()
}

/// The fraction of a video a service's percentage stands for.
fn fraction(v: &Value) -> Option<f64> {
    v.as_f64()
        .map(|p| p / 100.0)
        .filter(|f| f.is_finite() && *f > 0.0 && *f < FINISHED_AT)
}

/// A title's name in a service's answer.
fn title(v: &Value) -> String {
    v.get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests;
