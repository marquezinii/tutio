//! Installing, removing, switching and ordering add-ons, and who may change them.

use serde::Serialize;
use tutio_core::Addon;

use super::{CmdResult, err};
use crate::state::Shared;
// ---- addons -----------------------------------------------------------------

#[tauri::command]
pub async fn addons_list(state: Shared<'_>) -> CmdResult<Vec<Addon>> {
    Ok(state.addons.read().await.clone())
}

#[tauri::command]
pub async fn addon_install(state: Shared<'_>, url: String) -> CmdResult<Addon> {
    state.check_addons_editable()?;
    state.install_addon(&url).await.map_err(err)
}

#[tauri::command]
pub async fn addon_remove(state: Shared<'_>, transport_url: String) -> CmdResult<()> {
    state.check_addons_editable()?;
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
    state.check_addons_editable()?;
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
    state.check_addons_editable()?;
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
    /// The owner turned on the family lock.
    locked: bool,
    is_owner: bool,
    owner_name: String,
    owner_id: Option<i64>,
}

#[tauri::command]
pub fn addons_editable(state: Shared<'_>) -> AddonsAccess {
    let is_owner = state.is_owner_profile();
    let (locked, owner_name, owner_id) = {
        let st = state.store.lock().unwrap();
        let locked = st
            .setting(crate::state::ADDONS_LOCKED)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1");
        let owner_id = st.owner_profile_id().ok().flatten();
        let owner = st
            .profiles()
            .ok()
            .and_then(|ps| ps.into_iter().find(|p| Some(p.id) == owner_id))
            .map(|p| p.name)
            .unwrap_or_default();
        (locked, owner, owner_id)
    };
    AddonsAccess {
        editable: !locked || is_owner,
        locked,
        is_owner,
        owner_name,
        owner_id,
    }
}
