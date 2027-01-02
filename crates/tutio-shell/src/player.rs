//! Video playback behind one vocabulary, mpv's: `set_property`, `command`, `load` and `get`.
//! Each app brings its own engine (libmpv on the desktop, Media3 on Android) and the player
//! page, Seamless Failover, next episode, subtitles and progress stay shared as they are.
//!
//! Engines report back to the page with a `player` event carrying mpv-style payloads:
//! `fileLoaded`, `playbackRestart`, `endFile { reason, error }`, `property { name, value }`.

use std::sync::Arc;

pub use futures::future::BoxFuture;
use tauri::AppHandle;

pub trait Player: Send + Sync {
    /// Sets an mpv property (`pause`, `volume`, `sid`, `http-header-fields`...). Engines
    /// ignore the ones they have no equivalent for.
    fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()>;
    /// Runs an mpv command (`seek`, `sub-add`, `stop`, `cycle pause`...).
    fn command(&self, args: &[&str]) -> anyhow::Result<()>;
    /// Opens a link, optionally starting at a position in seconds.
    fn load(&self, url: &str, start_secs: Option<f64>) -> anyhow::Result<()>;
    /// Opens a link behind the one playing, once that is loaded to its end, for a later
    /// [`Self::load`] to start at once. Answers whether it will: an engine that can't, doesn't.
    fn load_next(&self, _url: &str) -> anyhow::Result<bool> {
        Ok(false)
    }
    /// What was given to [`Self::load_next`] is no longer to come.
    fn drop_next(&self) -> anyhow::Result<()> {
        Ok(())
    }
    /// Tutio is closing: what was changed on the device for the film (the screen's HDR) is as it was
    /// when this returns, a few seconds at most, whoever still holds the player.
    fn let_go(&self) {}
    /// Reads a property in mpv's string form. Async: on a phone the answer crosses to Kotlin.
    fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>>;
}

pub type SharedPlayer = Arc<dyn Player>;

/// Tutio is closing: the film ends, and the device is as it was. Dropping the player isn't enough:
/// a task that waits for subtitles may hold it for longer than Tutio has left.
pub(crate) fn end(player: &dyn Player) {
    let _ = player.command(&["stop"]);
    player.let_go();
}

/// Builds the app's player the first time something plays.
pub type NewPlayer = Box<dyn Fn(&AppHandle) -> anyhow::Result<SharedPlayer> + Send + Sync>;

/// Test seam: a player that only notes the commands sent to it.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakePlayer(pub std::sync::Mutex<Vec<Vec<String>>>);

#[cfg(test)]
impl Player for FakePlayer {
    fn set_property(&self, _: &str, _: &str) -> anyhow::Result<()> {
        Ok(())
    }
    fn command(&self, args: &[&str]) -> anyhow::Result<()> {
        let args = args.iter().map(|a| (*a).to_owned()).collect();
        self.0.lock().unwrap().push(args);
        Ok(())
    }
    fn load(&self, _: &str, _: Option<f64>) -> anyhow::Result<()> {
        Ok(())
    }
    fn load_next(&self, url: &str) -> anyhow::Result<bool> {
        self.command(&["load-next", url])?;
        Ok(true)
    }
    fn drop_next(&self) -> anyhow::Result<()> {
        self.command(&["drop-next"])
    }
    fn let_go(&self) {
        self.command(&["let-go"]).unwrap();
    }
    fn get<'a>(&'a self, _: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_leaves_the_device_as_it_was_whoever_still_holds_the_player() {
        let fake = Arc::new(FakePlayer::default());
        let player: SharedPlayer = fake.clone();
        let _subtitles_task = player.clone();
        end(&*player);
        assert_eq!(*fake.0.lock().unwrap(), [["stop"], ["let-go"]]);
    }
}
