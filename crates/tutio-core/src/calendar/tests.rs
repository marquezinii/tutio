use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, atomic::AtomicUsize};
use std::time::Duration;

use serde_json::json;
use wiremock::matchers::{path, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::*;
use crate::addon::AddonClient;
use crate::clock::{iso_from_secs, now};
use crate::store::Store;
use crate::tmdb_service::TmdbService;

/// Tauri runs its commands on any thread (see `for_you`'s test of the same name).
#[allow(dead_code)]
fn the_apps_can_run_it(from: Sources<'_>) {
    fn sent<T: Send>(_: T) {}
    sent(calendar(from, P, false));
}

const P: i64 = 1;
const DAY: i64 = 24 * 3600;

/// An add-on that describes every `tt` series, each with an episode that came out yesterday.
struct World {
    _server: MockServer,
    down: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
    store: Mutex<Store>,
    client: AddonClient,
    addons: Vec<Addon>,
    tmdb: TmdbService,
}

impl World {
    async fn new() -> Self {
        let server = MockServer::start().await;
        let manifest = json!({
            "id": "test", "version": "1.0.0", "name": "Test", "types": ["series"],
            "idPrefixes": ["tt"], "resources": ["meta"], "catalogs": []
        });
        Mock::given(path("/manifest.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(manifest))
            .mount(&server)
            .await;
        let down = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(AtomicUsize::new(0));
        let (is_down, count) = (down.clone(), asked.clone());
        Mock::given(path_regex("^/meta/series/"))
            .respond_with(move |req: &Request| {
                count.fetch_add(1, Ordering::SeqCst);
                if is_down.load(Ordering::SeqCst) {
                    return ResponseTemplate::new(500);
                }
                let id = req.url.path().rsplit('/').next().unwrap();
                let id = id.trim_end_matches(".json");
                let meta = json!({ "id": id, "type": "series", "name": id, "videos": [{
                    "id": format!("{id}:1:1"), "season": 1, "episode": 1,
                    "released": iso_from_secs(now() - DAY)
                }]});
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "meta": meta }))
                    .set_delay(Duration::from_millis(50))
            })
            .mount(&server)
            .await;
        let client = AddonClient::default();
        let installed = client.install(&server.uri()).await.unwrap();
        Self {
            _server: server,
            down,
            asked,
            store: Mutex::new(Store::open_in_memory().unwrap()),
            client,
            addons: vec![installed],
            tmdb: TmdbService::new(None),
        }
    }

    fn follow(&self, id: &str) {
        let store = self.store.lock().unwrap();
        store.add_to_library(P, id, "series", id, None).unwrap();
    }

    /// (followed, missing, episodes).
    async fn ask(&self, retry: bool) -> (usize, usize, usize) {
        let from = Sources {
            store: &self.store,
            client: &self.client,
            addons: &self.addons,
            tmdb: &self.tmdb,
        };
        let c = calendar(from, P, retry).await.unwrap();
        (c.followed, c.missing, c.episodes.len())
    }

    fn asked(&self) -> usize {
        self.asked.swap(0, Ordering::SeqCst)
    }

    /// As if everything kept so far were `secs` older.
    fn age(&self, secs: i64) {
        let store = self.store.lock().unwrap();
        let sql = "UPDATE cache SET fetched_at = fetched_at - ?1";
        store.conn.execute(sql, [secs]).unwrap();
    }
}

/// A network failure isn't "no series to follow": the answer says how many couldn't be loaded,
/// asking again does ask, and the add-on isn't called at every visit meanwhile.
#[tokio::test]
async fn series_that_could_not_be_loaded_are_told_and_asked_again() {
    let w = World::new().await;
    w.follow("tt1");
    w.follow("tt2");
    w.down.store(true, Ordering::SeqCst);
    assert_eq!(w.ask(false).await, (2, 2, 0));
    assert_eq!(w.asked(), 2);
    assert_eq!(w.ask(false).await, (2, 2, 0));
    assert_eq!(w.asked(), 0, "a moment ago");
    w.down.store(false, Ordering::SeqCst);
    assert_eq!(w.ask(true).await, (2, 0, 2), "the person asked again");
    assert_eq!(w.asked(), 2);

    // Without anybody pressing anything, a few minutes are enough.
    w.follow("tt3");
    w.down.store(true, Ordering::SeqCst);
    assert_eq!(w.ask(false).await, (3, 1, 2));
    w.down.store(false, Ordering::SeqCst);
    w.age(episodes::PAGE_MISSING_RETRY_SECS + 1);
    assert_eq!(w.ask(false).await, (3, 0, 3));
}

/// The page kept of a title is found again whatever is installed, removed or moved beside the
/// add-ons that describe it, also offline; and not when those change.
#[test]
fn only_the_add_ons_that_describe_a_title_decide_which_page_is_kept() {
    let addon = |name: &str, resources: serde_json::Value| Addon {
        transport_url: format!("https://{name}/manifest.json"),
        manifest: serde_json::from_value(json!({
            "id": name, "name": name, "types": ["series"], "resources": resources
        }))
        .unwrap(),
        enabled: true,
    };
    let (a, b) = (addon("a", json!(["meta"])), addon("b", json!(["meta"])));
    let subtitles = addon("subtitles", json!(["subtitles"]));
    let anime =
        json!([{ "name": "meta", "types": ["series"], "idPrefixes": ["kitsu:"] }, "stream"]);
    let anime = addon("anime", anime);
    let key = |id: &str, addons: &[&Addon]| {
        let addons: Vec<Addon> = addons.iter().copied().cloned().collect();
        title_page_key("series", id, &addons)
    };
    let kept = key("tt1", &[&a, &b]);
    assert_eq!(title_of_page_key(&kept), Some("tt1"));
    assert_eq!(key("tt1", &[&subtitles, &a, &anime, &b]), kept);
    assert_eq!(key("tt1", &[&a, &b, &subtitles]), kept);
    assert_ne!(key("tt1", &[&b, &a]), kept);
    assert_ne!(key("tt1", &[&a]), kept);
    assert_ne!(key("kitsu:1", &[&a, &anime]), key("kitsu:1", &[&a]));
}

/// Home and the calendar page may ask at the same time: neither gets a list with holes because
/// the other one is still waiting.
#[tokio::test]
async fn two_calendars_at_once_are_both_whole() {
    let w = World::new().await;
    for id in ["tt1", "tt2", "tt3", "tt4"] {
        w.follow(id);
    }
    let both = futures::join!(w.ask(false), w.ask(false));
    assert_eq!(both, ((4, 0, 4), (4, 0, 4)));
}

/// An old copy is better than a hole, and its add-on gets an hour to come back.
#[tokio::test]
async fn an_old_copy_serves_while_the_add_on_is_down() {
    let w = World::new().await;
    w.follow("tt1");
    w.ask(false).await;
    w.age(episodes::PAGE_FRESH_SECS + 1);
    w.down.store(true, Ordering::SeqCst);
    w.asked();
    for asks in [1, 0] {
        assert_eq!(w.ask(false).await, (1, 0, 1));
        assert_eq!(w.asked(), asks);
    }
    w.age(episodes::PAGE_RETRY_SECS + 1);
    w.ask(false).await;
    assert_eq!(w.asked(), 1);
}

/// A series no add-on that is on describes isn't a failure: trying again would never load it.
#[tokio::test]
async fn a_series_nobody_describes_is_not_missing() {
    let w = World::new().await;
    w.follow("tt1");
    w.follow("kitsu:1");
    assert_eq!(w.ask(false).await, (2, 0, 1));
}
