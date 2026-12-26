//! The films a film is one of (R-DESC-12): the rules are `tutio_core::saga`'s, the questions and
//! the cache `TmdbService::saga`'s.

use tutio_core::saga::Saga;

use super::CmdResult;
use super::localize::LocalizeItem;
use crate::state::Shared;

/// The saga `title` is part of, named in `locale`, as the active profile may see it and with what
/// it has seen. `None` when there is none to show.
#[tauri::command]
pub async fn saga(
    state: Shared<'_>,
    title: LocalizeItem,
    locale: String,
) -> CmdResult<Option<Saga>> {
    let profile = state.profile();
    Ok(state
        .tmdb
        .saga(&state.store, profile, &title, &locale)
        .await)
}
