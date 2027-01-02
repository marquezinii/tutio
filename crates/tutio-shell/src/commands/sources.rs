//! Automatic mode: every addon's links for a title, ranked best-first for this person and
//! device, and the reports that teach the ranking what plays here.

use tauri::{AppHandle, Manager};
use tutio_core::autopick::{Binge, Candidate, Prefs, Timing, TooHeavy};
use tutio_core::health::AddonHealth;
use tutio_core::rt::BoxFuture;
use tutio_core::sources::{self, Ask, PickedFor, Report, Watched, Went};
use tutio_core::types::Stream;

use super::playback::prefs::player_prefs;
use super::{CmdResult, err};
use crate::state::{AppState, Shared};

/// The person's preferences for automatic mode, for the title `id` on this device.
fn prefs_for(app: &AppHandle, state: &Shared<'_>, id: &str, binge: Option<Binge>) -> Prefs {
    let player = player_prefs(state);
    let turns_on = player.smart_hdr == Some(true);
    let here = (state.screens)(app, false).into_iter().next();
    Prefs {
        hdr: here.is_some_and(|screen| screen.shows(turns_on)),
        ..player.source_prefs(&state.language(), id, binge, cfg!(target_os = "android"))
    }
}

/// The add-ons are asked in the background: whoever waits may stop before the last answers. Once it
/// is over, how each of them answered is written down.
pub(super) fn in_background(app: &AppHandle) -> impl Fn(BoxFuture<()>) + use<> {
    let app = app.clone();
    move |work| {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            work.await;
            let state = app.state::<AppState>();
            let addons = state.enabled_addons().await;
            sources::keep_heard(&state.store, &state.client, &addons).await;
        });
    }
}

/// Automatic mode: every addon's streams for `id`, ranked best-first for this person and
/// device. Links in `exclude` (already tried) are left out. `binge`: the link the previous
/// episode played from, so the next one prefers the same release. `minutes`: how long the title
/// lasts, when its page said. `beside`: the source the player still has open; `ahead`: this only
/// finds who could take over from it (Seamless Failover, `docs/seamless-failover.md`). `too_heavy`:
/// what this device didn't keep up with, so that only lighter ones come (Decoder AutoTune).
#[tauri::command]
#[allow(clippy::too_many_arguments)] // The page's own, by name.
pub async fn auto_sources(
    app: AppHandle,
    state: Shared<'_>,
    kind: String,
    id: String,
    exclude: Option<Vec<String>>,
    binge: Option<Binge>,
    minutes: Option<f64>,
    beside: Option<Stream>,
    ahead: Option<bool>,
    too_heavy: Option<TooHeavy>,
) -> CmdResult<Vec<Candidate>> {
    state.check_kids_title(&kind, &id).await?;
    let mut prefs = prefs_for(&app, &state, &id, binge);
    prefs.secs = minutes.map(|m| m * 60.0);
    prefs.too_heavy = too_heavy;
    let addons = state.enabled_addons().await;
    let down = sources::down(&state.store, &state.client, &addons);
    let ask = Ask {
        client: &state.client,
        addons: &addons,
        kind: &kind,
        id: &id,
        prefs: &prefs,
        browser: None,
        timing: Timing::default(),
        down: &down,
    };
    let here = state.here(&app).await;
    let history = sources::history(&state.store.lock().unwrap(), &here);
    let exclude = exclude.unwrap_or_default();
    state
        .sources
        .auto_batch(
            ask,
            &exclude,
            beside.as_ref(),
            ahead.unwrap_or(false),
            &history,
            in_background(&app),
        )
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
pub async fn prefetch_sources(
    app: AppHandle,
    state: Shared<'_>,
    kind: String,
    id: String,
) -> CmdResult<usize> {
    state.check_kids_title(&kind, &id).await?;
    let prefs = prefs_for(&app, &state, &id, None);
    let addons = state.enabled_addons().await;
    let down = sources::down(&state.store, &state.client, &addons);
    let ask = Ask {
        client: &state.client,
        addons: &addons,
        kind: &kind,
        id: &id,
        prefs: &prefs,
        browser: None,
        timing: Timing::default(),
        down: &down,
    };
    let gathering = state.sources.gathering(&ask, in_background(&app));
    Ok(gathering.wait_for_all().await.len())
}

/// The player reports how each attempt went; this is what makes automatic mode learn. `ms`: time
/// to picture, when it played. `picked_for`: the title, when the person picked this source by
/// hand for it: what they like better than automatic mode's own choice is learned too.
#[tauri::command]
pub async fn source_report(
    app: AppHandle,
    state: Shared<'_>,
    source: Candidate,
    went: Went,
    ms: u64,
    picked_for: Option<PickedFor>,
) -> CmdResult<()> {
    let here = state.here(&app).await;
    if let Some(title) = picked_for.filter(|_| went == Went::Played) {
        let prefs = prefs_for(&app, &state, &title.id, None);
        let addons = state.enabled_addons().await;
        let ask = Ask {
            client: &state.client,
            addons: &addons,
            kind: &title.kind,
            id: &title.id,
            prefs: &prefs,
            browser: None,
            timing: Timing::default(),
            down: &[],
        };
        let store = state.store.lock().unwrap();
        let picked = state.sources.picked(&store, &here, &ask, &source);
        if let Err(e) = picked {
            tracing::warn!(error = %e, "a pick by hand taught nothing");
        }
    }
    let report = Report {
        source: &source,
        went,
        ms,
    };
    let store = state.store.lock().unwrap();
    state.sources.report(&store, &here, &report).map_err(err)
}

/// The player left a source that had played: how it went on teaches how heavy a film this
/// network and the source's server keep up with.
#[tauri::command]
pub async fn source_ran(
    app: AppHandle,
    state: Shared<'_>,
    source: Candidate,
    watched: Watched,
) -> CmdResult<()> {
    let here = state.here(&app).await;
    let store = state.store.lock().unwrap();
    let told = state.sources.ran(&store, &here, &source, &watched);
    told.map_err(err)
}

#[tauri::command]
pub fn source_stats_clear(state: Shared<'_>) -> CmdResult<()> {
    sources::forget_history(&state.store, &state.client, &state.sources).map_err(err)
}

/// How each installed add-on that gives sources has answered and played on this device lately
/// (R-ADD-12). `utc_offset`: how many minutes the person's clock is ahead of UTC, for their days.
#[tauri::command]
pub async fn sources_health(state: Shared<'_>, utc_offset: i32) -> CmdResult<Vec<AddonHealth>> {
    let addons = state.addons.read().await.clone();
    sources::health(&state.store, &state.client, &addons, utc_offset).map_err(err)
}
