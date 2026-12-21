//! A person's page (cast and directors, R-DESC-3): the rules and the cache are
//! `tutio_core::tmdb_service`'s (`TmdbService::person`).

use tutio_core::tmdb::Person;

use super::CmdResult;
use super::localize::LocalizeItem;
use crate::state::Shared;

/// `name`'s page, as credited on `title`, in `locale`, as the active profile may see it. `None`
/// when TMDB can't be asked now or doesn't know the person. The interface offers it only with
/// "Titles and posters in your language" on.
#[tauri::command]
pub async fn person(
    state: Shared<'_>,
    name: String,
    title: LocalizeItem,
    locale: String,
) -> CmdResult<Option<Person>> {
    let profile = state.profile();
    Ok(state
        .tmdb
        .person(&state.store, profile, &name, &title, &locale)
        .await)
}
