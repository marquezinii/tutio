//! Profiles: listing, creating, editing, deleting and switching.

use serde::Serialize;
use tutio_core::keys;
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

/// Whether the profile in use is a kids profile, and why it sees nothing when it can't be
/// filtered (R-PROF-10).
#[tauri::command]
pub fn kids_status(state: Shared<'_>) -> tutio_core::tmdb_service::KidsStatus {
    state.kids_status()
}

#[tauri::command]
pub fn profile_switch(state: Shared<'_>, id: i64, pin: Option<String>) -> CmdResult<()> {
    switch_to(&state, id, pin.as_deref())
}

/// Use profile `id`. One with a PIN asks it every time it is chosen, even when it is the one
/// already in use ("Who's watching?" at launch): the rule and the pause after wrong PINs are
/// `PinTries::unlock`'s, and the wrong PINs are kept in the store, so reopening the app doesn't
/// end a pause.
fn switch_to(state: &AppState, id: i64, pin: Option<&str>) -> CmdResult<()> {
    let _turn = state.pin_turn.lock().unwrap();
    let (guard, stored, mut tries) = {
        let store = state.store.lock().unwrap();
        if !store.profiles().map_err(err)?.iter().any(|p| p.id == id) {
            return Err("profile not found".into());
        }
        // Whose PIN: the profile's own, or the main profile's when leaving a kids profile.
        let guard = store.pin_guard(state.profile(), id).map_err(err)?;
        match guard {
            Some(g) => (
                g,
                store.profile_pin(g).map_err(err)?,
                store.pin_tries(g).map_err(err)?,
            ),
            None => (id, None, Default::default()),
        }
    };
    // Checked without the store: the hash takes a moment, and the app keeps using the store.
    let unlocked = tries.unlock_now(stored.as_deref(), pin);
    let store = state.store.lock().unwrap();
    if stored.is_some() {
        store.set_pin_tries(guard, &tries).map_err(err)?;
    }
    unlocked.map_err(|r| r.to_string())?;
    store
        .set_setting(keys::ACTIVE_PROFILE, &id.to_string())
        .map_err(err)?;
    *state.profile.lock().unwrap() = id;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tutio_core::Store;
    use tutio_core::store::hash_pin;

    #[test]
    fn a_locked_profile_is_chosen_only_with_its_pin() {
        let store = Store::open_in_memory().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        let state = AppState::for_tests(store);
        let main = state.profile();
        state
            .store
            .lock()
            .unwrap()
            .set_account_pin(main, Some(&hash_pin("1234", &[9; 16], 1_000)))
            .unwrap();
        switch_to(&state, kid, None).unwrap();
        assert_eq!(switch_to(&state, main, None), Err("pin_required".into()));
        assert_eq!(
            switch_to(&state, main, Some("0000")),
            Err("pin_wrong".into())
        );
        assert_eq!(state.profile(), kid, "still the kid's");
        switch_to(&state, main, Some("1234")).unwrap();
        assert_eq!(state.profile(), main);
        assert_eq!(
            switch_to(&state, main, None),
            Err("pin_required".into()),
            "asked again even when it is the one in use"
        );
        for _ in 1..tutio_core::store::PIN_TRIES {
            assert_eq!(
                switch_to(&state, main, Some("0000")),
                Err("pin_wrong".into())
            );
        }
        assert_eq!(
            switch_to(&state, main, Some("0000")),
            Err("pin_wait:30".into())
        );
        assert!(
            switch_to(&state, main, Some("1234"))
                .unwrap_err()
                .starts_with("pin_wait:"),
            "five wrong ones in a row: a pause, the right PIN included"
        );
        assert!(
            state.store.lock().unwrap().pin_tries(main).unwrap().until > 0,
            "kept in the store, for the next launch"
        );
    }

    /// Leaving a kids profile for an open one takes the main profile's PIN (R-PROF-10).
    #[test]
    fn leaving_a_kids_profile_takes_the_main_profiles_pin() {
        let store = Store::open_in_memory().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        let open = store.create_profile("Open", "#fff", None).unwrap().id;
        store.set_account_kids(kid, true).unwrap();
        let state = AppState::for_tests(store);
        let main = state.profile();
        state
            .store
            .lock()
            .unwrap()
            .set_account_pin(main, Some(&hash_pin("1234", &[9; 16], 1_000)))
            .unwrap();
        switch_to(&state, kid, None).unwrap();
        assert_eq!(switch_to(&state, open, None), Err("pin_required".into()));
        assert_eq!(
            switch_to(&state, open, Some("0000")),
            Err("pin_wrong".into())
        );
        assert_eq!(
            state.store.lock().unwrap().pin_tries(main).unwrap().wrong,
            1,
            "counted against the PIN that was asked"
        );
        switch_to(&state, open, Some("1234")).unwrap();
        assert_eq!(state.profile(), open);
        // A kids profile can't add a way out either.
        switch_to(&state, kid, None).unwrap();
        assert!(!state.store.lock().unwrap().may_manage_device(kid).unwrap());
    }
}
