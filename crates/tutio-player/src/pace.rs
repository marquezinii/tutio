//! How often the UI hears about properties mpv changes on every frame.
//!
//! mpv reports `time-pos` once per video frame (30 to 60 times a second) and the demuxer's
//! cache as fast as it fills. Each report used to cross into the WebView as an event and
//! re-render the controls: steady CPU for numbers nobody reads that often. The pacer passes on
//! at most one value per interval and holds the newest one back in between; a held value goes
//! out when its interval ends, or at once before any other event, so the page never acts on
//! (a pause, the end) with a stale position.

use std::time::{Duration, Instant};

use crate::PlayerEvent;

/// Properties passed on at most once per interval. A clock on screen ticks once a second, so
/// four positions a second keep it and the seek bar on time.
const PACED: &[(&str, Duration)] = &[
    ("time-pos", Duration::from_millis(250)),
    ("demuxer-cache-time", Duration::from_millis(1000)),
];

/// Whether the demuxer holds all it may. Full, it still loads a bit each time a bit is played and
/// says so each time: the UI hears "full" at once, and "not any more" once it has been loading for
/// this long.
const FULL: &str = "demuxer-cache-idle";
const LOADING_FOR: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Full {
    told: bool,
    /// Since when it loads, while the UI still thinks it is full.
    loading: Option<Instant>,
}

impl Full {
    /// What to pass on now that mpv said `value`; nothing for a file that unloads.
    fn hear(&mut self, value: &serde_json::Value, now: Instant) -> Option<PlayerEvent> {
        match value.as_bool() {
            Some(true) => {
                self.loading = None;
                (!std::mem::replace(&mut self.told, true)).then(|| Self::event(true))
            }
            Some(false) => {
                if self.told {
                    self.loading.get_or_insert(now);
                }
                None
            }
            None => {
                self.loading = None;
                std::mem::take(&mut self.told).then(|| Self::event(false))
            }
        }
    }

    fn due(&mut self, now: Instant) -> Option<PlayerEvent> {
        self.loading.take_if(|since| now >= *since + LOADING_FOR)?;
        self.told = false;
        Some(Self::event(false))
    }

    fn event(full: bool) -> PlayerEvent {
        PlayerEvent::Property {
            name: FULL.to_owned(),
            value: full.into(),
        }
    }
}

struct Slot {
    name: &'static str,
    every: Duration,
    /// When a value of this property last went out.
    sent: Option<Instant>,
    /// The newest value not passed on yet.
    held: Option<serde_json::Value>,
}

impl Slot {
    fn due(&self, now: Instant) -> bool {
        self.sent
            .is_none_or(|sent| now.saturating_duration_since(sent) >= self.every)
    }

    fn release(&mut self, now: Instant) -> Option<PlayerEvent> {
        let value = self.held.take()?;
        self.sent = Some(now);
        Some(PlayerEvent::Property {
            name: self.name.to_owned(),
            value,
        })
    }
}

pub(crate) struct Pacer {
    slots: Vec<Slot>,
    full: Full,
}

impl Default for Pacer {
    fn default() -> Self {
        Self {
            slots: PACED
                .iter()
                .map(|&(name, every)| Slot {
                    name,
                    every,
                    sent: None,
                    held: None,
                })
                .collect(),
            full: Full::default(),
        }
    }
}

impl Pacer {
    /// What to pass on, in order, now that mpv sent `event`.
    pub(crate) fn offer(&mut self, event: PlayerEvent, now: Instant) -> Vec<PlayerEvent> {
        match event {
            PlayerEvent::Property { name, value }
                if value.is_number() && self.slots.iter().any(|s| s.name == name) =>
            {
                if let Some(slot) = self.slots.iter_mut().find(|s| s.name == name) {
                    slot.held = Some(value);
                }
                // This one, if its interval is over, and any other whose interval ended while
                // mpv kept sending positions.
                self.due(now)
            }
            PlayerEvent::Property { name, value } if name == FULL => {
                let mut out = self.due(now);
                out.extend(self.full.hear(&value, now));
                out
            }
            event => {
                // Anything else (a pause, a seek finishing, the end, a property unloading)
                // comes after the newest held values, as it did in mpv.
                let mut out: Vec<_> = self
                    .slots
                    .iter_mut()
                    .filter_map(|s| s.release(now))
                    .collect();
                out.push(event);
                out
            }
        }
    }

    /// Held values whose interval is over.
    pub(crate) fn due(&mut self, now: Instant) -> Vec<PlayerEvent> {
        self.slots
            .iter_mut()
            .filter(|s| s.held.is_some() && s.due(now))
            .filter_map(|s| s.release(now))
            .chain(self.full.due(now))
            .collect()
    }

    /// How long the event loop may wait for mpv before a held value is due; `None` when
    /// nothing is held.
    pub(crate) fn wait(&self, now: Instant) -> Option<Duration> {
        self.slots
            .iter()
            .filter(|s| s.held.is_some())
            .map(|s| match s.sent {
                Some(sent) => (sent + s.every).saturating_duration_since(now),
                None => Duration::ZERO,
            })
            .chain(
                self.full
                    .loading
                    .map(|since| (since + LOADING_FOR).saturating_duration_since(now)),
            )
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prop(name: &str, value: serde_json::Value) -> PlayerEvent {
        PlayerEvent::Property {
            name: name.into(),
            value,
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_first_position_goes_out_at_once_and_the_next_ones_once_per_interval() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        assert_eq!(
            p.offer(prop("time-pos", json!(1.0)), t0),
            [prop("time-pos", json!(1.0))]
        );
        assert!(
            p.offer(prop("time-pos", json!(1.03)), t0 + ms(33))
                .is_empty()
        );
        assert!(
            p.offer(prop("time-pos", json!(1.07)), t0 + ms(66))
                .is_empty()
        );
        // The interval is over: the newest value goes, the older held one is dropped.
        assert_eq!(
            p.offer(prop("time-pos", json!(1.25)), t0 + ms(250)),
            [prop("time-pos", json!(1.25))]
        );
    }

    #[test]
    fn a_held_position_goes_out_when_its_interval_ends_even_if_mpv_says_nothing_more() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        p.offer(prop("time-pos", json!(5.0)), t0);
        // A seek while paused: one new position, then silence.
        assert!(
            p.offer(prop("time-pos", json!(42.0)), t0 + ms(100))
                .is_empty()
        );
        assert_eq!(p.wait(t0 + ms(100)), Some(ms(150)));
        assert!(p.due(t0 + ms(200)).is_empty());
        assert_eq!(p.due(t0 + ms(250)), [prop("time-pos", json!(42.0))]);
        assert_eq!(p.wait(t0 + ms(250)), None);
    }

    #[test]
    fn any_other_event_comes_after_the_newest_held_values() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        p.offer(prop("time-pos", json!(9.0)), t0);
        p.offer(prop("time-pos", json!(9.1)), t0 + ms(100));
        // The page saves the position on pause: it must already have the last one.
        assert_eq!(
            p.offer(prop("pause", json!(true)), t0 + ms(120)),
            [prop("time-pos", json!(9.1)), prop("pause", json!(true))]
        );
        assert_eq!(p.wait(t0 + ms(120)), None);
        assert_eq!(
            p.offer(PlayerEvent::Shutdown, t0 + ms(130)),
            [PlayerEvent::Shutdown]
        );
    }

    #[test]
    fn a_position_that_is_not_a_number_is_never_held() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        p.offer(prop("time-pos", json!(3.0)), t0);
        p.offer(prop("time-pos", json!(3.1)), t0 + ms(50));
        // A file unloading: null right away, after the last real position.
        assert_eq!(
            p.offer(prop("time-pos", json!(null)), t0 + ms(60)),
            [prop("time-pos", json!(3.1)), prop("time-pos", json!(null))]
        );
    }

    #[test]
    fn each_paced_property_keeps_its_own_interval() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        p.offer(prop("demuxer-cache-time", json!(10.0)), t0);
        p.offer(prop("time-pos", json!(0.0)), t0);
        p.offer(prop("demuxer-cache-time", json!(12.0)), t0 + ms(100));
        // Positions keep flowing; the cache's held value still goes out after its second,
        // without waiting for silence.
        let mut seen = Vec::new();
        for i in 1..=8 {
            seen.extend(p.offer(prop("time-pos", json!(i as f64 * 0.25)), t0 + ms(250 * i)));
        }
        assert!(seen.contains(&prop("demuxer-cache-time", json!(12.0))));
        assert_eq!(
            seen.iter()
                .filter(|e| matches!(e, PlayerEvent::Property { name, .. } if name == "time-pos"))
                .count(),
            8
        );
    }

    #[test]
    fn other_properties_are_never_held() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        for i in 0..5 {
            assert_eq!(
                p.offer(prop("volume", json!(50 + i)), t0 + ms(i)),
                [prop("volume", json!(50 + i))]
            );
        }
    }

    #[test]
    fn a_full_player_says_so_once_and_unsays_it_only_when_it_loads_for_a_while() {
        let (start, mut pacer) = (Instant::now(), Pacer::default());
        let at = |ms| start + Duration::from_millis(ms);
        let idle = |on: bool| prop(FULL, on.into());
        assert_eq!(pacer.offer(idle(false), at(0)), []);
        assert_eq!(pacer.offer(idle(true), at(100)), [idle(true)]);
        // A bit loaded for every bit played.
        for ms in (200..2000).step_by(200) {
            assert_eq!(pacer.offer(idle(false), at(ms)), []);
            assert_eq!(pacer.offer(idle(true), at(ms + 50)), []);
        }
        assert_eq!(pacer.wait(at(2000)), None);
        assert_eq!(pacer.offer(idle(false), at(3000)), []);
        assert_eq!(pacer.wait(at(3400)), Some(Duration::from_millis(600)));
        assert_eq!(pacer.due(at(3999)), []);
        assert_eq!(pacer.due(at(4000)), [idle(false)]);
        assert_eq!(pacer.due(at(9000)), []);
        // The next file: whatever this one was, it isn't.
        assert_eq!(pacer.offer(idle(true), at(9000)), [idle(true)]);
        assert_eq!(
            pacer.offer(prop(FULL, json!(null)), at(9100)),
            [idle(false)]
        );
        assert_eq!(pacer.offer(idle(true), at(9200)), [idle(true)]);
    }

    /// Positions wait for their interval whatever else is said of the buffer.
    #[test]
    fn a_player_filling_up_takes_no_position_along() {
        let (now, mut pacer) = (Instant::now(), Pacer::default());
        let later = now + Duration::from_millis(50);
        assert_eq!(pacer.offer(prop("time-pos", json!(1.0)), now).len(), 1);
        assert_eq!(pacer.offer(prop("time-pos", json!(1.1)), later), []);
        assert_eq!(pacer.offer(prop(FULL, json!(true)), later).len(), 1);
    }
}
