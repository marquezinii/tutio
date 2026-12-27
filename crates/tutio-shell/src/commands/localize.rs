//! Titles, synopses, posters, logos and trailers in the app's language (TMDB), for what is on
//! screen. The rules, the gate and the cache are `tutio_core::tmdb_service`'s.

use tutio_core::tmdb::{Localized, Trailers};

use super::CmdResult;
use crate::state::Shared;

pub use tutio_core::tmdb_service::TitleRef as LocalizeItem;

/// The build has a TMDB token: Settings offers the switch only then.
#[tauri::command]
pub fn localize_available(state: Shared<'_>) -> bool {
    state.tmdb.available()
}

/// One answer per item, in order: what changes in `locale` (all fields empty when nothing
/// official exists in that language), or `None` when it couldn't be asked (offline, TMDB down,
/// no token): the UI shows the add-on's data and asks again another time.
#[tauri::command]
pub async fn localize(
    state: Shared<'_>,
    items: Vec<LocalizeItem>,
    locale: String,
) -> CmdResult<Vec<Option<Localized>>> {
    Ok(state.tmdb.localize(&state.store, &items, &locale).await)
}

/// A title's trailers in `locale`'s language and in English (R-SET-2: the interface asks only
/// with "Titles and posters in your language" on). `None` when TMDB can't be asked.
#[tauri::command]
pub async fn trailers(
    state: Shared<'_>,
    item: LocalizeItem,
    locale: String,
) -> CmdResult<Option<Trailers>> {
    Ok(state.tmdb.trailers(&state.store, &item, &locale).await)
}
