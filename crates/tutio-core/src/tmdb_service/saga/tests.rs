//! Against a server that answers as TMDB's documentation shows (developer.themoviedb.org: movie
//! details, collection details, external ids). "Home Alone" is film 771 of collection 9888.

use serde_json::{Value, json};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::super::GIVE_UP_AFTER;
use super::*;
use crate::keys;
use crate::store::{SEEDED_PROFILE, SeenMark};
use crate::tmdb::Tmdb;

const DAY: i64 = 24 * 3600;
const ONE: &str = "tt0099785";
const TWO: &str = "tt0104431";
const THREE: &str = "tt0119303";

fn service(server: &MockServer) -> TmdbService {
    let tmdb = Tmdb::new(reqwest::Client::new(), "token");
    TmdbService::new(tmdb.map(|t| t.with_base(&server.uri())))
}

fn memory() -> Mutex<Store> {
    Mutex::new(Store::open_in_memory().unwrap())
}

fn film(id: &str, tmdb_id: u64) -> TitleRef {
    TitleRef::new("movie", id, Some(&tmdb_id.to_string()))
}

async fn answers(server: &MockServer, at: &str, body: Value, times: u64) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(times)
        .mount(server)
        .await;
}

/// TMDB's own order: none. The fourth is only announced.
fn home_alone() -> Value {
    json!({ "id": 9888, "name": "Esqueceram de Mim - Coletânea", "overview": "", "parts": [
        { "id": 9714, "media_type": "movie", "title": "Esqueceram de Mim 3", "release_date": "1997-12-12", "adult": false },
        { "id": 771, "media_type": "movie", "title": "Esqueceram de Mim", "release_date": "1990-11-16", "poster_path": "/um.jpg" },
        { "id": 99999, "title": "Esqueceram de Mim 9", "release_date": "" },
        { "id": 88888, "title": "Paródia", "release_date": "1991-01-01", "adult": true },
        "junk",
        { "id": 772, "media_type": "movie", "title": "Esqueceram de Mim 2", "release_date": "1992-11-19" },
    ]})
}

/// The three films' IMDb ids, each asked once.
async fn known_to_imdb(server: &MockServer) {
    for (id, imdb) in [(771, ONE), (772, TWO), (9714, THREE)] {
        let at = format!("/movie/{id}/external_ids");
        answers(server, &at, json!({ "id": id, "imdb_id": imdb }), 1).await;
    }
}

/// The whole of it: film 771 is in the collection, asked about `times` times.
async fn tmdb_has_the_saga(server: &MockServer, times: u64) {
    let details = json!({ "id": 771, "belongs_to_collection": { "id": 9888, "name": "Home Alone Collection" } });
    answers(server, "/movie/771", details, 1).await;
    answers(server, "/collection/9888", home_alone(), times).await;
    known_to_imdb(server).await;
}

/// As if everything kept had been asked `secs` ago.
fn age(store: &Mutex<Store>, secs: i64) {
    let store = store.lock().unwrap();
    let sql = "UPDATE cache SET fetched_at = fetched_at - ?1";
    store.conn.execute(sql, [secs]).unwrap();
}

fn mark(store: &Mutex<Store>, profile: i64, id: &str) {
    let mark = SeenMark {
        item_id: id.into(),
        meta_id: id.into(),
        meta_type: "movie".into(),
        name: id.into(),
        marked_at: 0,
    };
    store.lock().unwrap().mark_seen(profile, &mark).unwrap();
}

fn ids(saga: &Saga) -> Vec<&str> {
    saga.parts.iter().map(|p| p.id.as_str()).collect()
}

/// From an IMDb id alone to the films in order; then from what was kept, until a week later the
/// collection (and only it) is asked again.
#[tokio::test]
async fn a_film_knows_its_saga() {
    let server = MockServer::start().await;
    let found = json!({ "movie_results": [{ "id": 771 }] });
    answers(&server, "/find/tt0099785", found, 1).await;
    tmdb_has_the_saga(&server, 2).await;
    let (service, store) = (service(&server), memory());
    let title = TitleRef::new("movie", ONE, None);
    let ask = || service.saga(&store, SEEDED_PROFILE, &title, "pt-BR");

    let saga = ask().await.unwrap();
    assert_eq!(saga.name, "Esqueceram de Mim - Coletânea");
    assert_eq!(
        ids(&saga),
        [ONE, TWO, THREE],
        "in order, all out, no parody"
    );
    assert_eq!(saga.current.as_deref(), Some(ONE));
    assert_eq!(saga.next.as_deref(), Some(TWO));
    assert!(saga.seen.is_empty());
    let first = &saga.parts[0];
    assert_eq!(
        (first.kind.as_str(), first.name.as_str()),
        ("movie", "Esqueceram de Mim")
    );
    assert_eq!(first.release_info.as_deref(), Some("1990"));
    assert_eq!(first.moviedb_id.as_deref(), Some("771"));
    assert!(first.poster.as_deref().unwrap().ends_with("/um.jpg"));

    age(&store, 6 * DAY);
    assert_eq!(ask().await, Some(saga.clone()));
    age(&store, 2 * DAY);
    assert_eq!(ask().await, Some(saga));
}

/// The marks are the profile's own, read each time, under IMDb's id or TMDB's.
#[tokio::test]
async fn what_was_seen_moves_the_next_one() {
    let server = MockServer::start().await;
    tmdb_has_the_saga(&server, 1).await;
    let (service, store) = (service(&server), memory());
    let ana = store.lock().unwrap().create_profile("Ana", "#fff", None);
    let ana = ana.unwrap().id;
    let title = film(ONE, 771);
    mark(&store, SEEDED_PROFILE, ONE);
    mark(&store, SEEDED_PROFILE, "tmdb:772");
    let mine = service.saga(&store, SEEDED_PROFILE, &title, "pt-BR").await;
    let mine = mine.unwrap();
    assert_eq!(mine.seen, [ONE, TWO]);
    assert_eq!(mine.next.as_deref(), Some(THREE));
    let hers = service.saga(&store, ana, &title, "pt-BR").await.unwrap();
    assert!(hers.seen.is_empty());
    assert_eq!(hers.next.as_deref(), Some(TWO));
}

/// Most films are on their own: asked once, and again two days later (a sequel makes a saga).
#[tokio::test]
async fn a_film_on_its_own_has_none() {
    let server = MockServer::start().await;
    let alone = json!({ "id": 550, "belongs_to_collection": null });
    answers(&server, "/movie/550", alone, 2).await;
    let (service, store) = (service(&server), memory());
    let title = film("tt0137523", 550);
    for wait in [0, DAY, 2 * DAY] {
        age(&store, wait);
        let saga = service.saga(&store, SEEDED_PROFILE, &title, "en").await;
        assert_eq!(saga, None);
    }
}

/// The name comes in the app's language; the country goes along, or "pt" would mean Portugal.
#[tokio::test]
async fn the_language_goes_in_the_question() {
    let server = MockServer::start().await;
    let details = json!({ "belongs_to_collection": { "id": 9888 } });
    answers(&server, "/movie/771", details, 1).await;
    known_to_imdb(&server).await;
    for (tag, name) in [
        ("pt-BR", "Coletânea"),
        ("es-ES", "Colección"),
        ("en-US", "Collection"),
    ] {
        let mut body = home_alone();
        body["name"] = json!(name);
        Mock::given(method("GET"))
            .and(path("/collection/9888"))
            .and(query_param("language", tag))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .expect(1)
            .mount(&server)
            .await;
    }
    let (service, store) = (service(&server), memory());
    let title = film(ONE, 771);
    for (locale, name) in [
        ("pt-BR", "Coletânea"),
        ("es", "Colección"),
        ("en", "Collection"),
    ] {
        let saga = service.saga(&store, SEEDED_PROFILE, &title, locale).await;
        assert_eq!(saga.unwrap().name, name);
    }
}

/// Where TMDB has no name in the app's language it writes the original one ("ゴジラ"), and none for
/// the saga: the English ones stand in, as on every other card. They aren't asked for when nothing
/// is missing: an original title in the app's language, or in English, is the right one.
#[tokio::test]
async fn a_film_without_a_name_in_the_language_has_its_english_one() {
    let server = MockServer::start().await;
    let details = json!({ "belongs_to_collection": { "id": 9888 } });
    answers(&server, "/movie/771", details, 1).await;
    known_to_imdb(&server).await;
    for (tag, name, titles) in [
        ("pt-BR", "", ["ゴジラ", "O Retorno", "Godzilla"]),
        ("fr-FR", "Saga", ["Godzilla", "Le Retour", "Godzilla"]),
        ("en-US", "Collection", ["Gojira", "The Return", "Godzilla"]),
    ] {
        let part = |i: usize| {
            let (id, language, original, day) = [
                (771, "ja", "ゴジラ", "1954-11-03"),
                (772, "fr", "Le Retour", "1977-02-24"),
                (9714, "en", "Godzilla", "1998-05-20"),
            ][i];
            json!({ "id": id, "title": titles[i], "original_title": original,
                    "original_language": language, "release_date": day })
        };
        let body = json!({ "name": name, "parts": [part(0), part(1), part(2)] });
        Mock::given(method("GET"))
            .and(path("/collection/9888"))
            .and(query_param("language", tag))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .expect(1)
            .mount(&server)
            .await;
    }
    let (service, store) = (service(&server), memory());
    let title = film(ONE, 771);
    for (locale, name, titles) in [
        ("fr", "Saga", ["Godzilla", "Le Retour", "Godzilla"]),
        ("pt-BR", "Collection", ["Gojira", "O Retorno", "Godzilla"]),
        // From what was kept, too.
        ("pt-BR", "Collection", ["Gojira", "O Retorno", "Godzilla"]),
    ] {
        let saga = service.saga(&store, SEEDED_PROFILE, &title, locale).await;
        let saga = saga.unwrap();
        assert_eq!(saga.name, name);
        assert!(saga.parts.iter().map(|p| &p.name).eq(&titles), "{saga:?}");
    }
}

/// A film no add-on could open is left out; one TMDB didn't answer about would leave a hole in the
/// order, so there is no saga until it does.
#[tokio::test]
async fn a_film_without_an_imdb_id_is_left_out_and_a_missing_answer_is_not_one() {
    let server = MockServer::start().await;
    let details = json!({ "belongs_to_collection": { "id": 9888 } });
    answers(&server, "/movie/771", details, 1).await;
    answers(&server, "/collection/9888", home_alone(), 1).await;
    answers(
        &server,
        "/movie/771/external_ids",
        json!({ "imdb_id": ONE }),
        1,
    )
    .await;
    answers(
        &server,
        "/movie/772/external_ids",
        json!({ "imdb_id": null }),
        1,
    )
    .await;
    let down = Mock::given(method("GET"))
        .and(path("/movie/9714/external_ids"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount_as_scoped(&server)
        .await;
    let (service, store) = (service(&server), memory());
    let title = film(ONE, 771);
    let ask = || service.saga(&store, SEEDED_PROFILE, &title, "en");
    assert_eq!(ask().await, None);
    drop(down);
    answers(
        &server,
        "/movie/9714/external_ids",
        json!({ "imdb_id": THREE }),
        1,
    )
    .await;
    assert_eq!(ids(&ask().await.unwrap()), [ONE, THREE]);
}

/// With the switch off TMDB hears nothing, not even about what is kept; while it rests, what is
/// kept still shows and nothing is asked.
#[tokio::test]
async fn it_follows_the_switch_and_outlives_a_rest() {
    let server = MockServer::start().await;
    tmdb_has_the_saga(&server, 1).await;
    let (service, store) = (service(&server), memory());
    let title = film(ONE, 771);
    let ask = || service.saga(&store, SEEDED_PROFILE, &title, "pt-BR");
    let switch = |on: bool| {
        let ui = json!({ "localizedArt": on }).to_string();
        store.lock().unwrap().set_setting(keys::UI, &ui).unwrap();
    };
    switch(false);
    assert_eq!(ask().await, None);
    assert!(server.received_requests().await.unwrap().is_empty());
    switch(true);
    let saga = ask().await;
    assert!(saga.is_some());
    switch(false);
    assert_eq!(ask().await, None);
    switch(true);

    for _ in 0..GIVE_UP_AFTER {
        service.tally::<u32>(Err(crate::Error::Invalid("offline".into())));
    }
    // Past its week too: an old answer is better than none.
    age(&store, 10 * DAY);
    assert_eq!(ask().await, saga);
    // A film nothing is kept of.
    let other = film(TWO, 772);
    let other = service.saga(&store, SEEDED_PROFILE, &other, "pt-BR").await;
    assert_eq!(other, None);
}

/// Without internet a film known to have no IMDb id is still that, however long ago TMDB said so:
/// it doesn't take the row of all the others with it.
#[tokio::test]
async fn a_film_left_out_stays_out_without_internet() {
    let server = MockServer::start().await;
    let details = json!({ "belongs_to_collection": { "id": 9888 } });
    answers(&server, "/movie/771", details, 1).await;
    answers(&server, "/collection/9888", home_alone(), 1).await;
    for (id, imdb) in [(771, Some(ONE)), (772, None), (9714, Some(THREE))] {
        let at = format!("/movie/{id}/external_ids");
        answers(&server, &at, json!({ "imdb_id": imdb }), 1).await;
    }
    let (service, store) = (service(&server), memory());
    let title = film(ONE, 771);
    let ask = || service.saga(&store, SEEDED_PROFILE, &title, "en");
    let saga = ask().await;
    assert_eq!(ids(saga.as_ref().unwrap()), [ONE, THREE]);

    server.reset().await;
    let down = ResponseTemplate::new(503);
    let down = Mock::given(method("GET")).respond_with(down);
    down.expect(1).mount(&server).await;
    age(&store, 5 * DAY);
    assert_eq!(ask().await, saga, "asked about again, in vain");
    for _ in 0..GIVE_UP_AFTER {
        service.tally::<u32>(Err(crate::Error::Invalid("offline".into())));
    }
    assert_eq!(ask().await, saga, "resting: not even asked");
}

/// A kids profile gets the films it may see, as if there were no others: neither their names, nor
/// how many, nor one of them as the next (R-PROF-10). With one left there is no saga.
#[tokio::test]
async fn a_kids_profile_gets_only_the_films_it_may_see() {
    let server = MockServer::start().await;
    tmdb_has_the_saga(&server, 1).await;
    let (service, store) = (service(&server), memory());
    let kid = {
        let st = store.lock().unwrap();
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        st.set_account_kids(kid, true).unwrap();
        for (id, rating) in [(771, "PG"), (772, "R"), (9714, "PG")] {
            let ratings = json!({ "US": [rating] }).to_string();
            st.cache_put(&format!("ratings|movie|{id}"), &ratings)
                .unwrap();
        }
        kid
    };
    let title = film(ONE, 771);
    let saga = service.saga(&store, kid, &title, "en").await.unwrap();
    assert_eq!(ids(&saga), [ONE, THREE]);
    assert_eq!(saga.next.as_deref(), Some(THREE));
    let whole = service.saga(&store, SEEDED_PROFILE, &title, "en").await;
    assert_eq!(whole.unwrap().parts.len(), 3, "the filter keeps nothing");

    let adults = json!({ "US": ["R"] }).to_string();
    store
        .lock()
        .unwrap()
        .cache_put("ratings|movie|9714", &adults)
        .unwrap();
    assert_eq!(service.saga(&store, kid, &title, "en").await, None);
}

/// A film whose rating didn't come may be for children or not: hiding it alone would skip it in
/// the order, so a kids profile has no saga until it does.
#[tokio::test]
async fn a_kids_profile_waits_for_every_rating() {
    let server = MockServer::start().await;
    tmdb_has_the_saga(&server, 1).await;
    let rated = |rating: &str| {
        json!({ "results": [{ "iso_3166_1": "US",
                 "release_dates": [{ "type": 3, "certification": rating }] }] })
    };
    answers(&server, "/movie/771/release_dates", rated("PG"), 1).await;
    answers(&server, "/movie/9714/release_dates", rated("PG"), 1).await;
    let down = Mock::given(method("GET"))
        .and(path("/movie/772/release_dates"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount_as_scoped(&server)
        .await;
    let (service, store) = (service(&server), memory());
    let kid = {
        let st = store.lock().unwrap();
        let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
        st.set_account_kids(kid, true).unwrap();
        kid
    };
    let title = film(ONE, 771);
    let ask = || service.saga(&store, kid, &title, "en");
    assert_eq!(ask().await, None);
    drop(down);
    answers(&server, "/movie/772/release_dates", rated("PG"), 1).await;
    assert_eq!(ids(&ask().await.unwrap()), [ONE, TWO, THREE]);
}

/// An add-on that sends another film's TMDB id gets no saga for it, and a series never asks.
#[tokio::test]
async fn another_films_saga_is_not_shown() {
    let server = MockServer::start().await;
    tmdb_has_the_saga(&server, 1).await;
    let (service, store) = (service(&server), memory());
    let ask = |title: TitleRef| {
        let (service, store) = (&service, &store);
        async move { service.saga(store, SEEDED_PROFILE, &title, "en").await }
    };
    assert_eq!(ask(film("tt0137523", 771)).await, None);
    // By TMDB's own id it is the film itself.
    let saga = ask(TitleRef::new("movie", "tmdb:771", None)).await.unwrap();
    assert_eq!(saga.current.as_deref(), Some(ONE));
    assert_eq!(ask(TitleRef::new("series", ONE, Some("771"))).await, None);
}
