//! Every key of the `settings` table, in one place. The texts are stored on devices (and the
//! `account.*` ones on the sync server): renaming one here loses what devices already saved,
//! so the test below pins them.
//!
//! Three kinds of key:
//! - **account** (`account.*`): belong to the household's account and sync to every device;
//! - **device secrets** (`sync.*`, the active profile): this device's sign-in and place; they
//!   never go into backups and leave with the account;
//! - everything else: this device's own preferences, kept in backups. An app may keep a key of
//!   its own (Android's `update.feed`) when nothing else reads it.

/// Settings under this prefix belong to the account and sync; all others stay on the device.
pub const ACCOUNT_PREFIX: &str = "account.";

/// The main profile (its uid), synced so every device agrees. The text says "owner", the
/// project's first word for it: devices and the sync server already store it (ADR 0005).
pub const MAIN_PROFILE: &str = "account.owner";

/// The family lock: `"1"` when only the main profile may change add-ons. Set only on the
/// account's web page (see [`set_on_account_page`]).
pub const FAMILY_LOCK: &str = "account.addons_locked";

/// Prefix of every [`profile_prefs`].
pub const PROFILE_PREFS_PREFIX: &str = "account.prefs.";

/// What the profile with `uid` chose for itself (JSON of `store::prefs`: its language, audio,
/// subtitles and the next episode), the same on every device of the account. The account's web
/// page writes it too.
pub fn profile_prefs(uid: &str) -> String {
    format!("{PROFILE_PREFS_PREFIX}{uid}")
}

/// Prefix of the account's copy of the viewing log (`store::viewing`, R-LIB-14).
pub const VIEWING_PREFIX: &str = "account.viewing.";

/// Prefix of the rows `device` ([`SYNC_DEVICE`]) keeps its log in. Only that device writes what
/// it watched there, so no two ever disagree about a row.
pub fn viewing_rows(device: &str) -> String {
    format!("{VIEWING_PREFIX}{device}.")
}

/// One row of a device's log: a part of a year.
pub fn viewing_row(device: &str, year: i64, part: usize) -> String {
    format!("{VIEWING_PREFIX}{device}.{year}.{part}")
}

/// The year of a [`viewing_row`].
pub fn viewing_year(key: &str) -> Option<i64> {
    let row = key.strip_prefix(VIEWING_PREFIX)?;
    row.split('.').nth(1)?.parse().ok()
}

/// Whether `key` is a part of the viewing log.
pub fn is_viewing(key: &str) -> bool {
    key.starts_with(VIEWING_PREFIX)
}

/// The profile in use on this device (its local id).
pub const ACTIVE_PROFILE: &str = "active_profile";

/// This device's sync bookkeeping: session, server and per-account progress.
pub const SYNC_PREFIX: &str = "sync.";

/// The signed-in session (JSON of `sync::Session`).
pub const SYNC_SESSION: &str = "sync.session";

/// What this device calls itself in the account's viewing log: a random name, made when it
/// first has something to send and forgotten on signing out, so it tells nobody that two
/// accounts were on one device.
pub const SYNC_DEVICE: &str = "sync.device";

/// A self-hosted sync server's address, set in Settings (empty: the official one).
pub const SYNC_URL: &str = "sync.url";

/// A self-hosted sync server's public key.
pub const SYNC_KEY: &str = "sync.key";

/// Where the last pull of `table` stopped for `user` (the server's `synced_at`).
pub fn cursor(user: &str, table: &str) -> String {
    format!("{SYNC_PREFIX}cursor.{user}.{table}")
}

/// Prefix of every [`cursor`].
pub const CURSOR_PREFIX: &str = "sync.cursor.";

/// Set once this device's data joined `user`'s account.
pub fn joined(user: &str) -> String {
    format!("{SYNC_PREFIX}joined.{user}")
}

/// Prefix of every [`joined`].
pub const JOINED_PREFIX: &str = "sync.joined.";

/// Add-ons the account has that this device still has to install, for `user`.
pub fn pending_addons(user: &str) -> String {
    format!("{SYNC_PREFIX}pending_addons.{user}")
}

/// Prefix of every [`pending_addons`].
pub const PENDING_ADDONS_PREFIX: &str = "sync.pending_addons.";

/// Prefix of [`subs_choice`].
pub const SUBS_CHOICE_PREFIX: &str = "subs.choice.";

/// A profile's last subtitles choice. Keyed by this device's profile id, so it means nothing on
/// another device: never in backups, gone with the account.
pub fn subs_choice(profile: i64) -> String {
    format!("{SUBS_CHOICE_PREFIX}{profile}")
}

/// Prefix of [`pin_tries`].
pub const PIN_TRIES_PREFIX: &str = "pin_tries.";

/// Wrong PINs typed for a profile on this device and the pause they started (JSON of
/// `store::PinTries`). Keyed by the local profile id; a device secret, so the interface can't
/// read or clear it, and it never syncs or goes into a backup.
pub fn pin_tries(profile: i64) -> String {
    format!("{PIN_TRIES_PREFIX}{profile}")
}

/// The codes of Trakt and SIMKL being typed on their sites (`store::trackers`, R-TRK-1), which
/// outlive the app until they run out: Android may close it while the browser is in front.
pub const TRACKER_CODES: &str = "trackers.codes";

/// The interface's look-and-feel preferences (JSON, written by the interface). The core reads
/// one field: `localizedArt`, the "Titles and posters in your language" switch a kids profile
/// needs (`kids::tmdb_switch_on`).
pub const UI: &str = "ui";

/// The player's preferences that belong to this device (JSON). The person's are in
/// [`profile_prefs`]; `store::prefs` puts both together.
pub const PLAYER: &str = "player";

/// What Decoder AutoTune learned of this computer (JSON, `tutio-player`'s `tune.rs`): how each kind of
/// film is best decoded and drawn here. It says nothing of any other, so it stays out of backups.
/// Emptied by Settings › Video and sound, everything is tried again.
pub const DECODER: &str = "decoder";

/// This device's language: the one of whoever chose none of their own ([`profile_prefs`]).
pub const LANGUAGE: &str = "language";

/// The system language the interface last put in [`LANGUAGE`] by itself. While the two agree,
/// nobody set the device's language and it goes on following the system's (written by the
/// interface, R-SET-1).
pub const LANGUAGE_SYSTEM: &str = "language.system";

pub const LANGUAGE_RATING_PREFIX: &str = "language.rating.";

/// The device's language from before it first changed under a kids profile, keyed by its uid:
/// whose country rates its titles while it chose none, so following the system's (R-SET-1) never
/// moves their rating (R-PROF-10). The core's alone: the interface can't read or set it.
pub fn language_rating(uid: &str) -> String {
    format!("{LANGUAGE_RATING_PREFIX}{uid}")
}

/// The rows hidden from Home on this device (JSON, written by the interface), each by its
/// add-on's whole address, personal key included: it leaves with the account.
pub const HOME: &str = "home";

/// Set once the welcome screen was answered on this device (written by the interface).
pub const WELCOME_DONE: &str = "welcome_done";

/// Set once Cinemeta, a default add-on, was offered on this device (installed or not by now).
pub const DEFAULTS_CINEMETA: &str = "defaults.cinemeta";

/// Set once OpenSubtitles, a default add-on, was offered on this device.
pub const DEFAULTS_OPENSUBTITLES: &str = "defaults.opensubtitles";

/// The community's skip times in the player (the core's `skip` module): AniSkip's for anime and,
/// since December 2026, IntroDB's for films and series. `"0"` turns both off; on when unset. A
/// preference of this device, written by Settings › Playback.
pub const ANISKIP: &str = "skip.aniskip";

/// Discord's "Watching" on this computer (`presence`): `"1"` is on; off when unset. A
/// preference of this device, written by Settings › Playback on the desktop. It stays out of
/// backups: a restore on another computer must not switch it on by itself (C-8).
pub const DISCORD_PRESENCE: &str = "discord.presence";

/// Whether `key` belongs to the account (and syncs).
pub fn is_account(key: &str) -> bool {
    key.starts_with(ACCOUNT_PREFIX)
}

/// Account settings that only the account's web page (app.tutio.online/account) writes, like a
/// profile's PIN and kids mark: devices read them from the account and never write, send or
/// restore them, so no device (this version or an older one) can undo the page's choice.
pub fn set_on_account_page(key: &str) -> bool {
    key == FAMILY_LOCK
}

/// Settings that belong to this device's sign-in and limits: the interface can't read or set
/// them, and they never go into backups.
pub fn is_device_secret(key: &str) -> bool {
    key.starts_with(SYNC_PREFIX)
        || key == ACTIVE_PROFILE
        || key.starts_with(PIN_TRIES_PREFIX)
        || key.starts_with(LANGUAGE_RATING_PREFIX)
        || key == TRACKER_CODES
}

/// Whether a setting goes into a backup file and comes back from one. Not this device's
/// sign-in, not choices keyed by its local profile ids (`subs.choice.<id>` would name other
/// people elsewhere), and not the main profile: it names a profile uid, and backups carry no
/// uids, so restoring it would point at nobody and hand the main profile to the first one. Nor
/// what only the account's page sets: an old backup would turn the family lock back. Nor a
/// profile's preferences by its uid: they go inside the profile (`ProfileData::prefs`). Nor
/// Discord's switch: nothing goes out to another service unless asked for on that device. Nor
/// the viewing log, which goes inside each profile too (`ProfileData::viewing`). Nor what this
/// device's system said its language was: taken for another device's, a restored language would be
/// dropped at the next start. Nor that the guide was gone through: each device's own (R-SET-5), and a
/// restore cut short in the middle of the guide must find it open again. Nor how this computer best
/// decodes films.
pub fn travels_in_backup(key: &str) -> bool {
    !is_device_secret(key)
        && !key.starts_with(SUBS_CHOICE_PREFIX)
        && key != MAIN_PROFILE
        && !key.starts_with(PROFILE_PREFS_PREFIX)
        && !set_on_account_page(key)
        && !is_viewing(key)
        && key != DISCORD_PRESENCE
        && key != LANGUAGE_SYSTEM
        && key != WELCOME_DONE
        && key != DECODER
}

/// Whether a backup's setting is restored here: only what travels in backups
/// ([`travels_in_backup`]), and account-wide ones only when the main profile (`main`)
/// restores it, as when set by hand.
pub fn restored_from_backup(key: &str, main: bool) -> bool {
    travels_in_backup(key) && (main || !is_account(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Devices and the sync server already hold these texts.
    #[test]
    fn texts_stay_what_devices_already_store() {
        assert_eq!(ACCOUNT_PREFIX, "account.");
        assert_eq!(MAIN_PROFILE, "account.owner");
        assert_eq!(FAMILY_LOCK, "account.addons_locked");
        assert_eq!(profile_prefs("u"), "account.prefs.u");
        assert!(profile_prefs("u").starts_with(PROFILE_PREFS_PREFIX));
        // The server's key has room for 64 characters, a profile's uid included.
        assert!(profile_prefs(&"f".repeat(32)).len() <= 64);
        let viewed = viewing_row("0a1b2c3d", 2027, 12);
        assert_eq!(viewed, "account.viewing.0a1b2c3d.2027.12");
        assert!(viewed.starts_with(&viewing_rows("0a1b2c3d")) && viewed.len() <= 64);
        assert_eq!(viewing_year(&viewed), Some(2027));
        assert_eq!(viewing_year("account.viewing.x"), None);
        assert!(is_account(&viewed) && is_viewing(&viewed) && !is_viewing(MAIN_PROFILE));
        assert_eq!(SYNC_DEVICE, "sync.device");
        assert!(is_device_secret(SYNC_DEVICE));
        assert_eq!(ACTIVE_PROFILE, "active_profile");
        assert_eq!(SYNC_SESSION, "sync.session");
        assert_eq!(SYNC_URL, "sync.url");
        assert_eq!(SYNC_KEY, "sync.key");
        assert_eq!(cursor("u", "library"), "sync.cursor.u.library");
        assert_eq!(joined("u"), "sync.joined.u");
        assert_eq!(pending_addons("u"), "sync.pending_addons.u");
        assert_eq!(subs_choice(3), "subs.choice.3");
        assert_eq!(pin_tries(3), "pin_tries.3");
        assert_eq!(PLAYER, "player");
        assert_eq!(DECODER, "decoder");
        assert_eq!(UI, "ui");
        assert_eq!(LANGUAGE, "language");
        assert_eq!(LANGUAGE_SYSTEM, "language.system");
        let rating = language_rating("abc");
        assert_eq!(rating, "language.rating.abc");
        assert!(is_device_secret(&rating) && !travels_in_backup(&rating));
        assert!(
            !travels_in_backup(LANGUAGE_SYSTEM),
            "what this device's system said"
        );
        assert_eq!(HOME, "home");
        assert_eq!(WELCOME_DONE, "welcome_done");
        assert_eq!(DEFAULTS_CINEMETA, "defaults.cinemeta");
        assert_eq!(DEFAULTS_OPENSUBTITLES, "defaults.opensubtitles");
        assert_eq!(ANISKIP, "skip.aniskip");
        assert_eq!(DISCORD_PRESENCE, "discord.presence");
        assert!(cursor("u", "x").starts_with(CURSOR_PREFIX));
        assert!(joined("u").starts_with(JOINED_PREFIX));
        assert!(pending_addons("u").starts_with(PENDING_ADDONS_PREFIX));
        assert!(is_account(MAIN_PROFILE) && is_account(FAMILY_LOCK));
        // The family lock is the account page's; the main profile is still chosen in the app.
        assert!(set_on_account_page(FAMILY_LOCK) && !set_on_account_page(MAIN_PROFILE));
        // Wrong PINs stay on the device and out of the interface's reach (see `store::pin`).
        assert!(is_device_secret(&pin_tries(3)) && !travels_in_backup(&pin_tries(3)));
        assert_eq!(TRACKER_CODES, "trackers.codes");
        assert!(is_device_secret(TRACKER_CODES) && !travels_in_backup(TRACKER_CODES));
    }

    /// Settings tied to this device's sign-in never go into backups or sync.
    #[test]
    fn device_secrets_are_the_sign_in_and_the_active_profile() {
        for key in [SYNC_SESSION, "sync.cloud", SYNC_PREFIX, ACTIVE_PROFILE] {
            assert!(is_device_secret(key), "{key}");
        }
        for key in [
            MAIN_PROFILE,
            PLAYER,
            "home",
            "ui.lang",
            "update.feed",
            "syncx",
            "account.owner",
            "active_profile_x",
            "async.x",
        ] {
            assert!(!is_device_secret(key), "{key}");
        }
    }

    #[test]
    fn backups_carry_preferences_but_not_sign_in_profile_ids_or_the_main_profile() {
        for key in [PLAYER, LANGUAGE, HOME, DEFAULTS_CINEMETA, ANISKIP] {
            assert!(travels_in_backup(key), "{key}");
        }
        for key in [
            SYNC_SESSION,
            ACTIVE_PROFILE,
            MAIN_PROFILE,
            FAMILY_LOCK,
            &profile_prefs("u"),
            &subs_choice(2),
            DISCORD_PRESENCE,
            WELCOME_DONE,
            DECODER,
            &viewing_row("0a1b2c3d", 2027, 0),
        ] {
            assert!(!travels_in_backup(key), "{key}");
        }
    }

    /// What a restored backup may set on this device.
    #[test]
    fn a_backup_restores_only_what_belongs_to_whoever_restores_it() {
        for key in ["player", "home", "ui.lang", "update.feed"] {
            assert!(restored_from_backup(key, false), "{key}");
            assert!(restored_from_backup(key, true), "{key}");
        }
        // The family lock is the account page's alone: no backup turns it back (R-ADD-4).
        assert!(!restored_from_backup("account.addons_locked", false));
        assert!(!restored_from_backup("account.addons_locked", true));
        // Never this device's sign-in, its active profile, choices keyed by another device's
        // profile ids, or the main profile: it names a uid the file doesn't carry, and once
        // handed the main profile to whoever came first in the list.
        for key in [
            "sync.session",
            "sync.cloud",
            "active_profile",
            "subs.choice.3",
            "account.owner",
            "account.prefs.u",
            // Older files carry it.
            "welcome_done",
            // Written by a version from before the log, which copied every account setting.
            "account.viewing.0a1b2c3d.2027.0",
        ] {
            assert!(!restored_from_backup(key, true), "{key}");
            assert!(!restored_from_backup(key, false), "{key}");
        }
    }
}
