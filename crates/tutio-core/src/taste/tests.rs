//! What each thing a profile does says about its taste, and what the page may say back.

use std::collections::HashMap;

use super::suggest::{self, Candidate, Did, Known, Knows, Page, Reason};
use super::*;
use crate::types::MetaPreview;

const NOW: i64 = 1_800_000_000;
const YEAR: u16 = 2027;

fn days(n: i64) -> i64 {
    NOW - n * DAY
}

fn title(id: &str, kind: &str) -> TitleHistory {
    TitleHistory {
        id: id.into(),
        kind: kind.into(),
        name: format!("Title {id}"),
        ..TitleHistory::default()
    }
}

fn movie(id: &str) -> TitleHistory {
    title(id, "movie")
}

fn series(id: &str) -> TitleHistory {
    title(id, "series")
}

impl TitleHistory {
    fn seen_at(mut self, item: &str, at: i64) -> Self {
        let item = if item.is_empty() {
            self.id.clone()
        } else {
            format!("{}:{item}", self.id)
        };
        self.seen.push((item, at));
        self
    }

    fn reached_at(mut self, item: &str, share: f64, at: i64) -> Self {
        let video = if item.is_empty() {
            self.id.clone()
        } else {
            format!("{}:{item}", self.id)
        };
        self.reached.push(Reached {
            video,
            share: Some(share),
            at,
        });
        self
    }

    /// `n` episodes watched, one a day, the last one at `at`.
    fn episodes(mut self, n: i64, at: i64) -> Self {
        for i in 0..n {
            self = self.seen_at(&format!("1:{}", i + 1), at - (n - 1 - i) * DAY);
        }
        self
    }

    fn saved(mut self, at: i64) -> Self {
        self.saved_at = Some(at);
        self
    }

    fn said(mut self, opinion: Opinion, at: i64) -> Self {
        self.opinion = Some((opinion, at));
        self
    }
}

fn facts(genres: &[&str], year: u16) -> Facts {
    Facts {
        genres: genres.iter().map(|g| (*g).to_owned()).collect(),
        year: Some(year),
        origin: Some("en".into()),
        ..Facts::default()
    }
}

/// The weight of one title alone.
fn weight_of(h: TitleHistory) -> f64 {
    evidence_of(h).map_or(0.0, |e| e.weight)
}

fn evidence_of(h: TitleHistory) -> Option<Evidence> {
    weigh(&[h], |_| None, NOW).pop()
}

fn weigh_with(history: &[TitleHistory], known: &HashMap<String, Facts>) -> Vec<Evidence> {
    weigh(history, |id| known.get(id), NOW)
}

#[test]
fn finished_is_the_same_share_as_everywhere_else() {
    assert_eq!(FINISHED, crate::store::FINISHED_AT);
}

#[test]
fn what_each_thing_done_with_a_film_says() {
    let finished = weight_of(movie("a").reached_at("", 0.95, days(1)));
    let marked = weight_of(movie("a").seen_at("", days(1)));
    let started = weight_of(movie("a").reached_at("", 0.08, days(2)));
    let left = weight_of(movie("a").reached_at("", 0.08, days(40)));
    let half_now = weight_of(movie("a").reached_at("", 0.6, days(1)));
    let half_then = weight_of(movie("a").reached_at("", 0.6, days(90)));
    let saved = weight_of(movie("a").saved(days(1)));
    assert!(finished > 0.9 && (finished - marked).abs() < 1e-9);
    assert_eq!(started, 0.0, "a few minutes in, days ago: nothing yet");
    assert!(left < -0.3, "a few minutes in and weeks alone: {left}");
    assert!(half_now > half_then && half_then > 0.0);
    assert!(saved > 0.0 && saved < half_now, "meant to is not did");
    // The next episode the player queues (position 0) isn't watched.
    assert_eq!(weight_of(movie("a").reached_at("", 0.0, days(1))), 0.0);
}

/// An import brings the place in a series and not the marks of the episodes before it: being
/// far into it is no sign of having left it, whatever that episode's own share says.
#[test]
fn a_series_left_far_in_was_not_tried_once() {
    let of = |item: &str, share: f64| {
        let h = series("tt1").reached_at(item, share, days(40));
        evidence_of(h.saved(days(90))).map(|e| (e.how, e.weight))
    };
    for (item, share) in [("3:5", 0.1), ("3:5", 0.3), ("2:1", 0.02), ("1:2", 0.1)] {
        let (how, weight) = of(item, share).unwrap();
        assert!(how == How::Started && weight > 0.0, "{item}: {weight}");
    }
    let alone = series("tt1").reached_at("3:5", 0.1, days(40));
    assert_eq!(evidence_of(alone), None, "nothing for nor against");
    // Its last episode watched to the end, which marks that one alone.
    let (how, weight) = of("3:5", 1.0).unwrap();
    assert!(how == How::Episodes && weight > 0.0, "{weight}");
    for item in ["1:1", "0:4"] {
        let (how, weight) = of(item, 0.1).unwrap();
        assert!(how == How::Left && weight < 0.0, "{item}: {weight}");
    }
    let anime = |item: &str| {
        let h = series("kitsu:12").reached_at(item, 0.1, days(40));
        evidence_of(h.saved(days(90))).unwrap().how
    };
    assert_eq!((anime("5"), anime("1")), (How::Started, How::Left));
}

#[test]
fn many_episodes_against_one_tried_once() {
    let one = evidence_of(series("s").episodes(1, days(60))).unwrap();
    assert_eq!(one.how, How::Left);
    assert!(one.weight < -0.1);
    let one_yesterday = weight_of(series("s").episodes(1, days(1)));
    assert!(one_yesterday > 0.0, "it may well go on");
    let few = weight_of(series("s").episodes(3, days(1)));
    let season = weight_of(series("s").episodes(10, days(1)));
    let binge = weight_of(series("s").episodes(200, days(1)));
    assert!(one_yesterday < few && few < season);
    assert!(
        binge < season * 1.15 && binge < 1.3,
        "200 episodes are still one series: {binge} next to {season}"
    );
}

#[test]
fn watching_again_counts_more() {
    let once = weight_of(movie("a").seen_at("", days(30)));
    let again = weight_of(
        movie("a")
            .seen_at("", days(30))
            .reached_at("", 0.4, days(1)),
    );
    assert!(again > once * 1.2, "{again} next to {once}");
    // The same evening is the end of the same watching, not a second one.
    let evening = weight_of(
        movie("a")
            .seen_at("", days(30))
            .reached_at("", 0.4, days(30) + 600),
    );
    assert!((evening - once).abs() < 0.01);
}

#[test]
fn recent_counts_more_and_old_never_vanishes() {
    let at = |d| weight_of(movie("a").seen_at("", days(d)));
    assert!(at(1) > at(90) && at(90) > at(400));
    assert!(at(4000) > 0.3, "ten years later it still counts");
    assert!(at(4000) >= LIKED);
}

#[test]
fn a_hand_made_choice_decides() {
    let picked = evidence_of(movie("a").said(Opinion::Like, days(1))).unwrap();
    assert_eq!(picked.how, How::Liked);
    assert!(picked.weight > 0.9);
    let refused = evidence_of(
        movie("a")
            .seen_at("", days(1))
            .saved(days(1))
            .said(Opinion::NotInterested, days(1)),
    )
    .unwrap();
    assert_eq!(refused.how, How::Refused);
    assert!(refused.weight < -0.9);
    // Picked and really watched: the reason may say so.
    let both = evidence_of(
        movie("a")
            .reached_at("", 0.99, days(5))
            .said(Opinion::Like, days(1)),
    )
    .unwrap();
    assert_eq!(both.how, How::Finished);
}

/// "Finished" is said only of what was played here to the end.
#[test]
fn how_a_title_is_known_is_the_truth() {
    let how = |h: TitleHistory| evidence_of(h).unwrap().how;
    assert_eq!(how(movie("a").reached_at("", 0.95, days(1))), How::Finished);
    assert_eq!(how(movie("a").seen_at("", days(1))), How::Watched);
    assert_eq!(how(series("s").episodes(4, days(1))), How::Episodes);
    let known = HashMap::from([(
        "s".to_owned(),
        Facts {
            episodes: 4,
            ..facts(&["Drama"], 2020)
        },
    )]);
    let all = weigh_with(&[series("s").episodes(4, days(1))], &known);
    assert_eq!(all[0].how, How::Watched, "every episode, by marks alone");
    let played = series("s")
        .episodes(4, days(1))
        .reached_at("1:4", 1.0, days(1));
    assert_eq!(weigh_with(&[played], &known)[0].how, How::Finished);
}

/// An import dates everything with the moment it ran: that date isn't believed, and the whole
/// of it can't outweigh what was watched since.
#[test]
fn an_import_is_undated_and_does_not_drown_the_rest() {
    let mut known = HashMap::new();
    let mut history = Vec::new();
    for i in 0..200 {
        let id = format!("old{i}");
        known.insert(id.clone(), facts(&["Comedy"], 1995));
        history.push(movie(&id).seen_at("", days(1) + i % 60));
    }
    for i in 0..12 {
        let id = format!("new{i}");
        known.insert(id.clone(), facts(&["Horror"], 2020));
        history.push(movie(&id).seen_at("", days(2 + 3 * i)));
    }
    let evidence = weigh_with(&history, &known);
    let old = evidence.iter().find(|e| e.id == "old7").unwrap();
    assert_eq!(old.at, None);
    assert!(old.weight >= LIKED, "each is still a title they liked");
    let mass = |prefix: &str| -> f64 {
        evidence
            .iter()
            .filter(|e| e.id.starts_with(prefix))
            .map(|e| e.mass)
            .sum()
    };
    assert!(
        mass("old") < mass("new") * 0.7,
        "half, once there is as much"
    );
    let taste = Taste::read(&evidence);
    assert_eq!(taste.top_genres()[0], "Horror");
    assert!(taste.genre("Comedy") > 0.0, "the old taste is there too");
}

/// Marks made in bulk one evening are the same case; a real evening of films isn't.
#[test]
fn a_few_titles_in_one_evening_are_believed() {
    let few: Vec<_> = (0..4)
        .map(|i| movie(&format!("m{i}")).seen_at("", days(3) + i * 60))
        .collect();
    assert!(weigh(&few, |_| None, NOW).iter().all(|e| e.at.is_some()));
    let many: Vec<_> = (0..30)
        .map(|i| movie(&format!("m{i}")).seen_at("", days(3) + i * 8))
        .collect();
    assert!(weigh(&many, |_| None, NOW).iter().all(|e| e.at.is_none()));
}

#[test]
fn drama_says_less_than_horror() {
    let mut known = HashMap::new();
    let mut history = Vec::new();
    for i in 0..8 {
        let id = format!("m{i}");
        let genre: &[&str] = if i < 4 { &["Horror"] } else { &["Drama"] };
        known.insert(id.clone(), facts(genre, 2020));
        history.push(movie(&id).seen_at("", days(i)));
    }
    let taste = Taste::read(&weigh_with(&history, &known));
    assert!(taste.genre("Horror") > 0.5);
    assert!(taste.genre("Drama") < 0.1, "half of everything is a drama");
}

#[test]
fn dropping_every_romance_pushes_romance_down() {
    let mut known = HashMap::new();
    let mut history = Vec::new();
    for i in 0..6 {
        let id = format!("r{i}");
        known.insert(id.clone(), facts(&["Romance", "Comedy"], 2020));
        history.push(movie(&id).reached_at("", 0.05, days(60 + 10 * i)));
    }
    for i in 0..8 {
        let id = format!("c{i}");
        known.insert(id.clone(), facts(&["Comedy"], 2020));
        history.push(movie(&id).seen_at("", days(4 * i)));
    }
    let taste = Taste::read(&weigh_with(&history, &known));
    assert!(taste.genre("Romance") < -0.5);
    assert!(taste.genre("Comedy") > 0.0);
    let fit = |g: &[&str]| taste.fit(&facts(g, 2020), "movie");
    assert!(fit(&["Comedy"]) > fit(&["Comedy", "Romance"]) + 0.5);
}

#[test]
fn a_person_needs_two_titles() {
    let with = |genres: &[&str], cast: &[&str]| Facts {
        cast: cast.iter().map(|c| (*c).to_owned()).collect(),
        ..facts(genres, 2020)
    };
    let known = HashMap::from([
        ("a".to_owned(), with(&["Drama"], &["Pedro Pascal", "Once"])),
        ("b".to_owned(), with(&["Action"], &["Pedro Pascal"])),
    ]);
    let history = [
        movie("a").seen_at("", days(1)),
        movie("b").seen_at("", days(9)),
    ];
    let taste = Taste::read(&weigh_with(&history, &known));
    let people: Vec<_> = taste.top_people().iter().map(|p| p.name.clone()).collect();
    assert_eq!(people, ["Pedro Pascal"]);
    assert_eq!(taste.person("PEDRO PASCAL").unwrap().titles.len(), 2);
}

/// What an add-on's title page says, as Cinemeta writes it.
#[test]
fn facts_come_from_a_title_page() {
    let meta: Meta = serde_json::from_value(serde_json::json!({
        "id": "tt1", "type": "series", "name": "A", "genres": ["Drama", "Science Fiction", "Short"],
        "cast": ["Josh O&apos;Connor", " ", "B"], "director": null, "country": "France, Belgium",
        "runtime": "1h 5min", "releaseInfo": "2017–2020", "videos": [
            { "id": "tt1:0:1", "season": 0, "episode": 1 },
            { "id": "tt1:1:1", "season": 1, "episode": 1 },
            { "id": "tt1:1:2", "season": 1, "episode": 2 }
        ]
    }))
    .unwrap();
    assert_eq!(
        Facts::of(&meta),
        Facts {
            genres: vec!["Drama".into(), "Sci-Fi".into()],
            cast: vec!["Josh O'Connor".into(), "B".into()],
            director: vec![],
            year: Some(2017),
            origin: Some("fr".into()),
            episodes: 2,
            minutes: Some(65),
        }
    );
}

/// The same cases as the interface's `runtimeMinutes` (`playback.test.ts`).
#[test]
fn a_length_is_read_as_add_ons_write_it() {
    for (runtime, want) in [
        ("45 min", Some(45)),
        ("1h 30min", Some(90)),
        ("2h", Some(120)),
        ("2 h 5 m", Some(125)),
        (" 90 ", Some(90)),
        ("0 min", None),
        ("", None),
        ("N/A", None),
        ("90 to 120", None),
    ] {
        assert_eq!(minutes_of(runtime), want, "{runtime:?}");
    }
}

#[test]
fn a_country_is_read_as_its_language() {
    for (country, want) in [
        ("South Korea", Some("ko")),
        ("Germany, United States", Some("de")),
        ("United States, Germany", Some("en")),
        ("Brazil", Some("pt")),
        ("Atlantis", None),
        ("", None),
    ] {
        assert_eq!(origin_of_country(country).as_deref(), want, "{country}");
    }
    assert_eq!(year_of(Some("2017–2020")), Some(2017));
    assert_eq!(year_of(Some("soon")), None);
    assert_eq!(year_of(Some("ação")), None, "not a year, and not a panic");
}

// ---- the page ---------------------------------------------------------------------------------

fn candidate(id: &str, kind: &str, f: Facts, fame: f64) -> Candidate {
    Candidate {
        meta: MetaPreview {
            id: id.into(),
            kind: kind.into(),
            name: format!("New {id}"),
            poster: Some(format!("https://img/{id}.jpg")),
            poster_shape: None,
            background: Some(format!("https://img/{id}-wide.jpg")),
            logo: None,
            description: None,
            release_info: f.year.map(|y| y.to_string()),
            imdb_rating: Some("7.5".into()),
            genres: f.genres.clone(),
            moviedb_id: None,
        },
        facts: f,
        fame,
        after: Vec::new(),
    }
}

/// A crime series fan: five of them watched, one finished here.
fn crime_fan() -> (Vec<TitleHistory>, HashMap<String, Facts>) {
    let mut known = HashMap::new();
    let mut history = Vec::new();
    for i in 0..7 {
        let id = format!("crime{i}");
        known.insert(
            id.clone(),
            Facts {
                episodes: 8,
                ..facts(&["Crime", "Drama", "Mystery"], 2012 + i as u16)
            },
        );
        history.push(series(&id).episodes(8, days(5 + 20 * i)).reached_at(
            "1:8",
            1.0,
            days(5 + 20 * i),
        ));
    }
    (history, known)
}

fn catalogue() -> Vec<Candidate> {
    let mut all = Vec::new();
    for i in 0..30u16 {
        let fame = 1.0 - f64::from(i) / 40.0;
        let f = |g: &[&str], y: u16| facts(g, y);
        all.push(candidate(
            &format!("c{i}"),
            "series",
            f(&["Crime", "Drama", "Mystery"], 2010 + i % 10),
            fame * 0.6,
        ));
        all.push(candidate(
            &format!("r{i}"),
            "movie",
            f(&["Romance", "Comedy"], 2000 + i),
            fame,
        ));
        all.push(candidate(
            &format!("k{i}"),
            "movie",
            f(&["Animation", "Family"], 1995 + i),
            fame,
        ));
    }
    all
}

fn page_of(
    history: &[TitleHistory],
    known: &HashMap<String, Facts>,
    catalogue: &[Candidate],
) -> Page {
    let evidence = weigh_with(history, known);
    let taste = Taste::read(&evidence);
    let mut mine = Known::default();
    for h in history {
        let year = known.get(&h.id).and_then(|f| f.year);
        mine.add(&h.id, &h.name, &h.kind, year);
    }
    suggest::page(&evidence, &taste, catalogue, &mine, YEAR)
}

fn shown(page: &Page) -> Vec<&str> {
    page.rows
        .iter()
        .flat_map(|r| r.items.iter().map(|m| m.id.as_str()))
        .collect()
}

#[test]
fn the_page_is_about_what_they_watch() {
    let (history, known) = crime_fan();
    let page = page_of(&history, &known, &catalogue());
    assert_eq!(page.knows, Knows::Enough);
    assert_eq!(page.known, 7);
    assert!(page.best[0].meta.id.starts_with('c'));
    assert!(!page.rows.is_empty());
    for id in shown(&page) {
        assert!(id.starts_with('c'), "{id} has nothing to do with them");
    }
    // No title twice, and the opening isn't repeated below.
    let mut all = shown(&page);
    all.push(&page.best[0].meta.id);
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), n);
}

/// Every reason holds when checked against the history it names.
/// Two titles watched, each with its own lookalikes: one of the two rows says what the opening
/// just said, and it isn't the first.
#[test]
fn the_first_row_does_not_repeat_the_opening() {
    for best in ["Crime", "Animation"] {
        let mut known = HashMap::new();
        let mut history = Vec::new();
        let mut all = Vec::new();
        for (at, genres) in [["Crime", "Mystery"], ["Animation", "Family"]]
            .iter()
            .enumerate()
        {
            let id = format!("{at}");
            known.insert(id.clone(), facts(genres, 2015));
            history.push(movie(&id).seen_at("", days(3)));
            for i in 0..12u16 {
                let fame = if genres[0] == best && i == 0 {
                    1.0
                } else {
                    0.5
                };
                let id = format!("{}{i}", genres[0]);
                all.push(candidate(&id, "movie", facts(genres, 2015), fame));
            }
        }
        let page = page_of(&history, &known, &all);
        assert!(page.rows.len() > 1, "{best}: {:?}", page.rows);
        assert_ne!(page.rows[0].reason, page.best[0].reason, "{best}");
        assert!(page.rows.iter().any(|r| r.reason == page.best[0].reason));
    }
}

#[test]
fn reasons_are_facts() {
    let (history, known) = crime_fan();
    let page = page_of(&history, &known, &catalogue());
    let reasons = page
        .rows
        .iter()
        .map(|r| &r.reason)
        .chain(page.best.iter().map(|b| &b.reason));
    for reason in reasons {
        match reason {
            Reason::Title { how, id, name, .. } => {
                let h = history.iter().find(|h| h.id == *id).unwrap();
                assert_eq!((&h.name, *how), (name, Did::Finished));
            }
            Reason::Genre {
                genre,
                kind,
                decade,
                finished,
                count,
            } => {
                let of = history
                    .iter()
                    .filter(|h| h.kind == *kind)
                    .filter(|h| known[&h.id].genres.contains(genre))
                    .filter(|h| decade.is_none() || known[&h.id].decade() == *decade)
                    .count();
                assert_eq!(of, *count);
                assert!(*finished && of >= 3);
            }
            other => panic!("nothing in this history says {other:?}"),
        }
    }
}

#[test]
fn a_genre_marked_as_seen_is_not_said_to_be_finished() {
    let (mut history, known) = crime_fan();
    for h in &mut history {
        h.reached.clear();
    }
    let page = page_of(&history, &known, &catalogue());
    for row in &page.rows {
        if let Reason::Genre { finished, .. } = row.reason {
            assert!(!finished);
        }
    }
}

#[test]
fn nothing_known_shows_up_again() {
    let (mut history, mut known) = crime_fan();
    let mut all = catalogue();
    // Seen, in progress, saved, refused, picked.
    history.push(series("c0").episodes(3, days(2)));
    history.push(series("c1").reached_at("1:1", 0.3, days(1)));
    history.push(series("c2").saved(days(1)));
    history.push(series("c3").said(Opinion::NotInterested, days(1)));
    history.push(series("c4").said(Opinion::Like, days(1)));
    // The same series under another add-on's id, same name and year; a remake is another one.
    let mut twin = series("other:9");
    twin.name = "NEW c5".into();
    known.insert("other:9".into(), facts(&["Crime"], 2015));
    history.push(twin.saved(days(3)));
    all.push(candidate(
        "c5-remake",
        "series",
        facts(&["Crime"], 2025),
        0.5,
    ));
    all.last_mut().unwrap().meta.name = "New c5".into();
    // Next year's.
    all.push(candidate(
        "soon",
        "series",
        facts(&["Crime"], YEAR + 1),
        1.0,
    ));
    let page = page_of(&history, &known, &all);
    let mut ids = shown(&page);
    ids.extend(page.best.iter().map(|b| b.meta.id.as_str()));
    for hidden in ["c0", "c1", "c2", "c3", "c4", "c5", "soon"] {
        assert!(!ids.contains(&hidden), "{hidden}");
    }
}

#[test]
fn not_interested_pushes_similar_titles_down() {
    let (mut history, mut known) = crime_fan();
    for i in 0..4 {
        let id = format!("k{i}");
        known.insert(id.clone(), facts(&["Animation", "Family"], 2010));
        history.push(movie(&id).seen_at("", days(3 + i)));
    }
    let position = |history: &[TitleHistory], known: &HashMap<String, Facts>| {
        let evidence = weigh_with(history, known);
        let taste = Taste::read(&evidence);
        let mine = Known::default();
        let best = suggest::best_of(catalogue(), &evidence, &taste, &mine, 90);
        best.iter()
            .position(|c| c.meta.id == "k20")
            .expect("in the list")
    };
    let before = position(&history, &known);
    for i in 4..7 {
        let id = format!("k{i}");
        known.insert(id.clone(), facts(&["Animation", "Family"], 2015));
        history.push(movie(&id).said(Opinion::NotInterested, days(0)));
    }
    assert!(position(&history, &known) > before);
}

#[test]
fn too_little_to_go_by_says_so() {
    let known = HashMap::from([
        ("a".to_owned(), facts(&["Crime", "Mystery"], 2015)),
        ("b".to_owned(), facts(&["Crime", "Mystery"], 2016)),
        ("c".to_owned(), facts(&["Crime", "Mystery"], 2017)),
    ]);
    let one = [series("a").episodes(8, days(1))];
    let page = page_of(&one, &known, &catalogue());
    assert_eq!(page.knows, Knows::Cold);
    assert!(page.rows.is_empty() && page.best.is_empty());
    // Three picks are enough to start, and what isn't taste is called popular.
    let picks = [
        series("a").said(Opinion::Like, days(0)),
        series("b").said(Opinion::Like, days(0)),
        series("c").said(Opinion::Like, days(0)),
    ];
    let page = page_of(&picks, &known, &catalogue());
    assert_eq!(page.knows, Knows::Thin);
    assert!(!page.best.is_empty());
    assert!(matches!(page.rows.last().unwrap().reason, Reason::Popular));
    assert!(
        page.rows.iter().any(|r| matches!(
            r.reason,
            Reason::Title {
                how: Did::Liked,
                ..
            }
        )),
        "a pick is said to be a pick"
    );
}

/// "Directed by" is said of what they directed and "With" of what they are in, whatever the
/// profile knows them for.
#[test]
fn a_person_is_credited_for_what_they_did_in_each_title() {
    let credited = |director: &[&str], cast: &[&str], genre: &str| Facts {
        director: director.iter().map(|n| (*n).to_owned()).collect(),
        cast: cast.iter().map(|n| (*n).to_owned()).collect(),
        ..facts(&[genre], 2015)
    };
    let who = "Greta Gerwig";
    for directs in [true, false] {
        let theirs = |genre: &str| {
            if directs {
                credited(&[who], &["Somebody"], genre)
            } else {
                credited(&["Somebody"], &[who], genre)
            }
        };
        let known = HashMap::from([
            ("a".to_owned(), theirs("War")),
            ("b".to_owned(), theirs("Musical")),
        ]);
        let history = [
            movie("a").seen_at("", days(1)),
            movie("b").seen_at("", days(9)),
        ];
        let mut all = Vec::new();
        for i in 0..4 {
            let directed = credited(&[who], &["Else"], "Western");
            let acted = credited(&["Else"], &[who], "Western");
            all.push(candidate(&format!("directed{i}"), "movie", directed, 0.5));
            all.push(candidate(&format!("acted{i}"), "movie", acted, 0.5));
        }
        // Both: what the profile knows them for.
        all.push(candidate(
            "both",
            "movie",
            credited(&[who], &[who], "Western"),
            0.5,
        ));
        let page = page_of(&history, &known, &all);
        let said = |reason: &Reason| match reason {
            Reason::Person { directs, .. } => *directs,
            other => panic!("{other:?}"),
        };
        assert!(!page.best.is_empty());
        for b in &page.best {
            let truth = match b.meta.id.as_str() {
                "both" => directs,
                id => id.starts_with("directed"),
            };
            assert_eq!(said(&b.reason), truth, "{}", b.meta.id);
        }
        let row = &page.rows[0];
        assert_eq!(said(&row.reason), directs);
        let other = if directs { "acted" } else { "directed" };
        for m in &row.items {
            assert!(
                !m.id.starts_with(other),
                "{} in a row that says {directs}",
                m.id
            );
        }
    }
}

/// A profile whose titles nobody could tell anything about has no taste to go by.
#[test]
fn titles_without_facts_say_nothing() {
    let history: Vec<_> = (0..10)
        .map(|i| movie(&format!("x{i}")).seen_at("", days(i)))
        .collect();
    let page = page_of(&history, &HashMap::new(), &catalogue());
    assert_eq!((page.knows, page.known), (Knows::Cold, 0));
}

#[test]
fn a_thin_catalogue_gives_no_thin_rows() {
    let (history, known) = crime_fan();
    let few: Vec<_> = catalogue().into_iter().take(9).collect();
    let page = page_of(&history, &known, &few);
    assert!(page.rows.is_empty(), "three titles are not a row");
    assert_eq!(page.best.len(), 3, "but they are still worth showing");
}

/// Two tastes in one profile both get on the page.
#[test]
fn two_tastes_are_both_there() {
    let (mut history, mut known) = crime_fan();
    for i in 0..6 {
        let id = format!("kid{i}");
        known.insert(id.clone(), facts(&["Animation", "Family"], 2005 + i as u16));
        history.push(movie(&id).seen_at("", days(4 + 9 * i)));
    }
    let page = page_of(&history, &known, &catalogue());
    let ids = shown(&page);
    let of = |p: char| ids.iter().filter(|i| i.starts_with(p)).count();
    assert!(of('c') >= 6 && of('k') >= 6, "{} and {}", of('c'), of('k'));
    assert_eq!(of('r'), 0);
}

#[test]
fn a_saga_does_not_take_over_the_opening() {
    let (history, known) = crime_fan();
    let mut all = Vec::new();
    for i in 0..5u16 {
        let mut c = candidate(
            &format!("saga{i}"),
            "series",
            facts(&["Crime", "Drama", "Mystery"], 2014),
            0.9,
        );
        c.meta.name = format!("Law & Order: Part {i}");
        all.push(c);
    }
    all.extend(catalogue());
    let page = page_of(&history, &known, &all);
    let of_saga = page.best.iter().filter(|b| b.meta.id.starts_with("saga"));
    assert!(of_saga.count() <= 2, "{:?}", page.best);
    for (a, b, same) in [
        (
            "Harry Potter and the Goblet of Fire",
            "Harry Potter and the Half-Blood Prince",
            true,
        ),
        ("Naruto", "Naruto: Shippuden", true),
        (
            "The Lord of the Rings: The Two Towers",
            "The Lord of the Flies",
            false,
        ),
        ("Dark", "Dark Matter", false),
        ("The Office", "The Offer", false),
        ("", "", false),
    ] {
        assert_eq!(suggest::same_saga(a, b), same, "{a} / {b}");
    }
}

/// Rows that stand on the same few titles are one row.
#[test]
fn the_same_titles_do_not_make_two_genre_rows() {
    let mut known = HashMap::new();
    let mut history = Vec::new();
    for i in 0..6 {
        let id = format!("m{i}");
        known.insert(id.clone(), facts(&["Action", "Adventure", "Sci-Fi"], 2012));
        history.push(movie(&id).seen_at("", days(3 * i)));
    }
    let all: Vec<_> = (0..60)
        .map(|i| {
            let f = facts(&["Action", "Adventure", "Sci-Fi"], 2010 + i % 12);
            candidate(&format!("c{i}"), "movie", f, 0.5)
        })
        .collect();
    let page = page_of(&history, &known, &all);
    let genre = page
        .rows
        .iter()
        .filter(|r| matches!(r.reason, Reason::Genre { .. }));
    assert_eq!(genre.count(), 1);
}

#[test]
fn starters_are_varied_and_out_already() {
    let mut all = catalogue();
    all.push(candidate("soon", "movie", facts(&["Horror"], YEAR), 1.0));
    let list = suggest::starters(&all, YEAR, 12);
    assert_eq!(list.len(), 12);
    let of = |p: char| list.iter().filter(|m| m.id.starts_with(p)).count();
    for p in ['c', 'r', 'k'] {
        assert!((3..=6).contains(&of(p)), "{p}: {}", of(p));
    }
    assert!(!list.iter().any(|m| m.id == "soon"));
}

/// What a candidate says survives being kept and read back, and an old file's missing fields.
#[test]
fn candidates_are_kept_as_json() {
    let c = candidate("a", "movie", facts(&["Horror"], 2020), 0.4);
    let json = serde_json::to_string(&c).unwrap();
    assert_eq!(serde_json::from_str::<Candidate>(&json).unwrap(), c);
    let old = r#"{"meta":{"id":"a","type":"movie","name":"A"}}"#;
    let read: Candidate = serde_json::from_str(old).unwrap();
    assert!(read.facts.is_empty() && read.after.is_empty());
}
