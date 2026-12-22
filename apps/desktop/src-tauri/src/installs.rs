//! What became of the installs Tutio started, and what that means for this run. The installer
//! works with Tutio closed and tells nobody how it went, so everything is read from what it
//! leaves behind: this app's version, the uninstaller's (the installer writes it right after the
//! last file it copies), and whether the installer's copy in %TEMP% is still running.
//!
//! Notes in `<cache>/updates`:
//! - `attempt.json`: written right before the installer starts; still there on the next run
//!   with an older version means the install didn't go through. After [`MAX_ATTEMPTS`] of the
//!   same version Tutio stops trying by itself (Settings offers "Restart and update").
//! - `waiting.json`: how many times Tutio opened with a package ready that never got its
//!   chance: the run before ended with Windows, or was killed. The next close is that chance;
//!   for somebody whose Tutio never sees one, [`LAUNCHES_WAITED`] later it installs as Tutio
//!   opens, before the window (it takes several seconds, so not the first time).
//! - `reopen`: Tutio was opened while the installer works. That copy only leaves this note and
//!   ends, so the installer can replace its files, and the installer opens the new version when
//!   it is done (`installer/hooks.nsh`).

use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

pub const ATTEMPT_FILE: &str = "attempt.json";
pub const WAITING_FILE: &str = "waiting.json";
/// Named in `installer/hooks.nsh` too.
pub const REOPEN_FILE: &str = "reopen";

/// What the installer starts Tutio with, by itself or from its hooks: it is ending, so this copy
/// opens whatever its notes say (else half an update would install itself over and over, and
/// Tutio never open). Named in `installer/hooks.nsh` too.
pub const AFTER_UPDATE: &str = "--after-update";

/// Quiet installs of one version that didn't go through before Tutio stops starting the
/// installer by itself at every close (an antivirus or a locked file that keeps it failing).
const MAX_ATTEMPTS: u32 = 3;
/// Launches with a package ready that go by, waiting for Tutio to close, before it installs as
/// Tutio opens.
const LAUNCHES_WAITED: u32 = 1;
/// An installer still running this long after it started is stuck, and stops nobody.
const INSTALL_GRACE_SECS: i64 = 180;
/// Starts of the installer this close together are tries of the same close: counted once.
const SAME_TRY_SECS: i64 = 30;
/// The plugin's installer copies in %TEMP% are swept once this old (one may still be running).
pub const TEMP_MIN_AGE: Duration = Duration::from_secs(10 * 60);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Attempt {
    pub version: String,
    count: u32,
    /// Unix seconds of the last start (0 in notes from older builds).
    #[serde(default)]
    at: i64,
}

#[derive(Serialize, Deserialize, Debug, Default, PartialEq)]
struct Waiting {
    launches: u32,
}

/// What became of the install an earlier run started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LastInstall {
    /// This is that version, or a newer one installed some other way since.
    Done,
    /// The installer is at work right now.
    Running,
    /// Half of that version: the installer never got to the end (Windows shut down on it), or
    /// it did but left this old Tutio.exe in place (it skips a file it can't replace).
    CutShort,
    Failed,
}

/// What this run of Tutio does before its window opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Launch {
    Open,
    /// The installer is replacing Tutio's files: end now, and open when it is done.
    MakeRoom,
    /// Install what is ready first; the installer opens the new version.
    Install,
}

/// The launch rule. `last`: the install an earlier run started, if any; `ready`: the version
/// waiting on disk; `launches`: with this one, how many found it waiting.
pub fn at_launch(
    last: Option<LastInstall>,
    attempt: Option<&Attempt>,
    ready: Option<&str>,
    launches: u32,
) -> Launch {
    if last == Some(LastInstall::Running) {
        return Launch::MakeRoom;
    }
    let Some(ready) = ready else {
        return Launch::Open;
    };
    let tried = attempt.filter(|a| a.version == ready);
    let now = match last {
        // Films may not even play: repaired first.
        Some(LastInstall::CutShort) => !gave_up(tried, ready),
        // Once per version: after an install that failed, the next close tries again.
        _ => tried.is_none() && launches > LAUNCHES_WAITED,
    };
    if now { Launch::Install } else { Launch::Open }
}

/// What became of `attempt`, for this app at version `current`. `uninstaller`: the version of
/// the uninstaller beside it (`None`: not installed by the installer, or unknown); `running`:
/// that installer is at work.
pub fn last_install(
    attempt: &Attempt,
    current: &str,
    uninstaller: Option<&str>,
    running: bool,
    now: i64,
) -> LastInstall {
    let version = |v: &str| semver::Version::parse(v).ok();
    let (replaced, copied) = match (version(&attempt.version), version(current)) {
        // A newer one than tried was installed some other way.
        (Some(tried), Some(current)) if current > tried => return LastInstall::Done,
        (Some(tried), Some(current)) => (
            current == tried,
            uninstaller.and_then(version).map(|u| u >= tried),
        ),
        // A note nobody can read is no failure to report.
        (None, _) => return LastInstall::Done,
        (Some(_), None) => (attempt.version == current, None),
    };
    if replaced && copied != Some(false) {
        LastInstall::Done
    } else if running && started_recently(attempt, now) {
        LastInstall::Running
    } else if replaced || copied == Some(true) {
        LastInstall::CutShort
    } else {
        LastInstall::Failed
    }
}

fn started_recently(attempt: &Attempt, now: i64) -> bool {
    (0..INSTALL_GRACE_SECS).contains(&now.saturating_sub(attempt.at))
}

/// Quiet installs of `version` kept failing: it waits for the person's "Restart and update".
pub fn gave_up(attempt: Option<&Attempt>, version: &str) -> bool {
    attempt.is_some_and(|a| a.version == version && a.count >= MAX_ATTEMPTS)
}

/// The installer of `version` is at work: no second one on top of it.
pub fn installing(attempt: Option<&Attempt>, version: &str, running: bool, now: i64) -> bool {
    running && attempt.is_some_and(|a| a.version == version && started_recently(a, now))
}

/// Counts installs started for `version` (synchronous: the process may end right after).
/// `closing`: Tutio is closing and starts the installer again when it couldn't, a moment later;
/// those are one try.
pub fn note_attempt(dir: &Path, version: &str, now: i64, closing: bool) {
    let (count, at) = read::<Attempt>(&dir.join(ATTEMPT_FILE))
        .filter(|a| a.version == version)
        .map_or((0, i64::MIN), |a| (a.count, a.at));
    let same_try = closing && count > 0 && (0..SAME_TRY_SECS).contains(&now.saturating_sub(at));
    let attempt = Attempt {
        version: version.to_owned(),
        count: count.saturating_add(u32::from(!same_try)),
        at: now,
    };
    write(dir, ATTEMPT_FILE, &attempt);
    // It got its chance.
    let _ = std::fs::remove_file(dir.join(WAITING_FILE));
}

/// The note of the last install started (synchronous: also read as the process ends).
pub fn read_attempt(dir: &Path) -> Option<Attempt> {
    read(&dir.join(ATTEMPT_FILE))
}

/// One more launch found a package waiting; returns how many did.
pub fn note_waiting(dir: &Path) -> u32 {
    let before = read::<Waiting>(&dir.join(WAITING_FILE)).unwrap_or_default();
    let launches = before.launches.saturating_add(1);
    write(dir, WAITING_FILE, &Waiting { launches });
    launches
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write(dir: &Path, name: &str, note: &impl Serialize) {
    if let Ok(json) = serde_json::to_vec(note) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(name), json);
    }
}

/// Clears `dir` after an update went in: everything but what is there of a release newer than
/// `current` (its download had started when this one installed).
pub fn clean_after_install(dir: &Path, current: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let current = semver::Version::parse(current).ok();
    for path in entries.flatten().map(|e| e.path()) {
        let newer = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("tutio-"))
            .and_then(|n| n.strip_suffix(".part").or(n.strip_suffix(".part.sig")))
            .and_then(|v| semver::Version::parse(v).ok())
            .is_some_and(|v| current.as_ref().is_some_and(|c| v > *c));
        if !newer {
            let _ = std::fs::remove_file(path);
        }
    }
    // Only when nothing stayed.
    let _ = std::fs::remove_dir(dir);
}

/// The version of a folder tauri-plugin-updater makes in %TEMP% for the installer it runs
/// (`<app>-<version>-updater-<random>`).
fn installer_folder_version<'a>(name: &'a str, app: &str) -> Option<&'a str> {
    let (version, _) = name
        .strip_prefix(app)?
        .strip_prefix('-')?
        .rsplit_once("-updater-")?;
    semver::Version::parse(version).is_ok().then_some(version)
}

/// Whether the installer of `version` the plugin started from `temp` is still running: Windows
/// lets nobody write to a program that runs.
pub fn installer_running(temp: &Path, app: &str, version: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return false;
    };
    let exe = format!("{app}-{version}-installer.exe");
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| installer_folder_version(n, app))
                == Some(version)
        })
        .any(|e| {
            let opened = std::fs::OpenOptions::new()
                .write(true)
                .open(e.path().join(&exe));
            opened.is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        })
}

/// The version of the uninstaller in `dir`, the folder Tutio is installed in. The installer
/// writes it right after the last file it copies, so it tells whether they all got there. (The
/// version Windows lists for Tutio is no such sign: an entry was found that still named the
/// first version ever installed, several good updates later.)
pub fn uninstaller_version(dir: &Path) -> Option<String> {
    // Read as a plain file: Windows' own version calls keep it from being replaced meanwhile.
    file_version(&std::fs::read(dir.join("uninstall.exe")).ok()?)
}

/// The `FileVersion` text in a program's version resource: UTF-16, the name, its NUL, zeros up
/// to a multiple of four bytes, the value, its NUL.
fn file_version(exe: &[u8]) -> Option<String> {
    let name: Vec<u8> = "FileVersion\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let at = exe.windows(name.len()).position(|w| w == name)? + name.len();
    let value: Vec<u16> = exe[at..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&unit| u16::from_le_bytes(unit))
        .skip_while(|&c| c == 0)
        .take_while(|&c| c != 0)
        // Longer than any version: this is something else.
        .take(64)
        .collect();
    String::from_utf16(&value).ok().filter(|v| !v.is_empty())
}

/// Removes the installer copies tauri-plugin-updater leaves in `temp`
/// (`<app>-<version>-updater-<random>`, about 45 MB each), once older than `min_age`. Only
/// folders named exactly so: nothing else in %TEMP% is touched. Returns how many went.
pub fn sweep_installer_copies(temp: &Path, app: &str, min_age: Duration, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return 0;
    };
    let mut swept = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if installer_folder_version(name, app).is_none() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        // Not through a link, and not one an installer may still be running from.
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let old_enough = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age >= min_age);
        if old_enough && std::fs::remove_dir_all(entry.path()).is_ok() {
            swept += 1;
        }
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tutio-desk-inst-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    fn attempt(version: &str, count: u32, at: i64) -> Attempt {
        Attempt {
            version: version.into(),
            count,
            at,
        }
    }

    const NOW: i64 = 1_000_000;
    const HOUR: i64 = 3600;

    /// With nothing more to go by than the versions, as every run before this rule had.
    fn last(attempt: &Attempt, current: &str) -> LastInstall {
        last_install(attempt, current, None, false, NOW)
    }

    #[test]
    fn attempts_count_per_version_and_note_when() {
        let dir = temp("attempts");
        note_attempt(&dir, "1.2.2026", 100, true);
        note_attempt(&dir, "1.2.2026", 200, true);
        assert_eq!(read_attempt(&dir), Some(attempt("1.2.2026", 2, 200)));
        // The installer couldn't start and is tried again a moment later, in the same close.
        note_attempt(&dir, "1.2.2026", 203, true);
        note_attempt(&dir, "1.2.2026", 206, true);
        assert_eq!(read_attempt(&dir), Some(attempt("1.2.2026", 2, 206)));
        // Started as Tutio opens it counts every time: half an update that the installer can't
        // finish comes back in seconds, and would never have been given up.
        note_attempt(&dir, "1.2.2026", 213, false);
        assert_eq!(read_attempt(&dir), Some(attempt("1.2.2026", 3, 213)));
        note_attempt(&dir, "1.3.2026", 210, true);
        assert_eq!(read_attempt(&dir), Some(attempt("1.3.2026", 1, 210)));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn notes_from_older_builds_still_read() {
        let a: Attempt = serde_json::from_str(r#"{"version":"1.2.2026","count":1}"#).unwrap();
        assert_eq!(a, attempt("1.2.2026", 1, 0));
    }

    #[test]
    fn the_last_install_went_through_when_this_build_is_as_new_or_newer() {
        let tried = attempt("1.200.2026", 1, NOW - HOUR);
        assert_eq!(last(&tried, "1.200.2026"), LastInstall::Done);
        // Installed by hand from tutio.online meanwhile: no "didn't install" for that.
        assert_eq!(last(&tried, "1.250.2026"), LastInstall::Done);
        assert_eq!(last(&tried, "1.100.2026"), LastInstall::Failed);
        // Builds compare as numbers, not as text.
        let tried = attempt("1.99.2026", 1, NOW - HOUR);
        assert_eq!(last(&tried, "1.100.2026"), LastInstall::Done);
        // A note nobody can read is no failure.
        let junk = attempt("not a version", 1, NOW - HOUR);
        assert_eq!(last(&junk, "1.100.2026"), LastInstall::Done);
    }

    #[test]
    fn an_installer_at_work_is_neither_done_nor_failed() {
        let running = |at: i64, current: &str, uninstaller: Option<&str>| {
            last_install(
                &attempt("1.200.2026", 1, at),
                current,
                uninstaller,
                true,
                NOW,
            )
        };
        let old = Some("1.100.2026");
        assert_eq!(running(NOW - 30, "1.100.2026", old), LastInstall::Running);
        // Tutio.exe is replaced already, the rest is not.
        assert_eq!(running(NOW - 30, "1.200.2026", old), LastInstall::Running);
        // Its last act, opening the new Tutio: everything is in place.
        let new = Some("1.200.2026");
        assert_eq!(running(NOW - 30, "1.200.2026", new), LastInstall::Done);
        // Stuck for minutes: it stops nobody.
        let stuck = NOW - INSTALL_GRACE_SECS;
        assert_eq!(running(stuck, "1.100.2026", old), LastInstall::Failed);
        // A damaged note can't overflow the arithmetic, a clock put back doesn't make an old
        // attempt look fresh.
        assert_eq!(running(i64::MIN, "1.100.2026", old), LastInstall::Failed);
        assert_eq!(running(NOW + HOUR, "1.100.2026", old), LastInstall::Failed);
        // Not running any more, however recent: it failed.
        let tried = attempt("1.200.2026", 1, NOW - 5);
        assert_eq!(last(&tried, "1.100.2026"), LastInstall::Failed);
    }

    /// Windows shut down on the installer: Tutio.exe is new, libmpv may be half written, and
    /// the uninstaller (written after them) is still the old one.
    #[test]
    fn an_install_cut_short_is_noticed() {
        let tried = attempt("1.200.2026", 1, NOW - HOUR);
        let last = |current, uninstaller| last_install(&tried, current, uninstaller, false, NOW);
        let old = Some("1.100.2026");
        assert_eq!(last("1.200.2026", old), LastInstall::CutShort);
        assert_eq!(last("1.200.2026", Some("1.200.2026")), LastInstall::Done);
        // A copy the installer didn't put there, or a version nobody can read: no way to tell.
        assert_eq!(last("1.200.2026", None), LastInstall::Done);
        assert_eq!(last("1.200.2026", Some("?")), LastInstall::Done);
        // A newer one than the one tried: it came some other way.
        assert_eq!(last("1.300.2026", old), LastInstall::Done);
        // The other half: everything is new but this Tutio.exe, which the installer had to skip.
        assert_eq!(
            last("1.100.2026", Some("1.200.2026")),
            LastInstall::CutShort
        );
        assert_eq!(
            last("1.100.2026", old),
            LastInstall::Failed,
            "nothing changed"
        );
        assert_eq!(last("1.100.2026", None), LastInstall::Failed);
    }

    #[test]
    fn quiet_installs_stop_after_a_few_failures_of_the_same_version() {
        let v = "1.200.2026";
        assert!(!gave_up(None, v));
        assert!(!gave_up(Some(&attempt(v, MAX_ATTEMPTS - 1, 0)), v));
        assert!(gave_up(Some(&attempt(v, MAX_ATTEMPTS, 0)), v));
        // A newer release starts its own count.
        assert!(!gave_up(Some(&attempt(v, MAX_ATTEMPTS, 0)), "1.300.2026"));
    }

    #[test]
    fn no_second_installer_on_top_of_one_at_work() {
        let v = "1.200.2026";
        let tried = attempt(v, 1, NOW - 10);
        assert!(installing(Some(&tried), v, true, NOW));
        assert!(!installing(Some(&tried), v, false, NOW), "it ended");
        assert!(!installing(None, v, true, NOW));
        let stuck = attempt(v, 1, NOW - INSTALL_GRACE_SECS);
        assert!(!installing(Some(&stuck), v, true, NOW));
    }

    #[test]
    fn a_launch_during_the_install_makes_room_for_it() {
        let tried = attempt("1.200.2026", 1, NOW);
        let running = Some(LastInstall::Running);
        for ready in [None, Some("1.200.2026")] {
            let got = at_launch(running, Some(&tried), ready, 5);
            assert_eq!(got, Launch::MakeRoom);
        }
    }

    #[test]
    fn a_package_that_missed_its_chance_waits_for_one_close_then_installs_first() {
        let ready = Some("1.200.2026");
        assert_eq!(at_launch(None, None, None, 9), Launch::Open);
        assert_eq!(at_launch(None, None, ready, 1), Launch::Open);
        assert_eq!(at_launch(None, None, ready, 2), Launch::Install);
        // The attempt was another version's: this one never had any.
        let older = attempt("1.150.2026", 3, 0);
        let failed = Some(LastInstall::Failed);
        assert_eq!(at_launch(failed, Some(&older), ready, 2), Launch::Install);
        // Never twice: a launch that keeps installing would be a loop.
        let tried = attempt("1.200.2026", 1, 0);
        assert_eq!(at_launch(failed, Some(&tried), ready, 9), Launch::Open);
    }

    #[test]
    fn a_half_installed_tutio_is_repaired_first_and_not_for_ever() {
        let (v, cut) = ("1.200.2026", Some(LastInstall::CutShort));
        let at = |count| at_launch(cut, Some(&attempt(v, count, 0)), Some(v), 0);
        assert_eq!(at(1), Launch::Install);
        assert_eq!(at(MAX_ATTEMPTS), Launch::Open);
        // Its package is gone: nothing to repair with.
        let tried = attempt(v, 1, 0);
        assert_eq!(at_launch(cut, Some(&tried), None, 0), Launch::Open);
    }

    #[test]
    fn launches_that_found_a_package_are_counted_until_it_gets_its_chance() {
        let dir = temp("waiting");
        assert_eq!(note_waiting(&dir), 1);
        // A newer release may take the package's place meanwhile: the wait goes on.
        assert_eq!(note_waiting(&dir), 2);
        note_attempt(&dir, "1.2.2026", 100, true);
        assert_eq!(note_waiting(&dir), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_newer_download_outlives_the_install_of_the_one_before() {
        let dir = temp("clean");
        std::fs::create_dir_all(&dir).unwrap();
        let old = [
            "tutio-1.99.2026.part",
            "tutio-1.200.2026.pkg",
            ATTEMPT_FILE,
            "release.json",
            REOPEN_FILE,
        ];
        let new = ["tutio-1.201.2026.part", "tutio-1.201.2026.part.sig"];
        for name in old.iter().chain(&new) {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        clean_after_install(&dir, "1.200.2026");
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, new);
        clean_after_install(&dir, "1.201.2026");
        assert!(!dir.exists(), "nothing left: the folder goes too");
    }

    /// The real thing: a program copied where the plugin puts the installer, running and not.
    #[cfg(windows)]
    #[test]
    fn a_running_installer_is_told_from_one_that_ended() {
        let root = temp("running");
        let (app, version) = ("Tutio", "1.200.2026");
        assert!(!installer_running(&root, app, version), "no folder at all");
        let dir = root.join("Tutio-1.200.2026-updater-AbC123");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(
            !installer_running(&root, app, version),
            "no installer in it"
        );
        let exe = dir.join("Tutio-1.200.2026-installer.exe");
        let ping = Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\PING.EXE");
        std::fs::copy(ping, &exe).unwrap();
        assert!(!installer_running(&root, app, version), "it isn't running");
        let mut child = std::process::Command::new(&exe)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert!(installer_running(&root, app, version));
        assert!(!installer_running(&root, app, "1.201.2026"), "another's");
        child.kill().unwrap();
        child.wait().unwrap();
        // Windows lets go of the file a moment after the process ends.
        let ended = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            !installer_running(&root, app, version)
        });
        assert!(ended);
        std::fs::remove_dir_all(root).ok();
    }

    /// The bytes around the version as the installer writes them, padding included.
    #[test]
    fn the_uninstaller_says_which_version_it_came_with() {
        let utf16 =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let exe = |version: &str| {
            let mut bytes = b"MZ, the program itself.".to_vec();
            bytes.extend(utf16("6\u{b}\u{1}FileVersion\0\0"));
            bytes.extend(utf16(version));
            bytes.extend(utf16("\0\0p&\u{1}LegalCopyright\0"));
            bytes
        };
        assert_eq!(
            file_version(&exe("1.200.2026")).as_deref(),
            Some("1.200.2026")
        );
        assert_eq!(file_version(b"no version here"), None);
        assert_eq!(file_version(&utf16("FileVersion\0")), None, "cut off");

        let dir = temp("uninstaller");
        assert_eq!(uninstaller_version(&dir), None, "a build nobody installed");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("uninstall.exe"), exe("1.1035063.2026")).unwrap();
        assert_eq!(uninstaller_version(&dir).as_deref(), Some("1.1035063.2026"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn only_the_plugins_old_installer_copies_are_swept() {
        let root = temp("sweep");
        let ours = root.join("Tutio-1.200.2026-updater-AbC123");
        let fresh = root.join("Tutio-1.201.2026-updater-XyZ789");
        let others = [
            root.join("Tutio-notes"),
            root.join("Other-1.0.0-updater-abc"),
            root.join("Tutio-x.y-updater-abc"),
            root.join("tutio-desk-upd-sweep"),
        ];
        std::fs::create_dir_all(&ours).unwrap();
        std::fs::write(ours.join("Tutio-1.200.2026-installer.exe"), b"MZ").unwrap();
        for dir in &others {
            std::fs::create_dir_all(dir).unwrap();
        }
        // A file with the right name is not a folder the plugin made.
        std::fs::write(root.join("Tutio-1.0.0-updater-file"), b"x").unwrap();
        let later = SystemTime::now() + Duration::from_secs(3600);
        std::fs::create_dir_all(&fresh).unwrap();

        // Everything here is new: nothing is old enough yet.
        assert_eq!(
            sweep_installer_copies(&root, "Tutio", TEMP_MIN_AGE, SystemTime::now()),
            0
        );
        assert!(ours.exists() && fresh.exists());

        assert_eq!(
            sweep_installer_copies(&root, "Tutio", TEMP_MIN_AGE, later),
            2
        );
        assert!(!ours.exists() && !fresh.exists());
        for dir in &others {
            assert!(dir.exists(), "{} was removed", dir.display());
        }
        assert!(root.join("Tutio-1.0.0-updater-file").exists());
        std::fs::remove_dir_all(root).ok();
    }
}
