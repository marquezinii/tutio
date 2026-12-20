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
    if let Some((season, episode)) = hint.episode {
        let best = files
            .iter()
            .enumerate()
            .filter(|(_, (n, _))| is_video(n) && names_episode(&base(n), season, episode))
            .max_by_key(|(_, (_, len))| *len)
            .map(|(i, _)| i);
        if best.is_some() {
            return best;
        }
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
    // A run of 1 to 4 digits starting at `from`: its value and where it ends.
    let number = |from: usize| -> Option<(u32, usize)> {
        let end = (from..b.len())
            .find(|&i| !b[i].is_ascii_digit())
            .unwrap_or(b.len());
        if end == from || end - from > 4 {
            return None;
        }
        Some((name[from..end].parse().ok()?, end))
    };
    let starts_word = |i: usize| i == 0 || !b[i - 1].is_ascii_alphanumeric();
    let ends_word = |i: usize| i == b.len() || !b[i].is_ascii_alphanumeric();
    (0..b.len()).any(|i| {
        if !starts_word(i) {
            return false;
        }
        // sNNeNN, with an optional separator before the e.
        if b[i] == b's'
            && let Some((s, mut j)) = number(i + 1)
        {
            if j < b.len() && matches!(b[j], b'.' | b' ' | b'_' | b'-') {
                j += 1;
            }
            if s == season && j < b.len() && b[j] == b'e' {
                let mut k = j + 1;
                let mut found = false;
                while let Some((e, end)) = number(k) {
                    found |= e == episode;
                    if found && ends_word(end) {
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
                    k = next;
                }
            }
        }
        // NxNN
        if let Some((s, j)) = number(i)
            && s == season
            && j < b.len()
            && b[j] == b'x'
            && let Some((e, k)) = number(j + 1)
        {
            return e == episode && ends_word(k);
        }
        false
    })
}

/// Prefer the largest video file; fall back to the largest file of any kind.
fn pick_video_file(files: &[(String, u64)]) -> Option<usize> {
    let largest = |videos_only: bool| {
        files
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| !videos_only || is_video(name))
            .max_by_key(|(_, (_, len))| *len)
            .map(|(i, _)| i)
    };
    largest(true).or_else(|| largest(false))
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
