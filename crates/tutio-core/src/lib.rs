//! Tutio core: the Stremio add-on protocol, multi-add-on aggregation, automatic source choice,
//! local-first storage and sync. No UI, no platform code: the desktop and Android apps reach it
//! through `tutio-shell`, and it runs as it is in tests. It also builds for browsers
//! (`wasm32-unknown-unknown`): what differs there is in [`rt`], `addon`'s body reader,
//! `Store::open` and the Nuvio import.

pub mod addon;
pub mod aggregate;
pub mod autopick;
pub mod calendar;
pub mod clock;
pub mod episodes;
pub mod error;
pub mod for_you;
pub mod hdr;
pub mod health;
pub mod import;
pub mod keys;
pub mod kids;
pub mod manifests;
pub mod player_prefs;
pub mod presence;
pub mod rate;
pub mod relevance;
pub mod rt;
pub mod saga;
pub mod search;
pub mod seen;
pub mod skip;
pub mod sound;
pub mod sources;
pub mod store;
pub mod subtitle_files;
pub mod subtitles;
pub mod sync;
pub mod taste;
pub mod tmdb;
pub mod tmdb_service;
pub mod trackers;
pub mod types;
pub mod viewing;

pub use addon::{Addon, AddonClient, CINEMETA_URL, OPENSUBTITLES_URL, Resource};
pub use error::{Error, Result};
pub use store::Store;
