//! Key-value settings: per device, except `account.*` keys, which sync.

use rusqlite::OptionalExtension;

use super::{Store, now};
use crate::error::Result;

impl Store {
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        // Here, so the interface, a restored backup and signing out all go through it.
        if key == crate::keys::LANGUAGE {
            self.keep_rating_language(value)?;
        }
        // "Test again", in Settings.
        if key == crate::keys::DECODER && value.is_empty() {
            self.forget_formats()?;
        }
        // Only `account.*` keys travel to the cloud; the rest is per device.
        let account = crate::keys::is_account(key);
        self.conn.execute(
            "INSERT INTO settings (key, value, updated_at, dirty) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value,
               updated_at = CASE WHEN excluded.dirty
                 THEN MAX(excluded.updated_at, settings.updated_at + 1) ELSE 0 END,
               dirty = excluded.dirty",
            rusqlite::params![key, value, if account { now() } else { 0 }, account],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.setting("theme").unwrap(), None);
        s.set_setting("theme", "dark").unwrap();
        s.set_setting("theme", "light").unwrap();
        assert_eq!(s.setting("theme").unwrap().as_deref(), Some("light"));
    }
}
