//! Frame Rate Matching (docs/frame-rate-matching.md): the rate a screen shows a film best at, one
//! that gives each frame of it the same time. At 60 Hz a film's 24 frames a second stay for two and
//! for three refreshes in turn, and what moves slowly jerks.

/// The rates films are made in, in frames a second. Anything else (a screen recording, a phone's
/// video) has no steady rate to match.
const FILMS: [f64; 10] = [
    24.0 / 1.001,
    24.0,
    25.0,
    30.0 / 1.001,
    30.0,
    48.0 / 1.001,
    48.0,
    50.0,
    60.0 / 1.001,
    60.0,
];
/// How far a file's rate may be from one of those: less than half of what 23.976 is from 24.
const SAME_FILM: f64 = 0.0004;
/// A rate this far from a multiple of the film's is one: a frame too long every few minutes.
const EXACT: f64 = 0.0002;
/// ...and this far, as 24 is from 23.976, is close enough: one every 40 s.
const CLOSE: f64 = 0.0015;

/// What Windows' whole number of hertz stands for: 23 is 23.976, 59 is 59.94.
pub fn hertz(whole: u32) -> f64 {
    let next = whole + 1;
    if next.is_multiple_of(24) || next.is_multiple_of(30) {
        return f64::from(next) / 1.001;
    }
    f64::from(whole)
}

/// How far `rate` is from giving every frame of `film` the same time.
fn off(rate: f64, film: f64) -> f64 {
    let each = rate / film;
    (each / each.round().max(1.0) - 1.0).abs()
}

/// The rate to show a film of `fps` at, of the `rates` its screen takes, in Windows' whole numbers.
/// `None`: `usual`, the one the person has it at, does, or none does better. The nearest to that
/// one: a higher rate may cost the screen its colours, a lower one makes the pointer jerk.
pub fn best(fps: f64, usual: u32, rates: &[u32]) -> Option<u32> {
    let film = FILMS
        .into_iter()
        .find(|film| (fps / film - 1.0).abs() < SAME_FILM)?;
    let off = |rate: u32| off(hertz(rate), film);
    if off(usual) < CLOSE {
        return None;
    }
    let fits = rates.iter().copied().filter(|rate| off(*rate) < CLOSE);
    fits.min_by_key(|rate| (off(*rate) >= EXACT, rate.abs_diff(usual)))
}

/// Whether some film would be shown better at another of the screen's `rates`.
pub fn helps(usual: u32, rates: &[u32]) -> bool {
    FILMS
        .into_iter()
        .any(|film| best(film, usual, rates).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two real screens, by what Windows says they take at their own size (2027-01-01).
    const TV: [u32; 8] = [23, 24, 25, 29, 30, 50, 59, 60];
    const FAST: [u32; 7] = [50, 60, 119, 120, 144, 165, 180];

    #[test]
    fn a_film_gets_its_own_rate() {
        assert_eq!(best(23.976, 60, &TV), Some(23));
        assert_eq!(best(24.0, 60, &TV), Some(24));
        // Twice as much does as well, and is nearer to what the person has.
        assert_eq!(best(25.0, 60, &TV), Some(50));
        assert_eq!(best(50.0, 60, &TV), Some(50));
    }

    #[test]
    fn a_rate_that_already_fits_stays() {
        for fps in [29.97, 30.0, 59.94, 60.0] {
            assert_eq!(best(fps, 60, &TV), None, "{fps}");
        }
        assert_eq!(
            best(23.976, 24, &TV),
            None,
            "the screen would go dark for nothing"
        );
        assert_eq!(best(23.976, 120, &FAST), None);
        assert_eq!(best(23.976, 144, &FAST), None);
        assert_eq!(best(30.0, 180, &FAST), None);
    }

    #[test]
    fn a_fast_screen_takes_an_exact_multiple() {
        assert_eq!(best(23.976, 180, &FAST), Some(119));
        assert_eq!(best(24.0, 180, &FAST), Some(144));
        assert_eq!(best(25.0, 180, &FAST), Some(50));
        // With no exact one, one that is close.
        assert_eq!(best(23.976, 60, &[24, 60]), Some(24));
    }

    #[test]
    fn what_has_no_film_rate_or_no_better_one_is_left_alone() {
        for fps in [0.0, f64::NAN, f64::INFINITY, 12.0, 23.81, 24.39, 90000.0] {
            assert_eq!(best(fps, 60, &TV), None, "{fps}");
        }
        assert_eq!(best(23.976, 60, &[60]), None);
        assert_eq!(best(23.976, 60, &[]), None);
        // Slower than the film: frames would be lost.
        assert_eq!(best(50.0, 60, &[24, 25, 60]), None);
    }

    /// Files don't all write it the same.
    #[test]
    fn a_files_rate_is_told_from_the_one_next_to_it() {
        for fps in [23.976, 24000.0 / 1001.0, 23.98, 23.975] {
            assert_eq!(best(fps, 60, &TV), Some(23), "{fps}");
        }
        assert_eq!(best(23.999, 60, &TV), Some(24));
    }

    #[test]
    fn a_screen_with_one_rate_has_nothing_to_offer() {
        assert!(helps(60, &TV) && helps(180, &FAST));
        assert!(!helps(60, &[60]) && !helps(60, &[]));
        // Only its slower half: nothing that was made for films.
        assert!(!helps(60, &[30, 60]));
    }

    #[test]
    fn windows_whole_numbers_are_read_as_what_they_stand_for() {
        assert!((hertz(23) - 23.976).abs() < 0.001);
        assert!((hertz(59) - 59.94).abs() < 0.001);
        assert!((hertz(119) - 119.88).abs() < 0.001);
        for whole in [24, 25, 50, 60, 144, 165, 180] {
            assert_eq!(hertz(whole), f64::from(whole));
        }
    }
}
