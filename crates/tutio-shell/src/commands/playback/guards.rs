//! What the page may ask of the player: the commands and properties its controls use, and
//! web addresses only.

use tutio_core::sound::SoundMode;

/// The page may only ask the player for what its controls do. mpv itself can run programs
/// (`run`, `subprocess`), load scripts or read files, so nothing else goes through.
pub(super) fn allowed_command(args: &[&str]) -> bool {
    let number = |v: &str| v.parse::<f64>().is_ok_and(f64::is_finite);
    match args {
        ["cycle", "pause" | "mute"] => true,
        ["seek", amount, "relative" | "absolute" | "absolute-percent"] => number(amount),
        _ => false,
    }
}

/// Properties the page may set; the rest (scripts, input, network options...) stay Tutio's.
pub(super) fn allowed_property(name: &str) -> bool {
    matches!(
        name,
        "volume"
            | "pause"
            | "speed"
            | "aid"
            | "sid"
            | "fullscreen"
            | "brightness"
            | "sub-margin-y"
            // How much of the film to keep loaded, in words the player keeps within bounds
            // (packages/ui/src/lib/player/buffer.ts). Not on Android, which looks after its own.
            | "buffer"
            // Windows only: whether Smart HDR may turn the screen's HDR on.
            | "smart-hdr"
            // Sync, in seconds (packages/ui/src/lib/player/delay.ts). Android has no audio delay.
            | "sub-delay"
            | "audio-delay"
            // Android only: picture-in-picture, its buttons, what the system's controls say is
            // on, and the screen kept on while a source is found.
            | "pip"
            | "pip-labels"
            | "now-playing"
            | "keep-awake"
    )
}

/// The value of `sound-mode`: one of the modes by name, and nothing that could be a filter.
pub(super) fn sound_mode(value: &str) -> Option<SoundMode> {
    SoundMode::parse(value)
}

/// Only web addresses reach the player. A `file:` path or a Windows share (`\\host\share`)
/// from an add-on would make the system open local files or connect to a remote SMB server
/// (and hand it the Windows password hash). The same rule as source picking, so a link picked
/// automatically is always one the player accepts.
pub(super) fn web_url(url: &str) -> bool {
    tutio_core::types::is_web_url(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_page_only_gets_the_player_commands_it_uses() {
        assert!(allowed_command(&["cycle", "pause"]));
        assert!(allowed_command(&["seek", "-10", "relative"]));
        assert!(allowed_command(&["seek", "1234.5", "absolute"]));
        assert!(!allowed_command(&["run", "cmd.exe"]));
        assert!(!allowed_command(&["subprocess", "calc"]));
        assert!(!allowed_command(&["loadfile", "C:/Windows/win.ini"]));
        assert!(!allowed_command(&["seek", "NaN", "absolute"]));
        assert!(!allowed_command(&["seek", "10", "exact; run x"]));
        assert!(allowed_property("volume"));
        assert!(allowed_property("sub-delay"));
        assert!(allowed_property("audio-delay"));
        // Smart Buffer's words, never mpv's own limits.
        assert!(allowed_property("buffer"));
        assert!(!allowed_property("demuxer-max-bytes"));
        for android in ["pip", "pip-labels", "now-playing", "keep-awake"] {
            assert!(allowed_property(android), "{android}");
        }
        assert!(!allowed_property("scripts"));
        assert!(!allowed_property("input-ipc-server"));
    }

    #[test]
    fn the_page_picks_a_sound_mode_never_a_filter() {
        assert_eq!(sound_mode("night"), Some(SoundMode::Night));
        assert_eq!(sound_mode("original"), Some(SoundMode::Original));
        for refused in ["", "NIGHT", "lavfi=[amovie=C:/x.wav]", r#"{"ceilingDb":0}"#] {
            assert_eq!(sound_mode(refused), None, "{refused}");
        }
        // The players' own names for it stay out of the page's reach.
        for name in ["af", "sound", "passthrough", "audio-spdif", "audio-device"] {
            assert!(!allowed_property(name), "{name}");
        }
    }

    #[test]
    fn only_web_addresses_reach_the_player() {
        assert!(web_url("https://debrid.example/f.mkv"));
        assert!(web_url("HTTP://127.0.0.1:1234/x"));
        assert!(!web_url("\\\\evil.example\\share\\x.mkv"));
        assert!(!web_url("file:///C:/Windows/win.ini"));
        assert!(!web_url("smb://host/x"));
        assert!(!web_url("C:/Users/x.mkv"));
    }
}
