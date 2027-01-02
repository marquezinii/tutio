//! The player against a real libmpv, without a window: video and audio go to mpv's null
//! outputs and the media is mpv's own generated test picture (`av://lavfi:testsrc`).
//!
//! Windows runs it with the libmpv the app ships (`scripts/fetch-libmpv.ps1` puts it in
//! `apps/desktop/src-tauri/lib`, as CI does); other systems skip it.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use tutio_player::{Ahead, Buffer, Hdr, Player, PlayerError, PlayerEvent, PlayerOptions};

fn library() -> Option<PathBuf> {
    if !cfg!(windows) {
        eprintln!("libmpv tests run on Windows only: skipping");
        return None;
    }
    let dll = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/desktop/src-tauri/lib/libmpv-2.dll");
    assert!(
        dll.exists(),
        "{} missing: run `pwsh scripts/fetch-libmpv.ps1` first",
        dll.display()
    );
    Some(dll)
}

/// A started player with null outputs, and its events.
fn player() -> Option<(Player, Receiver<PlayerEvent>)> {
    let dll = library()?;
    let (tx, rx) = channel();
    let p = Player::new(&[dll], PlayerOptions::default(), move |e| {
        let _ = tx.send(e);
    })
    .expect("libmpv starts");
    p.set_property("vo", "null").unwrap();
    p.set_property("ao", "null").unwrap();
    Some((p, rx))
}

/// Waits for the first event `want` accepts, failing after `secs`.
fn wait_for(
    rx: &Receiver<PlayerEvent>,
    secs: u64,
    what: &str,
    mut want: impl FnMut(&PlayerEvent) -> bool,
) -> PlayerEvent {
    let until = Instant::now() + Duration::from_secs(secs);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(e) if want(&e) => return e,
            Ok(_) => {}
            Err(_) => panic!("no {what} within {secs} s"),
        }
    }
}

const CLIP: &str = "av://lavfi:testsrc=duration=3:size=64x48:rate=10";

#[test]
fn a_file_loads_reports_its_length_and_ends() {
    let Some((p, rx)) = player() else { return };
    p.load(CLIP, None).unwrap();
    wait_for(&rx, 20, "file-loaded", |e| *e == PlayerEvent::FileLoaded);
    // A generated clip's length is refined while it is read (1.6, 2.4, 2.9 s here); a file with
    // an index knows it at once. Either way the length reported ends up being the file's.
    wait_for(&rx, 20, "a duration of about 3 s", |e| {
        matches!(e, PlayerEvent::Property { name, value }
            if name == "duration" && value.as_f64().is_some_and(|d| (2.5..=3.5).contains(&d)))
    });
    // The UI's controls read these back as strings.
    assert_eq!(p.get_property("pause").unwrap().as_deref(), Some("no"));
    assert!(p.get_property("no-such-property").unwrap().is_none());
    // keep-open: the end is reported, and the last frame stays.
    wait_for(
        &rx,
        30,
        "eof-reached",
        |e| matches!(e, PlayerEvent::Property { name, value } if name == "eof-reached" && *value == true),
    );
}

#[test]
fn pausing_and_seeking_are_reported_as_property_changes() {
    let Some((p, rx)) = player() else { return };
    p.load(CLIP, None).unwrap();
    wait_for(&rx, 20, "playback-restart", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    p.set_property("pause", "yes").unwrap();
    wait_for(
        &rx,
        10,
        "pause = true",
        |e| matches!(e, PlayerEvent::Property { name, value } if name == "pause" && *value == true),
    );
    p.command(&["seek", "2", "absolute"]).unwrap();
    wait_for(&rx, 10, "time-pos near 2 s", |e| {
        matches!(e, PlayerEvent::Property { name, value }
            if name == "time-pos" && value.as_f64().is_some_and(|t| (1.5..=2.5).contains(&t)))
    });
}

/// mpv reports the position on every frame; the UI hears it a few times a second, and the last
/// one before a pause is where playback stopped (the page saves it on that pause).
#[test]
fn positions_come_a_few_times_a_second_and_the_last_one_before_a_pause_is_exact() {
    let Some((p, rx)) = player() else { return };
    p.load("av://lavfi:testsrc=duration=30:size=64x48:rate=60", None)
        .unwrap();
    wait_for(&rx, 20, "playback-restart", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    let started = Instant::now();
    let mut positions = 0;
    let mut last = None;
    while started.elapsed() < Duration::from_secs(2) {
        if let Ok(PlayerEvent::Property { name, value }) =
            rx.recv_timeout(Duration::from_millis(50))
            && name == "time-pos"
        {
            positions += 1;
            last = value.as_f64();
        }
    }
    // 120 frames in those two seconds; four a second, give or take a boundary.
    assert!(
        (4..=12).contains(&positions),
        "{positions} positions in 2 s"
    );

    p.set_property("pause", "yes").unwrap();
    wait_for(&rx, 10, "pause = true", |e| match e {
        PlayerEvent::Property { name, value } if name == "time-pos" => {
            last = value.as_f64();
            false
        }
        PlayerEvent::Property { name, value } => name == "pause" && *value == true,
        _ => false,
    });
    let stopped: f64 = p
        .get_property("time-pos")
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();
    let last = last.expect("positions while playing");
    assert!(
        (last - stopped).abs() < 0.001,
        "told {last}, stopped at {stopped}"
    );
}

#[test]
fn a_resume_point_starts_playback_there_and_a_short_one_starts_at_zero() {
    let Some((p, rx)) = player() else { return };
    p.load(CLIP, Some(2.0)).unwrap();
    wait_for(&rx, 20, "time-pos at the resume point", |e| {
        matches!(e, PlayerEvent::Property { name, value }
            if name == "time-pos" && value.as_f64().is_some_and(|t| t >= 1.5))
    });
    // Under a second is not worth resuming: from the start.
    p.load(CLIP, Some(0.5)).unwrap();
    wait_for(&rx, 20, "time-pos at the start", |e| {
        matches!(e, PlayerEvent::Property { name, value }
            if name == "time-pos" && value.as_f64().is_some_and(|t| t < 0.5))
    });
}

/// The next episode after one that ended: mpv paused itself on the last frame, and does so again
/// when it is told to go on there, so going on has to be said about the new file.
#[test]
fn a_file_opened_where_the_last_one_ended_plays() {
    let Some((p, rx)) = player() else { return };
    let paused = || p.get_property("pause").unwrap().unwrap() == "yes";
    p.load(CLIP, Some(2.5)).unwrap();
    wait_for(
        &rx,
        30,
        "eof-reached",
        |e| matches!(e, PlayerEvent::Property { name, value } if name == "eof-reached" && *value == true),
    );
    assert!(paused());
    p.set_property("pause", "no").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        paused(),
        "mpv no longer pauses itself again: load needn't undo it"
    );
    for start in [None, Some(1.5)] {
        p.set_property("pause", "yes").unwrap();
        p.load(CLIP, start).unwrap();
        wait_for(&rx, 20, "the next file", |e| {
            *e == PlayerEvent::PlaybackRestart
        });
        assert!(!paused(), "opened paused, from {start:?}");
    }
}

#[test]
fn a_file_that_cannot_open_ends_with_an_error() {
    let Some((p, rx)) = player() else { return };
    p.load("C:/definitely/not/here.mkv", None).unwrap();
    let e = wait_for(&rx, 20, "end-file", |e| {
        matches!(e, PlayerEvent::EndFile { .. })
    });
    let PlayerEvent::EndFile { reason, error } = e else {
        unreachable!()
    };
    assert_eq!(reason, "error");
    assert!(error.is_some_and(|m| !m.is_empty()));
}

#[test]
fn a_bad_command_is_an_mpv_error_naming_it() {
    let Some((p, _rx)) = player() else { return };
    match p.command(&["no-such-command"]) {
        Err(PlayerError::Mpv { op, code, message }) => {
            assert_eq!(op, "no-such-command");
            assert!(code < 0);
            assert!(!message.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        p.set_property("volume", "loud"),
        Err(PlayerError::Mpv { .. })
    ));
    assert!(matches!(
        p.command(&["seek", "a\0b"]),
        Err(PlayerError::Nul(_))
    ));
}

#[test]
fn dropping_the_last_handle_shuts_mpv_down() {
    let Some((p, rx)) = player() else { return };
    let copy = p.clone();
    drop(p);
    // A clone keeps it alive.
    assert!(copy.get_property("idle-active").unwrap().is_some());
    drop(copy);
    wait_for(&rx, 10, "shutdown", |e| *e == PlayerEvent::Shutdown);
}

/// The app can close its window and open another in the same process, each with a player of its
/// own: the second shapes the sound as the first did, and neither hangs when let go of mid-film.
#[test]
fn a_player_after_the_first_has_the_sound_it_is_told() {
    let night: tutio_player::Sound = {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tutio-core/src/sound.json");
        let all: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        serde_json::from_value(all["night"].clone()).unwrap()
    };
    for _ in 0..2 {
        let Some((p, rx)) = player() else { return };
        p.set_sound(night);
        p.load("av://lavfi:sine=duration=20", None).unwrap();
        wait_for_position(&rx, 0.2);
        let af = p.get_property("af").unwrap().unwrap_or_default();
        assert!(af.contains("acompressor"), "{af}");
        drop(p);
        wait_for(&rx, 10, "shutdown", |e| *e == PlayerEvent::Shutdown);
    }
}

/// Serves `files` (path, contents) over http on this machine for as long as the test runs, and
/// gives the address they are under.
fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            reader.read_line(&mut line).ok();
            // The rest of the request, or the answer would be cut short by a reset.
            let mut rest = String::new();
            while reader.read_line(&mut rest).is_ok_and(|n| n > 2) {
                rest.clear();
            }
            let path = line.split(' ').nth(1).unwrap_or_default();
            let (status, body) = match files.iter().find(|(p, _)| *p == path) {
                Some((_, body)) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &b""[..]),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).ok();
            stream.write_all(body).ok();
        }
    });
    base
}

/// The app only checks the address it is given; what a playlist there points at is mpv's to
/// open. A segment on the web plays, the same one as a file on this computer (or a network
/// share, which is a `file:` too) doesn't.
#[test]
fn a_playlist_cannot_open_files_on_this_computer() {
    let Some((p, rx)) = player() else { return };
    let segment = include_bytes!("silence.mpegts").to_vec();
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("silence.ts");
    std::fs::write(&file, &segment).unwrap();
    let file = file.to_string_lossy().replace('\\', "/");
    let share = file.replacen(':', "$", 1);
    let playlist = |segment: &str| {
        format!(
            "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXTINF:2.0,\n{segment}\n#EXT-X-ENDLIST\n"
        )
        .into_bytes()
    };
    let local = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("silence.m3u8");
    std::fs::write(&local, playlist(&format!("file:{file}"))).unwrap();
    let local = local.to_string_lossy().replace('\\', "/");
    let master = format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nfile:{local}\n").into_bytes();
    let base = serve(vec![
        ("/web.m3u8", playlist("/silence.ts")),
        ("/file.m3u8", playlist(&format!("file:{file}"))),
        (
            "/share.m3u8",
            playlist(&format!("file://127.0.0.1/{share}")),
        ),
        ("/master.m3u8", master),
        ("/silence.ts", segment),
    ]);
    // A start asks for more of ffmpeg, and must not undo it.
    for start in [None, Some(0.0)] {
        p.load(&format!("{base}/web.m3u8"), start).unwrap();
        wait_for(&rx, 20, "the web's segment", |e| {
            *e == PlayerEvent::PlaybackRestart
        });
        for refused in ["file", "share", "master"] {
            p.load(&format!("{base}/{refused}.m3u8"), start).unwrap();
            let ended = wait_for(&rx, 20, refused, |e| {
                assert_ne!(*e, PlayerEvent::PlaybackRestart, "{refused} played");
                matches!(e, PlayerEvent::EndFile { reason, .. } if reason == "error")
            });
            let PlayerEvent::EndFile { error, .. } = ended else {
                unreachable!()
            };
            assert!(error.is_some(), "{refused}");
        }
    }
}

/// Seamless Failover (`docs/seamless-failover.md`): the source that takes over is opened without a
/// stop before it, and mpv leaves the last picture on until the new one has its own. A stop takes
/// the picture away at once, and one that had been paused is not left paused.
#[test]
fn the_last_picture_stays_while_another_source_opens() {
    let Some((p, rx)) = player() else { return };
    let on = |p: &Player| p.get_property("vo-configured").unwrap().as_deref() == Some("yes");
    // Takes the request and never answers it, as a slow server does for a while.
    let slow = TcpListener::bind("127.0.0.1:0").unwrap();
    let silent = format!("http://{}/film", slow.local_addr().unwrap());

    p.load(CLIP, None).unwrap();
    wait_for(&rx, 20, "a picture", |e| *e == PlayerEvent::PlaybackRestart);
    p.set_property("pause", "yes").unwrap();
    p.load(&silent, Some(100.0)).unwrap();
    let _asked = slow.accept().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(on(&p), "the picture went with its source");

    // The source after that one goes on from its place, playing.
    p.load(CLIP, Some(2.0)).unwrap();
    wait_for(&rx, 20, "the next picture", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert!(on(&p));
    assert_eq!(p.get_property("pause").unwrap().as_deref(), Some("no"));

    p.command(&["stop"]).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(!on(&p), "a stop leaves no picture");
}

/// A server that makes the film as it is watched gives a list with no end yet. ffmpeg opens one
/// three pieces from its end, which is right for a channel; a film asks for its beginning
/// (R-PLAY-16).
#[test]
fn a_film_still_being_written_opens_at_its_beginning_and_a_channel_at_what_is_on() {
    let Some((p, rx)) = player() else { return };
    let segment = include_bytes!("silence.mpegts").to_vec();
    // Only one piece of each list is there: played, it is where the player opened it.
    let list = |there: usize| {
        let pieces: String = (0..20)
            .map(|n| {
                let name = if n == there { "silence" } else { "gone" };
                format!("#EXT-X-DISCONTINUITY\n#EXTINF:2.0,\n/{name}.ts?{n}\n")
            })
            .collect();
        format!("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n{pieces}").into_bytes()
    };
    let base = serve(vec![
        ("/first.m3u8", list(0)),
        ("/latest.m3u8", list(17)),
        ("/silence.ts?0", segment.clone()),
        ("/silence.ts?17", segment),
    ]);
    for (name, start) in [("latest", None), ("first", Some(0.0))] {
        p.load(&format!("{base}/{name}.m3u8"), start).unwrap();
        wait_for(&rx, 10, name, |e| *e == PlayerEvent::PlaybackRestart);
    }
}

/// A downloaded subtitle reaches mpv as a file on this computer, from which mpv lets anything be
/// opened: a list of files in its place (mpv's own EDL, a CUE sheet) could name a network share,
/// and Windows hands that host the person's password hash. Subtitles are only ever read as text.
#[test]
fn a_subtitle_cannot_open_other_files() {
    let Some((p, rx)) = player() else { return };
    p.load("av://lavfi:testsrc=duration=60:size=64x48:rate=10", None)
        .unwrap();
    wait_for(&rx, 20, "file-loaded", |e| *e == PlayerEvent::FileLoaded);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("subtitles");
    std::fs::create_dir_all(&dir).unwrap();
    // Whether mpv took the file for a subtitle.
    let adds = |name: &str, body: &[u8]| {
        let external = || {
            let tracks = p.get_property("track-list").unwrap().unwrap();
            let tracks: Vec<serde_json::Value> = serde_json::from_str(&tracks).unwrap();
            tracks.iter().filter(|t| t["external"] == true).count()
        };
        let file = dir.join(name);
        std::fs::write(&file, body).unwrap();
        let before = external();
        let _ = p.command(&["sub-add", file.to_str().unwrap(), "auto"]);
        external() > before
    };
    let srt =
        "1\n00:00:01,000 --> 00:00:02,000\nCoração\n\n2\n00:00:03,000 --> 00:00:04,000\nTchau\n";
    let latin: Vec<u8> = srt.chars().map(|c| c as u8).collect();
    let utf16: Vec<u8> = "\u{feff}"
        .encode_utf16()
        .chain(srt.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let ass = "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Oi\n";
    let ssa = "[Script Info]\nScriptType: v4.00\n\n[V4 Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\nFormat: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: Marked=0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Oi\n";
    for (name, body) in [
        ("plain.srt", srt.as_bytes()),
        ("latin.srt", &latin),
        ("utf16.srt", &utf16),
        ("styled.ass", ass.as_bytes()),
        ("styled.ssa", ssa.as_bytes()),
        ("web.vtt", b"WEBVTT\n\n00:01.000 --> 00:02.000\nOi\n"),
        ("frames.sub", b"{10}{30}Oi\n{40}{60}Tchau\n{70}{90}Fim\n"),
    ] {
        assert!(adds(name, body), "{name} no longer goes on");
    }
    let other = dir.join("plain.srt");
    let other = other.to_str().unwrap();
    let edl = format!("# mpv EDL v0\n%{}%{other}\n", other.len());
    let cue = format!(
        "FILE \"{other}\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"a\"\n    INDEX 01 00:00:00\n"
    );
    assert!(!adds("edl.srt", edl.as_bytes()), "an EDL opened its file");
    assert!(
        !adds("cue.srt", cue.as_bytes()),
        "a CUE sheet opened its file"
    );
    // ffmpeg's own list of files, which `PLAYLIST_PROTOCOLS` stops.
    let concat = b"ffconcat version 1.0\nfile plain.srt\n";
    assert!(!adds("concat.srt", concat), "a concat list opened its file");
    let _ = std::fs::remove_dir_all(dir);
}

/// What decides whether the file's own subtitle gives its place to one in the person's language.
#[test]
fn the_player_says_which_language_the_subtitle_on_is_in() {
    let Some((p, rx)) = player() else { return };
    p.load("av://lavfi:testsrc=duration=60:size=64x48:rate=10", None)
        .unwrap();
    wait_for(&rx, 20, "file-loaded", |e| *e == PlayerEvent::FileLoaded);
    let on = || p.get_property("current-tracks/sub/lang").unwrap();
    assert_eq!(on(), None);
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("language.srt");
    std::fs::write(&file, "1\n00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();
    let file = file.to_str().unwrap();
    p.command(&["sub-add", file, "select", "Subs", "eng"])
        .unwrap();
    assert_eq!(on().as_deref(), Some("eng"));
    p.command(&["sub-add", file, "select", "Subs", ""]).unwrap();
    assert_eq!(on(), None);
}

/// 20 s of silence as Dolby Digital 5.1: one encoded frame (`silence.ac3`), over and over.
fn dolby() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("silence-{:?}.ac3", std::thread::current().id()));
    let frame = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/silence.ac3")).unwrap();
    std::fs::write(&path, frame.repeat(625)).unwrap();
    path
}

/// Waits for the output to take this kind of sound: `spdif-ac3` undecoded, `float` decoded.
fn wait_for_output(p: &Player, undecoded: bool) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let out = p.get_property("audio-out-params").unwrap();
        if out
            .as_ref()
            .is_some_and(|o| o.contains("spdif") == undecoded)
        {
            return;
        }
        assert!(
            Instant::now() < until,
            "undecoded: {undecoded}, got {out:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_for_position(rx: &Receiver<PlayerEvent>, past: f64) {
    wait_for(rx, 10, "the film to go on", |e| {
        matches!(e, PlayerEvent::Property { name, value }
            if name == "time-pos" && value.as_f64().is_some_and(|t| t > past))
    });
}

/// The null output takes any stream, as a receiver would.
#[test]
fn dolby_goes_out_undecoded_only_while_nothing_touches_the_sound() {
    let Some((p, rx)) = player() else { return };
    let file = dolby();
    p.set_passthrough(true);
    p.load(file.to_str().unwrap(), None).unwrap();
    wait_for_output(&p, true);
    // Turning it down has to work: from here on Tutio decodes.
    p.set_property("volume", "60").unwrap();
    wait_for_output(&p, false);
    wait_for_position(&rx, 0.5);
    p.set_property("volume", "100").unwrap();
    wait_for_output(&p, true);
    p.set_property("speed", "1.5").unwrap();
    wait_for_output(&p, false);
    p.set_property("speed", "1").unwrap();
    wait_for_output(&p, true);
    p.set_passthrough(false);
    wait_for_output(&p, false);
    wait_for_position(&rx, 1.0);
    assert!(p.get_property("af").unwrap().unwrap_or_default().is_empty());
    let _ = std::fs::remove_file(file);
}

/// The same silence in a Matroska file, which says "six channels" and not which ones, as the
/// episodes of a series come.
fn episode(name: &str) -> PathBuf {
    /// One EBML element: its id, its size in eight bytes, its content.
    fn element(id: u32, content: &[u8]) -> Vec<u8> {
        let mut out: Vec<u8> = id
            .to_be_bytes()
            .into_iter()
            .skip_while(|b| *b == 0)
            .collect();
        out.extend(((1u64 << 56) | content.len() as u64).to_be_bytes());
        out.extend(content);
        out
    }
    let frame = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/silence.ac3")).unwrap();
    let head = [
        element(0x4282, b"matroska"),
        element(0x4287, &[4]),
        element(0x4285, &[2]),
    ];
    let audio = [element(0xB5, &48000f32.to_be_bytes()), element(0x9F, &[6])];
    let track = [
        element(0xD7, &[1]),
        element(0x73C5, &[1]),
        element(0x83, &[2]),
        element(0x86, b"A_AC3"),
        element(0xE1, &audio.concat()),
    ];
    // A frame is 32 ms; 20 s of them.
    let blocks: Vec<u8> = (0..625u16)
        .flat_map(|i| {
            let [hi, lo] = (i * 32).to_be_bytes();
            element(0xA3, &[&[0x81, hi, lo, 0x80], frame.as_slice()].concat())
        })
        .collect();
    let segment = [
        element(
            0x1549_A966,
            &element(0x2A_D7B1, &1_000_000u32.to_be_bytes()),
        ),
        element(0x1654_AE6B, &element(0xAE, &track.concat())),
        element(0x1F43_B675, &[element(0xE7, &[0]), blocks].concat()),
    ];
    let file = [
        element(0x1A45_DFA3, &head.concat()),
        element(0x1853_8067, &segment.concat()),
    ];
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.mkv"));
    std::fs::write(&path, file.concat()).unwrap();
    path
}

/// The second episode decodes to the same 5.1 as the first, so mpv has nothing new to say of it:
/// its voices still have to be found and lifted.
#[test]
fn every_surround_episode_has_its_voices_apart() {
    let Some((p, rx)) = player() else { return };
    p.set_property("ao-null-channel-layouts", "stereo").unwrap();
    for name in ["episode-1", "episode-2", "episode-3"] {
        let file = episode(name);
        p.load(file.to_str().unwrap(), None).unwrap();
        wait_for(&rx, 10, "file-loaded", |e| *e == PlayerEvent::FileLoaded);
        wait_for_position(&rx, 1.0);
        let af = p.get_property("af").unwrap().unwrap_or_default();
        assert!(af.contains("volume@voice"), "{name}: {af}");
        let _ = std::fs::remove_file(file);
    }
}

/// Speakers that take no Dolby: the film must go on, decoded. mpv alone would stand still at its
/// first frame. Needs a sound card (it hears only silence) that refuses the stream, as the ones
/// built into a PC do: `cargo test -p tutio-player --test real_mpv -- --ignored`.
#[test]
#[ignore = "opens the real sound card, with silence"]
fn a_device_that_refuses_dolby_gets_it_decoded_and_the_film_goes_on() {
    let Some((p, rx)) = player() else { return };
    let file = dolby();
    p.set_property("ao", "wasapi").unwrap();
    p.set_passthrough(true);
    p.load(file.to_str().unwrap(), None).unwrap();
    wait_for(
        &rx,
        5,
        "passthrough-refused",
        |e| matches!(e, PlayerEvent::Property { name, value } if name == "passthrough-refused" && *value == true),
    );
    wait_for_position(&rx, 1.0);
    wait_for_output(&p, false);
    // The next film doesn't ask again.
    p.load(file.to_str().unwrap(), None).unwrap();
    wait_for(&rx, 5, "file-loaded", |e| *e == PlayerEvent::FileLoaded);
    wait_for_position(&rx, 1.0);
    let _ = std::fs::remove_file(file);
}

/// A film of silence, `secs` long at `per_sec` bytes a second (stereo, 32 bits), from a server that
/// sends no more than the count it answers with allows.
fn film_that_comes_as_told(per_sec: usize, secs: usize) -> (String, Arc<AtomicUsize>) {
    let data = per_sec * secs;
    let mut head = Vec::new();
    head.extend(b"RIFF");
    head.extend((36 + data as u32).to_le_bytes());
    head.extend(b"WAVEfmt ");
    head.extend(16u32.to_le_bytes());
    head.extend(1u16.to_le_bytes());
    head.extend(2u16.to_le_bytes());
    head.extend((per_sec as u32 / 8).to_le_bytes());
    head.extend((per_sec as u32).to_le_bytes());
    head.extend(8u16.to_le_bytes());
    head.extend(32u16.to_le_bytes());
    head.extend(b"data");
    head.extend((data as u32).to_le_bytes());
    let allowed = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/film.wav", listener.local_addr().unwrap());
    let given = Arc::clone(&allowed);
    std::thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            line.clear();
        }
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            head.len() + data
        );
        stream.write_all(answer.as_bytes()).ok();
        stream.write_all(&head).ok();
        let silence = vec![0; 256 * 1024];
        let mut sent = 0;
        while sent < data {
            let now = (given.load(Ordering::SeqCst).min(data) - sent).min(silence.len());
            if now == 0 {
                std::thread::sleep(Duration::from_millis(5));
            } else if stream.write_all(&silence[..now]).is_err() {
                return;
            }
            sent += now;
        }
    });
    (url, allowed)
}

fn wait_for_stop(rx: &Receiver<PlayerEvent>, stopped: bool) {
    wait_for(rx, 15, "the film to stop, or go on", |e| {
        matches!(e, PlayerEvent::Property { name, value }
            if name == "paused-for-cache" && *value == stopped)
    });
}

/// Smart Buffer (`docs/smart-buffer.md`) changes both limits while a film plays, and the wait in
/// the middle of one: mpv has to follow at once.
#[test]
fn a_film_that_stopped_waits_for_as_much_as_it_is_told() {
    let Some((p, rx)) = player() else { return };
    let second = 384_000;
    let (url, allowed) = film_that_comes_as_told(second, 600);
    allowed.store(8 * second, Ordering::SeqCst);
    p.load(&url, Some(0.0)).unwrap();
    wait_for_position(&rx, 0.5);
    p.command(&["seek", "6", "absolute"]).unwrap();
    wait_for_stop(&rx, true);
    let waiting = || p.get_property("paused-for-cache").unwrap().unwrap() == "yes";
    let ask = |wait| {
        let ahead = Ahead::More;
        p.set_buffer(Buffer { ahead, wait }).unwrap();
    };
    // Told at the very stop. Two seconds more would do for mpv alone.
    ask(4.0);
    allowed.store(10 * second, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(waiting(), "went on with 2 s of the 4 it was to wait for");
    // It took too long: on with what there is.
    ask(1.0);
    wait_for_stop(&rx, false);
    // The next stop waits for all of it again.
    ask(4.0);
    wait_for_stop(&rx, true);
    allowed.store(16 * second, Ordering::SeqCst);
    wait_for_stop(&rx, false);
}

#[test]
fn a_film_playing_is_loaded_further_ahead_once_told() {
    let Some((p, rx)) = player() else { return };
    // As much a second as six 4K films, so that it takes no minutes.
    let second = 6_144_000;
    let (url, allowed) = film_that_comes_as_told(second, 100);
    allowed.store(usize::MAX, Ordering::SeqCst);
    p.load(&url, Some(0.0)).unwrap();
    wait_for_position(&rx, 0.5);
    let loaded = || -> u64 {
        let state = p.get_property("demuxer-cache-state").unwrap().unwrap();
        let state: serde_json::Value = serde_json::from_str(&state).unwrap();
        state["fw-bytes"].as_u64().unwrap_or(0) >> 20
    };
    let reaches = |mib: std::ops::Range<u64>| {
        let until = Instant::now() + Duration::from_secs(20);
        while !mib.contains(&loaded()) {
            assert!(Instant::now() < until, "{} MiB, not {mib:?}", loaded());
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(500));
        assert!(mib.contains(&loaded()), "{} MiB, not {mib:?}", loaded());
    };
    reaches(145..155);
    // Full, and it says so: once, not at every bit it loads as the film goes by (`pace`).
    let told = |e: PlayerEvent| match e {
        PlayerEvent::Property { name, value } if name == "demuxer-cache-idle" => value.as_bool(),
        _ => None,
    };
    // It may have been told while the file opened: nothing loads then either.
    assert_ne!(rx.try_iter().filter_map(told).last(), Some(false));
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(rx.try_iter().filter_map(told).count(), 0);
    let ahead = Ahead::More;
    p.set_buffer(Buffer { ahead, wait: 1.0 }).unwrap();
    reaches(290..305);
}

/// Whoever wrote limits of their own in `mpv.conf` keeps them.
#[test]
fn limits_in_mpv_conf_are_never_changed() {
    let Some(dll) = library() else { return };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("own-limits");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mpv.conf"), "demuxer-max-bytes=40MiB\n").unwrap();
    let options = PlayerOptions {
        config_dir: Some(dir),
        ..PlayerOptions::default()
    };
    let p = Player::new(&[dll], options, |_| {}).unwrap();
    let ahead = Ahead::Most;
    p.set_buffer(Buffer { ahead, wait: 10.0 }).unwrap();
    let get = |name| p.get_property(name).unwrap().unwrap();
    assert_eq!(get("demuxer-max-bytes"), (40 << 20).to_string());
    assert!(get("cache-pause-wait").starts_with("10"));
}

/// A clip whose picture is in HDR, by the curve of its brightness.
fn in_hdr(curve: &str) -> String {
    format!(
        "{CLIP},format=yuv420p10,setparams=color_primaries=bt2020:color_trc={curve}:colorspace=bt2020nc"
    )
}

/// The app hears of each film's HDR and rate once its picture is there, of one alike the last too,
/// and of a film with no HDR. Nothing goes to a screen here, so nothing is shown in HDR.
#[test]
fn the_picture_of_each_film_is_told() {
    let Some((p, rx)) = player() else { return };
    let (pq, hlg) = (in_hdr("smpte2084"), in_hdr("arib-std-b67"));
    let film = CLIP.replace("rate=10", "rate=24000/1001");
    for (url, hdr, rate) in [
        (pq.as_str(), Some(Hdr::Hdr10), 10.0),
        (&pq, Some(Hdr::Hdr10), 10.0),
        (&hlg, Some(Hdr::Hlg), 10.0),
        (CLIP, None, 10.0),
        (&film, None, 23.976),
    ] {
        p.load(url, None).unwrap();
        let told = wait_for(&rx, 20, "word of its picture", |e| match e {
            PlayerEvent::Picture { .. } => true,
            // Only the app hears of what it is told by.
            PlayerEvent::Property { name, .. } => {
                assert!(!name.ends_with("gamma"), "{name}");
                false
            }
            _ => false,
        });
        assert!(
            matches!(told, PlayerEvent::Picture { hdr: h, shown: false, fps: Some(fps) }
                if h == hdr && (fps - rate).abs() < 0.001),
            "{url}: {told:?}"
        );
    }
}

/// What Decoder AutoTune learned, as the app gets it.
fn learned(rx: &Receiver<PlayerEvent>) -> serde_json::Value {
    let is = |e: &PlayerEvent| matches!(e, PlayerEvent::Tuned { .. });
    match wait_for(rx, 20, "word of what was learned", is) {
        PlayerEvent::Tuned { learned } => serde_json::from_str(&learned).unwrap(),
        _ => unreachable!(),
    }
}

/// What was learned of a kind of film holds from its first frame: mpv knows who decodes, and how
/// lightly to draw, before it opens a decoder. The next film of another kind is drawn in full.
#[test]
fn a_film_opens_the_way_that_keeps_up_with_it_here() {
    let Some((p, rx)) = player() else { return };
    let get = |name| p.get_property(name).unwrap().unwrap();
    let full = ["scale", "dither", "hdr-compute-peak"].map(get);
    p.load(CLIP, None).unwrap();
    // Nobody saw one of these play here: noted until it does, should it take Tutio down.
    let mut known = learned(&rx);
    let kind = known["opening"]["kind"].as_str().unwrap().to_owned();
    assert!(kind.ends_with(" 720 30"), "{kind}");
    assert!(known["machine"].as_str().unwrap().contains("mpv"));
    assert_eq!(get("hwdec"), "auto-safe");

    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs();
    known["kinds"][&kind] =
        serde_json::json!({ "cpu": true, "light": true, "fits": true, "sure": true, "at": now });
    p.remember_decoding(&known.to_string());
    let restarted = |e: &PlayerEvent| *e == PlayerEvent::PlaybackRestart;
    let ended = |e: &PlayerEvent| matches!(e, PlayerEvent::EndFile { .. });
    p.load(CLIP, None).unwrap();
    // What the first film had still to say is not the second's.
    wait_for(&rx, 20, "the end of the first film", ended);
    wait_for(&rx, 20, "the picture", |e| *e == PlayerEvent::FileLoaded);
    wait_for(&rx, 20, "the picture", restarted);
    assert_eq!(get("hwdec"), "no");
    assert_eq!(
        ["scale", "dither", "hdr-compute-peak"].map(get),
        ["bilinear", "no", "no"]
    );

    let other = "av://lavfi:testsrc=duration=3:size=64x48:rate=60";
    known["kinds"] = serde_json::json!({});
    p.remember_decoding(&known.to_string());
    p.load(other, None).unwrap();
    wait_for(&rx, 20, "the end of the second film", ended);
    wait_for(&rx, 20, "the other film", |e| *e == PlayerEvent::FileLoaded);
    wait_for(&rx, 20, "the other film", restarted);
    assert_eq!(get("hwdec"), "auto-safe");
    assert_eq!(["scale", "dither", "hdr-compute-peak"].map(get), full);
}

/// Paused and on again within a second, it is further behind than it should be, and lost nothing.
#[test]
fn short_pauses_change_nothing_of_the_picture() {
    let Some((p, rx)) = player() else { return };
    let get = |name| p.get_property(name).unwrap().unwrap();
    let full = ["hwdec", "scale"].map(get);
    p.load("av://lavfi:testsrc=duration=60:size=640x360:rate=24", None)
        .unwrap();
    wait_for_position(&rx, 2.5);
    // Out of step with the looks at the film, one a second: most start and end between two of them.
    for _ in 0..10 {
        p.set_property("pause", "yes").unwrap();
        std::thread::sleep(Duration::from_millis(350));
        p.set_property("pause", "no").unwrap();
        std::thread::sleep(Duration::from_millis(900));
    }
    assert_eq!(["hwdec", "scale"].map(get), full);
}

/// A film this computer can't keep up with, whoever decodes it: made slow by a filter, which mpv
/// waits for as for a slow decoder.
#[test]
fn a_film_nothing_keeps_up_with_is_told_once() {
    let Some((p, rx)) = player() else { return };
    p.set_property("vf", "lavfi=[scale=3840:2160,gblur=sigma=90:steps=6]")
        .unwrap();
    p.load("av://lavfi:testsrc=duration=60:size=640x360:rate=60", None)
        .unwrap();
    let told = |e: &PlayerEvent| matches!(e, PlayerEvent::Property { name, .. } if name == "decoder-overwhelmed");
    wait_for(&rx, 40, "word that nothing keeps up", told);
    std::thread::sleep(Duration::from_secs(4));
    assert!(!rx.try_iter().any(|e| told(&e)), "told twice");
}

/// Whoever chose a decoder in `mpv.conf` keeps it, and the switch in Settings still turns it off.
#[test]
fn a_decoder_in_mpv_conf_stands() {
    let Some(dll) = library() else { return };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("own-decoder");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mpv.conf"), "hwdec=nvdec\nscale=spline36\n").unwrap();
    let options = PlayerOptions {
        config_dir: Some(dir),
        ..PlayerOptions::default()
    };
    let p = Player::new(&[dll], options, |_| {}).unwrap();
    for (asked, has) in [("auto-safe", "nvdec"), ("no", "no"), ("auto-safe", "nvdec")] {
        p.set_property("hwdec", asked).unwrap();
        assert_eq!(p.get_property("hwdec").unwrap().as_deref(), Some(has));
    }
}

/// A film of silence, `secs` long, whole at once.
fn wave(secs: u32) -> Vec<u8> {
    let per_sec = 64_000u32;
    let data = per_sec * secs;
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + data).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend((per_sec / 4).to_le_bytes());
    file.extend(per_sec.to_le_bytes());
    file.extend(4u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend(data.to_le_bytes());
    file.resize(file.len() + data as usize, 0);
    file
}

/// Two episodes from a server that counts who asks for the second one (and who does with a key),
/// takes `slow` to answer it, and says while one of its connections is still open.
struct Evening {
    first: String,
    second: String,
    asked: Arc<AtomicUsize>,
    keyed: Arc<AtomicUsize>,
    open: Arc<AtomicUsize>,
}

fn evening(slow: Duration, second_secs: u32) -> Evening {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (asked, open) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let keyed = Arc::new(AtomicUsize::new(0));
    let (counts, opens) = (Arc::clone(&asked), Arc::clone(&open));
    let keys = Arc::clone(&keyed);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let (counts, opens) = (Arc::clone(&counts), Arc::clone(&opens));
            let keys = Arc::clone(&keys);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).ok();
                let second = line.contains("/second");
                let (mut from, mut rest) = (0, String::new());
                while reader.read_line(&mut rest).is_ok_and(|n| n > 2) {
                    let lower = rest.to_ascii_lowercase();
                    if let Some(range) = lower.strip_prefix("range: bytes=") {
                        let start = range.split('-').next().unwrap_or_default();
                        from = start.trim().parse().unwrap_or(0);
                    }
                    if second && lower.starts_with("authorization:") {
                        keys.fetch_add(1, Ordering::SeqCst);
                    }
                    rest.clear();
                }
                if second {
                    counts.fetch_add(1, Ordering::SeqCst);
                    opens.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(slow);
                }
                let body = wave(if second { second_secs } else { 4 });
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\nConnection: close\r\n\r\n",
                    body.len() - from,
                    body.len() - 1,
                    body.len()
                );
                stream.write_all(head.as_bytes()).ok();
                // In pieces: Windows takes one large send whole, read or not.
                for piece in body[from..].chunks(64 * 1024) {
                    if stream.write_all(piece).is_err() {
                        break;
                    }
                }
                if second {
                    opens.fetch_sub(1, Ordering::SeqCst);
                }
            });
        }
    });
    Evening {
        first: format!("{base}/first.wav"),
        second: format!("{base}/second.wav"),
        asked,
        keyed,
        open,
    }
}

/// Waits until `done`, failing after 10 s.
fn until(what: &str, done: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < limit, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn is_at_end(e: &PlayerEvent) -> bool {
    matches!(e, PlayerEvent::Property { name, value } if name == "eof-reached" && *value == true)
}

/// Predictive Preloading (`docs/predictive-preloading.md`): the next episode is opened and loaded
/// behind the one playing, which still ends by itself, and starts without asking anybody again.
#[test]
fn the_next_episode_is_loaded_behind_this_one_and_starts_at_once() {
    let Some((p, rx)) = player() else { return };
    let slow = Duration::from_secs(1);
    let night = evening(slow, 60);
    p.load(&night.first, Some(0.0)).unwrap();
    wait_for(&rx, 20, "the first episode", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert!(p.load_next(&night.second).unwrap());
    until("the next one is asked for", || {
        night.asked.load(Ordering::SeqCst) > 0
    });

    // The end stays the end: nothing starts by itself behind the page's card.
    wait_for(&rx, 20, "the end", is_at_end);
    std::thread::sleep(slow + Duration::from_millis(500));
    let path = || p.get_property("path").unwrap().unwrap_or_default();
    assert_eq!(path(), night.first);

    let asked = night.asked.load(Ordering::SeqCst);
    let started = Instant::now();
    p.load(&night.second, Some(0.0)).unwrap();
    wait_for(&rx, 20, "the next episode", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert!(started.elapsed() < slow, "it was opened anew");
    assert_eq!(path(), night.second);
    assert_eq!(night.asked.load(Ordering::SeqCst), asked, "asked again");
}

/// Somebody left, or picked another title: what was loaded for later is let go of, with its
/// connection.
#[test]
fn what_was_loaded_for_later_goes_with_a_stop_or_another_title() {
    let Some((p, rx)) = player() else { return };
    // Larger than what the sockets hold by themselves, and than mpv may load.
    let night = evening(Duration::ZERO, 3600);
    let begin = || {
        p.load(&night.first, Some(0.0)).unwrap();
        wait_for(&rx, 20, "the first episode", |e| {
            *e == PlayerEvent::PlaybackRestart
        });
        p.set_property("demuxer-max-bytes", "1MiB").unwrap();
        assert!(p.load_next(&night.second).unwrap());
        until("the next one is being loaded", || {
            night.open.load(Ordering::SeqCst) > 0
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(night.open.load(Ordering::SeqCst) > 0);
    };
    begin();
    p.stop().unwrap();
    until("the stop let go of it", || {
        night.open.load(Ordering::SeqCst) == 0
    });

    begin();
    p.load(CLIP, None).unwrap();
    until("another title let go of it", || {
        night.open.load(Ordering::SeqCst) == 0
    });

    // It was to start, and somebody left at that very moment.
    begin();
    p.load(&night.second, None).unwrap();
    p.stop().unwrap();
    until("a stop right after let go of it", || {
        night.open.load(Ordering::SeqCst) == 0
    });
}

/// The film needs the connection again: the next one is no longer to come, and Smart Buffer has its
/// say again.
#[test]
fn what_waits_can_be_called_off() {
    let Some((p, rx)) = player() else { return };
    let night = evening(Duration::ZERO, 60);
    let of = |name| p.get_property(name).unwrap().unwrap();
    p.set_buffer(Buffer {
        ahead: Ahead::Most,
        wait: 1.0,
    })
    .unwrap();
    let most = of("demuxer-max-bytes");
    p.load(&night.first, Some(0.0)).unwrap();
    wait_for(&rx, 20, "the first episode", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert!(p.load_next(&night.second).unwrap());
    assert_ne!(of("demuxer-max-bytes"), most);
    let asked = || night.asked.load(Ordering::SeqCst);
    until("the next one is asked for", || asked() > 0);
    std::thread::sleep(Duration::from_millis(300));
    p.drop_next().unwrap();
    assert_eq!(of("playlist-count"), "1");
    assert_eq!(of("path"), night.first);
    assert_eq!(of("demuxer-max-bytes"), most);

    // Near the end again. What mpv still holds of it may be cut off by now.
    let before = asked();
    assert!(p.load_next(&night.second).unwrap());
    p.load(&night.second, Some(0.0)).unwrap();
    wait_for(&rx, 20, "the next episode", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert_eq!(of("path"), night.second);
    assert!(asked() > before, "it went on from what was let go of");
}

/// mpv sends the headers it has with whatever it asks for: a film's key never goes to the server of
/// what is opened behind it, nor to that of what still waits when another film brings one.
#[test]
fn a_films_key_never_goes_with_what_is_opened_behind_it() {
    let Some((p, rx)) = player() else { return };
    let night = evening(Duration::ZERO, 60);
    let key = "Authorization: Bearer key";
    p.set_property("http-header-fields", key).unwrap();
    p.load(&night.first, Some(0.0)).unwrap();
    wait_for(&rx, 20, "the first episode", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert!(!p.load_next(&night.second).unwrap(), "the key is still on");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(night.asked.load(Ordering::SeqCst), 0);

    p.set_property("http-header-fields", "").unwrap();
    assert!(p.load_next(&night.second).unwrap());
    until("the next one is asked for", || {
        night.asked.load(Ordering::SeqCst) > 0
    });
    let waiting = || p.get_property("playlist-count").unwrap().unwrap();
    assert_eq!(waiting(), "2");
    p.set_property("http-header-fields", key).unwrap();
    assert_eq!(waiting(), "1", "only the film is left");
    assert_eq!(night.keyed.load(Ordering::SeqCst), 0);
}

/// Two episodes are loaded at once for a while: the one waiting takes no more memory than a film
/// does on a good connection, whatever Smart Buffer asked for the one playing.
#[test]
fn what_waits_takes_no_more_than_the_usual_memory() {
    let Some((p, rx)) = player() else { return };
    let night = evening(Duration::ZERO, 60);
    let limit = || p.get_property("demuxer-max-bytes").unwrap().unwrap();
    let usual = limit();
    let ask = |ahead| p.set_buffer(Buffer { ahead, wait: 1.0 }).unwrap();
    ask(Ahead::Most);
    let most = limit();
    assert_ne!(most, usual);
    p.load(&night.first, Some(0.0)).unwrap();
    wait_for(&rx, 20, "the first episode", |e| {
        *e == PlayerEvent::PlaybackRestart
    });
    assert!(p.load_next(&night.second).unwrap());
    assert_eq!(limit(), usual);
    // The connection got worse meanwhile: kept for the film that comes.
    ask(Ahead::More);
    assert_eq!(limit(), usual);
    ask(Ahead::Most);
    p.load(&night.second, Some(0.0)).unwrap();
    assert_eq!(limit(), most);
}
