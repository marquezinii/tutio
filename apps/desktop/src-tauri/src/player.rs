//! libmpv draws video straight into the main window, under the transparent WebView.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use tutio_player::{PlayerEvent, PlayerOptions, default_library_candidates};
use tutio_shell::state::AppState;
use tutio_shell::{BoxFuture, SharedPlayer};

struct Mpv(tutio_player::Player);

impl tutio_shell::Player for Mpv {
    fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()> {
        match name {
            // Not mpv's: what shapes the sound (`tutio_core::sound`'s numbers) and whether a
            // receiver gets Dolby and DTS undecoded. The player builds the filters itself.
            "sound" => self.0.set_sound(serde_json::from_str(value)?),
            "passthrough" => self.0.set_passthrough(value == "yes"),
            // What Decoder AutoTune learned here before.
            "decoder" => self.0.remember_decoding(value),
            // Nor this: how much of the film to keep loaded, in the page's words.
            "buffer" => self.0.set_buffer(serde_json::from_str(value)?)?,
            _ => self.0.set_property(name, value)?,
        }
        Ok(())
    }

    fn command(&self, args: &[&str]) -> anyhow::Result<()> {
        match args {
            // With what it loaded to play next.
            ["stop"] => self.0.stop()?,
            _ => self.0.command(args)?,
        }
        Ok(())
    }

    fn load(&self, url: &str, start_secs: Option<f64>) -> anyhow::Result<()> {
        Ok(self.0.load(url, start_secs)?)
    }

    fn load_next(&self, url: &str) -> anyhow::Result<bool> {
        Ok(self.0.load_next(url)?)
    }

    fn drop_next(&self) -> anyhow::Result<()> {
        Ok(self.0.drop_next()?)
    }

    fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(async move { Ok(self.0.get_property(name)?) })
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
            _ => {
                let _ = emitter.emit("player", &event);
            }
        },
    )?;
    Ok(Arc::new(Mpv(player)))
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
