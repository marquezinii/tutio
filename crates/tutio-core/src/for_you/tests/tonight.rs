//! Tonight against the same fake add-on and TMDB: what this device answers alone, and what is
//! asked to answer better.

use super::super::tonight::{Tonight, Wish, answer, is_out, mixes, refresh};
use super::*;
use crate::store::Progress;
use crate::taste::tonight::{Mood, Place};

fn wish(minutes: impl Into<Option<u32>>, mood: impl Into<Option<Mood>>) -> Wish {
    Wish {
        minutes: minutes.into(),
        mood: mood.into(),
        evening: 0,
    }
}

fn ids(t: &Tonight) -> Vec<&str> {
    t.picks.iter().map(|p| p.pick.meta.id.as_str()).collect()
}

fn at(t: &Tonight, place: Place) -> Option<&str> {
    let pick = t.picks.iter().find(|p| p.pick.place == place)?;
    Some(&pick.pick.meta.id)
}

/// The page of a comedy: films of 88 minutes under even ids and of 130 under odd ones, series
/// with episodes of 24.
fn comedy_page(req: &Request) -> ResponseTemplate {
    let mut parts = req.url.path().split('/').skip(2);
    let (kind, id) = (parts.next().unwrap(), parts.next().unwrap());
    let id = id.trim_end_matches(".json");
    let mut meta = item(id, kind, &["Comedy"], 2010);
    meta["runtime"] = json!(match (kind, even(id)) {
        ("series", _) => "24 min",
        (_, true) => "88 min",
        (_, false) => "2h 10min",
    });
    meta["background"] = json!(format!("https://img/{id}-wide.jpg"));
    ResponseTemplate::new(200).set_body_json(json!({ "meta": meta }))
}

impl World {
    async fn with_comedies(self) -> Self {
        Mock::given(method("GET"))
            .and(path_regex("^/meta/[a-z]+/tt2"))
            .respond_with(comedy_page)
            .mount(&self.addon)
            .await;
        self
    }

    fn save(&self, id: &str, kind: &str) {
        let store = self.store.lock().unwrap();
        let name = format!("Saved {id}");
        store
            .add_to_library(self.who, id, kind, &name, None)
            .unwrap();
    }

    /// Stops `video` of `id` at `position` out of `duration` minutes.
    fn stop(&self, id: &str, video: &str, position: f64, duration: f64) {
        let store = self.store.lock().unwrap();
        let series = video != id;
        store
            .save_progress(
                self.who,
                &Progress {
                    video_id: video.into(),
                    meta_id: id.into(),
                    meta_type: if series { "series" } else { "movie" }.into(),
                    name: format!("Begun {id}"),
                    poster: None,
                    background: Some("https://img/begun.jpg".into()),
                    position_secs: position * 60.0,
                    duration_secs: duration * 60.0,
                    updated_at: 0,
                    stream: None,
                },
            )
            .unwrap();
    }

    /// Keeps `meta` as the title page of the add-ons that are on.
    fn know_page(&self, kind: &str, id: &str, meta: &Value) {
        let key = crate::calendar::title_page_key(kind, id, &self.addons);
        let store = self.store.lock().unwrap();
        store.cache_put(&key, &meta.to_string()).unwrap();
    }
}

/// A mood's lists are asked for once a week, and are the same for everybody on the device.
#[tokio::test]
async fn a_mood_is_asked_once_for_everybody() {
    let w = World::new().await.with_catalogs().await;
    let w = w.with_comedies().await;
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let laugh = wish(None, Mood::Laugh);
    let first = answer(from, P, laugh).await.unwrap();
    assert!(first.picks.is_empty() && first.stale);
    assert_eq!((first.moods.len(), first.knows), (7, Knows::Cold));
    assert_eq!(w.asked("/").await, 1, "only the manifest");

    let told = refresh(from, P, laugh).await.unwrap();
    assert_eq!((told.stale, told.offline), (false, false));
    assert!(told.picks.len() >= 3);
    for p in &told.picks {
        assert_eq!(p.pick.meta.genres, ["Comedy"]);
        assert_eq!(p.pick.reason, Reason::Popular, "nobody is known yet");
    }
    let shown: Vec<_> = told.picks.iter().take(3).map(|p| &p.pick).collect();
    assert!(shown.iter().all(|p| p.minutes.is_some()), "{shown:?}");
    assert!(shown.iter().all(|p| p.meta.background.is_some()));
    let lists = w.asked("/catalog").await;
    assert_eq!(lists, 2, "comedies, films and series");

    let other = {
        let store = w.store.lock().unwrap();
        store.create_profile("B", "#fff", None).unwrap().id
    };
    let theirs = answer(from, other, laugh).await.unwrap();
    assert_eq!(ids(&theirs), ids(&told));
    assert!(!theirs.stale);
    w.age(8 * DAY);
    assert!(answer(from, P, laugh).await.unwrap().stale, "a week old");
    // Nothing in what was asked says who asked: the genre, and nothing else.
    let all = w.addon.received_requests().await.unwrap();
    let asked = all.iter().filter(|r| r.url.path().starts_with("/catalog"));
    assert!(
        asked
            .into_iter()
            .all(|r| r.url.path().ends_with("genre=Comedy.json"))
    );
}

/// Lengths are read from the title pages, a few at a time, each once; what doesn't fit, or
/// nobody knows the length of, stays out.
#[tokio::test]
async fn the_time_there_is() {
    let w = World::new().await.with_catalogs().await;
    let w = w.with_comedies().await;
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let short = wish(90, Mood::Laugh);
    let told = refresh(from, P, short).await.unwrap();
    assert!(told.picks.len() >= 3, "{:?}", ids(&told));
    for p in &told.picks {
        assert!(p.pick.minutes.unwrap() <= 95);
    }
    let pages = w.asked("/meta").await;
    assert!((3..=24).contains(&pages), "{pages}");
    // Nobody answers any more: the same, from this device.
    w.addon.reset().await;
    let again = answer(from, P, short).await.unwrap();
    assert_eq!(ids(&again), ids(&told));
}

/// A page that doesn't say how long a title is was asked once: with a limit it stays out, and
/// nobody is asked for it again on every visit.
#[tokio::test]
async fn a_page_without_a_length_is_asked_once() {
    let w = World::new().await.with_catalogs().await;
    Mock::given(method("GET"))
        .and(path_regex("^/meta/[a-z]+/tt2"))
        .respond_with(|req: &Request| {
            let mut parts = req.url.path().split('/').skip(2);
            let (kind, id) = (parts.next().unwrap(), parts.next().unwrap());
            let meta = item(id.trim_end_matches(".json"), kind, &["Comedy"], 2010);
            ResponseTemplate::new(200).set_body_json(json!({ "meta": meta }))
        })
        .mount(&w.addon)
        .await;
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let short = wish(90, Mood::Laugh);
    // As many visits as it takes to have read every page.
    let mut before = 0;
    for _ in 0..40 {
        let told = refresh(from, P, short).await.unwrap();
        assert!(told.picks.is_empty(), "{:?}", ids(&told));
        let pages = w.asked("/meta").await;
        if pages == before {
            break;
        }
        before = pages;
    }
    let all = w.addon.received_requests().await.unwrap();
    let mut pages: Vec<&str> = all
        .iter()
        .map(|r| r.url.path())
        .filter(|p| p.starts_with("/meta"))
        .collect();
    let asked = pages.len();
    assert!(asked > 0);
    pages.sort_unstable();
    pages.dedup();
    assert_eq!(pages.len(), asked, "each page once");
    let told = answer(from, P, short).await.unwrap();
    assert!(!told.stale, "nothing is left to ask");
}

/// The library and "Continue watching" have their say, even with nobody to ask.
#[tokio::test]
async fn what_they_saved_or_left_half_way() {
    let mut w = World::new().await;
    w.save("tt2210", "movie");
    w.know_page(
        "movie",
        "tt2210",
        &serde_json::from_str::<Value>(
            r#"{"id":"tt2210","type":"movie","name":"Saved","genres":["Comedy"],
                "country":"USA","releaseInfo":"2010","runtime":"1h 28min",
                "logo":"https://img/logo.png"}"#,
        )
        .unwrap(),
    );
    w.stop("tt2220", "tt2220", 62.0, 100.0);
    w.addon.reset().await;
    let none = TmdbService::new(None);
    let told = refresh(w.from(&none), P, wish(None, None)).await.unwrap();
    assert!(told.offline && !told.no_catalogs);
    assert_eq!(ids(&told), ["tt2220", "tt2210"]);
    let begun = &told.picks[0];
    assert_eq!(begun.pick.reason, Reason::Unfinished { minutes: 38 });
    let resume = begun.resume.as_ref().unwrap();
    assert_eq!(
        (resume.video_id.as_str(), resume.position_secs),
        ("tt2220", 62.0 * 60.0)
    );
    assert!(begun.pick.meta.background.is_some());
    let saved = &told.picks[1];
    assert!(matches!(saved.pick.reason, Reason::Saved { at: Some(_) }));
    assert_eq!(saved.pick.minutes, Some(88));
    assert!(saved.pick.meta.logo.is_some() && saved.resume.is_none());

    // With no add-on there is nobody to ask, and what is theirs is still theirs.
    w.addons.clear();
    let told = refresh(w.from(&none), P, wish(None, None)).await.unwrap();
    assert!(told.no_catalogs && !told.offline && !told.stale);
    assert_eq!(at(&told, Place::Unfinished), Some("tt2220"));
}

/// People save what is about to come out, and the player queues the next episode before
/// anybody knows whether it is out: neither can be watched tonight.
#[tokio::test]
async fn what_is_not_out_is_no_answer() {
    let w = World::new().await;
    let date = |days: i64| crate::clock::iso_from_secs(now() + days * DAY);
    for (id, days) in [("tt2230", 9), ("tt2232", -9)] {
        w.save(id, "movie");
        let mut page = item(id, "movie", &["Comedy"], this_year());
        page["released"] = json!(date(days));
        w.know_page("movie", id, &page);
    }
    for (id, days) in [("tt2130", 2), ("tt2132", -2)] {
        w.stop(id, &format!("{id}:1:5"), 0.0, 24.0);
        let mut page = with_episodes(item(id, "series", &["Comedy"], 2020), 6);
        page["videos"][4]["released"] = json!(date(days));
        w.know_page("series", id, &page);
    }
    let none = TmdbService::new(None);
    let told = answer(w.from(&none), P, wish(None, None)).await.unwrap();
    assert_eq!(ids(&told), ["tt2132", "tt2232"]);
    assert_eq!(told.picks[0].pick.reason, Reason::Next);
    assert_eq!(told.picks[0].pick.minutes, Some(24));
}

/// An episode dated with only a day is tomorrow's this evening in the Americas, though its midnight
/// (UTC) has gone by: the title page still says so, and Tonight doesn't offer it.
#[test]
fn tomorrows_episode_is_not_for_tonight() {
    let at = |s: &str| crate::clock::date_secs(s).unwrap();
    let evening = at("2027-01-15T00:30:00Z");
    assert!(!is_out(Some("2027-01-15"), evening));
    assert!(is_out(Some("2027-01-15"), at("2027-01-15T22:00:00Z")));
    assert!(is_out(Some("2027-01-15T00:00:01Z"), evening));
    assert!(is_out(None, evening), "nobody says it isn't");
}

/// Saved or queued with its page never seen here: nobody knows whether it is out, so it is
/// asked, and only then offered.
#[tokio::test]
async fn a_page_never_read_is_asked_for() {
    let w = World::new().await.with_comedies().await;
    w.stop("tt2140", "tt2140:1:2", 0.0, 21.5);
    Mock::given(path("/meta/series/tt2140.json"))
        .respond_with(|_: &Request| {
            let mut page = with_episodes(item("tt2140", "series", &["Comedy"], 2020), 6);
            page["runtime"] = json!("24 min");
            ResponseTemplate::new(200).set_body_json(json!({ "meta": page }))
        })
        .with_priority(1)
        .mount(&w.addon)
        .await;
    w.save("tt2240", "movie");
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let first = answer(from, P, wish(None, None)).await.unwrap();
    assert!(first.picks.is_empty() && first.stale);
    let told = refresh(from, P, wish(None, None)).await.unwrap();
    assert_eq!(ids(&told), ["tt2140", "tt2240"]);
    // As long as the episode before it was here, not as its page says.
    assert_eq!(told.picks[0].pick.minutes, Some(22));
    assert_eq!(w.asked("/meta").await, 2);
    // Learnt for good: what they saved now says something about their taste too.
    let known = w.store.lock().unwrap().title_facts().unwrap();
    assert_eq!(known["tt2240"].minutes, Some(88));
}

/// Title pages are kept per set of add-ons, and for a month: with one more add-on, whether this
/// year's film and the next episode are out is asked again, not taken for unknown for good.
#[tokio::test]
async fn another_addon_hides_nothing_of_theirs() {
    let mut w = World::new().await;
    let date = |days: i64| crate::clock::iso_from_secs(now() + days * DAY);
    let mut film = item("tt2242", "movie", &["Comedy"], this_year());
    film["released"] = json!(date(-9));
    let mut show = with_episodes(item("tt2142", "series", &["Comedy"], 2020), 6);
    show["videos"][1]["released"] = json!(date(-2));
    for (at, page) in [("movie/tt2242", film), ("series/tt2142", show)] {
        Mock::given(path(format!("/meta/{at}.json")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "meta": page })))
            .mount(&w.addon)
            .await;
    }
    w.save("tt2242", "movie");
    w.stop("tt2142", "tt2142:1:2", 0.0, 24.0);
    let none = TmdbService::new(None);
    let told = refresh(w.from(&none), P, wish(None, None)).await.unwrap();
    assert_eq!(ids(&told), ["tt2142", "tt2242"]);

    let mut other = w.addons[0].clone();
    other.transport_url.push_str("?again");
    w.addons.push(other);
    let first = answer(w.from(&none), P, wish(None, None)).await.unwrap();
    assert!(first.stale, "somebody has to be asked");
    let told = refresh(w.from(&none), P, wish(None, None)).await.unwrap();
    assert_eq!(ids(&told), ["tt2142", "tt2242"]);
}

/// What a profile turned down goes, and is known well enough to push its like down.
#[tokio::test]
async fn a_refused_answer_stays_away() {
    let w = World::new().await.with_catalogs().await;
    let w = w.with_comedies().await;
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let laugh = wish(None, Mood::Laugh);
    let told = refresh(from, P, laugh).await.unwrap();
    let gone = told.picks[0].pick.meta.clone();
    let mark = TasteMark {
        meta_id: gone.id.clone(),
        meta_type: gone.kind.clone(),
        name: gone.name.clone(),
        poster: None,
        opinion: Opinion::NotInterested,
        marked_at: 0,
    };
    {
        let store = w.store.lock().unwrap();
        say(&store, P, &mark).unwrap();
        assert!(store.title_facts().unwrap().contains_key(&gone.id));
    }
    let after = answer(from, P, laugh).await.unwrap();
    assert!(!ids(&after).contains(&gone.id.as_str()));
}

/// "For you"'s own titles are gathered when they are missing: who comes here first still gets
/// answers that go by what they watch.
#[tokio::test]
async fn it_goes_by_their_taste() {
    let w = World::new().await.with_catalogs().await.with_pages().await;
    let w = w.with_comedies().await.watched();
    let none = TmdbService::new(None);
    let from = w.from(&none);
    let told = refresh(from, P, wish(None, None)).await.unwrap();
    assert!(!told.stale);
    let safe = &told.picks[0].pick;
    assert_eq!(safe.place, Place::Safe);
    assert!(safe.meta.id.starts_with("tt11"), "{}", safe.meta.id);
    assert!(matches!(safe.reason, Reason::Title { .. }));
    let other = at(&told, Place::Different).unwrap();
    assert!(other.starts_with("tt2"), "{other}");
}

/// A kids profile gets nothing its filter would hide, and isn't offered fear, even if asked.
#[tokio::test]
async fn children_get_what_is_for_children() {
    let mut w = World::new().await.with_catalogs().await;
    let kid = {
        let store = w.store.lock().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        store.set_account_kids(kid, true).unwrap();
        kid
    };
    w.who = kid;
    let w = w.with_comedies().await.rated().await;
    w.save("tt2211", "movie");
    w.save("tt2210", "movie");
    w.stop("tt2221", "tt2221", 60.0, 100.0);
    w.stop("tt2222", "tt2222", 60.0, 100.0);
    let tmdb = w.service();
    let from = w.from(&tmdb);
    for mood in [None, Some(Mood::Laugh), Some(Mood::Scared)] {
        let told = refresh(from, kid, wish(None, mood)).await.unwrap();
        assert!(told.kids && told.blocked.is_none());
        assert!(!told.moods.contains(&Mood::Scared));
        assert!(told.picks.len() >= 3, "{mood:?}: {:?}", ids(&told));
        for id in ids(&told) {
            assert!(even(id), "{id} isn't for children");
        }
    }
    // Nobody to say what is for children: nothing, and why.
    let none = TmdbService::new(None);
    let told = refresh(w.from(&none), kid, wish(None, None)).await.unwrap();
    assert_eq!(told.blocked, Some(KidsBlock::NoTmdb));
    assert!(told.picks.is_empty() && !told.stale);
}

/// TMDB stops answering while the ratings are asked for: "nothing fits" would send a child looking
/// for another mood, when what is missing is who says what is for children.
#[tokio::test]
async fn ratings_that_stop_coming_are_told_from_nothing_that_fits() {
    let mut w = World::new().await;
    let kid = {
        let store = w.store.lock().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        store.set_account_kids(kid, true).unwrap();
        kid
    };
    w.who = kid;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&w.tmdb)
        .await;
    for i in 0..8 {
        w.save(&format!("tt222{i}"), "movie");
    }
    let tmdb = w.service();
    let told = answer(w.from(&tmdb), kid, wish(None, None)).await.unwrap();
    assert!(told.picks.is_empty());
    assert_eq!(told.blocked, Some(KidsBlock::Resting));
}

/// TMDB is asked for films no longer than the time there is, by the mood's genres and nothing of
/// the profile's; with "Titles and posters in your language" off, for nothing.
#[tokio::test]
async fn tmdb_knows_what_is_short() {
    let w = World::new().await;
    Mock::given(method("GET"))
        .and(path("/discover/movie"))
        .and(query_param("with_runtime.lte", "95"))
        .and(query_param("with_genres", "35"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "results": [
                { "id": 7, "title": "Short and funny", "release_date": "2016-07-20",
                  "genre_ids": [35], "original_language": "en", "vote_count": 7000 }
            ]})),
        )
        .mount(&w.tmdb)
        .await;
    w.tmdb_get(
        "/movie/7/external_ids",
        json!({ "id": 7, "imdb_id": "tt2250" }),
    )
    .await;
    let w = w.with_comedies().await;
    let tmdb = w.service();
    let told = refresh(w.from(&tmdb), P, wish(90, Mood::Laugh))
        .await
        .unwrap();
    assert_eq!(ids(&told), ["tt2250"]);
    assert_eq!(told.picks[0].pick.minutes, Some(88));

    let quiet = World::new().await;
    let off = r#"{"localizedArt":false}"#;
    quiet
        .store
        .lock()
        .unwrap()
        .set_setting(keys::UI, off)
        .unwrap();
    let tmdb = quiet.service();
    refresh(quiet.from(&tmdb), P, wish(90, Mood::Laugh))
        .await
        .unwrap();
    assert!(quiet.tmdb.received_requests().await.unwrap().is_empty());
}

#[test]
fn the_lists_tmdb_is_asked_for() {
    let of = |w: Wish, kids: bool| -> Vec<(String, Vec<u32>, Option<u32>)> {
        let all = mixes(w, kids).into_iter();
        all.map(|m| (m.kind, m.genres, m.max_minutes)).collect()
    };
    let film = |g: &[u32], max| ("movie".to_owned(), g.to_vec(), max);
    let show = |g: &[u32]| ("series".to_owned(), g.to_vec(), None);
    // Nothing asked: "For you" asked better questions already.
    assert!(of(wish(None, None), false).is_empty());
    assert_eq!(of(wish(120, None), false), [film(&[], Some(125))]);
    assert_eq!(
        of(wish(None, Mood::World), false),
        [film(&[878], None), film(&[14], None), show(&[10765])]
    );
    // No film fits 45 minutes; TMDB has no horror series.
    assert_eq!(of(wish(45, Mood::Laugh), false), [show(&[35])]);
    assert!(of(wish(45, Mood::Scared), false).is_empty());
    assert_eq!(
        of(wish(90, Mood::Laugh), true),
        [film(&[35, 10751], Some(95)), show(&[35, 10751])]
    );
}
