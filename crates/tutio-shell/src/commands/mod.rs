//! Tauri commands exposed to the UI. Errors cross the IPC boundary as strings.

pub mod addons;
pub mod app;
pub mod backup;
pub mod browse;
pub mod calendar;
pub mod for_you;
pub mod library;
pub mod localize;
pub mod people;
pub mod playback;
pub mod profiles;
pub mod saga;
pub mod settings;
pub mod sources;
pub mod sync;
pub mod trackers;
pub mod update;

use std::fmt::Display;

type CmdResult<T> = Result<T, String>;

fn err(e: impl Display) -> String {
    format!("{e:#}")
}
