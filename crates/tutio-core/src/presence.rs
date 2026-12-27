//! What the desktop app shows on Discord while a title plays ("Watching …"), decided here so
//! every rule has a test: whether anything may be shown, the text for a film and for an
//! episode, Discord's length limits, which picture goes with it and when to send again.
//!
//! The integrations design (2026-12-20, C-4 and C-8): local to the Discord client on this
//! computer, off until the person switches it on on this device, never for a kids profile,
//! and gone on pause or outside the player. The IPC itself is `apps/desktop` (`discord.rs`).

use serde::{Deserialize, Serialize};

/// Discord refuses a text longer than this (characters, not bytes).
pub const MAX_TEXT: usize = 128;

/// …or shorter than this: the whole update is refused, so a one-letter title ("M") is padded.
pub const MIN_TEXT: usize = 2;

/// Pads a text Discord would find too short. U+2800 (a blank Braille pattern) is not trimmed
/// away as a space would be.
const PAD: char = '\u{2800}';

/// The picture uploaded with Tutio's Discord app (its "Rich Presence art assets").
pub const APP_ASSET: &str = "tutio";

/// Hosts whose posters may go to Discord, which fetches them through its media proxy. Only
/// public image services: some add-ons put a personal key in their own image links (a debrid
/// or ratings key in the path), and Discord would fetch, and show, that link.
pub const IMAGE_HOSTS: &[&str] = &["image.tmdb.org", "images.metahub.space"];

/// A shown position this far from what plays (a seek, a stall while buffering) is sent again.
pub const DRIFT_SECS: i64 = 10;

/// The device's switch: `"1"` is on; anything else (unset included) is off.
pub fn switched_on(setting: Option<&str>) -> bool {
    setting == Some("1")
}

/// Whether Discord may hear about what the profile in use watches: the switch is on and the
/// profile is not a kids profile (R-PROF-10: a kids profile connects nothing).
pub fn may_show(switch_on: bool, kids_profile: bool) -> bool {
    switch_on && !kids_profile
}

/// What the player page says is on screen.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    /// The film's or the series' name.
    pub title: String,
    #[serde(default)]
    pub season: Option<u32>,
    #[serde(default)]
    pub episode: Option<u32>,
    /// The episode's own name, when the add-on gives one.
    #[serde(default)]
    pub episode_title: Option<String>,
    /// The title's poster, from its add-on (see [`IMAGE_HOSTS`]).
    #[serde(default)]
    pub poster: Option<String>,
    pub position_secs: f64,
    /// Unknown (0, or a live channel) leaves the time bar out.
    #[serde(default)]
    pub duration_secs: Option<f64>,
    pub paused: bool,
}

/// What goes to Discord, as an activity of the "Watching" kind.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Presence {
    /// First line: the title.
    pub details: String,
    /// Second line: the episode ("S1 · E3 · Pilot"); none for a film.
    pub state: Option<String>,
    /// When playback would have started from the beginning (Unix seconds): Discord counts the
    /// time watched from it.
    pub start: i64,
    /// When it ends at this pace (Unix seconds), for Discord's time bar.
    pub end: Option<i64>,
    /// [`APP_ASSET`] or a poster's address.
    pub image: String,
}

/// What to show for `now` at `now_secs` (Unix seconds); `None` clears it: paused, or nothing
/// with a name is playing.
pub fn presence(now: &NowPlaying, now_secs: i64) -> Option<Presence> {
    if now.paused {
        return None;
    }
    let details = text(&now.title)?;
    let position = seconds(Some(now.position_secs)).unwrap_or(0);
    let start = now_secs.saturating_sub(position);
    let end = seconds(now.duration_secs)
        .filter(|d| *d > position)
        .map(|d| start.saturating_add(d));
    Some(Presence {
        details,
        state: episode_line(now),
        start,
        end,
        image: image(now.poster.as_deref()),
    })
}

/// "S1 · E3 · Pilot", "S1 · E3", "E12" (numbered without seasons), or `None` for a film.
fn episode_line(now: &NowPlaying) -> Option<String> {
    let code = match (now.season, now.episode) {
        (Some(s), Some(e)) => format!("S{s} · E{e}"),
        (None, Some(e)) => format!("E{e}"),
        (Some(s), None) => format!("S{s}"),
        (None, None) => return None,
    };
    let line = match now.episode_title.as_deref().and_then(clean) {
        Some(name) => format!("{code} · {name}"),
        None => code,
    };
    text(&line)
}

/// A whole number of seconds from the player's float (never negative, never NaN).
fn seconds(v: Option<f64>) -> Option<i64> {
    v.filter(|v| v.is_finite() && *v > 0.0).map(|v| v as i64)
}

/// One line of text as Discord takes it: control characters and runs of spaces become one
/// space, cut at [`MAX_TEXT`] characters with an ellipsis, padded up to [`MIN_TEXT`].
pub fn text(raw: &str) -> Option<String> {
    let mut out = clean(raw)?;
    if out.chars().count() > MAX_TEXT {
        out = out.chars().take(MAX_TEXT - 1).collect::<String>();
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    while out.chars().count() < MIN_TEXT {
        out.push(PAD);
    }
    Some(out)
}

/// `raw` on one line, without control characters; `None` when nothing is left.
fn clean(raw: &str) -> Option<String> {
    let line = raw
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty()).then_some(line)
}

/// The poster when it comes from a public image host over https, else Tutio's own picture.
pub fn image(poster: Option<&str>) -> String {
    poster
        .and_then(|p| url::Url::parse(p).ok())
        .filter(|u| {
            u.scheme() == "https"
                && u.query().is_none()
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && u.host_str().is_some_and(|h| IMAGE_HOSTS.contains(&h))
                && u.as_str().len() <= 256
        })
        .map(String::from)
        .unwrap_or_else(|| APP_ASSET.to_owned())
}

/// Whether `next` has to be sent when Discord shows `shown`: something to clear or show, other
/// words or picture, or a position that drifted more than [`DRIFT_SECS`]. Keeps the IPC quiet
/// (Discord accepts a few updates every 20 s) while the page reports every few seconds.
pub fn worth_sending(shown: Option<&Presence>, next: Option<&Presence>) -> bool {
    match (shown, next) {
        (None, None) => false,
        (Some(a), Some(b)) => {
            a.details != b.details
                || a.state != b.state
                || a.image != b.image
                || a.end.is_some() != b.end.is_some()
                || (a.start - b.start).abs() > DRIFT_SECS
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> NowPlaying {
        NowPlaying {
            title: "Dune: Part Two".into(),
            season: None,
            episode: None,
            episode_title: None,
            poster: None,
            position_secs: 600.4,
            duration_secs: Some(9960.0),
            paused: false,
        }
    }

    fn episode() -> NowPlaying {
        NowPlaying {
            title: "Breaking Bad".into(),
            season: Some(1),
            episode: Some(3),
            episode_title: Some("...And the Bag's in the River".into()),
            ..film()
        }
    }

    #[test]
    fn the_switch_is_off_until_set_to_one_and_never_for_a_kids_profile() {
        assert!(!switched_on(None));
        assert!(!switched_on(Some("0")));
        assert!(!switched_on(Some("")));
        assert!(!switched_on(Some("true")));
        assert!(switched_on(Some("1")));
        assert!(may_show(true, false));
        assert!(!may_show(true, true));
        assert!(!may_show(false, false));
    }

    #[test]
    fn a_film_shows_its_title_and_how_long_it_has_played() {
        let p = presence(&film(), 1_000_000).unwrap();
        assert_eq!(p.details, "Dune: Part Two");
        assert_eq!(p.state, None);
        assert_eq!(p.start, 1_000_000 - 600);
        assert_eq!(p.end, Some(1_000_000 - 600 + 9960));
        assert_eq!(p.image, APP_ASSET);
    }

    #[test]
    fn an_episode_shows_the_series_then_its_number_and_name() {
        let p = presence(&episode(), 1_000_000).unwrap();
        assert_eq!(p.details, "Breaking Bad");
        assert_eq!(
            p.state.as_deref(),
            Some("S1 · E3 · ...And the Bag's in the River")
        );
        let unnamed = NowPlaying {
            episode_title: Some("  ".into()),
            ..episode()
        };
        assert_eq!(
            presence(&unnamed, 0).unwrap().state.as_deref(),
            Some("S1 · E3")
        );
        let absolute = NowPlaying {
            season: None,
            episode: Some(1071),
            episode_title: None,
            ..episode()
        };
        assert_eq!(
            presence(&absolute, 0).unwrap().state.as_deref(),
            Some("E1071")
        );
    }

    #[test]
    fn a_length_no_film_has_does_not_overflow() {
        let odd = NowPlaying {
            position_secs: 1.0,
            duration_secs: Some(f64::MAX),
            ..film()
        };
        assert_eq!(presence(&odd, 1_000_000).unwrap().end, Some(i64::MAX));
    }

    #[test]
    fn paused_or_nameless_clears_it() {
        let paused = NowPlaying {
            paused: true,
            ..film()
        };
        assert_eq!(presence(&paused, 0), None);
        let nameless = NowPlaying {
            title: " \n\t".into(),
            ..film()
        };
        assert_eq!(presence(&nameless, 0), None);
    }

    #[test]
    fn an_unknown_length_leaves_the_time_bar_out() {
        for duration in [None, Some(0.0), Some(f64::NAN), Some(300.0)] {
            let live = NowPlaying {
                duration_secs: duration,
                ..film()
            };
            assert_eq!(presence(&live, 5000).unwrap().end, None, "{duration:?}");
        }
        let odd = NowPlaying {
            position_secs: f64::INFINITY,
            ..film()
        };
        assert_eq!(presence(&odd, 5000).unwrap().start, 5000);
    }

    #[test]
    fn texts_fit_discords_limits() {
        let long = "x".repeat(300);
        let cut = text(&long).unwrap();
        assert_eq!(cut.chars().count(), MAX_TEXT);
        assert!(cut.ends_with('…'));
        // Counted in characters: a title in Japanese is not cut in the middle of one.
        let wide = "東".repeat(200);
        let cut = text(&wide).unwrap();
        assert_eq!(cut.chars().count(), MAX_TEXT);
        assert!(cut.starts_with("東東"));
        // Exactly at the limit stays whole.
        assert_eq!(text(&"y".repeat(MAX_TEXT)).unwrap(), "y".repeat(MAX_TEXT));
        // A one-letter title ("M", "9") is padded, not refused.
        assert_eq!(text("M").unwrap().chars().count(), MIN_TEXT);
        assert!(text("M").unwrap().starts_with('M'));
        // One line, no control characters.
        assert_eq!(
            text("Twin\nPeaks\u{7}  (2017)").unwrap(),
            "Twin Peaks (2017)"
        );
        assert_eq!(text("   "), None);
        // A long episode name keeps the episode's number.
        let wordy = NowPlaying {
            episode_title: Some("z".repeat(400)),
            ..episode()
        };
        let state = presence(&wordy, 0).unwrap().state.unwrap();
        assert!(state.starts_with("S1 · E3 · zz"));
        assert_eq!(state.chars().count(), MAX_TEXT);
    }

    #[test]
    fn only_posters_from_public_image_hosts_go_to_discord() {
        let ok = "https://image.tmdb.org/t/p/w500/abc.jpg";
        assert_eq!(image(Some(ok)), ok);
        assert_eq!(
            image(Some(
                "https://images.metahub.space/poster/medium/tt0903747/img"
            )),
            "https://images.metahub.space/poster/medium/tt0903747/img"
        );
        for refused in [
            None,
            Some(""),
            Some("not a url"),
            Some("http://image.tmdb.org/t/p/w500/abc.jpg"),
            Some("https://image.tmdb.org/t/p/w500/abc.jpg?api_key=secret"),
            Some("https://user:pw@image.tmdb.org/abc.jpg"),
            Some("https://image.tmdb.org:8443/abc.jpg"),
            Some("https://api.ratingposterdb.com/MY-KEY/imdb/poster-default/tt1.jpg"),
            Some("https://my-addon.example/eyJkZWJyaWQiOiJrZXkifQ/poster/tt1.jpg"),
            Some("https://image.tmdb.org.evil.example/abc.jpg"),
        ] {
            assert_eq!(image(refused), APP_ASSET, "{refused:?}");
        }
        let long = format!("https://image.tmdb.org/{}", "a".repeat(300));
        assert_eq!(image(Some(&long)), APP_ASSET);
    }

    #[test]
    fn sends_again_only_on_a_change_worth_showing() {
        let a = presence(&episode(), 1_000).unwrap();
        assert!(!worth_sending(None, None));
        assert!(worth_sending(None, Some(&a)));
        assert!(worth_sending(Some(&a), None));
        assert!(!worth_sending(Some(&a), Some(&a)));
        // The page reports every few seconds: a second or two of jitter is not news.
        let later = presence(&episode(), 1_004).unwrap();
        assert!(!worth_sending(Some(&a), Some(&later)));
        // A seek (or a long stall) moves the shown start.
        let sought = NowPlaying {
            position_secs: 1800.0,
            ..episode()
        };
        assert!(worth_sending(Some(&a), presence(&sought, 1_000).as_ref()));
        let next = NowPlaying {
            episode: Some(4),
            ..episode()
        };
        assert!(worth_sending(Some(&a), presence(&next, 1_000).as_ref()));
    }
}
