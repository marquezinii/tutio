//! Playback Diagnostics: what mpv says of the film that plays, for the player's technical panel
//! (packages/ui/src/lib/player/diagnostics.ts makes the lines of it).

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tutio_shell::state::AppState;

/// All the page may read of mpv. Never an address or a header: add-ons put personal keys in them, and
/// the panel is there to be photographed and pasted.
const STATS: [&str; 27] = [
    "mpv-version",
    "file-format",
    "current-tracks/video/codec",
    "current-tracks/video/codec-profile",
    "video-params/w",
    "video-params/h",
    "video-params/primaries",
    "video-params/gamma",
    "video-params/pixelformat",
    "video-params/hw-pixelformat",
    "video-target-params/primaries",
    "video-target-params/gamma",
    "container-fps",
    "video-bitrate",
    "hwdec-current",
    "display-fps",
    "frame-drop-count",
    "current-tracks/audio/codec",
    "current-tracks/audio/codec-profile",
    "audio-params/hr-channels",
    "audio-params/samplerate",
    "audio-bitrate",
    "audio-out-params/hr-channels",
    "audio-out-params/samplerate",
    "avsync",
    "cache-speed",
    "demuxer-cache-duration",
];

/// One of mpv's properties, by its own name and in its own words.
#[derive(Serialize)]
pub struct PlayerStat {
    name: &'static str,
    value: String,
}

/// What there is to say now; nothing while no player runs, or while one is being built.
#[tauri::command]
pub async fn player_stats(app: AppHandle) -> Vec<PlayerStat> {
    let state = app.state::<AppState>();
    let player = state.player.try_lock().ok().and_then(|p| p.clone());
    let mut stats = Vec::new();
    if let Some(player) = player {
        for name in STATS {
            if let Ok(Some(value)) = player.get(name).await {
                stats.push(PlayerStat { name, value });
            }
        }
    }
    stats
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::{Duration, Instant};

    use tutio_player::{Player, PlayerOptions};

    use super::STATS;

    /// A property mpv renamed would only be a line missing from the panel, and nobody would know.
    #[test]
    fn the_shipped_mpv_knows_every_property_the_panel_reads() {
        let dll = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lib/libmpv-2.dll");
        let player = Player::new(&[dll], PlayerOptions::default(), |_| {}).unwrap();
        player.set_property("vo", "null").unwrap();
        player.set_property("ao", "null").unwrap();
        let film = "av://lavfi:testsrc=size=64x48:rate=10[out0];sine[out1]";
        player.load(film, None).unwrap();
        let get = |name: &str| player.get_property(name).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while get("audio-out-params/samplerate").is_none() || get("video-params/w").is_none() {
            assert!(Instant::now() < until, "the clip never played");
            std::thread::sleep(Duration::from_millis(20));
        }

        let known = get("property-list").unwrap();
        for name in STATS {
            let property = name.split('/').next().unwrap();
            assert!(known.split(',').any(|k| k == property), "{name}");
        }
        // The parts of one are in no list. Left out: what only a real screen or format has.
        let needs_more = [
            "codec-profile",
            "hw-pixelformat",
            "video-target-params",
            "bitrate",
        ];
        for name in STATS.iter().filter(|n| n.contains('/')) {
            if !needs_more.iter().any(|m| name.contains(m)) {
                assert!(get(name).is_some(), "{name}");
            }
        }
        assert_eq!(get("video-params/w").as_deref(), Some("64"));
    }
}
