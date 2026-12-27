//! Which file of a torrent to play: the one the add-on named, the episode, or the largest video.

use std::collections::HashSet;
use std::path::Path;

use crate::FileHint;

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "webm", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg",
];

/// The file to play when the add-on gave no index: the one it named, else the episode being
/// played, else the largest video. `None` when that would be another episode: the torrent is a
/// pack, its files say which episodes they are, and the one being played isn't there.
pub(crate) fn pick_file(files: &[(String, u64)], hint: &FileHint) -> Option<usize> {
    let base = |name: &str| {
        name.rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .to_lowercase()
    };
    if let Some(wanted) = hint.name.as_deref().map(base)
        && let Some(i) = files.iter().position(|(n, _)| base(n) == wanted)
    {
        return Some(i);
    }
    let called = |names: &dyn Fn(&str) -> bool| largest(files, |n| is_video(n) && names(&base(n)));
    let episode = hint.episode.and_then(|(season, e)| {
        let found = called(&|n| names_episode(n, season, e));
        if season.is_some() {
            return found;
        }
        found
            .or_else(|| called(&|n| numbers_episode(n, e, true)))
            .or_else(|| called(&|n| numbers_episode(n, e, false)))
    });
    episode.or_else(|| {
        // Without a season the numbers say too little to refuse a file by them.
        let seasoned = matches!(hint.episode, Some((Some(_), _)));
        let others: HashSet<(u32, u32)> = files
            .iter()
            .filter(|(n, _)| is_video(n))
            .filter_map(|(n, _)| episode_in(&base(n)))
            .collect();
        if seasoned && others.len() > 1 {
            return None;
        }
        pick_video_file(files)
    })
}

pub(crate) fn is_video(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether a (lowercase) file name carries this episode: `s01e02`, `s1.e2`, `1x02`, and files
/// holding several episodes (`s01e02e03`, `s01e02-e03`, `s01e02-03`). Of any season without one.
fn names_episode(name: &str, season: Option<u32>, episode: u32) -> bool {
    let b = name.as_bytes();
    let starts_word = |i: usize| i == 0 || !b[i - 1].is_ascii_alphanumeric();
    (0..b.len()).any(|i| {
        starts_word(i)
            && (season_and_episodes_at(name, i, season, episode)
                || season_x_episode_at(name, i, season, episode))
    })
}

/// Whether a (lowercase) file name carries this number without a season, the way anime is
/// released: `ep02`, `episode 2`, ` - 02`, ` - 02v2` (`said`), or else the number standing alone,
/// which may also be part of the show's name.
fn numbers_episode(name: &str, episode: u32, said: bool) -> bool {
    let b = name.as_bytes();
    (0..b.len()).any(|i| {
        if !b[i].is_ascii_digit() || i > 0 && b[i - 1].is_ascii_digit() {
            return false;
        }
        let Some((number, mut end)) = number_at(name, i) else {
            return false;
        };
        // A second version of the file: `02v2`.
        if name[end..].starts_with('v')
            && let Some((_, v_end)) = number_at(name, end + 1)
        {
            end = v_end;
        }
        if number != episode || !ends_word(b, end) || !is_whole(name, i, end) {
            return false;
        }
        let before = &name[..i];
        if !said {
            return i == 0 || !b[i - 1].is_ascii_alphanumeric();
        }
        let word = |s: &str| {
            let start = s
                .trim_end_matches(|c: char| c.is_ascii_alphanumeric())
                .len();
            s[start..].to_owned()
        };
        before.ends_with("- ")
            || before.ends_with("-_")
            || word(before) == "e"
            || matches!(
                word(before.trim_end_matches([' ', '.', '_'])).as_str(),
                "ep" | "episode"
            )
    })
}

/// Not half of `5.1` (the sound) or `12.5` (an extra), nor the 10 of `10-bit`.
fn is_whole(name: &str, start: usize, end: usize) -> bool {
    let b = name.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let has_tenths = b.get(end) == Some(&b'.') && digit(end + 1) && ends_word(b, end + 2);
    let is_tenths = end - start == 1 && start >= 2 && b[start - 1] == b'.' && digit(start - 2);
    let bits = name[end..]
        .trim_start_matches([' ', '-'])
        .starts_with("bit");
    !has_tenths && !is_tenths && !bits
}

/// A run of 1 to 4 digits starting at `from`: its value and where it ends.
fn number_at(name: &str, from: usize) -> Option<(u32, usize)> {
    let b = name.as_bytes();
    let end = (from..b.len())
        .find(|&i| !b[i].is_ascii_digit())
        .unwrap_or(b.len());
    if end == from || end - from > 4 {
        return None;
    }
    Some((name[from..end].parse().ok()?, end))
}

fn ends_word(b: &[u8], i: usize) -> bool {
    i == b.len() || !b[i].is_ascii_alphanumeric()
}

/// `sNNeNN` at `at`, with an optional separator before the e, naming `episode` there or among
/// the episodes that follow in the same file.
fn season_and_episodes_at(name: &str, at: usize, season: Option<u32>, episode: u32) -> bool {
    let b = name.as_bytes();
    if b[at] != b's' {
        return false;
    }
    let Some((s, mut e_at)) = number_at(name, at + 1) else {
        return false;
    };
    if e_at < b.len() && matches!(b[e_at], b'.' | b' ' | b'_' | b'-') {
        e_at += 1;
    }
    if season.is_some_and(|wanted| wanted != s) || e_at >= b.len() || b[e_at] != b'e' {
        return false;
    }
    let mut from = e_at + 1;
    let mut found = false;
    while let Some((e, end)) = number_at(name, from) {
        found |= e == episode;
        if found && ends_word(b, end) {
            return true;
        }
        // Another episode of the same file: `e03`, `-e03` or `-03`.
        let mut next = end;
        if next < b.len() && b[next] == b'-' {
            next += 1;
        }
        if next < b.len() && b[next] == b'e' {
            next += 1;
        }
        if next == end {
            break;
        }
        from = next;
    }
    false
}

/// `NxNN` at `at`; of any season, but not a picture's size (`1920x1080`).
fn season_x_episode_at(name: &str, at: usize, season: Option<u32>, episode: u32) -> bool {
    let b = name.as_bytes();
    let Some((s, x_at)) = number_at(name, at) else {
        return false;
    };
    season.map_or(s < 100, |wanted| wanted == s)
        && x_at < b.len()
        && b[x_at] == b'x'
        && number_at(name, x_at + 1).is_some_and(|(e, end)| e == episode && ends_word(b, end))
}

/// The season and (first) episode a (lowercase) file name carries, spelled `s01e02` or `1x02`.
fn episode_in(name: &str) -> Option<(u32, u32)> {
    let b = name.as_bytes();
    (0..b.len()).find_map(|i| {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            return None;
        }
        let with_s = b[i] == b's';
        let (season, mut at) = number_at(name, i + usize::from(with_s))?;
        if with_s && matches!(b.get(at), Some(b'.' | b' ' | b'_' | b'-')) {
            at += 1;
        }
        let mark = if with_s { b'e' } else { b'x' };
        // Not a picture's size (`1920x1080`).
        if b.get(at) != Some(&mark) || !with_s && season >= 100 {
            return None;
        }
        let (episode, end) = number_at(name, at + 1)?;
        (with_s || ends_word(b, end)).then_some((season, episode))
    })
}

/// Prefer the largest video file; fall back to the largest file of any kind.
fn pick_video_file(files: &[(String, u64)]) -> Option<usize> {
    largest(files, is_video).or_else(|| largest(files, |_| true))
}

/// The largest of the files whose name `wanted` accepts (the last one among equals).
fn largest(files: &[(String, u64)], wanted: impl Fn(&str) -> bool) -> Option<usize> {
    files
        .iter()
        .enumerate()
        .filter(|(_, (name, _))| wanted(name))
        .max_by_key(|(_, (_, len))| *len)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_episode_in_a_season_pack() {
        let pack = vec![
            ("Show S01/Show.S01E01.1080p.mkv".to_string(), 900),
            ("Show S01/Show.S01E02.1080p.mkv".to_string(), 800),
            ("Show S01/Show.S01E10.1080p.mkv".to_string(), 950),
            ("Show S01/sample.mkv".to_string(), 10),
        ];
        let ep = |s, e| FileHint {
            name: None,
            episode: Some((Some(s), e)),
        };
        assert_eq!(pick_file(&pack, &ep(1, 2)), Some(1));
        assert_eq!(pick_file(&pack, &ep(1, 1)), Some(0));
        assert_eq!(pick_file(&pack, &ep(1, 10)), Some(2));
        // An episode the pack doesn't have: never another one in its place.
        assert_eq!(pick_file(&pack, &ep(2, 1)), None);
        assert_eq!(pick_file(&pack, &ep(1, 3)), None);
        let named = FileHint {
            name: Some("show.s01e02.1080p.MKV".into()),
            episode: Some((Some(1), 1)),
        };
        assert_eq!(pick_file(&pack, &named), Some(1));
        assert!(names_episode("show - 1x02 - title.mkv", Some(1), 2));
        assert!(names_episode("show.s1.e2.mkv", Some(1), 2));
        assert!(!names_episode("show.s01e021.mkv", Some(1), 2));
        assert!(!names_episode("show.s01e12.mkv", Some(1), 2));
        assert!(!names_episode("1080x720.mkv", Some(1080), 72));
        assert!(!names_episode("seasons01e02.mkv", Some(1), 2));
        // One file, two episodes: either one finds it.
        assert!(names_episode("show.s01e02e03.mkv", Some(1), 2));
        assert!(names_episode("show.s01e02e03.mkv", Some(1), 3));
        assert!(names_episode("show.s01e02-e03.mkv", Some(1), 3));
        assert!(names_episode("show.s01e02-03.1080p.mkv", Some(1), 3));
        assert!(!names_episode("show.s01e02e03.mkv", Some(1), 4));
        // A quality after a dash is not an episode.
        assert!(names_episode("show.s01e02-1080p.mkv", Some(1), 2));
        assert!(!names_episode("show.s01e02-1080p.mkv", Some(1), 1080));
    }

    /// Another episode is refused only when the torrent is clearly a pack of others; whatever
    /// may be the right file under another name still plays.
    #[test]
    fn only_a_pack_of_other_episodes_is_refused() {
        let pick = |names: &[&str], hint: &FileHint| {
            let files: Vec<(String, u64)> = names
                .iter()
                .enumerate()
                .map(|(i, n)| (n.to_string(), 100 - i as u64))
                .collect();
            pick_file(&files, hint)
        };
        let ep = FileHint {
            name: Some("not.there.mkv".into()),
            episode: Some((Some(2), 5)),
        };
        assert_eq!(pick(&["show.s02e01.mkv", "show.s02e02.mkv"], &ep), None);
        assert_eq!(
            pick(&["show 1x05.mkv", "show 1x06.mkv", "a.mkv"], &ep),
            None
        );
        // One episode, and its sample: numbered some other way (seasons split, absolute numbers)
        // by whoever released it.
        assert_eq!(
            pick(&["show.s01e25.mkv", "show.s01e25.sample.mkv"], &ep),
            Some(0)
        );
        // Nothing says which episode the videos are, or only one of them does.
        assert_eq!(pick(&["part one.mkv", "part two.mkv"], &ep), Some(0));
        assert_eq!(pick(&["finale.mkv", "show.s02e01.mkv"], &ep), Some(0));
        // Subtitles are no videos.
        assert_eq!(pick(&["a.mkv", "s02e01.srt", "s02e02.srt"], &ep), Some(0));
        // A film, and an id without seasons, whose numbers are the least reliable.
        let pack = ["show.s02e01.mkv", "show.s02e02.mkv"];
        assert_eq!(pick(&pack, &FileHint::default()), Some(0));
        let anime = FileHint {
            name: None,
            episode: Some((None, 5)),
        };
        assert_eq!(pick(&pack, &anime), Some(0));
    }

    #[test]
    fn the_episode_a_file_carries_is_read_from_its_name() {
        for (name, episode) in [
            ("show.s01e02.1080p.mkv", Some((1, 2))),
            ("show s1.e2.mkv", Some((1, 2))),
            ("show.s01e02e03.mkv", Some((1, 2))),
            ("show - 1x02 - title.mkv", Some((1, 2))),
            ("show.1920x1080.s03e04.mkv", Some((3, 4))),
            ("show.1920x1080.mkv", None),
            ("show 02.mkv", None),
            ("seasons01e02.mkv", None),
            ("s", None),
            ("\u{e9}pisode s01", None),
        ] {
            assert_eq!(episode_in(name), episode, "{name}");
        }
    }

    #[test]
    fn episode_names_are_read_in_every_spelling() {
        for name in [
            "s01e02.mkv",
            "show.s01e02",
            "show.s01.e02.mkv",
            "show s01 e02.mkv",
            "show.s01_e02.mkv",
            "show.s01-e02.mkv",
            "show.s001e002.mkv",
            "série.s01e02.mkv",
            "show.s01e02-e.mkv",
            "1x02.mkv",
            "show.01x02.mkv",
            "show.1x2.mkv",
            "show 2x05 1x02.mkv",
            "s02.1x02.mkv",
        ] {
            assert!(names_episode(name, Some(1), 2), "{name}");
        }
        for name in [
            "",
            "s",
            "show.s01",
            "show.s01e.mkv",
            // Only one separator before the e.
            "show.s01..e02.mkv",
            // Numbers of more than four digits are something else.
            "show.s00001e02.mkv",
            "show.s01e00002.mkv",
            // Inside a word, or with the word going on after the number.
            "xs01e02.mkv",
            "show.s01e02a.mkv",
            "show.s01e02e03x.mkv",
            "s1x02.mkv",
            "show.11x02.mkv",
            "show.1x02a.mkv",
            "show.1x.mkv",
        ] {
            assert!(!names_episode(name, Some(1), 2), "{name}");
        }
        // Any episode of a longer run, and specials (season 0).
        assert!(names_episode("show.s01e02e03e04.mkv", Some(1), 4));
        assert!(names_episode("show.s01e02-e03-e04.mkv", Some(1), 4));
        assert!(names_episode("show.s01e02-03-04.mkv", Some(1), 4));
        assert!(names_episode("show.s00e01.mkv", Some(0), 1));
    }

    #[test]
    fn the_episode_is_the_largest_video_naming_it_in_its_own_name() {
        let ep = FileHint {
            name: None,
            episode: Some((Some(1), 2)),
        };
        let files = |list: &[(&str, u64)]| -> Vec<(String, u64)> {
            list.iter().map(|(n, len)| (n.to_string(), *len)).collect()
        };
        // Its subtitles are no video, and its sample is a smaller one.
        let pack = files(&[
            ("Show\\Show.S01E01.mkv", 900),
            ("Show\\Show.S01E02.sample.mkv", 10),
            ("Show\\Show.S01E02.mkv", 800),
            ("Show\\Show.S01E02.srt", 5_000),
        ]);
        assert_eq!(pick_file(&pack, &ep), Some(2));
        // The folder's name doesn't count: the largest video, as without a hint.
        let folders = files(&[("Show S01E02/a.mkv", 1), ("Show S01E01/b.mkv", 2)]);
        assert_eq!(pick_file(&folders, &ep), Some(1));
        // A name the torrent doesn't have falls back to the episode; a path names its file.
        let named = |name: &str| FileHint {
            name: Some(name.into()),
            episode: Some((Some(1), 2)),
        };
        assert_eq!(pick_file(&pack, &named("other.mkv")), Some(2));
        assert_eq!(pick_file(&pack, &named("x/show.s01e01.mkv")), Some(0));
        // Among equals, the last one.
        let twins = files(&[("a.s01e02.mkv", 7), ("b.s01e02.mkv", 7), ("c.txt", 7)]);
        assert_eq!(pick_file(&twins, &ep), Some(1));
        assert_eq!(pick_file(&twins, &FileHint::default()), Some(1));
        assert_eq!(
            pick_file(&files(&[("a.txt", 7), ("b.txt", 7)]), &ep),
            Some(1)
        );
        assert_eq!(pick_file(&[], &ep), None);
    }

    /// Anime is numbered without seasons, and its releases write the number in their own ways.
    /// The largest file is always another episode here.
    #[test]
    fn an_episode_without_a_season_is_found_by_its_number() {
        let pick = |names: &[&str], episode: u32| {
            let files: Vec<(String, u64)> = names
                .iter()
                .enumerate()
                .map(|(i, n)| (format!("Pack 1-28/{n}"), 100 + i as u64))
                .collect();
            let hint = FileHint {
                name: None,
                episode: Some((None, episode)),
            };
            pick_file(&files, &hint).map(|i| names[i].to_owned())
        };
        for pack in [
            [
                "[SubsPlease] Sousou no Frieren - 02 (1080p) [A1B2C3D4].mkv",
                "[SubsPlease] Sousou no Frieren - 12 (1080p) [0212AAAA].mkv",
                "[SubsPlease] Sousou no Frieren - 28v2 (1080p) [12345678].mkv",
            ],
            [
                "Show.S01E02.1080p.x264.mkv",
                "Show.S01E12.1080p.x264.mkv",
                "Show.S01E28.1080p.x264.mkv",
            ],
            ["Show EP02.mkv", "Show EP12.mkv", "Show EP28.mkv"],
            [
                "Show Episode 2 [10bit].mkv",
                "Show Episode 12 [10bit].mkv",
                "Show Episode 28 [10bit].mkv",
            ],
            ["show 1x02.mkv", "show 1x12.mkv", "show 1x28.mkv"],
            [
                "[Group]_Show_02_[1080p].mkv",
                "[Group]_Show_12_[1080p].mkv",
                "[Group]_Show_28_[1080p].mkv",
            ],
            ["02.mkv", "12.mkv", "28.mkv"],
        ] {
            assert_eq!(pick(&pack, 2).as_deref(), Some(pack[0]));
            assert_eq!(pick(&pack, 12).as_deref(), Some(pack[1]));
            assert_eq!(pick(&pack, 28).as_deref(), Some(pack[2]));
            // Not in the pack: the largest video, as before.
            assert_eq!(pick(&pack, 7).as_deref(), Some(pack[2]));
        }
        // The number in the show's own name, or in the video's codec, is no episode.
        let named = [
            "Mob Psycho 100 - 05.mkv",
            "Mob Psycho 100 - 06.mkv",
            "Mob Psycho 100 - 100.x264.mkv",
            "Mob Psycho 100 - 07.x264.mkv",
        ];
        assert_eq!(pick(&named, 5).as_deref(), Some(named[0]));
        assert_eq!(pick(&named, 100).as_deref(), Some(named[2]));
        assert_eq!(
            pick(&["a - 264.x264.mkv", "a - 1.x264.mkv"], 264).as_deref(),
            Some("a - 264.x264.mkv")
        );
    }

    #[test]
    fn numbers_that_are_no_episode() {
        let lone = |name: &str, e| numbers_episode(name, e, false);
        assert!(lone("show 05 aac 5.1.mkv", 5));
        assert!(!lone("show 07 aac 5.1.mkv", 5) && !lone("show 07 aac 5.1.mkv", 1));
        assert!(!lone("show 05 [10-bit].mkv", 10) && lone("show 10 [10-bit].mkv", 10));
        assert!(!numbers_episode("show - 12.5.mkv", 12, true));
        assert!(lone("show.12.1080p.mkv", 12) && !lone("show.12.1080p.mkv", 1080));
        assert!(!names_episode("one piece [1920x1080].mkv", None, 1080));
    }

    #[test]
    fn picks_largest_video_file() {
        let files = vec![
            ("sample.mkv".to_string(), 50),
            ("movie.MKV".to_string(), 5_000),
            ("extras.zip".to_string(), 90_000),
            ("readme.txt".to_string(), 1),
        ];
        assert_eq!(pick_video_file(&files), Some(1));
        assert_eq!(
            pick_video_file(&[("a.bin".into(), 3), ("b.bin".into(), 9)]),
            Some(1)
        );
        assert_eq!(pick_video_file(&[]), None);
    }
}
