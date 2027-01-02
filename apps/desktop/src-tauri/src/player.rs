//! libmpv draws video straight into the main window, under the transparent WebView.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use tutio_player::{PlayerEvent, PlayerOptions, default_library_candidates};
use tutio_shell::state::AppState;
use tutio_shell::{BoxFuture, SharedPlayer};

use crate::hdr::{self, Word};

/// The screen's keeper goes first: it holds the player too.
struct Mpv(hdr::Keeper, tutio_player::Player);

impl tutio_shell::Player for Mpv {
    fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()> {
        match name {
            // Not mpv's: what shapes the sound (`tutio_core::sound`'s numbers) and whether a
            // receiver gets Dolby and DTS undecoded. The player builds the filters itself.
            "sound" => self.1.set_sound(serde_json::from_str(value)?),
            "passthrough" => self.1.set_passthrough(value == "yes"),
            // What Decoder AutoTune learned here before.
            "decoder" => self.1.remember_decoding(value),
            // Whether Smart HDR may turn the screen's HDR on; neither: nobody was asked.
            "smart-hdr" => self.0.tell(Word::Wish(match value {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            })),
            // Whether the screen may go to the film's rate.
            "match-rate" => self.0.tell(Word::MatchRate(value == "yes")),
            // Nor this: how much of the film to keep loaded, in the page's words.
            "buffer" => self.1.set_buffer(serde_json::from_str(value)?)?,
            "pause" => {
                self.0.pause_is_theirs();
                self.1.set_property(name, value)?
            }
            _ => self.1.set_property(name, value)?,
        }
        Ok(())
    }

    fn command(&self, args: &[&str]) -> anyhow::Result<()> {
        match args {
            // With what it loaded to play next.
            ["stop"] => {
                self.0.tell(Word::Stopped);
                self.1.stop()?
            }
            ["cycle", "pause"] => {
                self.0.pause_is_theirs();
                self.1.command(args)?
            }
            _ => self.1.command(args)?,
        }
        Ok(())
    }

    fn load(&self, url: &str, start_secs: Option<f64>) -> anyhow::Result<()> {
        self.0.tell(Word::Opening);
        Ok(self.1.load(url, start_secs)?)
    }

    fn load_next(&self, url: &str) -> anyhow::Result<bool> {
        Ok(self.1.load_next(url)?)
    }

    fn drop_next(&self) -> anyhow::Result<()> {
        Ok(self.1.drop_next()?)
    }

    fn let_go(&self) {
        self.0.let_go();
    }

    fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(async move { Ok(self.1.get_property(name)?) })
    }
}

/// Where libmpv-2.dll may be: bundled resources (`lib/`), next to the exe, then the system.
fn library_dirs(app: &AppHandle) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = app.path().resource_dir() {
        dirs.push(dir.join("lib"));
        dirs.push(dir);
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        dirs.push(dir);
    }
    dirs
}

/// The graphics cards of this computer and their drivers, for Decoder AutoTune to know when it is
/// another one. Empty where nobody says.
fn graphics() -> String {
    #[cfg(windows)]
    {
        use windows_registry::LOCAL_MACHINE;
        // Where Windows keeps the display adapters, each in a key of its own ("0000", "0001"...).
        const ADAPTERS: &str =
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        let Ok(adapters) = LOCAL_MACHINE.open(ADAPTERS) else {
            return String::new();
        };
        let mut cards: Vec<String> = adapters
            .keys()
            .into_iter()
            .flatten()
            .filter_map(|name| {
                let card = adapters.open(name).ok()?;
                let driver = card.get_string("DriverVersion").ok()?;
                Some(format!("{} {driver}", card.get_string("DriverDesc").ok()?))
            })
            .collect();
        cards.sort();
        cards.dedup();
        cards.join(", ")
    }
    #[cfg(not(windows))]
    String::new()
}

pub fn create(app: &AppHandle) -> anyhow::Result<SharedPlayer> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| anyhow::anyhow!("main window not found"))?;
    #[cfg(windows)]
    let wid = Some(window.hwnd()?.0 as i64);
    #[cfg(not(windows))]
    let wid = {
        let _ = &window;
        None // Linux embedding (X11 wid / Wayland render API) lands in milestone M7.
    };
    let emitter = app.clone();
    let words = std::sync::mpsc::channel();
    let screens = words.0.clone();
    let player = tutio_player::Player::new(
        &default_library_candidates(&library_dirs(app)),
        PlayerOptions {
            wid,
            config_dir: app.path().app_config_dir().ok().map(|d| d.join("mpv")),
            machine: graphics(),
            ..PlayerOptions::default()
        },
        move |event| match &event {
            PlayerEvent::Tuned { learned } => emitter.state::<AppState>().keep_decoding(learned),
            PlayerEvent::Picture { hdr, shown, fps } => {
                let _ = screens.send(Word::Film {
                    film: *hdr,
                    shown: *shown,
                    fps: *fps,
                });
            }
            _ => {
                let _ = emitter.emit("player", &event);
            }
        },
    )?;
    let keeper = hdr::keep(app.clone(), wid, player.clone(), words);
    Ok(Arc::new(Mpv(keeper, player)))
}

#[cfg(all(test, windows))]
mod tests {
    /// Every Windows has one, a virtual machine's too.
    #[test]
    fn the_graphics_cards_are_named_with_their_drivers() {
        let cards = super::graphics();
        assert!(cards.contains(' ') && cards.contains('.'), "{cards:?}");
    }
}
