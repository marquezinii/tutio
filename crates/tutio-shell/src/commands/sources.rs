//! Automatic mode: every addon's links for a title, ranked best-first for this person and
//! device, and the reports that teach the ranking what plays here.

use tutio_core::autopick::{self, Binge, Found, Prefs, Timing};
use tutio_core::keys;
use tutio_core::player_prefs::PlayerPrefs;
use tutio_core::sources;

use super::{CmdResult, err};
use crate::state::Shared;

/// The person's preferences for automatic mode, for the title `id` on this device.
fn prefs_for(state: &Shared<'_>, id: &str, binge: Option<Binge>) -> Prefs {
    let app_language = state.setting(keys::LANGUAGE).unwrap_or_default();
    let pp = PlayerPrefs::read(&state.store.lock().unwrap());
    pp.source_prefs(&app_language, id, binge, cfg!(target_os = "android"))
}

/// Every enabled addon's links for `id` (`tutio_core::sources::SourceCache::found_for`); the
/// addons still asking when the wait ends add theirs to the cache in the background.
async fn found_for(
    state: &Shared<'_>,
    kind: &str,
    id: &str,
    prefs: &Prefs,
    timing: Timing,
) -> std::sync::Arc<Vec<Found>> {
    let addons = state.enabled_addons().await;
    let (found, later) = state
        .sources
        .found_for(&state.client, &addons, kind, id, prefs, timing)
        .await;
    if let Some(later) = later {
        tauri::async_runtime::spawn(later);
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
    state.check_kids_title(&kind, &id).await?;
    let prefs = prefs_for(&state, &id, binge);
    let found = found_for(&state, &kind, &id, &prefs, Timing::default()).await;
    let history = sources::history(&state.store.lock().unwrap());
    Ok(sources::batch(
        &found,
        &history,
        &prefs,
        &exclude.unwrap_or_default(),
        None,
    ))
}

/// Gather `id`'s links ahead of time (the next episode, during this one's credits), so it
/// starts as soon as it is asked for. Returns how many addons answered with links.
#[tauri::command]
pub async fn prefetch_sources(state: Shared<'_>, kind: String, id: String) -> CmdResult<usize> {
    state.check_kids_title(&kind, &id).await?;
    let prefs = prefs_for(&state, &id, None);
    // Nobody waits on it: every addon gets until the limit.
    let found = found_for(&state, &kind, &id, &prefs, Timing::patient()).await;
    Ok(found.iter().filter(|f| !f.streams.is_empty()).count())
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
    sources::report(
        &state.store.lock().unwrap(),
        &addon_url,
        ok,
        ms,
        torrent,
        source_key.as_deref(),
    )
    .map_err(err)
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
