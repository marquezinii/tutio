//! A device's side of sync, the same in every app (`tutio-shell`, `tutio-web`): which server it
//! talks to, the session it keeps, what a sign-in means for the data already here, and one full
//! cycle (refreshing the session, pulling and pushing, installing the add-ons another device
//! installed). Each app keeps its own copy of the session in memory, its own "last sync" line
//! and its own events; the rules are these.

use std::sync::Mutex;

use super::{Cloud, Session, SyncReport, sync_once};
use crate::addon::AddonClient;
use crate::error::{Error, Result};
use crate::keys;
use crate::store::Store;

/// A self-hosted sync server from Settings: `Ok(None)` when both fields are empty (the
/// official server), `Ok(Some((url, key)))` when both are filled and the address is safe to
/// send a password to. The URL comes back normalized, without a trailing slash.
pub fn custom_server(
    url: &str,
    key: &str,
) -> std::result::Result<Option<(String, String)>, &'static str> {
    let (url, key) = (url.trim(), key.trim());
    match (url.is_empty(), key.is_empty()) {
        (true, true) => return Ok(None),
        (false, false) => {}
        _ => return Err("sync_server_incomplete"),
    }
    let parsed = url::Url::parse(url).map_err(|_| "sync_server_insecure")?;
    let host = parsed.host().ok_or("sync_server_insecure")?;
    let secure = match parsed.scheme() {
        "https" => true,
        // Plain http only where nobody else is on the way: this computer or the home network.
        "http" => is_local_host(&host),
        _ => false,
    };
    if !secure {
        return Err("sync_server_insecure");
    }
    let normalized = parsed.as_str().trim_end_matches('/').to_owned();
    Ok(Some((normalized, key.to_owned())))
}

/// Loopback, private LAN (RFC 1918), link-local, or IPv6 unique-local (fc00::/7).
pub(crate) fn is_local_host(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(d) => *d == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        url::Host::Ipv6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// The server this device syncs with: a self-hosted one saved in Settings wins over `built`,
/// the official server the app was built with (`None` or empty: this build has none). A
/// self-hosted address that is saved but incomplete or unsafe leaves sync unavailable: it never
/// falls back to the official server, which would take a password typed for another one.
pub fn cloud_config(store: &Store, built: Option<(&str, &str)>) -> Option<Cloud> {
    let saved = |key| store.setting(key).ok().flatten().unwrap_or_default();
    let (url, key) = (saved(keys::SYNC_URL), saved(keys::SYNC_KEY));
    let (url, key) = if url.trim().is_empty() {
        let (url, key) = built?;
        if url.trim().is_empty() || key.trim().is_empty() {
            return None;
        }
        (url.to_owned(), key.to_owned())
    } else {
        custom_server(&url, &key).ok()??
    };
    Some(Cloud {
        url: url.trim().to_owned(),
        anon_key: key.trim().to_owned(),
    })
}

/// The session this device saved, if it is signed in.
pub fn saved_session(store: &Store) -> Option<Session> {
    let saved = store.setting(keys::SYNC_SESSION).ok().flatten()?;
    serde_json::from_str(&saved).ok()
}

/// Keeps `session` for the next start (`None`: signed out). A failed write only costs the
/// sign-in at the next start.
pub fn save_session(store: &Store, session: Option<&Session>) {
    let value = session
        .and_then(|s| serde_json::to_string(s).ok())
        .unwrap_or_default();
    if let Err(e) = store.set_setting(keys::SYNC_SESSION, &value) {
        tracing::warn!(error = %e, "the sync session couldn't be saved: signed out at the next start");
    }
}

/// What a sign-in means for the data on this device.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Joining {
    /// No account here yet: the device's data joins the account.
    New,
    /// The same account again (the server had dropped this device's session): the data here
    /// is already the account's, and what wasn't sent is still marked to go. Nothing is wiped.
    Again,
    /// Another account while this one is still here: it would get this one's profiles and
    /// history. Signing out first clears them from the device (keeping a copy).
    Other,
}

/// See [`Joining`]: `previous_user` is the account signed in here, if any.
pub fn joining(previous_user: Option<&str>, user: &str) -> Joining {
    match previous_user {
        None => Joining::New,
        Some(p) if p == user => Joining::Again,
        Some(_) => Joining::Other,
    }
}

/// What signing out does with the data on this device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SigningOut {
    /// It leaves with the account, which keeps it (`Store::forget_account`).
    Erase,
    /// The account is gone and this may be the last copy: it stays, without an account
    /// (`Store::forget_deleted_account`).
    Keep,
}

impl Store {
    /// Whether signing out asks first (`sync_unsent`), because something here would leave without
    /// the account having it: the sync tried just now `failed`, or it went through and left rows
    /// here only ([`Self::has_unsent`]). Not when everything stays (`keep`), nor once the person
    /// said to go on (`force`).
    pub fn signing_out_asks(&self, failed: bool, keep: bool, force: bool) -> Result<bool> {
        Ok(!keep && !force && (failed || self.has_unsent()?))
    }

    /// R-SYNC-5, R-SYNC-6. `gone`: the server says the account was deleted
    /// (`Cloud::account_gone`); `refused`: it no longer takes this device's session, which a
    /// deleted account and a changed password look alike in; `keep`: the person asked to keep
    /// what is here. That is the main profile's to ask: without the account no profile has a
    /// PIN any more.
    pub fn signing_out(
        &self,
        active: i64,
        gone: bool,
        refused: bool,
        keep: bool,
    ) -> Result<SigningOut> {
        if gone {
            return Ok(SigningOut::Keep);
        }
        if !keep {
            return Ok(SigningOut::Erase);
        }
        if !refused {
            return Err(Error::Invalid("sync_failed".into()));
        }
        if !self.may_manage_account(active)? {
            return Err(Error::Invalid("main_only".into()));
        }
        Ok(SigningOut::Keep)
    }
}

/// The last sync outcome, as Settings shows it.
#[derive(Debug, Clone, Default, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub last_sync: Option<i64>,
    pub error: Option<String>,
    /// The last error was the server refusing this device's sign-in: signing in again (same
    /// account) is the fix, and keeps what hasn't been sent yet.
    pub needs_sign_in: bool,
}

impl SyncStatus {
    pub fn failed(&mut self, e: &Error) {
        self.error = Some(e.to_string());
        self.needs_sign_in = e.is_auth_failure();
    }

    pub fn succeeded(&mut self, at: i64) {
        self.last_sync = Some(at);
        self.error = None;
        self.needs_sign_in = false;
    }
}

/// What one full cycle did.
#[derive(Debug, Default)]
pub struct Cycle {
    pub report: SyncReport,
    /// Add-ons installed here because another device installed them.
    pub installed: usize,
    /// A push that failed after the pull was applied: what was pulled and installed still
    /// counts, the unsent changes go out next time.
    pub push_error: Option<Error>,
}

impl Cycle {
    /// The screens should load again: something arrived from the account.
    pub fn changed(&self) -> bool {
        self.report.pulled > 0 || self.installed > 0
    }
}

/// One full sync cycle: refreshes `session` when it is about to expire (the new one replaces
/// it and is saved), pulls and pushes, then installs the add-ons installed on another device.
/// An add-on that can't be fetched now stays pending and is tried on the next cycle. The app
/// serialises cycles (two at once could both spend the same refresh token).
pub async fn run_cycle(
    client: &AddonClient,
    cloud: &Cloud,
    session: &mut Session,
    store: &Mutex<Store>,
) -> Result<Cycle> {
    let http = client.http();
    let mut refreshed = false;
    if session.needs_refresh() {
        let fresh = cloud.refresh(http, session).await?;
        save_session(&store.lock().unwrap(), Some(&fresh));
        *session = fresh;
        refreshed = true;
    }
    let outcome = match sync_once(http, cloud, session, store).await {
        Err(Error::Status(_, 401)) if !refreshed => {
            // Clock skew or a slow cycle can expire the token before `needs_refresh()` notices:
            // refresh once and retry before flagging the session as needing sign-in.
            let fresh = cloud.refresh(http, session).await?;
            save_session(&store.lock().unwrap(), Some(&fresh));
            *session = fresh;
            sync_once(http, cloud, session, store).await?
        }
        other => other?,
    };
    let mut installed = 0;
    let urls = outcome.install.iter().map(|row| &row.transport_url);
    let fetched = futures::future::join_all(urls.map(|url| client.install(url))).await;
    for (row, addon) in outcome.install.iter().zip(fetched) {
        let Ok(addon) = addon else {
            continue;
        };
        let st = store.lock().unwrap();
        // Only an add-on actually saved, with the state the other device gave it, leaves the
        // waiting list: otherwise it would never be tried again.
        let saved = st.atomically(|| {
            st.upsert_addon(&addon)?;
            st.adopt_synced_addon(row)
        });
        if let Err(e) = saved {
            tracing::warn!(error = %e, "a synced add-on couldn't be saved: it waits for the next sync");
            continue;
        }
        if let Err(e) = st.drop_pending_addon(&session.user_id, &row.transport_url) {
            tracing::warn!(error = %e, "could not drop pending synced add-on");
        }
        installed += 1;
    }
    Ok(Cycle {
        report: outcome.report,
        installed,
        push_error: outcome.push_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_push_still_says_so_after_the_pull_succeeded() {
        let mut status = SyncStatus::default();
        status.succeeded(123);
        status.failed(&Error::Invalid("sync_failed".into()));
        assert_eq!(status.last_sync, Some(123));
        assert_eq!(status.error.as_deref(), Some("sync_failed"));
    }

    #[test]
    fn signing_in_again_keeps_the_device_data() {
        assert_eq!(joining(None, "u1"), Joining::New);
        assert_eq!(joining(Some("u1"), "u1"), Joining::Again);
        assert_eq!(joining(Some("u1"), "u2"), Joining::Other);
    }

    /// R-SYNC-5, R-SYNC-6: with the account gone, this device has the last copy. When the server
    /// only refuses the session, the person says which it is, and only the main profile may:
    /// keeping the data drops the PINs, which come from the account.
    #[test]
    fn what_signing_out_does_with_the_data() {
        let st = Store::open_in_memory().unwrap();
        let main = st.main_profile_id().unwrap().unwrap();
        let teen = st.create_profile("Teen", "#fff", None).unwrap().id;
        let out = |active, gone, refused, keep| {
            st.signing_out(active, gone, refused, keep)
                .map_err(|e| e.to_string())
        };
        assert_eq!(out(teen, true, false, false), Ok(SigningOut::Keep), "gone");
        assert_eq!(out(main, false, false, false), Ok(SigningOut::Erase));
        assert_eq!(out(main, false, true, false), Ok(SigningOut::Erase));
        assert_eq!(out(main, false, true, true), Ok(SigningOut::Keep));
        assert_eq!(out(teen, false, true, true), Err("main_only".into()));
        // The account answers: its data is there, and nothing is erased by a request to keep it.
        assert_eq!(out(main, false, false, true), Err("sync_failed".into()));
    }

    /// A sync that goes well can leave rows on this device only: they are asked about like the
    /// ones a failed sync didn't send.
    #[test]
    fn signing_out_asks_about_whatever_the_account_does_not_have() {
        let st = Store::open_in_memory().unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        let asks = |failed, keep, force| st.signing_out_asks(failed, keep, force).unwrap();
        assert!(!asks(false, false, false), "the account has everything");
        assert!(asks(true, false, false), "the sync failed");
        // A title whose id is longer than the server takes.
        st.add_to_library(
            crate::store::SEEDED_PROFILE,
            &"x".repeat(201),
            "movie",
            "Long",
            None,
        )
        .unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        assert!(asks(false, false, false), "sent, but not all of it");
        assert!(!asks(true, true, false), "everything stays");
        assert!(!asks(true, false, true), "already asked");
    }

    fn url_of(url: &str) -> std::result::Result<Option<String>, &'static str> {
        custom_server(url, "key").map(|s| s.map(|(u, _)| u))
    }

    #[test]
    fn a_custom_server_needs_both_fields() {
        assert_eq!(custom_server("", ""), Ok(None));
        assert_eq!(custom_server("  ", " "), Ok(None));
        assert_eq!(
            custom_server("https://x.example", ""),
            Err("sync_server_incomplete")
        );
        assert_eq!(custom_server("", "key"), Err("sync_server_incomplete"));
        assert_eq!(
            custom_server(" https://x.example/ ", " key "),
            Ok(Some(("https://x.example".into(), "key".into())))
        );
    }

    #[test]
    fn https_anywhere_plain_http_only_at_home() {
        for ok in [
            "https://sync.example.com",
            "https://203.0.113.5:8443/base",
            "http://127.0.0.1:54321",
            "http://127.8.9.10",
            "http://10.0.0.2",
            "http://172.16.0.1",
            "http://172.31.255.254",
            "http://192.168.1.20:8000",
            "http://169.254.10.1",
            "http://localhost:54321",
            "http://LOCALHOST",
            "http://[::1]:54321",
            "http://[fd00::1]",
            "http://[fc00::1]",
        ] {
            assert!(url_of(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://172.32.0.1",
            "http://8.8.8.8",
            "http://sync.example.com",
            "http://localhost.example.com",
            "http://[2001:db8::1]",
            "ftp://192.168.1.2",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "sync.example.com",
            "https://",
        ] {
            assert_eq!(url_of(bad), Err("sync_server_insecure"), "{bad}");
        }
    }

    #[test]
    fn the_address_is_stored_without_a_trailing_slash() {
        assert_eq!(
            url_of("https://Sync.Example.com/"),
            Ok(Some("https://sync.example.com".into()))
        );
        assert_eq!(
            url_of("https://x.example/base/"),
            Ok(Some("https://x.example/base".into()))
        );
    }

    /// A self-hosted server saved in Settings is the one used, trimmed and normalized; one that
    /// is incomplete or unsafe leaves sync unavailable instead of falling back to the official
    /// server (which would take a password typed for another one).
    #[test]
    fn a_saved_custom_server_is_used_or_nothing_is() {
        use crate::keys::{SYNC_KEY, SYNC_URL};
        let official = Some(("https://official.example", "anon"));
        let store = Store::open_in_memory().unwrap();
        assert_eq!(
            cloud_config(&store, official),
            Some(Cloud {
                url: "https://official.example".into(),
                anon_key: "anon".into(),
            })
        );
        assert_eq!(cloud_config(&store, None), None, "a build without one");
        assert_eq!(cloud_config(&store, Some(("", ""))), None);
        store.set_setting(SYNC_URL, " https://x.example/ ").unwrap();
        store.set_setting(SYNC_KEY, " key ").unwrap();
        assert_eq!(
            cloud_config(&store, official),
            Some(Cloud {
                url: "https://x.example".into(),
                anon_key: "key".into(),
            })
        );
        store.set_setting(SYNC_KEY, "").unwrap();
        assert_eq!(cloud_config(&store, official), None, "no key");
        store.set_setting(SYNC_KEY, "key").unwrap();
        store
            .set_setting(SYNC_URL, "http://sync.example.com")
            .unwrap();
        assert_eq!(
            cloud_config(&store, official),
            None,
            "plain http, not local"
        );
    }

    #[test]
    fn the_session_is_kept_for_the_next_start() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(saved_session(&store), None);
        let session = Session {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at: 10,
            user_id: "u".into(),
            email: "e@example.com".into(),
        };
        save_session(&store, Some(&session));
        assert_eq!(saved_session(&store), Some(session));
        save_session(&store, None);
        assert_eq!(saved_session(&store), None);
    }

    /// The first sync on a device installs every add-on of the account, and the screens wait for
    /// it: slow servers are waited for together, not one after another.
    #[tokio::test]
    async fn slow_addons_are_fetched_together_and_keep_their_order() {
        use std::time::{Duration, Instant};
        use wiremock::matchers::{method, path, path_regex};
        use wiremock::{Mock, MockServer, Request, ResponseTemplate};
        const SLOW: Duration = Duration::from_secs(1);
        let server = MockServer::start().await;
        let url = |n: usize| format!("{}/addon{n}/manifest.json", server.uri());
        let rows: Vec<_> = (0..4)
            .map(|n| {
                serde_json::json!({
                    "transport_url": url(n),
                    "position": 10 - n,
                    "enabled": true,
                    "updated_at": 1,
                    "deleted": false,
                    "synced_at": format!("2026-12-01T00:00:0{n}Z")
                })
            })
            .collect();
        Mock::given(method("GET"))
            .and(path("/rest/v1/addons"))
            .respond_with(ResponseTemplate::new(200).set_body_json(rows))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("^/rest/v1/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex("^/rest/v1/"))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        let asked: std::sync::Arc<Mutex<Vec<Instant>>> = Default::default();
        let log = asked.clone();
        Mock::given(path_regex("^/addon"))
            .respond_with(move |req: &Request| {
                log.lock().unwrap().push(Instant::now());
                let manifest = serde_json::json!({
                    "id": req.url.path(), "name": "Example", "version": "1.0.0",
                    "resources": ["catalog"], "types": ["movie"], "catalogs": []
                });
                // One that answers nothing useful doesn't hold back the others.
                let status = if req.url.path().contains("addon2") {
                    500
                } else {
                    200
                };
                ResponseTemplate::new(status)
                    .set_body_json(manifest)
                    .set_delay(SLOW)
            })
            .mount(&server)
            .await;
        let cloud = Cloud {
            url: server.uri(),
            anon_key: "anon".into(),
        };
        let mut session = Session {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at: i64::MAX / 2,
            user_id: "u".into(),
            email: "e@example.com".into(),
        };
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let cycle = run_cycle(&AddonClient::default(), &cloud, &mut session, &store)
            .await
            .unwrap();
        assert_eq!(cycle.installed, 3, "{cycle:?}");
        let asked = asked.lock().unwrap();
        let (first, last) = (asked.iter().min().unwrap(), asked.iter().max().unwrap());
        assert!(*last - *first < SLOW, "{:?}", *last - *first);
        let st = store.lock().unwrap();
        let here: Vec<String> = st
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| a.transport_url)
            .collect();
        assert_eq!(here, [url(3), url(1), url(0)]);
        let waiting = st.pending_addons("u").unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].transport_url, url(2));
    }

    /// A cycle with a session about to expire refreshes it first, saves the new one, and
    /// installs the add-ons another device installed.
    #[tokio::test]
    async fn a_cycle_refreshes_the_session_and_installs_new_addons() {
        use wiremock::matchers::{method, path, path_regex};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/auth/v1/token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "fresh",
                "refresh_token": "r2",
                "expires_in": 3600,
                "user": {"id": "u", "email": "e@example.com"}
            })))
            .mount(&server)
            .await;
        let manifest = format!("{}/addon/manifest.json", server.uri());
        Mock::given(method("GET"))
            .and(path("/rest/v1/addons"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                    "transport_url": manifest,
                    "position": 0,
                    "enabled": true,
                    "updated_at": 1,
                    "deleted": false,
                    "synced_at": "2026-12-01T00:00:00Z"
                }])),
            )
            // Only an empty page ends a pull: the row comes once.
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("^/rest/v1/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex("^/rest/v1/"))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/addon/manifest.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "org.example", "name": "Example", "version": "1.0.0",
                "resources": ["catalog"], "types": ["movie"], "catalogs": []
            })))
            .mount(&server)
            .await;
        let cloud = Cloud {
            url: server.uri(),
            anon_key: "anon".into(),
        };
        let mut session = Session {
            access_token: "old".into(),
            refresh_token: "r1".into(),
            expires_at: 0,
            user_id: "u".into(),
            email: "e@example.com".into(),
        };
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let cycle = run_cycle(&AddonClient::default(), &cloud, &mut session, &store)
            .await
            .unwrap();
        assert_eq!(session.access_token, "fresh");
        assert_eq!(
            saved_session(&store.lock().unwrap()).map(|s| s.refresh_token),
            Some("r2".into())
        );
        assert_eq!(cycle.installed, 1, "{cycle:?}");
        assert!(cycle.changed());
        assert!(
            store
                .lock()
                .unwrap()
                .addons()
                .unwrap()
                .iter()
                .any(|a| a.transport_url == manifest)
        );
    }
}
