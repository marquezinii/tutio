//! Automatic mode: every addon's links for a title, ranked best-first for this person and
//! device, and the reports that teach the ranking what plays here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tutio_core::autopick::{self, Binge, Found, History, Prefs, Timing};
use tutio_core::keys;
use tutio_core::types::Stream;

use super::playback::prefs::player_prefs;
use super::{CmdResult, err};
use crate::state::Shared;

/// At most this many links go to the player at once; it asks again (without the ones it
/// tried) when they all failed.
const BATCH: usize = 12;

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
    fn get(&self, key: &str) -> Option<Arc<Vec<Found>>> {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|(_, at, _)| at.elapsed() < FRESH_FOR);
        entries
            .iter()
            .find(|(k, _, found)| k == key && found.iter().any(|f| !f.streams.is_empty()))
            .map(|(_, _, found)| found.clone())
    }

    /// Keep what was gathered for `key`; the moment returned names this gathering (see
    /// [`Self::merge`]).
    fn put(&self, key: String, found: Arc<Vec<Found>>) -> Instant {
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
    fn merge(&self, key: &str, at: Instant, late: Vec<Found>) {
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

    fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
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

/// The person's preferences for automatic mode, for the title `id` on this device.
fn prefs_for(state: &Shared<'_>, id: &str, binge: Option<Binge>) -> Prefs {
    let pp = player_prefs(state);
    let app_language = state
        .store
        .lock()
        .unwrap()
        .setting(keys::LANGUAGE)
        .ok()
        .flatten()
        .unwrap_or_default();
    let language = autopick::listening_language(&app_language, pp.audio_langs.as_deref());
    let mut prefs = Prefs::for_language(pp.quality.unwrap_or_default(), language);
    prefs.torrents = pp.torrents.unwrap_or_default();
    prefs.max_size_gb = pp.max_size_gb.filter(|g| *g > 0.0);
    prefs.hide_low_quality = pp.hide_cam.unwrap_or(false);
    prefs.exclude_words = pp
        .exclude_words
        .unwrap_or_default()
        .split(',')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    prefs.episode = autopick::episode_of(id);
    prefs.binge = binge.filter(|b| !b.addon_url.is_empty() || b.info_hash.is_some());
    prefs.mobile = cfg!(target_os = "android");
    prefs
}

/// Every enabled addon's links for `id`: from the cache when gathered lately, else asked now
/// (waiting as `timing` says). The addons still asking when the wait ends add their links to
/// the cache as they come, for the next batch or the next try.
async fn found_for(
    state: &Shared<'_>,
    kind: &str,
    id: &str,
    prefs: &Prefs,
    timing: Timing,
) -> Arc<Vec<Found>> {
    let addons = state.enabled_addons().await;
    let order: Vec<&str> = addons.iter().map(|a| a.transport_url.as_str()).collect();
    // The addon list is part of the key: one turned off must not keep serving links.
    let key = format!("{kind}|{id}|{}", order.join(","));
    let cache = &state.sources;
    let lock = cache.lock_for(&key);
    let _gathering = lock.lock().await;
    if let Some(found) = cache.get(&key) {
        return found;
    }
    let gathered = autopick::gather(&state.client, &addons, kind, id, timing, |s| {
        autopick::good_enough(s, prefs)
    })
    .await;
    let found = Arc::new(gathered.found);
    let at = cache.put(key.clone(), found.clone());
    if let Some(late) = gathered.late {
        let cache = state.sources.clone();
        tauri::async_runtime::spawn(async move {
            cache.merge(&key, at, late.await);
        });
    }
    found
}

/// Automatic mode: every addon's streams for `id`, ranked best-first for this person and
/// device. Links in `exclude` (already tried) are left out. `binge`: the link the previous
/// episode played from, so the next one prefers the same release.
#[tauri::command]
pub async fn auto_sources(
    state: Shared<'_>,
    kind: String,
    id: String,
    exclude: Option<Vec<String>>,
    binge: Option<Binge>,
) -> CmdResult<Vec<autopick::Candidate>> {
    let prefs = prefs_for(&state, &id, binge);
    let found = found_for(&state, &kind, &id, &prefs, Timing::default()).await;
    let history = {
        let st = state.store.lock().unwrap();
        st.source_history().unwrap_or_else(|e| {
            tracing::warn!(error = %e, "source history unreadable, ranking without it");
            History::default()
        })
    };
    let exclude = exclude.unwrap_or_default();
    Ok(autopick::rank(&found, &history, &prefs)
        .into_iter()
        .filter(|c| !tried(&c.stream, &exclude))
        .take(BATCH)
        .collect())
}

/// Gather `id`'s links ahead of time (the next episode, during this one's credits), so it
/// starts as soon as it is asked for. Returns how many addons answered with links.
#[tauri::command]
pub async fn prefetch_sources(state: Shared<'_>, kind: String, id: String) -> CmdResult<usize> {
    let prefs = prefs_for(&state, &id, None);
    // Nobody waits on it: every addon gets until the limit.
    let found = found_for(&state, &kind, &id, &prefs, Timing::patient()).await;
    Ok(found.iter().filter(|f| !f.streams.is_empty()).count())
}

/// Whether the player already tried this link, named as the player names it (`streamKey`, the
/// same as [`autopick::link_key`]). A debrid link that also carries its torrent's hash is its
/// address: the same torrent failing over peers says nothing about the debrid copy.
fn tried(s: &Stream, exclude: &[String]) -> bool {
    let key = autopick::link_key(s);
    !key.is_empty() && exclude.contains(&key)
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
/// `torrent`: which kind of link it was, so an addon's torrents and direct links are judged
/// apart. `link`: the link's key (`streamKey`), so one that failed is tried after the others
/// next time.
#[tauri::command]
pub fn source_report(
    state: Shared<'_>,
    addon_url: String,
    ok: bool,
    ms: u64,
    torrent: Option<bool>,
    link: Option<String>,
) -> CmdResult<()> {
    let st = state.store.lock().unwrap();
    if let Some(link) = link.as_deref().filter(|l| !l.is_empty()) {
        st.record_link(link, ok).map_err(err)?;
    }
    if addon_url.is_empty() {
        return Ok(());
    }
    let key = match torrent {
        Some(torrent) => autopick::addon_key(&addon_url, torrent),
        None => addon_url,
    };
    st.record_source(&key, ok, ms).map_err(err)
}

#[tauri::command]
pub fn source_stats_clear(state: Shared<'_>) -> CmdResult<()> {
    state.sources.clear();
    state
        .store
        .lock()
        .unwrap()
        .clear_source_stats()
        .map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tried_link_is_known_by_the_key_the_player_uses() {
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
