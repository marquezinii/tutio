//! The commands natively, on an in-memory database and a mock add-on and sync server.

use std::cell::RefCell;
use std::rc::Rc;

use futures::future::LocalBoxFuture;
use serde_json::{Value, json};
use tutio_core::{Store, keys};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::{COMMANDS, Config, Host, Web};

/// The page, as the tests see it: the events it heard and the tasks it was given.
#[derive(Default, Clone)]
struct Page {
    events: Rc<RefCell<Vec<String>>>,
    tasks: Rc<RefCell<Vec<LocalBoxFuture<'static, ()>>>>,
}

impl Host for Page {
    fn emit(&self, event: &str) {
        self.events.borrow_mut().push(event.to_owned());
    }

    fn spawn(&self, task: LocalBoxFuture<'static, ()>) {
        self.tasks.borrow_mut().push(task);
    }

    fn fresh_store(&self) -> Result<Store, String> {
        Store::open_in_memory().map_err(|e| e.to_string())
    }
}

impl Page {
    fn heard(&self, event: &str) -> bool {
        self.events.borrow().iter().any(|e| e == event)
    }
}

fn web_with(config: Config) -> (Rc<Web>, Page) {
    let page = Page::default();
    let web = Web::new(
        Store::open_in_memory().unwrap(),
        config,
        Box::new(page.clone()),
    )
    .unwrap();
    (web, page)
}

fn web() -> (Rc<Web>, Page) {
    web_with(Config::default())
}

async fn call(web: &Rc<Web>, cmd: &str, args: Value) -> Result<Value, String> {
    web.call(cmd, args).await
}

/// Every command the crate lists is answered here, never as "not in a browser"; an unknown
/// one is.
#[tokio::test]
async fn every_listed_command_is_answered() {
    let (web, _) = web();
    for cmd in COMMANDS.iter().chain(crate::WORKER_COMMANDS) {
        let answer = call(&web, cmd, json!({})).await;
        assert!(
            !matches!(&answer, Err(e) if e.starts_with("web_unsupported")),
            "{cmd}: {answer:?}"
        );
    }
    let unknown = call(&web, "play", json!({})).await;
    assert_eq!(unknown, Err("web_unsupported: play".into()));
}

/// The library, Continue watching and seen marks keep the active profile's, as in the apps.
#[tokio::test]
async fn the_library_and_history_belong_to_the_active_profile() {
    let (web, _) = web();
    call(
        &web,
        "library_add",
        json!({"metaId": "tt1", "metaType": "movie", "name": "One", "poster": null}),
    )
    .await
    .unwrap();
    let list = call(&web, "library_list", json!({})).await.unwrap();
    assert_eq!(list[0]["metaId"], "tt1");
    call(
        &web,
        "progress_save",
        json!({"progress": {
            "videoId": "tt2", "metaId": "tt2", "metaType": "movie", "name": "Two",
            "poster": null, "positionSecs": 600.0, "durationSecs": 6000.0, "updatedAt": 99
        }}),
    )
    .await
    .unwrap();
    let watching = call(&web, "continue_watching", json!({})).await.unwrap();
    assert_eq!(watching[0]["metaId"], "tt2");
    assert_ne!(watching[0]["updatedAt"], 99, "dated here, not by the page");

    let other = call(
        &web,
        "profile_create",
        json!({"name": "Ana", "color": "#fff", "avatar": null}),
    )
    .await
    .unwrap();
    call(
        &web,
        "profile_switch",
        json!({"id": other["id"], "pin": null}),
    )
    .await
    .unwrap();
    assert_eq!(
        call(&web, "library_list", json!({})).await.unwrap(),
        json!([])
    );
    let profiles = call(&web, "profiles_list", json!({})).await.unwrap();
    assert_eq!(profiles["active"], other["id"]);
    call(&web, "library_remove", json!({"metaId": "tt1"}))
        .await
        .unwrap();
}

/// A kids profile neither imports nor restores (R-PROF-10), and the page never reads the
/// session as a setting.
#[tokio::test]
async fn kids_profiles_and_secrets_are_kept_out() {
    let (web, _) = web();
    let kid = {
        let st = web.store.lock().unwrap();
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        st.set_account_kids(kid, true).unwrap();
        kid
    };
    *web.profile.lock().unwrap() = kid;
    assert_eq!(
        call(&web, "backup_import", json!({"json": "{}"})).await,
        Err("kids_profile".into())
    );
    assert_eq!(
        call(&web, "setting_get", json!({"key": keys::SYNC_SESSION})).await,
        Err("not_allowed".into())
    );
}

/// The default add-ons are installed in the background, never before the first answer.
#[tokio::test]
async fn the_default_addons_install_in_the_background() {
    let (web, page) = web();
    web.start();
    assert_eq!(page.tasks.borrow().len(), 1);
    assert!(web.addons.lock().unwrap().is_empty());
}

async fn addon_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "org.example", "name": "Example", "version": "1.0.0",
            "resources": ["catalog", "meta"], "types": ["movie"],
            "catalogs": [{"type": "movie", "id": "top", "name": "Top"}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/catalog/movie/top.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "metas": [{"id": "tt9", "type": "movie", "name": "Nine"}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    server
}

/// Installing an add-on puts it on the home's rows; its catalog is asked once and then
/// painted from the database.
#[tokio::test]
async fn catalogs_come_from_the_addons_and_are_kept() {
    let server = addon_server().await;
    let (web, _) = web();
    let url = format!("{}/manifest.json", server.uri());
    call(&web, "addon_install", json!({"url": url}))
        .await
        .unwrap();
    let board = call(&web, "board", json!({})).await.unwrap();
    assert_eq!(board[0]["id"], "top");
    let args =
        json!({"transportUrl": url, "kind": "movie", "id": "top", "skip": null, "genre": null});
    for _ in 0..2 {
        let page = call(&web, "catalog_page", args.clone()).await.unwrap();
        assert_eq!(page["items"][0]["name"], "Nine");
        assert_eq!(page["sent"], 1);
    }
    let rows = call(&web, "catalog", args).await.unwrap();
    assert_eq!(rows[0]["id"], "tt9");
}

async fn sync_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "a", "refresh_token": "r", "expires_in": 3600,
            "user": {"id": "u1", "email": "ana@example.com"}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/rest/v1/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex("^/(rest/v1|auth/v1)/"))
        .respond_with(ResponseTemplate::new(201))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    server
}

/// Signing in syncs at once; signing out empties this browser's database for good (R-SYNC-14),
/// keeping only the app's language, and names the fresh profile as the page asks.
#[tokio::test]
async fn signing_out_empties_the_browser() {
    let server = sync_server().await;
    let (web, page) = web_with(Config {
        server: Some((server.uri(), "anon".into())),
        ..Config::default()
    });
    {
        let st = web.store.lock().unwrap();
        st.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        st.add_to_library(web.profile(), "tt1", "movie", "One", None)
            .unwrap();
    }
    let info = call(
        &web,
        "sync_sign_in",
        json!({"email": " ana@example.com ", "password": "secret123", "locale": null}),
    )
    .await
    .unwrap();
    assert_eq!(info["email"], "ana@example.com");
    assert!(info["lastSync"].is_number(), "{info}");
    assert_eq!(
        call(&web, "sync_configure", json!({"url": "", "key": ""})).await,
        Err("sync_sign_out_first".into())
    );

    call(
        &web,
        "sync_sign_out",
        json!({"defaultName": "Eu", "force": null}),
    )
    .await
    .unwrap();
    {
        let st = web.store.lock().unwrap();
        assert!(st.library(web.profile()).unwrap().is_empty());
        assert_eq!(
            st.setting(keys::LANGUAGE).unwrap().as_deref(),
            Some("pt-BR")
        );
        assert_eq!(st.setting(keys::SYNC_SESSION).unwrap(), None);
        assert_eq!(st.profiles().unwrap()[0].name, "Eu");
    }
    assert!(web.session.lock().unwrap().is_none());
    assert!(page.heard("sync-changed") && page.heard("addons-changed"));
    assert_eq!(
        call(&web, "sync_status", json!({})).await.unwrap()["email"],
        Value::Null
    );
    // The background sync does nothing signed out.
    assert_eq!(
        call(&web, "sync_background", json!({})).await,
        Ok(json!(false))
    );
}

/// Without a server in the build or in Settings, the account says so instead of failing.
#[tokio::test]
async fn without_a_server_sync_is_unavailable() {
    let (web, _) = web();
    assert_eq!(
        call(&web, "sync_status", json!({})).await.unwrap()["available"],
        false
    );
    assert_eq!(
        call(
            &web,
            "sync_sign_in",
            json!({"email": "a@b.c", "password": "x", "locale": "en"})
        )
        .await,
        Err("sync_unavailable".into())
    );
    assert_eq!(
        call(
            &web,
            "sync_configure",
            json!({"url": "http://8.8.8.8", "key": "k"})
        )
        .await,
        Err("sync_server_insecure".into())
    );
}

/// A backup is handed to the page as a file to download, and the page's file comes back in.
#[tokio::test]
async fn a_backup_goes_out_as_a_download_and_comes_back() {
    let (web, page) = web();
    web.store
        .lock()
        .unwrap()
        .add_to_library(web.profile(), "tt1", "movie", "One", None)
        .unwrap();
    let file = call(&web, "backup_export", json!({})).await.unwrap();
    assert!(file["name"].as_str().unwrap().starts_with("tutio-backup-"));
    let json = file["json"].as_str().unwrap().to_owned();
    let (other, _) = (web_with(Config::default()).0, ());
    let report = call(&other, "backup_import", json!({"json": json}))
        .await
        .unwrap();
    assert!(report["profiles"].is_array());
    assert_eq!(
        call(&other, "library_list", json!({})).await.unwrap()[0]["metaId"],
        "tt1"
    );
    assert!(
        !page.heard("addons-changed"),
        "only the restoring page hears it"
    );
}
