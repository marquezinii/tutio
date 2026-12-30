//! Which network this computer is on, for automatic mode: what plays at home may not play over a
//! phone's hotspot, so each network has its own record (`tutio_core::autopick::learn`).

use tauri::AppHandle;
use tutio_shell::BoxFuture;

/// The id Windows gives the network behind the internet connection: the same one every time the
/// computer is back on it, and a VPN's own while one is on. `None`: no network, or Windows doesn't
/// say.
pub fn current(_: &AppHandle) -> BoxFuture<'static, Option<String>> {
    Box::pin(async {
        let asked = tokio::task::spawn_blocking(id).await;
        asked.ok().flatten()
    })
}

#[cfg(windows)]
fn id() -> Option<String> {
    use windows::Networking::Connectivity::NetworkInformation;
    let id = || {
        NetworkInformation::GetInternetConnectionProfile()?
            .NetworkAdapter()?
            .NetworkItem()?
            .NetworkId()
    };
    id().ok().map(|id| format!("{id:?}"))
}

#[cfg(not(windows))]
fn id() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_network_keeps_its_id() {
        // Whichever this computer is on, or none.
        assert_eq!(super::id(), super::id());
    }
}
