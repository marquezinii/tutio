//! The calendar of the followed series' episodes (R-DESC-1; the rules are
//! `tutio_core::calendar`'s and `tutio_core::episodes`').

use tutio_core::calendar;
use tutio_core::episodes::Calendar;
use tutio_core::for_you::Sources;

use super::{CmdResult, err};
use crate::state::Shared;

/// With `retry` (the person asked again), series that couldn't be loaded a moment ago too.
#[tauri::command]
pub async fn calendar(state: Shared<'_>, retry: bool) -> CmdResult<Calendar> {
    let profile = state.profile();
    let addons = state.enabled_addons().await;
    let from = Sources {
        store: &state.store,
        client: &state.client,
        addons: &addons,
        tmdb: &state.tmdb,
    };
    calendar::calendar(from, profile, retry).await.map_err(err)
}
