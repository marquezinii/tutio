//! The "Install" buttons of add-on pages: `stremio://` links, which Windows opens with Tutio once
//! the person asks for it in Settings › Add-ons (R-ADD-2). Off until then: the links belong to
//! Stremio, and a program that takes them by itself is a nuisance.
//!
//! A link only ever fills in an address on the Add-ons page, for the person to press Install: any
//! page on the web can send one. Which ones count is `tutio_core::addon::install_link`; who may
//! use them, the family lock (never a kids profile). The address may hold a personal key, so it
//! is never written to the log.
//!
//! The switch is what Windows itself says (this person's part of the registry), so it is true
//! even when another program takes the links back. Uninstalling Tutio switches it off
//! (`installer/hooks.nsh`).

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, State};
use tutio_shell::install_link;
use tutio_shell::state::AppState;

type CmdResult<T> = Result<T, String>;

/// What the page hears when a link arrives and it is already open.
const ARRIVED: &str = "addon-link";

/// The last link to arrive, until the page takes it.
static WAITING: Mutex<Option<String>> = Mutex::new(None);

/// Keeps the install link among the arguments a copy of Tutio was started with, if there is one.
pub fn keep(args: impl IntoIterator<Item = String>) -> bool {
    let Some(address) = args.into_iter().find_map(|arg| install_link(&arg)) else {
        return false;
    };
    *WAITING.lock().unwrap() = Some(address);
    true
}

/// Tutio was started again while this copy runs.
pub fn opened_again(app: &AppHandle, args: Vec<String>) {
    if keep(args) {
        let _ = app.emit(ARRIVED, ());
    }
}

/// The address a link asked to install, once. Refused where add-ons can't be changed.
#[tauri::command]
pub fn addon_link_take(state: State<'_, AppState>) -> CmdResult<Option<String>> {
    let waiting = WAITING.lock().unwrap().take();
    if waiting.is_some() {
        state.check_family_lock()?;
    }
    Ok(waiting)
}

/// Whether Windows opens the links with this Tutio.
#[tauri::command]
pub fn addon_links_on() -> bool {
    scheme::is_ours(scheme::KEY, &open_command())
}

#[tauri::command]
pub fn addon_links_set(state: State<'_, AppState>, on: bool) -> CmdResult<()> {
    state.check_family_lock()?;
    let command = open_command();
    let done = if on {
        scheme::take(scheme::KEY, &command)
    } else {
        scheme::give_back(scheme::KEY, &command)
    };
    done.map_err(|e| {
        tracing::warn!(error = %e, on, "could not change who opens install links");
        "unexpected".to_owned()
    })
}

/// How Windows starts Tutio with a link. `installer/hooks.nsh` looks for the same.
fn open_command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" \"%1\"", exe.display())
}

/// Who opens `stremio://` links, in this person's part of the registry.
#[cfg(windows)]
mod scheme {
    use windows_registry::{CURRENT_USER, Key, Result};

    pub const KEY: &str = r"Software\Classes\stremio";
    const COMMAND: &str = r"shell\open\command";
    /// Beside the command: the program's that had the links, given back later. Named in
    /// `installer/hooks.nsh` too.
    pub const BEFORE: &str = "TutioBefore";

    fn command_key(key: &str) -> Result<Key> {
        CURRENT_USER.open(format!(r"{key}\{COMMAND}"))
    }

    pub fn is_ours(key: &str, command: &str) -> bool {
        command_key(key)
            .and_then(|k| k.get_string(""))
            .is_ok_and(|now| now.eq_ignore_ascii_case(command))
    }

    pub fn take(key: &str, command: &str) -> Result<()> {
        if is_ours(key, command) {
            return Ok(());
        }
        let before = command_key(key).and_then(|k| k.get_value("")).ok();
        let root = CURRENT_USER.create(key)?;
        if before.is_none() {
            root.set_string("", "URL:Stremio add-on")?;
        }
        root.set_string("URL Protocol", "")?;
        let opens = root.create(COMMAND)?;
        if let Some(before) = before {
            opens.set_value(BEFORE, &before)?;
        }
        opens.set_string("", command)
    }

    pub fn give_back(key: &str, command: &str) -> Result<()> {
        // Another program took the links since: they are its own to give.
        if !is_ours(key, command) {
            return Ok(());
        }
        let opens = CURRENT_USER.create(format!(r"{key}\{COMMAND}"))?;
        match opens.get_value(BEFORE) {
            Ok(before) => {
                opens.set_value("", &before)?;
                opens.remove_value(BEFORE)
            }
            Err(_) => CURRENT_USER.remove_tree(key),
        }
    }
}

/// Elsewhere the package says which links an app opens.
#[cfg(not(windows))]
mod scheme {
    pub const KEY: &str = "";

    pub fn is_ours(_: &str, _: &str) -> bool {
        false
    }
    pub fn take(_: &str, _: &str) -> Result<(), &'static str> {
        Err("not on this system")
    }
    pub fn give_back(_: &str, _: &str) -> Result<(), &'static str> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|&a| a.to_owned()).collect()
    }

    #[test]
    fn only_an_install_link_is_kept_and_the_last_one_counts() {
        assert!(!keep(args(&[r"C:\Tutio\Tutio.exe"])), "opened as usual");
        assert!(!keep(args(&["Tutio.exe", "--after-update"])));
        assert!(!keep(args(&["Tutio.exe", "stremio:///detail/movie/tt1"])));
        assert_eq!(*WAITING.lock().unwrap(), None);
        for host in ["one.example", "two.example"] {
            let link = format!("stremio://{host}/manifest.json");
            assert!(keep(args(&["Tutio.exe", &link])));
        }
        assert_eq!(
            WAITING.lock().unwrap().take().as_deref(),
            Some("https://two.example/manifest.json")
        );
    }

    /// The real registry, under a key of the test's own (never the one Windows reads).
    #[cfg(windows)]
    mod registry {
        use super::super::scheme::{BEFORE, give_back, is_ours, take};
        use windows_registry::CURRENT_USER;

        const OURS: &str = r#""C:\Users\Ana\AppData\Local\Tutio\Tutio.exe" "%1""#;
        const OTHER: &str = r#""C:\Programs\Stremio\stremio.exe" "%1""#;

        struct Scratch(String);
        impl Scratch {
            fn new(name: &str) -> Self {
                let key = format!(r"Software\Tutio-test-{}-{name}", std::process::id());
                let _ = CURRENT_USER.remove_tree(&key);
                Self(key)
            }
            fn key(&self) -> String {
                format!(r"{}\stremio", self.0)
            }
            fn read(&self, path: &str, name: &str) -> Option<String> {
                let key = CURRENT_USER.open(format!(r"{}{path}", self.key())).ok()?;
                key.get_string(name).ok()
            }
            fn opens(&self) -> Option<String> {
                self.read(r"\shell\open\command", "")
            }
            fn set_opens(&self, command: &str) {
                CURRENT_USER
                    .create(format!(r"{}\shell\open\command", self.key()))
                    .unwrap()
                    .set_string("", command)
                    .unwrap();
            }
        }
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = CURRENT_USER.remove_tree(&self.0);
            }
        }

        #[test]
        fn switched_on_and_off_it_leaves_nothing_behind() {
            let at = Scratch::new("alone");
            assert!(!is_ours(&at.key(), OURS));
            take(&at.key(), OURS).unwrap();
            assert!(is_ours(&at.key(), OURS));
            // What makes it a link Windows opens, and not a kind of file.
            assert_eq!(at.read("", "URL Protocol").as_deref(), Some(""));
            assert_eq!(at.opens().as_deref(), Some(OURS));
            // Another copy of Tutio is another program.
            assert!(!is_ours(&at.key(), &OURS.replace("Local", "Roaming")));
            give_back(&at.key(), OURS).unwrap();
            assert!(CURRENT_USER.open(at.key()).is_err());
            give_back(&at.key(), OURS).unwrap();
        }

        #[test]
        fn the_program_that_had_the_links_gets_them_back() {
            let at = Scratch::new("shared");
            at.set_opens(OTHER);
            take(&at.key(), OURS).unwrap();
            // Switched on twice: Tutio's own command is not "the one before".
            take(&at.key(), OURS).unwrap();
            assert_eq!(at.opens().as_deref(), Some(OURS));
            give_back(&at.key(), OURS).unwrap();
            assert_eq!(at.opens().as_deref(), Some(OTHER));
            assert_eq!(at.read(r"\shell\open\command", BEFORE), None);
        }

        #[test]
        fn links_another_program_took_since_are_left_to_it() {
            let at = Scratch::new("taken");
            take(&at.key(), OURS).unwrap();
            at.set_opens(OTHER);
            assert!(!is_ours(&at.key(), OURS), "the switch shows it");
            give_back(&at.key(), OURS).unwrap();
            assert_eq!(at.opens().as_deref(), Some(OTHER));
        }
    }
}
