//! The two steps of the "For you" page against a fake add-on and a fake TMDB (its answers have
//! the shapes of TMDB's public documentation; the real service was not asked).

use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::*;
use crate::keys;
use crate::store::SeenMark;
use crate::taste::How;
use crate::taste::suggest::{Knows, Reason};
use crate::tmdb::Tmdb;

/// Tauri runs its commands on any thread: a future that borrows across `await` in the wrong way
/// compiles here and in the browser, and only breaks the apps.
#[allow(dead_code)]
fn the_apps_can_run_them(from: Sources<'_>) {
    fn sent<T: Send>(_: T) {}
    sent(answer(from, P));
    sent(refresh(from, P));
    sent(starters(from, P));
}

const P: i64 = 1;
const DAY: i64 = 24 * 3600;

/// One title as Cinemeta lists it.
fn item(id: &str, kind: &str, genres: &[&str], year: u16) -> Value {
    json!({
        "id": id, "type": kind, "name": format!("Title {id}"), "genres": genres,
        "releaseInfo": year.to_string(), "poster": format!("https://img/{id}.jpg"),
        "imdbRating": "7.8", "country": "United States", "cast": [format!("Lead of {id}")],
        "description": "A synopsis.",
    })
}

/// 20 crime series and, for anything else asked, 20 comedies.
fn catalog_answer(req: &Request) -> ResponseTemplate {
    let url = req.url.path();
    // IMDb-like ids: tt1… crime, tt2… comedies; then 1 for series, 2 for films.
    let (kind, k) = if url.contains("/series/") {
        ("series", 1)
    } else {
        ("movie", 2)
    };
    let crime = url.contains("genre=Crime");
    let metas: Vec<Value> = (0..20)
        .map(|i| {
            if crime {
                item(
                    &format!("tt1{k}{i:02}"),
                    kind,
                    &["Crime", "Drama", "Mystery"],
                    2010 + i,
                )
            } else {
                item(&format!("tt2{k}{i:02}"), kind, &["Comedy"], 2000 + i)
            }
        })
        .collect();
    ResponseTemplate::new(200).set_body_json(json!({ "metas": metas }))
}

struct World {
    addon: MockServer,
    tmdb: MockServer,
    store: Mutex<Store>,
    client: AddonClient,
    addons: Vec<Addon>,
    /// Whose history [`World::watch`] writes.
    who: i64,
}

impl World {
    async fn new() -> Self {
        let addon = MockServer::start().await;
        let extra = json!([
            { "name": "genre", "options": ["Action", "Crime", "Comedy", "Animation", "Family"] },
            { "name": "skip" }
        ]);
        let manifest = json!({
            "id": "test", "version": "1.0.0", "name": "Test", "types": ["movie", "series"],
            "idPrefixes": ["tt"], "resources": ["catalog", "meta"],
            "catalogs": [
                { "type": "movie", "id": "top", "name": "Popular", "extra": extra },
                { "type": "series", "id": "top", "name": "Popular", "extra": extra }
            ]
        });
        Mock::given(path("/manifest.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(manifest))
            .mount(&addon)
            .await;
        let client = AddonClient::default();
        let installed = client.install(&addon.uri()).await.unwrap();
        Self {
            addon,
            tmdb: MockServer::start().await,
            store: Mutex::new(Store::open_in_memory().unwrap()),
            client,
            addons: vec![installed],
            who: P,
        }
    }

    async fn with_catalogs(self) -> Self {
        Mock::given(method("GET"))
            .and(path_regex("^/catalog/"))
            .respond_with(catalog_answer)
            .mount(&self.addon)
            .await;
        self
    }

    /// Title pages for the watched series: crime dramas of eight episodes.
    async fn with_pages(self) -> Self {
        Mock::given(method("GET"))
            .and(path_regex("^/meta/series/tt900"))
            .respond_with(|req: &Request| {
                let id = req.url.path().rsplit('/').next().unwrap();
                let id = id.trim_end_matches(".json");
                let mut meta = item(id, "series", &["Crime", "Drama", "Mystery"], 2015);
                meta["videos"] = (1..=8)
                    .map(|e| json!({ "id": format!("{id}:1:{e}"), "season": 1, "episode": e }))
                    .collect();
                ResponseTemplate::new(200).set_body_json(json!({ "meta": meta }))
            })
            .mount(&self.addon)
            .await;
        self
    }

    /// Four series watched for a season each, some days apart.
    fn watched(self) -> Self {
        for i in 0..4 {
            self.watch(&format!("tt900{i}"), 8, 3 + 20 * i);
        }
        self
    }

    fn watch(&self, id: &str, episodes: i64, days_ago: i64) {
        let store = self.store.lock().unwrap();
        for e in 1..=episodes {
            let mark = SeenMark {
                item_id: format!("{id}:1:{e}"),
                meta_id: id.into(),
                meta_type: "series".into(),
                name: format!("Watched {id}"),
                marked_at: now() - days_ago * DAY - (episodes - e) * 3600,
            };
            store.mark_seen(self.who, &mark).unwrap();
        }
    }

    fn service(&self) -> TmdbService {
        let tmdb = Tmdb::new(reqwest::Client::new(), "token").unwrap();
        TmdbService::new(Some(tmdb.with_base(&self.tmdb.uri())))
    }

    fn from<'a>(&'a self, tmdb: &'a TmdbService) -> Sources<'a> {
        Sources {
            store: &self.store,
            client: &self.client,
            addons: &self.addons,
            tmdb,
        }
    }

    async fn asked(&self, prefix: &str) -> usize {
        let all = self.addon.received_requests().await.unwrap();
        all.iter()
            .filter(|r| r.url.path().starts_with(prefix))
            .count()
    }
}

fn ids(page: &ForYou) -> Vec<&str> {
    let rows = page.page.rows.iter().flat_map(|r| &r.items);
    rows.chain(page.page.best.iter().map(|b| &b.meta))
        .map(|m| m.id.as_str())
        .collect()
}

#[tokio::test]
async fn the_first_visit_gathers_and_the_next_one_needs_nobody() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched();
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let first = answer(from, P).await.unwrap();
    assert_eq!(first.stale, Some(Stale::Never));
    assert_eq!(
        first.page.knows,
        Knows::Cold,
        "nothing known about them yet"
    );
    assert_eq!(w.asked("/catalog").await + w.asked("/meta").await, 0);

    let page = refresh(from, P).await.unwrap();
    assert_eq!(page.page.knows, Knows::Thin);
    assert_eq!((page.stale, page.offline), (None, false));
    assert!(page.page.best[0].meta.id.starts_with("tt11"));
    let Reason::Title { how, name, .. } = &page.page.best[0].reason else {
        panic!("{:?}", page.page.best[0].reason);
    };
    assert_eq!(*how, How::Watched, "marks alone: watched, not finished");
    assert!(name.starts_with("Watched tt900"));
    assert_eq!(w.asked("/meta").await, 4);
    let catalogs = w.asked("/catalog").await;
    assert!((3..=CATALOGS).contains(&catalogs), "{catalogs} requests");

    // Nobody answers any more: the same page, from this device.
    w.addon.reset().await;
    let again = answer(from, P).await.unwrap();
    assert_eq!(again.page, page.page);
    assert_eq!(again.stale, None);
    let offline = refresh(from, P).await.unwrap();
    assert!(offline.offline);
    assert_eq!(offline.page, page.page);
}

#[tokio::test]
async fn what_was_just_said_counts_at_once() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched();
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let page = refresh(from, P).await.unwrap();
    let gone = page.page.best[0].meta.clone();
    {
        let store = w.store.lock().unwrap();
        let mark = TasteMark {
            meta_id: gone.id.clone(),
            meta_type: gone.kind.clone(),
            name: gone.name.clone(),
            poster: None,
            opinion: Opinion::NotInterested,
            marked_at: 0,
        };
        say(&store, P, &mark).unwrap();
        assert!(store.title_facts().unwrap().contains_key(&gone.id));
    }
    let after = answer(from, P).await.unwrap();
    assert!(!ids(&after).contains(&gone.id.as_str()));
    // Taken back: there again.
    w.store
        .lock()
        .unwrap()
        .clear_taste_mark(P, &gone.id)
        .unwrap();
    assert_eq!(answer(from, P).await.unwrap().page, page.page);
}

#[tokio::test]
async fn a_new_favourite_makes_the_page_ask_again() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched();
    let none = TmdbService::new(None);
    let from = w.from(&none);
    refresh(from, P).await.unwrap();
    assert_eq!(answer(from, P).await.unwrap().stale, None);
    w.watch("tt9009", 8, 0);
    assert_eq!(answer(from, P).await.unwrap().stale, Some(Stale::Taste));
    assert_eq!(refresh(from, P).await.unwrap().stale, None);
    assert_eq!(answer(from, P).await.unwrap().stale, None);
}

/// A title nobody can tell anything about is asked once per refresh, not at every visit.
#[tokio::test]
async fn an_unknown_title_does_not_keep_the_page_stale() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched();
    w.watch("kitsu:1", 8, 1);
    let none = TmdbService::new(None);
    let from = w.from(&none);
    refresh(from, P).await.unwrap();
    assert_eq!(answer(from, P).await.unwrap().stale, None);
}

/// Title pages this device already has are read before asking.
#[tokio::test]
async fn saved_title_pages_are_enough() {
    let w = World::new().await.with_catalogs().await.watched();
    for i in 0..4 {
        let meta = item(&format!("tt900{i}"), "series", &["Crime", "Mystery"], 2015);
        let key = format!("meta|series|tt900{i}|https://gone");
        let store = w.store.lock().unwrap();
        store.cache_put(&key, &meta.to_string()).unwrap();
    }
    let none = TmdbService::new(None);
    let page = refresh(w.from(&none), P).await.unwrap();
    assert_eq!(page.page.known, 4);
    assert_eq!(w.asked("/meta").await, 0);
}

#[tokio::test]
async fn without_add_ons_it_says_so() {
    let mut w = World::new().await;
    w.addons.clear();
    let none = TmdbService::new(None);
    let page = refresh(w.from(&none), P).await.unwrap();
    assert!(page.no_catalogs && !page.offline);
    assert!(starters(w.from(&none), P).await.unwrap().is_empty());
}

// ---- with TMDB --------------------------------------------------------------------------------

impl World {
    async fn tmdb_get(&self, at: &str, body: Value) {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&self.tmdb)
            .await;
    }

    /// TMDB as documented: finds the watched series, recommends two titles after the first one,
    /// and knows their IMDb ids (one has none).
    async fn with_tmdb(self) -> Self {
        for i in 0..4 {
            self.tmdb_get(
                &format!("/find/tt900{i}"),
                json!({ "movie_results": [], "tv_results": [{ "id": 100 + i }] }),
            )
            .await;
        }
        let show = |id: u64, name: &str, date: &str| {
            json!({
                "id": id, "name": name, "original_name": name, "overview": "About it.",
                "poster_path": "/p.jpg", "backdrop_path": "/b.jpg", "media_type": "tv",
                "genre_ids": [80, 9648], "original_language": "de", "first_air_date": date,
                "vote_average": 8.1, "vote_count": 3000, "popularity": 50.0, "adult": false,
                "origin_country": ["DE"]
            })
        };
        self.tmdb_get(
            "/tv/100/recommendations",
            json!({ "page": 1, "total_pages": 1, "total_results": 3, "results": [
                show(900, "Recommended", "2018-03-01"),
                show(901, "Without an IMDb id", "2018-03-01"),
                show(902, "Next century", "2126-01-01"),
            ]}),
        )
        .await;
        for (id, imdb) in [(900, json!("tt0900")), (901, Value::Null)] {
            let body = json!({ "id": id, "imdb_id": imdb });
            self.tmdb_get(&format!("/tv/{id}/external_ids"), body).await;
        }
        // Everything else answers with an empty list.
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "results": [] })))
            .with_priority(9)
            .mount(&self.tmdb)
            .await;
        self
    }
}

#[tokio::test]
async fn tmdbs_recommendations_come_with_their_reason() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched()
        .with_tmdb()
        .await;
    let tmdb = w.service();
    let from = w.from(&tmdb);
    let page = refresh(from, P).await.unwrap();
    let all = ids(&page);
    assert!(all.contains(&"tt0900"), "{all:?}");
    assert!(!all.iter().any(|id| id.starts_with("tmdb:")));
    let found = page.page.best.iter().find(|b| b.meta.id == "tt0900");
    let Reason::Title { id, .. } = &found.expect("among the best").reason else {
        panic!()
    };
    assert_eq!(id, "tt9000", "recommended after that one");
    // Bounded, and nothing about the profile: ids, genres, dates, the language of the answer.
    let requests = w.tmdb.received_requests().await.unwrap();
    assert!(requests.len() < 20, "{}", requests.len());
    for r in &requests {
        assert!(!r.url.as_str().contains("Watched"), "{}", r.url);
    }
    // Kept: asking again right away asks TMDB nothing it already answered.
    let before = requests.len();
    refresh(from, P).await.unwrap();
    assert_eq!(w.tmdb.received_requests().await.unwrap().len(), before);
}

/// "Titles and posters in your language" off means TMDB hears nothing, this included.
#[tokio::test]
async fn with_the_switch_off_tmdb_is_not_asked() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched()
        .with_tmdb()
        .await;
    w.store
        .lock()
        .unwrap()
        .set_setting(keys::UI, r#"{"localizedArt":false}"#)
        .unwrap();
    let tmdb = w.service();
    let page = refresh(w.from(&tmdb), P).await.unwrap();
    assert!(!page.page.rows.is_empty(), "the add-ons are enough");
    assert!(w.tmdb.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn tmdb_down_costs_only_its_part() {
    let w = World::new()
        .await
        .with_catalogs()
        .await
        .with_pages()
        .await
        .watched();
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&w.tmdb)
        .await;
    let tmdb = w.service();
    let page = refresh(w.from(&tmdb), P).await.unwrap();
    assert!(!page.offline && !page.page.rows.is_empty());
}

/// The titles rated for everybody by [`World::rated`].
fn even(id: &str) -> bool {
    let n: u64 = id.trim_start_matches("tt").parse().unwrap();
    n.is_multiple_of(2)
}

impl World {
    /// Every title is found under its own number; even ones are for everybody, odd ones for
    /// adults.
    async fn rated(self) -> Self {
        Mock::given(method("GET"))
            .and(path_regex("^/find/"))
            .respond_with(|req: &Request| {
                let id = req.url.path().trim_start_matches("/find/tt");
                let film = matches!(id.as_bytes(), [b'1' | b'2', b'2', ..]);
                let list = if film { "movie_results" } else { "tv_results" };
                let n: u64 = id.parse().unwrap();
                ResponseTemplate::new(200).set_body_json(json!({ list: [{ "id": n }] }))
            })
            .mount(&self.tmdb)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("(content_ratings|release_dates)$"))
            .respond_with(|req: &Request| {
                let id: u64 = req.url.path().split('/').nth(2).unwrap().parse().unwrap();
                let (series, film) = if id.is_multiple_of(2) {
                    ("TV-Y", "G")
                } else {
                    ("TV-MA", "R")
                };
                ResponseTemplate::new(200).set_body_json(json!({ "results": [{
                    "iso_3166_1": "US", "rating": series,
                    "release_dates": [{ "certification": film, "type": 3 }]
                }]}))
            })
            .mount(&self.tmdb)
            .await;
        self
    }

    /// The titles `who` is shown as marked.
    async fn marked(&self, tmdb: &TmdbService) -> Vec<String> {
        let list = marks(&self.store, tmdb, self.who).await.unwrap();
        let mut ids: Vec<String> = list.into_iter().map(|m| m.meta_id).collect();
        ids.sort();
        ids
    }

    /// `who`'s opinion of a title, of which it is known that it is a crime series.
    fn says(&self, id: &str, opinion: Opinion) {
        let store = self.store.lock().unwrap();
        let facts = Facts {
            genres: vec!["Crime".into(), "Mystery".into()],
            cast: vec!["Somebody".into()],
            year: Some(2015),
            ..Facts::default()
        };
        store.put_title_facts(id, &facts).unwrap();
        let mark = TasteMark {
            meta_id: id.into(),
            meta_type: "series".into(),
            name: format!("Marked {id}"),
            poster: Some(format!("https://img/{id}.jpg")),
            opinion,
            marked_at: 0,
        };
        say(&store, self.who, &mark).unwrap();
    }
}

/// Everything a kids profile gets went through its filter: the suggestions, what they are said
/// to be like, and the titles to pick from.
#[tokio::test]
async fn a_kids_profile_only_sees_titles_for_children() {
    let mut w = World::new().await.with_catalogs().await.with_pages().await;
    let kid = {
        let store = w.store.lock().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        store.set_account_kids(kid, true).unwrap();
        kid
    };
    w.who = kid;
    let w = w.watched();
    let w = w.rated().await;
    let tmdb = w.service();
    let from = w.from(&tmdb);
    let page = refresh(from, kid).await.unwrap();
    assert_eq!((page.kids, page.blocked), (true, None));
    assert_eq!(
        page.page.known, 2,
        "two of the four series are for children"
    );
    assert!(!ids(&page).is_empty());
    for id in ids(&page) {
        assert!(even(id), "{id}");
    }
    for b in &page.page.best {
        if let Reason::Title { id, .. } = &b.reason {
            assert!(even(id), "{id} isn't for children, and a reason names it");
        }
    }
    let picks = starters(from, kid).await.unwrap();
    assert!(!picks.is_empty() && picks.iter().all(|m| even(&m.id)));

    // No TMDB: nothing at all, and why.
    let none = TmdbService::new(None);
    let page = refresh(w.from(&none), kid).await.unwrap();
    assert_eq!(page.blocked, Some("no_tmdb"));
    assert!(ids(&page).is_empty());
    assert!(starters(w.from(&none), kid).await.unwrap().is_empty());

    // What was gathered for the kids profile isn't what it gets once the mark is off.
    w.store
        .lock()
        .unwrap()
        .set_account_kids(kid, false)
        .unwrap();
    assert_eq!(answer(from, kid).await.unwrap().stale, Some(Stale::Never));
}

/// What a profile said about titles goes through the filter too: it may have said it before it
/// was a kids profile, or have it from a backup.
#[tokio::test]
async fn a_kids_profile_is_not_shown_the_marks_it_may_not_see() {
    let w = World::new().await.rated().await;
    // Kitsu's ids have no rating TMDB could tell.
    for id in ["tt9100", "tt9101", "kitsu:7"] {
        w.says(id, Opinion::Like);
    }
    w.says("tt9102", Opinion::NotInterested);
    w.says("tt9103", Opinion::NotInterested);
    let tmdb = w.service();
    let all = ["kitsu:7", "tt9100", "tt9101", "tt9102", "tt9103"];
    // The main profile is never a kids one; the same marks on one that is.
    assert_eq!(w.marked(&tmdb).await, all, "an adult's are all there");
    let kid = {
        let store = w.store.lock().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        for m in store.taste_marks(P).unwrap() {
            store.set_taste_mark(kid, &m).unwrap();
        }
        store.set_account_kids(kid, true).unwrap();
        kid
    };
    let w = World { who: kid, ..w };
    assert_eq!(w.marked(&tmdb).await, ["tt9100", "tt9102"]);
    // Nobody to ask for a rating: none, like every other list of a kids profile.
    assert!(w.marked(&TmdbService::new(None)).await.is_empty());
    // Only hidden, never lost: the taste and the backup read them all.
    assert_eq!(w.store.lock().unwrap().taste_marks(kid).unwrap().len(), 5);
}

/// A kids profile's page goes by what it may see, and by nothing else: a title hidden from it
/// neither counts nor is named in a reason, and is never suggested. The mark off, all count.
#[tokio::test]
async fn a_hidden_title_is_never_a_reason() {
    let mut w = World::new().await.with_catalogs().await.rated().await;
    let kid = {
        let store = w.store.lock().unwrap();
        store.create_profile("Kid", "#fff", None).unwrap().id
    };
    w.who = kid;
    let liked = ["tt9100", "tt9101", "tt9102", "tt9103", "tt9104", "tt9105"];
    for id in liked {
        w.says(id, Opinion::Like);
    }
    let tmdb = w.service();
    let from = w.from(&tmdb);
    assert_eq!(refresh(from, kid).await.unwrap().page.known, 6);

    w.store.lock().unwrap().set_account_kids(kid, true).unwrap();
    let page = refresh(from, kid).await.unwrap();
    assert_eq!(page.page.known, 3, "the three it may see");
    let best = page.page.best.iter().map(|b| &b.reason);
    let reasons: Vec<&Reason> = best
        .chain(page.page.rows.iter().map(|r| &r.reason))
        .collect();
    assert!(!reasons.is_empty());
    for reason in &reasons {
        let named: Vec<&str> = match reason {
            Reason::Title { id, .. } => vec![id],
            Reason::Person { titles, .. } => titles.iter().map(|t| t.id.as_str()).collect(),
            _ => vec![],
        };
        assert!(named.iter().all(|id| even(id)), "{reason:?}");
        if let Reason::Genre { count, .. } | Reason::Origin { count, .. } = reason {
            assert!(*count <= 3, "{reason:?}");
        }
    }

    // What it may see and turned down is off its page at once, as for anyone.
    let gone = page.page.best[0].meta.id.clone();
    w.says(&gone, Opinion::NotInterested);
    assert!(!ids(&answer(from, kid).await.unwrap()).contains(&gone.as_str()));

    let store = &w.store;
    store.lock().unwrap().set_account_kids(kid, false).unwrap();
    let page = answer(from, kid).await.unwrap();
    assert_eq!((page.kids, page.page.known), (false, 6));
}

/// The kids mark comes off by sync while TMDB is still telling a rating: the page is all of one
/// kind, never what is known filtered and what is suggested not, under the kids label.
#[tokio::test]
async fn a_kids_mark_that_changes_halfway_makes_the_page_again() {
    let mut w = World::new().await.with_catalogs().await.rated().await;
    let kid = {
        let store = w.store.lock().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        store.set_account_kids(kid, true).unwrap();
        kid
    };
    w.who = kid;
    for id in ["tt9100", "tt9101", "tt9102", "tt9104"] {
        w.says(id, Opinion::Like);
    }
    let tmdb = w.service();
    let from = w.from(&tmdb);
    assert!(!ids(&refresh(from, kid).await.unwrap()).is_empty());

    // One more title, whose rating takes a while to come.
    w.says("tt9106", Opinion::Like);
    let slow = ResponseTemplate::new(200)
        .set_body_json(json!({ "tv_results": [{ "id": 9106 }] }))
        .set_delay(Duration::from_millis(400));
    Mock::given(path("/find/tt9106"))
        .respond_with(slow)
        .with_priority(1)
        .mount(&w.tmdb)
        .await;
    let (page, ()) = tokio::join!(answer(from, kid), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        w.store
            .lock()
            .unwrap()
            .set_account_kids(kid, false)
            .unwrap();
    });
    let page = page.unwrap();
    assert!(!page.kids, "the adult's page, and it says so");
    assert_eq!(
        page.page.known, 5,
        "by all it said, not by what a kid may see"
    );
    assert_eq!(page, answer(from, kid).await.unwrap());
}

// ---- the titles to pick from ------------------------------------------------------------------

#[tokio::test]
async fn picking_a_few_titles_is_enough_to_start() {
    let w = World::new().await.with_catalogs().await;
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let page = refresh(from, P).await.unwrap();
    assert_eq!(page.page.knows, Knows::Cold);
    assert_eq!(w.asked("/catalog").await, 0, "nothing to look for yet");
    let picks = starters(from, P).await.unwrap();
    assert!(picks.len() >= 12);
    let asked = w.asked("/catalog").await;
    starters(from, P).await.unwrap();
    assert_eq!(w.asked("/catalog").await, asked, "kept for a week");

    let crime: Vec<_> = picks
        .iter()
        .filter(|m| m.genres.contains(&"Crime".to_owned()))
        .take(3)
        .collect();
    for m in &crime {
        let store = w.store.lock().unwrap();
        let mark = TasteMark {
            meta_id: m.id.clone(),
            meta_type: m.kind.clone(),
            name: m.name.clone(),
            poster: m.poster.clone(),
            opinion: Opinion::Like,
            marked_at: 0,
        };
        say(&store, P, &mark).unwrap();
    }
    let page = refresh(from, P).await.unwrap();
    assert_eq!((page.page.knows, page.page.known), (Knows::Thin, 3));
    assert_eq!(w.asked("/meta").await, 0, "what the card said was enough");
    let Reason::Title { how, .. } = &page.page.best[0].reason else {
        panic!()
    };
    assert_eq!(*how, How::Liked);
    for m in crime {
        assert!(!ids(&page).contains(&m.id.as_str()), "picked already");
    }
}

#[tokio::test]
async fn a_catalog_full_of_known_titles_is_followed_by_its_next_page() {
    let w = World::new().await.with_catalogs().await.with_pages().await;
    let w = w.watched();
    {
        let store = w.store.lock().unwrap();
        for i in 0..15 {
            store
                .add_to_library(P, &format!("tt11{i:02}"), "series", "Kept", None)
                .unwrap();
        }
    }
    let none = TmdbService::new(None);
    refresh(w.from(&none), P).await.unwrap();
    let all = w.addon.received_requests().await.unwrap();
    let next: Vec<_> = all
        .iter()
        .filter(|r| r.url.path().contains("skip=20"))
        .collect();
    assert_eq!(next.len(), 1, "one more page, of the one that needs it");
}

#[test]
fn the_plan_is_bounded_and_speaks_the_add_ons_language() {
    let catalog = |kind: &str, genres: &[&str], required: bool| DiscoverCatalog {
        transport_url: "https://a".into(),
        addon_name: "A".into(),
        kind: kind.into(),
        id: "x".into(),
        name: "X".into(),
        genres: genres.iter().map(|g| (*g).to_owned()).collect(),
        genre_required: required,
        paged: true,
    };
    let catalogs = [
        catalog("series", &["Comédia", "Ficção científica"], true),
        catalog("movie", &["Sci-Fi & Fantasy"], false),
        catalog("series", &[], false),
    ];
    let facts = Facts {
        genres: vec!["Sci-Fi".into()],
        ..Facts::default()
    };
    let history = [TitleHistory {
        id: "a".into(),
        kind: "series".into(),
        seen: vec![("a:1:1".into(), now()), ("a:1:2".into(), now())],
        ..TitleHistory::default()
    }];
    let taste = Taste::read(&taste::weigh(&history, |_| Some(&facts), now()));
    let asks = plan(&taste, &catalogs, false, 10);
    let genre = |a: &Ask| a.genre.clone().unwrap_or_default();
    assert_eq!(
        asks.iter()
            .map(|a| (a.catalog, genre(a)))
            .collect::<Vec<_>>(),
        [
            (2, String::new()),
            (1, String::new()),
            (0, "Ficção científica".into()),
            (1, "Sci-Fi & Fantasy".into()),
        ]
    );
    assert_eq!(plan(&taste, &catalogs, false, 2).len(), 2);
    assert!(plan(&taste, &[], false, 10).is_empty());
}

/// TMDB's documented parameters for the lists by genre, decade and language.
#[tokio::test]
async fn tmdbs_lists_are_asked_by_genre_decade_and_language() {
    let w = World::new().await;
    Mock::given(path("/discover/movie"))
        .and(query_param("with_genres", "27"))
        .and(query_param("primary_release_date.gte", "2010-01-01"))
        .and(query_param("primary_release_date.lte", "2019-12-31"))
        .and(query_param("with_original_language", "ko"))
        .and(query_param("include_adult", "false"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "results": [
                { "id": 396535, "title": "Train to Busan", "release_date": "2016-07-20",
                  "genre_ids": [28, 27, 53], "original_language": "ko", "vote_count": 7000 },
                { "id": "broken" }
            ]})),
        )
        .mount(&w.tmdb)
        .await;
    let mix = Mix {
        kind: "movie".into(),
        genres: vec![27],
        decade: Some(2010),
        language: Some("ko".into()),
    };
    let tmdb = w.service();
    let list = tmdb.mixed(&w.store, &mix).await.unwrap();
    assert_eq!(list.len(), 1, "a broken entry costs only itself");
    let c = suggested("movie", &list[0], None, now()).unwrap();
    assert_eq!(c.facts.genres, ["Action", "Horror", "Thriller"]);
    assert_eq!(
        (c.facts.year, c.facts.origin.as_deref()),
        (Some(2016), Some("ko"))
    );
}
