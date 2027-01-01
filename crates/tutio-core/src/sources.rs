//! Automatic mode on a device: the sources of a title gathered lately (kept a few minutes, so a
//! second batch or the next episode doesn't ask every add-on again), the batch the player tries,
//! and the reports that teach the ranking what plays here. The ranking itself is
//! [`crate::autopick`]; this is what the apps' shell and the browser's commands share.

use std::pin::pin;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::FutureExt;
use serde::{Deserialize, Serialize};

use crate::Addon;
use crate::addon::AddonClient;
use crate::aggregate::{AddonResult, Outcome};
use crate::autopick::learn::{self, Run, Start, Via};
use crate::autopick::{
    self, BrowserCaps, Candidate, Found, Gathering, History, Looks, Prefs, Sure, Timing,
};
use crate::error::{Error, Result};
use crate::health::{self, AddonHealth, Event, What};
use crate::rt::{self, BoxFuture};
use crate::store::Store;
use crate::types::Stream;

/// Gathered sources stay usable this long: a title's from when its page opened, the next
/// episode's from the credits, or the rest when the first batch failed. Debrid links expire after
/// hours.
const FRESH_FOR: Duration = Duration::from_secs(10 * 60);
/// Titles kept at once (this one, the next episode and the pages opened on the way).
const KEEP: usize = 8;
/// At most this many sources go to the player at once; it asks again (without the ones it
/// tried) when they all failed.
pub const BATCH: usize = 12;
/// Once the wait for the add-ons is over, how much longer the choice may wait for a look at a file
/// ([`Looks`]). Over recorded evenings less found fewer that play, and more found no other
/// (`docs/autopick.md`, *Reading the file*). Shorter than the player waits before it goes on down
/// its old list (`REASK_MS`).
const LOOK_FOR: Duration = Duration::from_millis(1200);

/// What a title's gathering is kept by. The add-on list is part of it: one turned off must not
/// keep serving sources.
fn key(addons: &[Addon], kind: &str, id: &str) -> String {
    let order: Vec<&str> = addons.iter().map(|a| a.transport_url.as_str()).collect();
    format!("{kind}|{id}|{}", order.join(","))
}

/// One title's sources, as a device asks for them.
#[derive(Clone, Copy)]
pub struct Ask<'a> {
    pub client: &'a AddonClient,
    /// The enabled add-ons, in the person's order.
    pub addons: &'a [Addon],
    pub kind: &'a str,
    pub id: &'a str,
    pub prefs: &'a Prefs,
    /// What this browser decodes (the web version); `None` in the apps.
    pub browser: Option<&'a BrowserCaps>,
    pub timing: Timing,
    /// The add-ons that stopped answering ([`down`]): asked like the others, and not waited for
    /// with something to play in hand.
    pub down: &'a [String],
}

impl Ask<'_> {
    fn key(&self) -> String {
        key(self.addons, self.kind, self.id)
    }

    /// Whether there is nothing at all to try in `found`, whatever failed already or was too heavy.
    fn has_none(&self, found: &[Found]) -> bool {
        let prefs = Prefs {
            too_heavy: None,
            ..self.prefs.clone()
        };
        batch(found, &History::default(), &prefs, &[], self.browser).is_empty()
    }

    /// Whether a browser's `<video>` plays the source (the apps play them all).
    fn plays(&self, s: &Stream) -> bool {
        self.browser
            .is_none_or(|caps| autopick::browser_playable(s, caps).is_ok())
    }
}

/// Sources gathered lately, or being gathered: a play joins the gathering its title's page
/// started, and a second batch doesn't ask every add-on again.
pub struct SourceCache {
    /// By [`Ask::key`], the oldest first.
    entries: Mutex<Vec<(String, Arc<Gathering>)>>,
    /// The sources in the list last opened by hand, and of which title ([`Ask::key`]): there
    /// nothing gathers.
    listed: Mutex<(String, Vec<Found>)>,
    looks: Arc<Looks>,
    /// The source whose picture came last ([`autopick::source_key`]), and on which network.
    playing: Mutex<Option<(String, Option<String>)>>,
    /// Counts the choices the player opens something from.
    openings: AtomicU64,
    /// How long an add-on that failed is left alone before a later play asks it again.
    ask_again_after: Duration,
}

impl Default for SourceCache {
    fn default() -> Self {
        Self::asking_again_after(Duration::from_secs(30))
    }
}

impl SourceCache {
    pub fn asking_again_after(ask_again_after: Duration) -> Self {
        Self {
            entries: Mutex::default(),
            listed: Mutex::default(),
            looks: Arc::default(),
            playing: Mutex::default(),
            openings: AtomicU64::default(),
            ask_again_after,
        }
    }

    /// Forgets what was gathered and seen: Settings cleared the history, or the account left this
    /// device. Asked while the store that forgets is still locked, so that no [`Self::report`]
    /// writes in between what was seen of the add-ons of before (their addresses may carry keys).
    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
        *self.listed.lock().unwrap() = Default::default();
        self.looks.clear();
        *self.playing.lock().unwrap() = None;
    }

    /// The title's gathering: the one under way or done lately, else a new one, whose requests
    /// `spawn` runs in the background. One that found nothing, or nothing this device would try,
    /// is worth no memory: the next try asks again. The add-ons that failed in one kept are asked
    /// again, beside whatever the others had.
    pub fn gathering(&self, ask: &Ask<'_>, spawn: impl FnOnce(BoxFuture<()>)) -> Arc<Gathering> {
        let key = ask.key();
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(k, g)| {
            g.age() < FRESH_FOR && !g.came_to_nothing(|found| *k == key && ask.has_none(found))
        });
        let kept = entries.iter().find(|(k, _)| *k == key);
        if let Some(g) = kept.map(|(_, g)| g.clone()) {
            drop(entries);
            if let Some(work) = g.ask_failed(ask.client, ask.kind, ask.id, self.ask_again_after) {
                spawn(work);
            }
            return g;
        }
        let (gathering, work) =
            Gathering::start(ask.client, ask.addons, ask.kind, ask.id, ask.down);
        entries.push((key, gathering.clone()));
        if entries.len() > KEEP {
            entries.remove(0);
        }
        drop(entries);
        spawn(work);
        gathering
    }

    /// For the list the person opens on a title's page: the answers its gathering has so far, and
    /// the add-ons still to ask (those that failed or had nothing among them). It gathers
    /// nothing itself.
    pub fn gathered(
        &self,
        addons: &[Addon],
        kind: &str,
        id: &str,
    ) -> (Vec<AddonResult<Vec<Stream>>>, Vec<Addon>) {
        let key = key(addons, kind, id);
        let entries = self.entries.lock().unwrap();
        let kept = entries
            .iter()
            .find(|(k, g)| *k == key && g.age() < FRESH_FOR);
        let mut found = kept.map(|(_, g)| g.so_far()).unwrap_or_default();
        let (mut answers, mut left) = (Vec::new(), Vec::new());
        for addon in addons {
            match found
                .iter()
                .position(|f| f.addon_url == addon.transport_url)
            {
                Some(i) => answers.push(AddonResult::new(addon, Ok(found.swap_remove(i).streams))),
                None => left.push(addon.clone()),
            }
        }
        (answers, left)
    }

    /// An add-on's answer in the list of sources somebody opened: what a pick there is compared
    /// with ([`Self::picked`]).
    pub fn list(&self, addons: &[Addon], kind: &str, id: &str, answer: &AddonResult<Vec<Stream>>) {
        let Outcome::Ok { data } = &answer.outcome else {
            return;
        };
        let key = key(addons, kind, id);
        let mut listed = self.listed.lock().unwrap();
        if listed.0 != key {
            *listed = (key, Vec::new());
        }
        let place = |a: &Addon| a.transport_url == answer.addon_url;
        let Some(position) = addons.iter().position(place) else {
            return;
        };
        listed.1.retain(|f| f.addon_url != answer.addon_url);
        listed.1.push(Found {
            addon_url: answer.addon_url.clone(),
            addon_name: answer.addon_name.clone(),
            position,
            streams: data.clone(),
        });
    }

    /// Somebody picked `stream` by hand for the title, and it plays: automatic mode learns what
    /// it would have played in its place, and why that wasn't it (`autopick::habits`). Nothing
    /// when both agree, or when the other sources are no longer known. Asked before the pick's own
    /// [`Self::report`], which would speak for it; one that failed earlier tonight is out of the
    /// comparison by its record.
    pub fn picked(
        &self,
        store: &Store,
        here: &Here,
        ask: &Ask<'_>,
        source: &Candidate,
    ) -> Result<()> {
        let key = ask.key();
        let entries = self.entries.lock().unwrap();
        let gathered = entries.iter().find(|(k, _)| *k == key);
        let mut found = gathered.map(|(_, g)| g.so_far()).unwrap_or_default();
        drop(entries);
        if found.is_empty() {
            let listed = self.listed.lock().unwrap();
            if listed.0 == key {
                found.clone_from(&listed.1);
            }
        }
        let mut history = history(store, here);
        history.checks = self.looks.seen();
        let own = batch(&found, &history, ask.prefs, &[], ask.browser);
        let same = autopick::source_key(&source.stream);
        let Some(own) = own.first() else {
            return Ok(());
        };
        if same.is_empty() || autopick::source_key(&own.stream) == same {
            return Ok(());
        }
        let of = |c: &Candidate| (c.addon_url.clone(), c.stream.clone());
        let (picked, own) = (of(source), of(own));
        let changed = autopick::habits_after(
            &history,
            ask.prefs,
            (&picked.0, &picked.1),
            (&own.0, &own.1),
        );
        store.save_source_habits(here.profile, &changed)
    }

    /// The player reports how an attempt went, and what was seen meanwhile of the sources it
    /// never came to is told with it: this is what makes automatic mode learn.
    pub fn report(&self, store: &Store, here: &Here, report: &Report<'_>) -> Result<()> {
        let key = autopick::source_key(&report.source.stream);
        let named = self.named(report.source);
        let report = Report {
            source: &named,
            ..*report
        };
        self.looks.told(&key);
        let played = report.went == Went::Played;
        store.record_source_attempt(&key, played)?;
        store.record_health(&report.events())?;
        report.teach(store, here)?;
        if !played {
            // Another one opens now, maybe one of them.
            return Ok(());
        }
        *self.playing.lock().unwrap() = Some((key, here.network.clone()));
        for (whose, check) in self.looks.untold() {
            let via = Via {
                addon_url: &whose.addon_url,
                torrent: false,
                servers: &whose.servers,
            };
            store.record_heard(&learn::look_lessons(&history(store, here), via, &check))?;
        }
        Ok(())
    }

    /// The player left a source that had played: whether this network and its server kept up with
    /// the film says which film they will keep up with (`autopick::learn`). Nothing when it was
    /// left on another network than it started on: which of them it stopped on, nobody knows.
    pub fn ran(
        &self,
        store: &Store,
        here: &Here,
        source: &Candidate,
        watched: &Watched,
    ) -> Result<()> {
        let on = (autopick::source_key(&source.stream), here.network.clone());
        if self.playing.lock().unwrap().as_ref() != Some(&on) {
            return Ok(());
        }
        let source = self.named(source);
        let Some(via) = via(&source) else {
            return Ok(());
        };
        let run = Run {
            secs: watched.secs,
            waits: watched.waits,
            waited: watched.waited,
            ..Run::of(&source.stream, watched.episode, watched.length)
        };
        store.record_health(&watched.events(via.addon_url))?;
        store.record_heard(&learn::run_lessons(&history(store, here), via, run))
    }

    /// `source` with the names of the server behind its add-on. One picked by hand comes without
    /// them: only its neighbours in the add-on's answer tell them.
    fn named(&self, source: &Candidate) -> Candidate {
        let mut named = source.clone();
        let key = autopick::source_key(&source.stream);
        if !source.servers.is_empty() || key.is_empty() {
            return named;
        }
        let among = |found: &[Found]| {
            let mut own = found.iter().filter(|f| f.addon_url == source.addon_url);
            own.find_map(|f| autopick::server_names(f, &key))
        };
        let listed = among(&self.listed.lock().unwrap().1);
        let names = listed.or_else(|| {
            let entries = self.entries.lock().unwrap();
            entries.iter().rev().find_map(|(_, g)| among(&g.so_far()))
        });
        named.servers = names.unwrap_or_default();
        named
    }

    /// Automatic mode's next [`batch`] for the title, without the sources in `exclude`: it
    /// waits for slower add-ons as [`Ask::timing`] says, and for every one while there is
    /// nothing left to try. With nothing to try at all and add-ons that never answered, it is
    /// an error (`sources_unanswered`): nobody said that there is no source.
    ///
    /// The files of the best few are looked at meanwhile, and one seen to be all the person
    /// asked for ends every wait. When it returns, the next ones go on being looked at: should
    /// the first fail, the next choice already knows. `beside`: the source the player still has
    /// open meanwhile; nobody asks its server for a second film. `ahead`: this only finds who
    /// could take over from it, and nothing opens yet. A choice that something opens for ends it.
    pub async fn auto_batch(
        &self,
        ask: Ask<'_>,
        exclude: &[String],
        beside: Option<&Stream>,
        ahead: bool,
        history: &History,
        spawn: impl Fn(BoxFuture<()>),
    ) -> Result<Vec<Candidate>> {
        let opening = self.openings.fetch_add(u64::from(!ahead), Relaxed);
        let overtaken = || ahead && self.openings.load(Relaxed) != opening;
        let gathering = self.gathering(&ask, &spawn);
        let judge = |f: &Found| {
            autopick::worth(f, history, ask.prefs, |s| {
                !tried(s, exclude) && ask.plays(s)
            })
        };
        // Read before what was seen, each time: a look that ends in between is then news.
        let mut known = self.looks.ended();
        let mut history = History {
            checks: self.looks.seen(),
            ..history.clone()
        };
        let mut window = pin!(gathering.wait(ask.timing, judge).fuse());
        // What the wait for the add-ons ended with, and until when a look is waited for.
        let mut over = None;
        let next = loop {
            let answered = gathering.news();
            let found = match &over {
                Some((found, _)) => Vec::clone(found),
                None => gathering.so_far(),
            };
            let next = batch(&found, &history, ask.prefs, exclude, ask.browser);
            let sure = next
                .first()
                .map(|best| autopick::sure(best, &history, ask.prefs));
            // Only a look that could change the choice is worth waiting for: at the best one when
            // there is another to take its place, or at one that would pass it if its label
            // proves true.
            let unseen = next.len() > 1
                && match sure {
                    Some(Sure::Unseen) => true,
                    Some(Sure::Enough) => self.looks.may_pass(&next, ask.prefs),
                    _ => false,
                };
            let late = match &over {
                Some((_, until)) => *until <= rt::Instant::now() || !unseen,
                None => false,
            };
            if late || sure == Some(Sure::Settled) || overtaken() {
                break next;
            }
            // In a browser nothing can be looked at.
            if ask.browser.is_none() {
                self.looks.look(ask.client, &next, &[beside], &spawn);
            }
            let looked = self.looks.news();
            // One may have ended while the list was being ordered.
            let ended = self.looks.ended();
            if ended != known {
                known = ended;
                history.checks = self.looks.seen();
                continue;
            }
            if over.is_some() && self.looks.idle() {
                // Its server is not to be asked now: the label's word will have to do.
                break next;
            }
            match &over {
                None => {
                    futures::select! {
                        found = window => over = Some((found, rt::Instant::now() + LOOK_FOR)),
                        () = looked.fuse() => {}
                        () = answered.fuse() => {}
                    }
                }
                Some((_, until)) => {
                    let _ = rt::timeout_at(*until, looked).await;
                }
            }
            known = self.looks.ended();
            history.checks = self.looks.seen();
        };
        if ask.browser.is_none() && !overtaken() {
            let opens = next.first().map(|best| &best.stream).filter(|_| !ahead);
            let playing = [beside, opens];
            for s in playing.into_iter().flatten() {
                self.looks.make_way(s);
            }
            self.looks.look(ask.client, &next, &playing, &spawn);
        }
        if next.is_empty() && exclude.is_empty() && gathering.unanswered() {
            return Err(Error::Invalid("sources_unanswered".into()));
        }
        Ok(next)
    }
}

/// Whether the player already tried this source, named as the player names it (`streamKey`,
/// the same as [`autopick::source_key`]). A debrid source that also carries its torrent's hash
/// is its address: the same torrent failing over peers says nothing about the debrid copy.
pub fn tried(s: &Stream, exclude: &[String]) -> bool {
    let key = autopick::source_key(s);
    !key.is_empty() && exclude.contains(&key)
}

/// The next batch for the player: `found` ranked for `prefs` and what played here before,
/// without the sources in `exclude` (tried already) and, in a browser, those it can't play
/// (`browser`: what it decodes).
pub fn batch(
    found: &[Found],
    history: &History,
    prefs: &Prefs,
    exclude: &[String],
    browser: Option<&BrowserCaps>,
) -> Vec<Candidate> {
    let left = |s: &Stream| {
        !tried(s, exclude) && browser.is_none_or(|caps| autopick::browser_playable(s, caps).is_ok())
    };
    let mut next = autopick::rank_left(found, history, prefs, |s| tried(s, exclude));
    next.retain(|c| left(&c.stream));
    if next.is_empty() && (browser.is_some() || !exclude.is_empty()) {
        // What was tried, or what this browser can't play, may have ruled out the rest (it named
        // the episode, they named another): now they are the last resort.
        let mut rest = found.to_vec();
        for f in &mut rest {
            f.streams.retain(|s| left(s));
        }
        next = autopick::rank(&rest, history, prefs);
    }
    next.truncate(BATCH);
    next
}

/// Writes down how the add-ons answered, for their health (R-ADD-12), once a search for sources is
/// over. Where nothing told whether there was internet when some of them failed, that is asked now:
/// it can take seconds, and nobody should wait for it.
pub async fn keep_heard(store: &Mutex<Store>, client: &AddonClient, addons: &[Addon]) {
    if client.heard().in_doubt() {
        // One at a time, until one answers; with nobody to ask, yes.
        let mut internet = true;
        for addon in addons {
            // It answers without internet.
            if health::at_home(&addon.transport_url) {
                continue;
            }
            internet = client.any_answers(std::slice::from_ref(addon)).await;
            if internet {
                break;
            }
        }
        client.heard().settle(internet);
    }
    write_heard(store, client);
}

/// Writes down what is certain so far.
fn write_heard(store: &Mutex<Store>, client: &AddonClient) {
    // Taken with the store held: what is cleared meanwhile doesn't come back.
    let store = store.lock().unwrap();
    let heard = client.heard().take();
    if let Err(e) = store.record_health(&heard) {
        tracing::warn!(error = %e, "could not keep how the add-ons answered");
    }
}

/// How each add-on of `addons` that gives sources is doing here (R-ADD-12).
pub fn health(
    store: &Mutex<Store>,
    client: &AddonClient,
    addons: &[Addon],
    utc_offset: i32,
) -> Result<Vec<AddonHealth>> {
    write_heard(store, client);
    store.lock().unwrap().health(addons, utc_offset)
}

/// Which of `addons` stopped answering and weren't heard of since, by their addresses: nobody with
/// something to play waits for them ([`Ask::down`]).
pub fn down(store: &Mutex<Store>, client: &AddonClient, addons: &[Addon]) -> Vec<String> {
    let mut down = store.lock().unwrap().down(addons).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "source health unreadable, waiting for every add-on");
        Vec::new()
    });
    // One of them may have answered just now, in a search that isn't over.
    let heard = client.heard();
    down.retain(|url| !heard.answers(url));
    down
}

/// Forgets what was learned and seen of the sources (Settings, **Reset source history**).
pub fn forget_history(
    store: &Mutex<Store>,
    client: &AddonClient,
    cache: &SourceCache,
) -> Result<()> {
    let store = store.lock().unwrap();
    cache.clear();
    *client.heard() = Default::default();
    store.clear_source_history()
}

/// Who watches, on what and over which network: what automatic mode learns is kept apart by them.
#[derive(Debug, Clone, Default)]
pub struct Here {
    pub profile: i64,
    /// This device's network ([`network_name`]); `None` when it can't be told (a browser).
    pub network: Option<String>,
    /// A phone or tablet.
    pub mobile: bool,
}

/// What this device calls the network that its system describes as `raw` (an id of the
/// system's, or its gateway and transport): the same one each time. A hash, so that the database
/// names no network; whoever reads it can still try a usual address (`192.168.1.1`) against it, and
/// a salt, that would have to be kept beside it, would change nothing.
pub fn network_name(raw: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(raw.as_bytes());
    hash[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// What played here before, for the ranking; nothing when it can't be read (logged).
pub fn history(store: &Store, here: &Here) -> History {
    let history = store.source_history(here.profile).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "source history unreadable, ranking without it");
        History::default()
    });
    History {
        network: here.network.clone(),
        ..history
    }
}

/// How the player's try at a source went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Went {
    Played,
    /// Before its picture came.
    Failed,
    /// It played, and failed later.
    Broke,
    /// Its file came, and this device can't show it.
    Undecoded,
    /// It played, and this device can't keep up with its picture, whoever decodes it (Decoder
    /// AutoTune): the film before it said so too.
    TooHeavy,
    /// It didn't this time: it may just have been busy.
    MaybeTooHeavy,
    /// It doesn't fit on this device, or only plays from its start: only the file is to blame.
    TooBig,
}

/// The title a source was picked by hand for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedFor {
    pub kind: String,
    pub id: String,
}

/// How one attempt went.
#[derive(Debug, Clone, Copy)]
pub struct Report<'a> {
    pub source: &'a Candidate,
    pub went: Went,
    /// Time to picture, when it played and somebody was there to see it (else 0).
    pub ms: u64,
}

impl Report<'_> {
    /// What it says of the add-on's health: nothing when the file came and this device is what
    /// couldn't play it.
    fn events(&self) -> Vec<Event> {
        let event = |what, ms| Event::new(&self.source.addon_url, what, ms);
        match self.went {
            Went::Played if self.ms > 0 => {
                vec![event(What::Played, 0), event(What::Picture, self.ms)]
            }
            Went::Played => vec![event(What::Played, 0)],
            Went::Failed => vec![event(What::Dropped, 0)],
            Went::Broke => vec![event(What::Broke, 0)],
            Went::Undecoded | Went::TooHeavy | Went::MaybeTooHeavy | Went::TooBig => Vec::new(),
        }
    }

    fn teach(&self, store: &Store, here: &Here) -> Result<()> {
        let start = match self.went {
            Went::Played => Start::Played(self.ms),
            Went::Failed | Went::Broke => Start::Failed,
            Went::Undecoded => Start::Undecoded,
            Went::TooHeavy | Went::MaybeTooHeavy => {
                let traits = autopick::traits(&self.source.stream);
                let known = history(store, here);
                let sure = self.went == Went::TooHeavy;
                let lessons = learn::heavy_lessons(&known, &traits, here.mobile, sure);
                return store.record_heard(&lessons);
            }
            Went::TooBig => return Ok(()),
        };
        let Some(via) = via(self.source) else {
            return Ok(());
        };
        let traits = autopick::traits(&self.source.stream);
        let known = history(store, here);
        let lessons = learn::start_lessons(&known, via, &traits, here.mobile, start);
        store.record_heard(&lessons)
    }
}

/// Whose record a source counts for; nobody's when no add-on is known behind it (a source saved
/// with the progress).
fn via(source: &Candidate) -> Option<Via<'_>> {
    (!source.addon_url.is_empty()).then(|| Via {
        addon_url: &source.addon_url,
        torrent: autopick::traits(&source.stream).torrent,
        servers: &source.servers,
    })
}

/// How a source that played went on, as the player counted it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    /// An episode, whose size a season's pack doesn't say.
    pub episode: bool,
    /// How long the file lasts, in seconds, and how long of it was watched.
    pub length: f64,
    pub secs: f64,
    /// How often it stopped for data, and for how many seconds in all: not after a jump.
    pub waits: u32,
    pub waited: f64,
}

impl Watched {
    /// What it says of the health of the add-on behind the source.
    fn events(&self, addon_url: &str) -> [Event; 2] {
        let event = |what, count, secs: f64| Event {
            count,
            ..Event::new(addon_url, what, (secs.max(0.0) * 1000.0) as u64)
        };
        [
            event(What::Watched, 1, self.secs),
            event(What::Stopped, self.waits, self.waited),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tried_source_is_known_by_the_key_the_player_uses() {
        let debrid: Stream = serde_json::from_value(serde_json::json!({
            "url": "https://debrid.example/f.mkv", "infoHash": "ABC", "fileIdx": 2
        }))
        .unwrap();
        assert!(tried(&debrid, &["https://debrid.example/f.mkv".into()]));
        // Its torrent failing over peers leaves the debrid copy to try.
        assert!(!tried(&debrid, &["abc:2".into()]));
        let p2p: Stream = serde_json::from_value(serde_json::json!({
            "infoHash": "ABC", "fileIdx": 2
        }))
        .unwrap();
        assert!(tried(&p2p, &["abc:2".into()]));
        assert!(!tried(&p2p, &["abc:3".into(), String::new()]));
        let none: Stream = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(!tried(&none, &[String::new()]));
    }

    #[test]
    fn a_browser_batch_holds_only_what_it_plays() {
        let found = vec![Found {
            addon_url: "a".into(),
            addon_name: "A".into(),
            position: 0,
            streams: vec![
                serde_json::from_value(serde_json::json!({"infoHash": "abc", "title": "1080p"}))
                    .unwrap(),
                serde_json::from_value(
                    serde_json::json!({"url": "https://c.example/x.mp4", "title": "1080p"}),
                )
                .unwrap(),
                serde_json::from_value(
                    serde_json::json!({"url": "http://c.example/y.mp4", "title": "1080p"}),
                )
                .unwrap(),
            ],
        }];
        let prefs = Prefs::default();
        let apps = batch(&found, &History::default(), &prefs, &[], None);
        assert_eq!(apps.len(), 3);
        let web = batch(
            &found,
            &History::default(),
            &prefs,
            &[],
            Some(&BrowserCaps::default()),
        );
        let urls: Vec<_> = web.iter().map(|c| c.stream.url.clone()).collect();
        assert_eq!(urls, [Some("https://c.example/x.mp4".to_owned())]);
        // A tried one goes too.
        let none = batch(
            &found,
            &History::default(),
            &prefs,
            &["https://c.example/x.mp4".into()],
            Some(&BrowserCaps::default()),
        );
        assert!(none.is_empty());
    }

    /// An add-on that is down today doesn't get every try, although the player asks anew after
    /// each failure: what was tried of it counts against the next.
    #[test]
    fn a_broken_add_on_cannot_burn_every_try() {
        let link = |addon: &str, i: usize, label: &str| -> Stream {
            serde_json::from_value(
                serde_json::json!({ "name": label, "url": format!("https://{addon}/{i}") }),
            )
            .unwrap()
        };
        let of = |addon: &str, position: usize, streams: Vec<Stream>| Found {
            addon_url: addon.into(),
            addon_name: addon.into(),
            position,
            streams,
        };
        let down = (0..30)
            .map(|i| link("down", i, "[RD+] 1080p WEB-DL"))
            .collect();
        let found = [
            of("down", 0, down),
            of("fine", 1, vec![link("fine", 0, "Site 720p")]),
        ];
        let store = Store::open_in_memory().unwrap();
        let mut tried: Vec<String> = Vec::new();
        while !tried.iter().any(|t| t.contains("fine")) {
            let next = batch(
                &found,
                &history(&store, &here()),
                &Prefs::default(),
                &tried,
                None,
            );
            let key = autopick::source_key(&next[0].stream);
            // The report sinks the link itself: the next one of its add-on takes its place.
            tell(&store, &next[0], Went::Failed);
            tried.push(key);
        }
        assert!(tried.len() <= 5, "{} tries", tried.len());
    }

    /// In a browser, torrents that name the episode rule nothing out: it can't play them.
    #[test]
    fn what_a_browser_cannot_play_rules_nothing_out() {
        let found = [Found {
            addon_url: "a".into(),
            addon_name: "A".into(),
            position: 0,
            streams: vec![
                serde_json::from_value(serde_json::json!({ "infoHash": "abc", "title": "Show S02E05 1080p 👤 90" })).unwrap(),
                serde_json::from_value(serde_json::json!({ "url": "https://c.example/x.mp4", "title": "Show S01E17 1080p" })).unwrap(),
            ],
        }];
        let prefs = Prefs {
            episode: Some((2, 5)),
            ..Prefs::default()
        };
        let caps = BrowserCaps::default();
        let next = batch(&found, &History::default(), &prefs, &[], Some(&caps));
        assert_eq!(next.len(), 1);
    }

    #[test]
    fn reports_teach_both_the_source_and_its_add_on() {
        let store = Store::open_in_memory().unwrap();
        tell(
            &store,
            &source("https://a/manifest.json", p2p("abc"), &[]),
            Went::Failed,
        );
        // A file too big for this device speaks of nobody else, and one with no add-on known
        // behind it only of itself.
        tell(&store, &source("https://b", p2p("def"), &[]), Went::TooBig);
        tell(&store, &source("", p2p("123"), &[]), Went::Played);
        let history = history(&store, &here());
        for key in ["abc:1", "def:1", "123:1"] {
            assert!(history.sources.contains_key(key), "{key}");
        }
        assert!(
            history
                .addons
                .contains_key(&autopick::addon_key("https://a/manifest.json", true))
        );
        assert_eq!(history.addons.len(), 1, "no record for an empty add-on");
    }

    /// The same broken server, night after night, costs its add-on one failure.
    /// The best picture was asked for, and 4K was too heavy once: the device may just have been busy, so
    /// the next title still opens in 4K. Twice in a row, and the one after that opens in 1080p; also
    /// where ten of them had played.
    #[test]
    fn a_format_is_avoided_once_a_second_film_was_too_heavy() {
        let stream = |label: &str| -> Stream {
            let url = format!("https://a/{label}.mkv");
            serde_json::from_value(serde_json::json!({ "title": label, "url": url })).unwrap()
        };
        let found = [Found {
            addon_url: "https://a/manifest.json".into(),
            addon_name: "A".into(),
            position: 0,
            streams: vec![
                stream("Film.2160p.WEB-DL.HEVC.10bit"),
                stream("Film.1080p.WEB-DL.H264"),
            ],
        }];
        let prefs = Prefs {
            quality: autopick::Quality::Best,
            ..Prefs::default()
        };
        let here = Here::default();
        for played in [0, 10] {
            let store = Store::open_in_memory().unwrap();
            let ranked = || autopick::rank(&found, &history(&store, &here), &prefs);
            let tell = |source: &Candidate, went| {
                let ms = 900;
                Report { source, went, ms }.teach(&store, &here).unwrap();
            };
            let uhd = ranked()[0].clone();
            let hd = ranked()[1].clone();
            for _ in 0..played {
                tell(&uhd, Went::Played);
            }
            for (went, next) in [(Went::MaybeTooHeavy, 2160), (Went::TooHeavy, 1080)] {
                tell(&uhd, Went::Played);
                tell(&uhd, went);
                tell(&hd, Went::Played);
                assert_eq!(ranked()[0].resolution, next, "{went:?} after {played}");
            }
        }
    }

    #[test]
    fn a_broken_server_counts_once_against_its_add_on() {
        let store = Store::open_in_memory().unwrap();
        let servers = ["myembed".to_owned()];
        let attempt = |went: Went, servers: &[String]| {
            tell(&store, &source("a", web("x", "Site 1080p"), servers), went);
            history(&store, &here())
        };
        attempt(Went::Failed, &servers);
        attempt(Went::Failed, &servers);
        let h = attempt(Went::Failed, &servers);
        assert!((h.addon("a", false).unwrap().fail - 1.0).abs() < 1e-6);
        assert!(h.server("a", false, &servers).unwrap().fail > 2.5);
        // Another server's failure is news; so is the broken one playing again.
        let h = attempt(Went::Failed, &["argon".to_owned()]);
        assert!(h.addon("a", false).unwrap().fail > 1.8);
        let h = attempt(Went::Played, &servers);
        assert!((h.addon("a", false).unwrap().ok - 1.0).abs() < 1e-6);
        // Clearing forgets them; time does too.
        assert!(h.server("a", true, &servers).is_none());
    }

    fn source(addon_url: &str, stream: Stream, servers: &[String]) -> Candidate {
        Candidate {
            stream,
            addon_url: addon_url.into(),
            addon_name: addon_url.into(),
            score: 0.0,
            resolution: 0,
            servers: servers.to_vec(),
        }
    }

    fn tell(store: &Store, source: &Candidate, went: Went) {
        let report = Report {
            source,
            went,
            ms: 900,
        };
        SourceCache::default()
            .report(store, &here(), &report)
            .unwrap();
    }

    fn here() -> Here {
        Here {
            profile: crate::store::SEEDED_PROFILE,
            ..Here::default()
        }
    }

    fn p2p(hash: &str) -> Stream {
        serde_json::from_value(serde_json::json!({ "infoHash": hash, "fileIdx": 1 })).unwrap()
    }

    fn web(name: &str, label: &str) -> Stream {
        serde_json::from_value(
            serde_json::json!({ "name": label, "url": format!("https://site.example/{name}") }),
        )
        .unwrap()
    }

    fn addon(url: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({ "id": url, "name": url }))
                .unwrap(),
            enabled: true,
        }
    }

    /// Whoever keeps taking the 4K by hand gets it without asking, and nobody else does.
    #[test]
    fn a_pick_by_hand_teaches_whoever_picked() {
        let store = Store::open_in_memory().unwrap();
        let other = store.create_profile("Ana", "#fff", None).unwrap().id;
        let cache = SourceCache::default();
        let client = AddonClient::default();
        let addons = [addon("a")];
        let prefs = Prefs::default();
        let list = [web("hd", "Site 1080p"), web("uhd", "Site 2160p")];
        let first = |here: &Here| {
            let found = Found {
                addon_url: "a".into(),
                addon_name: "a".into(),
                position: 0,
                streams: list.to_vec(),
            };
            let next = batch(&[found], &history(&store, here), &prefs, &[], None);
            next[0].stream.url.clone().unwrap()
        };
        assert!(first(&here()).ends_with("/hd"));
        let uhd = source("a", list[1].clone(), &[]);
        for (evening, id) in ["tt1", "tt2", "tt3", "tt4"].into_iter().enumerate() {
            let ask = Ask {
                client: &client,
                addons: &addons,
                kind: "movie",
                id,
                prefs: &prefs,
                browser: None,
                timing: Timing::default(),
                down: &[],
            };
            // Nothing is known of what else there was: nothing to learn from.
            cache.picked(&store, &here(), &ask, &uhd).unwrap();
            let learned = !history(&store, &here()).habits.leanings.is_empty();
            assert_eq!(learned, evening > 0);
            let answer = AddonResult::new(&addons[0], Ok(list.to_vec()));
            cache.list(&addons, "movie", id, &answer);
            cache.picked(&store, &here(), &ask, &uhd).unwrap();
        }
        assert!(first(&here()).ends_with("/uhd"));
        let ana = Here {
            profile: other,
            ..here()
        };
        assert!(first(&ana).ends_with("/hd"));
    }

    /// However often somebody picked an add-on by hand: once it fails, the one that may play goes
    /// first.
    #[test]
    fn a_habit_never_brings_back_what_fails() {
        let store = Store::open_in_memory().unwrap();
        let prefs = Prefs::default();
        let (theirs, other) = (web("theirs", "Site 1080p"), web("other", "Page 1080p"));
        let first = || {
            let found = [("a", &theirs), ("b", &other)].map(|(url, stream)| Found {
                addon_url: url.into(),
                addon_name: url.into(),
                position: usize::from(url == "a"),
                streams: vec![stream.clone()],
            });
            let next = batch(&found, &history(&store, &here()), &prefs, &[], None);
            next[0].stream.url.clone().unwrap()
        };
        assert!(first().ends_with("/other"));
        for _ in 0..20 {
            let known = history(&store, &here());
            let changed = autopick::habits_after(&known, &prefs, ("a", &theirs), ("b", &other));
            store.save_source_habits(here().profile, &changed).unwrap();
        }
        assert!(first().ends_with("/theirs"));
        // Other files of it, so that only the add-on's record speaks.
        for n in 0..6 {
            let file = source("a", web(&format!("file{n}"), "Site 1080p"), &[]);
            tell(&store, &file, Went::Failed);
        }
        assert!(first().ends_with("/other"));
    }

    /// From what the add-ons answer and what the player says to what a person reads.
    #[tokio::test]
    async fn health_comes_from_the_answers_and_from_the_player() {
        use crate::health::{HealthState, Trouble};
        use wiremock::matchers::path_regex;
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let serving = async |answer: ResponseTemplate| {
            let server = MockServer::start().await;
            let streams = Mock::given(path_regex("^/stream/")).respond_with(answer);
            streams.mount(&server).await;
            let mut addon = addon(&format!("{}/manifest.json", server.uri()));
            addon.manifest = serde_json::from_value(serde_json::json!({
                "id": server.uri(), "name": "A", "types": ["movie"], "resources": ["stream"]
            }))
            .unwrap();
            (server, addon)
        };
        let found = serde_json::json!({ "streams": [{ "url": "https://x.example/1" }] });
        let (_a, fine) = serving(ResponseTemplate::new(200).set_body_json(found)).await;
        let (_b, broken) = serving(ResponseTemplate::new(503)).await;
        let store = Store::open_in_memory().unwrap();
        for a in [&fine, &broken] {
            store.upsert_addon(a).unwrap();
        }
        let (store, client, cache) = (
            Mutex::new(store),
            AddonClient::default(),
            SourceCache::default(),
        );
        let addons = [broken.clone(), fine.clone()];
        let read = || health(&store, &client, &addons, 0).unwrap();
        let gone = || down(&store, &client, &addons);
        // However often it fails on one title, it may be that title.
        for _ in 0..3 {
            assert!(client.streams(&broken, "movie", "tt1").await.is_err());
            keep_heard(&store, &client, &addons).await;
        }
        assert_eq!((read()[0].asked, gone()), (1, vec![]));
        for title in ["tt1", "tt2", "tt3"] {
            assert!(client.streams(&broken, "movie", title).await.is_err());
            client.streams(&fine, "movie", title).await.unwrap();
        }
        keep_heard(&store, &client, &addons).await;
        let played = source(&fine.transport_url, web("1", "Site 1080p"), &[]);
        for (went, ms) in [
            (Went::Played, 1800),
            (Went::Played, 0),
            (Went::Failed, 0),
            (Went::Broke, 0),
            (Went::TooBig, 0),
        ] {
            let report = Report {
                source: &played,
                went,
                ms,
            };
            cache
                .report(&store.lock().unwrap(), &here(), &report)
                .unwrap();
        }
        let watched = Watched {
            length: 6000.0,
            secs: 3000.0,
            waits: 2,
            waited: 9.0,
            ..Default::default()
        };
        cache
            .ran(&store.lock().unwrap(), &here(), &played, &watched)
            .unwrap();
        let told = read();
        assert_eq!((told[0].state, told[0].asked), (HealthState::Down, 3));
        assert_eq!(told[0].troubles[0].trouble, Trouble::Broken);
        assert_eq!(gone(), [broken.transport_url.as_str()]);
        let fine = &told[1];
        assert_eq!((fine.state, fine.answered), (HealthState::Good, 3));
        assert!(fine.answer_ms.is_some());
        assert_eq!(
            (fine.played, fine.failed, fine.broke, fine.picture_ms),
            (2, 1, 1, Some(1800))
        );
        assert_eq!((fine.watched_secs, fine.stops), (3000, 2));
        // It is back, in a search that isn't over: the next film waits for it already.
        let (now, asked) = (rt::Instant::now(), (broken.transport_url.as_str(), "tt4"));
        client.heard().answered(asked, &Ok(Vec::new()), now, now);
        assert!(gone().is_empty());
        // Reset in Settings: nothing is left, not even what was still to be written down, or in
        // doubt.
        client.streams(&addons[1], "movie", "tt1").await.unwrap();
        let (mut nowhere, log) = (broken.clone(), || client.heard().in_doubt());
        nowhere.transport_url = NOWHERE.into();
        assert!(client.streams(&nowhere, "movie", "tt1").await.is_err() && log());
        forget_history(&store, &client, &cache).unwrap();
        assert!(!log() && read().iter().all(|a| a.asked == 0 && a.played == 0));
        assert!(gone().is_empty());
    }

    /// Nobody is there, and it isn't this computer that is asked.
    const NOWHERE: &str = "http://0.0.0.0:1/manifest.json";

    /// An add-on that can't be reached is asked about when the search is over: with the internet
    /// there it is the add-on's doing, without it nobody's.
    #[tokio::test]
    async fn a_search_that_reached_nobody_asks_whether_there_is_internet() {
        let client = AddonClient::default();
        let gone = |url: &str| Addon {
            manifest: serde_json::from_value(serde_json::json!({
                "id": url, "name": url, "types": ["movie"], "resources": ["stream"]
            }))
            .unwrap(),
            ..addon(url)
        };
        // At home (this computer), it needs no internet to answer: that it didn't is its own doing.
        for (url, asked) in [(NOWHERE, 0), ("http://127.0.0.1:1/manifest.json", 1)] {
            let addons = [gone(url)];
            let store = Store::open_in_memory().unwrap();
            store.upsert_addon(&addons[0]).unwrap();
            let store = Mutex::new(store);
            assert!(client.streams(&addons[0], "movie", "tt1").await.is_err());
            assert!(client.heard().in_doubt(), "{url}");
            keep_heard(&store, &client, &addons).await;
            assert!(!client.heard().in_doubt());
            let told = store.lock().unwrap().health(&addons, 0).unwrap();
            assert_eq!(told[0].asked, asked, "{url}");
        }
    }

    /// A film left on another network than it played on says nothing of either.
    #[test]
    fn a_run_counts_for_the_network_it_was_on() {
        let store = Store::open_in_memory().unwrap();
        let cache = SourceCache::default();
        let on = |network: &str| Here {
            network: Some(network_name(network)),
            ..here()
        };
        let film = source("a", web("film", "Site 1080p\n💾 8 GB"), &[]);
        let report = Report {
            source: &film,
            went: Went::Played,
            ms: 900,
        };
        let stopping = Watched {
            length: 6900.0,
            secs: 3000.0,
            waits: 6,
            waited: 120.0,
            ..Default::default()
        };
        let paces = || {
            let known = history(&store, &here()).addons;
            known.keys().filter(|k| k.contains('^')).count()
        };
        cache.report(&store, &on("mobile data"), &report).unwrap();
        cache.ran(&store, &on("home"), &film, &stopping).unwrap();
        assert_eq!(paces(), 0);
        cache.report(&store, &on("mobile data"), &report).unwrap();
        cache.ran(&store, &here(), &film, &stopping).unwrap();
        assert_eq!(paces(), 0, "gone offline by the end");
        cache.report(&store, &on("mobile data"), &report).unwrap();
        cache
            .ran(&store, &on("mobile data"), &film, &stopping)
            .unwrap();
        assert_eq!(paces(), 2, "the network's and the add-on's");
    }

    /// The list doesn't name the server of a source, and one picked there that is slow says so of
    /// its own server, not of every other behind the add-on.
    #[test]
    fn a_pick_by_hand_counts_for_its_own_server() {
        let store = Store::open_in_memory().unwrap();
        let cache = SourceCache::default();
        let addons = [addon("a")];
        let list = [
            web("1", "Site 1080p\n⚙️ Nyx"),
            web("2", "Site 1080p\n⚙️ Orion"),
        ];
        let answer = AddonResult::new(&addons[0], Ok(list.to_vec()));
        cache.list(&addons, "movie", "tt1", &answer);
        let picked = source("a", list[1].clone(), &[]);
        let report = Report {
            source: &picked,
            went: Went::Played,
            ms: 900,
        };
        cache.report(&store, &here(), &report).unwrap();
        let watched = Watched {
            length: 6000.0,
            secs: 300.0,
            waits: 4,
            waited: 40.0,
            ..Default::default()
        };
        cache.ran(&store, &here(), &picked, &watched).unwrap();
        let known = history(&store, &here()).addons;
        assert!(known.contains_key(&autopick::server_key("a", false, "orion")));
        assert!(known.keys().all(|k| !k.contains("nyx")), "{known:?}");
        let slow: Vec<_> = known.keys().filter(|k| k.contains('^')).collect();
        assert!(
            !slow.is_empty() && slow.iter().all(|k| k.contains("orion")),
            "{slow:?}"
        );
    }

    /// Film that stops for data on the phone's network plays lighter there, and only there.
    #[test]
    fn a_slow_network_gets_lighter_film() {
        let store = Store::open_in_memory().unwrap();
        let cache = SourceCache::default();
        let on = |network: &str| Here {
            network: Some(network_name(network)),
            ..here()
        };
        let list = [
            web("heavy", "Site 1080p\n💾 8 GB"),
            web("light", "Site 720p\n💾 1.6 GB"),
        ];
        let first = |here: &Here| {
            let found = Found {
                addon_url: "a".into(),
                addon_name: "a".into(),
                position: 0,
                streams: list.to_vec(),
            };
            let next = batch(
                &[found],
                &history(&store, here),
                &Prefs::default(),
                &[],
                None,
            );
            next[0].stream.url.clone().unwrap()
        };
        let ran_on = |here: &Here, waits: u32| {
            let watched = Watched {
                episode: false,
                length: 6900.0,
                secs: 3000.0,
                waits,
                waited: 20.0 * waits as f64,
            };
            let heavy = source("a", list[0].clone(), &[]);
            let report = Report {
                source: &heavy,
                went: Went::Played,
                ms: 900,
            };
            cache.report(&store, here, &report).unwrap();
            cache.ran(&store, here, &heavy, &watched).unwrap();
        };
        for _ in 0..3 {
            ran_on(&on("home"), 0);
        }
        assert!(first(&on("mobile data")).ends_with("/heavy"));
        for _ in 0..3 {
            ran_on(&on("mobile data"), 5);
        }
        assert!(first(&on("mobile data")).ends_with("/light"));
        assert!(first(&on("home")).ends_with("/heavy"));
        assert_ne!(network_name("home"), network_name("mobile data"));
        assert_eq!(network_name("home").len(), 12);
    }
}
