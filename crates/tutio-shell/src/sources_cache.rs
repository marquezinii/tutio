//! Automatic mode's links gathered lately (a title's, and the next episode's prefetched), kept
//! a few minutes on this device so a second batch or the next episode doesn't ask every add-on
//! again. Part of the app state; the `sources` commands fill and read it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tutio_core::autopick::Found;

/// Gathered links stay usable this long: the next episode's, gathered during the credits, or
/// the rest of a title's when the first batch failed. Debrid links expire after hours.
const FRESH_FOR: Duration = Duration::from_secs(10 * 60);
/// Titles kept at once (this one and the next episode, with room to spare).
const KEEP: usize = 6;

/// One title's links: its key, when they were gathered, and what every addon answered.
type Entry = (String, Instant, Arc<Vec<Found>>);

/// Links gathered lately, so a prefetch or a second batch doesn't ask every addon again.
#[derive(Default)]
pub struct SourceCache {
    entries: Mutex<Vec<Entry>>,
    /// One gathering per title at a time: a play that comes while the prefetch of the same
    /// episode is still asking waits for it instead of asking twice.
    busy: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl SourceCache {
    /// The title's links, when gathered lately. Nothing at all is worth no memory: the next try
    /// asks again.
    pub(crate) fn get(&self, key: &str) -> Option<Arc<Vec<Found>>> {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(_, at, _)| at.elapsed() < FRESH_FOR);
        entries
            .iter()
            .find(|(k, _, found)| k == key && found.iter().any(|f| !f.streams.is_empty()))
            .map(|(_, _, found)| found.clone())
    }

    /// Keep what was gathered for `key`; the moment returned names this gathering (see
    /// [`Self::merge`]).
    pub(crate) fn put(&self, key: String, found: Arc<Vec<Found>>) -> Instant {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(k, _, _)| *k != key);
        let at = Instant::now();
        entries.push((key, at, found));
        if entries.len() > KEEP {
            entries.remove(0);
        }
        at
    }

    /// Add the links of addons that answered after the wait to the gathering made at `at`,
    /// if it is still kept (not cleared, nor replaced by a newer one). It stays as fresh as it
    /// was: debrid links expire from when they were asked for.
    pub(crate) fn merge(&self, key: &str, at: Instant, late: Vec<Found>) {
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

    pub(crate) fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut busy = self.busy.lock().unwrap();
        // Locks nobody holds or waits for are dropped as new ones come.
        busy.retain(|_, l| Arc::strong_count(l) > 1);
        busy.entry(key.to_owned()).or_default().clone()
    }

    /// Forget what was gathered (the addon list changed, or Settings cleared the history).
    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tutio_core::types::Stream;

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
            elapsed_ms: 0,
        }
    }

    #[test]
    fn late_answers_join_their_own_gathering_only() {
        let cache = SourceCache::default();
        // The window heard nothing: no memory of it, the next try asks again...
        let at = cache.put("t".into(), Arc::new(vec![]));
        assert!(cache.get("t").is_none());
        // ...unless the slow addons bring links before that.
        cache.merge("t", at, vec![links(2, 1), links(1, 0)]);
        let found = cache.get("t").unwrap();
        assert_eq!(found.iter().map(|f| f.position).collect::<Vec<_>>(), [2]);
        // In the person's addon order, and never twice the same addon.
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
}
