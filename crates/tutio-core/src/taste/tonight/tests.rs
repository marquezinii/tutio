//! What each mood takes in, what fits the time, and which titles answer an evening.

use std::collections::HashMap;

use super::super::suggest::Did;
use super::super::{Opinion, Reached, TitleHistory, weigh};
use super::*;

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 24 * 3600;
const YEAR: u16 = 2027;

fn facts(genres: &[&str], year: u16, minutes: u32) -> Facts {
    Facts {
        genres: genres.iter().map(|g| (*g).to_owned()).collect(),
        year: Some(year),
        origin: Some("en".into()),
        minutes: (minutes > 0).then_some(minutes),
        ..Facts::default()
    }
}

fn title(id: &str, kind: &str, facts: Facts, fame: f64, rating: Option<&str>) -> Candidate {
    Candidate {
        meta: MetaPreview {
            id: id.into(),
            kind: kind.into(),
            name: format!("Title of {id}"),
            poster: None,
            poster_shape: None,
            background: None,
            logo: None,
            description: None,
            release_info: None,
            imdb_rating: rating.map(str::to_owned),
            genres: facts.genres.clone(),
            moviedb_id: None,
        },
        facts,
        fame,
        after: Vec::new(),
    }
}

/// A profile and what is at hand for it.
#[derive(Default)]
struct Evening {
    history: Vec<TitleHistory>,
    facts: HashMap<String, Facts>,
    candidates: Vec<Candidate>,
    open: Vec<Open>,
}

impl Evening {
    /// Films finished here, one every three days, the first one yesterday.
    fn finished(mut self, films: &[(&str, &[&str])]) -> Self {
        for (i, (id, genres)) in films.iter().enumerate() {
            let at = NOW - (1 + 3 * i as i64) * DAY;
            self.facts.insert((*id).into(), facts(genres, 2015, 110));
            self.history.push(TitleHistory {
                id: (*id).into(),
                kind: "movie".into(),
                name: format!("Title of {id}"),
                reached: vec![Reached {
                    video: (*id).into(),
                    share: Some(1.0),
                    at,
                }],
                ..TitleHistory::default()
            });
        }
        self
    }

    fn saved(mut self, id: &str, f: Facts, days_ago: i64) -> Self {
        self.facts.insert(id.into(), f);
        self.history.push(TitleHistory {
            id: id.into(),
            kind: "movie".into(),
            name: format!("Title of {id}"),
            saved_at: Some(NOW - days_ago * DAY),
            ..TitleHistory::default()
        });
        self
    }

    fn said(mut self, id: &str, f: Facts, opinion: Opinion) -> Self {
        self.facts.insert(id.into(), f);
        self.history.push(TitleHistory {
            id: id.into(),
            kind: "movie".into(),
            name: format!("Title of {id}"),
            opinion: Some((opinion, NOW - DAY)),
            ..TitleHistory::default()
        });
        self
    }

    /// Begun two days ago, with `left` minutes to go.
    fn open(mut self, id: &str, f: Facts, share: f64, left: Option<u32>, days_ago: i64) -> Self {
        self.facts.insert(id.into(), f.clone());
        self.history.push(TitleHistory {
            id: id.into(),
            kind: "movie".into(),
            name: format!("Title of {id}"),
            reached: vec![Reached {
                video: id.into(),
                share: Some(share),
                at: NOW - days_ago * DAY,
            }],
            ..TitleHistory::default()
        });
        self.open.push(Open {
            title: title(id, "movie", f, 0.0, None),
            left,
        });
        self
    }

    fn with(mut self, candidates: Vec<Candidate>) -> Self {
        self.candidates.extend(candidates);
        self
    }

    /// Runs `f` on the table the app would lay out.
    fn table<T>(&self, f: impl FnOnce(&Table<'_>) -> T) -> T {
        let evidence = weigh(&self.history, |id| self.facts.get(id), NOW);
        let taste = Taste::read(&evidence);
        let mut known = Known::default();
        for h in &self.history {
            let year = self.facts.get(&h.id).and_then(|f| f.year);
            known.add(&h.id, &h.name, &h.kind, year);
        }
        let saved: Vec<Saved> = evidence
            .iter()
            .filter(|e| e.how == How::Saved)
            .map(|e| Saved {
                title: title(&e.id, &e.kind, e.facts.clone(), 0.0, None),
                at: e.at,
            })
            .collect();
        f(&Table {
            evidence: &evidence,
            taste: &taste,
            candidates: &self.candidates,
            saved: &saved,
            open: &self.open,
            known: &known,
            this_year: YEAR,
        })
    }

    fn picks(&self, minutes: Option<u32>, mood: Option<Mood>) -> Vec<Pick> {
        self.picks_on(0, minutes, mood)
    }

    fn picks_on(&self, evening: i64, minutes: Option<u32>, mood: Option<Mood>) -> Vec<Pick> {
        let ask = Ask {
            minutes,
            mood,
            evening,
        };
        self.table(|t| picks(t, &ask))
    }

    fn unread(&self, minutes: Option<u32>, mood: Option<Mood>, asked: &[&str]) -> Vec<String> {
        let ask = Ask {
            minutes,
            mood,
            evening: 0,
        };
        self.table(|t| unread(t, &ask, |id| asked.contains(&id), 6))
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    }
}

fn ids(picks: &[Pick]) -> Vec<&str> {
    picks.iter().map(|p| p.meta.id.as_str()).collect()
}

fn at(picks: &[Pick], place: Place) -> &Pick {
    picks
        .iter()
        .find(|p| p.place == place)
        .unwrap_or_else(|| panic!("nothing at {place:?}: {:?}", ids(picks)))
}

const CRIME: &[&str] = &["Crime", "Drama", "Thriller"];

/// Finishes crime films, and has a bit of everything at hand.
fn crime_fan() -> Evening {
    let mut all = Vec::new();
    for i in 0..6 {
        let fame = 0.9 - 0.1 * f64::from(i);
        let y = 2005 + i as u16;
        let mut add = |name: &str, genres: &[&str], minutes: u32, rating: &str| {
            all.push(title(
                &format!("{name}{i}"),
                "movie",
                facts(genres, y, minutes),
                fame,
                Some(rating),
            ));
        };
        add("crime", CRIME, 115 + i, "7.6");
        add("laugh", &["Comedy"], 88 + i, "7.2");
        add("dramedy", &["Comedy", "Drama"], 100 + i, "7.4");
        add("nature", &["Documentary"], 50 + i, "8.1");
        add("space", &["Sci-Fi", "Adventure"], 140 + i, "7.9");
        add("scary", &["Horror"], 95 + i, "6.2");
    }
    Evening::default()
        .finished(&[("f1", CRIME), ("f2", CRIME), ("f3", CRIME), ("f4", CRIME)])
        .with(all)
}

// ---- moods -------------------------------------------------------------------------------------

#[test]
fn a_mood_is_a_rule_over_genres() {
    let of = |genres: &[&str]| -> Vec<Mood> {
        let f = facts(genres, 2020, 100);
        Mood::ALL
            .into_iter()
            .filter(|m| m.fit(&f).is_some())
            .collect()
    };
    use Mood::*;
    for (genres, want) in [
        (&["Comedy"][..], &[Laugh, Light][..]),
        (&["Comedy", "Drama", "Romance"], &[Laugh, Light, Moved]),
        (&["Comedy", "Horror"], &[Scared]),
        (&["Comedy", "Crime"], &[Laugh]),
        (&["Drama", "Thriller", "Crime"], &[Edge]),
        (&["Horror", "Thriller"], &[Edge, Scared]),
        (&["Drama", "Romance"], &[Moved]),
        (&["Drama", "War"], &[Moved]),
        (&["Animation", "Family", "Adventure"], &[Light]),
        (&["Sci-Fi", "Action"], &[World]),
        (&["Fantasy", "Horror"], &[Scared, World]),
        (&["Documentary", "Crime"], &[Learn]),
        (&["Action"], &[]),
        // Contestants aren't a film to laugh or to learn with.
        (&["Comedy", "Reality-TV"], &[]),
        // Nobody says what it is: it isn't passed for anything.
        (&[], &[]),
    ] {
        assert_eq!(of(genres), want, "{genres:?}");
    }
    let comedy = |g: &[&str]| Laugh.fit(&facts(g, 2020, 100)).unwrap();
    assert!(comedy(&["Comedy"]) > comedy(&["Comedy", "Drama"]));
}

#[test]
fn a_mood_is_looked_for_where_it_is() {
    for mood in Mood::ALL {
        let lead = mood.genres()[0];
        assert!(mood.fit(&facts(&[lead], 2020, 100)).is_some(), "{mood:?}");
        for g in mood.genres() {
            let name = super::super::genres::read_all(&[*g]);
            assert_eq!(name, [*g], "not one of taste's genres");
        }
        // The cache key and the interface use one word.
        let said = serde_json::to_value(mood).unwrap();
        assert_eq!(said, mood.name());
    }
}

#[test]
fn children_are_not_offered_fear() {
    assert_eq!(Mood::offered(false), Mood::ALL);
    let kids = Mood::offered(true);
    assert!(!kids.contains(&Mood::Scared) && !kids.contains(&Mood::Edge));
    assert!(kids.contains(&Mood::Laugh) && kids.contains(&Mood::World));
}

// ---- time --------------------------------------------------------------------------------------

#[test]
fn only_a_known_length_fits_a_limit() {
    let fits = |limit: u32, minutes: Option<u32>| {
        let ask = Ask {
            minutes: Some(limit),
            ..Ask::default()
        };
        ask.time(minutes, false).is_some()
    };
    assert!(fits(90, Some(90)));
    // The last minutes are the end credits.
    assert!(fits(90, Some(95)) && !fits(90, Some(96)));
    assert!(!fits(90, None), "a length nobody knows is never guessed");
    assert!(!fits(90, Some(0)));
    // With all the time in the world, everything does.
    assert!(Ask::default().time(None, false).is_some());
}

#[test]
fn what_fills_the_evening_goes_first() {
    let ask = Ask {
        minutes: Some(120),
        ..Ask::default()
    };
    let film = |m| ask.time(Some(m), false).unwrap();
    assert!(film(115) > film(70));
    // Of a sitcom, as many episodes as fit are seen.
    assert!(ask.time(Some(22), true).unwrap() > film(70));
}

#[test]
fn a_miniseries_added_up_is_not_an_episode() {
    assert_eq!(length("series", &facts(&["Drama"], 2019, 330)), None);
    assert_eq!(length("series", &facts(&["Drama"], 2019, 62)), Some(62));
    assert_eq!(length("movie", &facts(&["Drama"], 2019, 201)), Some(201));
}

// ---- the answers -------------------------------------------------------------------------------

#[test]
fn one_of_each_first() {
    let evening = crime_fan()
        .saved("mine", facts(&["Drama", "Romance"], 2018, 118), 21)
        .open("half", facts(&["Comedy"], 2020, 100), 0.6, Some(38), 2);
    let all = evening.picks(None, None);
    let places: Vec<Place> = all.iter().take(4).map(|p| p.place).collect();
    assert_eq!(
        places,
        [
            Place::Safe,
            Place::Unfinished,
            Place::Saved,
            Place::Different
        ]
    );
    let safe = at(&all, Place::Safe);
    assert!(safe.meta.id.starts_with("crime"), "{}", safe.meta.id);
    assert!(
        matches!(
            &safe.reason,
            Reason::Title {
                how: Did::Finished,
                ..
            }
        ),
        "{:?}",
        safe.reason
    );
    assert!(safe.minutes.is_some_and(|m| (115..=120).contains(&m)));
    let half = at(&all, Place::Unfinished);
    assert_eq!(half.reason, Reason::Unfinished { minutes: 38 });
    assert_eq!(half.minutes, Some(38));
    let mine = at(&all, Place::Saved);
    let on = Some(NOW - 21 * DAY);
    assert_eq!(mine.reason, Reason::Saved { at: on });
    // No title is there twice.
    let mut once = ids(&all);
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), all.len());
    // Enough of them to turn a few down.
    assert!(all.len() >= 9, "{}", all.len());
}

/// Somebody who took none of them isn't asked the same three again tomorrow; tonight they are the
/// same however many times the page is opened.
#[test]
fn another_evening_brings_others() {
    let mut e = crime_fan();
    for i in 0..5 {
        e = e.saved(&format!("kept{i}"), facts(CRIME, 2001, 100), 30 + i);
    }
    let on = |evening: i64, place: Place| -> String {
        let picks = e.picks_on(evening, None, None);
        assert_eq!(ids(&picks), ids(&e.picks_on(evening, None, None)));
        at(&picks, place).meta.id.clone()
    };
    for place in [Place::Safe, Place::Saved, Place::Different] {
        let week: HashSet<String> = (20_000..20_007).map(|day| on(day, place)).collect();
        assert!(week.len() >= 3, "{place:?}: {week:?}");
    }
    // Still what suits them best: only titles about as good take turns.
    for day in 20_000..20_030 {
        assert!(on(day, Place::Safe).starts_with("crime"), "day {day}");
    }
}

#[test]
fn time_and_mood_hold_for_every_place() {
    let evening = crime_fan()
        .saved("long", facts(&["Comedy"], 2018, 150), 21)
        .saved("short", facts(&["Comedy"], 2018, 85), 40)
        .saved("sad", facts(&["Drama"], 2018, 85), 40)
        .open("half", facts(&["Comedy"], 2020, 200), 0.3, Some(140), 2)
        .open("end", facts(&["Comedy"], 2020, 100), 0.6, Some(38), 3);
    let all = evening.picks(Some(90), Some(Mood::Laugh));
    assert!(!all.is_empty());
    for p in &all {
        assert!(p.minutes.unwrap() <= 95, "{} is too long", p.meta.id);
        assert!(
            p.meta.genres.contains(&"Comedy".to_owned()),
            "{}",
            p.meta.id
        );
    }
    assert_eq!(at(&all, Place::Unfinished).meta.id, "end");
    assert_eq!(at(&all, Place::Saved).meta.id, "short");
    assert!(!ids(&all).contains(&"sad"));
}

#[test]
fn length_unknown_is_left_out() {
    let mut evening = crime_fan();
    for c in &mut evening.candidates {
        if c.meta.id != "laugh3" {
            c.facts.minutes = None;
        }
    }
    assert_eq!(ids(&evening.picks(Some(120), None)), ["laugh3"]);
    // With no limit it is no reason to leave anything out: the card just doesn't say.
    let all = evening.picks(None, None);
    assert!(all.len() > 5);
    assert_eq!(at(&all, Place::Safe).minutes, None);
}

/// Good, and nothing like what they watched lately; the reason says what that was.
#[test]
fn something_different_is() {
    let all = crime_fan().picks(None, None);
    let other = at(&all, Place::Different);
    assert!(
        other
            .meta
            .genres
            .iter()
            .all(|g| !CRIME.contains(&g.as_str())),
        "{:?}",
        other.meta.genres
    );
    // Horror films rated 6.2 are different too, but nobody says they are good.
    assert!(!other.meta.id.starts_with("scary"));
    let Reason::Unlike { titles } = &other.reason else {
        panic!("{:?}", other.reason)
    };
    let names: Vec<&str> = titles.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(names, ["f1", "f2"], "the last two, the latest first");
    // One title isn't "lately".
    let one = Evening::default()
        .finished(&[("f1", CRIME)])
        .with(crime_fan().candidates);
    let all = one.picks(None, None);
    assert!(all.iter().all(|p| p.place != Place::Different));
}

/// Unlike what they watch isn't enough to be offered: somebody has to say it is good. Its rating
/// does, and without one, how well known it is.
#[test]
fn something_different_is_good_too() {
    let with = |rating: Option<&str>, fame: f64| {
        let comedy = title(
            "comedy",
            "movie",
            facts(&["Comedy"], 2010, 90),
            fame,
            rating,
        );
        let crime = title("crime", "movie", facts(CRIME, 2010, 110), 0.9, Some("8.0"));
        let all = Evening::default()
            .finished(&[("f1", CRIME), ("f2", CRIME)])
            .with(vec![crime, comedy])
            .picks(None, None);
        all.iter().any(|p| p.place == Place::Different)
    };
    assert!(with(Some("7.4"), 0.2));
    assert!(!with(Some("6.4"), 0.9), "well known, and not liked");
    assert!(with(None, 0.9));
    assert!(!with(None, 0.2), "nobody says anything of it");
}

/// Nothing to go by: what is well known, and said to be just that.
#[test]
fn a_new_profile_gets_what_is_popular() {
    let new = Evening::default().with(crime_fan().candidates);
    let all = new.picks(None, Some(Mood::Laugh));
    assert_eq!(all[0].place, Place::Safe);
    assert!(all.len() >= 3);
    assert!(all.iter().all(|p| p.reason == Reason::Popular));
}

#[test]
fn what_they_know_dropped_or_refused_is_not_offered() {
    let evening = crime_fan()
        // Left at the start a month ago: a no.
        .open("bored", facts(&["Drama"], 2020, 100), 0.05, Some(95), 40)
        // The last minutes aren't an evening.
        .open("credits", facts(&["Drama"], 2020, 60), 0.9, Some(4), 2)
        .said(
            "laugh0",
            facts(&["Comedy"], 2020, 90),
            Opinion::NotInterested,
        );
    let mut evening = evening.with(vec![
        title("f1", "movie", facts(CRIME, 2015, 100), 1.0, Some("9.0")),
        title(
            "soon",
            "movie",
            facts(CRIME, YEAR + 1, 100),
            1.0,
            Some("9.0"),
        ),
    ]);
    evening.open.push(Open {
        title: title("laugh0", "movie", facts(&["Comedy"], 2020, 90), 0.0, None),
        left: Some(40),
    });
    let all = evening.picks(None, None);
    for id in ["bored", "credits", "laugh0", "f1", "soon"] {
        assert!(!ids(&all).contains(&id), "{id}");
    }
}

/// "Not interested" says something of what is like it, but it doesn't take a whole mood away: who
/// asks for a scare after turning a few down gets one, the least like those first.
#[test]
fn a_mood_asked_for_is_answered_whatever_was_turned_down() {
    let scary = |id: &str, genres: &[&str], year| {
        title(id, "movie", facts(genres, year, 100), 0.5, Some("7.0"))
    };
    let slasher: &[&str] = &["Horror", "Thriller"];
    let mut evening = Evening::default().with(vec![
        scary("alike1", slasher, 2011),
        scary("alike2", slasher, 2012),
        scary("other", &["Horror", "Fantasy", "Romance"], 1978),
        title(
            "laugh",
            "movie",
            facts(&["Comedy"], 2010, 90),
            0.5,
            Some("7.0"),
        ),
    ]);
    for id in ["no1", "no2", "no3"] {
        evening = evening.said(id, facts(slasher, 2011, 100), Opinion::NotInterested);
    }
    for day in 0..14 {
        let mut all = evening.picks_on(day, None, Some(Mood::Scared));
        assert_eq!(all.remove(0).meta.id, "other", "day {day}");
        assert_eq!(all.len(), 2);
    }
    // Nobody asked for it: it isn't brought up.
    let any = evening.picks(None, None);
    assert!(ids(&any).contains(&"laugh"));
    assert!(ids(&any).iter().all(|id| !id.starts_with("alike")));
}

/// The next episode of a series they are watching, when it fits.
#[test]
fn the_next_episode_waits_too() {
    let mut evening = crime_fan();
    let episode = |minutes| Open {
        title: title(
            "show",
            "series",
            facts(&["Drama"], 2020, minutes),
            0.0,
            None,
        ),
        left: None,
    };
    evening.open.push(episode(52));
    let all = evening.picks(Some(60), None);
    let next = at(&all, Place::Unfinished);
    assert_eq!((&next.reason, next.minutes), (&Reason::Next, Some(52)));
    evening.open = vec![episode(0)];
    let all = evening.picks(Some(60), None);
    assert!(all.iter().all(|p| p.place != Place::Unfinished));
}

/// No title nor person of theirs explains it, but they do watch that many of the kind.
#[test]
fn a_habit_is_a_reason_when_it_is_one() {
    let evidence = |n: usize| {
        let films: Vec<(String, &[&str])> =
            (0..n).map(|i| (format!("w{i}"), &["Horror"][..])).collect();
        let films: Vec<(&str, &[&str])> = films.iter().map(|(id, g)| (id.as_str(), *g)).collect();
        let e = Evening::default().finished(&films);
        weigh(&e.history, |id| e.facts.get(id), NOW)
    };
    let c = title("new", "movie", facts(&["Horror"], 1980, 90), 0.5, None);
    let four = evidence(4);
    assert_eq!(
        habit(&c, &Taste::read(&four), &four),
        Some(Reason::Genre {
            genre: "Horror".into(),
            kind: "movie".into(),
            decade: None,
            finished: true,
            count: 4,
        })
    );
    let two = evidence(2);
    assert_eq!(habit(&c, &Taste::read(&two), &two), None);
    // Films aren't series.
    let show = title("new", "series", facts(&["Horror"], 1980, 40), 0.5, None);
    assert_eq!(habit(&show, &Taste::read(&four), &four), None);
}

// ---- what to read ------------------------------------------------------------------------------

#[test]
fn the_pages_that_may_answer_are_read_first() {
    let mut evening = crime_fan().saved("mine", facts(&["Comedy"], 2018, 0), 21);
    for c in &mut evening.candidates {
        c.facts.minutes = None;
    }
    evening.candidates.push(title(
        "sitcom",
        "series",
        facts(&["Comedy"], 2015, 0),
        0.5,
        Some("8.0"),
    ));
    let first = evening.unread(Some(45), Some(Mood::Laugh), &[]);
    assert_eq!(first[0], "mine", "what they saved is worth a question");
    assert_eq!(first[1], "sitcom", "a film rarely fits 45 minutes");
    assert!(first.iter().all(|id| !id.starts_with("crime")));
    assert_eq!(first.len(), 6);
    // Nobody is asked twice.
    let next = evening.unread(Some(45), Some(Mood::Laugh), &["mine", "sitcom"]);
    assert!(!next.contains(&"mine".to_owned()) && !next.contains(&"sitcom".to_owned()));
    // What is known needs no reading.
    assert!(crime_fan().unread(Some(90), None, &[]).is_empty());
}

/// Saved with nobody saying what it is: it may have the mood, so its page is read.
#[test]
fn a_saved_title_nobody_described_is_looked_up() {
    let evening = crime_fan().saved("mine", facts(&[], 2018, 100), 21);
    assert_eq!(evening.unread(None, Some(Mood::Laugh), &[]), ["mine"]);
    assert!(evening.unread(None, None, &[]).is_empty());
}

// ---- how it travels ----------------------------------------------------------------------------

#[test]
fn reasons_say_what_they_are() {
    let json = |r: &Reason| serde_json::to_value(r).unwrap();
    assert_eq!(
        json(&Reason::Unfinished { minutes: 38 }),
        serde_json::json!({ "why": "unfinished", "minutes": 38 })
    );
    assert_eq!(json(&Reason::Next), serde_json::json!({ "why": "next" }));
    assert_eq!(
        json(&Reason::Saved { at: None }),
        serde_json::json!({ "why": "saved", "at": null })
    );
}
