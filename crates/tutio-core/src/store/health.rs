//! What happened with each source add-on on this device, hour by hour ([`crate::health`]). Local
//! only: never synced, never in a backup, gone with the source history.

use rusqlite::params;
use sha2::{Digest, Sha256};

use super::{Store, now};
use crate::addon::Addon;
use crate::error::Result;
use crate::health::{self, AddonHealth, Event, FailedTitle, HOUR_SECS, Tally, What};

/// What an add-on goes by here: its address may hold a personal key, and nothing needs it back. Nor
/// the titles it failed on.
fn mark(name: &str) -> String {
    let hash = Sha256::digest(name.as_bytes());
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn gives_sources(addon: &Addon) -> bool {
    let mut offers = addon.manifest.resources.iter();
    offers.any(|r| r.name() == crate::Resource::Stream.as_str())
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
                let (hour, what) = (e.at.div_euclid(HOUR_SECS), e.what.name());
                if e.what.is_answer() {
                    self.conn
                        .execute("DELETE FROM source_failing WHERE addon = ?1", [&addon])?;
                } else if e.what.is_trouble() {
                    let title = mark(&e.title);
                    // Its page asked, and then the list by hand: the same failure, seen twice.
                    let again: bool = self.conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM source_failing
                         WHERE addon = ?1 AND title = ?2 AND hour >= ?3 - 1)",
                        params![addon, title, hour],
                        |r| r.get(0),
                    )?;
                    self.conn.execute(
                        "INSERT OR REPLACE INTO source_failing (addon, title, hour, what)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![addon, title, hour, what],
                    )?;
                    if again {
                        continue;
                    }
                }
                self.conn.execute(
                    "INSERT INTO source_health (addon, hour, what, count, ms)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(addon, hour, what) DO UPDATE SET
                       count = count + excluded.count, ms = ms + excluded.ms",
                    params![addon, hour, what, e.count, e.ms as i64],
                )?;
            }
            Ok(())
        })
    }

    /// The health of each of `addons` that gives sources, in their order. `utc_offset`: how many
    /// minutes the person's clock is ahead of UTC.
    pub fn health(&self, addons: &[Addon], utc_offset: i32) -> Result<Vec<AddonHealth>> {
        let mut stmt = self
            .conn
            .prepare("SELECT hour, what, count, ms FROM source_health WHERE addon = ?1")?;
        let of = |addon: &Addon| {
            let url = &addon.transport_url;
            let rows = stmt.query_map([mark(url)], |r| {
                // One a newer version wrote is left out.
                let what = What::named(&r.get::<_, String>(1)?);
                let (hour, count, ms) = (r.get(0)?, r.get(2)?, r.get(3)?);
                Ok(what.map(|what| Tally {
                    hour,
                    what,
                    count,
                    ms,
                }))
            })?;
            let tallies: Vec<Option<Tally>> = rows.collect::<rusqlite::Result<_>>()?;
            let tallies: Vec<Tally> = tallies.into_iter().flatten().collect();
            let failing = self.failed_titles(url)?;
            Ok(health::health(url, &tallies, &failing, now(), utc_offset))
        };
        let sources = addons.iter().filter(|a| gives_sources(a));
        sources.map(of).collect()
    }

    /// The titles the add-on at `addon_url` failed on since it last answered.
    fn failed_titles(&self, addon_url: &str) -> Result<Vec<FailedTitle>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT hour, what FROM source_failing WHERE addon = ?1")?;
        let rows = stmt.query_map([mark(addon_url)], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?))
        })?;
        let rows: Vec<(i64, String)> = rows.collect::<rusqlite::Result<_>>()?;
        let failing = rows.into_iter().filter_map(|(hour, what)| {
            let What::Failed(trouble) = What::named(&what)? else {
                return None;
            };
            Some(FailedTitle { hour, trouble })
        });
        Ok(failing.collect())
    }

    /// The addresses of those of `addons` that are down ([`health::is_down`]). Nobody, when that is
    /// every one that gives sources: more likely this device, and then they are all waited for.
    pub fn down(&self, addons: &[Addon]) -> Result<Vec<String>> {
        let (mut down, mut up) = (Vec::new(), false);
        for addon in addons.iter().filter(|a| gives_sources(a)) {
            if health::is_down(&self.failed_titles(&addon.transport_url)?, now()) {
                down.push(addon.transport_url.clone());
            } else {
                up = true;
            }
        }
        Ok(if up { down } else { Vec::new() })
    }

    /// Forgets what is older than the days shown (called at startup).
    pub(super) fn prune_health(&self) -> Result<usize> {
        // One day more: the first one shown is whole.
        let first = now() / HOUR_SECS - (health::DAYS as i64 + 1) * 24;
        let mut gone = 0;
        for table in ["source_health", "source_failing"] {
            let old = format!("DELETE FROM {table} WHERE hour < ?1");
            gone += self.conn.execute(&old, [first])?;
        }
        Ok(gone)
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

    /// It failed on `title`, so many hours ago.
    fn failed(title: &str, hours_ago: i64) -> Event {
        Event {
            title: title.into(),
            at: now() - hours_ago * HOUR_SECS,
            ..event(What::Failed(Trouble::Timeout), 20_000)
        }
    }

    #[test]
    fn what_happened_adds_up_and_names_no_address() {
        let addons = [addon(A, "stream"), addon("https://meta/", "meta")];
        let s = with(&addons);
        let found = |ms| event(What::Found, ms);
        s.record_health(&[found(1000), found(3000), failed("tt7654321", 0)])
            .unwrap();
        let told = s.health(&addons, 0).unwrap();
        assert_eq!(told.len(), 1, "only add-ons that give sources");
        let a = &told[0];
        assert_eq!((a.asked, a.answered, a.answer_ms), (3, 2, Some(2000)));
        assert_eq!(a.state, HealthState::Good);
        let kept: String = s
            .conn
            .query_row(
                "SELECT (SELECT group_concat(addon) FROM source_health)
                   || (SELECT addon || title FROM source_failing)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        for name in ["SECRET", "example", "7654321"] {
            assert!(!kept.contains(name), "{kept}");
        }
    }

    /// The title's page asks, then the list by hand: five good titles and a bad one are no habit.
    #[test]
    fn a_title_asked_again_fails_once() {
        let addons = [addon(A, "stream")];
        let s = with(&addons);
        s.record_health(&vec![event(What::Found, 900); 5]).unwrap();
        for _ in 0..3 {
            s.record_health(&[failed("tt1", 0)]).unwrap();
        }
        let told = || s.health(&addons, 0).unwrap().remove(0);
        assert_eq!((told().asked, told().state), (6, HealthState::Good));
        // Another evening is another failure.
        s.record_health(&[event(What::Found, 900), failed("tt1", 20), failed("tt1", 0)])
            .unwrap();
        assert_eq!(told().asked, 9);
    }

    /// Three titles one after another are an add-on that is gone; one answer and it is back. One
    /// title, however often, is that title.
    #[test]
    fn an_answer_ends_a_run_of_failures() {
        let addons = [addon(A, "stream")];
        let s = with(&addons);
        let state = || s.health(&addons, 0).unwrap()[0].state;
        s.record_health(&vec![event(What::Found, 900); 40]).unwrap();
        s.record_health(&vec![failed("tt1", 0); 4]).unwrap();
        s.record_health(&[failed("tt2", 0)]).unwrap();
        assert_eq!(state(), HealthState::Good);
        s.record_health(&[event(What::Played, 0), failed("tt3", 0)])
            .unwrap();
        assert_eq!(state(), HealthState::Down);
        s.record_health(&[event(What::Nothing, 900)]).unwrap();
        assert_eq!(state(), HealthState::Good);
    }

    /// Down for the evening: until it answers, or until so long passed that it may be back.
    #[test]
    fn an_add_on_is_down_for_an_evening_at_most() {
        let addons = [addon(A, "stream"), addon("https://b/", "stream")];
        let down = |events: &[Event]| {
            let s = with(&addons);
            s.record_health(events).unwrap();
            s.down(&addons).unwrap()
        };
        let run = |[a, b, c]: [i64; 3]| [failed("tt1", a), failed("tt2", b), failed("tt3", c)];
        assert!(down(&run([0, 0, 0])[..2]).is_empty());
        assert!(down(&vec![failed("tt1", 0); 5]).is_empty());
        assert_eq!(down(&run([50, 50, 3])), [A]);
        assert!(down(&run([5, 5, 5])).is_empty());
        let mut back = run([0, 0, 0]).to_vec();
        back.push(event(What::Nothing, 900));
        assert!(down(&back).is_empty());
    }

    /// Every add-on at once is this home's internet, or a mistake: they are all waited for.
    #[test]
    fn everybody_down_is_nobody_down() {
        let all = [addon(A, "stream"), addon("https://b/", "stream")];
        let s = with(&all);
        for title in ["tt1", "tt2", "tt3"] {
            let other = Event {
                addon_url: "https://b/".into(),
                ..failed(title, 0)
            };
            s.record_health(&[failed(title, 0), other]).unwrap();
        }
        assert!(s.down(&all).unwrap().is_empty());
        // One that gives no sources can't tell.
        let meta = addon("https://meta/", "meta");
        assert!(s.down(&[all[0].clone(), meta]).unwrap().is_empty());
        let fine = addon("https://c/", "stream");
        let down = s.down(&[all[0].clone(), all[1].clone(), fine]).unwrap();
        assert_eq!(down, [A, "https://b/"]);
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
        s.record_health(&[failed("tt1", 0), failed("tt2", 40 * 24)])
            .unwrap();
        let left = |table: &str| -> i64 {
            let count = format!("SELECT COUNT(*) FROM {table}");
            s.conn.query_row(&count, [], |r| r.get(0)).unwrap()
        };
        s.prune_source_records(30 * 24 * 3600).unwrap();
        assert_eq!((left("source_health"), asked()), (3, 3));
        assert_eq!(left("source_failing"), 1);
        s.clear_source_history().unwrap();
        assert_eq!((asked(), left("source_failing")), (0, 0));
    }
}
