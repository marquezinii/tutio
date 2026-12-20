//! The episodes of the series a profile follows (in its library or in Continue watching): the
//! calendar of the ones just out and coming up (R-LIB-8).
//!
//! Dates are the add-on's (each video's `released` in the title's meta); nothing here asks the
//! network or the database.

use std::cmp::Ordering;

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
    /// How many followed series were read: none means there is nothing to follow yet.
    pub followed: usize,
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
    for (series, meta) in followed {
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
    }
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
}
