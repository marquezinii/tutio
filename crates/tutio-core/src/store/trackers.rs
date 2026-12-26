//! A profile's connections to Trakt and SIMKL and the seen marks still to be sent to them
//! (`crate::trackers` talks to the services). Device-local (decision C-1 of the integrations
//! design): the tokens never sync, never go into a backup and go with the profile. The seen
//! marks and positions the services send back come in through [`Store::import_seen_mark`] and
//! [`Store::import_progress`], which hold rule C-6.

use rusqlite::{OptionalExtension, params};

use super::{FINISHED_AT, Progress, SeenMark, Store, now};
use crate::error::Result;
use crate::keys;
use crate::trackers::{DeviceCode, SCROBBLE_AT};

/// The most seen marks waiting for one service of one profile: past it the oldest go. A device
/// offline for months must not grow the database without end.
pub const MAX_QUEUED_MARKS: i64 = 1000;

/// Room an import from a service always leaves under the sync server's caps (R-TRK-4,
/// R-SYNC-10): a long history stops coming in before the account fills, so what the household
/// watches from then on still syncs.
pub const IMPORT_HEADROOM: usize = 2000;

/// How much later than the position saved here a service may date the stop that saved it (the
/// clocks differ, and a stop can wait to be sent)...
const SAME_STOP_AFTER: i64 = 600;
/// ...and how much earlier: some date a viewing from its start.
const SAME_STOP_BEFORE: i64 = 24 * 3600;

/// What importing one seen mark or position did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Imported {
    /// A new row.
    Added,
    /// A row that was already here took the service's newer position.
    Updated,
    /// Nothing to do (already here, or this side changed later).
    Skipped,
    /// It would have been a new row, but the import had no room left for one (`IMPORT_HEADROOM`).
    NoRoom,
}

#[cfg(test)]
impl Imported {
    /// Whether the profile's data changed.
    fn changed(self) -> bool {
        matches!(self, Self::Added | Self::Updated)
    }
}

/// Tries before a seen mark the service keeps refusing is given up.
pub const MAX_MARK_TRIES: i64 = 30;

/// A profile's connection to one service. The tokens never leave the core: no command returns
/// this, and it has no `Debug` so a log line can't print them.
#[derive(Clone, PartialEq)]
pub struct TrackerAccount {
    /// `trakt` or `simkl`.
    pub service: String,
    pub access_token: String,
    /// Trakt's (SIMKL's tokens don't expire and come without one).
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token stops working (`None`: never).
    pub expires_at: Option<i64>,
    /// The person's name on the service ("Connected as …").
    pub username: Option<String>,
    /// The service refused the token and no refresh helped: only connecting again fixes it.
    pub needs_reconnect: bool,
    pub connected_at: i64,
    /// When the service's history last came in (`None`: not since connecting).
    pub imported_at: Option<i64>,
    /// The service's own "last change" marker at that import: the next one is skipped while it
    /// stays the same.
    pub activity: Option<String>,
    /// How many older items that import left on the service to keep the account under its sync
    /// caps (0: none).
    pub left_out: i64,
}

/// A seen mark waiting to be sent.
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedMark {
    pub item_id: String,
    pub meta_type: String,
    pub watched_at: i64,
    pub tries: i64,
}

/// A code `profile` is connecting `service` with, until it is typed there or runs out. No `Debug`:
/// once approved, `device_code` is what the tokens are asked with.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingCode {
    pub profile: i64,
    pub service: String,
    pub device_code: String,
    pub user_code: String,
    pub verification_url: String,
    /// Seconds between polls.
    pub interval: u64,
    pub expires_at: i64,
}

impl Store {
    /// The codes still good, whoever they are of. A deleted profile's just runs out: no other
    /// profile ever gets its id.
    fn waiting_codes(&self) -> Result<Vec<WaitingCode>> {
        let saved = self.setting(keys::TRACKER_CODES)?;
        let mut codes: Vec<WaitingCode> = saved
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        codes.retain(|c| c.expires_at > now());
        Ok(codes)
    }

    /// The code `profile` is connecting `service` with, if it still works.
    pub fn tracker_code(&self, profile: i64, service: &str) -> Result<Option<WaitingCode>> {
        let mut codes = self.waiting_codes()?.into_iter();
        Ok(codes.find(|c| c.profile == profile && c.service == service))
    }

    /// `profile` starts connecting `service` with `code`, in place of the one before; `None`:
    /// connected, refused, or given up.
    pub fn set_tracker_code(
        &self,
        profile: i64,
        service: &str,
        code: Option<&DeviceCode>,
    ) -> Result<()> {
        let mut codes = self.waiting_codes()?;
        codes.retain(|c| c.profile != profile || c.service != service);
        codes.extend(code.map(|c| WaitingCode {
            profile,
            service: service.to_owned(),
            device_code: c.device_code.clone(),
            user_code: c.user_code.clone(),
            verification_url: c.verification_url.clone(),
            interval: c.interval,
            expires_at: now().saturating_add_unsigned(c.expires_in),
        }));
        self.set_setting(keys::TRACKER_CODES, &serde_json::to_string(&codes)?)
    }

    /// `profile`'s connection to `service`, if any.
    pub fn tracker_account(&self, profile: i64, service: &str) -> Result<Option<TrackerAccount>> {
        Ok(self
            .conn
            .query_row(
                "SELECT service, access_token, refresh_token, expires_at, username,
                        needs_reconnect, connected_at, imported_at, activity, left_out
                 FROM tracker_accounts WHERE profile_id = ?1 AND service = ?2",
                params![profile, service],
                row_to_account,
            )
            .optional()?)
    }

    /// Every connection on this device, with its profile.
    pub fn tracker_accounts(&self) -> Result<Vec<(i64, TrackerAccount)>> {
        let mut stmt = self.conn.prepare(
            "SELECT service, access_token, refresh_token, expires_at, username,
                    needs_reconnect, connected_at, imported_at, activity, left_out, profile_id
             FROM tracker_accounts ORDER BY profile_id, service",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(10)?, row_to_account(r)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Connect `profile` to `service` (again): the new tokens replace any old ones, and the
    /// service's history comes in again with the next import.
    pub fn connect_tracker(
        &self,
        profile: i64,
        service: &str,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_at: Option<i64>,
        username: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tracker_accounts
               (profile_id, service, access_token, refresh_token, expires_at, username,
                needs_reconnect, connected_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)
             ON CONFLICT(profile_id, service) DO UPDATE SET
               access_token = excluded.access_token, refresh_token = excluded.refresh_token,
               expires_at = excluded.expires_at, username = excluded.username,
               needs_reconnect = 0, connected_at = excluded.connected_at,
               imported_at = NULL, activity = NULL, left_out = 0",
            params![
                profile,
                service,
                access_token,
                refresh_token,
                expires_at,
                username,
                now()
            ],
        )?;
        Ok(())
    }

    /// New tokens from a refresh.
    pub fn renew_tracker_tokens(
        &self,
        profile: i64,
        service: &str,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_at: Option<i64>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE tracker_accounts SET access_token = ?3,
               refresh_token = COALESCE(?4, refresh_token), expires_at = ?5, needs_reconnect = 0
             WHERE profile_id = ?1 AND service = ?2",
            params![profile, service, access_token, refresh_token, expires_at],
        )?;
        Ok(())
    }

    /// The service refused the token for good: Settings asks to connect again (C-7). What
    /// waits to be sent stays, for after that.
    pub fn tracker_needs_reconnect(&self, profile: i64, service: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tracker_accounts SET needs_reconnect = 1 WHERE profile_id = ?1 AND service = ?2",
            params![profile, service],
        )?;
        Ok(())
    }

    /// The service's history came in at `at`, its own marker then being `activity`, leaving
    /// `left_out` older items there (see [`IMPORT_HEADROOM`]).
    pub fn tracker_imported(
        &self,
        profile: i64,
        service: &str,
        at: i64,
        activity: Option<&str>,
        left_out: usize,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE tracker_accounts SET imported_at = ?3, activity = ?4, left_out = ?5
             WHERE profile_id = ?1 AND service = ?2",
            params![profile, service, at, activity, left_out as i64],
        )?;
        Ok(())
    }

    /// How many more seen marks and positions an import may add, every profile together, before
    /// the account would come within [`IMPORT_HEADROOM`] of the sync server's caps.
    pub fn import_budget(&self) -> Result<(usize, usize)> {
        let count = |table: &str| -> Result<usize> {
            let n: i64 =
                self.conn
                    .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            Ok(usize::try_from(n).unwrap_or(0))
        };
        let room =
            |cap: usize, used: usize| cap.saturating_sub(IMPORT_HEADROOM).saturating_sub(used);
        Ok((
            room(super::MAX_CLOUD_SEEN_MARKS, count("watched")?),
            room(super::MAX_CLOUD_PROGRESS, count("progress")?),
        ))
    }

    /// Forget the connection and what was still waiting to be sent. Nothing is deleted on the
    /// service.
    pub fn disconnect_tracker(&self, profile: i64, service: &str) -> Result<()> {
        self.atomically(|| {
            for table in ["tracker_accounts", "tracker_queue"] {
                self.conn.execute(
                    &format!("DELETE FROM {table} WHERE profile_id = ?1 AND service = ?2"),
                    params![profile, service],
                )?;
            }
            Ok(())
        })
    }

    /// Keep a seen mark to send to `service` (C-7): sent when the service can take it, tried
    /// again later otherwise. One per video: a second mark of the same one keeps the earlier
    /// date. Past [`MAX_QUEUED_MARKS`] the oldest go.
    pub fn queue_tracker_mark(
        &self,
        profile: i64,
        service: &str,
        item_id: &str,
        meta_type: &str,
        watched_at: i64,
    ) -> Result<()> {
        self.hold_tracker_mark(profile, service, item_id, meta_type, watched_at, 0)
    }

    /// [`Store::queue_tracker_mark`], left alone until `until` (Unix seconds): the player's own
    /// stop is on its way to the service, and only counts if that gets lost.
    pub fn hold_tracker_mark(
        &self,
        profile: i64,
        service: &str,
        item_id: &str,
        meta_type: &str,
        watched_at: i64,
        until: i64,
    ) -> Result<()> {
        self.atomically(|| {
            self.conn.execute(
                "INSERT INTO tracker_queue
                   (profile_id, service, item_id, meta_type, watched_at, next_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(profile_id, service, item_id) DO UPDATE SET
                   watched_at = MIN(watched_at, excluded.watched_at),
                   next_at = MAX(next_at, excluded.next_at)",
                params![profile, service, item_id, meta_type, watched_at, until],
            )?;
            self.conn.execute(
                "DELETE FROM tracker_queue WHERE profile_id = ?1 AND service = ?2
                   AND item_id NOT IN (SELECT item_id FROM tracker_queue
                                       WHERE profile_id = ?1 AND service = ?2
                                       ORDER BY watched_at DESC, item_id LIMIT ?3)",
                params![profile, service, MAX_QUEUED_MARKS],
            )?;
            Ok(())
        })
    }

    /// Up to `limit` seen marks for `service` whose time to be sent has come, oldest first.
    pub fn due_tracker_marks(
        &self,
        profile: i64,
        service: &str,
        limit: usize,
    ) -> Result<Vec<QueuedMark>> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, meta_type, watched_at, tries FROM tracker_queue
             WHERE profile_id = ?1 AND service = ?2 AND next_at <= ?3
             ORDER BY watched_at, item_id LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![profile, service, now(), limit as i64], |r| {
            Ok(QueuedMark {
                item_id: r.get(0)?,
                meta_type: r.get(1)?,
                watched_at: r.get(2)?,
                tries: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// How many seen marks wait for `service`.
    #[cfg(test)]
    pub(crate) fn queued_tracker_marks(&self, profile: i64, service: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM tracker_queue WHERE profile_id = ?1 AND service = ?2",
            params![profile, service],
            |r| r.get(0),
        )?)
    }

    /// The service took these marks (or will never take them): they leave the queue.
    pub fn tracker_marks_done(&self, profile: i64, service: &str, items: &[String]) -> Result<()> {
        self.atomically(|| {
            for item in items {
                self.conn.execute(
                    "DELETE FROM tracker_queue
                     WHERE profile_id = ?1 AND service = ?2 AND item_id = ?3",
                    params![profile, service, item],
                )?;
            }
            Ok(())
        })
    }

    /// Sending these marks failed: tried again `wait` seconds from now, and given up after
    /// [`MAX_MARK_TRIES`]. `counts` is false when the failure says nothing about the marks
    /// (the token needs a reconnect): then they wait without using up their tries.
    pub fn tracker_marks_failed(
        &self,
        profile: i64,
        service: &str,
        items: &[String],
        wait: i64,
        counts: bool,
    ) -> Result<()> {
        self.atomically(|| {
            for item in items {
                self.conn.execute(
                    "UPDATE tracker_queue SET tries = tries + ?4, next_at = ?5
                     WHERE profile_id = ?1 AND service = ?2 AND item_id = ?3",
                    params![profile, service, item, i64::from(counts), now() + wait],
                )?;
            }
            self.conn.execute(
                "DELETE FROM tracker_queue WHERE profile_id = ?1 AND service = ?2 AND tries >= ?3",
                params![profile, service, MAX_MARK_TRIES],
            )?;
            Ok(())
        })
    }

    /// A seen mark from a service (C-6: history is the union of both sides). Added only when
    /// this profile has no mark for the video yet, dated when it was watched there; an existing
    /// mark is left as it is (no new date, nothing sent to the sync server again). A mark
    /// removed here after it was watched there stays removed: unmarking is the newer choice.
    /// Neither does a video stopped here near its end (the services count it from
    /// [`SCROBBLE_AT`], this app from [`FINISHED_AT`]): its own stop coming back would take it
    /// off "Continue watching".
    /// Without `room` nothing is written: the answer is `NoRoom` where a mark would have been
    /// added.
    pub fn import_seen_mark(&self, profile: i64, mark: &SeenMark, room: bool) -> Result<Imported> {
        let at = mark.marked_at.clamp(1, now());
        self.atomically(|| {
            let removed_after: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM tombstones WHERE profile_id = ?1
                   AND kind = 'watched' AND item_key = ?2 AND deleted_at >= ?3)",
                params![profile, mark.item_id, at],
                |r| r.get(0),
            )?;
            let left_near_the_end: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM progress WHERE profile_id = ?1 AND video_id = ?2
                   AND duration_secs > 0 AND position_secs >= duration_secs * ?3
                   AND position_secs < duration_secs * ?4 AND ?5 BETWEEN updated_at - ?6
                   AND updated_at + ?7)",
                params![
                    profile,
                    mark.item_id,
                    SCROBBLE_AT,
                    FINISHED_AT,
                    at,
                    SAME_STOP_BEFORE,
                    SAME_STOP_AFTER
                ],
                |r| r.get(0),
            )?;
            if removed_after || left_near_the_end {
                return Ok(Imported::Skipped);
            }
            if !room {
                let here: bool = self.conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM watched WHERE profile_id = ?1 AND item_id = ?2)",
                    params![profile, mark.item_id],
                    |r| r.get(0),
                )?;
                return Ok(if here {
                    Imported::Skipped
                } else {
                    Imported::NoRoom
                });
            }
            let added = self.conn.execute(
                "INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(profile_id, item_id) DO NOTHING",
                params![
                    profile,
                    mark.item_id,
                    mark.meta_id,
                    mark.meta_type,
                    mark.name,
                    at
                ],
            )? > 0;
            if !added {
                return Ok(Imported::Skipped);
            }
            self.clear_tombstone(profile, "watched", &mark.item_id)?;
            Ok(Imported::Added)
        })
    }

    /// A position from a service (C-6: the newest side wins, as in sync). The service knows a
    /// percentage (`fraction` of the video); the position comes from this profile's own copy
    /// of the video's length, else from `p.duration_secs` (the service's runtime). With
    /// neither, or when this side changed later (a newer position, a seen mark, removing the
    /// title from "Continue watching"), nothing changes. A position already here is updated
    /// whatever `room` says (it adds no row); without `room` a new one is `NoRoom`, not written.
    pub fn import_progress(
        &self,
        profile: i64,
        p: &Progress,
        fraction: f64,
        room: bool,
    ) -> Result<Imported> {
        if !fraction.is_finite() || fraction <= 0.0 || fraction >= FINISHED_AT {
            return Ok(Imported::Skipped);
        }
        let at = p.updated_at.clamp(1, now());
        self.atomically(|| {
            let local = self.progress(profile, &p.video_id)?;
            if local.as_ref().is_some_and(|l| l.updated_at >= at) {
                return Ok(Imported::Skipped);
            }
            let newer_here: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM tombstones WHERE profile_id = ?1
                     AND kind = 'progress' AND item_key = ?2 AND deleted_at >= ?3)
                     OR EXISTS (SELECT 1 FROM watched WHERE profile_id = ?1
                     AND item_id = ?2 AND marked_at >= ?3)",
                params![profile, p.video_id, at],
                |r| r.get(0),
            )?;
            if newer_here {
                return Ok(Imported::Skipped);
            }
            let duration = local
                .as_ref()
                .map(|l| l.duration_secs)
                .filter(|d| d.is_finite() && *d > 0.0)
                .unwrap_or(p.duration_secs);
            if !duration.is_finite() || duration <= 0.0 {
                return Ok(Imported::Skipped);
            }
            if local.is_none() && !room {
                return Ok(Imported::NoRoom);
            }
            self.conn.execute(
                "INSERT INTO progress
                   (profile_id, video_id, meta_id, meta_type, name, poster, background,
                    position_secs, duration_secs, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(profile_id, video_id) DO UPDATE SET
                   position_secs = excluded.position_secs,
                   duration_secs = excluded.duration_secs,
                   updated_at = excluded.updated_at, dirty = 1",
                params![
                    profile,
                    p.video_id,
                    p.meta_id,
                    p.meta_type,
                    p.name,
                    p.poster,
                    p.background,
                    duration * fraction,
                    duration,
                    at
                ],
            )?;
            self.clear_tombstone(profile, "progress", &p.video_id)?;
            Ok(if local.is_some() {
                Imported::Updated
            } else {
                Imported::Added
            })
        })
    }
}

fn row_to_account(r: &rusqlite::Row<'_>) -> rusqlite::Result<TrackerAccount> {
    Ok(TrackerAccount {
        service: r.get(0)?,
        access_token: r.get(1)?,
        refresh_token: r.get(2)?,
        expires_at: r.get(3)?,
        username: r.get(4)?,
        needs_reconnect: r.get::<_, i64>(5)? != 0,
        connected_at: r.get(6)?,
        imported_at: r.get(7)?,
        activity: r.get(8)?,
        left_out: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{P, progress};

    const TOKEN: &str = "fake-access-token";

    fn connected() -> Store {
        let s = Store::open_in_memory().unwrap();
        s.connect_tracker(
            P,
            "trakt",
            TOKEN,
            Some("fake-refresh"),
            Some(9),
            Some("ana"),
        )
        .unwrap();
        s
    }

    /// Android closed the app with the browser in front: the code typed there still connects,
    /// until it runs out, is given up or the device leaves the account.
    #[test]
    fn a_code_waits_for_its_profile_until_it_runs_out() {
        let s = Store::open_in_memory().unwrap();
        let code = |device: &str, expires_in| DeviceCode {
            device_code: device.into(),
            user_code: "ABCDE".into(),
            verification_url: "https://service.example/pin".into(),
            interval: 5,
            expires_in,
        };
        let waiting = |profile, service| {
            let code = s.tracker_code(profile, service).unwrap();
            code.map(|c| c.device_code)
        };
        s.set_tracker_code(P, "simkl", Some(&code("a", 900)))
            .unwrap();
        s.set_tracker_code(P, "trakt", Some(&code("b", 900)))
            .unwrap();
        s.set_tracker_code(P + 1, "trakt", Some(&code("c", 0)))
            .unwrap();
        assert_eq!(waiting(P, "simkl").as_deref(), Some("a"));
        assert_eq!(waiting(P, "trakt").as_deref(), Some("b"));
        assert_eq!(waiting(P + 1, "simkl"), None, "another profile's");
        assert_eq!(waiting(P + 1, "trakt"), None, "it ran out");
        s.set_tracker_code(P, "simkl", Some(&code("d", 900)))
            .unwrap();
        s.set_tracker_code(P, "trakt", None).unwrap();
        assert_eq!(waiting(P, "simkl").as_deref(), Some("d"));
        assert_eq!(waiting(P, "trakt"), None);
        s.forget_account("Me", &[]).unwrap();
        assert_eq!(s.setting(keys::TRACKER_CODES).unwrap(), None);
    }

    fn mark(id: &str, at: i64) -> SeenMark {
        SeenMark {
            item_id: id.into(),
            meta_id: id.split(':').next().unwrap().into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: at,
        }
    }

    #[test]
    fn a_connection_is_kept_renewed_and_forgotten() {
        let s = connected();
        let a = s.tracker_account(P, "trakt").unwrap().unwrap();
        assert_eq!(a.username.as_deref(), Some("ana"));
        assert!(!a.needs_reconnect && a.imported_at.is_none());
        s.tracker_imported(P, "trakt", 50, Some("x"), 0).unwrap();
        s.tracker_needs_reconnect(P, "trakt").unwrap();
        assert!(
            s.tracker_account(P, "trakt")
                .unwrap()
                .unwrap()
                .needs_reconnect
        );
        // A refresh brings it back; a refresh without a new refresh token keeps the old one.
        s.renew_tracker_tokens(P, "trakt", "fake-new", None, Some(99))
            .unwrap();
        let a = s.tracker_account(P, "trakt").unwrap().unwrap();
        assert_eq!(
            (
                a.access_token.as_str(),
                a.refresh_token.as_deref(),
                a.expires_at
            ),
            ("fake-new", Some("fake-refresh"), Some(99))
        );
        assert!(!a.needs_reconnect);
        assert_eq!(a.imported_at, Some(50));
        // Connecting again starts the import over.
        s.connect_tracker(P, "trakt", TOKEN, None, None, Some("ana"))
            .unwrap();
        assert!(
            s.tracker_account(P, "trakt")
                .unwrap()
                .unwrap()
                .imported_at
                .is_none()
        );
        s.queue_tracker_mark(P, "trakt", "tt1", "movie", 5).unwrap();
        s.disconnect_tracker(P, "trakt").unwrap();
        assert!(s.tracker_account(P, "trakt").unwrap().is_none());
        assert_eq!(s.queued_tracker_marks(P, "trakt").unwrap(), 0);
    }

    /// C-1: a connection is this profile's, on this device. Deleting the profile, or signing
    /// out of the account (which takes every profile), takes it too.
    #[test]
    fn connections_go_with_their_profile_and_with_the_account() {
        let s = connected();
        let other = s.create_profile("Bia", "#000", None).unwrap().id;
        s.connect_tracker(other, "simkl", TOKEN, None, None, None)
            .unwrap();
        s.queue_tracker_mark(other, "simkl", "tt1", "movie", 5)
            .unwrap();
        s.delete_profile(other).unwrap();
        assert!(s.tracker_account(other, "simkl").unwrap().is_none());
        assert_eq!(s.queued_tracker_marks(other, "simkl").unwrap(), 0);
        assert_eq!(s.tracker_accounts().unwrap().len(), 1);

        s.queue_tracker_mark(P, "trakt", "tt1", "movie", 5).unwrap();
        s.forget_account("Principal", &[]).unwrap();
        assert!(s.tracker_accounts().unwrap().is_empty());
        assert_eq!(s.queued_tracker_marks(P, "trakt").unwrap(), 0);
    }

    /// C-1: tokens never travel. A backup file carries no trace of them, and a connected but
    /// otherwise untouched device still counts as fresh for the account's first sign-in.
    #[test]
    fn tokens_stay_out_of_backups_and_sync() {
        let s = connected();
        let file = serde_json::to_string(&s.export().unwrap()).unwrap();
        assert!(
            !file.contains(TOKEN) && !file.contains("fake-refresh"),
            "{file}"
        );
        assert!(!file.contains("trakt"), "{file}");
        assert!(s.is_pristine().unwrap());
    }

    #[test]
    fn queued_marks_wait_retry_and_give_up() {
        let s = connected();
        s.queue_tracker_mark(P, "trakt", "tt2", "movie", 20)
            .unwrap();
        s.queue_tracker_mark(P, "trakt", "tt1", "movie", 10)
            .unwrap();
        // The same video again keeps one entry, at its earlier date.
        s.queue_tracker_mark(P, "trakt", "tt2", "movie", 30)
            .unwrap();
        let due = s.due_tracker_marks(P, "trakt", 10).unwrap();
        let ids: Vec<(&str, i64)> = due
            .iter()
            .map(|m| (m.item_id.as_str(), m.watched_at))
            .collect();
        assert_eq!(ids, [("tt1", 10), ("tt2", 20)]);
        assert!(s.due_tracker_marks(P, "simkl", 10).unwrap().is_empty());

        // A failure waits; one that says nothing about the marks costs no try.
        s.tracker_marks_failed(P, "trakt", &["tt1".into()], 3600, true)
            .unwrap();
        s.tracker_marks_failed(P, "trakt", &["tt2".into()], 0, false)
            .unwrap();
        let due = s.due_tracker_marks(P, "trakt", 10).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!((due[0].item_id.as_str(), due[0].tries), ("tt2", 0));

        s.tracker_marks_done(P, "trakt", &["tt2".into()]).unwrap();
        assert_eq!(s.queued_tracker_marks(P, "trakt").unwrap(), 1);
        for _ in 0..MAX_MARK_TRIES {
            s.tracker_marks_failed(P, "trakt", &["tt1".into()], 0, true)
                .unwrap();
        }
        assert_eq!(s.queued_tracker_marks(P, "trakt").unwrap(), 0, "given up");
    }

    #[test]
    fn the_queue_keeps_the_newest_marks() {
        let s = connected();
        for i in 0..MAX_QUEUED_MARKS + 5 {
            s.queue_tracker_mark(P, "trakt", &format!("tt{i}"), "movie", i)
                .unwrap();
        }
        assert_eq!(
            s.queued_tracker_marks(P, "trakt").unwrap(),
            MAX_QUEUED_MARKS
        );
        let oldest = &s.due_tracker_marks(P, "trakt", 1).unwrap()[0];
        assert_eq!(oldest.watched_at, 5);
    }

    /// C-6: history is the union. A mark from the service is added once; one already here
    /// keeps its date and isn't sent to the sync server again.
    #[test]
    fn imported_marks_join_the_history_once() {
        let s = connected();
        assert!(
            s.import_seen_mark(P, &mark("tt1:1:1", 100), true)
                .unwrap()
                .changed()
        );
        assert!(
            !s.import_seen_mark(P, &mark("tt1:1:1", 200), true)
                .unwrap()
                .changed()
        );
        s.mark_seen(P, &mark("tt1:1:2", 500)).unwrap();
        s.conn.execute("UPDATE watched SET dirty = 0", []).unwrap();
        assert!(
            !s.import_seen_mark(P, &mark("tt1:1:2", 900), true)
                .unwrap()
                .changed()
        );
        let (at, dirty): (i64, i64) = s
            .conn
            .query_row(
                "SELECT marked_at, dirty FROM watched WHERE item_id = 'tt1:1:2'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((at, dirty), (500, 0));
        let mut seen = s.seen_marks_for(P, "tt1").unwrap();
        seen.sort();
        assert_eq!(seen, ["tt1:1:1", "tt1:1:2"]);
    }

    /// C-6: unmarking here never deletes there, and the next import doesn't undo it either,
    /// unless the service saw the video again afterwards.
    #[test]
    fn a_mark_removed_here_stays_removed_until_watched_again_there() {
        let s = connected();
        s.mark_seen(P, &mark("tt1", 100)).unwrap();
        s.unmark_seen(P, "tt1").unwrap();
        assert!(
            !s.import_seen_mark(P, &mark("tt1", 100), true)
                .unwrap()
                .changed()
        );
        assert!(s.seen_marks_for(P, "tt1").unwrap().is_empty());
        let later = now() + 3600;
        assert!(
            !s.import_seen_mark(P, &mark("tt1", later), true)
                .unwrap()
                .changed(),
            "a date ahead of this clock counts as now, still not after the unmarking"
        );
        s.conn
            .execute("UPDATE tombstones SET deleted_at = 50", [])
            .unwrap();
        assert!(
            s.import_seen_mark(P, &mark("tt1", 100), true)
                .unwrap()
                .changed()
        );
        assert_eq!(
            s.conn
                .query_row("SELECT COUNT(*) FROM tombstones", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    fn remote(video: &str, at: i64, duration: f64) -> Progress {
        Progress {
            updated_at: at,
            duration_secs: duration,
            ..progress(video, "tt1", 0.0)
        }
    }

    /// C-6: the newest position wins, by the date on each side.
    #[test]
    fn an_imported_position_wins_only_when_newer() {
        let s = connected();
        // Nothing here: the service's runtime gives the position.
        assert!(
            s.import_progress(P, &remote("tt1:1:1", 100, 3000.0), 0.5, true)
                .unwrap()
                .changed()
        );
        let p = s.progress(P, "tt1:1:1").unwrap().unwrap();
        assert_eq!(
            (p.position_secs, p.duration_secs, p.updated_at),
            (1500.0, 3000.0, 100)
        );
        // Older than what is here: ignored.
        assert!(
            !s.import_progress(P, &remote("tt1:1:1", 90, 3000.0), 0.1, true)
                .unwrap()
                .changed()
        );
        // Newer: applied with this side's own length of the video.
        assert!(
            s.import_progress(P, &remote("tt1:1:1", 200, 0.0), 0.25, true)
                .unwrap()
                .changed()
        );
        let p = s.progress(P, "tt1:1:1").unwrap().unwrap();
        assert_eq!((p.position_secs, p.updated_at), (750.0, 200));
        // No length on either side: a percentage alone would resume at the wrong place.
        assert!(
            !s.import_progress(P, &remote("tt1:1:2", 100, 0.0), 0.5, true)
                .unwrap()
                .changed()
        );
        // The end of a video is a seen mark, not a place to resume.
        assert!(
            !s.import_progress(P, &remote("tt1:1:3", 100, 3000.0), 0.95, true)
                .unwrap()
                .changed()
        );
    }

    /// A seen mark or a removal from "Continue watching" made here after the service's pause
    /// is the newer choice.
    #[test]
    fn a_later_choice_here_beats_an_imported_position() {
        let s = connected();
        s.mark_seen(P, &mark("tt1:1:1", 300)).unwrap();
        assert!(
            !s.import_progress(P, &remote("tt1:1:1", 200, 3000.0), 0.5, true)
                .unwrap()
                .changed()
        );
        s.save_progress(P, &progress("tt1:1:2", "tt1", 10.0))
            .unwrap();
        s.remove_from_continue_watching(P, "tt1").unwrap();
        assert!(
            !s.import_progress(P, &remote("tt1:1:2", 200, 3000.0), 0.5, true)
                .unwrap()
                .changed()
        );
        assert!(s.continue_watching(P, 10).unwrap().is_empty());
    }
}
