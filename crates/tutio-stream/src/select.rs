//! Which file of a torrent to play: the one the add-on named, the episode, or the largest video.

use std::path::Path;

use crate::FileHint;

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "webm", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg",
];

/// The file to play when the add-on gave no index: the one it named, else the episode being
/// played, else the largest video.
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
    if let Some((season, episode)) = hint.episode
        && let Some(i) = largest(files, |n| {
            is_video(n) && names_episode(&base(n), season, episode)
        })
    {
        return Some(i);
    }
    pick_video_file(files)
}

pub(crate) fn is_video(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether a (lowercase) file name carries this episode: `s01e02`, `s1.e2`, `1x02`, and files
/// holding several episodes (`s01e02e03`, `s01e02-e03`, `s01e02-03`).
fn names_episode(name: &str, season: u32, episode: u32) -> bool {
    let b = name.as_bytes();
    let starts_word = |i: usize| i == 0 || !b[i - 1].is_ascii_alphanumeric();
    (0..b.len()).any(|i| {
        starts_word(i)
            && (season_and_episodes_at(name, i, season, episode)
                || season_x_episode_at(name, i, season, episode))
    })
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
fn season_and_episodes_at(name: &str, at: usize, season: u32, episode: u32) -> bool {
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
    if s != season || e_at >= b.len() || b[e_at] != b'e' {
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

/// `NxNN` at `at`.
fn season_x_episode_at(name: &str, at: usize, season: u32, episode: u32) -> bool {
    let b = name.as_bytes();
    let Some((s, x_at)) = number_at(name, at) else {
        return false;
    };
    s == season
        && x_at < b.len()
        && b[x_at] == b'x'
        && number_at(name, x_at + 1).is_some_and(|(e, end)| e == episode && ends_word(b, end))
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
            episode: Some((s, e)),
        };
        assert_eq!(pick_file(&pack, &ep(1, 2)), Some(1));
        assert_eq!(pick_file(&pack, &ep(1, 1)), Some(0));
        assert_eq!(pick_file(&pack, &ep(1, 10)), Some(2));
        // Unknown episode: the largest video, as before.
        assert_eq!(pick_file(&pack, &ep(2, 1)), Some(2));
        let named = FileHint {
            name: Some("show.s01e02.1080p.MKV".into()),
            episode: Some((1, 1)),
        };
        assert_eq!(pick_file(&pack, &named), Some(1));
        assert!(names_episode("show - 1x02 - title.mkv", 1, 2));
        assert!(names_episode("show.s1.e2.mkv", 1, 2));
        assert!(!names_episode("show.s01e021.mkv", 1, 2));
        assert!(!names_episode("show.s01e12.mkv", 1, 2));
        assert!(!names_episode("1080x720.mkv", 1080, 72));
        assert!(!names_episode("seasons01e02.mkv", 1, 2));
        // One file, two episodes: either one finds it.
        assert!(names_episode("show.s01e02e03.mkv", 1, 2));
        assert!(names_episode("show.s01e02e03.mkv", 1, 3));
        assert!(names_episode("show.s01e02-e03.mkv", 1, 3));
        assert!(names_episode("show.s01e02-03.1080p.mkv", 1, 3));
        assert!(!names_episode("show.s01e02e03.mkv", 1, 4));
        // A quality after a dash is not an episode.
        assert!(names_episode("show.s01e02-1080p.mkv", 1, 2));
        assert!(!names_episode("show.s01e02-1080p.mkv", 1, 1080));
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
            assert!(names_episode(name, 1, 2), "{name}");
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
            assert!(!names_episode(name, 1, 2), "{name}");
        }
        // Any episode of a longer run, and specials (season 0).
        assert!(names_episode("show.s01e02e03e04.mkv", 1, 4));
        assert!(names_episode("show.s01e02-e03-e04.mkv", 1, 4));
        assert!(names_episode("show.s01e02-03-04.mkv", 1, 4));
        assert!(names_episode("show.s00e01.mkv", 0, 1));
    }

    #[test]
    fn the_episode_is_the_largest_video_naming_it_in_its_own_name() {
        let ep = FileHint {
            name: None,
            episode: Some((1, 2)),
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
            episode: Some((1, 2)),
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
