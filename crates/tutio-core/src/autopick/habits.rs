//! What a person picks by hand, against what automatic mode would have played: each pick says
//! which of the two they like better, and nothing else. A small online model of paired choices
//! (Bayesian logistic regression, one weight per trait) turns those into points that lift the
//! sources like the picked ones, up to a limit: a habit never outweighs a source that fails here.
//!
//! Kept per profile, on this device alone. Pure: no database, no clock.

use std::collections::HashMap;

use super::learn::{kbps, usual_kbps};
use super::{Prefs, Traits};

/// What is thought of one trait: how much it is liked, and how unsure that is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leaning {
    pub mean: f64,
    pub var: f64,
}

/// Before any pick: no opinion, and slow to have one. A single pick may have had any reason, so it
/// is worth less than a step of the picture.
const UNSURE: f64 = 0.5;

impl Default for Leaning {
    fn default() -> Self {
        Self {
            mean: 0.0,
            var: UNSURE,
        }
    }
}

impl Leaning {
    /// What is left of it once `kept` (1 new, 0 long ago) of the picks behind it still counts.
    pub fn faded(self, kept: f64) -> Self {
        Self {
            mean: self.mean * kept,
            var: UNSURE - (UNSURE - self.var) * kept,
        }
    }
}

/// A person's leanings, by trait.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Habits {
    pub leanings: HashMap<String, Leaning>,
}

/// What a source is, as far as somebody choosing by hand sees it.
pub(super) type Look = Vec<(String, f64)>;

/// Points for a leaning, and the most that all of them together give or take: about a step of
/// the picture, so that a habit moves the choice among sources that play, and never to one that
/// doesn't.
const WORTH: f64 = 12.0;
const LIMIT: f64 = 14.0;

pub(super) fn look(
    t: &Traits,
    resolution: u32,
    own_audio: bool,
    addon_url: &str,
    prefs: &Prefs,
) -> Look {
    let picture = match resolution {
        2160.. => "2160",
        1440..2160 => "1440",
        1080..1440 => "1080",
        720..1080 => "720",
        1..720 => "sd",
        0 => "unknown",
    };
    let mut out = vec![
        (format!("picture:{picture}"), 1.0),
        (format!("addon:{addon_url}"), 1.0),
    ];
    if t.torrent {
        out.push(("torrent".into(), 1.0));
    }
    if own_audio {
        out.push(("own_audio".into(), 1.0));
    }
    if t.size_gb.is_some() && !t.vague {
        let usual = usual_kbps(resolution) as f64;
        let heavy = (kbps(t, resolution, prefs, None).max(1) as f64 / usual).log2();
        out.push(("heavy".into(), heavy.clamp(-2.0, 2.0)));
    }
    out
}

impl Habits {
    fn liking(&self, look: &Look) -> f64 {
        let of =
            |(what, much): &(String, f64)| self.leanings.get(what).map_or(0.0, |l| l.mean * much);
        look.iter().map(of).sum()
    }

    pub(super) fn points(&self, look: &Look) -> f64 {
        if self.leanings.is_empty() {
            return 0.0;
        }
        (WORTH * self.liking(look)).clamp(-LIMIT, LIMIT)
    }

    /// `picked` was chosen over `other`: the leanings that changes, as they are now.
    pub(super) fn after(&self, picked: &Look, other: &Look) -> Vec<(String, Leaning)> {
        let mut apart: Vec<(String, f64)> = picked.clone();
        for (what, much) in other {
            match apart.iter_mut().find(|(w, _)| w == what) {
                Some((_, m)) => *m -= much,
                None => apart.push((what.clone(), -much)),
            }
        }
        apart.retain(|(_, much)| much.abs() > 1e-9);
        let now = |what: &String| self.leanings.get(what).copied().unwrap_or_default();
        let (mut liking, mut var) = (0.0, 0.0);
        for (what, much) in &apart {
            let l = now(what);
            liking += l.mean * much;
            var += l.var * much * much;
        }
        // How surely the pick was foreseen, the doubt in the leanings counted.
        let foreseen =
            1.0 / (1.0 + (-liking / (1.0 + var * std::f64::consts::PI / 8.0).sqrt()).exp());
        let weight = foreseen * (1.0 - foreseen);
        let learned = |(what, much): (String, f64)| {
            let old = now(&what);
            let var = 1.0 / (1.0 / old.var + weight * much * much);
            let mean = old.mean + var * (1.0 - foreseen) * much;
            (what, Leaning { mean, var })
        };
        apart.into_iter().map(learned).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(traits: &[(&str, f64)]) -> Look {
        traits.iter().map(|(w, m)| ((*w).to_owned(), *m)).collect()
    }

    fn picks(habits: &mut Habits, picked: &Look, other: &Look, times: usize) {
        for _ in 0..times {
            let changed = habits.after(picked, other);
            habits.leanings.extend(changed);
        }
    }

    #[test]
    fn picks_lift_what_they_share_and_only_that() {
        let web = of(&[("picture:1080", 1.0), ("addon:a", 1.0)]);
        let p2p = of(&[("picture:1080", 1.0), ("addon:b", 1.0), ("torrent", 1.0)]);
        let mut habits = Habits::default();
        assert_eq!(habits.points(&web), 0.0);
        picks(&mut habits, &web, &p2p, 1);
        let once = habits.points(&web) - habits.points(&p2p);
        assert!(once > 3.0 && once < 14.0, "one pick is a hint: {once}");
        picks(&mut habits, &web, &p2p, 5);
        assert!(habits.points(&web) - habits.points(&p2p) > once);
        // The picture was the same: no opinion on it.
        assert!(!habits.leanings.contains_key("picture:1080"));
        // Changing one's mind works, and sooner than it took.
        picks(&mut habits, &p2p, &web, 6);
        assert!(habits.points(&p2p) > habits.points(&web) - 3.0);
    }

    /// However often: a habit moves the choice by about a step of the picture at most.
    #[test]
    fn a_habit_has_a_limit() {
        let light = of(&[("heavy", -2.0), ("addon:a", 1.0)]);
        let heavy = of(&[("heavy", 2.0), ("addon:b", 1.0)]);
        let mut habits = Habits::default();
        picks(&mut habits, &light, &heavy, 200);
        assert_eq!(
            (habits.points(&light), habits.points(&heavy)),
            (LIMIT, -LIMIT)
        );
        for l in habits.leanings.values() {
            assert!(l.mean.is_finite() && l.var > 0.0 && l.var <= UNSURE);
        }
        assert!(habits.after(&light, &light).is_empty());
    }
}
