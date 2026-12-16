//! Settings the page reads and writes (never the device's sign-in secrets).

use super::{CmdResult, err};
use crate::state::Shared;
// ---- settings -------------------------------------------------------------------

/// The session token, the sync server and the active profile have their own commands with their
/// own rules (sign out first, switch profiles): the page never reads or writes them as settings.
fn page_may_use_setting(key: &str) -> bool {
    !tutio_core::store::is_device_secret(key)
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
    // Account-wide choices (synced to the whole family) belong to the owner profile.
    if key.starts_with(tutio_core::sync::ACCOUNT_PREFIX) && !state.is_owner_profile() {
        return Err("owner_only".into());
    }
    state
        .store
        .lock()
        .unwrap()
        .set_setting(&key, &value)
        .map_err(err)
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
