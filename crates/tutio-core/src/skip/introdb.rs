//! IntroDB (introdb.app): community times for films and series, by IMDb id.
//!
//! Free, without a key; its terms (read 2026-12-24) welcome players that offer to skip and only
//! forbid crawling it. It is asked once for a file, for the title playing and nothing else, and
//! its answers are kept in the response cache. It never says how long the release measured was,
//! so [`pick`] judges by where the credits end, and by how many people sent each time.

use serde::{Deserialize, Serialize};

use super::{Segment, SkipKind, believable};
use crate::types::or_default;

pub const API: &str = "https://api.introdb.app";

/// What IntroDB knows a title by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Title {
    Film {
        imdb: u32,
    },
    Episode {
        imdb: u32,
        season: u32,
        episode: u32,
    },
}

/// The film (`tt<n>`) or episode (`tt<n>:<season>:<episode>`) an add-on's video id names;
/// `None` for every other id, for extras (season 0) and for anything malformed.
pub fn title_of(kind: &str, video_id: &str) -> Option<Title> {
    fn number(s: &str) -> Option<u32> {
        let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| s.parse().ok()).flatten().filter(|&n| n > 0)
    }
    let mut parts = video_id.split(':');
    // IMDb's numbers have at most 8 digits: IntroDB refuses longer ones.
    let imdb = number(parts.next()?.strip_prefix("tt")?).filter(|&n| n <= 99_999_999)?;
    match (parts.next(), parts.next(), parts.next()) {
        (None, ..) if kind == "movie" => Some(Title::Film { imdb }),
        (Some(season), Some(episode), None) => Some(Title::Episode {
            imdb,
            season: number(season)?,
            episode: number(episode)?,
        }),
        _ => None,
    }
}

impl Title {
    /// The question's address, written from the numbers: nothing of the add-on's id is copied.
    pub(super) fn url(self, base: &str) -> String {
        match self {
            Title::Film { imdb } => format!("{base}/segments?imdb_id=tt{imdb:07}&is_movie=true"),
            Title::Episode {
                imdb,
                season,
                episode,
            } => format!("{base}/segments?imdb_id=tt{imdb:07}&season={season}&episode={episode}"),
        }
    }

    pub(super) fn cache_key(self) -> String {
        match self {
            Title::Film { imdb } => format!("introdb|tt{imdb:07}|film"),
            Title::Episode {
                imdb,
                season,
                episode,
            } => format!("introdb|tt{imdb:07}|{season}|{episode}"),
        }
    }
}

/// One of IntroDB's times, in seconds, and how many people sent it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Time {
    pub start: f64,
    pub end: f64,
    pub count: u32,
}

/// IntroDB's answer for a title, as kept in the cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Times {
    pub intro: Option<Time>,
    pub recap: Option<Time>,
    pub outro: Option<Time>,
    pub scene: Option<Time>,
}

impl Times {
    /// Nobody timed this title yet.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default, deserialize_with = "or_default")]
    intro: Option<RawTime>,
    #[serde(default, deserialize_with = "or_default")]
    recap: Option<RawTime>,
    #[serde(default, deserialize_with = "or_default")]
    outro: Option<RawTime>,
    #[serde(default, deserialize_with = "or_default")]
    post_credits: Option<RawTime>,
}

#[derive(Deserialize)]
struct RawTime {
    start_sec: f64,
    end_sec: f64,
    #[serde(default, deserialize_with = "or_default")]
    submission_count: u32,
}

/// The `/segments` answer. A part nobody timed is `null`; one that can't be read costs itself.
pub fn parse(body: &[u8]) -> serde_json::Result<Times> {
    let a: Answer = serde_json::from_slice(body)?;
    let time = |t: Option<RawTime>| {
        t.map(|t| Time {
            start: t.start_sec,
            end: t.end_sec,
            count: t.submission_count,
        })
    };
    Ok(Times {
        intro: time(a.intro),
        recap: time(a.recap),
        outro: time(a.outro),
        scene: time(a.post_credits),
    })
}

/// How far past the end of the file the credits may run before the times are another cut's.
const PAST_THE_END: f64 = 15.0;
/// How much of the file may come after the last known part: logos, a preview, a scene nobody
/// timed. More than that, and the file is a longer cut, whose last act would be taken for
/// the credits.
const AFTER_THE_LAST: f64 = 2.0 * 60.0;
/// The same after a scene: IntroDB's convention ends the credits where the scene starts and says
/// nothing of the ones that go on after it, which roll for minutes.
const AFTER_A_SCENE: f64 = 8.0 * 60.0;
/// The credits, and a scene after them, are in the last 30% of a title.
const ENDING_FROM: f64 = 0.7;
/// An intro starts this early, and in the first third of the episode.
const INTRO_UNTIL: f64 = 15.0 * 60.0;
const RECAP_UNTIL: f64 = 5.0 * 60.0;
/// Times this many people agree on are sure: one person's may be a slip, and nobody sees what
/// was skipped by itself.
const SURE_COUNT: u32 = 2;

/// The parts IntroDB's times give for a file of `duration` seconds. All or nothing when they
/// are plainly another cut's; otherwise each one that is where such a part can be. A film has
/// neither an intro nor a recap: those entries are mistakes (Iron Man's "intro" is at 2h05).
pub fn pick(times: &Times, film: bool, duration: f64) -> Vec<Segment> {
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let last = [(times.outro, AFTER_THE_LAST), (times.scene, AFTER_A_SCENE)]
        .into_iter()
        .filter_map(|(time, after)| Some((time?.end, after)))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((last, after)) = last
        && (last > duration + PAST_THE_END || last < duration - after)
    {
        return Vec::new();
    }
    let (mut recap, mut intro) = if film {
        (None, None)
    } else {
        (times.recap, times.intro)
    };
    // Timed by different people, one may run a moment into the other: it stops there.
    if let (Some(r), Some(i)) = (&mut recap, &mut intro) {
        if r.start < i.start {
            r.end = r.end.min(i.start);
        } else {
            i.end = i.end.min(r.start);
        }
    }
    let ending = duration * ENDING_FROM;
    [
        (SkipKind::Recap, recap, 0.0..=RECAP_UNTIL),
        (
            SkipKind::Intro,
            intro,
            0.0..=INTRO_UNTIL.min(duration / 3.0),
        ),
        (SkipKind::Credits, times.outro, ending..=duration),
        (SkipKind::Scene, times.scene, ending..=duration),
    ]
    .into_iter()
    .filter_map(|(kind, time, starts)| {
        let t = time?;
        let end = t.end.min(duration);
        (starts.contains(&t.start) && believable(kind, t.start, end, duration)).then_some(Segment {
            kind,
            start: t.start,
            end,
            sure: t.count >= SURE_COUNT,
        })
    })
    .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use SkipKind::{Credits, Intro, Recap, Scene};

    /// IntroDB's real answers (fetched 2026-12-24). Contains data from IntroDB (introdb.app),
    /// available under the ODbL.
    pub(in crate::skip) const BREAKING_BAD_1X2: &str =
        include_str!("../../tests/introdb/breaking-bad-1x2.json");
    const GAME_OF_THRONES_1X1: &str = include_str!("../../tests/introdb/game-of-thrones-1x1.json");
    pub(in crate::skip) const IRON_MAN: &str = include_str!("../../tests/introdb/iron-man.json");
    const THE_AVENGERS: &str = include_str!("../../tests/introdb/the-avengers.json");
    pub(in crate::skip) const NOBODY_TIMED: &str =
        include_str!("../../tests/introdb/nobody-timed.json");

    fn times(json: &str) -> Times {
        parse(json.as_bytes()).unwrap()
    }

    fn time(start: f64, end: f64) -> Option<Time> {
        Some(Time {
            start,
            end,
            count: 3,
        })
    }

    fn found(times: &Times, film: bool, duration: f64) -> Vec<(SkipKind, f64, f64, bool)> {
        pick(times, film, duration)
            .into_iter()
            .map(|s| (s.kind, s.start, s.end, s.sure))
            .collect()
    }

    #[test]
    fn only_imdb_films_and_episodes_have_a_title() {
        assert_eq!(
            title_of("movie", "tt0371746"),
            Some(Title::Film { imdb: 371_746 })
        );
        assert_eq!(
            title_of("series", "tt0903747:1:2"),
            Some(Title::Episode {
                imdb: 903_747,
                season: 1,
                episode: 2
            })
        );
        for (kind, id) in [
            ("series", "kitsu:1:2"),
            ("series", "tt1:0:1"),
            ("series", "tt1:1:0"),
            ("movie", "tt1&x=1"),
            ("series", "tt1:1:2&x=1"),
            ("series", "tt1:1:2:3"),
            ("series", "tt1:1"),
            ("series", "tt1"),
            ("movie", "tt0"),
            ("movie", "tt"),
            ("movie", "tt123456789"),
            ("movie", "tmdb:1726"),
            ("series", "tt1:+1:2"),
            ("movie", ""),
        ] {
            assert_eq!(title_of(kind, id), None, "{kind} {id}");
        }
    }

    #[test]
    fn the_question_is_written_from_the_numbers() {
        let film = title_of("movie", "tt0371746").unwrap();
        assert_eq!(
            film.url("https://x"),
            "https://x/segments?imdb_id=tt0371746&is_movie=true"
        );
        assert_eq!(film.cache_key(), "introdb|tt0371746|film");
        let episode = title_of("series", "tt10872600:01:02").unwrap();
        assert_eq!(
            episode.url("https://x"),
            "https://x/segments?imdb_id=tt10872600&season=1&episode=2"
        );
        assert_eq!(episode.cache_key(), "introdb|tt10872600|1|2");
    }

    #[test]
    fn an_episodes_times_are_sure_when_more_than_one_person_sent_them() {
        // Five people sent the intro, one the credits.
        assert_eq!(
            found(&times(BREAKING_BAD_1X2), false, 2906.0),
            [
                (Intro, 314.5, 331.0, true),
                (Credits, 2843.0, 2901.0, false)
            ]
        );
        assert_eq!(
            found(&times(GAME_OF_THRONES_1X1), false, 3699.0),
            [(Credits, 3631.5, 3699.0, true)]
        );
        assert!(times(NOBODY_TIMED).is_empty());
        assert!(!times(GAME_OF_THRONES_1X1).is_empty());
    }

    #[test]
    fn a_film_has_no_intro_and_keeps_its_credits_and_scene() {
        assert_eq!(
            found(&times(IRON_MAN), true, 7585.0),
            [
                (Credits, 7038.0, 7540.0, false),
                (Scene, 7540.0, 7580.0, false)
            ]
        );
        // Its first scene comes before the credits people timed.
        assert_eq!(
            found(&times(THE_AVENGERS), true, 8580.0),
            [
                (Credits, 8155.0, 8574.0, false),
                (Scene, 8107.0, 8155.0, false)
            ]
        );
    }

    #[test]
    fn times_of_another_cut_are_all_dropped() {
        let bb = times(BREAKING_BAD_1X2);
        // A shorter file (a TV cut, PAL's faster one): the credits would end after it.
        assert_eq!(pick(&bb, false, 2901.0 - PAST_THE_END).len(), 2);
        assert!(pick(&bb, false, 2901.0 - PAST_THE_END - 1.0).is_empty());
        assert!(pick(&bb, false, 2861.0).is_empty());
        // A longer one (an extended cut): the credits would be in its last act.
        assert_eq!(pick(&bb, false, 2901.0 + AFTER_THE_LAST).len(), 2);
        assert!(pick(&bb, false, 2901.0 + AFTER_THE_LAST + 1.0).is_empty());
        // A scene in the middle of the credits ends the times: those after it have no place in
        // IntroDB's answer, and they are long.
        let iron_man = times(IRON_MAN);
        assert_eq!(pick(&iron_man, true, 7580.0 + 7.0 * 60.0).len(), 2);
        assert!(pick(&iron_man, true, 7580.0 + AFTER_A_SCENE + 1.0).is_empty());
        // With no ending timed there is nothing to judge the cut by.
        let intro_only = Times {
            intro: time(60.0, 120.0),
            ..Times::default()
        };
        assert_eq!(pick(&intro_only, false, 2700.0).len(), 1);
        for unknown in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(pick(&bb, false, unknown).is_empty());
        }
    }

    #[test]
    fn a_part_where_none_can_be_is_dropped() {
        let one = |intro, recap, outro, scene| Times {
            intro,
            recap,
            outro,
            scene,
        };
        // 40 minutes: an intro starts by 13:20 (a third), a recap by 5:00, the ending from 28:00.
        for (t, kept) in [
            (one(time(799.0, 850.0), None, None, None), 1),
            (one(time(801.0, 850.0), None, None, None), 0),
            (one(None, time(299.0, 350.0), None, None), 1),
            (one(None, time(301.0, 350.0), None, None), 0),
            (one(None, None, time(1680.0, 2400.0), None), 1),
            (one(None, None, time(1679.0, 2400.0), None), 0),
            (one(None, None, None, time(2300.0, 2400.0)), 1),
            (one(None, None, None, time(1500.0, 1560.0)), 0),
            // Longer than any scene, too short for anything, turned around.
            (one(None, None, None, time(1790.0, 2400.0)), 0),
            (one(time(60.0, 62.0), None, None, None), 0),
            (one(time(120.0, 60.0), None, None, None), 0),
            (one(time(-5.0, 60.0), None, None, None), 0),
        ] {
            assert_eq!(pick(&t, false, 2400.0).len(), kept, "{t:?}");
        }
        // Two hours: the first 15 minutes, not the first 40.
        let late = one(time(901.0, 960.0), None, None, None);
        assert!(pick(&late, false, 7200.0).is_empty());
    }

    #[test]
    fn a_recap_running_into_the_intro_stops_there() {
        let t = Times {
            recap: time(0.0, 63.0),
            intro: time(60.0, 120.0),
            ..Times::default()
        };
        assert_eq!(
            found(&t, false, 2400.0),
            [(Recap, 0.0, 60.0, true), (Intro, 60.0, 120.0, true)]
        );
        let t = Times {
            intro: time(0.0, 63.0),
            recap: time(60.0, 120.0),
            ..Times::default()
        };
        assert_eq!(
            found(&t, false, 2400.0),
            [(Recap, 60.0, 120.0, true), (Intro, 0.0, 60.0, true)]
        );
    }

    #[test]
    fn a_time_that_cant_be_read_costs_itself() {
        let odd = br#"{"intro":{"start_sec":"1","end_sec":2},"recap":{"end_sec":2},"outro":{"start_sec":2000,"end_sec":2100}}"#;
        let t = parse(odd).unwrap();
        assert_eq!((t.intro, t.recap, t.scene), (None, None, None));
        // Nobody counted for it: not sure.
        assert_eq!(t.outro.unwrap().count, 0);
        assert_eq!(found(&t, false, 2100.0), [(Credits, 2000.0, 2100.0, false)]);
        assert!(parse(b"<html>").is_err());
    }
}
