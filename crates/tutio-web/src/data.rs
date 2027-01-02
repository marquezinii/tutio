//! What this browser keeps: add-ons, profiles, the library and history, settings, imports and
//! backups. The same commands as `tutio-shell`'s, over the same core rules.

use std::rc::Rc;

use serde::Serialize;
use serde_json::Value;
use tutio_core::import::{self, ImportReport};
use tutio_core::store::{CustomList, LibraryItem, Profile, Progress, SeenMark, ViewingStatus};
use tutio_core::tmdb_service::TitleRef;
use tutio_core::viewing::{Played, ViewedTitle};
use tutio_core::{Addon, keys};

use crate::{Web, arg, err};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfilesState {
    profiles: Vec<Profile>,
    active: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AddonsAccess {
    /// This profile may install, remove and reorder add-ons.
    editable: bool,
    /// The main profile turned on the family lock.
    locked: bool,
    is_main: bool,
    main_name: String,
    /// `None` only with no profile at all.
    main_id: Option<i64>,
}

/// What was asked for the account that has since signed out: none of it is kept.
pub(crate) const SIGNED_OUT_MEANWHILE: &str = "signed_out_meanwhile";

/// A backup as the page downloads it: the file's name and its contents.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupFile {
    name: String,
    json: String,
}

/// A title of the profile's history, as the kids filter asks about it.
fn title_ref(kind: &str, id: &str) -> TitleRef {
    TitleRef::new(kind, id, None)
}

impl Web {
    // ---- add-ons --------------------------------------------------------------------------

    /// Installs (or updates) the add-on at `url`, and says whether its address is new here
    /// (`Store::install_addon`).
    pub(crate) async fn install_addon(&self, url: &str) -> Result<(Addon, bool), String> {
        let era = self.era.get();
        let addon = self.client.install_typed(url).await.map_err(err)?;
        // Signed out meanwhile: its address, maybe with a personal key, isn't for whoever uses
        // this browser next (R-SYNC-14).
        if era != self.era.get() {
            return Err(SIGNED_OUT_MEANWHILE.into());
        }
        let new = self
            .store
            .lock()
            .unwrap()
            .install_addon(&addon)
            .map_err(err)?;
        self.reload_addons()?;
        Ok((addon, new))
    }

    pub(crate) async fn addon_install(&self, url: &str) -> Result<Addon, String> {
        self.check_family_lock()?;
        let (addon, new) = self.install_addon(url).await?;
        // A reconfigured add-on replaces its older copy (R-ADD-8).
        let replaced = new
            && self
                .store
                .lock()
                .unwrap()
                .retire_older_copies(&addon, &[])
                .map_err(err)?;
        if replaced {
            self.reload_addons()?;
        }
        Ok(addon)
    }

    pub(crate) fn addon_remove(&self, transport_url: &str) -> Result<(), String> {
        self.check_family_lock()?;
        self.store
            .lock()
            .unwrap()
            .remove_addon(transport_url)
            .map_err(err)?;
        self.reload_addons()
    }

    pub(crate) fn addon_set_enabled(
        &self,
        transport_url: &str,
        enabled: bool,
    ) -> Result<(), String> {
        self.check_family_lock()?;
        self.store
            .lock()
            .unwrap()
            .set_addon_enabled(transport_url, enabled)
            .map_err(err)?;
        self.reload_addons()
    }

    pub(crate) fn addons_reorder(&self, transport_urls: &[String]) -> Result<(), String> {
        self.check_family_lock()?;
        self.store
            .lock()
            .unwrap()
            .reorder_addons(transport_urls)
            .map_err(err)?;
        self.reload_addons()
    }

    pub(crate) fn addons_editable(&self) -> Result<AddonsAccess, String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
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

    /// Installs the default add-ons still pending (R-ADD-1), in the background and one try at a
    /// time. Called at the start, after signing out and by the page's background sync, also when
    /// the internet is back: each is settled only once it installed.
    pub(crate) fn offer_default_addons(self: &Rc<Self>) {
        let installed: Vec<String> = self
            .addons
            .lock()
            .unwrap()
            .iter()
            .map(|a| a.transport_url.clone())
            .collect();
        let installed: Vec<&str> = installed.iter().map(String::as_str).collect();
        let pending = self
            .store
            .lock()
            .unwrap()
            .pending_default_addons(&installed);
        let era = self.era.get();
        if pending.is_empty() || self.offering_defaults.replace(Some(era)) == Some(era) {
            return;
        }
        let web = self.clone();
        self.host.spawn(Box::pin(async move {
            for url in pending {
                if web.era.get() != era {
                    return;
                }
                match web.install_addon(url).await {
                    Ok(_) => {
                        if web.era.get() != era {
                            return;
                        }
                        let _ = web.store.lock().unwrap().settle_default_addon(url);
                        web.host.emit("addons-changed");
                    }
                    Err(e) => {
                        if web.era.get() != era {
                            return;
                        }
                        tracing::warn!(error = %e, url, "could not install default addon");
                    }
                }
            }
            web.offering_defaults.set(None);
        }));
    }

    /// Reads the installed add-ons' manifests again (R-ADD-10). Signing out meanwhile keeps
    /// nothing of theirs: only an add-on still here is touched.
    pub(crate) async fn refresh_manifests(&self) {
        match tutio_core::manifests::refresh(&self.client, &self.store).await {
            Ok(true) if self.reload_addons().is_ok() => self.host.emit("addons-changed"),
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "could not read the add-ons' manifests again"),
        }
    }

    // ---- profiles -------------------------------------------------------------------------

    pub(crate) fn profiles_list(&self) -> Result<ProfilesState, String> {
        Ok(ProfilesState {
            profiles: self.store.lock().unwrap().profiles().map_err(err)?,
            active: self.profile(),
        })
    }

    pub(crate) fn profile_create(
        &self,
        name: &str,
        color: &str,
        avatar: Option<&str>,
    ) -> Result<Profile, String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        // Any profile adds people (R-PROF-7), except a kids profile (R-PROF-10).
        if !st.may_manage_device(active).map_err(err)? {
            return Err("kids_profile".into());
        }
        st.add_profile(active, name, color, avatar).map_err(err)
    }

    pub(crate) fn profile_update(
        &self,
        id: i64,
        name: &str,
        color: &str,
        avatar: Option<&str>,
    ) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        if !st.may_edit_profile(active, id).map_err(err)? {
            return Err("main_only".into());
        }
        st.update_profile(id, name, color, avatar).map_err(err)
    }

    pub(crate) fn profile_delete(&self, id: i64) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        // As on Netflix, the main profile stays; with the family lock on, only it removes other
        // people's profiles (`Store::check_profile_delete`).
        st.check_profile_delete(active, id).map_err(err)?;
        st.delete_profile(id).map_err(err)?;
        if let Some(first) = st.replace_missing_profile(active).map_err(err)? {
            *self.profile.lock().unwrap() = first;
        }
        Ok(())
    }

    pub(crate) fn profile_switch(
        &self,
        id: i64,
        pin: Option<&str>,
        grown_up: bool,
    ) -> Result<(), String> {
        tutio_core::store::switch_profile(
            &self.store,
            &self.pin_turn,
            self.profile(),
            id,
            pin,
            grown_up,
        )?;
        *self.profile.lock().unwrap() = id;
        Ok(())
    }

    // ---- library, history and lists ------------------------------------------------------

    /// A kids profile sees only what is rated for children here too (R-PROF-10).
    pub(crate) async fn continue_watching(&self) -> Result<Vec<Progress>, String> {
        let list = self
            .store
            .lock()
            .unwrap()
            .continue_watching(self.profile(), tutio_core::Store::CONTINUE_WATCHING_CARDS)
            .map_err(err)?;
        Ok(self
            .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
            .await)
    }

    pub(crate) async fn watch_history(&self) -> Result<Vec<LibraryItem>, String> {
        let list = self
            .store
            .lock()
            .unwrap()
            .watch_history(self.profile())
            .map_err(err)?;
        Ok(self
            .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
            .await)
    }

    pub(crate) fn progress_get(&self, video_id: &str) -> Result<Option<Progress>, String> {
        self.store
            .lock()
            .unwrap()
            .progress(self.profile(), video_id)
            .map_err(err)
    }

    /// The position, dated here: a date from the page would lose to the copy it came from, or
    /// win over newer ones from other devices. `profile` is the uid of the profile the video was
    /// opened in: the position is that profile's even when another one is in use by now, and
    /// nobody's when it is gone (`Store::viewer`). `played` is the time watched since the last
    /// save, for the viewing log (R-LIB-14).
    pub(crate) fn progress_save(
        &self,
        progress: Progress,
        profile: Option<&str>,
        played: Option<Played>,
    ) -> Result<(), String> {
        let progress = Progress {
            updated_at: 0,
            ..progress
        };
        let active = self.profile();
        let st = self.store.lock().unwrap();
        match st.viewer(profile, active).map_err(err)? {
            Some(p) => st.save_playback(p, &progress, played.as_ref()).map_err(err),
            None => Ok(()),
        }
    }

    /// Time watched where there is no position to save: a live channel, a video of unknown
    /// length (R-LIB-14). `profile` as in [`Self::progress_save`].
    pub(crate) fn viewing_add(
        &self,
        title: &ViewedTitle,
        played: Played,
        profile: Option<&str>,
    ) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        match st.viewer(profile, active).map_err(err)? {
            Some(p) => st.log_viewing(p, title, &played, false).map_err(err),
            None => Ok(()),
        }
    }

    /// Whether the time the active profile watches is recorded, and whether there is any.
    pub(crate) fn viewing_status(&self) -> Result<ViewingStatus, String> {
        self.store
            .lock()
            .unwrap()
            .viewing_status(self.profile())
            .map_err(err)
    }

    pub(crate) fn viewing_set(&self, on: bool) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .set_viewing(self.profile(), on)
            .map_err(err)
    }

    /// Erase all the time recorded for the active profile, on every device of its account.
    pub(crate) fn viewing_erase(&self) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .forget_viewing(self.profile(), None)
            .map_err(err)
    }

    pub(crate) fn progress_remove(&self, meta_id: &str) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .remove_from_continue_watching(self.profile(), meta_id)
            .map_err(err)
    }

    pub(crate) async fn library_list(&self) -> Result<Vec<LibraryItem>, String> {
        let list = self
            .store
            .lock()
            .unwrap()
            .library(self.profile())
            .map_err(err)?;
        Ok(self
            .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
            .await)
    }

    pub(crate) fn library_add(&self, a: &Value) -> Result<(), String> {
        let (meta_id, meta_type, name): (String, String, String) =
            (arg(a, "metaId")?, arg(a, "metaType")?, arg(a, "name")?);
        let poster: Option<String> = arg(a, "poster")?;
        self.store
            .lock()
            .unwrap()
            .add_to_library(
                self.profile(),
                &meta_id,
                &meta_type,
                &name,
                poster.as_deref(),
            )
            .map_err(err)
    }

    pub(crate) fn library_remove(&self, meta_id: &str) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .remove_from_library(self.profile(), meta_id)
            .map_err(err)
    }

    pub(crate) fn lists_list(&self) -> Result<Vec<CustomList>, String> {
        self.store
            .lock()
            .unwrap()
            .lists(self.profile())
            .map_err(err)
    }

    pub(crate) fn list_create(&self, name: &str) -> Result<CustomList, String> {
        self.store
            .lock()
            .unwrap()
            .create_list(self.profile(), name)
            .map_err(err)
    }

    pub(crate) fn list_rename(&self, uid: &str, name: &str) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .rename_list(self.profile(), uid, name)
            .map_err(err)
    }

    pub(crate) fn list_delete(&self, uid: &str) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .delete_list(self.profile(), uid)
            .map_err(err)
    }

    /// A list's titles; a kids profile sees only those rated for children (R-PROF-10).
    pub(crate) async fn list_items(&self, uid: &str) -> Result<Vec<LibraryItem>, String> {
        let list = self
            .store
            .lock()
            .unwrap()
            .list_items(self.profile(), uid)
            .map_err(err)?;
        Ok(self
            .kids_keep(list, |x| title_ref(&x.meta_type, &x.meta_id))
            .await)
    }

    pub(crate) fn lists_with(&self, meta_id: &str) -> Result<Vec<String>, String> {
        self.store
            .lock()
            .unwrap()
            .lists_with(self.profile(), meta_id)
            .map_err(err)
    }

    pub(crate) fn list_add(&self, a: &Value) -> Result<(), String> {
        let uid: String = arg(a, "uid")?;
        let item = LibraryItem {
            meta_id: arg(a, "metaId")?,
            meta_type: arg(a, "metaType")?,
            name: arg(a, "name")?,
            poster: arg(a, "poster")?,
            added_at: 0,
        };
        self.store
            .lock()
            .unwrap()
            .add_to_list(self.profile(), &uid, &item)
            .map_err(err)
    }

    pub(crate) fn list_remove(&self, uid: &str, meta_id: &str) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .remove_from_list(self.profile(), uid, meta_id)
            .map_err(err)
    }

    pub(crate) fn watched_for(&self, meta_id: &str) -> Result<Vec<String>, String> {
        self.store
            .lock()
            .unwrap()
            .seen_marks_for(self.profile(), meta_id)
            .map_err(err)
    }

    /// Marks the page sets, dated here (see [`Self::progress_save`]).
    pub(crate) fn watched_set(&self, items: Vec<SeenMark>, seen: bool) -> Result<(), String> {
        let items: Vec<SeenMark> = items
            .into_iter()
            .map(|w| SeenMark { marked_at: 0, ..w })
            .collect();
        self.store
            .lock()
            .unwrap()
            .set_seen_marks(self.profile(), &items, seen)
            .map_err(err)
            .map(|_| ())
    }

    // ---- settings -------------------------------------------------------------------------

    /// The session token, the sync server and the active profile have their own commands with
    /// their own rules: the page never reads them as settings.
    pub(crate) fn setting_get(&self, key: &str) -> Result<Option<String>, String> {
        if keys::is_device_secret(key) {
            return Err("not_allowed".into());
        }
        self.store.lock().unwrap().setting(key).map_err(err)
    }

    /// Who may save what is `Store::page_setting_refusal`'s (R-ADD-4, R-PROF-10).
    pub(crate) fn setting_set(&self, key: &str, value: &str) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        if let Some(code) = st.page_setting_refusal(active, key, value).map_err(err)? {
            return Err(code.into());
        }
        st.set_setting(key, value).map_err(err)
    }

    /// The player's preferences in force for whoever is using Tutio (`Store::player_prefs`).
    pub(crate) fn player_prefs_get(&self) -> Result<Value, String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.player_prefs(active).map(Value::Object).map_err(err)
    }

    /// `changes`: the preferences that changed, `null` for one back to its default (R-SET-6).
    pub(crate) fn player_prefs_set(&self, changes: Value) -> Result<(), String> {
        let Value::Object(changes) = changes else {
            return Err("invalid_prefs".into());
        };
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.save_player_prefs(active, changes).map_err(err)
    }

    /// The language of whoever is using Tutio; none before the first visit settled one.
    pub(crate) fn language_get(&self) -> Result<Option<String>, String> {
        let active = self.profile();
        self.store.lock().unwrap().language(active).map_err(err)
    }

    /// Whoever is using Tutio changes their language; a kids profile can't (`kids_profile`).
    pub(crate) fn language_set(&self, language: &str) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.choose_language(active, language).map_err(err)
    }

    /// The subtitle choice made in the player, for the active profile (`None` = off).
    pub(crate) fn subs_remember(&self, lang: Option<&str>) -> Result<(), String> {
        let value = tutio_core::subtitles::SubsChoice::setting_value(lang);
        self.store
            .lock()
            .unwrap()
            .set_setting(&keys::subs_choice(self.profile()), &value)
            .map_err(err)
    }

    // ---- importing and backups -----------------------------------------------------------

    pub(crate) async fn import_stremio(&self, a: &Value) -> Result<ImportReport, String> {
        self.check_manage_device()?;
        let era = self.era.get();
        let (email, password, auth_key): (Option<String>, Option<String>, Option<String>) =
            (arg(a, "email")?, arg(a, "password")?, arg(a, "authKey")?);
        let http = self.client.http().clone();
        let key = match (auth_key.filter(|k| !k.trim().is_empty()), email, password) {
            (Some(key), _, _) => key.trim().to_owned(),
            (None, Some(email), Some(password)) => {
                import::stremio_login(&http, email.trim(), &password)
                    .await
                    .map_err(err)?
            }
            _ => return Err("stremio_credentials".into()),
        };
        let profile = import::read_stremio(&http, &key).await.map_err(err)?;
        // Nobody signs out halfway; and who signed out meanwhile gets none of it in the emptied
        // database.
        let _guard = self.sync_lock.lock().await;
        if era != self.era.get() {
            return Err(SIGNED_OUT_MEANWHILE.into());
        }
        self.check_manage_device()?;
        let report = import::apply_import(
            &self.client,
            &self.store,
            self.profile(),
            vec![profile],
            false,
        )
        .await
        .map_err(err)?;
        self.reload_addons()?;
        self.host.emit("addons-changed");
        Ok(report)
    }

    /// A full backup, for the page to download (a browser has no folder to write it to).
    pub(crate) fn backup_export(&self) -> Result<BackupFile, String> {
        let backup = self.store.lock().unwrap().export().map_err(err)?;
        Ok(BackupFile {
            name: format!("tutio-backup-{}.json", backup.exported_at),
            json: serde_json::to_string_pretty(&backup).map_err(err)?,
        })
    }

    /// Restores a backup file the person picked (merged, nothing is deleted).
    pub(crate) async fn backup_import(&self, json: &str) -> Result<ImportReport, String> {
        self.check_manage_device()?;
        let era = self.era.get();
        let _guard = self.sync_lock.lock().await;
        if era != self.era.get() {
            return Err(SIGNED_OUT_MEANWHILE.into());
        }
        // Another profile may be in use since it started to wait.
        self.check_manage_device()?;
        let report = import::restore_backup(&self.client, &self.store, self.profile(), json)
            .await
            .map_err(err)?;
        self.reload_addons()?;
        self.host.emit("addons-changed");
        Ok(report)
    }
}
