//! Smart HDR (docs/smart-hdr.md): whether a screen shows HDR for real. Most that say they take it
//! are no brighter than any other: there an HDR film looks better adapted to them than sent as HDR.

use serde::Serialize;

/// The dimmest screen HDR is worth it on, in nits: the lowest tier of DisplayHDR is 400, and a
/// screen tells its brightness in steps of 2%.
const BRIGHT: f64 = 390.0;

/// One of this computer's screens, by what it and the system say of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    /// As its maker calls it; empty when it doesn't say (a laptop's own).
    pub name: String,
    /// It takes HDR, however well it shows it.
    pub hdr: bool,
    /// The system has it in HDR, or will as soon as it can: the person's choice.
    pub on: bool,
    /// The brightest it gets; `None` when it doesn't say.
    pub nits: Option<f64>,
    /// Films gain from HDR on it. One that takes HDR and doesn't say how bright it is counts: TVs
    /// are the ones that leave it out.
    pub gains: bool,
    /// Some films move better at another of its rates (`rate::helps`).
    pub adapts: bool,
}

impl Screen {
    pub fn new(name: String, hdr: bool, on: bool, nits: Option<f64>) -> Self {
        Self {
            name,
            hdr,
            on,
            nits,
            gains: hdr && nits.is_none_or(|nits| nits >= BRIGHT),
            adapts: false,
        }
    }

    /// Whether an HDR film is shown in HDR there, and gains from it. `turns_on`: Tutio may turn
    /// HDR on for it.
    pub fn shows(&self, turns_on: bool) -> bool {
        self.gains && (self.on || turns_on)
    }
}

/// The brightness a screen tells, from the three numbers Windows gives (the brightest, the whole
/// screen at once, the darkest). For one that tells none Windows makes them up, always the same:
/// VESA's own test knows them by these (`CheckForDefaults` in DisplayHDRTest).
pub fn told_nits(max: f64, full: f64, min: f64) -> Option<f64> {
    const MADE_UP: [(f64, f64, f64); 3] = [
        (270.0, 270.0, 0.5),
        (550.0, 450.0, 0.5),
        (1499.0, 799.0, 0.01),
    ];
    let near = |a: f64, b: f64| (a - b).abs() < 0.005;
    let made_up = |&(m, f, d): &(f64, f64, f64)| near(max, m) && near(full, f) && near(min, d);
    (max > 0.0 && !MADE_UP.iter().any(made_up)).then_some(max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(hdr: bool, on: bool, nits: Option<f64>) -> Screen {
        Screen::new("Screen".into(), hdr, on, nits)
    }

    #[test]
    fn only_a_bright_screen_gains_from_hdr() {
        // An LG UltraFine: "HDR10" on the box.
        assert!(!screen(true, false, Some(248.38)).gains);
        // DisplayHDR 400, as its EDID writes it.
        assert!(screen(true, false, Some(391.5)).gains);
        assert!(screen(true, false, Some(1015.0)).gains);
        // A TV that says nothing of its brightness.
        assert!(screen(true, false, None).gains);
        assert!(!screen(false, false, Some(500.0)).gains);
    }

    #[test]
    fn a_film_is_shown_in_hdr_where_it_is_on_or_may_be_turned_on() {
        let bright = |on| screen(true, on, Some(600.0));
        assert!(bright(true).shows(false));
        assert!(!bright(false).shows(false));
        assert!(bright(false).shows(true));
        // Turned on by hand on a dim one: nothing gained from a source in HDR.
        assert!(!screen(true, true, Some(248.38)).shows(true));
    }

    #[test]
    fn the_numbers_windows_makes_up_are_no_brightness() {
        // As the DXGI gives them, in 32 bits.
        let told = |max: f32, full: f32, min: f32| told_nits(max.into(), full.into(), min.into());
        assert_eq!(told(270.0, 270.0, 0.5), None);
        assert_eq!(told(550.0, 450.0, 0.5), None);
        assert_eq!(told(1499.0, 799.0, 0.01), None);
        assert_eq!(told(0.0, 0.0, 0.0), None);
        assert!(told(248.3786, 248.3786, 0.1196).is_some_and(|n| (n - 248.38).abs() < 0.01));
        // A real screen of 270 nits has its own black.
        assert_eq!(told(270.0, 270.0, 0.2), Some(270.0));
    }
}
