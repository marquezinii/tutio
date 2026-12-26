//! Reading the installed add-ons' manifests again (R-ADD-10). Tutio works from the copy it kept
//! when the add-on was installed: without this, a year, a catalog or a kind of title the add-on
//! gained since would never arrive.

use std::sync::Mutex;
use std::time::Duration;

use futures::StreamExt;

use crate::error::Result;
use crate::{AddonClient, Store};

/// How long after opening the apps ask: never in the way of the first screen's own requests.
pub const AFTER_START: Duration = Duration::from_secs(10);

/// Add-ons asked at once.
const PARALLEL: usize = 3;

/// Asks the add-ons in use for their manifests, about once a day each, and keeps what changed.
/// True when something did: the app then reloads its list and tells the screens. An add-on that
/// doesn't answer keeps the copy it has and is asked again next time.
pub async fn refresh(client: &AddonClient, store: &Mutex<Store>) -> Result<bool> {
    let due = store.lock().unwrap().manifests_due()?;
    let answers: Vec<_> = futures::stream::iter(due)
        .map(|url| async move { (client.install(&url).await, url) })
        .buffer_unordered(PARALLEL)
        .collect()
        .await;
    let st = store.lock().unwrap();
    let mut changed = false;
    for (answer, url) in answers {
        match answer {
            Ok(addon) => changed |= st.refresh_manifest(&url, &addon.manifest)?,
            Err(e) => tracing::info!(error = %e, "an add-on's manifest couldn't be read again"),
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::Addon;

    fn manifest(id: &str, years: &[&str]) -> Value {
        json!({
            "id": id, "name": "Example", "version": "1.0.0", "types": ["movie"],
            "resources": ["catalog"],
            "catalogs": [{"type": "movie", "id": "year",
                "extra": [{"name": "genre", "isRequired": true, "options": years}]}]
        })
    }

    /// `server` answers `body` at `at` from now on.
    async fn answers(server: &MockServer, at: &str, body: Value) {
        Mock::given(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
    }

    fn install(store: &Mutex<Store>, url: &str, manifest: Value) {
        let st = store.lock().unwrap();
        st.upsert_addon(&Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(manifest).unwrap(),
            enabled: true,
        })
        .unwrap();
    }

    fn years(store: &Mutex<Store>, url: &str) -> Vec<String> {
        let addons = store.lock().unwrap().addons().unwrap();
        let addon = addons.iter().find(|a| a.transport_url == url).unwrap();
        addon.manifest.catalogs[0].extra[0].options.clone().unwrap()
    }

    fn store() -> Mutex<Store> {
        Mutex::new(Store::open_in_memory().unwrap())
    }

    /// The new year arrives without installing the add-on again, once a day at most, and is no
    /// change of the person's to send to the account.
    #[tokio::test]
    async fn an_installed_addon_gains_what_its_manifest_gained() {
        let server = MockServer::start().await;
        answers(&server, "/manifest.json", manifest("a", &["2027", "2026"])).await;
        let url = format!("{}/manifest.json", server.uri());
        let store = store();
        install(&store, &url, manifest("a", &["2026"]));
        let before = store.lock().unwrap().outbox().unwrap();
        store.lock().unwrap().mark_pushed(&before).unwrap();

        let client = AddonClient::default();
        assert!(refresh(&client, &store).await.unwrap());
        assert_eq!(years(&store, &url), ["2027", "2026"]);
        assert!(store.lock().unwrap().outbox().unwrap().is_empty());
        // Asked a moment ago: not again today.
        assert!(!refresh(&client, &store).await.unwrap());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }

    /// The same manifest changes nothing: the screens aren't told to load again.
    #[tokio::test]
    async fn the_same_manifest_is_no_change() {
        let server = MockServer::start().await;
        answers(&server, "/manifest.json", manifest("a", &["2026"])).await;
        let store = store();
        let url = format!("{}/manifest.json", server.uri());
        install(&store, &url, manifest("a", &["2026"]));
        assert!(!refresh(&AddonClient::default(), &store).await.unwrap());
    }

    /// A server that is down, answers for another add-on, lost the person's options or has
    /// nothing to offer for now: the copy kept at install stays.
    #[tokio::test]
    async fn an_answer_that_is_not_the_addon_changes_nothing() {
        let server = MockServer::start().await;
        let mut unconfigured = manifest("a", &["2027"]);
        unconfigured["behaviorHints"] = json!({"configurationRequired": true});
        let mut empty = manifest("a", &["2027"]);
        empty["resources"] = json!([]);
        answers(&server, "/other/manifest.json", manifest("b", &["2027"])).await;
        answers(&server, "/lost/manifest.json", unconfigured).await;
        answers(&server, "/empty/manifest.json", empty).await;
        let store = store();
        let urls = ["down", "other", "lost", "empty"]
            .map(|at| format!("{}/{at}/manifest.json", server.uri()));
        for url in &urls {
            install(&store, url, manifest("a", &["2026"]));
        }
        assert!(!refresh(&AddonClient::default(), &store).await.unwrap());
        for url in &urls {
            assert_eq!(years(&store, url), ["2026"], "{url}");
        }
    }

    /// Removed (or signed out) while its server was answering: it stays out, and so does its
    /// address, which may hold a personal key. A switched-off one isn't asked at all.
    #[tokio::test]
    async fn an_addon_gone_meanwhile_does_not_come_back() {
        let server = MockServer::start().await;
        Mock::given(path("/key=1/manifest.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(manifest("a", &["2027"]))
                    .set_delay(Duration::from_millis(300)),
            )
            .mount(&server)
            .await;
        let store = store();
        let url = format!("{}/key=1/manifest.json", server.uri());
        let off = format!("{}/off/manifest.json", server.uri());
        install(&store, &url, manifest("a", &["2026"]));
        install(&store, &off, manifest("off", &["2026"]));
        store
            .lock()
            .unwrap()
            .set_addon_enabled(&off, false)
            .unwrap();
        let client = AddonClient::default();
        let removed = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            store.lock().unwrap().remove_addon(&url).unwrap();
        };
        let (changed, ()) = tokio::join!(refresh(&client, &store), removed);
        assert!(!changed.unwrap());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
        let st = store.lock().unwrap();
        assert_eq!(st.addons().unwrap().len(), 1);
        assert!(st.addon_was_removed(&url).unwrap());
        assert_eq!(st.cache_clear().unwrap(), 0, "its address isn't kept");
    }
}
