//! Automatic mode: every addon's links for a title, ranked best-first for this person and
//! device, and the reports that teach the ranking what plays here.

use std::sync::Arc;

use tutio_core::autopick::{self, Binge, Found, History, Prefs, Timing};
use tutio_core::keys;
use tutio_core::types::Stream;

use super::playback::prefs::player_prefs;
use super::{CmdResult, err};
use crate::state::Shared;

/// At most this many links go to the player at once; it asks again (without the ones it
/// tried) when they all failed.
const BATCH: usize = 12;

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

/// Whether the player already tried this source, named as the player names it (`streamKey`,
/// the same as [`autopick::source_key`]). A debrid source that also carries its torrent's hash
/// is its address: the same torrent failing over peers says nothing about the debrid copy.
fn tried(s: &Stream, exclude: &[String]) -> bool {
    let key = autopick::source_key(s);
    !key.is_empty() && exclude.contains(&key)
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
/// `torrent`: which kind of source it was, so an add-on's torrents and direct sources are
/// judged apart. `source_key`: the source's key (`streamKey`), so one that failed is tried after
/// the others next time.
#[tauri::command]
pub fn source_report(
    state: Shared<'_>,
    addon_url: String,
    ok: bool,
    ms: u64,
    torrent: Option<bool>,
    source_key: Option<String>,
) -> CmdResult<()> {
    let st = state.store.lock().unwrap();
    if let Some(key) = source_key.as_deref().filter(|k| !k.is_empty()) {
        st.record_source_attempt(key, ok).map_err(err)?;
    }
    if addon_url.is_empty() {
        return Ok(());
    }
    let key = match torrent {
        Some(torrent) => autopick::addon_key(&addon_url, torrent),
        None => addon_url,
    };
    st.record_addon_attempt(&key, ok, ms).map_err(err)
}

#[tauri::command]
pub fn source_stats_clear(state: Shared<'_>) -> CmdResult<()> {
    state.sources.clear();
    state
        .store
        .lock()
        .unwrap()
        .clear_source_history()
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
}
