//! Automatic mode on a device: the sources of a title gathered lately (kept a few minutes, so a
//! second batch or the next episode doesn't ask every add-on again), the batch the player tries,
//! and the reports that teach the ranking what plays here. The ranking itself is
//! [`crate::autopick`]; this is what the apps' shell and the browser's commands share.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::Addon;
use crate::addon::AddonClient;
use crate::autopick::{self, BrowserCaps, Candidate, Found, History, Origin, Prefs, Timing};
use crate::rt::{self, BoxFuture, Instant};
use crate::store::Store;
use crate::types::Stream;

/// Gathered sources stay usable this long: the next episode's, gathered during the credits, or
/// the rest of a title's when the first batch failed. Debrid links expire after hours.
const FRESH_FOR: Duration = Duration::from_secs(10 * 60);
/// Titles kept at once (this one and the next episode, with room to spare).
const KEEP: usize = 6;
/// At most this many sources go to the player at once; it asks again (without the ones it
/// tried) when they all failed.
pub const BATCH: usize = 12;

/// One title's sources: its key, when they were gathered, and what every add-on answered.
type Entry = (String, Instant, Arc<Vec<Found>>);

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
    /// The add-on list is part of the key: one turned off must not keep serving sources.
    fn key(&self) -> String {
        let order: Vec<&str> = self
            .addons
            .iter()
            .map(|a| a.transport_url.as_str())
            .collect();
        format!("{}|{}|{}", self.kind, self.id, order.join(","))
    }

    /// Whether this device would try the source at all: the settings leave it in, and in a
    /// browser the `<video>` plays it.
    fn usable(&self, s: &Stream) -> bool {
        autopick::score(s, &Origin::default(), self.prefs).is_some()
            && self
                .browser
                .is_none_or(|caps| autopick::browser_playable(s, caps).is_ok())
    }
}

/// Sources gathered lately, so a prefetch or a second batch doesn't ask every add-on again.
#[derive(Default)]
pub struct SourceCache {
    entries: Mutex<Vec<Entry>>,
    /// One gathering per title at a time: a play that comes while the prefetch of the same
    /// episode is still asking waits for it instead of asking twice.
    busy: Mutex<HashMap<String, Arc<async_lock::Mutex<()>>>>,
}

impl SourceCache {
    /// The title's sources, when gathered lately. Nothing at all is worth no memory: the next
    /// try asks again.
    pub fn get(&self, key: &str) -> Option<Arc<Vec<Found>>> {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(_, at, _)| at.elapsed() < FRESH_FOR);
        entries
            .iter()
            .find(|(k, _, found)| k == key && found.iter().any(|f| !f.streams.is_empty()))
            .map(|(_, _, found)| found.clone())
    }

    /// Keep what was gathered for `key`; the moment returned names this gathering (see
    /// [`Self::merge`]).
    pub fn put(&self, key: String, found: Arc<Vec<Found>>) -> Instant {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(k, _, _)| *k != key);
        let at = Instant::now();
        entries.push((key, at, found));
        if entries.len() > KEEP {
            entries.remove(0);
        }
        at
    }

    /// Add the sources of add-ons that answered after the wait to the gathering made at `at`,
    /// if it is still kept (not cleared, nor replaced by a newer one). It stays as fresh as it
    /// was: debrid links expire from when they were asked for.
    pub fn merge(&self, key: &str, at: Instant, late: Vec<Found>) {
        let late: Vec<Found> = late.into_iter().filter(|f| !f.streams.is_empty()).collect();
        if late.is_empty() {
            return;
        }
        let mut entries = self.entries.lock().unwrap();
        let Some((_, _, found)) = entries.iter_mut().find(|(k, t, _)| k == key && *t == at) else {
            return;
        };
        let mut all: Vec<Found> = found.as_ref().clone();
        let new: Vec<Found> = late
            .into_iter()
            .filter(|f| !all.iter().any(|g| g.position == f.position))
            .collect();
        all.extend(new);
        all.sort_by_key(|f| f.position);
        *found = Arc::new(all);
    }

    fn lock_for(&self, key: &str) -> Arc<async_lock::Mutex<()>> {
        let mut busy = self.busy.lock().unwrap();
        // Locks nobody holds or waits for are dropped as new ones come.
        busy.retain(|_, l| Arc::strong_count(l) > 1);
        busy.entry(key.to_owned()).or_default().clone()
    }

    /// Forget what was gathered (the add-on list changed, or Settings cleared the history).
    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }

    /// Every enabled add-on's sources for the title: from here when gathered lately, else asked
    /// now (waiting as [`Ask::timing`] says). The add-ons still asking when the wait ends add
    /// their sources here as they come, for the next batch or the next try, through the future
    /// returned with them: the caller runs it in the background.
    pub async fn found_for(
        self: &Arc<Self>,
        ask: Ask<'_>,
    ) -> (Arc<Vec<Found>>, Option<BoxFuture<()>>) {
        let key = ask.key();
        let lock = self.lock_for(&key);
        let _gathering = lock.lock().await;
        if let Some(found) = self.get(&key) {
            return (found, None);
        }
        let gathered = autopick::gather(
            ask.client,
            ask.addons,
            ask.kind,
            ask.id,
            ask.timing,
            |s| ask.usable(s),
            |s| autopick::good_enough(s, ask.prefs),
        )
        .await;
        let found = Arc::new(gathered.found);
        let at = self.put(key.clone(), found.clone());
        let later = gathered.late.map(|late| {
            let cache = self.clone();
            // Apart from the gathering's own lock: a play that the gathered sources already
            // serve must not wait for these.
            let pending = self.lock_for(&late_key(&key)).try_lock_arc();
            rt::boxed(async move {
                cache.merge(&key, at, late.await);
                drop(pending);
            })
        });
        (found, later)
    }

    /// Automatic mode's next [`batch`] for the title, without the sources in `exclude`.
    /// `spawn` runs the late add-ons' answers in the background (see [`Self::found_for`]); a
    /// batch with nothing left waits for them rather than give up while one is still asking.
    pub async fn auto_batch(
        self: &Arc<Self>,
        ask: Ask<'_>,
        exclude: &[String],
        history: impl FnOnce() -> History,
        spawn: impl FnOnce(BoxFuture<()>),
    ) -> Vec<Candidate> {
        let (found, later) = self.found_for(ask).await;
        if let Some(later) = later {
            spawn(later);
        }
        let history = history();
        let next = batch(&found, &history, ask.prefs, exclude, ask.browser);
        if !next.is_empty() {
            return next;
        }
        let key = ask.key();
        // Held while late answers are on their way (free at once when none are).
        self.lock_for(&late_key(&key)).lock().await;
        self.get(&key).map_or(next, |found| {
            batch(&found, &history, ask.prefs, exclude, ask.browser)
        })
    }
}

/// The lock of `key`'s late answers, among the cache's locks.
fn late_key(key: &str) -> String {
    format!("late|{key}")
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
    autopick::rank(found, history, prefs)
        .into_iter()
        .filter(|c| !tried(&c.stream, exclude))
        .filter(|c| browser.is_none_or(|caps| autopick::browser_playable(&c.stream, caps).is_ok()))
        .take(BATCH)
        .collect()
}

/// What played here before, for the ranking; nothing when it can't be read (logged).
pub fn history(store: &Store) -> History {
    store.source_history().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "source history unreadable, ranking without it");
        History::default()
    })
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
/// `torrent`: which kind of source it was, so an add-on's torrents and direct sources are
/// judged apart. `source_key`: the source's key (`streamKey`), so one that failed is tried after
/// the others next time.
pub fn report(
    store: &Store,
    addon_url: &str,
    ok: bool,
    ms: u64,
    torrent: Option<bool>,
    source_key: Option<&str>,
) -> crate::error::Result<()> {
    if let Some(key) = source_key.filter(|k| !k.is_empty()) {
        store.record_source_attempt(key, ok)?;
    }
    if addon_url.is_empty() {
        return Ok(());
    }
    let key = match torrent {
        Some(torrent) => autopick::addon_key(addon_url, torrent),
        None => addon_url.to_owned(),
    };
    store.record_addon_attempt(&key, ok, ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_keeps_recent_titles_only() {
        let cache = SourceCache::default();
        for i in 0..=KEEP {
            cache.put(format!("k{i}"), Arc::new(vec![links(0, 1)]));
        }
        assert!(cache.get("k0").is_none(), "the oldest went");
        assert!(cache.get(&format!("k{KEEP}")).is_some());
        cache.clear();
        assert!(cache.get(&format!("k{KEEP}")).is_none());
        // Locks nobody holds are dropped; held ones stay.
        drop(cache.lock_for("a"));
        let _held = cache.lock_for("b");
        drop(cache.lock_for("c"));
        let busy = cache.busy.lock().unwrap();
        assert!(!busy.contains_key("a") && busy.contains_key("b"));
    }

    fn links(position: usize, n: usize) -> Found {
        let stream: Stream =
            serde_json::from_value(serde_json::json!({ "url": format!("https://x/{position}") }))
                .unwrap();
        Found {
            addon_url: format!("addon{position}"),
            addon_name: String::new(),
            position,
            streams: vec![stream; n],
        }
    }

    #[test]
    fn late_answers_join_their_own_gathering_only() {
        let cache = SourceCache::default();
        // The window heard nothing: no memory of it, the next try asks again...
        let at = cache.put("t".into(), Arc::new(vec![]));
        assert!(cache.get("t").is_none());
        // ...unless the slow add-ons bring sources before that.
        cache.merge("t", at, vec![links(2, 1), links(1, 0)]);
        let found = cache.get("t").unwrap();
        assert_eq!(found.iter().map(|f| f.position).collect::<Vec<_>>(), [2]);
        // In the person's add-on order, and never twice the same add-on.
        cache.merge("t", at, vec![links(0, 1), links(2, 3)]);
        let found = cache.get("t").unwrap();
        let positions: Vec<_> = found
            .iter()
            .map(|f| (f.position, f.streams.len()))
            .collect();
        assert_eq!(positions, [(0, 1), (2, 1)]);
        // A newer gathering of the title, or a cleared cache, takes no late answers of the old.
        let newer = cache.put("t".into(), Arc::new(vec![links(0, 1)]));
        cache.merge("t", at, vec![links(5, 1)]);
        assert_eq!(cache.get("t").unwrap().len(), 1);
        cache.clear();
        cache.merge("t", newer, vec![links(5, 1)]);
        assert!(cache.get("t").is_none());
    }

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

    #[test]
    fn reports_teach_both_the_source_and_its_add_on() {
        let store = Store::open_in_memory().unwrap();
        report(
            &store,
            "https://a/manifest.json",
            false,
            0,
            Some(true),
            Some("abc:1"),
        )
        .unwrap();
        report(&store, "", true, 10, None, Some("")).unwrap();
        let history = history(&store);
        assert!(history.sources.contains_key("abc:1"));
        assert!(
            history
                .addons
                .contains_key(&autopick::addon_key("https://a/manifest.json", true))
        );
        assert_eq!(history.addons.len(), 1, "no record for an empty add-on");
    }
}
