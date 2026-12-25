use super::*;
use crate::store::SEEDED_PROFILE;

fn item(kind: &str, id: &str, tmdb_id: Option<&str>) -> TitleRef {
    TitleRef::new(kind, id, tmdb_id)
}

fn title(kind: &str, id: &str) -> TitleRef {
    TitleRef::new(kind, id, None)
}

/// Giving up on TMDB lasts a rest, not the whole run: a phone that opened offline (or lost
/// Wi-Fi for a moment while six requests were out) gets localized titles back by itself.
#[test]
fn giving_up_on_tmdb_lasts_a_rest_not_the_whole_run() {
    let t0 = Instant::now();
    let mut b = Breaker::default();
    assert!(b.allows(t0));
    for n in 1..GIVE_UP_AFTER {
        assert!(!b.failed(t0, REST), "{n}");
        assert!(b.allows(t0));
    }
    assert!(b.failed(t0, REST), "gives up (and says so) once");
    assert!(!b.allows(t0));
    assert!(!b.allows(t0 + REST - Duration::from_secs(1)));
    // A request still in flight failing meanwhile doesn't log again, nor cuts the rest short.
    assert!(!b.failed(t0, OFFLINE_REST));
    assert!(!b.allows(t0 + REST - Duration::from_secs(1)));
    let later = t0 + REST * 2;
    assert!(b.allows(later), "tried again after the rest");
    // One more failure right away is enough to rest again.
    b.failed(later, REST);
    assert!(!b.allows(later));
    // A success forgets the failures.
    let after = later + REST * 2;
    assert!(b.allows(after));
    b.succeeded();
    for _ in 1..GIVE_UP_AFTER {
        b.failed(after, REST);
    }
    assert!(b.allows(after));
}

/// A phone that opens while Wi-Fi is still connecting fails at once and is back in seconds: a
/// kids profile isn't left with nothing for minutes. A TMDB that refuses, or that only lets
/// requests run out of time (a network that blocks it), gets the whole rest: every screen would
/// wait for it again and again.
#[tokio::test]
async fn without_internet_tmdb_rests_only_for_a_moment() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(found(serde_json::json!({})).set_delay(Duration::from_secs(20)))
        .mount(&server)
        .await;
    let url = "https://api.themoviedb.org/3/x";
    let client = reqwest::Client::new();
    let offline = async || Error::http(url, client.get("nowhere").send().await.unwrap_err());
    let slow = client
        .get(server.uri())
        .timeout(Duration::from_millis(50))
        .send();
    let slow = Error::http(url, slow.await.unwrap_err());
    let rests = |failures: Vec<Error>| {
        let service = TmdbService::new(None);
        for e in failures {
            service.tally::<u32>(Err(e));
        }
        assert!(!service.allows(), "rests at first");
        let breaker = service.breaker.lock().unwrap();
        let soon = Instant::now() + OFFLINE_REST;
        !breaker.allows(soon)
    };
    let mut failures = Vec::new();
    for _ in 0..GIVE_UP_AFTER {
        failures.push(offline().await);
    }
    assert!(!rests(failures), "asked again in a moment");
    for last in [slow, Error::Status(url.into(), 503)] {
        let mut failures = vec![last];
        for _ in 1..GIVE_UP_AFTER {
            failures.insert(0, offline().await);
        }
        assert!(rests(failures), "the whole rest");
    }
}

/// Where TMDB's id comes from without asking the network, in order: what the add-on sent, a
/// `tmdb:` id, then an earlier lookup (`0` = TMDB doesn't know the title).
#[test]
fn the_tmdb_id_is_found_without_the_network_when_possible() {
    let s = Store::open_in_memory().unwrap();
    // Not a movie or a series: nothing to look up.
    assert_eq!(known_id(&s, &item("channel", "tt1", Some("5"))), Some(None));
    assert_eq!(
        known_id(&s, &item("movie", "tt1", Some(" 603 "))),
        Some(Some(603))
    );
    assert_eq!(
        known_id(&s, &item("series", "tt1", Some("1399"))),
        Some(Some(1399))
    );
    // Stremio's `tv` is live channels.
    assert_eq!(known_id(&s, &item("tv", "tt1", Some("1399"))), Some(None));
    // An id the add-on sent that isn't a number is ignored.
    assert_eq!(known_id(&s, &item("movie", "tt1", Some("abc"))), None);
    assert_eq!(
        known_id(&s, &item("series", "tmdb:1399:1:2", None)),
        Some(Some(1399))
    );
    assert_eq!(known_id(&s, &item("movie", "tmdb:oops", None)), Some(None));
    // Never looked up: needs the network.
    assert_eq!(known_id(&s, &item("movie", "tt2", None)), None);
    s.cache_put("tmdbid|movie|tt2", "550").unwrap();
    assert_eq!(known_id(&s, &item("movie", "tt2", None)), Some(Some(550)));
    s.cache_put("tmdbid|movie|tt3", "0").unwrap();
    assert_eq!(known_id(&s, &item("movie", "tt3", None)), Some(None));
    s.cache_put("tmdbid|movie|tt4", "junk").unwrap();
    assert_eq!(
        known_id(&s, &item("movie", "tt4", None)),
        None,
        "asked again"
    );
    // The lookup is remembered per type: the same id as a series is another title.
    assert_eq!(known_id(&s, &item("series", "tt2", None)), None);
}

/// Answers are cached by TMDB's own id and the language, never by the add-on's id.
#[test]
fn answers_are_keyed_by_tmdb_id_and_language() {
    assert_eq!(
        answer_key("pt-BR", "movie", 603).as_deref(),
        Some("tmdb2|pt-BR|movie|603")
    );
    assert_eq!(
        answer_key("de", "series", 1399).as_deref(),
        Some("tmdb2|de|tv|1399")
    );
    assert_eq!(answer_key("de", "tv", 1399), None, "live channels");
    assert_eq!(answer_key("de", "channel", 1), None);
    assert_eq!(id_key(&item("movie", "tt1", None)), "tmdbid|movie|tt1");

    let s = Store::open_in_memory().unwrap();
    assert_eq!(cached_answer(&s, "pt-BR", "movie", 603), None);
    s.cache_put("tmdb2|pt-BR|movie|603", "not json").unwrap();
    assert_eq!(
        cached_answer(&s, "pt-BR", "movie", 603),
        None,
        "unreadable: ask again"
    );
    let answer = Localized::default();
    s.cache_put(
        "tmdb2|pt-BR|movie|603",
        &serde_json::to_string(&answer).unwrap(),
    )
    .unwrap();
    assert_eq!(
        cached_answer(&s, "pt-BR", "movie", 603),
        Some((answer, true))
    );
    assert_eq!(cached_answer(&s, "es", "movie", 603), None, "per language");
}

/// As if everything kept had been asked `secs` ago.
fn age(store: &Mutex<Store>, secs: i64) {
    let store = store.lock().unwrap();
    let sql = "UPDATE cache SET fetched_at = fetched_at - ?1";
    store.conn.execute(sql, [secs]).unwrap();
}

const DAY: i64 = 24 * 3600;

/// A new release gets its title, synopsis and poster in a language days after it shows up in the
/// catalogs: what is still missing is asked for again, soon while there is nothing at all. A
/// missing name or logo alone is common and says nothing.
#[test]
fn a_title_still_without_its_translation_is_asked_again_soon() {
    let some = || Some("x".to_owned());
    let full = Localized {
        name: None,
        description: some(),
        poster: some(),
        logo: None,
    };
    let no_poster = Localized {
        name: some(),
        poster: None,
        ..full.clone()
    };
    let no_synopsis = Localized {
        description: None,
        ..full.clone()
    };
    let only_a_logo = Localized {
        logo: some(),
        ..Localized::default()
    };
    for (answer, days) in [
        (Localized::default(), 2),
        (only_a_logo, 2),
        (no_poster, 7),
        (no_synopsis, 7),
        (full, 30),
    ] {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let json = serde_json::to_string(&answer).unwrap();
        put(&store, "tmdb2|pt-BR|movie|603", &json);
        let kept = || cached_answer(&store.lock().unwrap(), "pt-BR", "movie", 603);
        age(&store, days * DAY - 60);
        assert_eq!(kept(), Some((answer.clone(), true)), "{answer:?}");
        age(&store, 120);
        let old = (days < 30).then(|| (answer.clone(), false));
        assert_eq!(kept(), old, "{answer:?}");
    }
}

/// A title asked for again keeps what it had while TMDB can't answer: failing, resting or
/// offline never turns it back to the add-on's language.
#[tokio::test]
async fn an_old_answer_serves_while_tmdb_cannot_refresh_it() {
    let server = MockServer::start().await;
    let answer = serde_json::json!({ "translations": { "translations": [
        { "iso_639_1": "pt", "iso_3166_1": "BR", "data": { "title": "Matrix" } },
    ]}});
    Mock::given(path("/movie/603"))
        .respond_with(found(answer))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let matrix = [item("movie", "tt0133093", Some("603"))];
    let first = service.localize(&store, &matrix, "pt-BR").await;
    assert_eq!(first[0].as_ref().unwrap().name.as_deref(), Some("Matrix"));
    age(&store, 8 * DAY);
    for _ in 0..GIVE_UP_AFTER {
        assert_eq!(service.localize(&store, &matrix, "pt-BR").await, first);
    }
    let asked = server.received_requests().await.unwrap().len();
    assert_eq!(asked, 1 + GIVE_UP_AFTER as usize, "each time tried anew");
    assert!(!service.allows());
    assert_eq!(service.localize(&store, &matrix, "pt-BR").await, first);
    assert_eq!(server.received_requests().await.unwrap().len(), asked);
    // Past the month nothing of TMDB's is shown any more.
    age(&store, 30 * DAY);
    assert_eq!(service.localize(&store, &matrix, "pt-BR").await, [None]);
}

/// The answers of a call come together, and the cards hold their art for them: one kept too long
/// that TMDB is slow to refresh doesn't leave them all in the add-on's language meanwhile.
#[tokio::test]
async fn an_old_answer_does_not_wait_for_a_slow_tmdb() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(found(serde_json::json!({})).set_delay(Duration::from_secs(20)))
        .mount(&server)
        .await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let old = Localized {
        name: Some("Matrix".into()),
        ..Localized::default()
    };
    let json = serde_json::to_string(&old).unwrap();
    put(&store, "tmdb2|pt-BR|movie|603", &json);
    age(&store, 8 * DAY);
    let matrix = [item("movie", "tt0133093", Some("603"))];
    let asked = service.localize(&store, &matrix, "pt-BR");
    let answers = rt::timeout(OLD_ANSWER_WAIT * 3, asked).await;
    assert_eq!(answers, Ok(vec![Some(old)]));
    assert_eq!(server.received_requests().await.unwrap().len(), 1, "tried");
}

/// Only the service failing counts towards giving up (network, refused token, server
/// errors); an id TMDB doesn't have (404, 422) is that title's answer, and a success starts
/// the count again.
#[test]
fn only_service_failures_count_towards_giving_up() {
    let service = TmdbService::new(None);
    let down = || Error::Status("https://api.themoviedb.org/3/x".into(), 503);
    assert_eq!(service.tally::<u32>(Err(down())), None);
    assert_eq!(
        service.tally::<u32>(Err(Error::Invalid("offline".into()))),
        None
    );
    assert_eq!(service.failures(), 2);
    for missing in [404, 422] {
        let e = Error::Status("https://api.themoviedb.org/3/x".into(), missing);
        assert_eq!(service.tally::<u32>(Err(e)), Some(0), "{missing}");
    }
    assert_eq!(
        service.failures(),
        2,
        "a missing title isn't the service failing"
    );
    assert_eq!(service.tally(Ok(7u32)), Some(7));
    assert_eq!(service.failures(), 0);
    for _ in 0..GIVE_UP_AFTER {
        service.tally::<u32>(Err(down()));
    }
    assert!(!service.allows());
}

/// An add-on sending `moviedb_id: 0` hasn't told us anything: the IMDb id is looked up as if
/// it had sent nothing, instead of every such title sharing id 0's empty answer.
#[test]
fn a_tmdb_id_of_zero_is_no_id() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(known_id(&s, &item("movie", "tt1", Some("0"))), None);
    assert_eq!(known_id(&s, &item("movie", "tt1", Some(" 0 "))), None);
    assert_eq!(known_id(&s, &item("series", "tmdb:0", None)), Some(None));
}

/// An anime add-on's own id can't be looked up: said without asking, or that "answer" would
/// count as TMDB working again while it is down.
#[test]
fn an_id_that_cannot_be_looked_up_is_settled_here() {
    let s = Store::open_in_memory().unwrap();
    for id in ["kitsu:1", "mal:21:1", "ttabc", "t", ""] {
        assert_eq!(known_id(&s, &item("series", id, None)), Some(None), "{id}");
    }
    assert_eq!(known_id(&s, &item("series", "tt0903747", None)), None);
    assert_eq!(
        known_id(&s, &item("series", "kitsu:1", Some("30"))),
        Some(Some(30))
    );
}

/// "TMDB doesn't know this IMDb id" is remembered a while, not for the cache's month: new
/// releases get their IMDb link on TMDB days after they show up in the catalogs.
#[test]
fn a_title_tmdb_did_not_know_is_looked_up_again_later() {
    assert_eq!(
        id_from_cache("550", MAX_AGE),
        Some(Some(550)),
        "ids never change"
    );
    assert_eq!(id_from_cache("0", 60), Some(None));
    assert_eq!(id_from_cache("0", UNKNOWN_MAX_AGE), Some(None));
    assert_eq!(id_from_cache("0", UNKNOWN_MAX_AGE + 1), None, "asked again");
    assert_eq!(id_from_cache("junk", 0), None);
}

/// Without a token nothing is localized and nothing is asked: the cards keep the add-on's
/// names until a build has one.
#[tokio::test]
async fn without_a_token_nothing_is_asked() {
    let service = TmdbService::new(None);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    assert!(!service.available());
    let items = [item("movie", "tt1", Some("603"))];
    assert_eq!(service.localize(&store, &items, "pt-BR").await, [None]);
    assert_eq!(service.trailers(&store, &items[0], "pt-BR").await, None);
    assert!(
        service
            .person(&store, 1, "Keanu Reeves", None, &items[0], "pt-BR")
            .await
            .is_none()
    );
}

fn kid_store() -> (Mutex<Store>, i64) {
    let store = Store::open_in_memory().unwrap();
    let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
    store.set_account_kids(kid, true).unwrap();
    (Mutex::new(store), kid)
}

/// Anyone but a kids profile sees everything, and nothing is asked.
#[tokio::test]
async fn only_a_kids_profile_is_filtered() {
    let service = TmdbService::new(None);
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let adult = store.lock().unwrap().profiles().unwrap()[0].id;
    assert_eq!(
        service
            .kids_allowed(&store, adult, &[title("movie", "tt1")])
            .await,
        None
    );
    assert_eq!(
        service.kids_status(&store, adult),
        KidsStatus {
            kids: false,
            blocked: None
        }
    );
    let kept = service
        .kids_keep(&store, adult, vec![1, 2], |_| title("movie", "tt1"))
        .await;
    assert_eq!(kept, [1, 2]);
}

/// Without TMDB a kids profile sees nothing, and is told why.
#[tokio::test]
async fn without_tmdb_a_kids_profile_sees_nothing() {
    let service = TmdbService::new(None);
    let (store, kid) = kid_store();
    assert_eq!(
        service.kids_status(&store, kid).blocked,
        Some(KidsBlock::NoTmdb)
    );
    assert_eq!(
        service
            .kids_allowed(
                &store,
                kid,
                &[title("movie", "tt1"), title("series", "tt2")]
            )
            .await,
        Some(vec![false, false])
    );
    assert_eq!(
        service.check_kids_title(&store, kid, "movie", "tt1").await,
        Err("kids_blocked")
    );
}

/// Known ratings decide without the network; an episode is judged by its series.
#[tokio::test]
async fn cached_ratings_decide_in_the_app_languages_country() {
    let http = reqwest::Client::new();
    let service =
        TmdbService::new(Tmdb::new(http, "token").map(|t| t.with_base("http://127.0.0.1:9")));
    let (store, kid) = kid_store();
    {
        let st = store.lock().unwrap();
        st.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
        st.cache_put("tmdbid|series|tt2", "22").unwrap();
        let rated = |pairs: &[(&str, &str)]| {
            let mut r = Ratings::default();
            for (c, v) in pairs {
                r.0.entry((*c).into()).or_default().push((*v).into());
            }
            serde_json::to_string(&r).unwrap()
        };
        st.cache_put("ratings|movie|11", &rated(&[("BR", "L")]))
            .unwrap();
        st.cache_put("ratings|tv|22", &rated(&[("BR", "16")]))
            .unwrap();
    }
    let items = [
        TitleRef {
            tmdb_id: Some("11".into()),
            ..title("movie", "tt1")
        },
        title("series", "tt2:1:3"),
        title("channel", "x"),
    ];
    assert_eq!(
        service.kids_allowed(&store, kid, &items).await,
        Some(vec![true, false, false])
    );
    // Off in Settings: nothing, and said so.
    store
        .lock()
        .unwrap()
        .set_setting(keys::UI, r#"{"localizedArt":false}"#)
        .unwrap();
    assert_eq!(
        service.kids_status(&store, kid).blocked,
        Some(KidsBlock::Off)
    );
    assert_eq!(
        service.kids_allowed(&store, kid, &items).await,
        Some(vec![false; 3])
    );
}

/// A network that blocks TMDB often says nothing at all, and a kids profile's list doesn't wait
/// for its requests to run out of time: the profile is told why it is empty all the same, and
/// TMDB is asked again in a moment. A list with something to show takes nothing from the others.
#[tokio::test]
async fn a_silent_tmdb_is_why_a_kids_list_is_empty() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(found(serde_json::json!({})).set_delay(Duration::from_secs(20)))
        .mount(&server)
        .await;
    let (store, kid) = kid_store();
    put(&store, "ratings|movie|1", r#"{"US":["G"]}"#);
    let titles = |ids: std::ops::Range<u32>| -> Vec<TitleRef> {
        ids.map(|i| item("movie", &format!("tt{i}"), Some(&i.to_string())))
            .collect()
    };
    let (known, unknown) = (titles(1..10), titles(2..10));
    let (service, other) = (tmdb_at(&server).await, tmdb_at(&server).await);
    let (some, none) = tokio::join!(
        service.kids_allowed(&store, kid, &known),
        other.kids_allowed(&store, kid, &unknown),
    );
    assert_eq!(some.unwrap().iter().filter(|ok| **ok).count(), 1);
    assert_eq!(service.kids_status(&store, kid).blocked, None);
    assert_eq!(none, Some(vec![false; unknown.len()]));
    let blocked = other.kids_status(&store, kid).blocked;
    assert_eq!(blocked, Some(KidsBlock::Resting));
    let soon = Instant::now() + OFFLINE_REST;
    assert!(other.breaker.lock().unwrap().allows(soon));
}

/// Many lists ask at once as a kids home opens, and share one line: those whose turn didn't come
/// in time say nothing about a TMDB that was answering the others.
#[tokio::test]
async fn a_busy_tmdb_is_not_a_silent_one() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(found(serde_json::json!({})).set_delay(Duration::from_millis(1500)))
        .mount(&server)
        .await;
    let (store, kid) = kid_store();
    let service = tmdb_at(&server).await;
    let lists: Vec<Vec<TitleRef>> = (0..6)
        .map(|list| {
            let ids = (1..=PARALLEL).map(|i| list * 10 + i);
            ids.map(|i| item("movie", &format!("tt{i}"), Some(&i.to_string())))
                .collect()
        })
        .collect();
    let asked = lists.iter().map(|l| service.kids_allowed(&store, kid, l));
    futures::future::join_all(asked).await;
    assert_eq!(service.kids_status(&store, kid).blocked, None);
}

// ---- how well known the titles of a search are ---------------------------------------------

use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn tmdb_at(server: &MockServer) -> TmdbService {
    let tmdb = Tmdb::new(reqwest::Client::new(), "token").unwrap();
    TmdbService::new(Some(tmdb.with_base(&server.uri())))
}

fn found(body: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

/// TMDB gets the title's code and the language, and the answer (popularity, the translated and
/// the original name) is kept: the next letter typed asks nothing.
#[tokio::test]
async fn a_searchs_titles_are_asked_once_by_their_code() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/find/tt6468322"))
        .and(query_param("language", "pt-BR"))
        .respond_with(found(serde_json::json!({"movie_results": [], "tv_results": [
            {"id": 71446, "name": "La Casa de Papel", "original_name": "La casa de papel", "popularity": 60.5}
        ]})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/movie/603"))
        .respond_with(found(serde_json::json!(
            {"id": 603, "title": "Matrix", "original_title": "The Matrix", "popularity": null}
        )))
        .expect(1)
        .mount(&server)
        .await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    store
        .lock()
        .unwrap()
        .set_setting(keys::LANGUAGE, "pt-BR")
        .unwrap();
    let items = [title("series", "tt6468322"), title("movie", "tmdb:603")];
    for _ in 0..2 {
        let known = service.renown(&store, SEEDED_PROFILE, &items).await;
        let of = |t: &TitleRef| known[&(t.kind.clone(), t.id.clone())].clone();
        assert_eq!(of(&items[0]).popularity, 60.5);
        assert_eq!(
            of(&items[0]).names,
            ["La Casa de Papel", "La casa de papel"]
        );
        assert_eq!(
            of(&items[1]).popularity,
            0.0,
            "an odd field costs only itself"
        );
        assert_eq!(of(&items[1]).names, ["Matrix", "The Matrix"]);
    }
    // The localized titles find the id without looking it up again.
    assert_eq!(
        known_id(&store.lock().unwrap(), &items[0]),
        Some(Some(71446))
    );
    // Only codes and the language left the device.
    for r in server.received_requests().await.unwrap() {
        let sent: Vec<String> = r.url.query_pairs().map(|(k, _)| k.into_owned()).collect();
        assert!(!sent.iter().any(|k| k == "query"), "{}", r.url);
    }
}

/// With "Titles and posters in your language" off, or no token, TMDB hears nothing.
#[tokio::test]
async fn a_search_asks_tmdb_only_with_its_switch_on() {
    let server = MockServer::start().await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    store
        .lock()
        .unwrap()
        .set_setting(keys::UI, r#"{"localizedArt":false}"#)
        .unwrap();
    let items = [title("movie", "tt1")];
    assert!(
        service
            .renown(&store, SEEDED_PROFILE, &items)
            .await
            .is_empty()
    );
    assert!(server.received_requests().await.unwrap().is_empty());
    assert!(
        TmdbService::new(None)
            .renown(&store, SEEDED_PROFILE, &items)
            .await
            .is_empty()
    );
}

/// A TMDB that doesn't answer costs a search its short limit, a few times in a row at most;
/// then it isn't asked for a while. The localized titles, which can wait longer, still are.
#[tokio::test]
async fn a_slow_tmdb_never_holds_a_search() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(found(serde_json::json!({})).set_delay(Duration::from_secs(20)))
        .mount(&server)
        .await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let items = [title("movie", "tt1"), title("series", "tt2")];
    let started = std::time::Instant::now();
    for _ in 0..GIVE_UP_AFTER {
        assert!(
            service
                .renown(&store, SEEDED_PROFILE, &items)
                .await
                .is_empty()
        );
    }
    let waited = started.elapsed();
    assert!(waited < RENOWN_DEADLINE * (GIVE_UP_AFTER + 2), "{waited:?}");
    let asked = server.received_requests().await.unwrap().len();
    let started = std::time::Instant::now();
    assert!(
        service
            .renown(&store, SEEDED_PROFILE, &items)
            .await
            .is_empty()
    );
    assert!(
        started.elapsed() < RENOWN_DEADLINE / 2,
        "not waited for any more"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), asked);
    assert!(service.allows(), "TMDB itself isn't given up on");
}

/// A title opened while a wall of cards is being translated waits for the ones already asked,
/// not for all of them: first come, first served.
#[tokio::test]
async fn one_request_does_not_wait_behind_a_batch_of_cards() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(found(serde_json::json!({})).set_delay(Duration::from_millis(40)))
        .mount(&server)
        .await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let cards: Vec<TitleRef> = (1..=40)
        .map(|i| item("movie", &format!("tt{i}"), Some(&i.to_string())))
        .collect();
    let opened = item("movie", "tt999", Some("999"));
    let (cards, trailers) = tokio::join!(service.localize(&store, &cards, "pt-BR"), async {
        tokio::time::sleep(Duration::from_millis(15)).await;
        service.trailers(&store, &opened, "pt-BR").await
    });
    assert!(cards.iter().all(Option::is_some) && trailers.is_some());
    let asked = server.received_requests().await.unwrap();
    let place = asked
        .iter()
        .position(|r| r.url.path().starts_with("/movie/999"))
        .unwrap();
    assert!(place <= 2 * PARALLEL, "asked after {place} others");
}

/// Half a picture would put the wrong title first: with less than half of the answers the
/// search goes on without TMDB. What did arrive is kept for the next time.
#[tokio::test]
async fn too_few_answers_count_as_none() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/find/tt1"))
        .respond_with(found(
            serde_json::json!({"movie_results": [{"id": 1, "popularity": 3.0}]}),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let service = tmdb_at(&server).await;
    let store = Mutex::new(Store::open_in_memory().unwrap());
    let three = [
        title("movie", "tt1"),
        title("movie", "tt2"),
        title("movie", "tt3"),
    ];
    assert!(
        service
            .renown(&store, SEEDED_PROFILE, &three)
            .await
            .is_empty()
    );
    assert_eq!(
        service
            .renown(&store, SEEDED_PROFILE, &three[..1])
            .await
            .len(),
        1
    );
}

/// Who is in a title, against a server that answers as TMDB's documentation shows
/// (developer.themoviedb.org: movie credits, series aggregate credits, season details).
mod cast {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn service(server: &MockServer) -> TmdbService {
        let tmdb = Tmdb::new(reqwest::Client::new(), "token");
        TmdbService::new(tmdb.map(|t| t.with_base(&server.uri())))
    }

    fn memory() -> Mutex<Store> {
        Mutex::new(Store::open_in_memory().unwrap())
    }

    async fn answers(server: &MockServer, at: &str, body: serde_json::Value, times: u64) {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .expect(times)
            .mount(server)
            .await;
    }

    fn names(list: &[CastMember]) -> Vec<&str> {
        list.iter().map(|m| m.name.as_str()).collect()
    }

    fn episode(season: u32, episode: u32, released: &str) -> EpisodeRef {
        EpisodeRef {
            season,
            episode,
            released: Some(released.into()),
        }
    }

    fn series_cast() -> serde_json::Value {
        json!({ "cast": [
            { "id": 17419, "name": "Bryan Cranston", "order": 0, "total_episode_count": 62,
              "roles": [{ "character": "Walter White", "episode_count": 62 }] },
        ], "crew": [], "id": 1396 })
    }

    fn season(guests: serde_json::Value) -> serde_json::Value {
        json!({
            "air_date": "2009-03-08",
            "episodes": [
                { "episode_number": 1, "air_date": "2009-03-08", "guest_stars": guests },
                { "episode_number": 2, "air_date": "2009-03-15", "guest_stars": [] },
            ],
            "credits": { "cast": [
                { "id": 84497, "name": "Aaron Paul", "character": "Jesse Pinkman", "order": 1 },
                { "id": 17419, "name": "Bryan Cranston", "character": "Walter White", "order": 0 },
            ], "crew": [] },
        })
    }

    fn tuco() -> serde_json::Value {
        json!([{ "id": 58650, "name": "Raymond Cruz", "character": "Tuco Salamanca", "order": 500 }])
    }

    /// A movie: found by its IMDb id, its credits asked once and kept a month.
    #[tokio::test]
    async fn a_movies_cast_is_asked_once_a_month() {
        let server = MockServer::start().await;
        answers(
            &server,
            "/find/tt0114709",
            json!({ "movie_results": [{ "id": 862 }] }),
            1,
        )
        .await;
        answers(
            &server,
            "/movie/862/credits",
            json!({ "cast": [{ "id": 31, "name": "Tom Hanks", "character": "Woody (voice)", "order": 0 }] }),
            2,
        )
        .await;
        let (service, store) = (service(&server), memory());
        let movie = title("movie", "tt0114709");
        let first = service.title_cast(&store, &movie, None).await.unwrap();
        assert_eq!(names(&first.cast), ["Tom Hanks"]);
        assert_eq!(first.of, CastOf::Title);
        assert!(first.guests.is_empty());
        age(&store, 29 * DAY);
        assert_eq!(
            service.title_cast(&store, &movie, None).await,
            Some(first.clone())
        );
        // Asked again after the month.
        age(&store, 2 * DAY);
        assert_eq!(service.title_cast(&store, &movie, None).await, Some(first));
    }

    /// An episode: its season's cast and its own guests, in one request for the whole season.
    #[tokio::test]
    async fn an_episode_has_its_seasons_cast_and_its_guests() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/tv/1396/season/2"))
            .and(query_param("append_to_response", "credits"))
            .respond_with(ResponseTemplate::new(200).set_body_json(season(tuco())))
            .expect(1)
            .mount(&server)
            .await;
        let (service, store) = (service(&server), memory());
        let show = item("series", "tt0903747", Some("1396"));
        let cast = service
            .title_cast(
                &store,
                &show,
                Some(&episode(2, 1, "2009-03-09T05:00:00.000Z")),
            )
            .await
            .unwrap();
        assert_eq!(names(&cast.guests), ["Raymond Cruz"]);
        assert_eq!(names(&cast.cast), ["Bryan Cranston", "Aaron Paul"]);
        assert_eq!(cast.of, CastOf::Season);
        // Numbered otherwise by the add-on: the season's cast alone.
        let other = service
            .title_cast(&store, &show, Some(&episode(2, 1, "2009-03-16")))
            .await
            .unwrap();
        assert!(other.guests.is_empty());
        assert_eq!(names(&other.cast), ["Bryan Cranston", "Aaron Paul"]);
    }

    /// Guests are filled in after an episode airs: one that has none yet is asked again after
    /// two days, the others not before the month.
    #[tokio::test]
    async fn an_episode_without_guests_is_asked_again_in_two_days() {
        let server = MockServer::start().await;
        answers(&server, "/tv/1396/season/2", season(tuco()), 2).await;
        let (service, store) = (service(&server), memory());
        let show = item("series", "tt0903747", Some("1396"));
        let (listed, bare) = (episode(2, 1, "2009-03-08"), episode(2, 2, "2009-03-15"));
        service.title_cast(&store, &show, Some(&bare)).await;
        age(&store, 2 * DAY - 60);
        service.title_cast(&store, &show, Some(&bare)).await;
        age(&store, 120);
        service.title_cast(&store, &show, Some(&listed)).await;
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
        service.title_cast(&store, &show, Some(&bare)).await;
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
    }

    /// Extras, add-ons that number no seasons, and seasons TMDB has nobody for: the series'.
    #[tokio::test]
    async fn without_a_season_of_its_own_the_series_cast_stands_in() {
        let server = MockServer::start().await;
        answers(&server, "/tv/1396/aggregate_credits", series_cast(), 1).await;
        Mock::given(method("GET"))
            .and(path("/tv/1396/season/9"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        let (service, store) = (service(&server), memory());
        let show = item("series", "tt0903747", Some("1396"));
        for e in [
            None,
            Some(episode(0, 3, "2009-03-08")),
            Some(episode(9, 1, "2009-03-08")),
        ] {
            let cast = service.title_cast(&store, &show, e.as_ref()).await.unwrap();
            assert_eq!(names(&cast.cast), ["Bryan Cranston"], "{e:?}");
            assert_eq!(cast.cast[0].character.as_deref(), Some("Walter White"));
            assert_eq!(cast.of, CastOf::Title);
        }
        assert_eq!(
            service.failures(),
            0,
            "a season TMDB lacks isn't it failing"
        );
    }

    /// Offline, or with TMDB down: what is kept still serves; without it, nobody, and the
    /// failures count towards the rest like any other.
    #[tokio::test]
    async fn when_tmdb_is_down_what_is_kept_serves() {
        let server = MockServer::start().await;
        let up = Mock::given(method("GET"))
            .and(path("/tv/1396/season/2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(season(json!([]))))
            .up_to_n_times(1);
        up.mount(&server).await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let (service, store) = (service(&server), memory());
        let show = item("series", "tt0903747", Some("1396"));
        let e = episode(2, 1, "2009-03-08");
        let first = service.title_cast(&store, &show, Some(&e)).await.unwrap();
        age(&store, 10 * DAY);
        assert_eq!(
            service.title_cast(&store, &show, Some(&e)).await,
            Some(first)
        );
        assert_eq!(service.failures(), 1);
        // Past the month nothing of TMDB's is shown any more.
        age(&store, 30 * DAY);
        assert_eq!(service.title_cast(&store, &show, Some(&e)).await, None);
        let movie = item("movie", "tt1", Some("603"));
        assert_eq!(service.title_cast(&store, &movie, None).await, None);
        // Resting: nothing is asked.
        let asked = server.received_requests().await.unwrap().len();
        assert!(!service.allows());
        assert_eq!(service.title_cast(&store, &movie, None).await, None);
        assert_eq!(server.received_requests().await.unwrap().len(), asked);
    }

    /// No token, a kind TMDB doesn't have, a title it doesn't know or lists nobody for.
    #[tokio::test]
    async fn nobody_to_show_is_no_answer() {
        let store = memory();
        let movie = title("movie", "tt1");
        let none = TmdbService::new(None);
        assert_eq!(none.title_cast(&store, &movie, None).await, None);
        let server = MockServer::start().await;
        answers(&server, "/find/tt1", json!({ "movie_results": [] }), 1).await;
        answers(&server, "/movie/7/credits", json!({ "cast": [] }), 1).await;
        let service = service(&server);
        assert_eq!(service.title_cast(&store, &movie, None).await, None);
        assert_eq!(
            service.title_cast(&store, &movie, None).await,
            None,
            "remembered"
        );
        let channel = title("channel", "tt1");
        assert_eq!(service.title_cast(&store, &channel, None).await, None);
        let empty = item("movie", "tt7", Some("7"));
        assert_eq!(service.title_cast(&store, &empty, None).await, None);
        assert_eq!(service.title_cast(&store, &empty, None).await, None);
    }

    /// The cast gives TMDB's id for a person: their page asks nothing about the name.
    #[tokio::test]
    async fn a_known_person_is_not_searched_by_name() {
        let server = MockServer::start().await;
        answers(
            &server,
            "/person/58650",
            json!({ "id": 58650, "name": "Raymond Cruz", "biography": "An actor." }),
            1,
        )
        .await;
        let (service, store) = (service(&server), memory());
        let show = item("series", "tt0903747", Some("1396"));
        let found = service
            .person(&store, 1, "Raymond Cruz", Some(58650), &show, "en")
            .await
            .unwrap();
        assert_eq!(found.bio.as_deref(), Some("An actor."));
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }

    /// Two of TMDB's titles can carry the same IMDb id (a film and its re-release): one card, the
    /// better known. A page kept from before is read the same way.
    #[tokio::test]
    async fn a_persons_titles_are_there_once() {
        let server = MockServer::start().await;
        let film = |id: u64, name: &str, votes: u64| json!({ "id": id, "media_type": "movie", "title": name, "character": "Her", "vote_count": votes });
        answers(
            &server,
            "/person/7",
            json!({ "id": 7, "name": "Ann Actor", "combined_credits": { "cast": [
                film(1, "The Film", 900), film(2, "The Film (again)", 10), film(3, "Another", 5),
            ]}}),
            1,
        )
        .await;
        for (id, imdb) in [(1, "tt5"), (2, "tt5"), (3, "tt6")] {
            answers(
                &server,
                &format!("/movie/{id}/external_ids"),
                json!({ "imdb_id": imdb }),
                1,
            )
            .await;
        }
        let (service, store) = (service(&server), memory());
        let on = item("movie", "tt5", Some("1"));
        let names = |p: Person| -> Vec<String> { p.credits.into_iter().map(|c| c.name).collect() };
        let page = service.person(&store, 1, "Ann Actor", Some(7), &on, "en");
        assert_eq!(names(page.await.unwrap()), ["The Film", "Another"]);

        let credit = |tmdb_id: u64| json!({ "id": "tt5", "kind": "movie", "tmdbId": tmdb_id, "name": format!("Kept {tmdb_id}"), "poster": null, "year": null });
        let kept = json!({
            "id": 7, "name": "Ann Actor", "photo": null, "bio": null, "department": null,
            "birthday": null, "deathday": null, "placeOfBirth": null,
            "credits": [credit(1), credit(2)],
        });
        put(&store, "person|7|en", &kept.to_string());
        let page = service.person(&store, 1, "Ann Actor", Some(7), &on, "en");
        assert_eq!(names(page.await.unwrap()), ["Kept 1"]);
    }

    /// A title TMDB once had no IMDb id for is asked about again. When that fails the page goes
    /// without it, and isn't kept so.
    #[tokio::test]
    async fn a_page_missing_an_answer_is_not_kept() {
        let server = MockServer::start().await;
        let film = |id: u64, name: &str| json!({ "id": id, "media_type": "movie", "title": name, "character": "Her" });
        let films = json!({ "cast": [film(1, "The Film"), film(2, "The New One")] });
        let person = json!({ "id": 7, "name": "Ann Actor", "combined_credits": films });
        answers(&server, "/person/7", person, 2).await;
        let ids = |id: u64| format!("/movie/{id}/external_ids");
        answers(&server, &ids(1), json!({ "imdb_id": "tt5" }), 1).await;
        let down = Mock::given(path(ids(2)))
            .respond_with(ResponseTemplate::new(503))
            .mount_as_scoped(&server)
            .await;
        let (service, store) = (service(&server), memory());
        put(&store, "imdbid|movie|2", "");
        age(&store, 5 * DAY);
        let on = item("movie", "tt5", Some("1"));
        let page = async || {
            let page = service.person(&store, 1, "Ann Actor", Some(7), &on, "en");
            page.await.unwrap().credits.len()
        };
        assert_eq!(page().await, 1);
        drop(down);
        answers(&server, &ids(2), json!({ "imdb_id": "tt6" }), 1).await;
        assert_eq!(page().await, 2);
    }

    /// "Nobody by that name" and "not a kind TMDB has" are answers: only failing to ask isn't.
    #[tokio::test]
    async fn not_found_is_an_answer() {
        let server = MockServer::start().await;
        answers(&server, "/movie/1/credits", json!({ "cast": [] }), 1).await;
        answers(&server, "/search/person", json!({ "results": [] }), 1).await;
        let (service, store) = (service(&server), memory());
        let on = item("movie", "tt1", Some("1"));
        for _ in 0..2 {
            let found = service.titles_with(&store, "Nobody Known", &on).await;
            assert_eq!(found.map(|l| l.len()), Some(0));
        }
        let anime = title("anime", "kitsu:1");
        let found = service.recommended(&store, &anime).await;
        assert_eq!(found.map(|l| l.len()), Some(0));
        // Down: that one couldn't be asked.
        Mock::given(path("/find/tt2"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let down = title("movie", "tt2");
        let found = service.titles_with(&store, "Someone Else", &down).await;
        assert!(found.is_none());
    }
}
