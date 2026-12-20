//! Profiles: listing, creating, editing, deleting and switching.

use serde::Serialize;
use tutio_core::keys;
use tutio_core::store::Profile;

use super::{CmdResult, err};
use crate::state::Shared;
// ---- profiles ---------------------------------------------------------------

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
    state
        .store
        .lock()
        .unwrap()
        .create_profile(&name, &color, avatar.as_deref())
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
    let active = state.profile();
    let store = state.store.lock().unwrap();
    // As on Netflix, the main profile stays; with the family lock on, only it removes other
    // people's profiles (`Store::check_profile_delete`).
    store.check_profile_delete(active, id).map_err(err)?;
    store.delete_profile(id).map_err(err)?;
    let mut active = state.profile.lock().unwrap();
    if *active == id {
        *active = store.profiles().map_err(err)?[0].id;
        store
            .set_setting(keys::ACTIVE_PROFILE, &active.to_string())
            .map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn profile_switch(state: Shared<'_>, id: i64) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    if !store.profiles().map_err(err)?.iter().any(|p| p.id == id) {
        return Err("profile not found".into());
    }
    store
        .set_setting(keys::ACTIVE_PROFILE, &id.to_string())
        .map_err(err)?;
    *state.profile.lock().unwrap() = id;
    Ok(())
}
