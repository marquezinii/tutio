//! Installed add-ons: their manifests, order and on/off switch.

use rusqlite::params;

use super::{AddonEntry, Store, now};
use crate::addon::Addon;
use crate::error::Result;
use crate::types::Manifest;

/// How long an add-on's manifest is taken as it was read (R-ADD-10): a little under a day, so
/// whoever opens Tutio every evening at the same hour gets it every evening.
const MANIFEST_FRESH_SECS: i64 = 20 * 3600;

/// Where the cache remembers when an add-on's manifest was last read again.
fn manifest_read(transport_url: &str) -> String {
    format!("manifest|{transport_url}")
}

impl Store {
    /// Every installed addon in user order, enabled or not. Two at the same position (each added
    /// on a device that didn't know of the other) go by address: the same order everywhere.
    pub fn addons(&self) -> Result<Vec<Addon>> {
        let mut stmt = self.conn.prepare(
            "SELECT transport_url, manifest, enabled FROM addons ORDER BY position, transport_url",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (transport_url, manifest, enabled) = row?;
            match serde_json::from_str(&manifest) {
                Ok(manifest) => out.push(Addon {
                    transport_url,
                    manifest,
                    enabled,
                }),
                Err(e) => {
                    tracing::warn!(url = %crate::error::redact(&transport_url), error = %e, "skipping corrupt addon row")
                }
            }
        }
        Ok(out)
    }

    /// Insert or refresh an addon. New addons go to the end of the list.
    pub fn upsert_addon(&self, addon: &Addon) -> Result<()> {
        let manifest = serde_json::to_string(&addon.manifest)?;
        self.conn.execute(
            "INSERT INTO addons (transport_url, position, manifest, enabled, updated_at)
             VALUES (?1, (SELECT COALESCE(MAX(position) + 1, 0) FROM addons), ?2, ?3,
                     MAX(CAST(strftime('%s','now') AS INTEGER), COALESCE((SELECT deleted_at + 1 FROM tombstones
                       WHERE profile_id = 0 AND kind = 'addon' AND item_key = ?1), 0)))
             ON CONFLICT(transport_url) DO UPDATE SET manifest = excluded.manifest",
            params![addon.transport_url, manifest, addon.enabled],
        )?;
        // Installed again after a removal: the removal must not be synced any more.
        self.clear_tombstone(0, "addon", &addon.transport_url)
    }

    /// The add-ons in use whose manifest is due to be read again ([`crate::manifests`]).
    pub fn manifests_due(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT transport_url FROM addons WHERE enabled = 1
               AND NOT EXISTS (SELECT 1 FROM cache WHERE key = ?1 || transport_url
                               AND fetched_at BETWEEN ?2 AND ?3)
             ORDER BY position",
        )?;
        let now = now();
        let rows = stmt.query_map(
            params![manifest_read(""), now - MANIFEST_FRESH_SECS, now],
            |r| r.get(0),
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What the add-on at `transport_url` says of itself now. True when it replaced the copy
    /// kept here: an add-on removed meanwhile stays out, and an answer that isn't the add-on as
    /// it was set up (another id, asking to be configured, nothing to offer) is a server with a
    /// problem. It is no choice of the person's: nothing to sync.
    pub fn refresh_manifest(&self, transport_url: &str, fresh: &Manifest) -> Result<bool> {
        let installed = self.addons()?;
        let Some(kept) = installed.iter().find(|a| a.transport_url == transport_url) else {
            return Ok(false);
        };
        let kept = &kept.manifest;
        self.cache_put(&manifest_read(transport_url), "1")?;
        let lost_its_setup = fresh.behavior_hints.configuration_required
            && !kept.behavior_hints.configuration_required;
        let offers_nothing = fresh.resources.is_empty() && !kept.resources.is_empty();
        if fresh.id != kept.id || lost_its_setup || offers_nothing || fresh == kept {
            return Ok(false);
        }
        self.conn.execute(
            "UPDATE addons SET manifest = ?2 WHERE transport_url = ?1",
            params![transport_url, serde_json::to_string(fresh)?],
        )?;
        Ok(true)
    }

    /// An add-on Tutio installed by itself (Cinemeta, OpenSubtitles) carries no decision of the
    /// person's: dated 0, it loses to whatever the account says (removed, disabled, moved).
    pub fn mark_default_addon(&self, transport_url: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE addons SET updated_at = 0 WHERE transport_url = ?1",
            [transport_url],
        )?;
        Ok(())
    }

    /// The stock add-ons (the same starting set as Stremio: catalog/metadata and subtitles)
    /// this device hasn't settled yet. Each is offered until it installs once (an offline first
    /// launch tries again next time), and never again after that: removing one sticks, and
    /// removing them all doesn't bring them back. One already installed (`installed` lists the
    /// addresses here), or removed by the person, is marked as settled here.
    pub fn pending_default_addons(&self, installed: &[&str]) -> Vec<&'static str> {
        crate::addon::STOCK_ADDONS
            .into_iter()
            .filter(|url| {
                let key = default_marker(url);
                if self.setting(key).ok().flatten().is_some() {
                    return false;
                }
                if installed.contains(url) || self.addon_was_removed(url).unwrap_or(false) {
                    let _ = self.set_setting(key, "1");
                    return false;
                }
                true
            })
            .collect()
    }

    /// A stock add-on installed by Tutio itself: dated 0 ([`Self::mark_default_addon`]) and
    /// never offered again. Called only once it installed, so an offline first launch tries
    /// again.
    pub fn settle_default_addon(&self, transport_url: &str) -> Result<()> {
        self.mark_default_addon(transport_url)?;
        self.set_setting(default_marker(transport_url), "1")
    }

    /// Whether the person removed this add-on (its deletion is remembered).
    pub fn addon_was_removed(&self, transport_url: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM tombstones WHERE profile_id = 0 AND kind = 'addon'
               AND item_key = ?1)",
            [transport_url],
            |r| r.get(0),
        )?)
    }

    pub fn remove_addon(&self, transport_url: &str) -> Result<()> {
        self.tombstone(0, "addon", transport_url)?;
        self.conn.execute(
            "DELETE FROM addons WHERE transport_url = ?1",
            [transport_url],
        )?;
        Ok(())
    }

    pub fn set_addon_enabled(&self, transport_url: &str, enabled: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE addons SET enabled = ?2,
               updated_at = MAX(CAST(strftime('%s','now') AS INTEGER), updated_at + 1), dirty = 1
             WHERE transport_url = ?1",
            params![transport_url, enabled],
        )?;
        Ok(())
    }

    /// Store a new order. URLs not listed keep their relative order after the listed ones.
    ///
    /// The places already given are handed out again, so moving one add-on up changes (dates,
    /// and sends) that one and the one it passed, never the whole list: an add-on nobody
    /// touched here, dated now, would win over its removal or its switch on another device.
    pub fn reorder_addons(&mut self, ordered: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        let here: Vec<(String, i64)> = tx
            .prepare("SELECT transport_url, position FROM addons ORDER BY position, transport_url")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let place = |url: &str| ordered.iter().position(|o| o == url);
        let mut order: Vec<&(String, i64)> = here.iter().collect();
        // Stable: the ones not listed stay as they were among themselves.
        order.sort_by_key(|(url, _)| place(url).unwrap_or(usize::MAX));
        let mut last: Option<(i64, &str)> = None;
        for ((_, free), (url, was)) in here.iter().zip(order) {
            // After the one before it; two at one position go by address (see `addons`).
            let position = match last {
                Some((at, before)) if *free <= at => {
                    at.saturating_add(i64::from(url.as_str() <= before))
                }
                _ => *free,
            };
            last = Some((position, url));
            if position != *was {
                tx.execute(
                    "UPDATE addons SET position = ?2,
                       updated_at = MAX(CAST(strftime('%s','now') AS INTEGER), updated_at + 1), dirty = 1
                     WHERE transport_url = ?1",
                    params![url, position],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Restoring a backup, once its add-ons are installed: each one gets the switch it had
    /// (off ones stay off) and they take the backup's order, ahead of add-ons only this device
    /// has. Nothing is touched where it already matches, so a restore doesn't send the whole
    /// list to the account again.
    pub fn restore_addon_choices(&mut self, entries: &[AddonEntry]) -> Result<()> {
        let installed = self.addons()?;
        let spelled = |url: &str| {
            crate::addon::normalize_transport_url(url).unwrap_or_else(|_| url.to_owned())
        };
        let mut wanted: Vec<String> = Vec::new();
        for e in entries {
            let url = spelled(&e.transport_url);
            let Some(here) = installed.iter().find(|a| a.transport_url == url) else {
                continue;
            };
            if here.enabled != e.enabled {
                self.set_addon_enabled(&url, e.enabled)?;
            }
            if !wanted.contains(&url) {
                wanted.push(url);
            }
        }
        let current: Vec<String> = installed
            .into_iter()
            .map(|a| a.transport_url)
            .filter(|u| wanted.contains(u))
            .collect();
        if current != wanted {
            self.reorder_addons(&wanted)?;
        }
        Ok(())
    }

    /// Configuring an add-on (a new debrid key, other options) gives it a new address with the
    /// same manifest id. The new address replaces the old one and takes its place in the list;
    /// kept side by side, every stream list, search and row would come twice, and the old key
    /// would keep failing. Stremio keeps both, and so does this when they are two on purpose
    /// (one for each debrid service): with more than one older copy nothing says which was
    /// configured again, and one in `beside` (what the same import or backup brings) never makes
    /// way. Call right after `addon` was stored under an address new here. Returns whether an
    /// older copy was removed (the removal is synced like one done by hand).
    pub fn retire_older_copies(&self, addon: &Addon, beside: &[String]) -> Result<bool> {
        let copies = self.other_copies(addon)?;
        let [older] = copies.as_slice() else {
            return Ok(false);
        };
        if beside.contains(older) {
            return Ok(false);
        }
        self.atomically(|| {
            self.conn.execute(
                "UPDATE addons SET position = (SELECT position FROM addons WHERE transport_url = ?2),
                   updated_at = MAX(CAST(strftime('%s','now') AS INTEGER), updated_at + 1), dirty = 1
                 WHERE transport_url = ?1",
                params![addon.transport_url, older],
            )?;
            self.remove_addon(older)
        })?;
        Ok(true)
    }

    /// The addresses installed here of the same add-on as `addon` (its manifest id), other than
    /// its own.
    pub(crate) fn other_copies(&self, addon: &Addon) -> Result<Vec<String>> {
        if addon.manifest.id.is_empty() {
            return Ok(Vec::new());
        }
        let mut copies = self.addons()?;
        copies.retain(|a| {
            a.manifest.id == addon.manifest.id && a.transport_url != addon.transport_url
        });
        Ok(copies.into_iter().map(|a| a.transport_url).collect())
    }

    /// The person installs `addon`: one that is here but switched off goes back on (R-ADD-9; the
    /// list shows it on, so the store and the account must say so too). True when its address is
    /// new here: only then may it take the place of an older copy ([`Self::retire_older_copies`]).
    pub fn install_addon(&self, addon: &Addon) -> Result<bool> {
        let installed = self.addons()?;
        let here = installed
            .iter()
            .find(|a| a.transport_url == addon.transport_url);
        self.upsert_addon(addon)?;
        if here.is_some_and(|a| !a.enabled) {
            self.set_addon_enabled(&addon.transport_url, true)?;
        }
        Ok(here.is_none())
    }
}

/// Whether `key` marks a stock add-on that `addons` (a backup's) has, switched on.
pub(crate) fn marks_one_of(key: &str, addons: &[AddonEntry]) -> bool {
    [crate::CINEMETA_URL, crate::OPENSUBTITLES_URL]
        .into_iter()
        .any(|url| {
            default_marker(url) == key && addons.iter().any(|a| a.enabled && a.transport_url == url)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon(url: &str, id: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": id, "name": id})).unwrap(),
            enabled: true,
        }
    }

    #[test]
    fn addons_keep_insertion_order_and_upsert_in_place() {
        let s = Store::open_in_memory().unwrap();
        s.upsert_addon(&addon("https://a/manifest.json", "a"))
            .unwrap();
        s.upsert_addon(&addon("https://b/manifest.json", "b"))
            .unwrap();
        s.upsert_addon(&addon("https://a/manifest.json", "a2"))
            .unwrap();
        let ids: Vec<_> = s
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| a.manifest.id)
            .collect();
        assert_eq!(ids, ["a2", "b"]);
        s.remove_addon("https://a/manifest.json").unwrap();
        assert_eq!(s.addons().unwrap().len(), 1);
    }

    /// Two devices that each added one before they synced hold both at the same position: the
    /// order can't depend on which came first here (R-ADD-3), as it decides who fills a page.
    #[test]
    fn addons_at_the_same_position_come_in_the_same_order_on_every_device() {
        let on = |urls: [&str; 2]| -> Vec<String> {
            let s = Store::open_in_memory().unwrap();
            for url in urls {
                s.upsert_addon(&addon(url, "x")).unwrap();
            }
            s.conn
                .execute("UPDATE addons SET position = 5", [])
                .unwrap();
            let all = s.addons().unwrap();
            all.into_iter().map(|a| a.transport_url).collect()
        };
        let (a, b) = ("https://a/manifest.json", "https://b/manifest.json");
        assert_eq!(on([a, b]), on([b, a]));
    }

    #[test]
    fn addons_can_be_disabled_and_reordered() {
        let mut s = Store::open_in_memory().unwrap();
        for id in ["a", "b", "c"] {
            s.upsert_addon(&addon(&format!("https://{id}/manifest.json"), id))
                .unwrap();
        }
        s.set_addon_enabled("https://b/manifest.json", false)
            .unwrap();
        s.reorder_addons(&[
            "https://c/manifest.json".into(),
            "https://a/manifest.json".into(),
        ])
        .unwrap();
        let got: Vec<_> = s
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| (a.manifest.id, a.enabled))
            .collect();
        assert_eq!(
            got,
            [("c".into(), true), ("a".into(), true), ("b".into(), false)]
        );
    }

    /// Each add-on's address, and whether it has a change to send, after everything was sent.
    fn changed(s: &Store) -> Vec<(String, bool)> {
        s.conn
            .prepare("SELECT transport_url, dirty FROM addons ORDER BY position, transport_url")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// A move is a change to the two add-ons that swapped places. Dated with them, the rest of
    /// the list would undo what another device did to it meanwhile (R-SYNC-3).
    #[test]
    fn moving_an_addon_changes_only_the_two_that_swapped() {
        let mut s = Store::open_in_memory().unwrap();
        let url = |id: &str| format!("https://{id}/manifest.json");
        for id in ["a", "b", "gone", "c", "d", "e"] {
            s.upsert_addon(&addon(&url(id), id)).unwrap();
        }
        // The places left have a hole, and two share one (added on two devices).
        s.remove_addon(&url("gone")).unwrap();
        s.conn
            .execute_batch(
                "UPDATE addons SET position = 4 WHERE transport_url LIKE '%//d/%';
                 UPDATE addons SET position = 4 WHERE transport_url LIKE '%//e/%';
                 UPDATE addons SET dirty = 0, updated_at = 100;",
            )
            .unwrap();
        s.reorder_addons(&["a", "c", "b", "d", "e"].map(url))
            .unwrap();
        let sent = |ids: [(&str, bool); 5]| ids.map(|(id, dirty)| (url(id), dirty)).to_vec();
        assert_eq!(
            changed(&s),
            sent([
                ("a", false),
                ("c", true),
                ("b", true),
                ("d", false),
                ("e", false)
            ])
        );
        let dated: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM addons WHERE updated_at > 100",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dated, 2);
        // The two at one place can change places too.
        s.conn.execute("UPDATE addons SET dirty = 0", []).unwrap();
        s.reorder_addons(&["a", "c", "b", "e", "d"].map(url))
            .unwrap();
        assert_eq!(
            changed(&s),
            sent([
                ("a", false),
                ("c", false),
                ("b", false),
                ("e", false),
                ("d", true)
            ])
        );
        // The order it already has: nothing to send.
        s.conn.execute("UPDATE addons SET dirty = 0", []).unwrap();
        s.reorder_addons(&["a", "c", "b", "e", "d"].map(url))
            .unwrap();
        assert!(changed(&s).iter().all(|(_, dirty)| !dirty));
    }

    #[test]
    fn a_restore_brings_back_switched_off_addons_in_their_order() {
        let mut s = Store::open_in_memory().unwrap();
        for id in ["a", "b", "c", "local"] {
            s.upsert_addon(&addon(&format!("https://{id}/manifest.json"), id))
                .unwrap();
        }
        let entry = |id: &str, enabled| AddonEntry {
            transport_url: format!("https://{id}/manifest.json"),
            enabled,
        };
        s.restore_addon_choices(&[
            entry("c", true),
            entry("b", false),
            entry("gone", true),
            entry("a", true),
        ])
        .unwrap();
        let got: Vec<_> = s
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| (a.manifest.id, a.enabled))
            .collect();
        assert_eq!(
            got,
            [
                ("c".into(), true),
                ("b".into(), false),
                ("a".into(), true),
                ("local".into(), true)
            ]
        );
    }

    #[test]
    fn restoring_the_same_choices_changes_nothing() {
        let mut s = Store::open_in_memory().unwrap();
        for id in ["a", "b"] {
            s.upsert_addon(&addon(&format!("https://{id}/manifest.json"), id))
                .unwrap();
        }
        s.conn.execute("UPDATE addons SET dirty = 0", []).unwrap();
        let entries: Vec<AddonEntry> = ["a", "b"]
            .iter()
            .map(|id| AddonEntry {
                transport_url: format!("https://{id}/manifest.json"),
                enabled: true,
            })
            .collect();
        s.restore_addon_choices(&entries).unwrap();
        let dirty: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM addons WHERE dirty = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(dirty, 0, "nothing to send to the account");
    }

    /// One for each debrid service, side by side: nothing says which of them a third address
    /// is the new one of, so it joins them (R-ADD-8).
    #[test]
    fn copies_kept_side_by_side_are_not_replaced() {
        let st = Store::open_in_memory().unwrap();
        let [one, two, three] =
            ["1", "2", "3"].map(|k| addon(&format!("https://t/{k}/manifest.json"), "torrentio"));
        assert!(st.install_addon(&one).unwrap());
        assert!(st.install_addon(&two).unwrap());
        let both = [&one, &two].map(|a| a.transport_url.clone());
        assert!(!st.retire_older_copies(&two, &both).unwrap());
        assert!(st.install_addon(&three).unwrap());
        assert!(!st.retire_older_copies(&three, &[]).unwrap());
        assert_eq!(st.addons().unwrap().len(), 3);
        // Installing one that is here again is no new address: it only goes back on (R-ADD-9).
        st.remove_addon(&three.transport_url).unwrap();
        st.set_addon_enabled(&one.transport_url, false).unwrap();
        assert!(!st.install_addon(&one).unwrap());
        assert!(st.addons().unwrap().iter().all(|a| a.enabled));
    }

    #[test]
    fn a_reconfigured_addon_replaces_the_old_address_in_place() {
        let st = Store::open_in_memory().unwrap();
        for a in [
            addon("https://c/manifest.json", "cinemeta"),
            addon("https://t/old/manifest.json", "torrentio"),
            addon("https://s/manifest.json", "subs"),
        ] {
            st.upsert_addon(&a).unwrap();
        }
        st.conn.execute("UPDATE addons SET dirty = 0", []).unwrap();
        let new = addon("https://t/new/manifest.json", "torrentio");
        st.upsert_addon(&new).unwrap();
        assert!(st.retire_older_copies(&new, &[]).unwrap());
        let sent = changed(&st).into_iter().filter(|(_, dirty)| *dirty);
        assert_eq!(
            sent.count(),
            1,
            "the others keep their dates, and so what other devices did to them"
        );
        let urls: Vec<_> = st
            .addons()
            .unwrap()
            .into_iter()
            .map(|a| a.transport_url)
            .collect();
        assert_eq!(
            urls,
            [
                "https://c/manifest.json",
                "https://t/new/manifest.json",
                "https://s/manifest.json"
            ]
        );
        assert!(st.addon_was_removed("https://t/old/manifest.json").unwrap());
        // Nothing else shares the id: nothing changes.
        let other = addon("https://o/manifest.json", "other");
        st.upsert_addon(&other).unwrap();
        assert!(!st.retire_older_copies(&other, &[]).unwrap());
        assert_eq!(st.addons().unwrap().len(), 4);
    }
}

/// Device setting saying a stock add-on was offered here. OpenSubtitles keeps the key copies
/// from before this marker already have.
fn default_marker(url: &str) -> &'static str {
    if url == crate::OPENSUBTITLES_URL {
        crate::keys::DEFAULTS_OPENSUBTITLES
    } else {
        crate::keys::DEFAULTS_CINEMETA
    }
}

#[cfg(test)]
mod default_addon_tests {
    use crate::keys::{DEFAULTS_CINEMETA, DEFAULTS_OPENSUBTITLES};
    use crate::{Addon, CINEMETA_URL, OPENSUBTITLES_URL, Store};

    fn addon(url: &str) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({"id": url, "name": url})).unwrap(),
            enabled: true,
        }
    }

    /// The default add-ons are offered until each is settled: one already here, or removed by
    /// the person, is never offered again (and is marked so); asking marks nothing else, so an
    /// offline first launch tries again.
    #[test]
    fn default_addons_are_offered_until_settled() {
        let st = Store::open_in_memory().unwrap();
        let both = [CINEMETA_URL, OPENSUBTITLES_URL];
        assert_eq!(st.pending_default_addons(&[]), both);
        assert_eq!(st.pending_default_addons(&[]), both, "nothing was marked");
        st.upsert_addon(&addon(OPENSUBTITLES_URL)).unwrap();
        st.remove_addon(OPENSUBTITLES_URL).unwrap();
        assert_eq!(st.pending_default_addons(&[]), [CINEMETA_URL]);
        assert_eq!(
            st.setting(DEFAULTS_OPENSUBTITLES).unwrap().as_deref(),
            Some("1")
        );
        assert!(st.pending_default_addons(&[CINEMETA_URL]).is_empty());
        assert_eq!(st.setting(DEFAULTS_CINEMETA).unwrap().as_deref(), Some("1"));
        // Settled for good: removing them all doesn't bring them back.
        assert!(st.pending_default_addons(&[]).is_empty());
    }

    /// Installed by Tutio itself: settled, and dated 0 so the account's choice wins.
    #[test]
    fn a_default_addon_tutio_installed_is_settled() {
        let st = Store::open_in_memory().unwrap();
        st.upsert_addon(&addon(CINEMETA_URL)).unwrap();
        st.settle_default_addon(CINEMETA_URL).unwrap();
        assert_eq!(st.pending_default_addons(&[]), [OPENSUBTITLES_URL]);
    }
}
