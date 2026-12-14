//! Video playback behind one vocabulary: mpv's (`set_property`, `command`, `load`, plus `get`).
//! Desktop drives libmpv directly; Android translates the same calls to the Media3 plugin, so
//! the player page (source fallback, next episode, subtitles, progress) is shared as is.

#[cfg_attr(desktop, allow(dead_code))]
pub mod translate;

#[cfg(desktop)]
pub use tutio_player::Player;

#[cfg(mobile)]
mod android;
#[cfg(mobile)]
pub use android::{Player, insets, plugin};

/// Reads a player property in mpv's string form. Async because on Android the answer comes
/// from the plugin.
pub async fn get(player: &Player, name: &str) -> anyhow::Result<Option<String>> {
    #[cfg(desktop)]
    {
        Ok(player.get_property(name)?)
    }
    #[cfg(mobile)]
    {
        player.get(name).await
    }
}
