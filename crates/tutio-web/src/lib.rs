//! Tutio in a browser (`app.tutio.online`): the commands the interface calls, answered by the
//! same core the apps use, built for `wasm32-unknown-unknown`. The browser's equivalent of
//! `tutio-shell`, and as thin: it reads arguments, calls the core and maps the answer (ADR
//! 0004). Design: `docs/superpowers/specs/2026-12-20-tutio-no-navegador-design.md`.
//!
//! It runs in a dedicated worker (`apps/web/worker.js`), the one place a page can open the
//! database in the browser's private storage; the interface talks to it by messages
//! (`packages/ui/src/lib/web.svelte.ts`). One command at a time per call, many calls in flight: the
//! worker has one thread, so nothing here is `Send`, and nothing holds a lock across an await.
//!
//! What only a browser does differently lives in [`Host`] (events to the page, background
//! tasks, emptying the database) and in `wasm.rs`. The rest builds and is tested natively,
//! against an in-memory database and a mock server (`tests.rs`).

mod account;
mod browse;
mod data;
mod play;
#[cfg(test)]
mod tests;
#[cfg(target_arch = "wasm32")]
mod wasm;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;

use futures::future::LocalBoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tutio_core::for_you;
use tutio_core::for_you::tonight::Wish;
use tutio_core::store::TasteMark;
use tutio_core::sync::{Cloud, Session, SyncStatus};
use tutio_core::tmdb::EpisodeRef;
use tutio_core::tmdb_service::{TitleRef, TmdbService};
use tutio_core::{Addon, AddonClient, Store};

/// What the page around the core provides.
pub trait Host {
    /// Tells the interface something changed (`sync-changed`, `addons-changed`): screens load
    /// again.
    fn emit(&self, event: &str) {
        self.emit_with(event, Value::Null);
    }
    /// An event that carries data (`streams`: one add-on's sources for the manual list).
    fn emit_with(&self, event: &str, payload: Value);
    /// Runs `task` in the background (a cached answer refreshing, the default add-ons).
    fn spawn(&self, task: LocalBoxFuture<'static, ()>);
    /// The database emptied for good and opened again (signing out, R-SYNC-14). Called with
    /// the old one already closed.
    fn fresh_store(&self) -> Result<Store, String>;
}

/// What a build carries.
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// TMDB's read token (the same the apps embed, kept in the bundle by decision of
    /// 2026-12-20).
    pub tmdb_token: Option<String>,
    /// The official sync server: its address and public key.
    pub server: Option<(String, String)>,
    /// Trakt's and SIMKL's public client ids (no service shows without one).
    pub trakt: Option<String>,
    pub simkl: Option<String>,
}

/// Every command this crate answers, as the interface names them (`packages/ui/src/lib/
/// commands.ts`). `web.test.ts` checks each command of the interface is here, answered by the
/// page itself, or listed as not available in a browser.
pub const COMMANDS: &[&str] = &[
    "addons_list",
    "addon_install",
    "addon_remove",
    "addon_set_enabled",
    "addons_reorder",
    "addons_editable",
    "board",
    "discover_catalogs",
    "cache_clear",
    "catalog",
    "catalog_page",
    "streams",
    "auto_sources",
    "addons_answer",
    "prefetch_sources",
    "source_report",
    "source_ran",
    "skip_segments",
    "meta",
    "search",
    "calendar",
    "localize",
    "localize_available",
    "trailers",
    "title_cast",
    "person",
    "saga",
    "for_you",
    "tonight",
    "taste_starters",
    "taste_marks",
    "taste_mark",
    "taste_unmark",
    "profiles_list",
    "profile_create",
    "profile_update",
    "profile_delete",
    "profile_switch",
    "kids_status",
    "continue_watching",
    "watch_history",
    "forget_title",
    "import_watchlist",
    "progress_get",
    "progress_save",
    "progress_remove",
    "viewing_add",
    "viewing_status",
    "viewing_set",
    "viewing_erase",
    "library_list",
    "library_add",
    "library_remove",
    "lists_list",
    "list_create",
    "list_rename",
    "list_delete",
    "list_items",
    "lists_with",
    "list_add",
    "list_remove",
    "watched_for",
    "watched_set",
    "seen_titles",
    "setting_get",
    "setting_set",
    "player_prefs_get",
    "player_prefs_set",
    "language_get",
    "language_set",
    "subs_remember",
    "source_stats_clear",
    "sources_health",
    "import_origins",
    "import_stremio",
    "backup_export",
    "backup_import",
    "sync_status",
    "sync_sign_up",
    "sync_confirm_sign_up",
    "sync_sign_in",
    "sync_request_code",
    "sync_sign_in_code",
    "sync_request_reset",
    "sync_reset_password",
    "sync_now",
    "sync_sign_out",
    "sync_configure",
    "trackers_status",
    "app_ready",
    "start_error",
];

/// Commands of the worker's own, which the interface's map doesn't name: the page's background
/// sync, what this browser decodes, the subtitles as WebVTT for its `<video>`, what a sound mode
/// does, and whether a source may be opened before its turn (`packages/ui/src/lib/web.svelte.ts`,
/// `webPlayer.ts`).
pub const WORKER_COMMANDS: &[&str] = &[
    "sync_background",
    "web_caps",
    "web_subtitles",
    "web_sound",
    "web_opens_ahead",
];

/// The app state of one browser: one database, one profile in use, one account.
pub struct Web {
    pub(crate) store: Mutex<Store>,
    /// How many databases came before this one (signing out starts an empty one): an answer
    /// asked for in an earlier one is not kept in it.
    pub(crate) era: Cell<u32>,
    /// The database the default add-ons are being installed for (`offer_default_addons`).
    pub(crate) offering_defaults: Cell<Option<u32>>,
    pub(crate) client: AddonClient,
    /// Every installed add-on in user order, including disabled ones.
    pub(crate) addons: Mutex<Vec<Addon>>,
    /// Whose library, progress and seen marks are in use.
    pub(crate) profile: Mutex<i64>,
    /// The sync server (None: this build has none and Settings names none that is valid).
    pub(crate) cloud: Mutex<Option<Cloud>>,
    pub(crate) session: Mutex<Option<Session>>,
    pub(crate) status: Mutex<SyncStatus>,
    /// Serialises sync cycles, sign-ins and sign-out.
    pub(crate) sync_lock: async_lock::Mutex<()>,
    pub(crate) tmdb: TmdbService,
    /// Sources gathered lately (automatic mode).
    pub(crate) sources: std::sync::Arc<tutio_core::sources::SourceCache>,
    /// What this browser's `<video>` decodes; nothing until the page says (`web_caps`).
    pub(crate) caps: Mutex<tutio_core::autopick::BrowserCaps>,
    /// How many sources asked for the add-ons' subtitles (`web_subtitles`): the latest one plays.
    pub(crate) subtitles_asked: Cell<u32>,
    /// Held while a PIN is checked (`tutio_core::store::switch_profile`).
    pub(crate) pin_turn: Mutex<()>,
    pub(crate) config: Config,
    pub(crate) host: Box<dyn Host>,
}

/// An argument of a command, by its name in the interface (camelCase). A missing one reads as
/// `null`, so optional arguments can be left out.
pub(crate) fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("invalid argument {name}: {e}"))
}

/// A command's answer as JSON.
pub(crate) fn ok<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

/// An error as the interface reads it (the same text the apps send).
pub(crate) fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

impl Web {
    /// The state over `store` (already open), for a build carrying `config`.
    pub fn new(store: Store, config: Config, host: Box<dyn Host>) -> Result<Rc<Self>, String> {
        // Responses older than a month are never shown again; keep the database small.
        let _ = store.cache_prune(30 * 24 * 3600);
        let _ = store.prune_source_records(30 * 24 * 3600);
        let addons = store.addons().map_err(err)?;
        let profile = store.starting_profile().map_err(err)?;
        let cloud = Self::cloud_for(&store, &config);
        let session = tutio_core::sync::saved_session(&store);
        let client = AddonClient::default();
        let tmdb = TmdbService::new(
            config
                .tmdb_token
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .and_then(|t| tutio_core::tmdb::Tmdb::new(client.http().clone(), t)),
        );
        Ok(Rc::new(Self {
            store: Mutex::new(store),
            era: Cell::new(0),
            offering_defaults: Cell::default(),
            client,
            addons: Mutex::new(addons),
            profile: Mutex::new(profile),
            cloud: Mutex::new(cloud),
            session: Mutex::new(session),
            status: Mutex::default(),
            sync_lock: async_lock::Mutex::new(()),
            tmdb,
            sources: Default::default(),
            caps: Mutex::default(),
            subtitles_asked: Cell::default(),
            pin_turn: Mutex::new(()),
            config,
            host,
        }))
    }

    fn cloud_for(store: &Store, config: &Config) -> Option<Cloud> {
        let built = config
            .server
            .as_ref()
            .map(|(url, key)| (url.as_str(), key.as_str()));
        tutio_core::sync::cloud_config(store, built)
    }

    /// What runs once the state exists: the default add-ons still pending (R-ADD-1) and, a
    /// little later, what the installed ones gained (R-ADD-10).
    pub fn start(self: &Rc<Self>) {
        self.offer_default_addons();
        if !self.addons.lock().unwrap().is_empty() {
            let web = self.clone();
            self.host.spawn(Box::pin(async move {
                tutio_core::rt::sleep(tutio_core::manifests::AFTER_START).await;
                web.refresh_manifests().await;
            }));
        }
    }

    /// One command, as the interface calls it: its name and its arguments object. The answer
    /// is JSON, or the error text the interface reads (`kids_profile`, `sync_unsent`...).
    pub async fn call(self: &Rc<Self>, cmd: &str, args: Value) -> Result<Value, String> {
        let era = self.era.get();
        let answer = self.run(cmd, args).await;
        // It waited for an add-on while the person signed out, and may have kept what came: the
        // add-ons' addresses, some with personal keys, belong to the account that left.
        if era != self.era.get() {
            let _ = self.store.lock().unwrap().cache_clear();
        }
        answer
    }

    async fn run(self: &Rc<Self>, cmd: &str, args: Value) -> Result<Value, String> {
        let a = &args;
        match cmd {
            // Add-ons.
            "addons_list" => ok(self.addons.lock().unwrap().clone()),
            "addon_install" => ok(self.addon_install(&arg::<String>(a, "url")?).await?),
            "addon_remove" => ok(self.addon_remove(&arg::<String>(a, "transportUrl")?)?),
            "addon_set_enabled" => {
                ok(self.addon_set_enabled(&arg::<String>(a, "transportUrl")?, arg(a, "enabled")?)?)
            }
            "addons_reorder" => ok(self.addons_reorder(&arg::<Vec<String>>(a, "transportUrls")?)?),
            "addons_editable" => ok(self.addons_editable()?),
            // Browsing.
            "board" => ok(tutio_core::aggregate::board_catalogs(
                &self.enabled_addons(),
            )),
            "discover_catalogs" => ok(tutio_core::aggregate::discover_catalogs(
                &self.enabled_addons(),
            )),
            "cache_clear" => ok(self.store.lock().unwrap().cache_clear().map_err(err)?),
            "catalog" => ok(self.catalog(a).await?.items),
            "catalog_page" => ok(self.catalog(a).await?),
            "meta" => ok(self.meta(arg(a, "kind")?, arg(a, "id")?).await?),
            // Playing.
            "streams" => ok(self.streams(a).await?),
            "auto_sources" => ok(self.auto_sources(a).await?),
            "addons_answer" => ok(self.addons_answer().await),
            "prefetch_sources" => ok(self.prefetch_sources(a).await?),
            "source_report" => ok(self.source_report(a)?),
            "source_ran" => ok(self.source_ran(a)?),
            "skip_segments" => ok(self.skip_segments(a).await?),
            "web_caps" => {
                *self.caps.lock().unwrap() = arg(a, "caps")?;
                ok(())
            }
            "web_subtitles" => ok(self.web_subtitles(a).await?),
            "web_opens_ahead" => {
                let beside: Option<tutio_core::types::Stream> = arg(a, "beside")?;
                ok(tutio_core::autopick::opens_ahead(
                    &arg(a, "stream")?,
                    beside.as_ref(),
                ))
            }
            "web_sound" => {
                let mode: String = arg(a, "mode")?;
                let mode = tutio_core::sound::SoundMode::parse(&mode);
                ok(mode.ok_or("player_command_refused")?.shape())
            }
            "search" => ok(self.search(&arg::<String>(a, "query")?).await),
            "calendar" => ok(self.calendar(arg(a, "retry")?).await?),
            "localize" => {
                let items: Vec<TitleRef> = arg(a, "items")?;
                let locale: String = arg(a, "locale")?;
                ok(self.tmdb.localize(&self.store, &items, &locale).await)
            }
            "localize_available" => ok(self.tmdb.available()),
            "trailers" => {
                let item: TitleRef = arg(a, "item")?;
                let locale: String = arg(a, "locale")?;
                ok(self.tmdb.trailers(&self.store, &item, &locale).await)
            }
            "title_cast" => {
                let title: TitleRef = arg(a, "title")?;
                let episode: Option<EpisodeRef> = arg(a, "episode")?;
                ok(self
                    .tmdb
                    .title_cast(&self.store, &title, episode.as_ref())
                    .await)
            }
            "person" => {
                let (name, title): (String, TitleRef) = (arg(a, "name")?, arg(a, "title")?);
                let known: Option<u64> = arg(a, "personId")?;
                let locale: String = arg(a, "locale")?;
                let profile = self.profile();
                ok(self
                    .tmdb
                    .person(&self.store, profile, &name, known, &title, &locale)
                    .await)
            }
            "saga" => {
                let (title, locale): (TitleRef, String) = (arg(a, "title")?, arg(a, "locale")?);
                let profile = self.profile();
                ok(self.tmdb.saga(&self.store, profile, &title, &locale).await)
            }
            // For you (R-DESC-5, R-DESC-7 to R-DESC-10) and Tonight (R-DESC-16).
            "for_you" => ok(self.for_you(arg(a, "refresh")?).await?),
            "tonight" => {
                let wish = Wish {
                    minutes: arg(a, "minutes")?,
                    mood: arg(a, "mood")?,
                    evening: arg(a, "evening")?,
                };
                ok(self.tonight(wish, arg(a, "refresh")?).await?)
            }
            "taste_starters" => ok(self.taste_starters().await?),
            "taste_marks" => {
                let marks = for_you::marks(&self.store, &self.tmdb, self.profile()).await;
                ok(marks.map_err(err)?)
            }
            "taste_mark" => {
                let (mark, profile): (TasteMark, i64) = (arg(a, "mark")?, self.profile());
                let store = self.store.lock().unwrap();
                ok(for_you::say(&store, profile, &mark).map_err(err)?)
            }
            "taste_unmark" => {
                let (id, profile): (String, i64) = (arg(a, "metaId")?, self.profile());
                let store = self.store.lock().unwrap();
                ok(store.clear_taste_mark(profile, &id).map_err(err)?)
            }
            // Profiles.
            "profiles_list" => ok(self.profiles_list()?),
            "profile_create" => ok(self.profile_create(
                &arg::<String>(a, "name")?,
                &arg::<String>(a, "color")?,
                arg::<Option<String>>(a, "avatar")?.as_deref(),
            )?),
            "profile_update" => ok(self.profile_update(
                arg(a, "id")?,
                &arg::<String>(a, "name")?,
                &arg::<String>(a, "color")?,
                arg::<Option<String>>(a, "avatar")?.as_deref(),
            )?),
            "profile_delete" => ok(self.profile_delete(arg(a, "id")?)?),
            "profile_switch" => ok(self.profile_switch(
                arg(a, "id")?,
                arg::<Option<String>>(a, "pin")?.as_deref(),
                arg::<Option<bool>>(a, "grownUp")? == Some(true),
            )?),
            "kids_status" => ok(self.tmdb.kids_status(&self.store, self.profile())),
            // Library, history and lists.
            "continue_watching" => ok(self.continue_watching().await?),
            "watch_history" => ok(self.watch_history().await?),
            "forget_title" => ok(self
                .store
                .lock()
                .unwrap()
                .forget_title(
                    self.profile(),
                    &arg::<String>(a, "uid")?,
                    &arg::<String>(a, "metaId")?,
                )
                .map_err(err)?),
            "import_watchlist" => ok(self
                .store
                .lock()
                .unwrap()
                .import_watchlist(
                    self.profile(),
                    &arg::<String>(a, "uid")?,
                    &arg::<Vec<_>>(a, "items")?,
                )
                .map_err(err)?),
            "progress_get" => ok(self.progress_get(&arg::<String>(a, "videoId")?)?),
            "progress_save" => {
                let profile: Option<String> = arg(a, "profile")?;
                let played = arg(a, "played")?;
                ok(self.progress_save(arg(a, "progress")?, profile.as_deref(), played)?)
            }
            "progress_remove" => ok(self.progress_remove(&arg::<String>(a, "metaId")?)?),
            "viewing_add" => {
                let profile: Option<String> = arg(a, "profile")?;
                let title = arg(a, "title")?;
                ok(self.viewing_add(&title, arg(a, "played")?, profile.as_deref())?)
            }
            "viewing_status" => ok(self.viewing_status()?),
            "viewing_set" => ok(self.viewing_set(arg(a, "on")?)?),
            "viewing_erase" => ok(self.viewing_erase()?),
            "library_list" => ok(self.library_list().await?),
            "library_add" => ok(self.library_add(a)?),
            "library_remove" => ok(self.library_remove(&arg::<String>(a, "metaId")?)?),
            "lists_list" => ok(self.lists_list()?),
            "list_create" => ok(self.list_create(&arg::<String>(a, "name")?)?),
            "list_rename" => {
                ok(self.list_rename(&arg::<String>(a, "uid")?, &arg::<String>(a, "name")?)?)
            }
            "list_delete" => ok(self.list_delete(&arg::<String>(a, "uid")?)?),
            "list_items" => ok(self.list_items(&arg::<String>(a, "uid")?).await?),
            "lists_with" => ok(self.lists_with(&arg::<String>(a, "metaId")?)?),
            "list_add" => ok(self.list_add(a)?),
            "list_remove" => {
                ok(self.list_remove(&arg::<String>(a, "uid")?, &arg::<String>(a, "metaId")?)?)
            }
            "watched_for" => ok(self.watched_for(&arg::<String>(a, "metaId")?)?),
            "watched_set" => ok(self.watched_set(arg(a, "items")?, arg(a, "seen")?)?),
            "seen_titles" => {
                ok(tutio_core::seen::seen_titles(&self.store, self.profile()).map_err(err)?)
            }
            // Settings.
            "setting_get" => ok(self.setting_get(&arg::<String>(a, "key")?)?),
            "setting_set" => {
                ok(self.setting_set(&arg::<String>(a, "key")?, &arg::<String>(a, "value")?)?)
            }
            "player_prefs_get" => ok(self.player_prefs_get()?),
            "player_prefs_set" => ok(self.player_prefs_set(arg(a, "changes")?)?),
            "language_get" => ok(self.language_get()?),
            "language_set" => ok(self.language_set(&arg::<String>(a, "language")?)?),
            "subs_remember" => {
                ok(self.subs_remember(arg::<Option<String>>(a, "lang")?.as_deref())?)
            }
            "source_stats_clear" => ok(self.source_stats_clear()?),
            "sources_health" => ok(self.sources_health(arg(a, "utcOffset")?)?),
            // Importing and backups.
            "import_origins" => ok(serde_json::json!({ "nuvio": null })),
            "import_stremio" => ok(self.import_stremio(a).await?),
            "backup_export" => ok(self.backup_export()?),
            "backup_import" => ok(self.backup_import(&arg::<String>(a, "json")?).await?),
            // The account and sync.
            "sync_status" => ok(self.sync_status()),
            "sync_sign_up" => ok(self.sync_sign_up(a).await?),
            "sync_confirm_sign_up" => ok(self.sync_confirm_sign_up(a).await?),
            "sync_sign_in" => ok(self.sync_sign_in(a).await?),
            "sync_request_code" => ok(self.sync_request_code(&arg::<String>(a, "email")?).await?),
            "sync_sign_in_code" => ok(self.sync_sign_in_code(a).await?),
            "sync_request_reset" => {
                ok(self.sync_request_reset(&arg::<String>(a, "email")?).await?)
            }
            "sync_reset_password" => ok(self.sync_reset_password(a).await?),
            "sync_now" => ok(self.run_sync().await?),
            "sync_sign_out" => ok(self
                .sync_sign_out(arg(a, "defaultName")?, arg(a, "force")?, arg(a, "keep")?)
                .await?),
            "sync_configure" => ok(self
                .sync_configure(&arg::<String>(a, "url")?, &arg::<String>(a, "key")?)
                .await?),
            "sync_background" => ok(self.sync_background().await),
            // Connected services need the apps for now (the design, phase 3).
            "trackers_status" => ok(Vec::<Value>::new()),
            "app_ready" => ok(()),
            "start_error" => ok(Option::<String>::None),
            _ => Err(format!("web_unsupported: {cmd}")),
        }
    }

    pub(crate) fn profile(&self) -> i64 {
        *self.profile.lock().unwrap()
    }

    /// Add-ons that are asked (installed and enabled), in user order.
    pub(crate) fn enabled_addons(&self) -> Vec<Addon> {
        self.addons
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.enabled)
            .cloned()
            .collect()
    }

    /// Reads the add-on list from the database again after bulk changes.
    pub(crate) fn reload_addons(&self) -> Result<(), String> {
        let fresh = self.store.lock().unwrap().addons().map_err(err)?;
        *self.addons.lock().unwrap() = fresh;
        Ok(())
    }

    /// Importing, restoring a backup, signing in or out and pointing sync elsewhere are not for
    /// a kids profile (`Store::may_manage_device`, R-PROF-10).
    pub(crate) fn check_manage_device(&self) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.check_manage_device(active).map_err(err)
    }

    /// With the family lock on, only the main profile changes add-ons
    /// (`Store::may_change_addons`).
    pub(crate) fn check_family_lock(&self) -> Result<(), String> {
        let active = self.profile();
        let st = self.store.lock().unwrap();
        st.check_family_lock(active).map_err(err)
    }

    /// Keeps the entries of `list` a kids profile may see (all of them for anyone else).
    pub(crate) async fn kids_keep<T>(
        &self,
        list: Vec<T>,
        title: impl Fn(&T) -> TitleRef,
    ) -> Vec<T> {
        self.tmdb
            .kids_keep(&self.store, self.profile(), list, title)
            .await
    }
}
