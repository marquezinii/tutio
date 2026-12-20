//! Tutio core: Stremio-compatible addon protocol, multi-addon aggregation and
//! local-first storage. No UI, no platform code — usable from the desktop shell,
//! tests, or a future mobile/TV client.

pub mod addon;
pub mod aggregate;
pub mod autopick;
pub mod clock;
pub mod episodes;
pub mod error;
pub mod import;
pub mod keys;
pub mod store;
pub mod sync;
pub mod tmdb;
pub mod types;

pub use addon::{Addon, AddonClient, CINEMETA_URL, OPENSUBTITLES_URL, Resource};
pub use error::{Error, Result};
pub use store::Store;
