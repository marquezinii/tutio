//! The network half of sync against a small fake of the backend's REST API (PostgREST): keyset
//! paging, cursors and pushes that fail for one table. No live server needed.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tutio_core::Store;
use tutio_core::sync::{Cloud, Session, sync_once};
use wiremock::matchers::path_regex;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const USER: &str = "user1";

/// Rows per table, each with its `synced_at`, served the way PostgREST answers the app's
/// `synced_at=gt.X|gte.X&order=synced_at.asc,…&offset=&limit=` queries.
#[derive(Default)]
struct Backend {
    rows: Vec<(String, Value)>,
    refuse: HashSet<String>,
    /// Tables over their cap: any batch with a live row is refused, deletions still land.
    full: HashSet<String>,
    /// The whole server is over its storage ceiling: batches with live rows are refused.
    server_full: bool,
    clock: u64,
    /// The time it says it answers at (`Date`), in seconds after 10:00.
    now: u64,
}

impl Backend {
    fn stamp(&mut self) -> String {
        self.clock += 1;
        let s = self.clock;
        format!(
            "2026-12-17T10:{:02}:{:02}.{:06}+00:00",
            s / 60 % 60,
            s % 60,
            s
        )
    }

    fn add(&mut self, table: &str, mut row: Value) {
        let at = self.stamp();
        row["synced_at"] = json!(at);
        self.rows.push((table.to_owned(), row));
    }

    fn count(&self, table: &str) -> usize {
        self.rows.iter().filter(|(t, _)| t == table).count()
    }
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Backend>>);

impl Respond for Fake {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let table = req.url.path().trim_start_matches("/rest/v1/").to_owned();
        let mut db = self.0.lock().unwrap();
        if req.method.as_str() == "POST" {
            if db.refuse.contains(&table) {
                return ResponseTemplate::new(400)
                    .set_body_string(format!(r#"{{"message":"row limit reached for {table}"}}"#));
            }
            let rows: Vec<Value> = serde_json::from_slice(&req.body).unwrap();
            if db.server_full && rows.iter().any(|r| r["deleted"] == json!(false)) {
                return ResponseTemplate::new(400)
                    .set_body_string(r#"{"message":"server storage full"}"#);
            }
            if db.full.contains(&table) && rows.iter().any(|r| r["deleted"] == json!(false)) {
                return ResponseTemplate::new(400)
                    .set_body_string(format!(r#"{{"message":"row limit reached for {table}"}}"#));
            }
            for r in rows {
                db.add(&table, r);
            }
            return ResponseTemplate::new(201);
        }
        let q: Vec<(String, String)> = req.url.query_pairs().into_owned().collect();
        let get = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let bound = get("synced_at").unwrap_or_default();
        let (op, at) = bound.split_once('.').unwrap();
        let offset: usize = get("offset").unwrap_or_default().parse().unwrap_or(0);
        let limit: usize = get("limit").unwrap_or_default().parse().unwrap_or(1000);
        let mut page: Vec<&Value> = db
            .rows
            .iter()
            .filter(|(t, _)| *t == table)
            .map(|(_, r)| r)
            .filter(|r| {
                let s = r["synced_at"].as_str().unwrap();
                if op == "gte" { s >= at } else { s > at }
            })
            .collect();
        page.sort_by(|a, b| a["synced_at"].as_str().cmp(&b["synced_at"].as_str()));
        let page: Vec<&Value> = page.into_iter().skip(offset).take(limit).collect();
        let date = format!(
            "Thu, 17 Dec 2026 10:{:02}:{:02} GMT",
            db.now / 60,
            db.now % 60
        );
        ResponseTemplate::new(200)
            .insert_header("date", date)
            .set_body_json(page)
    }
}

fn cloud_at(server: &MockServer) -> Cloud {
    Cloud {
        url: server.uri(),
        anon_key: "anon".into(),
    }
}

fn session() -> Session {
    Session {
        access_token: "token".into(),
        refresh_token: "refresh".into(),
        expires_at: i64::MAX / 2,
        user_id: USER.into(),
        email: "me@example.com".into(),
    }
}

async fn backend() -> (MockServer, Arc<Mutex<Backend>>, Cloud, Session) {
    let server = MockServer::start().await;
    let db = Arc::new(Mutex::new(Backend::default()));
    Mock::given(path_regex(r"^/rest/v1/\w+$"))
        .respond_with(Fake(db.clone()))
        .mount(&server)
        .await;
    let cloud = cloud_at(&server);
    (server, db, cloud, session())
}

fn profile_row(uid: &str) -> Value {
    json!({"uid": uid, "name": "Ana", "color": "#8CA0C8", "avatar": null, "position": 0,
           "updated_at": 1, "deleted": false})
}

fn library_row(profile: &str, i: usize) -> Value {
    json!({"profile_uid": profile, "meta_id": format!("tt{i:07}"), "meta_type": "movie",
           "name": "Film", "poster": null, "added_at": 1, "updated_at": 1, "deleted": false})
}

/// A pull reads page after page until an empty one (2,300 rows: three pages of rows, then the
/// empty fourth) and leaves the cursor at the last row.
#[tokio::test]
async fn pull_pages_until_a_short_page() {
    let (_server, db, cloud, session) = backend().await;
    {
        let mut db = db.lock().unwrap();
        db.add("profiles", profile_row("p-ana"));
        for i in 0..2_300 {
            db.add("library", library_row("p-ana", i));
        }
    }
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let out = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    assert!(out.push_error.is_none(), "{:?}", out.push_error);
    let st = store.lock().unwrap();
    let profiles = st.profiles().unwrap();
    assert_eq!(
        profiles.len(),
        1,
        "a fresh install adopts the account's profile"
    );
    assert_eq!(st.library(profiles[0].id).unwrap().len(), 2_300);
    let last = db
        .lock()
        .unwrap()
        .rows
        .iter()
        .rfind(|(t, _)| t == "library")
        .unwrap()
        .1["synced_at"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        st.setting(&format!("sync.cursor.{USER}.library")).unwrap(),
        Some(last)
    );
}

#[tokio::test]
async fn a_rejected_table_does_not_stop_the_others() {
    let (_server, db, cloud, session) = backend().await;
    db.lock().unwrap().refuse.insert("library".into());
    let store = Mutex::new(Store::open_in_memory().unwrap());
    {
        let st = store.lock().unwrap();
        let me = st.profiles().unwrap()[0].id;
        st.add_to_library(me, "tt0000001", "movie", "Film", None)
            .unwrap();
        st.save_progress(
            me,
            &tutio_core::store::Progress {
                video_id: "tt0000002".into(),
                meta_id: "tt0000002".into(),
                meta_type: "movie".into(),
                name: "Other".into(),
                poster: None,
                background: None,
                position_secs: 10.0,
                duration_secs: 100.0,
                updated_at: 0,
                stream: None,
            },
        )
        .unwrap();
    }
    let out = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    let refused = out
        .push_error
        .expect("the library push was refused")
        .to_string();
    assert!(refused.contains("sync_full"), "{refused}");
    let db = db.lock().unwrap();
    assert_eq!(db.count("profiles"), 1, "profiles still went up");
    assert_eq!(db.count("progress"), 1, "progress still went up");
    assert_eq!(db.count("library"), 0);
    let left = store.lock().unwrap().outbox().unwrap();
    assert_eq!(
        left.library.len(),
        1,
        "the refused rows wait for the next sync"
    );
    assert!(left.profiles.is_empty(), "the profile was marked as sent");
    assert!(left.progress.is_empty(), "the progress was marked as sent");
}

#[tokio::test]
async fn cursors_never_move_back() {
    let (_server, db, cloud, session) = backend().await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    sync_once(&http, &cloud, &session, &store).await.unwrap();
    let key = format!("sync.cursor.{USER}.library");
    // The device already read past this point; the server now holds a row a little older
    // (inside the overlap every pull re-reads).
    let me = db.lock().unwrap().rows[0].1["uid"]
        .as_str()
        .unwrap()
        .to_owned();
    db.lock().unwrap().add("library", library_row(&me, 1));
    let ahead = "2026-12-17T10:00:59.999999+00:00".to_owned();
    store.lock().unwrap().set_setting(&key, &ahead).unwrap();
    sync_once(&http, &cloud, &session, &store).await.unwrap();
    assert_eq!(store.lock().unwrap().setting(&key).unwrap(), Some(ahead));
}

fn progress_with_link(video: &str) -> tutio_core::store::Progress {
    tutio_core::store::Progress {
        video_id: video.into(),
        meta_id: video.into(),
        meta_type: "movie".into(),
        name: "Film".into(),
        poster: None,
        background: None,
        position_secs: 10.0,
        duration_secs: 100.0,
        updated_at: 0,
        stream: Some(r#"{"url":"https://debrid.example/dl/TOKEN-SECRET/film.mkv"}"#.into()),
    }
}

/// Every request carries the project key and the person's token; pushes are upserts in
/// batches of at most 500 rows; the stream link (which can hold a personal token) never
/// leaves the device.
#[tokio::test]
async fn pushes_are_authenticated_batched_upserts_without_stream_links() {
    let (server, db, cloud, session) = backend().await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    {
        let st = store.lock().unwrap();
        let me = st.profiles().unwrap()[0].id;
        for i in 0..1_200 {
            st.add_to_library(me, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
        st.save_progress(me, &progress_with_link("tt9999999"))
            .unwrap();
    }
    let out = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    assert!(out.push_error.is_none(), "{:?}", out.push_error);
    // The profile, the library, the progress, and the main profile the first sync records
    // for the account (`account.owner`).
    assert_eq!(out.report.pushed, 1 + 1_200 + 1 + 1);
    assert_eq!(db.lock().unwrap().count("settings"), 1);
    assert_eq!(db.lock().unwrap().count("library"), 1_200);

    let requests = server.received_requests().await.unwrap();
    for r in &requests {
        assert_eq!(r.headers.get("apikey").unwrap(), "anon", "{}", r.url);
        assert_eq!(
            r.headers.get("authorization").unwrap(),
            "Bearer token",
            "{}",
            r.url
        );
    }
    let library_posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/rest/v1/library")
        .collect();
    let sizes: Vec<usize> = library_posts
        .iter()
        .map(|r| serde_json::from_slice::<Vec<Value>>(&r.body).unwrap().len())
        .collect();
    assert_eq!(sizes, [500, 500, 200]);
    for r in &library_posts {
        assert_eq!(
            r.headers.get("prefer").unwrap(),
            "resolution=merge-duplicates,return=minimal"
        );
    }
    for r in requests.iter().filter(|r| r.method.as_str() == "POST") {
        let body = String::from_utf8_lossy(&r.body);
        assert!(
            !body.contains("SECRET") && !body.contains("stream"),
            "{body}"
        );
    }
}

/// A second sync with nothing new sends nothing, and a removal goes up as a deleted row.
#[tokio::test]
async fn a_quiet_sync_sends_nothing_and_a_removal_travels_as_a_deleted_row() {
    let (_server, db, cloud, session) = backend().await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    let me = store.lock().unwrap().profiles().unwrap()[0].id;
    store
        .lock()
        .unwrap()
        .add_to_library(me, "tt0000001", "movie", "Film", None)
        .unwrap();
    sync_once(&http, &cloud, &session, &store).await.unwrap();
    let again = sync_once(&http, &cloud, &session, &store).await.unwrap();
    assert_eq!(again.report.pushed, 0);
    assert!(store.lock().unwrap().outbox().unwrap().is_empty());

    store
        .lock()
        .unwrap()
        .remove_from_library(me, "tt0000001")
        .unwrap();
    let removed = sync_once(&http, &cloud, &session, &store).await.unwrap();
    assert_eq!(removed.report.pushed, 1);
    let db = db.lock().unwrap();
    let last = &db.rows.iter().rfind(|(t, _)| t == "library").unwrap().1;
    assert_eq!(last["meta_id"], "tt0000001");
    assert_eq!(last["deleted"], true);
}

/// A server error other than the account's row cap is reported by its status; the rows stay
/// marked for the next sync.
#[tokio::test]
async fn a_push_refused_for_another_reason_is_reported_by_status() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(503).set_body_string("busy"))
        .mount(&server)
        .await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    let out = sync_once(&http, &cloud_at(&server), &session(), &store)
        .await
        .unwrap();
    let err = out.push_error.expect("the push failed");
    assert!(matches!(err, tutio_core::Error::Status(_, 503)), "{err:?}");
    assert_eq!(out.report.pushed, 0);
    assert_eq!(store.lock().unwrap().outbox().unwrap().profiles.len(), 1);
}

/// A pull the server refuses (a dead sign-in) stops the sync before anything lands or any
/// cursor moves, with an error that asks to sign in again.
#[tokio::test]
async fn a_refused_pull_changes_nothing() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"message": "JWT expired"})))
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(201))
        .expect(0)
        .mount(&server)
        .await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    let err = sync_once(&http, &cloud_at(&server), &session(), &store)
        .await
        .unwrap_err();
    assert!(err.is_auth_failure(), "{err}");
    let st = store.lock().unwrap();
    assert_eq!(
        st.setting(&format!("sync.cursor.{USER}.profiles")).unwrap(),
        None
    );
    assert_eq!(st.setting(&format!("sync.joined.{USER}")).unwrap(), None);
}

/// A row the app can't read (another version's shape, a broken write) is skipped; the rest of
/// the page lands.
#[tokio::test]
async fn an_unreadable_cloud_row_is_skipped() {
    let (_server, db, cloud, session) = backend().await;
    {
        let mut db = db.lock().unwrap();
        db.add("profiles", profile_row("p-ana"));
        db.add("library", library_row("p-ana", 1));
        db.add("library", json!({"profile_uid": "p-ana", "meta_id": 42}));
        db.add("library", library_row("p-ana", 2));
    }
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let out = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    assert!(out.push_error.is_none());
    let st = store.lock().unwrap();
    let ana = st.profiles().unwrap()[0].id;
    assert_eq!(st.library(ana).unwrap().len(), 2);
}

/// Each pull re-reads two minutes before its cursor (a transaction that started earlier may
/// have committed after a later one was read).
#[tokio::test]
async fn pulls_reread_two_minutes_before_the_cursor() {
    let (server, _db, cloud, session) = backend().await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    store
        .lock()
        .unwrap()
        .set_setting(
            &format!("sync.cursor.{USER}.library"),
            "2026-12-17T10:05:00.500000+00:00",
        )
        .unwrap();
    sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let first_library_pull = requests
        .iter()
        .find(|r| r.method.as_str() == "GET" && r.url.path() == "/rest/v1/library")
        .unwrap();
    let q: Vec<(String, String)> = first_library_pull.url.query_pairs().into_owned().collect();
    let get = |k: &str| q.iter().find(|(n, _)| n == k).unwrap().1.clone();
    assert_eq!(get("synced_at"), "gt.2026-12-17T10:03:00.500000+00:00");
    assert_eq!(get("order"), "synced_at.asc,profile_uid,meta_id");
    assert_eq!(get("limit"), "1000");
    assert_eq!(get("offset"), "0");
}

/// What came in one burst (an import, a first sign-in) is read again only while a row dated
/// before it may still show up: then a sync with nothing new is one request, and none of it.
#[tokio::test]
async fn an_old_burst_is_not_read_again() {
    let (server, db, cloud, session) = backend().await;
    {
        let mut db = db.lock().unwrap();
        db.add("profiles", profile_row("p-ana"));
        for i in 0..3 {
            db.add("library", library_row("p-ana", i));
        }
        db.now = 60;
    }
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    let asked = async |now: u64| -> Vec<String> {
        db.lock().unwrap().now = now;
        let before = server.received_requests().await.unwrap().len();
        sync_once(&http, &cloud, &session, &store).await.unwrap();
        let requests = server.received_requests().await.unwrap();
        requests[before..]
            .iter()
            .filter(|r| r.method.as_str() == "GET" && r.url.path() == "/rest/v1/library")
            .map(|r| {
                let bound = r.url.query_pairs().find(|(k, _)| k == "synced_at");
                bound.unwrap().1.into_owned()
            })
            .collect()
    };
    let films = || {
        let st = store.lock().unwrap();
        let ana = st.profiles().unwrap()[0].id;
        st.library(ana).unwrap().len()
    };
    // The rows are from 10:00:02 to 10:00:04.
    assert_eq!(asked(60).await.len(), 2);
    let again = asked(100).await;
    assert_eq!(again[0], "gt.2026-12-17T09:58:04.000004+00:00", "too early");
    // This one still reads them, and settles.
    assert_eq!(asked(600).await.len(), 2);
    let after_them = "gt.2026-12-17T10:00:04.000004+00:00";
    assert_eq!(asked(700).await, [after_them]);
    assert_eq!(asked(800).await, [after_them]);

    // Something newer comes as ever, and has its own two minutes.
    {
        let mut db = db.lock().unwrap();
        db.clock = 850;
        db.add("library", library_row("p-ana", 7));
    }
    assert_eq!(asked(900).await[0], after_them);
    assert_eq!(films(), 4);
    assert_eq!(asked(910).await[0], "gt.2026-12-17T10:12:11.000851+00:00");
}

/// A server whose clock is wrong: settling early loses the two minutes, never a newer row.
#[tokio::test]
async fn a_server_with_a_wrong_clock_loses_nothing_newer() {
    let (_server, db, cloud, session) = backend().await;
    {
        let mut db = db.lock().unwrap();
        db.add("profiles", profile_row("p-ana"));
        db.add("library", library_row("p-ana", 1));
        db.now = 3000;
    }
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    for i in 2..5 {
        sync_once(&http, &cloud, &session, &store).await.unwrap();
        // A second after the last one, far behind the `Date`.
        let mut db = db.lock().unwrap();
        db.add("library", library_row("p-ana", i));
    }
    sync_once(&http, &cloud, &session, &store).await.unwrap();
    let st = store.lock().unwrap();
    let ana = st.profiles().unwrap()[0].id;
    assert_eq!(st.library(ana).unwrap().len(), 4);
}

/// A table over its cap: its new rows are refused until it shrinks, so the person deletes
/// some. Those deletions must still go up; they used to travel behind the refused new rows
/// and the table stayed stuck for good.
#[tokio::test]
async fn deletions_reach_a_full_table_ahead_of_new_rows() {
    let (_server, db, cloud, session) = backend().await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    {
        let st = store.lock().unwrap();
        let me = st.profiles().unwrap()[0].id;
        st.add_to_library(me, "tt0000001", "movie", "Old", None)
            .unwrap();
    }
    sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    db.lock().unwrap().full.insert("library".into());
    {
        let st = store.lock().unwrap();
        let me = st.profiles().unwrap()[0].id;
        st.remove_from_library(me, "tt0000001").unwrap();
        st.add_to_library(me, "tt0000002", "movie", "New", None)
            .unwrap();
    }
    let out = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    let refused = out.push_error.expect("the new row was refused").to_string();
    assert!(refused.contains("sync_full"), "{refused}");
    let gone = db
        .lock()
        .unwrap()
        .rows
        .iter()
        .filter(|(t, r)| {
            t == "library" && r["meta_id"] == "tt0000001" && r["deleted"] == json!(true)
        })
        .count();
    assert_eq!(gone, 1, "the deletion went up");
    let left = store.lock().unwrap().outbox().unwrap();
    assert_eq!(left.library.len(), 1, "only the new row waits");
    assert!(!left.library[0].deleted);
}

/// The server says its storage is full: the app tells it apart from the account being full
/// (a different message: deleting your own things isn't what's needed), and deletions still go.
#[tokio::test]
async fn a_full_server_is_told_apart_from_a_full_account() {
    let (_server, db, cloud, session) = backend().await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    db.lock().unwrap().server_full = true;
    {
        let st = store.lock().unwrap();
        let me = st.profiles().unwrap()[0].id;
        st.add_to_library(me, "tt0000009", "movie", "New", None)
            .unwrap();
    }
    let out = sync_once(&reqwest::Client::new(), &cloud, &session, &store)
        .await
        .unwrap();
    let refused = out.push_error.expect("refused").to_string();
    assert!(refused.contains("sync_server_full"), "{refused}");
}

/// Every answer waited for before the push is time the place a film was left at stays on a
/// phone that is about to freeze the app. The profiles come alone: the connection they open is
/// the one the other tables share, and a session refused costs one request.
#[tokio::test]
async fn the_other_tables_are_read_together_after_the_profiles() {
    use std::time::{Duration, Instant};
    use wiremock::matchers::method;
    const ROUND_TRIP: Duration = Duration::from_secs(1);
    let server = MockServer::start().await;
    let asked: Arc<Mutex<Vec<(String, Instant)>>> = Default::default();
    let log = asked.clone();
    Mock::given(method("GET"))
        .respond_with(move |req: &Request| {
            let table = req.url.path().trim_start_matches("/rest/v1/").to_owned();
            log.lock().unwrap().push((table, Instant::now()));
            ResponseTemplate::new(200)
                .set_body_json(json!([]))
                .set_delay(ROUND_TRIP)
        })
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(201))
        .mount(&server)
        .await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::new();
    sync_once(&http, &cloud_at(&server), &session(), &store)
        .await
        .unwrap();
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 8, "{asked:?}");
    assert_eq!(asked[0].0, "profiles");
    let rest: Vec<Instant> = asked[1..].iter().map(|(_, at)| *at).collect();
    let (first, last) = (*rest.iter().min().unwrap(), *rest.iter().max().unwrap());
    assert!(first - asked[0].1 >= ROUND_TRIP, "{asked:?}");
    assert!(last - first < ROUND_TRIP, "{asked:?}");
}

/// A batch of 500 rows on a slow uplink takes longer than an answer is worth waiting for: cut
/// off, the same batch would be sent again on every sync and never arrive.
#[tokio::test]
async fn a_push_may_take_longer_than_the_other_requests() {
    use std::time::Duration;
    use wiremock::matchers::method;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(201).set_delay(Duration::from_millis(1500)))
        .mount(&server)
        .await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(1))
        .build()
        .unwrap();
    let out = sync_once(&http, &cloud_at(&server), &session(), &store)
        .await
        .unwrap();
    assert!(out.push_error.is_none(), "{:?}", out.push_error);
    assert!(out.report.pushed > 0);
}
