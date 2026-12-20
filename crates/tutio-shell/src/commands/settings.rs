//! Settings the page reads and writes (never the device's sign-in secrets).

use super::{CmdResult, err};
use crate::state::Shared;
use tutio_core::keys;

/// The session token, the sync server and the active profile have their own commands with their
/// own rules (sign out first, switch profiles): the page never reads or writes them as settings.
fn page_may_use_setting(key: &str) -> bool {
    !keys::is_device_secret(key)
}

#[tauri::command]
pub fn setting_get(state: Shared<'_>, key: String) -> CmdResult<Option<String>> {
    if !page_may_use_setting(&key) {
        return Err("not_allowed".into());
    }
    state.store.lock().unwrap().setting(&key).map_err(err)
}

#[tauri::command]
pub fn setting_set(state: Shared<'_>, key: String, value: String) -> CmdResult<()> {
    if !page_may_use_setting(&key) {
        return Err("not_allowed".into());
    }
    // The family lock is set on the account's web page only; the app reads it (R-ADD-4).
    if keys::set_on_account_page(&key) {
        return Err("account_page".into());
    }
    // Account-wide choices (synced to the whole family) belong to the main profile.
    if keys::is_account(&key) && !state.is_main_profile() {
        return Err("main_only".into());
    }
    let active = state.profile();
    let store = state.store.lock().unwrap();
    // A kids profile keeps the language and the TMDB switch (R-PROF-10).
    if !store.may_set_setting(active, &key, &value).map_err(err)? {
        return Err("kids_profile".into());
    }
    store.set_setting(&key, &value).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_page_cannot_touch_device_secrets() {
        for key in ["sync.session", "sync.url", "sync.key", "active_profile"] {
            assert!(!page_may_use_setting(key), "{key}");
        }
        assert!(page_may_use_setting("player"));
        assert!(page_may_use_setting("account.owner"));
    }
}
