//! Who is in a title (R-DESC-6) and a person's page (cast and directors, R-DESC-3): the rules
//! and the cache are `tutio_core::tmdb_service`'s (`TmdbService::title_cast`, `person`).

use tutio_core::tmdb::{EpisodeRef, Person, TitleCast};

use super::CmdResult;
use super::localize::LocalizeItem;
use crate::state::Shared;

/// Who is in `title`, or in one `episode` of it. `None` when there is nobody to show. The
/// interface asks only with "Titles and posters in your language" on.
#[tauri::command]
pub async fn title_cast(
    state: Shared<'_>,
    title: LocalizeItem,
    episode: Option<EpisodeRef>,
) -> CmdResult<Option<TitleCast>> {
    Ok(state
        .tmdb
        .title_cast(&state.store, &title, episode.as_ref())
        .await)
}

/// `name`'s page, as credited on `title`, in `locale`, as the active profile may see it.
/// `person_id`: TMDB's id for them, when `title_cast` gave it. `None` when TMDB can't be asked
/// now or doesn't know the person. The interface offers it only with "Titles and posters in
/// your language" on.
#[tauri::command]
pub async fn person(
    state: Shared<'_>,
    name: String,
    person_id: Option<u64>,
    title: LocalizeItem,
    locale: String,
) -> CmdResult<Option<Person>> {
    let profile = state.profile();
    Ok(state
        .tmdb
        .person(&state.store, profile, &name, person_id, &title, &locale)
        .await)
}
