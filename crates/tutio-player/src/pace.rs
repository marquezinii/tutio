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
}
