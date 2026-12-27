//! What comes down: pulled rows applied when they are news (last writer wins, ties follow
//! the server, deletions arrive as rows).

use rusqlite::{OptionalExtension, params};

use super::{
    ACCOUNT_PREFIX, AddonChanges, AddonRow, LibraryRow, ListItemRow, ListRow, ProfileRow,
    ProgressRow, SettingRow, WatchedRow, misspelled_live, normal_spelling, normalised_addons,
};
use crate::addon::STOCK_ADDONS;
use crate::error::Result;
use crate::keys::PROFILE_PREFS_PREFIX;
use crate::store::{CARRIED_OVER, PinTries, Store};

impl Store {
    /// When this device deleted `key`, if it did (a pulled row older than that stays deleted).
    pub(crate) fn stone_at(&self, profile: i64, kind: &str, key: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT deleted_at FROM tombstones
                 WHERE profile_id = ?1 AND kind = ?2 AND item_key = ?3",
            )?
            .query_row(params![profile, kind, key], |r| r.get(0))
            .optional()?)
    }

    /// A deletion pulled from the account is remembered like one made here (the server already
    /// has it, so not dirty). Re-adding the item here is then dated after it: with no marker, a
    /// device whose clock runs behind stamped the re-add before the deletion, and the server
    /// dropped it without a word. Also for items this device never had.
    fn remember_deletion(
        &self,
        pid: i64,
        kind: &str,
        key: &str,
        at: i64,
        stone: Option<i64>,
    ) -> Result<()> {
        if stone.is_some_and(|s| s >= at) {
            return Ok(());
        }
        self.conn
            .prepare_cached(
                "INSERT INTO tombstones (profile_id, kind, item_key, deleted_at, dirty)
                 VALUES (?1, ?2, ?3, ?4, 0)
                 ON CONFLICT DO UPDATE SET deleted_at = excluded.deleted_at, dirty = 0
                 WHERE excluded.deleted_at > tombstones.deleted_at",
            )?
            .execute(params![pid, kind, key, at])?;
        Ok(())
    }

    /// A pulled row is news only if it is newer than what we hold: `local` is our copy's date
    /// and whether it still has a change to send, `stone` when we deleted it. Ties follow the
    /// server (supabase/migrations: deletions win, otherwise the copy the server kept): a tie
    /// with a local change still to send keeps ours, which the server then settles; otherwise
    /// the server's copy is taken. Repeats of our own rows (pulls overlap on purpose) write
    /// nothing: the apply statements only touch rows whose content differs.
    fn is_news(local: Option<(i64, bool)>, stone: Option<i64>, row_at: i64, deleted: bool) -> bool {
        if stone.is_some_and(|at| at > row_at || (at == row_at && !deleted)) {
            return false;
        }
        match local {
            Some((at, dirty)) => at < row_at || (at == row_at && (deleted || !dirty)),
            None => !deleted,
        }
    }

    /// Apply pulled profiles and return how many changed here. Profiles this device doesn't
    /// have are created, even past the cap (see below).
    pub fn apply_profiles(&self, rows: &[ProfileRow]) -> Result<usize> {
        let mut n = 0;
        // New and changed profiles first: a deletion of this device's only profile can then
        // see the profiles that replace it in the same pull.
        let ordered = rows
            .iter()
            .filter(|r| !r.deleted)
            .chain(rows.iter().filter(|r| r.deleted));
        for r in ordered {
            let local: Option<(i64, i64, bool)> = self
                .conn
                .prepare_cached("SELECT id, updated_at, dirty FROM profiles WHERE uid = ?1")?
                .query_row([&r.uid], |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?)))
                .optional()?;
            let stone = self.stone_at(0, "profile", &r.uid)?;
            // The PIN is the account's alone (its web page writes it, devices never send it):
            // whatever the account holds now is taken, even when this device has a newer
            // change of its own to the rest of the row. Not a change of this device's: no
            // new date, nothing to send.
            if !r.deleted
                && let Some((id, ..)) = local
            {
                n += self.adopt_profile_lock(id, r)?;
            }
            let local_at = local.map(|(_, at, dirty)| (at, dirty));
            if !Self::is_news(local_at, stone, r.updated_at, r.deleted) {
                if local.is_some() && r.deleted {
                    // Changed here after the deletion: it goes back to the account.
                    self.send_prefs_again(&r.uid)?;
                }
                continue;
            }
            match (local.map(|(id, ..)| id), r.deleted) {
                (Some(id), true) => {
                    if self.profiles()?.len() <= 1 {
                        // A device can't be left without profiles: this one stays, and goes
                        // back to the account dated after the deletion, so both agree again.
                        self.conn
                            .prepare_cached(
                                "UPDATE profiles SET updated_at = ?2, dirty = 1 WHERE id = ?1",
                            )?
                            .execute(params![id, r.updated_at.saturating_add(1)])?;
                        self.send_prefs_again(&r.uid)?;
                    } else {
                        self.erase_profile(id)?;
                        n += 1;
                    }
                }
                (Some(id), false) => {
                    n += self
                        .conn
                        .prepare_cached(
                            "UPDATE profiles SET name = ?2, color = ?3, avatar = ?4, position = ?5,
                               updated_at = ?6, dirty = 0, in_cloud = 1
                             WHERE id = ?1 AND NOT (name IS ?2 AND color IS ?3 AND avatar IS ?4
                               AND position IS ?5 AND updated_at IS ?6 AND dirty = 0)",
                        )?
                        .execute(params![
                            id,
                            r.name,
                            r.color,
                            r.avatar,
                            r.position,
                            r.updated_at
                        ])?;
                }
                // The account's profiles always arrive, even past the cap on a device that had
                // its own: same-name ones merge right after, the rest wait (see `outbox`).
                (None, false) => {
                    self.conn
                        .prepare_cached(
                            "INSERT INTO profiles (uid, name, color, avatar, position,
                                                   created_at, updated_at, dirty, in_cloud, pin, kids)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, 0, 1, ?7, ?8)",
                        )?
                        .execute(params![
                            r.uid,
                            r.name,
                            r.color,
                            r.avatar,
                            r.position,
                            r.updated_at,
                            Self::readable_pin(r),
                            r.kids
                        ])?;
                    n += 1;
                }
                // Never reached: deleting a profile this device doesn't have is not news.
                (None, true) => {}
            }
        }
        Ok(n)
    }

    /// The account's PIN hash; an empty text is no PIN. Any other text is kept even when this
    /// app can't read it (damaged, a newer format): the profile then stays locked, not open.
    fn readable_pin(r: &ProfileRow) -> Option<&str> {
        r.pin.as_deref().filter(|p| !p.is_empty())
    }

    /// Take the account's PIN and kids mark for local profile `id`. Changes nothing else.
    fn adopt_profile_lock(&self, id: i64, r: &ProfileRow) -> Result<usize> {
        let pin = Self::readable_pin(r);
        if self.profile_pin(id)?.as_deref() != pin {
            // The wrong tries were at the PIN before this one: whoever set another on the
            // account's page, having forgotten it, waits out no pause for it (R-PROF-9).
            self.set_pin_tries(id, &PinTries::default())?;
        }
        Ok(self
            .conn
            .prepare_cached(
                "UPDATE profiles SET pin = ?2, kids = ?3
                 WHERE id = ?1 AND NOT (pin IS ?2 AND kids = ?3)",
            )?
            .execute(params![id, pin, r.kids])?)
    }

    /// Apply pulled library rows and return how many changed here. Rows of a profile this
    /// device doesn't have are skipped.
    pub fn apply_library(&self, rows: &[LibraryRow]) -> Result<usize> {
        if rows.is_empty() {
            return Ok(0);
        }
        // A large import comes back in the next overlapping pull. Read the profile, local
        // row and deletion together. Compare the full payload here so an identical echo
        // needs no upsert. A different server copy at the same time still goes to is_news.
        let mut lookup = self.conn.prepare_cached(
            "SELECT p.id, l.updated_at, l.dirty, t.deleted_at,
                    (l.dirty IS 0 AND l.updated_at IS ?3 AND l.added_at IS ?4
                     AND l.meta_type IS ?5 AND l.name IS ?6 AND l.poster IS ?7)
             FROM profiles p
             LEFT JOIN library l ON l.profile_id = p.id AND l.meta_id = ?2
             LEFT JOIN tombstones t ON t.profile_id = p.id AND t.kind = 'library' AND t.item_key = ?2
             WHERE p.uid = ?1",
        )?;
        let mut n = 0;
        for r in rows {
            let state = lookup
                .query_row(
                    params![
                        r.profile_uid,
                        r.meta_id,
                        r.updated_at,
                        r.added_at,
                        r.meta_type,
                        r.name,
                        r.poster
                    ],
                    |q| {
                        let at: Option<i64> = q.get(1)?;
                        let local = at
                            .map(|at| q.get::<_, bool>(2).map(|dirty| (at, dirty)))
                            .transpose()?;
                        Ok((
                            q.get::<_, i64>(0)?,
                            local,
                            q.get::<_, Option<i64>>(3)?,
                            q.get::<_, bool>(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((pid, local, stone, identical)) = state else {
                continue;
            };
            if identical && !r.deleted {
                continue;
            }
            if r.deleted {
                self.remember_deletion(pid, "library", &r.meta_id, r.updated_at, stone)?;
            }
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached("DELETE FROM library WHERE profile_id = ?1 AND meta_id = ?2")?
                    .execute(params![pid, r.meta_id])?;
            } else {
                n += self
                    .conn
                    .prepare_cached(
                        "INSERT INTO library (profile_id, meta_id, meta_type, name, poster,
                                              added_at, updated_at, dirty)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
                         ON CONFLICT(profile_id, meta_id) DO UPDATE SET
                           meta_type = excluded.meta_type, name = excluded.name,
                           poster = excluded.poster, added_at = excluded.added_at,
                           updated_at = excluded.updated_at, dirty = 0",
                    )?
                    .execute(params![
                        pid,
                        r.meta_id,
                        r.meta_type,
                        r.name,
                        r.poster,
                        r.added_at,
                        r.updated_at
                    ])?;
            }
        }
        Ok(n)
    }

    /// Apply pulled positions, like [`Self::apply_library`]. The source last played here stays.
    pub fn apply_progress(&self, rows: &[ProgressRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached(
                    "SELECT updated_at, dirty FROM progress
                     WHERE profile_id = ?1 AND video_id = ?2",
                )?
                .query_row(params![pid, r.video_id], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(pid, "progress", &r.video_id)?;
            if r.deleted {
                self.remember_deletion(pid, "progress", &r.video_id, r.updated_at, stone)?;
            }
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached("DELETE FROM progress WHERE profile_id = ?1 AND video_id = ?2")?
                    .execute(params![pid, r.video_id])?;
            } else {
                // The local stream link (if any) is kept: it never travels.
                n += self
                    .conn
                    .prepare_cached(
                        "INSERT INTO progress (profile_id, video_id, meta_id, meta_type, name,
                                               poster, background, position_secs, duration_secs,
                                               updated_at, dirty)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)
                         ON CONFLICT(profile_id, video_id) DO UPDATE SET
                           meta_id = excluded.meta_id, meta_type = excluded.meta_type,
                           name = excluded.name, poster = excluded.poster,
                           background = excluded.background,
                           position_secs = excluded.position_secs,
                           duration_secs = excluded.duration_secs,
                           updated_at = excluded.updated_at, dirty = 0
                         WHERE NOT (progress.meta_id IS excluded.meta_id
                           AND progress.meta_type IS excluded.meta_type
                           AND progress.name IS excluded.name
                           AND progress.poster IS excluded.poster
                           AND progress.background IS excluded.background
                           AND progress.position_secs IS excluded.position_secs
                           AND progress.duration_secs IS excluded.duration_secs
                           AND progress.updated_at IS excluded.updated_at AND progress.dirty = 0)",
                    )?
                    .execute(params![
                        pid,
                        r.video_id,
                        r.meta_id,
                        r.meta_type,
                        r.name,
                        r.poster,
                        r.background,
                        r.position_secs,
                        r.duration_secs,
                        r.updated_at
                    ])?;
            }
        }
        Ok(n)
    }

    /// Apply pulled lists, like [`Self::apply_library`]. A list deleted elsewhere takes its
    /// titles here too (the server marks them deleted as well, so they need no marker of
    /// their own). Uids this app couldn't name a list with are skipped.
    pub fn apply_lists(&self, rows: &[ListRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            if !crate::store::is_list_uid(&r.uid) {
                continue;
            }
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached(
                    "SELECT updated_at, dirty FROM lists WHERE profile_id = ?1 AND uid = ?2",
                )?
                .query_row(params![pid, r.uid], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(pid, "list", &r.uid)?;
            if r.deleted {
                self.remember_deletion(pid, "list", &r.uid, r.updated_at, stone)?;
            }
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                self.conn
                    .prepare_cached(
                        "DELETE FROM list_items WHERE profile_id = ?1 AND list_uid = ?2",
                    )?
                    .execute(params![pid, r.uid])?;
                n += self
                    .conn
                    .prepare_cached("DELETE FROM lists WHERE profile_id = ?1 AND uid = ?2")?
                    .execute(params![pid, r.uid])?;
            } else {
                let name = crate::store::list_name(&r.name).unwrap_or_else(|_| "-".into());
                n += self
                    .conn
                    .prepare_cached(
                        "INSERT INTO lists (profile_id, uid, name, position, updated_at, dirty)
                         VALUES (?1, ?2, ?3, ?4, ?5, 0)
                         ON CONFLICT(profile_id, uid) DO UPDATE SET
                           name = excluded.name, position = excluded.position,
                           updated_at = excluded.updated_at, dirty = 0
                         WHERE NOT (lists.name IS excluded.name
                           AND lists.position IS excluded.position
                           AND lists.updated_at IS excluded.updated_at AND lists.dirty = 0)",
                    )?
                    .execute(params![pid, r.uid, name, r.position, r.updated_at])?;
            }
        }
        Ok(n)
    }

    /// Apply pulled list titles, like [`Self::apply_library`]. Titles of a list this device
    /// deleted are not taken back.
    pub fn apply_list_items(&self, rows: &[ListItemRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            if !crate::store::is_list_uid(&r.list_uid) {
                continue;
            }
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let key = crate::store::item_key(&r.list_uid, &r.meta_id);
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached(
                    "SELECT updated_at, dirty FROM list_items
                     WHERE profile_id = ?1 AND list_uid = ?2 AND meta_id = ?3",
                )?
                .query_row(params![pid, r.list_uid, r.meta_id], |q| {
                    Ok((q.get(0)?, q.get(1)?))
                })
                .optional()?;
            let stone = self.stone_at(pid, "list_item", &key)?;
            if r.deleted {
                self.remember_deletion(pid, "list_item", &key, r.updated_at, stone)?;
            }
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached(
                        "DELETE FROM list_items WHERE profile_id = ?1 AND list_uid = ?2 AND meta_id = ?3",
                    )?
                    .execute(params![pid, r.list_uid, r.meta_id])?;
            } else {
                if self.stone_at(pid, "list", &r.list_uid)?.is_some() {
                    continue;
                }
                n += self
                    .conn
                    .prepare_cached(
                        "INSERT INTO list_items (profile_id, list_uid, meta_id, meta_type, name,
                                                 poster, added_at, updated_at, dirty)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)
                         ON CONFLICT(profile_id, list_uid, meta_id) DO UPDATE SET
                           meta_type = excluded.meta_type, name = excluded.name,
                           poster = excluded.poster, added_at = excluded.added_at,
                           updated_at = excluded.updated_at, dirty = 0
                         WHERE NOT (list_items.meta_type IS excluded.meta_type
                           AND list_items.name IS excluded.name
                           AND list_items.poster IS excluded.poster
                           AND list_items.added_at IS excluded.added_at
                           AND list_items.updated_at IS excluded.updated_at
                           AND list_items.dirty = 0)",
                    )?
                    .execute(params![
                        pid,
                        r.list_uid,
                        r.meta_id,
                        r.meta_type,
                        r.name,
                        r.poster,
                        r.added_at,
                        r.updated_at
                    ])?;
            }
        }
        Ok(n)
    }

    /// Apply pulled seen marks, like [`Self::apply_library`].
    pub fn apply_watched(&self, rows: &[WatchedRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows {
            let Some(pid) = self.id_of(&r.profile_uid)? else {
                continue;
            };
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached(
                    "SELECT marked_at, dirty FROM watched WHERE profile_id = ?1 AND item_id = ?2",
                )?
                .query_row(params![pid, r.item_id], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(pid, "watched", &r.item_id)?;
            if r.deleted {
                self.remember_deletion(pid, "watched", &r.item_id, r.updated_at, stone)?;
            }
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            if r.deleted {
                n += self
                    .conn
                    .prepare_cached("DELETE FROM watched WHERE profile_id = ?1 AND item_id = ?2")?
                    .execute(params![pid, r.item_id])?;
            } else {
                n += self
                    .conn
                    .prepare_cached(
                        "INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name,
                                              marked_at, dirty)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
                         ON CONFLICT(profile_id, item_id) DO UPDATE SET
                           marked_at = excluded.marked_at, dirty = 0
                         WHERE NOT (watched.marked_at IS excluded.marked_at AND watched.dirty = 0)",
                    )?
                    .execute(params![
                        pid,
                        r.item_id,
                        r.meta_id,
                        r.meta_type,
                        r.name,
                        r.marked_at
                    ])?;
            }
        }
        Ok(n)
    }

    /// Apply add-on order/toggles and removals; returns URLs that must be installed.
    pub fn apply_addons(&self, rows: &[AddonRow]) -> Result<AddonChanges> {
        let mut changes = AddonChanges::default();
        for r in &normalised_addons(rows) {
            let local: Option<(i64, bool)> = self
                .conn
                .prepare_cached("SELECT updated_at, dirty FROM addons WHERE transport_url = ?1")?
                .query_row([&r.transport_url], |q| Ok((q.get(0)?, q.get(1)?)))
                .optional()?;
            let stone = self.stone_at(0, "addon", &r.transport_url)?;
            if r.deleted && local.is_none() {
                self.remember_deletion(0, "addon", &r.transport_url, r.updated_at, stone)?;
            }
            // A new device's own stock add-on (dated 0: nobody chose it), removed here so long
            // ago that the account forgot: it is told again.
            if stone.is_some()
                && !r.deleted
                && r.updated_at == 0
                && STOCK_ADDONS.contains(&r.transport_url.as_str())
            {
                self.conn.execute(
                    "UPDATE tombstones SET dirty = 1
                     WHERE profile_id = 0 AND kind = 'addon' AND item_key = ?1",
                    [&r.transport_url],
                )?;
            }
            if !Self::is_news(local, stone, r.updated_at, r.deleted) {
                continue;
            }
            match local {
                Some(_) if r.deleted => {
                    // Remembered like a removal made here (already sent: the account has it),
                    // so the stock add-on check at launch doesn't install it again.
                    self.conn
                        .prepare_cached(
                            "INSERT INTO tombstones (profile_id, kind, item_key, deleted_at, dirty)
                             VALUES (0, 'addon', ?1, ?2, 0)
                             ON CONFLICT DO UPDATE SET deleted_at = excluded.deleted_at, dirty = 0",
                        )?
                        .execute(params![r.transport_url, r.updated_at])?;
                    changes.changed += self
                        .conn
                        .prepare_cached("DELETE FROM addons WHERE transport_url = ?1")?
                        .execute([&r.transport_url])?;
                }
                Some(_) => {
                    changes.changed += self
                        .conn
                        .prepare_cached(
                            "UPDATE addons
                             SET position = ?2, enabled = ?3, updated_at = ?4, dirty = 0
                             WHERE transport_url = ?1 AND NOT (position IS ?2 AND enabled IS ?3
                               AND updated_at IS ?4 AND dirty = 0)",
                        )?
                        .execute(params![
                            r.transport_url,
                            r.position,
                            r.enabled,
                            r.updated_at
                        ])?;
                }
                None => changes.install.push(r.transport_url.clone()),
            }
        }
        for spelt in misspelled_live(rows) {
            self.retire_spelling(spelt, &normal_spelling(spelt))?;
        }
        Ok(changes)
    }

    /// Retire the row the account holds for an add-on under another spelling (`spelt`), if
    /// the add-on is installed here under this app's (`url`). Not before: the deletion would
    /// reach the other devices with nothing to take its place (the add-on's server may be
    /// down for days), and they would drop the add-on. The add-on itself is sent again, dated
    /// after the retirement: both spellings are one address once normalised, so read back
    /// (pulls overlap) the retired row would otherwise remove it, here and everywhere.
    fn retire_spelling(&self, spelt: &str, url: &str) -> Result<()> {
        let installed: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM addons WHERE transport_url = ?1)",
            [url],
            |r| r.get(0),
        )?;
        if !installed {
            return Ok(());
        }
        if self.stone_at(0, "addon", spelt)?.is_none() {
            self.tombstone(0, "addon", spelt)?;
        }
        if let Some(retired_at) = self.stone_at(0, "addon", spelt)? {
            self.conn.execute(
                "UPDATE addons SET updated_at = ?2 + 1, dirty = 1
                 WHERE transport_url = ?1 AND updated_at <= ?2",
                params![url, retired_at],
            )?;
        }
        Ok(())
    }

    /// Apply account settings from the cloud (newest wins). Ties follow the server, as for
    /// the other tables (see `is_news`): two devices setting the main profile in the same
    /// second end up with the value the server kept, unless ours is still to be sent; and that
    /// one gives way too when nobody chose it (`CARRIED_OVER`), or the second device to update
    /// would replace what the first one brought.
    ///
    /// What only the account's page sets (the family lock) is taken as the account holds it,
    /// whatever its date, as a profile's PIN is (`adopt_profile_lock`): this device never sends
    /// it, so a copy of its own (an older version's switch, dated later than the page's last
    /// change) would otherwise stay here for good, enforcing what the page says is off.
    pub fn apply_settings(&self, rows: &[SettingRow]) -> Result<usize> {
        let mut n = 0;
        for r in rows.iter().filter(|r| r.key.starts_with(ACCOUNT_PREFIX)) {
            if crate::keys::set_on_account_page(&r.key) {
                n += self
                    .conn
                    .prepare_cached(
                        "INSERT INTO settings (key, value, updated_at, dirty) VALUES (?1, ?2, ?3, 0)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value,
                           updated_at = excluded.updated_at, dirty = 0
                         WHERE NOT (settings.value IS excluded.value
                           AND settings.updated_at IS excluded.updated_at AND settings.dirty = 0)",
                    )?
                    .execute(params![r.key, r.value, r.updated_at])?;
                continue;
            }
            // A kids profile's language is the account page's (R-PROF-10): a newer change of
            // ours, still to be sent, takes it along (or its absence) instead of replacing it.
            if let Some(uid) = r.key.strip_prefix(PROFILE_PREFS_PREFIX) {
                self.conn
                    .prepare_cached(
                        "UPDATE settings
                         SET value = CASE WHEN json_extract(?2, '$.lang') IS NULL
                           THEN json_remove(value, '$.lang')
                           ELSE json_set(value, '$.lang', json_extract(?2, '$.lang')) END
                         WHERE key = ?1 AND dirty = 1 AND json_valid(value) AND json_valid(?2)
                           AND EXISTS (SELECT 1 FROM profiles WHERE uid = ?3 AND kids = 1)",
                    )?
                    .execute(params![r.key, r.value, uid])?;
            }
            let changed = self
                .conn
                .prepare_cached(
                    "INSERT INTO settings (key, value, updated_at, dirty) VALUES (?1, ?2, ?3, 0)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value,
                       updated_at = excluded.updated_at, dirty = 0
                     WHERE excluded.updated_at > settings.updated_at
                        OR (excluded.updated_at = settings.updated_at
                            AND (settings.dirty = 0 OR settings.updated_at = ?4)
                            AND settings.value IS NOT excluded.value)",
                )?
                .execute(params![r.key, r.value, r.updated_at, CARRIED_OVER])?;
            // No screen shows the viewing log: nothing to draw again for it.
            if !crate::keys::is_viewing(&r.key) {
                n += changed;
            }
        }
        Ok(n)
    }

    /// After installing an add-on that came from the cloud, adopt its synced flags. A row
    /// that came under another spelling is retired now that the add-on is here to take its
    /// place (see `retire_spelling`).
    pub fn adopt_synced_addon(&self, row: &AddonRow) -> Result<()> {
        let url = normal_spelling(&row.transport_url);
        self.conn.execute(
            "UPDATE addons SET position = ?2, enabled = ?3, updated_at = ?4, dirty = 0
             WHERE transport_url = ?1",
            params![url, row.position, row.enabled, row.updated_at],
        )?;
        if url != row.transport_url {
            self.retire_spelling(&row.transport_url, &url)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{SEEDED_PROFILE, SeenMark};
    use crate::sync::now;
    use crate::sync::tests::progress;

    /// Other apps write the same add-on as `…/manifest.json/` or without the manifest name:
    /// one add-on, stored under the address the app itself uses.
    #[test]
    fn synced_addon_urls_are_normalised() {
        let s = Store::open_in_memory().unwrap();
        let row = |url: &str| AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: 5,
            deleted: false,
        };
        let changes = s
            .apply_addons(&[
                row("https://x.example/manifest.json/"),
                row("https://x.example"),
            ])
            .unwrap();
        assert_eq!(
            changes.install,
            vec!["https://x.example/manifest.json".to_string()]
        );
    }

    /// Two rows for one add-on under different spellings: the newest decides, so a removal
    /// written after the install wins whatever order the rows arrive in.
    #[test]
    fn the_newest_row_of_an_addon_decides_across_spellings() {
        let s = Store::open_in_memory().unwrap();
        let row = |url: &str, at: i64, deleted: bool| AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: at,
            deleted,
        };
        let changes = s
            .apply_addons(&[
                row("https://x.example/manifest.json/", 5, false),
                row("https://x.example/manifest.json", 6, true),
            ])
            .unwrap();
        assert!(changes.install.is_empty());
    }

    /// A device that was offline moves one add-on. What another device did before that to the
    /// ones it didn't touch still wins: a removal, a switch (R-SYNC-3).
    #[test]
    fn moving_an_addon_undoes_nothing_done_elsewhere() {
        let mut phone = Store::open_in_memory().unwrap();
        let url = |id: &str| format!("https://{id}.example/manifest.json");
        for id in ["x", "y", "w", "z"] {
            phone
                .upsert_addon(&crate::Addon {
                    transport_url: url(id),
                    manifest: serde_json::from_value(serde_json::json!({"id": id, "name": id}))
                        .unwrap(),
                    enabled: true,
                })
                .unwrap();
        }
        phone
            .conn
            .execute("UPDATE addons SET dirty = 0, updated_at = 100", [])
            .unwrap();
        phone
            .reorder_addons(&["x", "y", "z", "w"].map(url))
            .unwrap();
        let row = |id: &str, position, enabled, deleted| AddonRow {
            transport_url: url(id),
            position,
            enabled,
            updated_at: 200,
            deleted,
        };
        phone
            .apply_addons(&[row("x", 0, true, true), row("y", 1, false, false)])
            .unwrap();
        let here: Vec<(String, bool)> = phone
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| (a.manifest.id, a.enabled))
            .collect();
        assert_eq!(
            here,
            [("y".into(), false), ("z".into(), true), ("w".into(), true)]
        );
        let out = phone.outbox().unwrap().addons;
        let mut sent: Vec<&str> = out.iter().map(|r| r.transport_url.as_str()).collect();
        sent.sort_unstable();
        assert_eq!(sent, [url("w"), url("z")]);
    }

    #[test]
    fn two_devices_converge_with_last_writer_wins() {
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        // Device A owns the profile; B learns it from the cloud.
        let out = a.outbox().unwrap();
        b.apply_profiles(&out.profiles).unwrap();
        let uid = a.uid_for_test(SEEDED_PROFILE);
        let b_pid = b.id_of(&uid).unwrap().unwrap();

        a.save_progress(SEEDED_PROFILE, &progress("tt1:1:1", 30.0, 100))
            .unwrap();
        b.apply_progress(&a.outbox().unwrap().progress).unwrap();
        assert_eq!(
            b.progress(b_pid, "tt1:1:1").unwrap().unwrap().position_secs,
            30.0
        );
        assert!(
            b.progress(b_pid, "tt1:1:1")
                .unwrap()
                .unwrap()
                .stream
                .is_none()
        );

        // An older write from A (offline device) does not overwrite B's newer position.
        b.save_progress(b_pid, &progress("tt1:1:1", 80.0, 300))
            .unwrap();
        a.save_progress(SEEDED_PROFILE, &progress("tt1:1:1", 50.0, 200))
            .unwrap();
        b.apply_progress(&a.outbox().unwrap().progress).unwrap();
        assert_eq!(
            b.progress(b_pid, "tt1:1:1").unwrap().unwrap().position_secs,
            80.0
        );

        // Seen marks and their removal travel too.
        a.mark_seen(
            SEEDED_PROFILE,
            &SeenMark {
                item_id: "tt9".into(),
                meta_id: "tt9".into(),
                meta_type: "movie".into(),
                name: "Nine".into(),
                marked_at: 400,
            },
        )
        .unwrap();
        b.apply_watched(&a.outbox().unwrap().watched).unwrap();
        assert_eq!(b.seen_marks_for(b_pid, "tt9").unwrap(), ["tt9"]);
        a.unmark_seen(SEEDED_PROFILE, "tt9").unwrap();
        let stones = a.outbox().unwrap().watched;
        assert!(stones.iter().any(|w| w.deleted));
        b.apply_watched(&stones).unwrap();
        assert!(b.seen_marks_for(b_pid, "tt9").unwrap().is_empty());
    }

    /// Device A's clock runs ten minutes ahead. B marks the episode A left halfway as seen:
    /// it leaves "continue watching" on both. B then watches it again: back on both.
    #[test]
    fn seen_marks_and_rewatches_travel_across_clocks_that_disagree() {
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        b.apply_profiles(&a.outbox().unwrap().profiles).unwrap();
        let b_pid = b.id_of(&a.uid_for_test(SEEDED_PROFILE)).unwrap().unwrap();
        let ahead = now() + 600;
        a.save_progress(SEEDED_PROFILE, &progress("tt1:1:2", 40.0, ahead))
            .unwrap();
        b.apply_progress(&a.outbox().unwrap().progress).unwrap();
        assert_eq!(b.continue_watching(b_pid, 10).unwrap().len(), 1);

        let mark = SeenMark {
            item_id: "tt1:1:2".into(),
            meta_id: "tt1".into(),
            meta_type: "series".into(),
            name: "One".into(),
            marked_at: 0,
        };
        b.mark_seen(b_pid, &mark).unwrap();
        a.apply_watched(&b.outbox().unwrap().watched).unwrap();
        assert!(b.continue_watching(b_pid, 10).unwrap().is_empty());
        assert!(a.continue_watching(SEEDED_PROFILE, 10).unwrap().is_empty());

        let mut again = progress("tt1:1:2", 50.0, 0);
        again.stream = None;
        b.save_progress(b_pid, &again).unwrap();
        a.apply_progress(&b.outbox().unwrap().progress).unwrap();
        assert_eq!(b.continue_watching(b_pid, 10).unwrap().len(), 1);
        let on_a = a.continue_watching(SEEDED_PROFILE, 10).unwrap();
        assert_eq!(on_a.len(), 1);
        assert_eq!(on_a[0].position_secs, 50.0);
    }

    #[test]
    fn deleted_profiles_and_addons_propagate() {
        let a = Store::open_in_memory().unwrap();
        let b = Store::open_in_memory().unwrap();
        let kid = a.create_profile("Kid", "#fff", None).unwrap();
        // B is a fresh install: it adopts A's profiles and drops its own empty default.
        assert!(b.is_pristine().unwrap());
        let b_default = b.uid_for_test(SEEDED_PROFILE);
        b.apply_profiles(&a.outbox().unwrap().profiles).unwrap();
        b.drop_pristine_default(&b_default).unwrap();
        assert_eq!(b.profiles().unwrap().len(), 2);
        a.mark_pushed(&a.outbox().unwrap()).unwrap();
        a.delete_profile(kid.id).unwrap();
        b.apply_profiles(&a.outbox().unwrap().profiles).unwrap();
        assert_eq!(b.profiles().unwrap().len(), 1);

        let changes = b
            .apply_addons(&[AddonRow {
                transport_url: "https://x/manifest.json".into(),
                position: 0,
                enabled: true,
                updated_at: 1,
                deleted: false,
            }])
            .unwrap();
        assert_eq!(changes.install, ["https://x/manifest.json"]);
    }

    /// The account's page chooses a kids profile's language (R-PROF-10): another preference
    /// changed here meanwhile doesn't send the old one back over it.
    #[test]
    fn a_kids_profiles_language_outlives_a_newer_change_of_something_else() {
        let s = Store::open_in_memory().unwrap();
        let kid = s
            .create_profile("Kid", crate::store::PROFILE_COLOR, None)
            .unwrap();
        s.set_account_kids(kid.id, true).unwrap();
        let key = crate::keys::profile_prefs(&kid.uid);
        s.set_setting(&key, r#"{"subSize":120}"#).unwrap();
        let row = SettingRow {
            key: key.clone(),
            value: r#"{"lang":"pt-BR"}"#.into(),
            updated_at: 100,
        };
        s.apply_settings(std::slice::from_ref(&row)).unwrap();
        let prefs = s.profile_prefs(kid.id).unwrap();
        assert_eq!(
            (&prefs["lang"], &prefs["subSize"]),
            (&"pt-BR".into(), &120.into())
        );
        let sent = s.outbox().unwrap().settings;
        assert!(
            sent.iter()
                .any(|r| r.key == key && r.value.contains("pt-BR"))
        );
        // The page taking the language away holds too.
        let none = SettingRow {
            value: r#"{}"#.into(),
            ..row
        };
        s.apply_settings(&[none]).unwrap();
        let prefs = s.profile_prefs(kid.id).unwrap();
        assert!(!prefs.contains_key("lang"));
        assert_eq!(prefs["subSize"], 120);
    }

    #[test]
    fn account_settings_sync_but_device_settings_stay() {
        let a = Store::open_in_memory().unwrap();
        a.set_setting("language", "pt-BR").unwrap();
        a.set_setting("account.owner", "uid-1").unwrap();
        let out = a.outbox().unwrap();
        assert_eq!(out.settings.len(), 1);
        assert_eq!(out.settings[0].key, "account.owner");
        a.mark_pushed(&out).unwrap();
        assert!(a.outbox().unwrap().settings.is_empty());

        let b = Store::open_in_memory().unwrap();
        assert_eq!(b.apply_settings(&out.settings).unwrap(), 1);
        assert_eq!(
            b.setting("account.owner").unwrap().as_deref(),
            Some("uid-1")
        );
        let stale = SettingRow {
            key: "account.owner".into(),
            value: "uid-0".into(),
            updated_at: 1,
        };
        assert_eq!(b.apply_settings(&[stale]).unwrap(), 0);
        assert!(
            b.outbox().unwrap().settings.is_empty(),
            "applied rows are clean"
        );
    }

    /// The family lock is set on the account's web page: pulled like any account setting, never
    /// sent, even when this device holds a copy marked changed (an older version's switch, or
    /// every account setting marked for a first upload).
    #[test]
    fn the_family_lock_comes_from_the_account_and_never_goes_back() {
        let s = Store::open_in_memory().unwrap();
        let row = |value: &str, at: i64| SettingRow {
            key: "account.addons_locked".into(),
            value: value.into(),
            updated_at: at,
        };
        assert_eq!(s.apply_settings(&[row("1", 100)]).unwrap(), 1);
        assert_eq!(
            s.setting("account.addons_locked").unwrap().as_deref(),
            Some("1")
        );
        s.set_setting("account.addons_locked", "0").unwrap();
        s.mark_all_dirty().unwrap();
        assert!(s.outbox().unwrap().settings.is_empty());
        // A copy of this device's own, dated after the account's: the account's still wins.
        s.set_setting("account.addons_locked", "1").unwrap();
        assert_eq!(s.apply_settings(&[row("0", 100)]).unwrap(), 1);
        assert_eq!(
            s.setting("account.addons_locked").unwrap().as_deref(),
            Some("0")
        );
        assert_eq!(s.apply_settings(&[row("0", 100)]).unwrap(), 0, "a repeat");
        // The page's next change arrives as before.
        let later = crate::clock::now() + 10;
        assert_eq!(s.apply_settings(&[row("1", later)]).unwrap(), 1);
        assert_eq!(
            s.setting("account.addons_locked").unwrap().as_deref(),
            Some("1")
        );
    }

    #[test]
    fn a_settings_tie_follows_the_server() {
        let s = Store::open_in_memory().unwrap();
        let row = |value: &str| SettingRow {
            key: "account.owner".into(),
            value: value.into(),
            updated_at: 100,
        };
        assert_eq!(s.apply_settings(&[row("1")]).unwrap(), 1);
        // Another device wrote "0" in the same second and the server kept it.
        assert_eq!(s.apply_settings(&[row("0")]).unwrap(), 1);
        assert_eq!(s.setting("account.owner").unwrap().as_deref(), Some("0"));
        // A repeat changes nothing.
        assert_eq!(s.apply_settings(&[row("0")]).unwrap(), 0);
    }

    #[test]
    fn ties_follow_the_server_and_repeats_change_nothing() {
        let st = Store::open_in_memory().unwrap();
        let uid = st.uid_for_test(SEEDED_PROFILE);
        let row = |name: &str| LibraryRow {
            profile_uid: uid.clone(),
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: name.into(),
            poster: None,
            added_at: 100,
            updated_at: 100,
            deleted: false,
        };
        assert_eq!(st.apply_library(&[row("Ours")]).unwrap(), 1);
        // Our own row coming back in the overlap: nothing to do, nothing to announce.
        assert_eq!(st.apply_library(&[row("Ours")]).unwrap(), 0);
        // Another device wrote the same instant and the server kept its copy: take it.
        assert_eq!(st.apply_library(&[row("Theirs")]).unwrap(), 1);
        assert_eq!(st.library(SEEDED_PROFILE).unwrap()[0].name, "Theirs");
        // A local change still to send keeps ours until the server settles it.
        st.conn
            .execute("UPDATE library SET name = 'Mine', dirty = 1", [])
            .unwrap();
        assert_eq!(st.apply_library(&[row("Theirs")]).unwrap(), 0);
        assert_eq!(st.library(SEEDED_PROFILE).unwrap()[0].name, "Mine");
    }

    #[test]
    fn the_account_deleting_this_devices_only_profile_keeps_it_in_step() {
        let st = Store::open_in_memory().unwrap();
        let uid = st.uid_for_test(SEEDED_PROFILE);
        let t = now() + 100;
        let gone = ProfileRow {
            uid: uid.clone(),
            name: "-".into(),
            color: "#000000".into(),
            avatar: None,
            position: 0,
            updated_at: t,
            deleted: true,
            pin: None,
            kids: false,
        };
        // Deleted, with nothing to replace it: it stays and goes back newer than the deletion.
        st.apply_profiles(std::slice::from_ref(&gone)).unwrap();
        let out = st.outbox().unwrap();
        assert_eq!(out.profiles.len(), 1);
        assert!(out.profiles[0].updated_at > t && !out.profiles[0].deleted);
        // Deleted while the account added another one in the same pull (listed after the
        // deletion): the new one arrives first, then the old one goes.
        let other = ProfileRow {
            uid: "other".into(),
            name: "Ana".into(),
            color: "#8CA0C8".into(),
            avatar: None,
            position: 1,
            updated_at: t + 1,
            deleted: false,
            pin: None,
            kids: false,
        };
        let gone = ProfileRow {
            updated_at: t + 2,
            ..gone
        };
        st.apply_profiles(&[gone, other]).unwrap();
        let names: Vec<String> = st.profiles().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, vec!["Ana".to_string()]);
    }

    /// A profile deleted on another device goes with everything it held here, deletion markers
    /// included, and nothing is left to send back: the account already has the deletion.
    #[test]
    fn a_pulled_profile_deletion_takes_the_profiles_data_and_sends_nothing_back() {
        let st = Store::open_in_memory().unwrap();
        let kid = st.create_profile("Kid", "#fff", None).unwrap();
        st.add_to_library(kid.id, "tt1", "movie", "One", None)
            .unwrap();
        st.add_to_library(kid.id, "tt2", "movie", "Two", None)
            .unwrap();
        st.remove_from_library(kid.id, "tt2").unwrap();
        // Finished: it gets a seen mark too.
        st.save_progress(kid.id, &progress("tt1:1:1", 95.0, 0))
            .unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        let gone = ProfileRow {
            uid: kid.uid.clone(),
            name: "-".into(),
            color: "#000000".into(),
            avatar: None,
            position: 0,
            updated_at: now() + 100,
            deleted: true,
            pin: None,
            kids: false,
        };
        assert_eq!(st.apply_profiles(&[gone]).unwrap(), 1);
        assert_eq!(st.profiles().unwrap().len(), 1);
        for table in ["library", "progress", "watched", "tombstones"] {
            let left: i64 = st
                .conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE profile_id = ?1"),
                    [kid.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(left, 0, "{table}");
        }
        assert!(st.outbox().unwrap().is_empty());
    }

    #[test]
    fn deleted_here_stays_deleted_when_an_older_copy_arrives() {
        let s = Store::open_in_memory().unwrap();
        let uid = s.uid_for_test(SEEDED_PROFILE);
        s.add_to_library(SEEDED_PROFILE, "tt9", "movie", "Nine", None)
            .unwrap();
        s.remove_from_library(SEEDED_PROFILE, "tt9").unwrap();
        let old = LibraryRow {
            profile_uid: uid,
            meta_id: "tt9".into(),
            meta_type: "movie".into(),
            name: "Nine".into(),
            poster: None,
            added_at: 1,
            updated_at: 1,
            deleted: false,
        };
        assert_eq!(s.apply_library(std::slice::from_ref(&old)).unwrap(), 0);
        assert!(s.library(SEEDED_PROFILE).unwrap().is_empty());
        // An identical repeat (pulls overlap) is not news either.
        let s2 = Store::open_in_memory().unwrap();
        let mut row = old.clone();
        row.profile_uid = s2.uid_for_test(SEEDED_PROFILE);
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 1);
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 0);
        // Same date, different payload: take the server copy, including changes to NULL.
        row.poster = Some("cover".into());
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 1);
        row.poster = None;
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 1);
        // A tombstone wins the tie even if every other field matches.
        row.deleted = true;
        assert_eq!(s2.apply_library(std::slice::from_ref(&row)).unwrap(), 1);
        row.deleted = false;
        assert_eq!(s2.apply_library(&[row]).unwrap(), 0);
        assert!(s2.library(SEEDED_PROFILE).unwrap().is_empty());
    }

    #[test]
    fn an_addon_removed_on_another_device_is_remembered_as_removed() {
        let s = Store::open_in_memory().unwrap();
        let url = crate::CINEMETA_URL;
        s.upsert_addon(&crate::Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": "c", "name": "c"})).unwrap(),
            enabled: true,
        })
        .unwrap();
        s.mark_default_addon(url).unwrap();
        let removed = AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: 50,
            deleted: true,
        };
        s.apply_addons(std::slice::from_ref(&removed)).unwrap();
        assert!(s.addons().unwrap().is_empty());
        assert!(
            s.addon_was_removed(url).unwrap(),
            "the stock add-on check must not install it again"
        );
        assert!(
            s.outbox().unwrap().addons.is_empty(),
            "the account already has the removal"
        );
        // Installed again later, here or on another device: it comes back.
        let back = AddonRow {
            updated_at: 60,
            deleted: false,
            ..removed
        };
        assert_eq!(
            s.apply_addons(&[back]).unwrap().install,
            vec![url.to_string()]
        );
    }

    /// A deletion pulled from another device whose clock runs ahead: adding the title again
    /// here is dated after it, so the server keeps the re-add instead of dropping it.
    #[test]
    fn re_adding_after_a_pulled_deletion_is_dated_after_it() {
        let st = Store::open_in_memory().unwrap();
        let uid = st.uid_for_test(SEEDED_PROFILE);
        let ahead = now() + 3600;
        st.apply_library(&[LibraryRow {
            profile_uid: uid,
            meta_id: "tt9".into(),
            meta_type: "movie".into(),
            name: "Gone".into(),
            poster: None,
            added_at: 1,
            updated_at: ahead,
            deleted: true,
        }])
        .unwrap();
        st.add_to_library(SEEDED_PROFILE, "tt9", "movie", "Back", None)
            .unwrap();
        let out = st.outbox().unwrap();
        let row = out.library.iter().find(|r| r.meta_id == "tt9").unwrap();
        assert!(!row.deleted && row.updated_at > ahead);
        // The pulled deletion itself is not sent back.
        assert!(!out.library.iter().any(|r| r.meta_id == "tt9" && r.deleted));
    }

    /// The same for an add-on this device never had: installing it is dated after the removal.
    #[test]
    fn installing_after_a_pulled_removal_is_dated_after_it() {
        let st = Store::open_in_memory().unwrap();
        let url = "https://a/manifest.json";
        let ahead = now() + 3600;
        let removed = AddonRow {
            transport_url: url.into(),
            position: 0,
            enabled: true,
            updated_at: ahead,
            deleted: true,
        };
        let changes = st.apply_addons(std::slice::from_ref(&removed)).unwrap();
        assert!(changes.install.is_empty());
        assert!(st.outbox().unwrap().addons.is_empty(), "nothing to send");
        st.upsert_addon(&crate::Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": "a", "name": "A"})).unwrap(),
            enabled: true,
        })
        .unwrap();
        let out = st.outbox().unwrap();
        assert_eq!(out.addons.len(), 1);
        assert!(!out.addons[0].deleted && out.addons[0].updated_at > ahead);
        // Pulls overlap: the same removal again takes nothing away.
        st.apply_addons(&[removed]).unwrap();
        assert_eq!(st.addons().unwrap().len(), 1);
    }

    /// Dates and places as an older version (or another client) may have left them in the
    /// account: everything on this device goes on working, and what is made next still fits.
    #[test]
    fn rows_out_of_range_do_not_break_the_device() {
        let st = Store::open_in_memory().unwrap();
        let uid = st.uid_for_test(SEEDED_PROFILE);
        let progress: ProgressRow = serde_json::from_value(serde_json::json!({
            "profile_uid": uid, "video_id": "tt1", "meta_id": "tt1", "meta_type": "movie",
            "name": "One", "poster": null, "background": null, "position_secs": 60.0,
            "duration_secs": 6000.0, "updated_at": i64::MAX, "deleted": false
        }))
        .unwrap();
        st.apply_progress(&[progress]).unwrap();
        let list: ListRow = serde_json::from_value(serde_json::json!({
            "profile_uid": uid, "uid": "0123456789abcdef0123456789abcdef", "name": "Far",
            "position": i32::MAX, "updated_at": -5, "deleted": false
        }))
        .unwrap();
        assert_eq!((list.position, list.updated_at), (1_000_000, 0));
        let mut again = st.continue_watching(SEEDED_PROFILE, 5).unwrap().remove(0);
        again.position_secs = 120.0;
        st.save_progress(SEEDED_PROFILE, &again).unwrap();
        assert!(st.export().is_ok());
        assert_eq!(st.continue_watching(SEEDED_PROFILE, 5).unwrap().len(), 1);
        assert_eq!(st.outbox().unwrap().progress.len(), 1);
    }

    /// The server takes only what is newer than the row it holds, so a date far in the future
    /// (milliseconds sent as seconds) is kept as it is: a change made here goes after it.
    #[test]
    fn a_change_after_a_far_date_is_still_newer_on_the_server() {
        let st = Store::open_in_memory().unwrap();
        let far = 1_766_000_000_000;
        let row: LibraryRow = serde_json::from_value(serde_json::json!({
            "profile_uid": st.uid_for_test(SEEDED_PROFILE), "meta_id": "tt1",
            "meta_type": "movie", "name": "One", "poster": null, "added_at": far,
            "updated_at": far, "deleted": false
        }))
        .unwrap();
        st.apply_library(&[row]).unwrap();
        st.remove_from_library(SEEDED_PROFILE, "tt1").unwrap();
        let out = st.outbox().unwrap().library;
        assert!(out[0].deleted && out[0].updated_at > far);
    }

    /// Forgotten, and another set on the account's page: the pause the old one's wrong tries
    /// started doesn't refuse the new one (R-PROF-9). Nothing else from the account ends a pause.
    #[test]
    fn a_new_pin_starts_with_no_wrong_tries() {
        let st = Store::open_in_memory().unwrap();
        let row = |pin: &str, kids: bool| ProfileRow {
            pin: Some(crate::store::hash_pin(pin, &[1; 16], 1_000)),
            kids,
            ..st.outbox().unwrap().profiles[0].clone()
        };
        let tries = || st.pin_tries(SEEDED_PROFILE).unwrap();
        let (old, new) = (row("1234", false), row("5678", false));
        st.apply_profiles(std::slice::from_ref(&old)).unwrap();
        let mut paused = tries();
        while paused.wrong(crate::clock::now()).is_none() {}
        st.set_pin_tries(SEEDED_PROFILE, &paused).unwrap();
        st.apply_profiles(&[old, row("1234", true)]).unwrap();
        assert_eq!(tries(), paused, "the same PIN pulled again, or only marked");
        st.apply_profiles(&[new]).unwrap();
        assert_eq!(tries(), PinTries::default());
    }

    /// The PIN comes from the account even while this device has a newer change of its own
    /// to that profile, and taking it is no change of this device's (nothing to send).
    #[test]
    fn the_accounts_pin_lands_even_over_a_newer_local_change() {
        let st = Store::open_in_memory().unwrap();
        st.mark_pushed(&st.outbox().unwrap()).unwrap();
        st.update_profile(SEEDED_PROFILE, "Renamed", "#8CA0C8", None)
            .unwrap();
        let mine = st.outbox().unwrap().profiles[0].clone();
        let hash = crate::store::hash_pin("1234", &[1; 16], 1_000);
        let from_account = ProfileRow {
            name: "Old name".into(),
            updated_at: mine.updated_at - 5,
            pin: Some(hash.clone()),
            kids: true,
            ..mine.clone()
        };
        st.apply_profiles(std::slice::from_ref(&from_account))
            .unwrap();
        let p = &st.profiles().unwrap()[0];
        assert_eq!(p.name, "Renamed", "the newer rename stays");
        assert!(p.locked);
        let kids: bool = st
            .conn
            .query_row(
                "SELECT kids FROM profiles WHERE id = ?1",
                [SEEDED_PROFILE],
                |r| r.get(0),
            )
            .unwrap();
        assert!(kids, "the kids mark lands the same way");
        assert_eq!(st.profile_pin(SEEDED_PROFILE).unwrap(), Some(hash));
        let out = st.outbox().unwrap();
        assert_eq!(out.profiles, [mine], "still only the rename to send");
        let sent = serde_json::to_string(&out.profiles).unwrap();
        assert!(
            !sent.contains("pin") && !sent.contains("kids"),
            "the PIN and the kids mark never go up"
        );
        // Removed on the web page: gone here too.
        st.apply_profiles(&[ProfileRow {
            pin: None,
            kids: false,
            ..from_account
        }])
        .unwrap();
        assert!(!st.profiles().unwrap()[0].locked);
    }

    /// A profile that arrives from the account brings its PIN; one deleted account forgets
    /// PINs nobody could change any more.
    #[test]
    fn new_profiles_arrive_locked_and_a_deleted_account_takes_its_pins() {
        let st = Store::open_in_memory().unwrap();
        st.apply_profiles(&[ProfileRow {
            uid: "kid".into(),
            name: "Kid".into(),
            color: "#8CA0C8".into(),
            avatar: None,
            position: 1,
            updated_at: 10,
            deleted: false,
            pin: Some("pbkdf2-sha256$1000$AQEBAQEBAQEBAQEBAQEBAQ==$x".into()),
            kids: false,
        }])
        .unwrap();
        let kid = st.profiles().unwrap().into_iter().find(|p| p.uid == "kid");
        assert!(kid.unwrap().locked, "unreadable hashes lock, never open");
        st.forget_deleted_account("u").unwrap();
        assert!(st.profiles().unwrap().iter().all(|p| !p.locked));
    }
}
