//! The episodes of the series a profile follows (in its library or in Continue watching): the
//! calendar of the ones just out and coming up (R-DESC-1), and which series have a new one
//! (R-DESC-2).
//!
//! Dates are the add-on's (each video's `released` in the title's meta); nothing here asks the
//! network or the database: `calendar` does.

use std::cmp::Ordering;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::clock::{date_secs, now};
use crate::store::FollowedSeries;
use crate::types::{Meta, Video};

const DAY: i64 = 86_400;
/// How far back the calendar looks: the episodes that just came out.
pub const RECENT_SECS: i64 = 7 * DAY;
/// How far ahead it looks.
pub const AHEAD_SECS: i64 = 30 * DAY;
/// Followed series read for the calendar, the most recently added or watched first: each
/// costs its add-on a request now and then.
pub const MAX_FOLLOWED: usize = 60;

/// A followed series' title page cached for less than this is used as it is: at most one
/// request per series every twelve hours, whichever screen asks.
pub const PAGE_FRESH_SECS: i64 = 12 * 3600;
/// After a failed ask, a series with an old copy isn't asked again for this long: an add-on that
/// is asleep, or a device offline, isn't asked again on every visit to Home.
pub const PAGE_RETRY_SECS: i64 = 3600;
/// The same for a series there is no copy of: its episodes are missing until somebody answers.
pub const PAGE_MISSING_RETRY_SECS: i64 = 5 * 60;

/// Whether to ask the add-ons again for a followed series' title page: one older than
/// [`PAGE_FRESH_SECS`] whose last failed ask (if any) is older than [`PAGE_RETRY_SECS`], or none
/// at all after [`PAGE_MISSING_RETRY_SECS`], or at once when the person says so (`retry`). Ages
/// in seconds.
pub fn should_ask_title_page(
    page_age: Option<i64>,
    last_failure_age: Option<i64>,
    retry: bool,
) -> bool {
    let rested = |secs: i64| last_failure_age.is_none_or(|age| age > secs);
    match page_age {
        Some(age) => age > PAGE_FRESH_SECS && rested(PAGE_RETRY_SECS),
        None => retry || rested(PAGE_MISSING_RETRY_SECS),
    }
}

/// One episode on the calendar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEpisode {
    pub meta_id: String,
    pub meta_type: String,
    /// The series' name and poster.
    pub name: String,
    pub poster: Option<String>,
    pub video_id: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub title: Option<String>,
    /// As the add-on wrote it: the interface shows its day the way the title page does.
    pub released: String,
    /// The same, in Unix seconds.
    pub released_at: i64,
    /// The profile marked it as seen.
    pub seen: bool,
}

/// The followed series' episodes from [`RECENT_SECS`] ago to [`AHEAD_SECS`] ahead, in date order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calendar {
    pub episodes: Vec<CalendarEpisode>,
    /// How many series the profile follows: none means there is nothing to follow yet.
    pub followed: usize,
    /// How many of them couldn't be loaded: their episodes are missing here, and asking again
    /// may bring them.
    pub missing: usize,
    /// The followed series with a new episode ([`has_new_episode`]): their cards say so.
    pub new_episodes: Vec<String>,
}

/// A season of the series itself: extras (season 0, or none) never count.
fn in_a_season(v: &Video) -> bool {
    v.season.unwrap_or(0) > 0
}

/// The series' own episodes in watching order, extras left out; an add-on that numbers no
/// seasons (anime) has only episodes. The same order as the title page's
/// (`seriesEpisodes` in `packages/ui/src/lib/episodes.ts`).
pub fn series_episodes(videos: &[Video]) -> Vec<&Video> {
    let numbered = videos.iter().any(in_a_season);
    let mut own: Vec<&Video> = videos
        .iter()
        .filter(|v| !numbered || in_a_season(v))
        .collect();
    own.sort_by(|a, b| {
        (a.season.unwrap_or(0), a.episode.unwrap_or(0))
            .cmp(&(b.season.unwrap_or(0), b.episode.unwrap_or(0)))
    });
    own
}

/// The calendar now.
pub fn calendar(followed: &[(FollowedSeries, Meta)]) -> Calendar {
    calendar_at(followed, now())
}

/// The calendar at `now` (Unix seconds).
pub fn calendar_at(followed: &[(FollowedSeries, Meta)], now: i64) -> Calendar {
    let window = (now - RECENT_SECS)..=(now + AHEAD_SECS);
    let mut episodes: Vec<CalendarEpisode> = Vec::new();
    let mut new_episodes = Vec::new();
    for (series, meta) in followed {
        if has_new_episode(series, &meta.videos, now) {
            new_episodes.push(series.meta_id.clone());
        }
        let name = Some(meta.preview.name.trim())
            .filter(|n| !n.is_empty())
            .unwrap_or(&series.name);
        for v in series_episodes(&meta.videos) {
            let Some((released, at)) = v.released.as_deref().and_then(|r| Some((r, date_secs(r)?)))
            else {
                continue;
            };
            if !window.contains(&at) {
                continue;
            }
            episodes.push(CalendarEpisode {
                meta_id: series.meta_id.clone(),
                meta_type: series.meta_type.clone(),
                name: name.to_owned(),
                poster: meta
                    .preview
                    .poster
                    .clone()
                    .or_else(|| series.poster.clone()),
                video_id: v.id.clone(),
                season: v.season,
                episode: v.episode,
                title: v.title.clone(),
                released: released.to_owned(),
                released_at: at,
                seen: series.seen.contains(&v.id),
            });
        }
    }
    episodes.sort_by(|a, b| {
        a.released_at
            .cmp(&b.released_at)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.meta_id.cmp(&b.meta_id))
            .then_with(|| order(a, b))
    });
    Calendar {
        episodes,
        followed: followed.len(),
        missing: 0,
        new_episodes,
    }
}

/// When a video comes out, if the add-on says.
fn released(v: &Video) -> Option<i64> {
    date_secs(v.released.as_deref()?)
}

/// Whether something dated `at` came out after `since`. Midnight UTC is how add-ons write a day
/// without an hour: it counts from that whole day on, or an episode dated tomorrow would be
/// taken for an old one by who watches tonight west of Greenwich, where UTC is a day ahead.
fn out_since(at: i64, since: i64) -> bool {
    if at % DAY == 0 {
        at.div_euclid(DAY) >= since.div_euclid(DAY)
    } else {
        at > since
    }
}

/// Whether something dated `at` is out at `now`. A day without an hour is out from noon UTC: its
/// midnight is still the evening before in the Americas, where the title page says "Coming"
/// until the day begins (`upcoming` in `packages/ui/src/lib/episodes.ts`). The core doesn't know
/// the device's time zone; by noon the day has begun in all of them.
pub(crate) fn is_out(at: i64, now: i64) -> bool {
    if at % DAY == 0 {
        at + DAY / 2 <= now
    } else {
        at <= now
    }
}

/// The series has a **new episode** at `now`: one of its own (never an extra) that is out,
/// isn't marked as seen, comes after the last one the profile watched (in watching order) and
/// came out after the last time the profile watched or marked anything of it. A series only
/// in the library (nothing watched yet) has none: its whole back catalogue would count. Neither
/// does an old backlog: episodes out before the profile last watched are not new, just unseen,
/// and so are the ones that came out together with the last one watched.
pub fn has_new_episode(series: &FollowedSeries, videos: &[Video], now: i64) -> bool {
    let Some(since) = series.last_activity else {
        return false;
    };
    let own = series_episodes(videos);
    let last = own.iter().rposition(|v| series.watched.contains(&v.id));
    let with_last = last.and_then(|i| released(own[i]));
    own[last.map_or(0, |i| i + 1)..].iter().any(|v| {
        !series.seen.contains(&v.id)
            && released(v)
                .is_some_and(|at| out_since(at, since) && is_out(at, now) && Some(at) != with_last)
    })
}

/// The profile has **seen the whole series**, as far as it went by `now` (R-LIB-11): every one of
/// its own episodes that is out (extras never count) is marked as seen, and there is at least
/// one. An episode only announced is not missing yet. One without a date is out when a later one
/// is, or when the add-on dates none at all.
pub fn all_seen(videos: &[Video], seen: &HashSet<String>, now: i64) -> bool {
    let own = series_episodes(videos);
    let undated = own.iter().all(|v| released(v).is_none());
    let last_out = own
        .iter()
        .rposition(|v| released(v).is_some_and(|at| at <= now));
    let mut out = own.iter().enumerate().filter(|(i, v)| match released(v) {
        Some(at) => at <= now,
        None => undated || last_out.is_some_and(|last| *i < last),
    });
    (undated || last_out.is_some()) && !own.is_empty() && out.all(|(_, v)| seen.contains(&v.id))
}

fn order(a: &CalendarEpisode, b: &CalendarEpisode) -> Ordering {
    (a.season, a.episode).cmp(&(b.season, b.episode))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::types::MetaPreview;

    pub(crate) const NOW: i64 = 1_800_000_000;

    pub(crate) fn video(
        id: &str,
        season: Option<u32>,
        episode: u32,
        released: Option<&str>,
    ) -> Video {
        Video {
            id: id.into(),
            title: Some(format!("Episode {episode}")),
            released: released.map(Into::into),
            season,
            episode: Some(episode),
            thumbnail: None,
            overview: None,
        }
    }

    pub(crate) fn meta(id: &str, videos: Vec<Video>) -> Meta {
        Meta {
            preview: MetaPreview {
                id: id.into(),
                kind: "series".into(),
                name: format!("Show {id}"),
                poster: Some(format!("{id}.jpg")),
                poster_shape: None,
                background: None,
                logo: None,
                description: None,
                release_info: None,
                imdb_rating: None,
                genres: Vec::new(),
                moviedb_id: None,
            },
            runtime: None,
            cast: Vec::new(),
            director: Vec::new(),
            videos,
            trailer_streams: Vec::new(),
            country: None,
            released: None,
        }
    }

    pub(crate) fn followed(id: &str) -> FollowedSeries {
        FollowedSeries {
            meta_id: id.into(),
            meta_type: "series".into(),
            name: format!("Saved {id}"),
            ..FollowedSeries::default()
        }
    }

    /// An ISO date `days` from `NOW` (time of day kept).
    pub(crate) fn day(days: i64) -> String {
        crate::clock::iso_from_secs(NOW + days * DAY)
    }

    /// The last week and the next month, in date order; extras, undated episodes and those
    /// outside the window stay out; seen ones are flagged.
    #[test]
    fn the_calendar_holds_the_last_week_and_the_next_month() {
        let mut one = followed("tt1");
        one.seen.insert("tt1:2:1".into());
        let a = meta(
            "tt1",
            vec![
                video("tt1:1:9", Some(1), 9, Some(&day(-30))),
                video("tt1:2:1", Some(2), 1, Some(&day(-6))),
                video("tt1:2:2", Some(2), 2, Some(&day(1))),
                video("tt1:2:3", Some(2), 3, Some(&day(29))),
                video("tt1:2:4", Some(2), 4, Some(&day(31))),
                video("tt1:2:5", Some(2), 5, None),
                video("tt1:0:1", Some(0), 1, Some(&day(2))),
            ],
        );
        let b = meta(
            "tt2",
            vec![video("tt2:1:1", Some(1), 1, Some(&day(1)[..10]))],
        );
        let c = calendar_at(&[(one, a), (followed("tt2"), b)], NOW);
        let ids: Vec<&str> = c.episodes.iter().map(|e| e.video_id.as_str()).collect();
        assert_eq!(ids, ["tt1:2:1", "tt2:1:1", "tt1:2:2", "tt1:2:3"]);
        assert!(c.episodes[0].seen);
        assert!(!c.episodes[2].seen);
        let e = &c.episodes[2];
        assert_eq!(
            (e.name.as_str(), e.poster.as_deref(), e.season, e.episode),
            ("Show tt1", Some("tt1.jpg"), Some(2), Some(2))
        );
        assert_eq!(e.released, day(1), "kept as the add-on wrote it");
        assert_eq!(c.followed, 2);
        assert_eq!(calendar_at(&[], NOW), Calendar::default());
    }

    /// An add-on without seasons (anime) lists episodes only; a title page without a name or
    /// poster falls back to what the library saved.
    #[test]
    fn seasonless_series_and_saved_names() {
        let mut m = meta("kitsu:1", vec![video("kitsu:1:5", None, 5, Some(&day(3)))]);
        m.preview.name = " ".into();
        m.preview.poster = None;
        let mut f = followed("kitsu:1");
        f.poster = Some("saved.jpg".into());
        let c = calendar_at(&[(f, m)], NOW);
        assert_eq!(c.episodes.len(), 1);
        assert_eq!(c.episodes[0].name, "Saved kitsu:1");
        assert_eq!(c.episodes[0].poster.as_deref(), Some("saved.jpg"));
    }

    /// Someone up to date on a weekly series: the episode out since they last watched is new;
    /// once seen (or played), it isn't. One announced for next week isn't new yet.
    #[test]
    fn an_episode_out_since_the_last_one_watched_is_new() {
        let videos = vec![
            video("tt1:1:1", Some(1), 1, Some(&day(-14))),
            video("tt1:1:2", Some(1), 2, Some(&day(-7))),
            video("tt1:1:3", Some(1), 3, Some(&day(-1))),
            video("tt1:1:4", Some(1), 4, Some(&day(6))),
        ];
        let mut f = followed("tt1");
        f.seen.insert("tt1:1:2".into());
        f.watched.insert("tt1:1:2".into());
        f.last_activity = Some(NOW - 5 * DAY);
        assert!(has_new_episode(&f, &videos, NOW));
        // The calendar lists it.
        let c = calendar_at(&[(f.clone(), meta("tt1", videos.clone()))], NOW);
        assert_eq!(c.new_episodes, ["tt1"]);
        // Started: not new any more (it's in Continue watching).
        let mut started = f.clone();
        started.watched.insert("tt1:1:3".into());
        started.last_activity = Some(NOW - 60);
        assert!(!has_new_episode(&started, &videos, NOW));
        // Marked as seen.
        let mut marked = started.clone();
        marked.seen.insert("tt1:1:3".into());
        assert!(!has_new_episode(&marked, &videos, NOW));
        // Before it came out: nothing new.
        assert!(!has_new_episode(&f, &videos, NOW - 2 * DAY));
    }

    /// Unseen episodes that were already out when the profile last watched are a backlog, not
    /// new; a series only in the library has nothing new; extras and undated ones never count.
    #[test]
    fn backlogs_library_only_series_and_extras_are_not_new() {
        let videos = vec![
            video("tt1:1:1", Some(1), 1, Some(&day(-30))),
            video("tt1:1:2", Some(1), 2, Some(&day(-20))),
            video("tt1:1:3", Some(1), 3, Some(&day(-10))),
            video("tt1:0:1", Some(0), 1, Some(&day(-1))),
            video("tt1:1:4", Some(1), 4, None),
        ];
        let mut f = followed("tt1");
        f.watched.insert("tt1:1:1".into());
        f.last_activity = Some(NOW - 2 * DAY);
        assert!(!has_new_episode(&f, &videos, NOW), "a backlog and an extra");
        assert!(
            !has_new_episode(&followed("tt1"), &videos, NOW),
            "library only"
        );
        // The add-on numbers no seasons: its episodes count.
        let anime = vec![
            video("k:1", None, 1, Some(&day(-9))),
            video("k:2", None, 2, Some(&day(-1))),
        ];
        let mut k = followed("k");
        k.watched.insert("k:1".into());
        k.seen.insert("k:1".into());
        k.last_activity = Some(NOW - 8 * DAY);
        assert!(has_new_episode(&k, &anime, NOW));
    }

    /// A bare day has no hour to compare with: watched on the evening of the 14th in Brazil
    /// (already the 15th in UTC), the episode dated the 15th is still to come, and is new when
    /// it does.
    #[test]
    fn an_episode_dated_with_only_a_day_is_new_from_that_day_on() {
        let secs = |s: &str| crate::clock::date_secs(s).unwrap();
        for released in ["2027-01-15", "2027-01-15T00:00:00.000Z"] {
            let videos = vec![
                video("tt1:1:1", Some(1), 1, Some("2027-01-08")),
                video("tt1:1:2", Some(1), 2, Some(released)),
            ];
            let mut f = followed("tt1");
            f.seen.insert("tt1:1:1".into());
            f.watched.insert("tt1:1:1".into());
            f.last_activity = Some(secs("2027-01-15T01:00:00Z"));
            let now = secs("2027-01-15T22:00:00Z");
            assert!(has_new_episode(&f, &videos, now), "{released}");
            // Watched on a later day: it was out already, and left for later.
            f.last_activity = Some(secs("2027-01-16T01:00:00Z"));
            assert!(!has_new_episode(&f, &videos, now + 2 * DAY), "{released}");
        }
        // That same evening it is not out yet: a card never says so before the title page does.
        let videos = vec![
            video("tt1:1:1", Some(1), 1, Some("2027-01-08")),
            video("tt1:1:2", Some(1), 2, Some("2027-01-15")),
        ];
        let mut f = followed("tt1");
        f.watched.insert("tt1:1:1".into());
        f.last_activity = Some(secs("2027-01-14T01:00:00Z"));
        assert!(!has_new_episode(&f, &videos, secs("2027-01-15T00:30:00Z")));
        assert!(has_new_episode(&f, &videos, secs("2027-01-15T12:00:00Z")));
        // With an hour, the hour decides.
        let timed = vec![
            video("tt1:1:1", Some(1), 1, Some("2027-01-08T02:00:00Z")),
            video("tt1:1:2", Some(1), 2, Some("2027-01-15T02:00:00Z")),
        ];
        let mut f = followed("tt1");
        f.watched.insert("tt1:1:1".into());
        f.last_activity = Some(secs("2027-01-15T03:00:00Z"));
        assert!(!has_new_episode(&f, &timed, secs("2027-01-15T22:00:00Z")));
        f.last_activity = Some(secs("2027-01-15T01:00:00Z"));
        assert!(has_new_episode(&f, &timed, secs("2027-01-15T22:00:00Z")));
    }

    /// A season that came out whole in one day: after its first episode, the others are what
    /// is left to watch, not news.
    #[test]
    fn a_season_out_in_one_day_is_not_new_once_begun() {
        let videos: Vec<Video> = (1..=8)
            .map(|e| video(&format!("tt1:1:{e}"), Some(1), e, Some("2027-01-15")))
            .collect();
        let mut f = followed("tt1");
        f.watched.insert("tt1:1:1".into());
        f.last_activity = crate::clock::date_secs("2027-01-15T20:00:00Z");
        let now = crate::clock::date_secs("2027-01-16T20:00:00Z").unwrap();
        assert!(!has_new_episode(&f, &videos, now));
    }

    /// A series watched further on than the newest dated episode, or whose episodes the
    /// profile watched under other ids, only counts what came out since it last watched.
    #[test]
    fn only_what_came_out_since_counts_when_nothing_watched_is_listed() {
        let videos = vec![
            video("tt1:1:1", Some(1), 1, Some(&day(-10))),
            video("tt1:1:2", Some(1), 2, Some(&day(-1))),
        ];
        let mut f = followed("tt1");
        f.watched.insert("other:1:1".into());
        f.last_activity = Some(NOW - 3 * DAY);
        assert!(has_new_episode(&f, &videos, NOW));
        f.last_activity = Some(NOW - 60);
        assert!(!has_new_episode(&f, &videos, NOW));
    }

    fn marks(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    /// Up to date: everything out is marked. The one coming next week, and an extra nobody
    /// watched, take nothing from it; once the next one is out, it does.
    #[test]
    fn a_series_is_seen_when_everything_out_is() {
        let videos = vec![
            video("tt1:0:1", Some(0), 1, Some(&day(-40))),
            video("tt1:1:1", Some(1), 1, Some(&day(-30))),
            video("tt1:1:2", Some(1), 2, Some(&day(-20))),
            video("tt1:1:3", Some(1), 3, Some(&day(6))),
        ];
        let both = marks(&["tt1:1:1", "tt1:1:2"]);
        assert!(all_seen(&videos, &both, NOW));
        assert!(!all_seen(&videos, &marks(&["tt1:1:2"]), NOW), "one unseen");
        assert!(!all_seen(&videos, &marks(&["tt1:0:1"]), NOW), "an extra");
        assert!(!all_seen(&videos, &marks(&[]), NOW));
        assert!(!all_seen(&videos, &both, NOW + 7 * DAY), "a new one is out");
    }

    /// Nothing to have seen: no episodes, only extras, or none out yet.
    #[test]
    fn a_series_with_nothing_out_is_not_seen() {
        let soon = video("tt1:1:1", Some(1), 1, Some(&day(3)));
        assert!(!all_seen(&[], &marks(&["tt1"]), NOW));
        let extra = video("tt1:0:1", Some(0), 1, Some(&day(-3)));
        let videos = [extra, soon];
        assert!(!all_seen(&videos[1..], &marks(&["tt1:1:1"]), NOW));
        assert!(!all_seen(&videos, &marks(&["tt1:0:1"]), NOW));
    }

    /// Add-ons leave a date out here and there: in the middle of what is out it is an episode
    /// like the others, after the last one out it may not exist yet.
    #[test]
    fn an_undated_episode_is_out_when_a_later_one_is() {
        let videos = vec![
            video("tt1:1:1", Some(1), 1, Some(&day(-30))),
            video("tt1:1:2", Some(1), 2, None),
            video("tt1:2:1", Some(2), 1, Some(&day(-2))),
            video("tt1:2:2", Some(2), 2, Some("TBA")),
        ];
        let out = marks(&["tt1:1:1", "tt1:1:2", "tt1:2:1"]);
        assert!(all_seen(&videos, &out, NOW));
        assert!(
            !all_seen(&videos, &marks(&["tt1:1:1", "tt1:2:1"]), NOW),
            "the undated one in the middle is missing"
        );
    }

    /// Anime add-ons number no seasons and often date nothing: every video is an episode, out.
    #[test]
    fn a_series_without_seasons_or_dates_is_seen_when_all_of_it_is() {
        let videos: Vec<Video> = (1..=3)
            .map(|e| video(&format!("k:{e}"), None, e, None))
            .collect();
        assert!(all_seen(&videos, &marks(&["k:1", "k:2", "k:3"]), NOW));
        assert!(!all_seen(&videos, &marks(&["k:1", "k:3"]), NOW));
    }

    #[test]
    fn series_episodes_are_in_watching_order_without_extras() {
        let v = vec![
            video("s2e1", Some(2), 1, None),
            video("x", Some(0), 1, None),
            video("s1e2", Some(1), 2, None),
            video("s1e1", Some(1), 1, None),
        ];
        let ids: Vec<&str> = series_episodes(&v).iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["s1e1", "s1e2", "s2e1"]);
        let anime = vec![video("e2", None, 2, None), video("e1", None, 1, None)];
        let ids: Vec<&str> = series_episodes(&anime)
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(ids, ["e1", "e2"]);
    }

    /// A fresh page is used as it is; an old one is asked for, but not again within the hour
    /// after a failure (an add-on asleep isn't asked on every visit). Without any page there is
    /// nothing to show: a few minutes, or no wait at all when the person asks again.
    #[test]
    fn a_series_that_failed_is_not_asked_for_at_every_visit() {
        let (fresh, hour, minutes) = (PAGE_FRESH_SECS, PAGE_RETRY_SECS, PAGE_MISSING_RETRY_SECS);
        assert!(!should_ask_title_page(Some(60), None, false));
        assert!(!should_ask_title_page(Some(fresh), Some(10 * hour), true));
        assert!(should_ask_title_page(Some(fresh + 1), None, false));
        assert!(!should_ask_title_page(Some(fresh + 1), Some(hour), false));
        assert!(should_ask_title_page(
            Some(fresh + 1),
            Some(hour + 1),
            false
        ));
        assert!(should_ask_title_page(None, None, false));
        assert!(!should_ask_title_page(None, Some(60), false), "just failed");
        assert!(should_ask_title_page(None, Some(minutes + 1), false));
        assert!(should_ask_title_page(None, Some(60), true));
    }
}
