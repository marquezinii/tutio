//! Profiles: listing, creating, editing, deleting and switching.

use serde::Serialize;
use tutio_core::store::Profile;

use super::{CmdResult, err};

use crate::state::{AppState, Shared};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesState {
    profiles: Vec<Profile>,
    active: i64,
}

#[tauri::command]
pub fn profiles_list(state: Shared<'_>) -> CmdResult<ProfilesState> {
    Ok(ProfilesState {
        profiles: state.store.lock().unwrap().profiles().map_err(err)?,
        active: state.profile(),
    })
}

#[tauri::command]
pub fn profile_create(
    state: Shared<'_>,
    name: String,
    color: String,
    avatar: Option<String>,
) -> CmdResult<Profile> {
    let active = state.profile();
    let store = state.store.lock().unwrap();
    // Any profile adds people (R-PROF-7), except a kids profile (R-PROF-10).
    if !store.may_manage_device(active).map_err(err)? {
        return Err("kids_profile".into());
    }
    store
        .add_profile(active, &name, &color, avatar.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn profile_update(
    state: Shared<'_>,
    id: i64,
    name: String,
    color: String,
    avatar: Option<String>,
) -> CmdResult<()> {
    let active = state.profile();
    let store = state.store.lock().unwrap();
    if !store.may_edit_profile(active, id).map_err(err)? {
        return Err("main_only".into());
    }
    store
        .update_profile(id, &name, &color, avatar.as_deref())
        .map_err(err)
}

#[tauri::command]
pub fn profile_delete(state: Shared<'_>, id: i64) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    let mut active = state.profile.lock().unwrap();
    // As on Netflix, the main profile stays; with the family lock on, only it removes other
    // people's profiles (`Store::check_profile_delete`).
    store.check_profile_delete(*active, id).map_err(err)?;
    store.delete_profile(id).map_err(err)?;
    if let Some(next) = store.replace_missing_profile(*active).map_err(err)? {
        *active = next;
    }
    Ok(())
}

/// Whether the profile in use is a kids profile, and why it sees nothing when it can't be
/// filtered (R-PROF-10).
#[tauri::command]
pub fn kids_status(state: Shared<'_>) -> tutio_core::tmdb_service::KidsStatus {
    state.kids_status()
}

#[tauri::command]
pub fn profile_switch(
    state: Shared<'_>,
    id: i64,
    pin: Option<String>,
    grown_up: Option<bool>,
) -> CmdResult<()> {
    switch_to(&state, id, pin.as_deref(), grown_up == Some(true))
}

/// Use profile `id` (`tutio_core::store::switch_profile`: the PIN and the pause after wrong
/// ones).
fn switch_to(state: &AppState, id: i64, pin: Option<&str>, grown_up: bool) -> CmdResult<()> {
    tutio_core::store::switch_profile(
        &state.store,
        &state.pin_turn,
        state.profile(),
        id,
        pin,
        grown_up,
    )?;
    *state.profile.lock().unwrap() = id;
    Ok(())
}
