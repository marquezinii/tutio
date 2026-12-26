//! Installing, removing, switching and ordering add-ons, and who may change them.

use serde::Serialize;
use tutio_core::Addon;

use super::{CmdResult, err};
use crate::state::Shared;

#[tauri::command]
pub async fn addons_list(state: Shared<'_>) -> CmdResult<Vec<Addon>> {
    Ok(state.addons.read().await.clone())
}

#[tauri::command]
pub async fn addon_install(state: Shared<'_>, url: String) -> CmdResult<Addon> {
    state.check_family_lock()?;
    let (addon, new) = state.install_addon(&url).await.map_err(err)?;
    // A reconfigured add-on replaces its older copy (R-ADD-8).
    let replaced = new
        && state
            .store
            .lock()
            .unwrap()
            .retire_older_copies(&addon, &[])
            .map_err(err)?;
    if replaced {
        state.reload_addons().await.map_err(err)?;
    }
    Ok(addon)
}

#[tauri::command]
pub async fn addon_remove(state: Shared<'_>, transport_url: String) -> CmdResult<()> {
    state.check_family_lock()?;
    state
        .store
        .lock()
        .unwrap()
        .remove_addon(&transport_url)
        .map_err(err)?;
    state
        .addons
        .write()
        .await
        .retain(|a| a.transport_url != transport_url);
    Ok(())
}

#[tauri::command]
pub async fn addon_set_enabled(
    state: Shared<'_>,
    transport_url: String,
    enabled: bool,
) -> CmdResult<()> {
    state.check_family_lock()?;
    state
        .store
        .lock()
        .unwrap()
        .set_addon_enabled(&transport_url, enabled)
        .map_err(err)?;
    state.reload_addons().await.map_err(err)
}

#[tauri::command]
pub async fn addons_reorder(state: Shared<'_>, transport_urls: Vec<String>) -> CmdResult<()> {
    state.check_family_lock()?;
    state
        .store
        .lock()
        .unwrap()
        .reorder_addons(&transport_urls)
        .map_err(err)?;
    state.reload_addons().await.map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonsAccess {
    /// This profile may install/remove/reorder addons.
    editable: bool,
    /// The main profile turned on the family lock.
    locked: bool,
    is_main: bool,
    main_name: String,
    /// `None` only on a device with no profile at all.
    main_id: Option<i64>,
}

#[tauri::command]
pub fn addons_editable(state: Shared<'_>) -> CmdResult<AddonsAccess> {
    let active = state.profile();
    let st = state.store.lock().unwrap();
    let main_id = st.main_profile_id().map_err(err)?;
    let main_name = st
        .profiles()
        .map_err(err)?
        .into_iter()
        .find(|p| Some(p.id) == main_id)
        .map(|p| p.name)
        .unwrap_or_default();
    Ok(AddonsAccess {
        editable: st.may_change_addons(active).map_err(err)?,
        locked: st.family_locked().map_err(err)?,
        is_main: st.is_main_profile(active).map_err(err)?,
        main_name,
        main_id,
    })
}
