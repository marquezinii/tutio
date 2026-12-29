//! Automatic mode on a device: the sources of a title gathered lately (kept a few minutes, so a
//! second batch or the next episode doesn't ask every add-on again), the batch the player tries,
//! and the reports that teach the ranking what plays here. The ranking itself is
//! [`crate::autopick`]; this is what the apps' shell and the browser's commands share.

use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::FutureExt;

use crate::Addon;
use crate::addon::AddonClient;
use crate::aggregate::AddonResult;
use crate::autopick::{
    self, BrowserCaps, Candidate, Found, Gathering, History, Looks, Prefs, Sure, Timing,
};
use crate::error::{Error, Result};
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
}

impl Ask<'_> {
    fn key(&self) -> String {
        key(self.addons, self.kind, self.id)
    }

    /// Whether there is nothing at all to try in `found`, whatever failed already.
    fn has_none(&self, found: &[Found]) -> bool {
        batch(found, &History::default(), self.prefs, &[], self.browser).is_empty()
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
    looks: Arc<Looks>,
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
            looks: Arc::default(),
            ask_again_after,
        }
    }

    /// Forget what was gathered (the add-on list changed, or Settings cleared the history).
    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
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
        let (gathering, work) = Gathering::start(ask.client, ask.addons, ask.kind, ask.id);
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

    /// Automatic mode's next [`batch`] for the title, without the sources in `exclude`: it
    /// waits for slower add-ons as [`Ask::timing`] says, and for every one while there is
    /// nothing left to try. With nothing to try at all and add-ons that never answered, it is
    /// an error (`sources_unanswered`): nobody said that there is no source.
    ///
    /// The files of the best few are looked at meanwhile, and one seen to be all the person
    /// asked for ends every wait. When it returns, the next ones go on being looked at: should
    /// the first fail, the next choice already knows.
    pub async fn auto_batch(
        &self,
        ask: Ask<'_>,
        exclude: &[String],
        history: &History,
        spawn: impl Fn(BoxFuture<()>),
    ) -> Result<Vec<Candidate>> {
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
            if late || sure == Some(Sure::Settled) {
                break next;
            }
            // In a browser nothing can be looked at.
            if ask.browser.is_none() {
                self.looks.look(ask.client, &next, None, &spawn);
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
        if let Some(best) = next.first().filter(|_| ask.browser.is_none()) {
            self.looks.make_way(&best.stream);
            self.looks
                .look(ask.client, &next, Some(&best.stream), &spawn);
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

/// What played here before, for the ranking; nothing when it can't be read (logged).
pub fn history(store: &Store) -> History {
    store.source_history().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "source history unreadable, ranking without it");
        History::default()
    })
}

/// How one attempt went.
#[derive(Debug, Clone, Copy, Default)]
pub struct Report<'a> {
    pub addon_url: &'a str,
    pub ok: bool,
    /// Time to picture, when it played.
    pub ms: u64,
    /// Which kind of source it was, so an add-on's torrents and direct sources are judged
    /// apart.
    pub torrent: Option<bool>,
    /// The source's key (`streamKey`), so one that failed is tried after the others next time.
    pub source_key: Option<&'a str>,
    /// [`Candidate::servers`], so a server behind the add-on is judged apart from the others.
    pub servers: &'a [String],
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
pub fn report(store: &Store, r: Report<'_>) -> Result<()> {
    if let Some(key) = r.source_key.filter(|k| !k.is_empty()) {
        store.record_source_attempt(key, r.ok)?;
    }
    if r.addon_url.is_empty() {
        return Ok(());
    }
    let Some(torrent) = r.torrent else {
        return store.record_addon_attempt(r.addon_url, r.ok, r.ms);
    };
    // A server already known to be failing says nothing new about the add-on.
    let known = !r.ok
        && history(store)
            .server(r.addon_url, torrent, r.servers)
            .is_some_and(|s| s.fail >= 0.5 && s.fail > s.ok);
    for name in r.servers {
        let key = autopick::server_key(r.addon_url, torrent, name);
        store.record_addon_attempt(&key, r.ok, r.ms)?;
    }
    if known {
        return Ok(());
    }
    store.record_addon_attempt(&autopick::addon_key(r.addon_url, torrent), r.ok, r.ms)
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
            let next = batch(&found, &history(&store), &Prefs::default(), &tried, None);
            let key = autopick::source_key(&next[0].stream);
            // The report sinks the link itself: the next one of its add-on takes its place.
            let failed = Report {
                addon_url: &next[0].addon_url,
                torrent: Some(false),
                source_key: Some(&key),
                ..Default::default()
            };
            report(&store, failed).unwrap();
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
        let failed = Report {
            addon_url: "https://a/manifest.json",
            torrent: Some(true),
            source_key: Some("abc:1"),
            ..Default::default()
        };
        report(&store, failed).unwrap();
        let unnamed = Report {
            ok: true,
            ms: 10,
            source_key: Some(""),
            ..Default::default()
        };
        report(&store, unnamed).unwrap();
        let history = history(&store);
        assert!(history.sources.contains_key("abc:1"));
        assert!(
            history
                .addons
                .contains_key(&autopick::addon_key("https://a/manifest.json", true))
        );
        assert_eq!(history.addons.len(), 1, "no record for an empty add-on");
    }

    /// The same broken server, night after night, costs its add-on one failure.
    #[test]
    fn a_broken_server_counts_once_against_its_add_on() {
        let store = Store::open_in_memory().unwrap();
        let servers = ["myembed".to_owned()];
        let attempt = |ok: bool, servers: &[String]| {
            let r = Report {
                addon_url: "a",
                ok,
                ms: 900,
                torrent: Some(false),
                servers,
                ..Default::default()
            };
            report(&store, r).unwrap();
            history(&store)
        };
        attempt(false, &servers);
        attempt(false, &servers);
        let h = attempt(false, &servers);
        assert!((h.addon("a", false).unwrap().fail - 1.0).abs() < 1e-6);
        assert!(h.server("a", false, &servers).unwrap().fail > 2.5);
        // Another server's failure is news; so is the broken one playing again.
        let h = attempt(false, &["argon".to_owned()]);
        assert!(h.addon("a", false).unwrap().fail > 1.8);
        let h = attempt(true, &servers);
        assert!((h.addon("a", false).unwrap().ok - 1.0).abs() < 1e-6);
        // Clearing forgets them; time does too.
        assert!(h.server("a", true, &servers).is_none());
    }
}
