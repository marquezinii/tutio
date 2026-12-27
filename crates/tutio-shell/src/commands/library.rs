//! The active profile's library, playback positions and seen marks.

use tauri::Manager;
use tutio_core::store::{CustomList, LibraryItem, Progress, SeenMark, ViewingStatus};
use tutio_core::viewing::{Played, ViewedTitle};

use super::{CmdResult, err};
use crate::state::{AppState, Shared};
use tutio_core::tmdb_service::TitleRef;

/// A title of the profile's history, as the kids filter asks about it.
fn title_ref(kind: &str, id: &str) -> TitleRef {
    TitleRef {
        kind: kind.to_owned(),
        id: id.to_owned(),
        tmdb_id: None,
    }
}

/// A kids profile sees only what is rated for children here too (R-PROF-10): history from
/// before the profile was marked.
#[tauri::command]
pub async fn continue_watching(state: Shared<'_>) -> CmdResult<Vec<Progress>> {
    let p = state.profile();
    let list = state
        .store
        .lock()
        .unwrap()
        .continue_watching(p, tutio_core::Store::CONTINUE_WATCHING_CARDS)
        .map_err(err)?;
    Ok(state
        .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
        .await)
}

#[tauri::command]
pub async fn watch_history(state: Shared<'_>) -> CmdResult<Vec<LibraryItem>> {
    let p = state.profile();
    let list = state.store.lock().unwrap().watch_history(p).map_err(err)?;
    Ok(state
        .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
        .await)
}

#[tauri::command]
pub fn forget_title(state: Shared<'_>, uid: String, meta_id: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .forget_title(p, &uid, &meta_id)
        .map_err(err)
}

#[tauri::command]
pub fn import_watchlist(
    state: Shared<'_>,
    uid: String,
    items: Vec<LibraryItem>,
) -> CmdResult<usize> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .import_watchlist(p, &uid, &items)
        .map_err(err)
}

#[tauri::command]
pub fn progress_get(state: Shared<'_>, video_id: String) -> CmdResult<Option<Progress>> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .progress(p, &video_id)
        .map_err(err)
}

/// The player's position, dated here: a date from the page (a `Progress` read back and sent
/// again, say) would lose to the copy it came from, or win over newer ones from other devices.
/// `playback` (`playing`, `paused`, `stopped`) is what the player is doing, for the services
/// the profile connected (R-TRK-2); without it (the next episode queued at 0) they hear nothing.
/// `profile` is the uid of the profile the video was opened in: the position is that profile's
/// even when another one is in use by now, and nobody's when it is gone (`Store::viewer`).
/// `played` is the time watched since the last save, for the viewing log (R-LIB-14).
/// `unmoved`: the film is where the player last saved it, so there is no new position to date: the
/// row stays as it is (another device may have gone on from there) and only the services hear it,
/// with no new date for that place either (`Scrobbler::step_unmoved`).
#[tauri::command]
pub fn progress_save(
    app: tauri::AppHandle,
    state: Shared<'_>,
    progress: Progress,
    playback: Option<String>,
    profile: Option<String>,
    played: Option<Played>,
    unmoved: Option<bool>,
) -> CmdResult<()> {
    let progress = Progress {
        updated_at: 0,
        ..progress
    };
    let unmoved = unmoved == Some(true);
    let active = state.profile();
    let p = {
        let st = state.store.lock().unwrap();
        let Some(p) = st.viewer(profile.as_deref(), active).map_err(err)? else {
            return Ok(());
        };
        if !unmoved {
            st.save_playback(p, &progress, played.as_ref())
                .map_err(err)?;
        }
        p
    };
    if progress.duration_secs > 0.0 {
        super::trackers::after_progress_save(
            &app,
            p,
            &progress.video_id,
            &progress.meta_type,
            progress.position_secs / progress.duration_secs,
            playback.as_deref(),
            unmoved,
        );
    }
    Ok(())
}

#[tauri::command]
pub fn progress_remove(state: Shared<'_>, meta_id: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .remove_from_continue_watching(p, &meta_id)
        .map_err(err)
}

/// Time watched where there is no position to save: a live channel, a video of unknown length
/// (R-LIB-14). `profile` as in [`progress_save`].
#[tauri::command]
pub fn viewing_add(
    state: Shared<'_>,
    title: ViewedTitle,
    played: Played,
    profile: Option<String>,
) -> CmdResult<()> {
    let active = state.profile();
    let st = state.store.lock().unwrap();
    match st.viewer(profile.as_deref(), active).map_err(err)? {
        Some(p) => st.log_viewing(p, &title, &played, false).map_err(err),
        None => Ok(()),
    }
}

/// Whether the time the active profile watches is recorded, and whether there is any.
#[tauri::command]
pub fn viewing_status(state: Shared<'_>) -> CmdResult<ViewingStatus> {
    let p = state.profile();
    state.store.lock().unwrap().viewing_status(p).map_err(err)
}

#[tauri::command]
pub fn viewing_set(state: Shared<'_>, on: bool) -> CmdResult<()> {
    let p = state.profile();
    state.store.lock().unwrap().set_viewing(p, on).map_err(err)
}

/// Erase all the time recorded for the active profile, on every device of its account.
#[tauri::command]
pub fn viewing_erase(state: Shared<'_>) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .forget_viewing(p, None)
        .map_err(err)
}

#[tauri::command]
pub async fn library_list(state: Shared<'_>) -> CmdResult<Vec<LibraryItem>> {
    let p = state.profile();
    let list = state.store.lock().unwrap().library(p).map_err(err)?;
    Ok(state
        .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
        .await)
}

#[tauri::command]
pub fn library_add(
    state: Shared<'_>,
    meta_id: String,
    meta_type: String,
    name: String,
    poster: Option<String>,
) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .add_to_library(p, &meta_id, &meta_type, &name, poster.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn library_remove(state: Shared<'_>, meta_id: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .remove_from_library(p, &meta_id)
        .map_err(err)
}

/// The profile's own lists (R-LIB-8).
#[tauri::command]
pub fn lists_list(state: Shared<'_>) -> CmdResult<Vec<CustomList>> {
    let p = state.profile();
    state.store.lock().unwrap().lists(p).map_err(err)
}

#[tauri::command]
pub fn list_create(state: Shared<'_>, name: String) -> CmdResult<CustomList> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .create_list(p, &name)
        .map_err(err)
}

#[tauri::command]
pub fn list_rename(state: Shared<'_>, uid: String, name: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .rename_list(p, &uid, &name)
        .map_err(err)
}

#[tauri::command]
pub fn list_delete(state: Shared<'_>, uid: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .delete_list(p, &uid)
        .map_err(err)
}

/// A list's titles; a kids profile sees only those rated for children (R-PROF-10).
#[tauri::command]
pub async fn list_items(state: Shared<'_>, uid: String) -> CmdResult<Vec<LibraryItem>> {
    let p = state.profile();
    let list = state
        .store
        .lock()
        .unwrap()
        .list_items(p, &uid)
        .map_err(err)?;
    Ok(state
        .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
        .await)
}

/// The uids of the lists holding title `meta_id`.
#[tauri::command]
pub fn lists_with(state: Shared<'_>, meta_id: String) -> CmdResult<Vec<String>> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .lists_with(p, &meta_id)
        .map_err(err)
}

#[tauri::command]
pub fn list_add(
    state: Shared<'_>,
    uid: String,
    meta_id: String,
    meta_type: String,
    name: String,
    poster: Option<String>,
) -> CmdResult<()> {
    let p = state.profile();
    let item = LibraryItem {
        meta_id,
        meta_type,
        name,
        poster,
        added_at: 0,
    };
    state
        .store
        .lock()
        .unwrap()
        .add_to_list(p, &uid, &item)
        .map_err(err)
}

#[tauri::command]
pub fn list_remove(state: Shared<'_>, uid: String, meta_id: String) -> CmdResult<()> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .remove_from_list(p, &uid, &meta_id)
        .map_err(err)
}

#[tauri::command]
pub fn watched_for(state: Shared<'_>, meta_id: String) -> CmdResult<Vec<String>> {
    let p = state.profile();
    state
        .store
        .lock()
        .unwrap()
        .seen_marks_for(p, &meta_id)
        .map_err(err)
}

/// The titles the profile has seen (R-LIB-11), for the posters: ids only, as the cards have
/// them, and the profile's own marks (a kids profile learns nothing new). Reading the title
/// pages of a long history takes a moment, so off the async threads.
#[tauri::command]
pub async fn seen_titles(app: tauri::AppHandle, state: Shared<'_>) -> CmdResult<Vec<String>> {
    let p = state.profile();
    tauri::async_runtime::spawn_blocking(move || {
        tutio_core::seen::seen_titles(&app.state::<AppState>().store, p)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Marking seen also tells the services the profile connected (R-TRK-3); unmarking never
/// deletes anything there (C-6).
#[tauri::command]
pub fn watched_set(
    app: tauri::AppHandle,
    state: Shared<'_>,
    items: Vec<SeenMark>,
    seen: bool,
) -> CmdResult<()> {
    let p = state.profile();
    // Marks the page sets dated here too (see `progress_save`).
    let items: Vec<SeenMark> = items
        .into_iter()
        .map(|w| SeenMark { marked_at: 0, ..w })
        .collect();
    let new = state
        .store
        .lock()
        .unwrap()
        .set_seen_marks(p, &items, seen)
        .map_err(err)?;
    if !new.is_empty() {
        super::trackers::after_marked_seen(&app, p, new);
    }
    Ok(())
}
