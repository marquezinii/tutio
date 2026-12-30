//! The account in a browser: signing up, in and out, the sync server, and the sync cycle
//! (`tutio_core::sync::run_cycle`). The same rules as the apps', with one difference: signing out
//! empties this browser's database for good (R-SYNC-14), since there is no folder to keep a
//! safety copy in and the account keeps everything.

use std::rc::Rc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tutio_core::sync::{Cloud, Joining, Session, SigningOut, SyncReport, SyncStatus};
use tutio_core::{Store, clock, keys, rt};

use crate::{Web, arg, err};

/// What Settings shows about the account.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncInfo {
    /// A server is configured (official build or self-hosted).
    available: bool,
    email: Option<String>,
    last_sync: Option<i64>,
    error: Option<String>,
    /// Self-hosted server address, when one is set.
    custom_url: Option<String>,
    /// The server stopped accepting this browser's sign-in: sign in again.
    needs_sign_in: bool,
    /// A change (including a deletion) that hasn't reached the account.
    pending: bool,
}

/// How long signing out waits to send what this browser hasn't sent.
const SIGN_OUT_SEND: Duration = Duration::from_secs(15);

impl Web {
    pub(crate) fn sync_status(&self) -> SyncInfo {
        let status = self.status.lock().unwrap().clone();
        let cloud_url = self.cloud.lock().unwrap().as_ref().map(|c| c.url.clone());
        let email = self
            .session
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.email.clone());
        let custom_set = self
            .store
            .lock()
            .unwrap()
            .setting(keys::SYNC_URL)
            .ok()
            .flatten()
            .is_some_and(|u| !u.trim().is_empty());
        let pending = self.store.lock().unwrap().has_unsent().unwrap_or(true);
        SyncInfo {
            available: cloud_url.is_some(),
            email,
            last_sync: status.last_sync,
            error: status.error,
            custom_url: cloud_url.filter(|_| custom_set),
            needs_sign_in: status.needs_sign_in,
            pending,
        }
    }

    fn configured_cloud(&self) -> Result<Cloud, String> {
        self.cloud
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "sync_unavailable".into())
    }

    fn save_session(&self, session: Option<&Session>) {
        tutio_core::sync::save_session(&self.store.lock().unwrap(), session);
        *self.session.lock().unwrap() = session.cloned();
    }

    /// One full sync cycle. Cycles are serialised; the outcome is recorded for Settings.
    pub(crate) async fn run_sync(&self) -> Result<SyncReport, String> {
        let _guard = self.sync_lock.lock().await;
        self.sync_locked().await
    }

    /// [`Self::run_sync`] with the sync lock already held.
    async fn sync_locked(&self) -> Result<SyncReport, String> {
        let cloud = self.configured_cloud()?;
        let refused = self.status.lock().unwrap().needs_sign_in;
        let mut session = self
            .session
            .lock()
            .unwrap()
            .clone()
            .ok_or("sync_signed_out")?;
        let result =
            tutio_core::sync::run_cycle(&self.client, &cloud, &mut session, &self.store).await;
        // A refresh that went through is kept even when the rest of the cycle failed.
        *self.session.lock().unwrap() = Some(session);
        let outcome = match result {
            Ok(cycle) => {
                let _ = self.reload_addons();
                let switched = {
                    let store = self.store.lock().unwrap();
                    let mut active = self.profile.lock().unwrap();
                    match store.replace_missing_profile(*active) {
                        Ok(Some(first)) => {
                            *active = first;
                            true
                        }
                        _ => false,
                    }
                };
                self.status.lock().unwrap().succeeded(clock::now());
                if cycle.changed() || switched {
                    self.host.emit("sync-changed");
                }
                match cycle.push_error {
                    Some(e) => {
                        tracing::warn!(error = %e, "sync push failed");
                        self.status.lock().unwrap().failed(&e);
                        Err(err(e))
                    }
                    None => Ok(cycle.report),
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "sync failed");
                self.status.lock().unwrap().failed(&e);
                Err(err(e))
            }
        };
        // Signed out from elsewhere, or back: the screens say so (E-4).
        if self.status.lock().unwrap().needs_sign_in != refused {
            self.host.emit("sync-changed");
        }
        outcome
    }

    /// The page's background sync (shortly after opening, then every two minutes while the
    /// page is on screen, R-SYNC-1): nothing when signed out, and never an error. The default
    /// add-ons that couldn't be installed yet are tried again at the same moments.
    pub(crate) async fn sync_background(self: &Rc<Self>) -> bool {
        self.offer_default_addons();
        if self.session.lock().unwrap().is_none() {
            return false;
        }
        self.run_sync().await.is_ok()
    }

    /// Keeps a new session and makes the data here the account's (or stops, when another
    /// account is still signed in here).
    async fn start_session(
        &self,
        server: &Cloud,
        session: Session,
        locale: Option<&str>,
    ) -> Result<SyncInfo, String> {
        if let Some(locale) = locale {
            server
                .set_locale(self.client.http(), &session, locale)
                .await;
        }
        {
            // Not while a sign-out or a server switch is running.
            let _guard = self.sync_lock.lock().await;
            let current = self.cloud.lock().unwrap().as_ref().map(|c| c.url.clone());
            if current.as_deref() != Some(server.url.as_str()) {
                return Err("sync_unavailable".into());
            }
            let previous = self
                .session
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.user_id.clone());
            match tutio_core::sync::joining(previous.as_deref(), &session.user_id) {
                Joining::Again => {}
                Joining::Other => return Err("sync_other_account".into()),
                // Upload everything here; the pull merges in what the account holds.
                Joining::New => self.store.lock().unwrap().mark_all_dirty().map_err(err)?,
            }
            self.save_session(Some(&session));
        }
        let _ = self.run_sync().await;
        Ok(self.sync_status())
    }

    /// `None`: a code was emailed, finish with `sync_confirm_sign_up`.
    pub(crate) async fn sync_sign_up(&self, a: &Value) -> Result<Option<SyncInfo>, String> {
        // A kids profile manages no account (R-PROF-10).
        self.check_manage_device()?;
        let (email, password): (String, String) = (arg(a, "email")?, arg(a, "password")?);
        let locale: Option<String> = arg(a, "locale")?;
        if password.chars().count() < 8 {
            return Err("sync_weak_password".into());
        }
        let cloud = self.configured_cloud()?;
        let started = cloud
            .sign_up(
                self.client.http(),
                email.trim(),
                &password,
                locale.as_deref().unwrap_or("en"),
            )
            .await
            .map_err(err)?;
        match started {
            tutio_core::sync::SignUp::CodeSent => Ok(None),
            tutio_core::sync::SignUp::SignedIn(session) => {
                self.start_session(&cloud, session, None).await.map(Some)
            }
        }
    }

    pub(crate) async fn sync_confirm_sign_up(&self, a: &Value) -> Result<SyncInfo, String> {
        self.check_manage_device()?;
        let (email, code, password): (String, String, String) =
            (arg(a, "email")?, arg(a, "code")?, arg(a, "password")?);
        let locale: Option<String> = arg(a, "locale")?;
        let cloud = self.configured_cloud()?;
        let session = cloud
            .confirm_sign_up(self.client.http(), email.trim(), &code, &password)
            .await
            .map_err(err)?;
        self.start_session(&cloud, session, locale.as_deref()).await
    }

    pub(crate) async fn sync_sign_in(&self, a: &Value) -> Result<SyncInfo, String> {
        self.check_manage_device()?;
        let (email, password): (String, String) = (arg(a, "email")?, arg(a, "password")?);
        let locale: Option<String> = arg(a, "locale")?;
        let cloud = self.configured_cloud()?;
        let session = cloud
            .sign_in(self.client.http(), email.trim(), &password)
            .await
            .map_err(err)?;
        self.start_session(&cloud, session, locale.as_deref()).await
    }

    /// "Get a code by email instead" (R-SYNC-12).
    pub(crate) async fn sync_request_code(&self, email: &str) -> Result<(), String> {
        self.check_manage_device()?;
        let cloud = self.configured_cloud()?;
        cloud
            .request_sign_in_code(self.client.http(), email.trim())
            .await
            .map_err(err)
    }

    pub(crate) async fn sync_sign_in_code(&self, a: &Value) -> Result<SyncInfo, String> {
        self.check_manage_device()?;
        let (email, code): (String, String) = (arg(a, "email")?, arg(a, "code")?);
        let locale: Option<String> = arg(a, "locale")?;
        let cloud = self.configured_cloud()?;
        let session = cloud
            .sign_in_with_code(self.client.http(), email.trim(), &code)
            .await
            .map_err(err)?;
        self.start_session(&cloud, session, locale.as_deref()).await
    }

    /// "Forgot password": a one-time code by email.
    pub(crate) async fn sync_request_reset(&self, email: &str) -> Result<(), String> {
        self.check_manage_device()?;
        let cloud = self.configured_cloud()?;
        cloud
            .request_password_reset(self.client.http(), email.trim())
            .await
            .map_err(err)
    }

    pub(crate) async fn sync_reset_password(&self, a: &Value) -> Result<SyncInfo, String> {
        self.check_manage_device()?;
        let (email, code, password): (String, String, String) =
            (arg(a, "email")?, arg(a, "code")?, arg(a, "password")?);
        let locale: Option<String> = arg(a, "locale")?;
        if password.chars().count() < 8 {
            return Err("sync_weak_password".into());
        }
        let cloud = self.configured_cloud()?;
        let session = cloud
            .reset_password(self.client.http(), email.trim(), &code, &password)
            .await
            .map_err(err)?;
        self.start_session(&cloud, session, locale.as_deref()).await
    }

    /// Signing out of the browser (R-SYNC-14): what wasn't sent goes first (`sync_unsent` when
    /// something stays behind, unless `force`), then the session ends on the server and this browser's
    /// database is emptied for good: profiles, library, history and add-on addresses (some carry
    /// personal keys) leave with the account, which keeps them. The app's language stays. When
    /// the account was deleted (or the person says so, `keep`) everything stays instead, without
    /// an account (`Store::signing_out`): then the answer is true.
    pub(crate) async fn sync_sign_out(
        self: &Rc<Self>,
        default_name: Option<String>,
        force: Option<bool>,
        keep: Option<bool>,
    ) -> Result<bool, String> {
        self.check_manage_device()?;
        let Some(session) = self.session.lock().unwrap().clone() else {
            return Ok(false);
        };
        let keep = keep == Some(true);
        let cloud = self.cloud.lock().unwrap().clone();
        let gone = match &cloud {
            Some(c) => c.account_gone(self.client.http(), &session).await,
            None => false,
        };
        let mut refused = false;
        if !gone {
            let sent = rt::timeout(SIGN_OUT_SEND, self.run_sync()).await;
            let failed = !matches!(sent, Ok(Ok(_)));
            // A sync that went through can leave rows here only, and a browser has no folder for
            // the safety copy the apps make: the person is asked, and can export a backup first.
            let asks = self
                .store
                .lock()
                .unwrap()
                .signing_out_asks(failed, keep, force == Some(true))
                .map_err(err)?;
            if asks {
                return Err("sync_unsent".into());
            }
            refused = failed && self.status.lock().unwrap().needs_sign_in;
        }
        let _guard = self.sync_lock.lock().await;
        // Re-check after acquiring the lock so concurrent sign-outs cannot reset the fresh
        // store a second time.
        let Some(session) = self.session.lock().unwrap().clone() else {
            return Ok(false);
        };
        let what = self
            .store
            .lock()
            .unwrap()
            .signing_out(self.profile(), gone, refused, keep)
            .map_err(err)?;
        if what == SigningOut::Keep {
            let store = self.store.lock().unwrap();
            store
                .forget_deleted_account(&session.user_id)
                .map_err(err)?;
            tutio_core::sync::save_session(&store, None);
            drop(store);
            *self.session.lock().unwrap() = None;
            *self.status.lock().unwrap() = SyncStatus::default();
            self.host.emit("sync-changed");
            return Ok(true);
        }
        let session = self.session.lock().unwrap().clone();
        if let (Some(c), Some(s)) = (cloud, session) {
            c.sign_out(self.client.http(), &s).await;
        }
        // The language on the screen stays, as `Store::forget_account` keeps it in the apps.
        let active = self.profile();
        let language = self.store.lock().unwrap().language(active).ok().flatten();
        if let Err(e) = self.empty_store() {
            self.host.emit("addons-changed");
            self.host.emit("sync-changed");
            return Err(e);
        }
        let store = self.store.lock().unwrap();
        if let Some(language) = language {
            let _ = store.set_setting(keys::LANGUAGE, &language);
        }
        let name = default_name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty());
        let first = store.starting_profile().map_err(err)?;
        if let (Some(name), Some(p)) = (
            name,
            store
                .profiles()
                .map_err(err)?
                .into_iter()
                .find(|p| p.id == first),
        ) {
            let _ = store.update_profile(first, &name, &p.color, p.avatar.as_deref());
        }
        *self.profile.lock().unwrap() = first;
        *self.cloud.lock().unwrap() = Self::cloud_for(&store, &self.config);
        drop(store);
        self.reload_addons()?;
        self.offer_default_addons();
        self.host.emit("addons-changed");
        self.host.emit("sync-changed");
        Ok(false)
    }

    /// Closes the database, empties it for good and opens a fresh one in its place, with nobody
    /// signed in. When the browser won't empty it, this page is left with nothing of the
    /// account's, and opening Tutio again finds the account as it was, to sign out of again.
    fn empty_store(&self) -> Result<(), String> {
        let placeholder = Store::open_in_memory().map_err(err)?;
        let first = placeholder.starting_profile().map_err(err)?;
        let old = std::mem::replace(&mut *self.store.lock().unwrap(), placeholder);
        drop(old);
        // Before anything here can fail: what is still in flight must not take the placeholder
        // for the previous account's database.
        self.era.set(self.era.get() + 1);
        self.sources.clear();
        *self.session.lock().unwrap() = None;
        *self.status.lock().unwrap() = SyncStatus::default();
        *self.profile.lock().unwrap() = first;
        self.reload_addons()?;
        let fresh = self.host.fresh_store()?;
        *self.store.lock().unwrap() = fresh;
        Ok(())
    }

    /// Points sync at a self-hosted server (both fields), or back at the official one (both
    /// empty). Only while signed out: the data here belongs to the account signed in.
    pub(crate) async fn sync_configure(&self, url: &str, key: &str) -> Result<SyncInfo, String> {
        self.check_manage_device()?;
        let (url, key) = tutio_core::sync::custom_server(url, key)?.unwrap_or_default();
        {
            let _guard = self.sync_lock.lock().await;
            if self.session.lock().unwrap().is_some() {
                return Err("sync_sign_out_first".into());
            }
            let store = self.store.lock().unwrap();
            store.set_setting(keys::SYNC_URL, &url).map_err(err)?;
            store.set_setting(keys::SYNC_KEY, &key).map_err(err)?;
            *self.cloud.lock().unwrap() = Self::cloud_for(&store, &self.config);
            tutio_core::sync::save_session(&store, None);
        }
        *self.session.lock().unwrap() = None;
        Ok(self.sync_status())
    }
}
