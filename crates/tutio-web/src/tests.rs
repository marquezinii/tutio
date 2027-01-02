//! The commands natively, on an in-memory database and a mock add-on and sync server.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use futures::future::LocalBoxFuture;
use serde_json::{Value, json};
use tutio_core::{CINEMETA_URL, OPENSUBTITLES_URL, Store, keys};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::{COMMANDS, Config, Host, Web};

/// The page, as the tests see it: the events it heard and the tasks it was given.
#[derive(Default, Clone)]
struct Page {
    events: Rc<RefCell<Vec<String>>>,
    payloads: Rc<RefCell<Vec<Value>>>,
    tasks: Rc<RefCell<Vec<LocalBoxFuture<'static, ()>>>>,
    /// The browser won't open a new database.
    no_store: Rc<Cell<bool>>,
}

impl Host for Page {
    fn emit_with(&self, event: &str, payload: Value) {
        self.events.borrow_mut().push(event.to_owned());
        self.payloads.borrow_mut().push(payload);
    }

    fn spawn(&self, task: LocalBoxFuture<'static, ()>) {
        self.tasks.borrow_mut().push(task);
    }

    fn fresh_store(&self) -> Result<Store, String> {
        if self.no_store.get() {
            return Err("no storage".into());
        }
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

/// The page picks a sound mode by name and gets the core's numbers for it; nothing else is a mode.
#[tokio::test]
async fn a_sound_mode_is_a_name_and_the_core_has_its_numbers() {
    let (web, _) = web();
    let night = call(&web, "web_sound", json!({"mode": "night"})).await;
    assert_eq!(night.unwrap()["ceilingDb"], -12.0);
    let made_up = call(&web, "web_sound", json!({"mode": "lavfi=[volume=9]"})).await;
    assert_eq!(made_up, Err("player_command_refused".into()));
}

/// Tonight takes a time and a mood by their names, both optional, and says which moods there are.
#[tokio::test]
async fn tonight_answers_from_the_browser() {
    let (web, _) = web();
    let ask = json!({ "minutes": 90, "mood": "laugh", "evening": 20812, "refresh": false });
    let answer = call(&web, "tonight", ask).await.unwrap();
    assert_eq!(answer["picks"], json!([]));
    assert_eq!(answer["moods"].as_array().unwrap().len(), 7);
    let ask = json!({ "minutes": null, "mood": null, "evening": 20812, "refresh": false });
    assert!(call(&web, "tonight", ask).await.is_ok());
    let ask = json!({ "minutes": null, "mood": "sleepy", "evening": 20812, "refresh": false });
    assert!(call(&web, "tonight", ask).await.is_err());
}

/// "For you" answers from the browser alone, and what is said there is the active profile's.
#[tokio::test]
async fn for_you_answers_and_keeps_opinions_per_profile() {
    let (web, _) = web();
    let page = call(&web, "for_you", json!({ "refresh": false }))
        .await
        .unwrap();
    assert_eq!(page["knows"], "cold");
    assert_eq!(page["stale"], "never");
    let mark = json!({ "mark": {
        "metaId": "tt1", "metaType": "movie", "name": "One", "opinion": "notInterested"
    }});
    call(&web, "taste_mark", mark).await.unwrap();
    let marks = call(&web, "taste_marks", json!({})).await.unwrap();
    assert_eq!(marks[0]["opinion"], "notInterested");
    assert!(marks[0]["markedAt"].as_i64().unwrap() > 0, "dated here");

    let other = call(
        &web,
        "profile_create",
        json!({ "name": "Ana", "color": "#fff", "avatar": null }),
    )
    .await
    .unwrap();
    call(&web, "profile_switch", json!({ "id": other["id"] }))
        .await
        .unwrap();
    let hers = call(&web, "taste_marks", json!({})).await.unwrap();
    assert_eq!(hers, json!([]));
    call(&web, "profile_switch", json!({ "id": 1 }))
        .await
        .unwrap();
    call(&web, "taste_unmark", json!({ "metaId": "tt1" }))
        .await
        .unwrap();
    let marks = call(&web, "taste_marks", json!({})).await.unwrap();
    assert_eq!(marks, json!([]));
}

/// The films of a saga, from what the browser keeps (nothing is asked), with the active profile's
/// marks. In a build without TMDB there is none.
#[tokio::test]
async fn a_saga_comes_with_what_the_active_profile_has_seen() {
    let ask = json!({ "title": { "kind": "movie", "id": "tt1", "tmdbId": "11" }, "locale": "en" });
    let (without, _) = web();
    let none = call(&without, "saga", ask.clone()).await.unwrap();
    assert_eq!(none, Value::Null);

    let (web, _) = web_with(Config {
        tmdb_token: Some("token".into()),
        ..Config::default()
    });
    let films = json!({ "name": "Two of Them", "parts": [
        { "id": 12, "title": "Second", "release_date": "2002-01-01" },
        { "id": 11, "title": "First", "release_date": "2001-01-01" },
    ]});
    for (key, value) in [
        ("sagaof|11", "7"),
        ("saga|en-US|7", films.to_string().as_str()),
        ("imdbid|movie|11", "tt1"),
        ("imdbid|movie|12", "tt2"),
    ] {
        web.store.lock().unwrap().cache_put(key, value).unwrap();
    }
    let saga = call(&web, "saga", ask.clone()).await.unwrap();
    assert_eq!(saga["name"], "Two of Them");
    assert_eq!(saga["parts"][0]["name"], "First");
    assert_eq!(saga["parts"][1]["type"], "movie");
    assert_eq!(saga["current"], "tt1");
    assert_eq!(saga["next"], "tt2");
    assert_eq!(saga["seen"], json!([]));

    let marks = json!({ "seen": true, "items": [
        { "itemId": "tt2", "metaId": "tt2", "metaType": "movie", "name": "Second" }
    ]});
    call(&web, "watched_set", marks).await.unwrap();
    let saga = call(&web, "saga", ask).await.unwrap();
    assert_eq!(saga["seen"], json!(["tt2"]));
    assert_eq!(saga["next"], Value::Null);
}

/// What a profile said about titles before it was a kids profile isn't shown to it: here there is
/// no TMDB to tell a rating, so nothing is.
#[tokio::test]
async fn a_kids_profile_gets_no_unrated_mark() {
    let (web, _) = web();
    let ana = web
        .store
        .lock()
        .unwrap()
        .create_profile("Ana", "#fff", None);
    let ana = ana.unwrap().id;
    *web.profile.lock().unwrap() = ana;
    for (id, opinion) in [("tt1", "like"), ("tt2", "notInterested")] {
        let mark = json!({ "mark": {
            "metaId": id, "metaType": "movie", "name": id, "opinion": opinion
        }});
        call(&web, "taste_mark", mark).await.unwrap();
    }
    let marks = call(&web, "taste_marks", json!({})).await.unwrap();
    assert_eq!(marks.as_array().unwrap().len(), 2, "an adult gets its own");
    let kids = |on: bool| web.store.lock().unwrap().set_account_kids(ana, on);
    kids(true).unwrap();
    let marks = call(&web, "taste_marks", json!({})).await.unwrap();
    assert_eq!(marks, json!([]));
    kids(false).unwrap();
    let marks = call(&web, "taste_marks", json!({})).await.unwrap();
    assert_eq!(marks.as_array().unwrap().len(), 2, "hidden, never lost");
}

#[tokio::test]
async fn history_and_portable_lists_follow_the_viewer_and_kids_rules() {
    let (web, _) = web();
    let p = web
        .store
        .lock()
        .unwrap()
        .create_profile("Ana", "#fff", None)
        .unwrap();
    *web.profile.lock().unwrap() = p.id;
    let file = json!({"uid":p.uid,"items":[{"metaId":"tt1234567","metaType":"movie",
        "name":"One","poster":null,"addedAt":0}]});
    assert_eq!(
        call(&web, "import_watchlist", file.clone()).await.unwrap(),
        1
    );
    assert_eq!(
        call(&web, "import_watchlist", file.clone()).await.unwrap(),
        0
    );
    call(
        &web,
        "watched_set",
        json!({"items":[{"itemId":"tt1234567","metaId":"tt1234567",
        "metaType":"movie","name":"One","markedAt":0}],"seen":true}),
    )
    .await
    .unwrap();
    let history = call(&web, "watch_history", json!({})).await.unwrap();
    assert_eq!(history[0]["name"], "One");
    assert!(history[0].get("stream").is_none());
    web.store
        .lock()
        .unwrap()
        .set_account_kids(p.id, true)
        .unwrap();
    assert_eq!(
        call(&web, "watch_history", json!({})).await.unwrap(),
        json!([])
    );
    assert!(call(&web, "import_watchlist", file).await.is_err());
    web.store
        .lock()
        .unwrap()
        .set_account_kids(p.id, false)
        .unwrap();
    call(
        &web,
        "forget_title",
        json!({"uid":p.uid,"metaId":"tt1234567"}),
    )
    .await
    .unwrap();
    assert_eq!(
        call(&web, "watch_history", json!({})).await.unwrap(),
        json!([])
    );
    let saved = call(&web, "library_list", json!({})).await.unwrap();
    assert_eq!(saved[0]["name"], "One");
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

/// The posters' check: the active profile's own seen titles, a series by its saved page. A kids
/// profile gets its own marks, nobody else's.
#[tokio::test]
async fn the_titles_seen_are_the_active_profiles() {
    let (web, _) = web();
    let mark = |item: &str, title: &str, kind: &str| json!({"itemId": item, "metaId": title, "metaType": kind, "name": title, "markedAt": 0});
    let see = |items: Value| call(&web, "watched_set", json!({"items": items, "seen": true}));
    let (film, episode) = (
        mark("tt1", "tt1", "movie"),
        mark("tt2:1:1", "tt2", "series"),
    );
    see(json!([film, episode])).await.unwrap();
    let seen = || call(&web, "seen_titles", json!({}));
    assert_eq!(seen().await.unwrap(), json!(["tt1"]));
    let page = json!({
        "id": "tt2", "type": "series", "name": "Two",
        "videos": [{"id": "tt2:1:1", "season": 1, "episode": 1, "released": "2020-01-01"}]
    });
    web.store
        .lock()
        .unwrap()
        .cache_put("meta|series|tt2|https://a", &page.to_string())
        .unwrap();
    assert_eq!(seen().await.unwrap(), json!(["tt1", "tt2"]));

    let ana = json!({"name": "Ana", "color": "#fff", "avatar": null});
    let ana = call(&web, "profile_create", ana).await.unwrap()["id"].clone();
    call(&web, "profile_switch", json!({"id": ana, "pin": null}))
        .await
        .unwrap();
    let id = ana.as_i64().unwrap();
    let store = || web.store.lock().unwrap();
    store().set_account_kids(id, true).unwrap();
    assert_eq!(seen().await.unwrap(), json!([]));
    see(json!([mark("tt3", "tt3", "movie")])).await.unwrap();
    assert_eq!(seen().await.unwrap(), json!(["tt3"]));
}

/// The player says whose video it is: its last save, after somebody else took the screen, is
/// still for who was watching; and for nobody once that profile is gone.
#[tokio::test]
async fn the_players_place_is_kept_for_who_opened_the_video() {
    let (web, _) = web();
    let ana = call(
        &web,
        "profile_create",
        json!({"name": "Ana", "color": "#fff", "avatar": null}),
    )
    .await
    .unwrap();
    let save = |video: &str, profile: Value| {
        let progress = json!({
            "videoId": video, "metaId": video, "metaType": "movie", "name": video,
            "poster": null, "positionSecs": 600.0, "durationSecs": 6000.0, "updatedAt": 0
        });
        let args = json!({"progress": progress, "profile": profile});
        call(&web, "progress_save", args)
    };
    let kept = |profile: i64| -> Vec<String> {
        let st = web.store.lock().unwrap();
        let mut ids: Vec<String> = st
            .continue_watching(profile, 10)
            .unwrap()
            .into_iter()
            .map(|p| p.video_id)
            .collect();
        ids.sort();
        ids
    };
    let (me, hers) = (web.profile(), ana["id"].as_i64().unwrap());
    save("tt1", ana["uid"].clone()).await.unwrap();
    save("tt2", Value::Null).await.unwrap();
    assert_eq!(
        (kept(me), kept(hers)),
        (vec!["tt2".into()], vec!["tt1".into()])
    );

    call(&web, "profile_delete", json!({"id": hers}))
        .await
        .unwrap();
    assert_eq!(save("tt3", ana["uid"].clone()).await, Ok(Value::Null));
    assert_eq!(kept(me), ["tt2"]);
}

/// The time watched is recorded for whoever was watching, with a position or without one (a
/// live channel), until they switch it off; erasing takes all of it (R-LIB-14).
#[tokio::test]
async fn the_time_watched_is_recorded_until_switched_off_and_can_be_erased() {
    let (web, _) = web();
    let ana = call(
        &web,
        "profile_create",
        json!({"name": "Ana", "color": "#fff", "avatar": null}),
    )
    .await
    .unwrap();
    let (me, hers) = (web.profile(), ana["id"].as_i64().unwrap());
    let secs = |profile: i64| {
        let st = web.store.lock().unwrap();
        st.viewing_totals(profile, "2020-01-01", "2199-12-31")
            .unwrap()
            .secs
    };
    let played = json!({"secs": 20, "utcOffset": -180});
    let film = json!({
        "progress": {
            "videoId": "tt1", "metaId": "tt1", "metaType": "movie", "name": "One",
            "poster": null, "positionSecs": 600.0, "durationSecs": 6000.0, "updatedAt": 0
        },
        "played": played,
    });
    let news = json!({
        "title": {"metaId": "news", "metaType": "tv", "name": "News"},
        "played": played, "profile": ana["uid"],
    });
    let status = || call(&web, "viewing_status", json!({}));
    assert_eq!(
        status().await.unwrap(),
        json!({"on": true, "empty": true, "account": false})
    );
    call(&web, "progress_save", film.clone()).await.unwrap();
    call(&web, "viewing_add", news).await.unwrap();
    assert_eq!((secs(me), secs(hers)), (20, 20));
    let gone = json!({
        "title": {"metaId": "news", "metaType": "tv", "name": "News"},
        "played": played, "profile": "nobody",
    });
    call(&web, "viewing_add", gone).await.unwrap();

    call(&web, "viewing_set", json!({"on": false}))
        .await
        .unwrap();
    call(&web, "progress_save", film).await.unwrap();
    assert_eq!(
        status().await.unwrap(),
        json!({"on": false, "empty": false, "account": false})
    );
    assert_eq!(secs(me), 20);
    call(&web, "viewing_erase", json!({})).await.unwrap();
    assert_eq!((secs(me), secs(hers)), (0, 20));
    assert_eq!(status().await.unwrap()["empty"], true);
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

/// Preferences are read whole and saved by what changed, each where it lives (R-SET-6).
#[tokio::test]
async fn preferences_and_language_go_through_their_own_commands() {
    let (web, _) = web();
    let set = |changes: Value| {
        let web = &web;
        async move { call(web, "player_prefs_set", json!({ "changes": changes })).await }
    };
    set(json!({"volume": 40, "subScale": 2})).await.unwrap();
    set(json!({"subScale": null, "autoNext": false}))
        .await
        .unwrap();
    assert_eq!(set(json!([1])).await, Err("invalid_prefs".into()));
    assert_eq!(
        call(&web, "player_prefs_get", json!({})).await,
        Ok(json!({"volume": 40, "autoNext": false}))
    );
    assert_eq!(call(&web, "language_get", json!({})).await, Ok(Value::Null));
    call(&web, "language_set", json!({"language": "fr"}))
        .await
        .unwrap();
    // Someone added now starts in it; a kids profile can't leave it.
    let kid = call(
        &web,
        "profile_create",
        json!({"name": "Kid", "color": "#fff", "avatar": null}),
    )
    .await
    .unwrap()["id"]
        .as_i64()
        .unwrap();
    web.store
        .lock()
        .unwrap()
        .set_account_kids(kid, true)
        .unwrap();
    *web.profile.lock().unwrap() = kid;
    assert_eq!(call(&web, "language_get", json!({})).await, Ok(json!("fr")));
    assert_eq!(
        call(&web, "language_set", json!({"language": "en"})).await,
        Err("kids_profile".into())
    );
    assert_eq!(
        call(&web, "player_prefs_get", json!({})).await,
        Ok(json!({"volume": 40}))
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

/// A first opening without internet has them once it is back: the page's background sync, signed
/// in or not, tries again what failed. One try at a time, and never again once they are in.
#[tokio::test]
async fn the_default_addons_are_tried_until_they_are_in() {
    let (web, page) = web();
    let tries = async || {
        call(&web, "sync_background", json!({})).await.unwrap();
        page.tasks.borrow().len()
    };
    web.start();
    assert_eq!(tries().await, 1, "the first try is still on its way");
    web.offering_defaults.set(None);
    assert_eq!(tries().await, 2, "it failed");
    web.offering_defaults.set(None);
    for url in [CINEMETA_URL, OPENSUBTITLES_URL] {
        let store = web.store.lock().unwrap();
        store.settle_default_addon(url).unwrap();
    }
    assert_eq!(tries().await, 2);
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

/// The bare address of an add-on that needs a key asks for it to be set up, and doesn't take the
/// place of the copy that was (R-ADD-8 would remove it, on every device of the account).
#[tokio::test]
async fn an_addon_not_set_up_yet_is_refused_and_the_one_set_up_stays() {
    let server = MockServer::start().await;
    for (at, required) in [("/manifest.json", true), ("/key=1/manifest.json", false)] {
        Mock::given(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "a", "name": "A", "resources": ["stream"], "types": ["movie"],
                "behaviorHints": {"configurable": true, "configurationRequired": required}
            })))
            .mount(&server)
            .await;
    }
    let (web, _) = web();
    let install = |at: &str| {
        let url = format!("{}{at}", server.uri());
        call(&web, "addon_install", json!({ "url": url }))
    };
    install("/key=1/manifest.json").await.unwrap();
    assert_eq!(
        install("/manifest.json").await,
        Err("addon_needs_setup".into())
    );
    assert_eq!(install("/configure").await, Err("addon_needs_setup".into()));
    let addons = web.store.lock().unwrap().addons().unwrap();
    assert_eq!(addons.len(), 1);
    assert!(addons[0].transport_url.ends_with("/key=1/manifest.json"));
}

/// What an add-on gained since it was installed arrives some time after Tutio opens, and the
/// screens are told only then.
#[tokio::test]
async fn an_installed_addon_is_read_again_after_opening() {
    let server = MockServer::start().await;
    let answers = |catalogs: Value| {
        Mock::given(path("/manifest.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "a", "name": "A", "resources": ["catalog"], "types": ["movie"],
                "catalogs": catalogs
            })))
            .mount(&server)
    };
    answers(json!([])).await;
    let (web, page) = web();
    let url = format!("{}/manifest.json", server.uri());
    call(&web, "addon_install", json!({"url": url}))
        .await
        .unwrap();
    server.reset().await;
    answers(json!([{"type": "movie", "id": "new", "name": "New"}])).await;

    web.start();
    assert_eq!(page.tasks.borrow().len(), 2, "the default add-ons and this");
    web.refresh_manifests().await;
    let board = call(&web, "board", json!({})).await.unwrap();
    assert_eq!(board[0]["id"], "new");
    assert_eq!(*page.events.borrow(), ["addons-changed"]);
    web.refresh_manifests().await;
    assert_eq!(page.events.borrow().len(), 1, "nothing new to show");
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
        st.set_setting(keys::LANGUAGE, "en").unwrap();
        st.choose_language(web.profile(), "pt-BR").unwrap();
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

/// How long an old copy lets the fresh one go first depends on its age; what comes later than
/// that is there the next time.
#[tokio::test]
async fn an_old_copy_waits_for_the_fresh_one_as_long_as_its_age_says() {
    let (web, page) = web();
    let asked = async |wait: fn(i64) -> Duration| {
        web.store.lock().unwrap().cache_put("list", "1").unwrap();
        let fresh = async { Ok::<i32, String>(2) };
        let shown = web.cached("list".into(), -1, wait, fresh);
        let behind = async {
            tokio::task::yield_now().await;
            let tasks: Vec<_> = page.tasks.borrow_mut().drain(..).collect();
            futures::future::join_all(tasks).await;
        };
        let (shown, ()) = tokio::join!(shown, behind);
        let kept = web.store.lock().unwrap().cache_get("list").unwrap();
        (shown.unwrap(), kept.unwrap().0)
    };
    let new = |age: i64| Duration::from_secs(if age < 60 { 5 } else { 0 });
    assert_eq!(asked(new).await, (2, "2".to_owned()));
    assert_eq!(asked(|_| Duration::ZERO).await, (1, "2".to_owned()));
}

/// An answer that was on its way when the person signed out belongs to the account that left:
/// its add-ons' addresses (some with personal keys) don't land in the database that comes after.
#[tokio::test]
async fn an_answer_that_comes_after_signing_out_is_not_kept() {
    let sync = sync_server().await;
    let addons = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "org.example", "name": "Example", "version": "1.0.0",
            "resources": ["catalog", "meta"], "types": ["movie"],
            "catalogs": [{"type": "movie", "id": "top", "name": "Top"}]
        })))
        .mount(&addons)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/(catalog|meta)/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(400))
                .set_body_json(json!({
                    "metas": [{"id": "tt9", "type": "movie", "name": "Nine"}],
                    "meta": {"id": "tt9", "type": "movie", "name": "Nine"}
                })),
        )
        .mount(&addons)
        .await;
    let (web, page) = signed_in_with_a_title(&sync).await;
    let url = format!("{}/manifest.json", addons.uri());
    call(&web, "addon_install", json!({"url": url}))
        .await
        .unwrap();
    let catalog =
        json!({"transportUrl": url, "kind": "movie", "id": "top", "skip": null, "genre": null});
    // An old copy, shown at once and asked for again behind it.
    let old = web.enabled_addons();
    web.store.lock().unwrap().cache_put("old", "1").unwrap();
    let client = web.client.clone();
    let again = async move {
        let page = client.catalog(&old[0], "movie", "top", &[]).await;
        page.map(|p| p.len()).map_err(|e| e.to_string())
    };
    let shown = web
        .cached("old".into(), -1, |_| Duration::ZERO, again)
        .await;
    assert_eq!(shown, Ok(1));
    let behind: Vec<_> = page.tasks.borrow_mut().drain(..).collect();
    assert_eq!(behind.len(), 1);
    let leave = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let args = json!({"defaultName": "Eu", "force": true});
        call(&web, "sync_sign_out", args).await.unwrap();
    };
    let (catalog, meta, ..) = tokio::join!(
        call(&web, "catalog_page", catalog),
        // Reads the library's title pages, and keeps what they say by itself.
        call(&web, "for_you", json!({"refresh": true})),
        futures::future::join_all(behind),
        leave
    );
    assert!(catalog.is_ok() && meta.is_ok());
    assert_eq!(web.store.lock().unwrap().cache_clear().unwrap(), 0);
}

/// Signed in to `server` with one title in the library.
async fn signed_in_with_a_title(server: &MockServer) -> (Rc<Web>, Page) {
    let (web, page) = web_with(Config {
        server: Some((server.uri(), "anon".into())),
        ..Config::default()
    });
    call(
        &web,
        "sync_sign_in",
        json!({"email": "ana@example.com", "password": "secret123", "locale": null}),
    )
    .await
    .unwrap();
    web.store
        .lock()
        .unwrap()
        .add_to_library(web.profile(), "tt1", "movie", "One", None)
        .unwrap();
    (web, page)
}

fn titles(web: &Rc<Web>) -> usize {
    let st = web.store.lock().unwrap();
    st.library(web.profile()).unwrap().len()
}

/// A sync that went through can leave rows on this device only (here, a title whose id is
/// longer than the server takes). A browser keeps no copy: the person is asked before they go.
#[tokio::test]
async fn signing_out_asks_when_something_never_reached_the_account() {
    let server = sync_server().await;
    let (web, _) = signed_in_with_a_title(&server).await;
    let long = "x".repeat(201);
    web.store
        .lock()
        .unwrap()
        .add_to_library(web.profile(), &long, "movie", "Long", None)
        .unwrap();
    let out = |force: bool| {
        call(
            &web,
            "sync_sign_out",
            json!({"defaultName": "Eu", "force": force}),
        )
    };
    assert_eq!(out(false).await, Err("sync_unsent".into()));
    assert!(web.session.lock().unwrap().is_some());
    assert_eq!(titles(&web), 2);
    assert_eq!(out(true).await, Ok(json!(false)));
    assert_eq!(titles(&web), 0);
}

/// An add-on whose server answers after the person signed out stays out: its address may carry
/// their key, and the browser may be somebody else's by then (R-SYNC-14).
#[tokio::test]
async fn an_addon_that_answers_after_signing_out_is_not_installed() {
    let server = sync_server().await;
    let (web, _) = signed_in_with_a_title(&server).await;
    let slow = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": "a", "name": "A"}))
                .set_delay(Duration::from_millis(1500)),
        )
        .mount(&slow)
        .await;
    let url = format!("{}/key=1/manifest.json", slow.uri());
    let leave = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let args = json!({"defaultName": "Eu", "force": true});
        call(&web, "sync_sign_out", args).await.unwrap();
    };
    let (installed, ()) = tokio::join!(call(&web, "addon_install", json!({"url": url})), leave);
    assert_eq!(installed, Err("signed_out_meanwhile".into()));
    assert!(web.store.lock().unwrap().addons().unwrap().is_empty());
}

/// The old database is gone but the browser opens no new one: signed out all the same, and the
/// page is told.
#[tokio::test]
async fn signing_out_holds_even_without_a_new_database() {
    let server = sync_server().await;
    let (web, page) = signed_in_with_a_title(&server).await;
    let url = "https://a/key=1/manifest.json";
    let addon = json!({"transportUrl": url, "manifest": {"id": "a", "name": "A"}, "enabled": true});
    let addon = serde_json::from_value(addon).unwrap();
    web.store.lock().unwrap().upsert_addon(&addon).unwrap();
    web.reload_addons().unwrap();
    assert_eq!(web.enabled_addons().len(), 1);
    page.no_store.set(true);
    page.events.borrow_mut().clear();
    let out = call(&web, "sync_sign_out", json!({"defaultName": "Eu"})).await;
    assert_eq!(out, Err("no storage".into()));
    assert!(web.session.lock().unwrap().is_none());
    assert!(page.heard("sync-changed"));
    assert_eq!(titles(&web), 0);
    assert!(web.enabled_addons().is_empty());
}

/// A backup that was waiting for the sign-out to end is for the account that left.
#[tokio::test]
async fn a_backup_that_waited_for_a_sign_out_is_not_restored() {
    let (web, _) = web();
    let backup = call(&web, "backup_export", json!({})).await.unwrap();
    let file = backup["json"].as_str().unwrap().to_owned();
    let busy = web.sync_lock.lock().await;
    let leave = async {
        tokio::task::yield_now().await;
        web.era.set(web.era.get() + 1);
        drop(busy);
    };
    let (restored, ()) = tokio::join!(web.backup_import(&file), leave);
    assert_eq!(restored.err(), Some("signed_out_meanwhile".into()));
}

/// A kids profile that came into use while the backup waited for a sync restores nothing.
#[tokio::test]
async fn a_backup_that_waited_is_not_restored_into_a_kids_profile() {
    let (web, _) = web();
    let backup = call(&web, "backup_export", json!({})).await.unwrap();
    let file = backup["json"].as_str().unwrap().to_owned();
    let kid = {
        let st = web.store.lock().unwrap();
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        st.set_account_kids(kid, true).unwrap();
        kid
    };
    let busy = web.sync_lock.lock().await;
    let switch = async {
        tokio::task::yield_now().await;
        *web.profile.lock().unwrap() = kid;
        drop(busy);
    };
    let (restored, ()) = tokio::join!(web.backup_import(&file), switch);
    assert_eq!(restored.err(), Some("kids_profile".into()));
}

/// The account was deleted on its web page, which says to sign out on each device to go on
/// without one: nothing here is erased (R-SYNC-6).
#[tokio::test]
async fn signing_out_of_a_deleted_account_keeps_everything() {
    let server = sync_server().await;
    Mock::given(method("GET"))
        .and(path("/auth/v1/user"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({"error_code": "user_not_found"})),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let (web, page) = signed_in_with_a_title(&server).await;
    let kept = call(&web, "sync_sign_out", json!({"defaultName": "Eu"})).await;
    assert_eq!(kept, Ok(json!(true)));
    assert_eq!(titles(&web), 1);
    assert!(web.session.lock().unwrap().is_none());
    // Gone from the database too: opening the page again doesn't sign back in.
    assert!(tutio_core::sync::saved_session(&web.store.lock().unwrap()).is_none());
    assert!(page.heard("sync-changed"));
}

/// The screens hear once that the account stopped taking this browser's sign-in, and once that it
/// takes it again (E-4). A server that doesn't answer is not that.
#[tokio::test]
async fn the_screens_hear_when_the_sign_in_ends_and_when_it_is_back() {
    let server = sync_server().await;
    let (web, page) = signed_in_with_a_title(&server).await;
    web.run_sync().await.unwrap();
    page.events.borrow_mut().clear();
    let refuse = ResponseTemplate::new(400);
    let refuse = refuse.set_body_json(json!({"error_code": "refresh_token_not_found"}));
    for (answer, told) in [(ResponseTemplate::new(503), 0), (refuse, 1)] {
        Mock::given(path("/auth/v1/token"))
            .respond_with(answer)
            .up_to_n_times(3)
            .with_priority(1)
            .mount(&server)
            .await;
        for _ in 0..3 {
            web.session.lock().unwrap().as_mut().unwrap().expires_at = 0;
            web.run_sync().await.unwrap_err();
        }
        assert_eq!(page.events.borrow().len(), told);
    }
    let status = call(&web, "sync_status", json!({})).await.unwrap();
    assert_eq!(status["needsSignIn"], true);
    web.run_sync().await.unwrap();
    assert_eq!(*page.events.borrow(), ["sync-changed", "sync-changed"]);
    web.run_sync().await.unwrap();
    assert_eq!(page.events.borrow().len(), 2);
}

/// Hours after the deletion the server only refuses the session, as it does after a password
/// change: the person says it is deleted, from the main profile (its PIN guards the others).
#[tokio::test]
async fn a_refused_session_may_keep_what_is_here() {
    let server = sync_server().await;
    let (web, _) = signed_in_with_a_title(&server).await;
    server.reset().await;
    Mock::given(path("/auth/v1/token"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error_code": "refresh_token_not_found"})),
        )
        .mount(&server)
        .await;
    web.session.lock().unwrap().as_mut().unwrap().expires_at = 0;
    let out = |keep: bool| {
        call(
            &web,
            "sync_sign_out",
            json!({"defaultName": "Eu", "keep": keep}),
        )
    };
    assert_eq!(out(false).await, Err("sync_unsent".into()));
    let status = call(&web, "sync_status", json!({})).await.unwrap();
    assert_eq!(status["needsSignIn"], true);

    let main = web.profile();
    let teen = call(
        &web,
        "profile_create",
        json!({ "name": "Teen", "color": "#fff", "avatar": null }),
    )
    .await
    .unwrap()["id"]
        .as_i64()
        .unwrap();
    *web.profile.lock().unwrap() = teen;
    assert_eq!(out(true).await, Err("main_only".into()));
    assert!(web.session.lock().unwrap().is_some());

    *web.profile.lock().unwrap() = main;
    assert_eq!(out(true).await, Ok(json!(true)));
    assert_eq!(titles(&web), 1);
    assert!(web.session.lock().unwrap().is_none());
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

/// A search answers with the title that stands out and its row first, though the add-on sends
/// films first (R-DESC-4); an empty box asks nobody.
#[tokio::test]
async fn a_search_puts_the_series_typed_before_other_films() {
    let server = MockServer::start().await;
    let extra = json!([{"name": "search"}]);
    for (at, body) in [
        (
            "/manifest.json",
            json!({
                "id": "org.example", "name": "Example", "version": "1.0.0",
                "resources": ["catalog"], "types": ["movie", "series"],
                "catalogs": [
                    {"type": "movie", "id": "top", "extra": extra},
                    {"type": "series", "id": "top", "extra": extra}
                ]
            }),
        ),
        (
            "/catalog/movie/top/search=dark.json",
            json!({"metas": [{"id": "tt1", "type": "movie", "name": "The Dark Knight"}]}),
        ),
        (
            "/catalog/series/top/search=dark.json",
            json!({"metas": [{"id": "tt3", "type": "series", "name": "Dark"}]}),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    let (web, _) = web();
    let url = format!("{}/manifest.json", server.uri());
    call(&web, "addon_install", json!({"url": url}))
        .await
        .unwrap();
    let got = call(&web, "search", json!({"query": "dark"}))
        .await
        .unwrap();
    assert_eq!(got["top"][0]["id"], "tt3");
    assert_eq!(got["rows"][0]["catalog"]["type"], "series");
    assert_eq!(got["rows"][1]["catalog"]["type"], "movie");
    let got = call(&web, "search", json!({"query": " "})).await.unwrap();
    assert_eq!(got, json!({"top": [], "rows": []}));
}

async fn video_addon() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "org.videos", "name": "Videos", "version": "1.0.0",
            "resources": ["stream", "subtitles"], "types": ["movie"], "catalogs": []
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/stream/movie/tt1.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"streams": [
            {"infoHash": "abc", "title": "Film 1080p"},
            {"url": "https://cdn.example.com/film.mp4", "title": "Film 1080p WEB-DL"},
            {"url": "https://cdn.example.com/film-hevc.mkv", "title": "Film 2160p HEVC"},
            {"url": "http://cdn.example.com/film.mp4", "title": "Film 720p"},
            {"externalUrl": "https://www.netflix.com/title/1", "title": "Netflix"}
        ]})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/subtitles/movie/tt1"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"subtitles": [
                {"id": "1", "url": format!("{}/subs/pt.srt", server.uri()), "lang": "por"},
                {"id": "2", "url": format!("{}/subs/broken.srt", server.uri()), "lang": "eng"}
            ]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/subs/pt.srt"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string("1\n00:00:01,000 --> 00:00:02,000\nOlá\n"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/subs/broken.srt"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    server
}

async fn with_video_addon() -> (Rc<Web>, Page, MockServer) {
    let server = video_addon().await;
    let (web, page) = web();
    call(
        &web,
        "addon_install",
        json!({"url": format!("{}/manifest.json", server.uri())}),
    )
    .await
    .unwrap();
    (web, page, server)
}

/// Runs `call` while the page's background tasks run too, as they do in a browser.
async fn beside_its_tasks<T>(page: &Page, call: impl Future<Output = T>) -> T {
    let tasks = async {
        loop {
            let task = page.tasks.borrow_mut().pop();
            match task {
                Some(task) => task.await,
                None => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    };
    tokio::select! {
        out = call => out,
        () = tasks => unreachable!("it never ends"),
    }
}

/// The manual list and automatic mode offer only what this browser plays: no torrent, no
/// http, and HEVC only where it decodes it.
#[tokio::test]
async fn a_browser_is_offered_only_sources_it_plays() {
    let (web, page, _server) = with_video_addon().await;
    let asked = call(
        &web,
        "streams",
        json!({"kind": "movie", "id": "tt1", "channel": "c1"}),
    )
    .await
    .unwrap();
    assert_eq!(asked, 1);
    let sent = page.payloads.borrow().last().cloned().unwrap();
    assert_eq!(sent["channel"], "c1");
    let urls: Vec<&str> = sent["result"]["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["url"].as_str().unwrap())
        .collect();
    assert_eq!(urls, ["https://cdn.example.com/film.mp4"]);
    // The torrent, the HEVC one and the http one play in the apps; Netflix's page nowhere.
    assert_eq!(sent["onlyInApp"], 3);

    let batch = beside_its_tasks(
        &page,
        call(
            &web,
            "auto_sources",
            json!({"kind": "movie", "id": "tt1", "exclude": null, "binge": null}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(batch.as_array().unwrap().len(), 1);
    // With a hardware HEVC decoder the 4K one comes too, ranked first.
    call(&web, "web_caps", json!({"caps": {"hevc": true}}))
        .await
        .unwrap();
    let batch = call(
        &web,
        "auto_sources",
        json!({"kind": "movie", "id": "tt1", "exclude": ["https://cdn.example.com/film.mp4"], "binge": null}),
    )
    .await
    .unwrap();
    let urls: Vec<&str> = batch
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["stream"]["url"].as_str().unwrap())
        .collect();
    assert_eq!(urls, ["https://cdn.example.com/film-hevc.mkv"]);
    // Too heavy for this device, only a lighter one takes its place.
    let heavy = json!({"lines": 2160, "codec": "", "stream": batch[0]["stream"]});
    let lighter = call(
        &web,
        "auto_sources",
        json!({"kind": "movie", "id": "tt1", "exclude": [], "binge": null, "tooHeavy": heavy}),
    )
    .await
    .unwrap();
    assert_eq!(lighter.as_array().unwrap().len(), 1);
    assert_eq!(lighter[0]["resolution"], 1080);
    // The reports teach the ranking, as in the apps: here the other source was picked by hand,
    // and it plays without stopping.
    let mut mp4 = batch[0].clone();
    mp4["stream"]["url"] = json!("https://cdn.example.com/film.mp4");
    call(
        &web,
        "source_report",
        json!({"source": mp4, "went": "played", "ms": 900, "pickedFor": {"kind": "movie", "id": "tt1"}}),
    )
    .await
    .unwrap();
    let watched =
        json!({"episode": false, "length": 6000.0, "secs": 6000.0, "waits": 0, "waited": 0.0});
    call(
        &web,
        "source_ran",
        json!({"source": mp4, "watched": watched}),
    )
    .await
    .unwrap();
    let here = tutio_core::sources::Here {
        profile: web.profile(),
        ..Default::default()
    };
    let history = tutio_core::sources::history(&web.store.lock().unwrap(), &here);
    assert!(
        history
            .sources
            .contains_key("https://cdn.example.com/film.mp4")
    );
    assert!(!history.addons.is_empty());
    // And a person can read how the add-on behind it is doing.
    let health = call(&web, "sources_health", json!({"utcOffset": -180})).await;
    let health = health.unwrap();
    assert_eq!(health[0]["addonUrl"], mp4["addonUrl"]);
    assert_eq!(
        (&health[0]["played"], &health[0]["watchedSecs"]),
        (&json!(1), &json!(6000))
    );
    assert!(health[0]["answered"].as_i64() > Some(0), "{health}");
}

/// The subtitles `web_subtitles` hands the page, in the order they came.
async fn subtitles(web: &Rc<Web>, page: &Page, mut args: Value) -> Vec<Value> {
    page.payloads.borrow_mut().clear();
    args["channel"] = json!("c1");
    let given = call(web, "web_subtitles", args).await.unwrap();
    let sent = page.payloads.borrow();
    assert!(sent.iter().all(|p| p["channel"] == "c1"), "{sent:?}");
    assert_eq!(given, sent.len());
    sent.iter().map(|p| p["subtitle"].clone()).collect()
}

fn in_portuguese(web: &Web) {
    let store = web.store.lock().unwrap();
    store.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
}

/// Subtitles arrive as WebVTT; the one in the person's language goes on, and one that can't be
/// downloaded is left out.
#[tokio::test]
async fn subtitles_come_as_webvtt_with_one_switched_on() {
    let (web, page, server) = with_video_addon().await;
    in_portuguese(&web);
    let asked = json!({"kind": "movie", "videoId": "tt1", "stream": {"behaviorHints": {"filename": "Film.2020.1080p.mp4"}}});
    let subs = subtitles(&web, &page, asked).await;
    assert_eq!(subs.len(), 1, "{subs:?}");
    assert_eq!(subs[0]["lang"], "por");
    assert_eq!(subs[0]["title"], "Videos");
    assert_eq!(subs[0]["select"], true);
    assert_eq!(
        subs[0]["vtt"],
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nOlá\n\n"
    );
    // One that came with the source, made for its file, goes first, under its language's name.
    let own = format!("{}/subs/pt.srt?own", server.uri());
    let asked = json!({"kind": "movie", "videoId": "tt1", "stream": {"behaviorHints": {"filename": "Film.2020.1080p.mp4"}, "subtitles": [{"url": own, "lang": "pob"}]}});
    let subs = subtitles(&web, &page, asked).await;
    let list: Vec<_> = subs.iter().map(|s| (&s["title"], &s["select"])).collect();
    assert_eq!(
        list,
        [
            (&json!("pob"), &json!(true)),
            (&json!("Videos"), &json!(false))
        ]
    );
    // "Subtitles off" in the player is remembered: none goes on next time.
    call(&web, "subs_remember", json!({"lang": null}))
        .await
        .unwrap();
    let asked = json!({"kind": "movie", "videoId": "tt1", "stream": {}});
    let subs = subtitles(&web, &page, asked).await;
    assert_eq!(subs[0]["select"], false);
}

/// A `<video>` doesn't say what is spoken: without the file's name, what the add-on calls the
/// source does, as in the apps (R-PLAY-10).
#[tokio::test]
async fn a_dub_named_only_by_the_source_gets_no_subtitles_on_top() {
    let (web, page, server) = with_video_addon().await;
    in_portuguese(&web);
    for (title, on) in [("Filme Dublado 1080p", false), ("Filme 1080p", true)] {
        let stream = json!({"name": "Videos", "title": title});
        let asked = json!({"kind": "movie", "videoId": "tt1", "stream": stream});
        let subs = subtitles(&web, &page, asked).await;
        assert_eq!(subs[0]["lang"], "por");
        assert_eq!(subs[0]["select"], on, "{title}");
    }
    // It is no file's name, and the add-ons are not told it is.
    let asked = server.received_requests().await.unwrap();
    let asked: Vec<_> = asked.iter().map(|r| r.url.path()).collect();
    assert!(asked.contains(&"/subtitles/movie/tt1.json"), "{asked:?}");
}

/// The person's own language comes first, and doesn't wait for the others to download.
#[tokio::test]
async fn a_slow_subtitle_holds_back_none_before_it() {
    let (web, page, server) = with_video_addon().await;
    in_portuguese(&web);
    Mock::given(method("GET"))
        .and(path("/subs/slow.srt"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
        .mount(&server)
        .await;
    let own = ["slow", "pt"].map(|name| {
        json!({"url": format!("{}/subs/{name}.srt", server.uri()), "lang": if name == "pt" { "pob" } else { "eng" }})
    });
    let asked =
        json!({"channel": "c1", "kind": null, "videoId": null, "stream": {"subtitles": own}});
    page.payloads.borrow_mut().clear();
    let all = call(&web, "web_subtitles", asked);
    let all = tokio::time::timeout(Duration::from_secs(1), all).await;
    assert!(all.is_err(), "one is still downloading");
    let here = page.payloads.borrow();
    assert_eq!(here.len(), 1, "{here:?}");
    assert_eq!(here[0]["subtitle"]["lang"], "pob");
    assert_eq!(here[0]["subtitle"]["select"], true);
}

/// One failed request as the film starts doesn't leave it without subtitles to its end
/// (R-PLAY-10). Another source playing by then has asked for itself.
#[tokio::test]
async fn an_add_on_that_gave_no_subtitles_is_asked_once_more() {
    let (web, page, server) = with_video_addon().await;
    in_portuguese(&web);
    let refuse = |times: u64| {
        Mock::given(method("GET"))
            .and(path_regex("^/subtitles/movie/tt1"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(times)
            .with_priority(1)
            .mount(&server)
    };
    let asked = || json!({"kind": "movie", "videoId": "tt1", "stream": {}});
    let requests = async || {
        let all = server.received_requests().await.unwrap();
        let asks = |r: &&wiremock::Request| r.url.path().starts_with("/subtitles/");
        all.iter().filter(asks).count()
    };
    refuse(1).await;
    let subs = subtitles(&web, &page, asked()).await;
    assert_eq!(subs.len(), 1, "{subs:?}");
    assert_eq!(subs[0]["select"], true);
    assert_eq!(requests().await, 2);

    // Down for good: twice is enough.
    refuse(2).await;
    assert_eq!(subtitles(&web, &page, asked()).await.len(), 0);
    assert_eq!(requests().await, 4);

    refuse(1).await;
    let again = async {
        while requests().await < 5 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        call(&web, "web_subtitles", {
            let mut other = asked();
            other["channel"] = json!("c2");
            other
        })
        .await
    };
    let mut first = asked();
    first["channel"] = json!("c1");
    page.payloads.borrow_mut().clear();
    let (first, second) = tokio::join!(call(&web, "web_subtitles", first), again);
    assert_eq!((first.unwrap(), second.unwrap()), (json!(0), json!(1)));
    assert_eq!(requests().await, 6);
}

/// A `<video>` has no chapters: an ordinary film gets no parts to skip, and asking never fails.
#[tokio::test]
async fn skip_segments_without_chapters_is_empty() {
    let (web, _) = web();
    let parts = call(
        &web,
        "skip_segments",
        json!({"kind": "movie", "videoId": "tt1", "chapters": [], "duration": 5400.0}),
    )
    .await
    .unwrap();
    assert_eq!(parts, json!([]));
}

/// Outside the tests, a subtitle on this computer or the home network is never downloaded:
/// its address is an add-on's.
#[test]
fn subtitles_from_loopback_are_never_fetched_for_real() {
    assert!(!tutio_core::autopick::browser_url_allowed(
        "http://127.0.0.1:7171/subs/pt.srt"
    ));
    assert!(!tutio_core::autopick::browser_url_allowed(
        "https://192.168.0.2/subs/pt.srt"
    ));
    assert!(tutio_core::autopick::browser_url_allowed(
        "https://subs.example.org/pt.srt"
    ));
}

/// An add-on for films that answers every title with `sources`, after `delay`.
async fn gives(web: &Web, status: u16, sources: Value, delay: Duration) -> (MockServer, String) {
    let server = MockServer::start().await;
    let answer = ResponseTemplate::new(status).set_body_json(json!({ "streams": sources }));
    Mock::given(path_regex("^/stream/"))
        .respond_with(answer.set_delay(delay))
        .mount(&server)
        .await;
    let url = format!("{}/manifest.json", server.uri());
    let addon = tutio_core::Addon {
        transport_url: url.clone(),
        manifest: serde_json::from_value(json!({
            "id": url, "name": "Films", "types": ["movie"], "resources": ["stream"]
        }))
        .unwrap(),
        enabled: true,
    };
    web.store.lock().unwrap().upsert_addon(&addon).unwrap();
    web.reload_addons().unwrap();
    (server, url)
}

/// How each add-on did is on record as soon as a search is over, with nobody asking for it; and
/// once it failed on three titles, a play doesn't wait for it.
#[tokio::test]
async fn an_addon_that_stopped_answering_holds_up_no_play() {
    let (web, page) = web();
    // Asked for: a cinema recording is left out otherwise.
    web.store
        .lock()
        .unwrap()
        .set_setting(keys::PLAYER, r#"{"hideCam":false}"#)
        .unwrap();
    let weak = json!([{ "url": "https://cdn.example.com/cam.mp4", "name": "Film HDCAM 720p" }]);
    let (_a, _) = gives(&web, 200, weak, Duration::ZERO).await;
    let (broken, url) = gives(&web, 503, json!([]), Duration::ZERO).await;
    let film = |i: u8| json!({"kind": "movie", "id": format!("tt{i}")});
    let down = || {
        let store = web.store.lock().unwrap();
        store.down(&store.addons().unwrap()).unwrap()
    };
    assert!(down().is_empty());
    let searches = (1..=3).map(|title| call(&web, "prefetch_sources", film(title)));
    // To the end: what writes it down comes after the answer.
    let behind = async {
        while page.tasks.borrow().len() < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let tasks: Vec<_> = page.tasks.borrow_mut().drain(..).collect();
        futures::future::join_all(tasks).await;
    };
    tokio::join!(futures::future::join_all(searches), behind);
    assert_eq!(down(), [url]);
    // From now on it hangs.
    broken.reset().await;
    Mock::given(path_regex("^/stream/"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(20)))
        .mount(&broken)
        .await;
    let asked = tokio::time::Instant::now();
    let play = call(&web, "auto_sources", film(4));
    let batch = beside_its_tasks(&page, play).await.unwrap();
    assert_eq!(batch.as_array().unwrap().len(), 1);
    assert!(
        asked.elapsed() < Duration::from_secs(2),
        "{:?}",
        asked.elapsed()
    );
}
