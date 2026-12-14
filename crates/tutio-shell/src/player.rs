//! Video playback behind one vocabulary, mpv's: `set_property`, `command`, `load` and `get`.
//! Each app brings its own engine (libmpv on the desktop, Media3 on Android) and the player
//! page, source fallback, next episode, subtitles and progress stay shared as they are.
//!
//! Engines report back to the page with a `player` event carrying mpv-style payloads:
//! `fileLoaded`, `playbackRestart`, `endFile { reason, error }`, `property { name, value }`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tauri::AppHandle;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Player: Send + Sync {
    /// Sets an mpv property (`pause`, `volume`, `sid`, `http-header-fields`...). Engines
    /// ignore the ones they have no equivalent for.
    fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()>;
    /// Runs an mpv command (`seek`, `sub-add`, `stop`, `cycle pause`...).
    fn command(&self, args: &[&str]) -> anyhow::Result<()>;
    /// Opens a link, optionally starting at a position in seconds.
    fn load(&self, url: &str, start_secs: Option<f64>) -> anyhow::Result<()>;
    /// Reads a property in mpv's string form. Async: on a phone the answer crosses to Kotlin.
    fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>>;
}

pub type SharedPlayer = Arc<dyn Player>;

/// Builds the app's player the first time something plays.
pub type NewPlayer = Box<dyn Fn(&AppHandle) -> anyhow::Result<SharedPlayer> + Send + Sync>;
