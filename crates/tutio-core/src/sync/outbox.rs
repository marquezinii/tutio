//! What goes up: every row changed on this device, fitted to the server's limits, and
//! clearing `dirty` once a push has landed.

use std::collections::HashMap;

use rusqlite::params;

use super::{
    AddonRow, LibraryRow, ListItemRow, ListRow, Outbox, ProfileRow, ProgressRow, SettingRow,
    WatchedRow,
};
use crate::error::Result;
use crate::store::{MAX_PROFILES, Store};

/// Cut `s` to at most `max` characters (the server counts characters, not bytes), without the
/// NULs Postgres takes in no text.
fn clip(s: &mut String, max: usize) {
    s.retain(|c| c != '\0');
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
}

fn fits(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.contains('\0')
}

/// Keep every row within the server's column limits (supabase/migrations): one it refuses stays
/// here, and costs its batch a few more requests at every sync. Texts are shortened, links too
/// long to be useful are dropped, and rows whose key itself doesn't fit stay on this device only.
fn fit_for_cloud(out: &mut Outbox) {
    let link = |l: &mut Option<String>| {
        if l.as_deref().is_some_and(|v| !fits(v, 1000)) {
            *l = None;
        }
    };
    let amount = |v: f64| if v.is_finite() && v > 0.0 { v } else { 0.0 };
    out.profiles
        .retain(|p| !p.uid.is_empty() && fits(&p.uid, 64));
    for p in &mut out.profiles {
        clip(&mut p.name, crate::store::MAX_PROFILE_NAME);
        if p.name.trim().is_empty() {
            p.name = "-".into();
        }
        if !fits(&p.color, 16) {
            p.color = crate::store::PROFILE_COLOR.into();
        }
        if p.avatar.as_deref().is_some_and(|a| !fits(a, 32)) {
            p.avatar = None;
        }
    }
    // profile_uid is checked too since 20261219000000 (64, like the profile's own uid).
    out.library
        .retain(|r| fits(&r.profile_uid, 64) && fits(&r.meta_id, 200));
    for r in &mut out.library {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
        link(&mut r.poster);
    }
    out.progress
        .retain(|r| fits(&r.profile_uid, 64) && fits(&r.video_id, 200) && fits(&r.meta_id, 200));
    for r in &mut out.progress {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
        link(&mut r.poster);
        link(&mut r.background);
        r.position_secs = amount(r.position_secs);
        r.duration_secs = amount(r.duration_secs);
    }
    out.watched
        .retain(|r| fits(&r.profile_uid, 64) && fits(&r.item_id, 200) && fits(&r.meta_id, 200));
    for r in &mut out.watched {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
    }
    // Lists: 20261220020000. A list's name is at most 60 there (the app keeps 40).
    out.lists
        .retain(|r| fits(&r.profile_uid, 64) && crate::store::is_list_uid(&r.uid));
    for r in &mut out.lists {
        clip(&mut r.name, 60);
    }
    out.list_items.retain(|r| {
        fits(&r.profile_uid, 64) && crate::store::is_list_uid(&r.list_uid) && fits(&r.meta_id, 200)
    });
    for r in &mut out.list_items {
        clip(&mut r.meta_type, 32);
        clip(&mut r.name, 300);
        link(&mut r.poster);
    }
    out.addons.retain(|a| fits(&a.transport_url, 2000));
    out.settings
        .retain(|s| fits(&s.key, 64) && fits(&s.value, 8000));
}

impl Store {
    /// Tombstones whose item exists again (re-added here, or a newer copy pulled) must never
    /// be pushed next to the live row: Postgres rejects an upsert touching one key twice.
    /// A list title's key is taken apart (no list uid holds a `|`): the two columns joined
    /// instead would compare each deleted title with every one the profile has in lists.
    fn prune_shadowed_tombstones(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM tombstones WHERE kind = 'addon'
               AND item_key IN (SELECT transport_url FROM addons);
             DELETE FROM tombstones WHERE kind = 'profile'
               AND item_key IN (SELECT uid FROM profiles);
             DELETE FROM tombstones WHERE kind = 'library' AND EXISTS (SELECT 1 FROM library l
               WHERE l.profile_id = tombstones.profile_id AND l.meta_id = tombstones.item_key);
             DELETE FROM tombstones WHERE kind = 'progress' AND EXISTS (SELECT 1 FROM progress p
               WHERE p.profile_id = tombstones.profile_id AND p.video_id = tombstones.item_key);
             DELETE FROM tombstones WHERE kind = 'watched' AND EXISTS (SELECT 1 FROM watched w
               WHERE w.profile_id = tombstones.profile_id AND w.item_id = tombstones.item_key);
             DELETE FROM tombstones WHERE kind = 'list' AND EXISTS (SELECT 1 FROM lists l
               WHERE l.profile_id = tombstones.profile_id AND l.uid = tombstones.item_key);
             DELETE FROM tombstones WHERE kind = 'list_item' AND EXISTS (SELECT 1 FROM list_items i
               WHERE i.profile_id = tombstones.profile_id
                 AND i.list_uid = substr(item_key, 1, instr(item_key, '|') - 1)
                 AND i.meta_id = substr(item_key, instr(item_key, '|') + 1));",
        )?;
        Ok(())
    }

    /// Collect every locally changed row and deletion tombstone.
    pub fn outbox(&self) -> Result<Outbox> {
        self.prune_shadowed_tombstones()?;
        let mut out = Outbox::default();
        let uids: HashMap<i64, String> = {
            let mut stmt = self.conn.prepare("SELECT id, uid FROM profiles")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };

        // The account takes at most MAX_PROFILES live profiles: profiles it doesn't have yet go
        // up only while there is room (first sign-in of a device with its own profiles). The
        // others, and their history, wait on this device instead of failing every push.
        let in_cloud: usize = self
            .conn
            .prepare_cached("SELECT COUNT(*) FROM profiles WHERE in_cloud = 1")?
            .query_row([], |r| r.get::<_, i64>(0))? as usize;
        let mut room = MAX_PROFILES.saturating_sub(in_cloud);
        let mut held_back: Vec<String> = Vec::new();
        let mut stmt = self.conn.prepare(
            "SELECT uid, name, color, avatar, position, updated_at, in_cloud FROM profiles
             WHERE dirty = 1 ORDER BY position, id",
        )?;
        let rows: Vec<(ProfileRow, bool)> = stmt
            .query_map([], |r| {
                Ok((
                    ProfileRow {
                        uid: r.get(0)?,
                        name: r.get(1)?,
                        color: r.get(2)?,
                        avatar: r.get(3)?,
                        position: r.get(4)?,
                        updated_at: r.get(5)?,
                        deleted: false,
                        pin: None,
                        kids: false,
                    },
                    r.get(6)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (row, known) in rows {
            if known || room > 0 {
                room -= usize::from(!known);
                out.profiles.push(row);
            } else {
                held_back.push(row.uid);
            }
        }

        self.pack_viewing(&held_back)?;

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, meta_id, meta_type, name, poster, added_at, updated_at
             FROM library WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, LibraryRow)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    LibraryRow {
                        profile_uid: String::new(),
                        meta_id: r.get(1)?,
                        meta_type: r.get(2)?,
                        name: r.get(3)?,
                        poster: r.get(4)?,
                        added_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.library = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, video_id, meta_id, meta_type, name, poster, background,
                    position_secs, duration_secs, updated_at
             FROM progress WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, ProgressRow)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ProgressRow {
                        profile_uid: String::new(),
                        video_id: r.get(1)?,
                        meta_id: r.get(2)?,
                        meta_type: r.get(3)?,
                        name: r.get(4)?,
                        poster: r.get(5)?,
                        background: r.get(6)?,
                        position_secs: r.get(7)?,
                        duration_secs: r.get(8)?,
                        updated_at: r.get(9)?,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.progress = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, item_id, meta_id, meta_type, name, marked_at FROM watched WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, WatchedRow)> = stmt
            .query_map([], |r| {
                let marked: i64 = r.get(5)?;
                Ok((
                    r.get::<_, i64>(0)?,
                    WatchedRow {
                        profile_uid: String::new(),
                        item_id: r.get(1)?,
                        meta_id: r.get(2)?,
                        meta_type: r.get(3)?,
                        name: r.get(4)?,
                        marked_at: marked,
                        updated_at: marked,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.watched = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, uid, name, position, updated_at FROM lists WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, ListRow)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ListRow {
                        profile_uid: String::new(),
                        uid: r.get(1)?,
                        name: r.get(2)?,
                        position: r.get(3)?,
                        updated_at: r.get(4)?,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.lists = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT profile_id, list_uid, meta_id, meta_type, name, poster, added_at, updated_at
             FROM list_items WHERE dirty = 1",
        )?;
        let rows: Vec<(i64, ListItemRow)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ListItemRow {
                        profile_uid: String::new(),
                        list_uid: r.get(1)?,
                        meta_id: r.get(2)?,
                        meta_type: r.get(3)?,
                        name: r.get(4)?,
                        poster: r.get(5)?,
                        added_at: r.get(6)?,
                        updated_at: r.get(7)?,
                        deleted: false,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.list_items = rows
            .into_iter()
            .filter_map(|(pid, mut row)| {
                uids.get(&pid).map(|u| {
                    row.profile_uid = u.clone();
                    row
                })
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT transport_url, position, enabled, updated_at FROM addons WHERE dirty = 1",
        )?;
        out.addons = stmt
            .query_map([], |r| {
                Ok(AddonRow {
                    transport_url: r.get(0)?,
                    position: r.get(1)?,
                    enabled: r.get(2)?,
                    updated_at: r.get(3)?,
                    deleted: false,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        // Deletions become rows with `deleted = true` (other columns are placeholders).
        let mut stmt = self.conn.prepare(
            "SELECT profile_id, kind, item_key, deleted_at FROM tombstones WHERE dirty = 1",
        )?;
        let stones: Vec<(i64, String, String, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (pid, kind, key, at) in stones {
            let uid = uids.get(&pid).cloned();
            match (kind.as_str(), uid) {
                ("profile", _) => out.profiles.push(ProfileRow {
                    uid: key,
                    name: "-".into(),
                    color: "#000000".into(),
                    avatar: None,
                    position: 0,
                    updated_at: at,
                    deleted: true,
                    pin: None,
                    kids: false,
                }),
                ("addon", _) => out.addons.push(AddonRow {
                    transport_url: key,
                    position: 0,
                    enabled: false,
                    updated_at: at,
                    deleted: true,
                }),
                ("library", Some(u)) => out.library.push(LibraryRow {
                    profile_uid: u,
                    meta_id: key,
                    meta_type: String::new(),
                    name: String::new(),
                    poster: None,
                    added_at: 0,
                    updated_at: at,
                    deleted: true,
                }),
                ("progress", Some(u)) => out.progress.push(ProgressRow {
                    profile_uid: u,
                    meta_id: String::new(),
                    video_id: key,
                    meta_type: String::new(),
                    name: String::new(),
                    poster: None,
                    background: None,
                    position_secs: 0.0,
                    duration_secs: 0.0,
                    updated_at: at,
                    deleted: true,
                }),
                ("list", Some(u)) => out.lists.push(ListRow {
                    profile_uid: u,
                    uid: key,
                    name: String::new(),
                    position: 0,
                    updated_at: at,
                    deleted: true,
                }),
                ("list_item", Some(u)) => {
                    if let Some((list_uid, meta_id)) = key.split_once('|') {
                        out.list_items.push(ListItemRow {
                            profile_uid: u,
                            list_uid: list_uid.into(),
                            meta_id: meta_id.into(),
                            meta_type: String::new(),
                            name: String::new(),
                            poster: None,
                            added_at: 0,
                            updated_at: at,
                            deleted: true,
                        });
                    }
                }
                ("watched", Some(u)) => out.watched.push(WatchedRow {
                    profile_uid: u,
                    item_id: key,
                    meta_id: String::new(),
                    meta_type: String::new(),
                    name: String::new(),
                    marked_at: 0,
                    updated_at: at,
                    deleted: true,
                }),
                _ => {}
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT key, value, updated_at FROM settings WHERE dirty = 1 AND key LIKE ?1 || '%'",
        )?;
        out.settings = stmt
            .query_map([crate::keys::ACCOUNT_PREFIX], |r| {
                Ok(SettingRow {
                    key: r.get(0)?,
                    value: r.get(1)?,
                    updated_at: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            // The family lock is the account page's: read on every pull, never sent (as a
            // profile's PIN), so no device's copy can undo the page's choice.
            .filter(|r: &SettingRow| !crate::keys::set_on_account_page(&r.key))
            // A profile's preferences wait here with the profile.
            .filter(|r| {
                let of = r.key.strip_prefix(crate::keys::PROFILE_PREFS_PREFIX);
                !of.is_some_and(|uid| held_back.iter().any(|h| h == uid))
            })
            .collect();
        out.library.retain(|r| !held_back.contains(&r.profile_uid));
        out.progress.retain(|r| !held_back.contains(&r.profile_uid));
        out.watched.retain(|r| !held_back.contains(&r.profile_uid));
        out.lists.retain(|r| !held_back.contains(&r.profile_uid));
        out.list_items
            .retain(|r| !held_back.contains(&r.profile_uid));
        fit_for_cloud(&mut out);
        Ok(out)
    }

    /// Clear `dirty` on pushed rows that still hold the pushed version.
    pub fn mark_pushed(&self, out: &Outbox) -> Result<()> {
        self.atomically(|| {
            let c = &self.conn;
            // Settled only if the deletion wasn't dated again while the push was in flight.
            let deletion_sent = |pid: i64, kind: &str, key: &str, at: i64| -> Result<()> {
                c.execute(
                    "UPDATE tombstones SET dirty = 0 WHERE profile_id = ?1 AND kind = ?2
                     AND item_key = ?3 AND deleted_at = ?4",
                    params![pid, kind, key, at],
                )?;
                Ok(())
            };
            for st in &out.settings {
                c.execute(
                    "UPDATE settings SET dirty = 0 WHERE key = ?1 AND updated_at = ?2",
                    params![st.key, st.updated_at],
                )?;
            }
            for p in &out.profiles {
                if p.deleted {
                    deletion_sent(0, "profile", &p.uid, p.updated_at)?;
                } else {
                    c.execute("UPDATE profiles SET in_cloud = 1 WHERE uid = ?1", [&p.uid])?;
                    c.execute(
                        "UPDATE profiles SET dirty = 0 WHERE uid = ?1 AND updated_at = ?2",
                        params![p.uid, p.updated_at],
                    )?;
                }
            }
            for a in &out.addons {
                if a.deleted {
                    deletion_sent(0, "addon", &a.transport_url, a.updated_at)?;
                } else {
                    c.execute(
                        "UPDATE addons SET dirty = 0 WHERE transport_url = ?1 AND updated_at = ?2",
                        params![a.transport_url, a.updated_at],
                    )?;
                }
            }
            for r in &out.library {
                let Some(pid) = self.id_of(&r.profile_uid)? else {
                    continue;
                };
                if r.deleted {
                    deletion_sent(pid, "library", &r.meta_id, r.updated_at)?;
                } else {
                    c.execute(
                        "UPDATE library SET dirty = 0 WHERE profile_id = ?1 AND meta_id = ?2 AND updated_at = ?3",
                        params![pid, r.meta_id, r.updated_at],
                    )?;
                }
            }
            for r in &out.progress {
                let Some(pid) = self.id_of(&r.profile_uid)? else {
                    continue;
                };
                if r.deleted {
                    deletion_sent(pid, "progress", &r.video_id, r.updated_at)?;
                } else {
                    c.execute(
                        "UPDATE progress SET dirty = 0 WHERE profile_id = ?1 AND video_id = ?2 AND updated_at = ?3",
                        params![pid, r.video_id, r.updated_at],
                    )?;
                }
            }
            for r in &out.lists {
                let Some(pid) = self.id_of(&r.profile_uid)? else {
                    continue;
                };
                if r.deleted {
                    deletion_sent(pid, "list", &r.uid, r.updated_at)?;
                } else {
                    c.execute(
                        "UPDATE lists SET dirty = 0 WHERE profile_id = ?1 AND uid = ?2 AND updated_at = ?3",
                        params![pid, r.uid, r.updated_at],
                    )?;
                }
            }
            for r in &out.list_items {
                let Some(pid) = self.id_of(&r.profile_uid)? else {
                    continue;
                };
                if r.deleted {
                    let key = crate::store::item_key(&r.list_uid, &r.meta_id);
                    deletion_sent(pid, "list_item", &key, r.updated_at)?;
                } else {
                    c.execute(
                        "UPDATE list_items SET dirty = 0 WHERE profile_id = ?1 AND list_uid = ?2
                           AND meta_id = ?3 AND updated_at = ?4",
                        params![pid, r.list_uid, r.meta_id, r.updated_at],
                    )?;
                }
            }
            for r in &out.watched {
                let Some(pid) = self.id_of(&r.profile_uid)? else {
                    continue;
                };
                if r.deleted {
                    deletion_sent(pid, "watched", &r.item_id, r.updated_at)?;
                } else {
                    c.execute(
                        "UPDATE watched SET dirty = 0 WHERE profile_id = ?1 AND item_id = ?2 AND marked_at = ?3",
                        params![pid, r.item_id, r.marked_at],
                    )?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SEEDED_PROFILE;
    use crate::sync::now;
    use crate::sync::tests::progress;

    /// Postgres has no NUL in a text: one in a name kept the row (and its batch) here for good.
    #[test]
    fn a_nul_never_goes_up() {
        let s = Store::open_in_memory().unwrap();
        s.add_to_library(1, "tt1", "movie", "A\0lien", Some("https://x/\0.jpg"))
            .unwrap();
        // In a key, cutting it out would name another title: that one stays here.
        s.add_to_library(1, "tt\0two", "movie", "Two", None)
            .unwrap();
        let out = s.outbox().unwrap();
        assert_eq!(out.library.len(), 1);
        assert_eq!(out.library[0].name, "Alien");
        assert_eq!(out.library[0].poster, None);
        assert!(
            !serde_json::to_string(&out.library)
                .unwrap()
                .contains("\\u0000")
        );
    }

    #[test]
    fn outbox_holds_changes_until_pushed_and_never_streams() {
        let s = Store::open_in_memory().unwrap();
        s.save_progress(SEEDED_PROFILE, &progress("tt1:1:1", 30.0, 100))
            .unwrap();
        let out = s.outbox().unwrap();
        assert_eq!(out.progress.len(), 1);
        assert_eq!(out.profiles.len(), 1, "the default profile is new too");
        assert!(!format!("{out:?}").contains("secret"));
        s.mark_pushed(&out).unwrap();
        assert!(s.outbox().unwrap().is_empty());
        // A later change dirties the row again.
        s.save_progress(SEEDED_PROFILE, &progress("tt1:1:1", 40.0, 200))
            .unwrap();
        assert_eq!(s.outbox().unwrap().progress.len(), 1);
    }

    /// A deletion of any kind is sent once: marked as sent, it leaves the outbox. One that
    /// was dated again while the push was in flight stays for the next sync.
    #[test]
    fn sent_deletions_of_every_kind_leave_the_outbox() {
        let s = Store::open_in_memory().unwrap();
        let kid = s.create_profile("Kid", "#000000", None).unwrap();
        let addon: crate::Addon = serde_json::from_value(serde_json::json!({
            "transportUrl": "https://a.example/manifest.json",
            "manifest": { "id": "a", "version": "1.0.0", "name": "A", "resources": [], "types": [] }
        }))
        .unwrap();
        s.upsert_addon(&addon).unwrap();
        s.add_to_library(SEEDED_PROFILE, "tt9", "movie", "Nine", None)
            .unwrap();
        // Finished: it gets a seen mark too.
        s.save_progress(SEEDED_PROFILE, &progress("tt1:1:1", 95.0, 100))
            .unwrap();
        s.mark_pushed(&s.outbox().unwrap()).unwrap();

        s.delete_profile(kid.id).unwrap();
        s.remove_addon(&addon.transport_url).unwrap();
        s.remove_from_library(SEEDED_PROFILE, "tt9").unwrap();
        s.remove_from_continue_watching(SEEDED_PROFILE, "tt1")
            .unwrap();
        s.unmark_seen(SEEDED_PROFILE, "tt1:1:1").unwrap();
        let out = s.outbox().unwrap();
        let deleted = [
            out.profiles.iter().filter(|r| r.deleted).count(),
            out.addons.iter().filter(|r| r.deleted).count(),
            out.library.iter().filter(|r| r.deleted).count(),
            out.progress.iter().filter(|r| r.deleted).count(),
            out.watched.iter().filter(|r| r.deleted).count(),
        ];
        assert_eq!(deleted, [1, 1, 1, 1, 1]);
        assert_eq!(out.len(), 5);

        // The add-on's deletion is dated again before the push is marked as sent.
        s.tombstone(0, "addon", &addon.transport_url).unwrap();
        s.mark_pushed(&out).unwrap();
        let left = s.outbox().unwrap();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(left.addons[0].deleted);
        s.mark_pushed(&left).unwrap();
        assert!(s.outbox().unwrap().is_empty());
    }

    #[test]
    fn a_device_with_a_slow_clock_still_wins_with_newer_changes() {
        let st = Store::open_in_memory().unwrap();
        let ahead = now() + 3_600; // written by a device whose clock runs an hour ahead
        let uid = st.uid_for_test(SEEDED_PROFILE);
        st.apply_library(&[LibraryRow {
            profile_uid: uid.clone(),
            meta_id: "tt1".into(),
            meta_type: "movie".into(),
            name: "One".into(),
            poster: None,
            added_at: ahead,
            updated_at: ahead,
            deleted: false,
        }])
        .unwrap();
        st.apply_addons(&[]).unwrap();
        // Removing it here is dated after the row, not at this device's (earlier) "now".
        st.remove_from_library(SEEDED_PROFILE, "tt1").unwrap();
        let out = st.outbox().unwrap();
        assert!(out.library[0].deleted && out.library[0].updated_at > ahead);
        // Added back: dated after the removal.
        st.add_to_library(SEEDED_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        let back = st.outbox().unwrap().library;
        assert!(back.iter().all(|r| !r.deleted && r.updated_at > ahead + 1));

        // Two edits within one second: the second gets a newer date, so marking the first as
        // pushed can't swallow it.
        st.update_profile(SEEDED_PROFILE, "A", "#000000", None)
            .unwrap();
        let first = st.outbox().unwrap();
        st.update_profile(SEEDED_PROFILE, "B", "#000000", None)
            .unwrap();
        st.mark_pushed(&first).unwrap();
        let left = st.outbox().unwrap().profiles;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].name, "B");
    }

    #[test]
    fn rows_the_server_would_reject_are_fitted_or_kept_home() {
        let st = Store::open_in_memory().unwrap();
        let long_name = "Á".repeat(60);
        st.update_profile(SEEDED_PROFILE, &long_name, "#000000", None)
            .unwrap();
        st.add_to_library(SEEDED_PROFILE, &"t".repeat(201), "movie", "Long id", None)
            .unwrap();
        st.add_to_library(
            SEEDED_PROFILE,
            "tt1",
            "movie",
            &"N".repeat(400),
            Some(&format!("https://img.example/{}", "p".repeat(1200))),
        )
        .unwrap();
        st.save_progress(SEEDED_PROFILE, &progress("tt1", -5.0, 0))
            .unwrap();
        let out = st.outbox().unwrap();
        assert_eq!(out.profiles[0].name.chars().count(), 48);
        assert_eq!(out.library.len(), 1);
        assert_eq!(out.library[0].name.chars().count(), 300);
        assert_eq!(out.library[0].poster, None);
        assert_eq!(out.progress[0].position_secs, 0.0);
    }

    #[test]
    fn an_addon_switched_twice_in_one_second_still_sends_the_second_change() {
        let s = Store::open_in_memory().unwrap();
        let addon: crate::Addon = serde_json::from_value(serde_json::json!({
            "transportUrl": "https://a.example/manifest.json",
            "manifest": { "id": "a", "version": "1.0.0", "name": "A", "resources": [], "types": [] }
        }))
        .unwrap();
        s.upsert_addon(&addon).unwrap();
        s.set_addon_enabled(&addon.transport_url, false).unwrap();
        let first = s.outbox().unwrap();
        s.set_addon_enabled(&addon.transport_url, true).unwrap();
        s.mark_pushed(&first).unwrap();
        let left = s.outbox().unwrap().addons;
        assert!(
            left.iter()
                .any(|a| a.transport_url == addon.transport_url && a.enabled),
            "switching it back on was lost: {left:?}"
        );
        // Dated after a row from a device whose clock runs ahead.
        let ahead = now() + 3_600;
        s.apply_addons(&[AddonRow {
            transport_url: addon.transport_url.clone(),
            position: 0,
            enabled: true,
            updated_at: ahead,
            deleted: false,
        }])
        .unwrap();
        s.set_addon_enabled(&addon.transport_url, false).unwrap();
        let out = s.outbox().unwrap().addons;
        assert!(out.iter().any(|a| !a.enabled && a.updated_at > ahead));
    }

    #[test]
    fn reinstalled_addon_is_not_pushed_as_deleted_too() {
        let s = Store::open_in_memory().unwrap();
        let addon: crate::Addon = serde_json::from_value(serde_json::json!({
            "transportUrl": "https://a.example/manifest.json",
            "manifest": { "id": "a", "version": "1.0.0", "name": "A", "resources": [], "types": [] }
        }))
        .unwrap();
        s.upsert_addon(&addon).unwrap();
        s.remove_addon(&addon.transport_url).unwrap();
        s.upsert_addon(&addon).unwrap();
        let out = s.outbox().unwrap();
        let keys: Vec<_> = out
            .addons
            .iter()
            .filter(|a| a.transport_url == addon.transport_url)
            .collect();
        assert_eq!(keys.len(), 1);
        assert!(!keys[0].deleted);
        // Same for library items re-added after a removal.
        s.add_to_library(SEEDED_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        s.remove_from_library(SEEDED_PROFILE, "tt1").unwrap();
        s.add_to_library(SEEDED_PROFILE, "tt1", "movie", "One", None)
            .unwrap();
        assert_eq!(
            s.outbox()
                .unwrap()
                .library
                .iter()
                .filter(|l| l.meta_id == "tt1")
                .count(),
            1
        );
    }
}
