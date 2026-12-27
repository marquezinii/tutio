//! Automatic mode: every addon's links for a title, ranked best-first for this person and
//! device, and the reports that teach the ranking what plays here.

use tutio_core::autopick::{self, Binge, Prefs, Timing};
use tutio_core::sources::{self, Ask};

use super::playback::prefs::player_prefs;
use super::{CmdResult, err};
use crate::state::Shared;

/// The person's preferences for automatic mode, for the title `id` on this device.
fn prefs_for(state: &Shared<'_>, id: &str, binge: Option<Binge>) -> Prefs {
    player_prefs(state).source_prefs(&state.language(), id, binge, cfg!(target_os = "android"))
}

/// The add-ons are asked in the background: whoever waits may stop before the last answers.
fn in_background(work: tutio_core::rt::BoxFuture<()>) {
    tauri::async_runtime::spawn(work);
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
    let addons = state.enabled_addons().await;
    let ask = Ask {
        client: &state.client,
        addons: &addons,
        kind: &kind,
        id: &id,
        prefs: &prefs,
        browser: None,
        timing: Timing::default(),
    };
    let history = sources::history(&state.store.lock().unwrap());
    let exclude = exclude.unwrap_or_default();
    state
        .sources
        .auto_batch(ask, &exclude, &history, in_background)
        .await
        .map_err(err)
}

/// Whether anything answers out there: asked when a source fails, before it is blamed.
#[tauri::command]
pub async fn addons_answer(state: Shared<'_>) -> CmdResult<bool> {
    let addons = state.enabled_addons().await;
    Ok(state.client.any_answers(&addons).await)
}

/// Gather `id`'s links ahead of time (the title whose page is open, or the next episode during
/// this one's credits), so it starts as soon as it is asked for: a play meanwhile joins it.
/// Returns how many addons answered with links.
#[tauri::command]
pub async fn prefetch_sources(state: Shared<'_>, kind: String, id: String) -> CmdResult<usize> {
    state.check_kids_title(&kind, &id).await?;
    let prefs = prefs_for(&state, &id, None);
    let addons = state.enabled_addons().await;
    let ask = Ask {
        client: &state.client,
        addons: &addons,
        kind: &kind,
        id: &id,
        prefs: &prefs,
        browser: None,
        timing: Timing::default(),
    };
    let gathering = state.sources.gathering(&ask, in_background);
    Ok(gathering.wait_for_all().await.len())
}

/// The player reports how each attempt went; this is what makes automatic mode learn.
/// `torrent`: which kind of source it was, so an add-on's torrents and direct sources are
/// judged apart. `source_key`: the source's key (`streamKey`), so one that failed is tried after
/// the others next time. `servers`: the candidate's, so one server behind the add-on is judged
/// apart from the others.
#[tauri::command]
pub fn source_report(
    state: Shared<'_>,
    addon_url: String,
    ok: bool,
    ms: u64,
    torrent: Option<bool>,
    source_key: Option<String>,
    servers: Option<Vec<String>>,
) -> CmdResult<()> {
    let report = sources::Report {
        addon_url: &addon_url,
        ok,
        ms,
        torrent,
        source_key: source_key.as_deref(),
        servers: servers.as_deref().unwrap_or_default(),
    };
    sources::report(&state.store.lock().unwrap(), report).map_err(err)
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
