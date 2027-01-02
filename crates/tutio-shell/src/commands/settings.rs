//! Settings the page reads and writes (never the device's sign-in secrets).

use super::{CmdResult, err};
use crate::state::Shared;
use serde_json::Value;
use tauri::AppHandle;
use tutio_core::hdr::Screen;
use tutio_core::keys;

/// The session token, the sync server and the active profile have their own commands with
/// their own rules (sign out first, switch profiles): the page never reads them as settings.
#[tauri::command]
pub fn setting_get(state: Shared<'_>, key: String) -> CmdResult<Option<String>> {
    if keys::is_device_secret(&key) {
        return Err("not_allowed".into());
    }
    state.store.lock().unwrap().setting(&key).map_err(err)
}

/// Who may save what is `Store::page_setting_refusal`'s (R-ADD-4, R-PROF-10).
#[tauri::command]
pub fn setting_set(state: Shared<'_>, key: String, value: String) -> CmdResult<()> {
    let active = state.profile();
    let store = state.store.lock().unwrap();
    if let Some(code) = store
        .page_setting_refusal(active, &key, &value)
        .map_err(err)?
    {
        return Err(code.into());
    }
    store.set_setting(&key, &value).map_err(err)
}

/// This device's screens, the one Tutio is on first (Smart HDR, docs/smart-hdr.md).
#[tauri::command]
pub async fn screens(app: AppHandle, state: Shared<'_>) -> CmdResult<Vec<Screen>> {
    Ok((state.screens)(&app, true))
}

/// The player's preferences in force for whoever is using Tutio: this device's and their own
/// (`Store::player_prefs`).
#[tauri::command]
pub fn player_prefs_get(state: Shared<'_>) -> CmdResult<Value> {
    let active = state.profile();
    let store = state.store.lock().unwrap();
    store.player_prefs(active).map(Value::Object).map_err(err)
}

/// `changes`: the preferences that changed, `null` for one back to its default. Each is kept
/// where it lives, on this device or with the profile (R-SET-6).
#[tauri::command]
pub fn player_prefs_set(state: Shared<'_>, changes: Value) -> CmdResult<()> {
    let Value::Object(changes) = changes else {
        return Err("invalid_prefs".into());
    };
    let active = state.profile();
    let store = state.store.lock().unwrap();
    store.save_player_prefs(active, changes).map_err(err)
}

/// The language of whoever is using Tutio; none before the first launch settled one.
#[tauri::command]
pub fn language_get(state: Shared<'_>) -> CmdResult<Option<String>> {
    let active = state.profile();
    let store = state.store.lock().unwrap();
    store.language(active).map_err(err)
}

/// Whoever is using Tutio changes their language; a kids profile can't (`kids_profile`).
#[tauri::command]
pub fn language_set(state: Shared<'_>, language: String) -> CmdResult<()> {
    let active = state.profile();
    let store = state.store.lock().unwrap();
    store.choose_language(active, &language).map_err(err)
}
