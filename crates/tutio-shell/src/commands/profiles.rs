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
    let is_owner = state.is_owner_profile();
    let store = state.store.lock().unwrap();
    let target_is_owner = store.owner_profile_id().map_err(err)? == Some(id);
    if !may_edit_profile(is_owner, target_is_owner) {
        return Err("owner_only".into());
    }
    store
        .update_profile(id, &name, &color, avatar.as_deref())
        .map_err(err)
}

/// The main profile (it holds the family's add-on setup) is renamed only by itself; any
/// profile edits the others, as before.
fn may_edit_profile(active_is_owner: bool, target_is_owner: bool) -> bool {
    active_is_owner || !target_is_owner
}

#[tauri::command]
pub fn profile_delete(state: Shared<'_>, id: i64) -> CmdResult<()> {
    let is_owner = state.is_owner_profile();
    let store = state.store.lock().unwrap();
    // As on Netflix, the main profile stays: it holds the family's add-on setup.
    if store.owner_profile_id().map_err(err)? == Some(id) {
        return Err("main_profile".into());
    }
    // With the family setup locked, only the main profile removes other people's profiles.
    let locked = store
        .setting(keys::ADDONS_LOCKED)
        .map_err(err)?
        .is_some_and(|v| v == "1");
    if locked && !is_owner && *state.profile.lock().unwrap() != id {
        return Err("owner_only".into());
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_owner_renames_the_main_profile() {
        assert!(may_edit_profile(true, true));
        assert!(may_edit_profile(true, false));
        assert!(may_edit_profile(false, false));
        assert!(!may_edit_profile(false, true));
    }
}
