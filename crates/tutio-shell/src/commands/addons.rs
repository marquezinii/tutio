//! Installing, removing, switching and ordering add-ons, and who may change them.

use serde::Serialize;
use tutio_core::keys;
use tutio_core::{Addon, Store};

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
    let addon = state.install_addon(&url).await.map_err(err)?;
    let replaced = retire_older_copies(&mut state.store.lock().unwrap(), &addon).map_err(err)?;
    if replaced {
        state.reload_addons().await.map_err(err)?;
    }
    Ok(addon)
}

/// Configuring an add-on (a new debrid key, other options) gives it a new address with the
/// same manifest id. As in Stremio, the new address replaces the old one and takes its place
/// in the list; kept side by side, every stream list, search and row would come twice, and
/// the old key would keep failing. Call right after `addon` was stored. Returns whether an
/// older copy was removed (the removal is synced like one done by hand).
pub(crate) fn retire_older_copies(st: &mut Store, addon: &Addon) -> tutio_core::Result<bool> {
    if addon.manifest.id.is_empty() {
        return Ok(false);
    }
    let installed = st.addons()?;
    let older: Vec<&str> = installed
        .iter()
        .filter(|a| a.manifest.id == addon.manifest.id && a.transport_url != addon.transport_url)
        .map(|a| a.transport_url.as_str())
        .collect();
    let Some(first) = older.first() else {
        return Ok(false);
    };
    // The new address goes where the first older copy was; the others leave the list.
    let order: Vec<String> = installed
        .iter()
        .map(|a| a.transport_url.as_str())
        .filter(|u| *u != addon.transport_url)
        .filter_map(|u| {
            if u == *first {
                Some(addon.transport_url.clone())
            } else if older.contains(&u) {
                None
            } else {
                Some(u.to_owned())
            }
        })
        .collect();
    for url in &older {
        st.remove_addon(url)?;
    }
    let now: Vec<String> = st.addons()?.into_iter().map(|a| a.transport_url).collect();
    if now != order {
        st.reorder_addons(&order)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon(id: &str, url: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": id, "name": id})).unwrap(),
            enabled: true,
        }
    }

    #[test]
    fn a_reconfigured_addon_replaces_the_old_address_in_place() {
        let mut st = Store::open_in_memory().unwrap();
        for a in [
            addon("cinemeta", "https://c/manifest.json"),
            addon("torrentio", "https://t/old/manifest.json"),
            addon("subs", "https://s/manifest.json"),
        ] {
            st.upsert_addon(&a).unwrap();
        }
        let new = addon("torrentio", "https://t/new/manifest.json");
        st.upsert_addon(&new).unwrap();
        assert!(retire_older_copies(&mut st, &new).unwrap());
        let urls: Vec<_> = st
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| a.transport_url)
            .collect();
        assert_eq!(
            urls,
            [
                "https://c/manifest.json",
                "https://t/new/manifest.json",
                "https://s/manifest.json"
            ]
        );
        assert!(st.addon_was_removed("https://t/old/manifest.json").unwrap());
        // Nothing else shares the id: nothing changes.
        let other = addon("other", "https://o/manifest.json");
        st.upsert_addon(&other).unwrap();
        assert!(!retire_older_copies(&mut st, &other).unwrap());
        assert_eq!(st.addons().unwrap().len(), 4);
    }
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
            .setting(keys::ADDONS_LOCKED)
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
