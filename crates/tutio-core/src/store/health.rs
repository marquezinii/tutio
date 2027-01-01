//! What happened with each source add-on on this device, hour by hour ([`crate::health`]). Local
//! only: never synced, never in a backup, gone with the source history.

use rusqlite::params;
use sha2::{Digest, Sha256};

use super::{Store, now};
use crate::addon::Addon;
use crate::error::Result;
use crate::health::{self, AddonHealth, Event, HOUR_SECS, Tally, What};

/// What an add-on goes by here: its address may hold a personal key, and nothing needs it back.
fn mark(addon_url: &str) -> String {
    let hash = Sha256::digest(addon_url.as_bytes());
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

impl Store {
    /// Adds what happened to each add-on's record. One that isn't installed (removed meanwhile, or
    /// gone with the account) leaves nothing.
    pub fn record_health(&self, events: &[Event]) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        self.atomically(|| {
            for e in events {
                let installed: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM addons WHERE transport_url = ?1)",
                    [&e.addon_url],
                    |r| r.get(0),
                )?;
                if !installed || e.count == 0 {
                    continue;
                }
                let addon = mark(&e.addon_url);
                if e.what.is_answer() {
                    self.conn.execute(
                        "UPDATE source_health SET streak = 0 WHERE addon = ?1 AND streak > 0",
                        [&addon],
                    )?;
                }
                let streak = if e.what.is_trouble() { e.count } else { 0 };
                self.conn.execute(
                    "INSERT INTO source_health (addon, hour, what, count, ms, streak)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(addon, hour, what) DO UPDATE SET
                       count = count + excluded.count, ms = ms + excluded.ms,
                       streak = streak + excluded.streak",
                    params![
                        addon,
                        e.at.div_euclid(HOUR_SECS),
                        e.what.name(),
                        e.count,
                        e.ms as i64,
                        streak
                    ],
                )?;
            }
            Ok(())
        })
    }

    /// The health of each of `addons` that gives sources, in their order. `utc_offset`: how many
    /// minutes the person's clock is ahead of UTC.
    pub fn health(&self, addons: &[Addon], utc_offset: i32) -> Result<Vec<AddonHealth>> {
        let gives_sources = |a: &&Addon| {
            let mut offers = a.manifest.resources.iter();
            offers.any(|r| r.name() == crate::Resource::Stream.as_str())
        };
        let mut stmt = self
            .conn
            .prepare("SELECT hour, what, count, ms, streak FROM source_health WHERE addon = ?1")?;
        let of = |addon: &Addon| {
            let rows = stmt.query_map([mark(&addon.transport_url)], |r| {
                // One a newer version wrote is left out.
                let what = What::named(&r.get::<_, String>(1)?);
                let (hour, count, ms, streak) = (r.get(0)?, r.get(2)?, r.get(3)?, r.get(4)?);
                Ok(what.map(|what| Tally {
                    hour,
                    what,
                    count,
                    ms,
                    streak,
                }))
            })?;
            let tallies: Vec<Option<Tally>> = rows.collect::<rusqlite::Result<_>>()?;
            let tallies: Vec<Tally> = tallies.into_iter().flatten().collect();
            let url = &addon.transport_url;
            Ok(health::health(url, &tallies, now(), utc_offset))
        };
        addons.iter().filter(gives_sources).map(of).collect()
    }

    /// The addresses of those of `addons` that are down ([`health::is_down`]).
    pub fn down(&self, addons: &[Addon]) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT hour, streak FROM source_health WHERE addon = ?1 AND streak > 0")?;
        let mut down = Vec::new();
        for url in addons.iter().map(|a| &a.transport_url) {
            let failures = stmt.query_map([mark(url)], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let failures: Vec<(i64, i64)> = failures.collect::<rusqlite::Result<_>>()?;
            if health::is_down(&failures, now()) {
                down.push(url.clone());
            }
        }
        Ok(down)
    }

    /// Forgets what is older than the days shown (called at startup).
    pub(super) fn prune_health(&self) -> Result<usize> {
        // One day more: the first one shown is whole.
        let first = now() / HOUR_SECS - (health::DAYS as i64 + 1) * 24;
        Ok(self
            .conn
            .execute("DELETE FROM source_health WHERE hour < ?1", [first])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::{HealthState, Trouble};

    fn addon(url: &str, resource: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({
                "id": url, "name": url, "types": ["movie"], "resources": [resource]
            }))
            .unwrap(),
            enabled: true,
        }
    }

    const A: &str = "https://a.example/SECRETKEY/manifest.json";

    fn with(addons: &[Addon]) -> Store {
        let s = Store::open_in_memory().unwrap();
        for a in addons {
            s.upsert_addon(a).unwrap();
        }
        s
    }

    fn event(what: What, ms: u64) -> Event {
        Event::new(A, what, ms)
    }

    #[test]
    fn what_happened_adds_up_and_names_no_address() {
        let addons = [addon(A, "stream"), addon("https://meta/", "meta")];
        let s = with(&addons);
        let failed = event(What::Failed(Trouble::Timeout), 20_000);
        s.record_health(&[event(What::Found, 1000), event(What::Found, 3000), failed])
            .unwrap();
        let told = s.health(&addons, 0).unwrap();
        assert_eq!(told.len(), 1, "only add-ons that give sources");
        let a = &told[0];
        assert_eq!((a.asked, a.answered, a.answer_ms), (3, 2, Some(2000)));
        assert_eq!(a.state, HealthState::Good);
        let kept: String = s
            .conn
            .query_row("SELECT group_concat(addon) FROM source_health", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!kept.contains("SECRET") && !kept.contains("example"));
    }

    /// Three failures in a row are an add-on that is gone; one answer and it is back.
    #[test]
    fn an_answer_ends_a_run_of_failures() {
        let addons = [addon(A, "stream")];
        let s = with(&addons);
        let state = || s.health(&addons, 0).unwrap()[0].state;
        let failed = || event(What::Failed(Trouble::Unreachable), 90);
        s.record_health(&vec![event(What::Found, 900); 20]).unwrap();
        s.record_health(&[failed(), failed()]).unwrap();
        assert_eq!(state(), HealthState::Good);
        s.record_health(&[event(What::Played, 0), failed()])
            .unwrap();
        assert_eq!(state(), HealthState::Down);
        s.record_health(&[event(What::Nothing, 900)]).unwrap();
        assert_eq!(state(), HealthState::Good);
    }

    /// Down for the evening: until it answers, or until so long passed that it may be back.
    #[test]
    fn an_add_on_is_down_for_an_evening_at_most() {
        let addons = [addon(A, "stream"), addon("https://b/", "stream")];
        let failed = |hours_ago: i64| Event {
            at: now() - hours_ago * HOUR_SECS,
            ..event(What::Failed(Trouble::Timeout), 20_000)
        };
        let down = |events: &[Event]| {
            let s = with(&addons);
            s.record_health(events).unwrap();
            s.down(&addons).unwrap()
        };
        assert!(down(&[failed(0), failed(0)]).is_empty());
        assert_eq!(down(&[failed(50), failed(50), failed(3)]), [A]);
        assert!(down(&[failed(5), failed(5), failed(5)]).is_empty());
        let back = event(What::Nothing, 900);
        assert!(down(&[failed(0), failed(0), failed(0), back]).is_empty());
    }

    #[test]
    fn an_add_on_gone_meanwhile_leaves_nothing() {
        let addons = [addon(A, "stream")];
        let s = with(&addons);
        s.remove_addon(A).unwrap();
        s.record_health(&[event(What::Found, 1)]).unwrap();
        assert_eq!(s.health(&addons, 0).unwrap()[0].asked, 0);
    }

    #[test]
    fn health_goes_with_the_source_history_and_with_time() {
        let addons = [addon(A, "stream")];
        let s = with(&addons);
        let asked = || {
            let days = s.health(&addons, 0).unwrap().remove(0).days;
            days.iter().map(|d| d.asked).sum::<i64>()
        };
        let days_ago = |days: i64| Event {
            at: now() - days * 24 * 3600,
            ..event(What::Found, 1)
        };
        s.record_health(&[days_ago(0), days_ago(29), days_ago(40)])
            .unwrap();
        s.prune_source_records(30 * 24 * 3600).unwrap();
        let left: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM source_health", [], |r| r.get(0))
            .unwrap();
        assert_eq!((left, asked()), (2, 2));
        s.clear_source_history().unwrap();
        assert_eq!(asked(), 0);
    }
}
