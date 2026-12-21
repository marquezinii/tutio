use super::*;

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
        assert!(!b.failed(t0), "{n}");
        assert!(b.allows(t0));
    }
    assert!(b.failed(t0), "gives up (and says so) once");
    assert!(!b.allows(t0));
    assert!(!b.allows(t0 + REST - Duration::from_secs(1)));
    // A request still in flight failing meanwhile doesn't log again.
    assert!(!b.failed(t0));
    let later = t0 + REST * 2;
    assert!(b.allows(later), "tried again after the rest");
    // One more failure right away is enough to rest again.
    b.failed(later);
    assert!(!b.allows(later));
    // A success forgets the failures.
    let after = later + REST * 2;
    assert!(b.allows(after));
    b.succeeded();
    for _ in 1..GIVE_UP_AFTER {
        b.failed(after);
    }
    assert!(b.allows(after));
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
        Some("tmdb|pt-BR|movie|603")
    );
    assert_eq!(
        answer_key("de", "series", 1399).as_deref(),
        Some("tmdb|de|tv|1399")
    );
    assert_eq!(answer_key("de", "tv", 1399), None, "live channels");
    assert_eq!(answer_key("de", "channel", 1), None);
    assert_eq!(id_key(&item("movie", "tt1", None)), "tmdbid|movie|tt1");

    let s = Store::open_in_memory().unwrap();
    assert_eq!(cached_answer(&s, "pt-BR", "movie", 603), None);
    s.cache_put("tmdb|pt-BR|movie|603", "not json").unwrap();
    assert_eq!(
        cached_answer(&s, "pt-BR", "movie", 603),
        None,
        "unreadable: ask again"
    );
    let answer = Localized::default();
    s.cache_put(
        "tmdb|pt-BR|movie|603",
        &serde_json::to_string(&answer).unwrap(),
    )
    .unwrap();
    assert_eq!(cached_answer(&s, "pt-BR", "movie", 603), Some(answer));
    assert_eq!(cached_answer(&s, "es", "movie", 603), None, "per language");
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
            .person(&store, 1, "Keanu Reeves", &items[0], "pt-BR")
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
    assert_eq!(service.kids_status(&store, kid).blocked, Some("no_tmdb"));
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
    assert_eq!(service.kids_status(&store, kid).blocked, Some("off"));
    assert_eq!(
        service.kids_allowed(&store, kid, &items).await,
        Some(vec![false; 3])
    );
}
