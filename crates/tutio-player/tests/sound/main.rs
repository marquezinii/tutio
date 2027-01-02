//! How Tutio sounds on Windows, measured: film-like clips (`clips.rs`) go through the libmpv the
//! app ships, driven as the app drives it, into a file, and a loudness meter (`meter.rs`) reads
//! the result. No sound card and no ears involved. The numbers and what they led to are in
//! `docs/som.md`. To see the tables again:
//!
//!   cargo test --release -p tutio-player --test sound -- --nocapture --test-threads 1
//!
//! Android's and the browser's players do the same work in their own code; `sound-cases.json`
//! (written here with `TUTIO_SOUND_WRITE=1`) holds all three to the same results.
#![cfg(windows)]

mod clips;
mod meter;

use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use clips::{ACTION, AFTER, Film, TALK, WHISPER, read_wav, write_wav};
use meter::Sound;
use serde_json::{Value, json};
use tutio_player::{Player, PlayerEvent, PlayerOptions};

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// A file of this run's own.
fn tmp(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sound");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!(
        "{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// A clip on disk, gone with the value.
struct Clip(PathBuf);

impl Clip {
    fn new(sound: &Sound, sides: bool) -> Self {
        let path = tmp("clip.wav");
        write_wav(&path, sound, sides);
        Self(path)
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn mode(name: &str) -> tutio_player::Sound {
    let path = format!("{REPO}/crates/tutio-core/src/sound.json");
    let all: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    serde_json::from_value(all[name].clone()).expect("tutio-core's numbers fit the player")
}

/// The player writing to a file what it would send to a sound card with `speakers` (`stereo`,
/// `5.1`) at 48 kHz, which is what Windows' mixer usually runs at.
struct Studio {
    player: Player,
    events: Receiver<PlayerEvent>,
    out: PathBuf,
}

impl Studio {
    fn new(speakers: &str) -> Self {
        Self::with(speakers, PlayerOptions::default())
    }

    /// mpv by itself: what Tutio did before.
    fn before() -> Self {
        let plain = PlayerOptions {
            plain_sound: true,
            ..PlayerOptions::default()
        };
        Self::with("stereo", plain)
    }

    fn with(speakers: &str, options: PlayerOptions) -> Self {
        let studio = Self::fresh(speakers, options);
        // The first surround film tells the player how many speakers there are.
        let silence = Sound {
            rate: 48000,
            channels: vec![vec![0.0; 24000]; 6],
        };
        studio.record(&Clip::new(&silence, false).0);
        studio
    }

    /// A player that knows nothing of the speakers yet.
    fn fresh(speakers: &str, options: PlayerOptions) -> Self {
        let dll = PathBuf::from(REPO).join("apps/desktop/src-tauri/lib/libmpv-2.dll");
        assert!(
            dll.exists(),
            "{} missing: run `pwsh scripts/fetch-libmpv.ps1` first",
            dll.display()
        );
        let (tx, events) = channel();
        let player = Player::new(&[dll], options, move |e| {
            let _ = tx.send(e);
        })
        .expect("libmpv starts");
        let studio = Self {
            player,
            events,
            out: tmp("out.wav"),
        };
        for (k, v) in [
            ("vo", "null"),
            ("ao", "pcm"),
            ("ao-pcm-file", studio.out.to_str().unwrap()),
            ("audio-format", "float"),
            ("audio-channels", speakers),
            ("audio-samplerate", "48000"),
            // Each file into an output of its own, so into a recording of its own.
            ("gapless-audio", "no"),
        ] {
            studio
                .player
                .set_property(k, v)
                .unwrap_or_else(|e| panic!("{k}={v}: {e}"));
        }
        studio
    }

    fn wait(&self, what: &str, mut want: impl FnMut(&PlayerEvent) -> bool) {
        loop {
            match self.events.recv_timeout(Duration::from_secs(60)) {
                Ok(e) if want(&e) => return,
                Ok(PlayerEvent::EndFile { reason, error }) if reason == "error" => {
                    panic!("{error:?} waiting for {what}")
                }
                Ok(_) => {}
                Err(_) => panic!("no {what} in a minute"),
            }
        }
    }

    fn play(&self, clip: &Path) {
        self.player.load(clip.to_str().unwrap(), None).unwrap();
    }

    fn end(&self) -> Sound {
        self.wait("end", |e| {
            matches!(e, PlayerEvent::Property { name, value } if name == "eof-reached" && *value == true)
        });
        self.player.command(&["stop"]).unwrap();
        self.wait("stop", |e| matches!(e, PlayerEvent::EndFile { .. }));
        // The output closes (and the file is whole) once the player is idle.
        for tries in 0.. {
            if self
                .player
                .get_property("audio-out-params")
                .unwrap()
                .is_none()
            {
                break;
            }
            assert!(tries < 2000, "the output stayed open");
            std::thread::sleep(Duration::from_millis(5));
        }
        read_wav(&self.out)
    }

    fn record(&self, clip: &Path) -> Sound {
        self.play(clip);
        self.end()
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.out);
    }
}

/// What came out of a film, taken apart into its voice and everything else.
struct Heard {
    whole: Sound,
    voice: Sound,
    rest: Sound,
}

impl Heard {
    /// Played twice, the second time with everything but the voice upside down: half the sum of
    /// the two is the voice as it came out, half the difference the rest (Hagerman and Olofsson's
    /// way to measure hearing aids). The filters follow the level, which is the same both times.
    fn of(studio: &Studio, film: &Film, sides: bool) -> Self {
        let whole = studio.record(&Clip::new(&film.voice.mixed(&film.rest, 1.0), sides).0);
        let flipped = studio.record(&Clip::new(&film.voice.mixed(&film.rest, -1.0), sides).0);
        Self {
            voice: whole.mixed(&flipped, 1.0).scaled(0.5),
            rest: whole.mixed(&flipped, -1.0).scaled(0.5),
            whole,
        }
    }

    fn of_film(film: &Film) -> Self {
        Self {
            whole: film.voice.mixed(&film.rest, 1.0),
            voice: film.voice.clone(),
            rest: film.rest.clone(),
        }
    }

    /// Loudness of the voice in a passage, away from its edges.
    fn voice_at(&self, t: (f64, f64)) -> f64 {
        self.voice.between(t.0 + 0.5, t.1 - 0.2).loudness()
    }

    /// How far the voice is over everything else in a passage, LU.
    fn over_rest(&self, t: (f64, f64)) -> f64 {
        self.voice_at(t) - self.rest.between(t.0 + 0.5, t.1 - 0.2).loudness()
    }

    fn loud(&self, t: (f64, f64)) -> f64 {
        self.whole.between(t.0 + 0.5, t.1 - 0.2).loudness()
    }

    /// Loudness of the voice in the conversation right after the action, from its second second on.
    fn back_after_action(&self) -> f64 {
        self.voice.between(AFTER.0 + 1.0, AFTER.0 + 2.2).loudness()
    }

    /// How much the voice's own gain moves within one steady conversation, dB: the breathing of
    /// a filter that follows the level too closely.
    fn breathing(&self, film: &Film) -> f64 {
        let t = (TALK.0 + 0.5, TALK.1);
        let was = film.voice.between(t.0, t.1).momentary();
        let is = self.voice.between(t.0, t.1).momentary();
        let gains = was
            .iter()
            .zip(&is)
            .filter(|(w, _)| **w > -34.0)
            .map(|(w, i)| i - w);
        let (lo, hi) = gains.fold((f64::MAX, f64::MIN), |(lo, hi), g| (lo.min(g), hi.max(g)));
        hi - lo
    }

    fn row(&self, name: &str, film: &Film) {
        println!(
            "| {name} | {:.1} | {:.1} | {:.1} | {} | {:.1} | {:.1} | {:.1} | {:+.1} | {:+.1} | {:.1} |",
            self.whole.loudness(),
            self.whole.range(),
            self.whole.true_peak(),
            self.whole.over(),
            self.voice_at(WHISPER),
            self.loud(TALK),
            self.loud(ACTION),
            self.over_rest(TALK),
            self.over_rest(ACTION),
            self.breathing(film),
        );
    }
}

fn header(title: &str) {
    println!("\n{title}\n");
    println!(
        "| | Loudness (LUFS) | Range (LU) | True peak (dBTP) | Samples over 0 dBFS | Whisper (LUFS) | Conversation (LUFS) | Action (LUFS) | Voice over the rest, conversation | Voice over the rest, action | Breathing (dB) |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
}

/// The filter behind "even out the volume", before the modes.
const OLD_SWITCH: &str = "lavfi=[dynaudnorm=f=150:g=15:p=0.6]";

#[test]
fn the_meter_agrees_with_the_standard() {
    let tone = |rate: u32, secs: f64, hz: f64, phase: f64, amp: f64| -> Vec<f32> {
        (0..(secs * f64::from(rate)) as usize)
            .map(|i| (amp * (2.0 * PI * hz * i as f64 / f64::from(rate) + phase).sin()) as f32)
            .collect()
    };
    let near = |what: &str, got: f64, want: f64, by: f64| {
        assert!((got - want).abs() <= by, "{what}: {got:.2}, not {want}");
    };
    // EBU Tech 3341, cases 1 and 2, and the same at the other common rate.
    for (rate, dbfs) in [(48000, -23.0), (48000, -33.0), (44100, -23.0)] {
        let c = tone(rate, 20.0, 1000.0, 0.0, 10f64.powf(dbfs / 20.0));
        let s = Sound {
            rate,
            channels: vec![c.clone(), c],
        };
        near("loudness", s.loudness(), dbfs, 0.1);
    }
    // Case 6: 5.0 at -28 in front, -24 in the centre, -30 behind is -23.
    let at = |db: f64| tone(48000, 20.0, 1000.0, 0.0, 10f64.powf(db / 20.0));
    let s = Sound {
        rate: 48000,
        channels: vec![
            at(-28.0),
            at(-28.0),
            at(-24.0),
            vec![0.0; 960_000],
            at(-30.0),
            at(-30.0),
        ],
    };
    near("5.0 loudness", s.loudness(), -23.0, 0.1);
    // Tech 3342, case 1: 20 s at -20 then 20 s at -30 is a range of 10.
    let two: Vec<f32> = at(-20.0).into_iter().chain(at(-30.0)).collect();
    let s = Sound {
        rate: 48000,
        channels: vec![two.clone(), two],
    };
    near("range", s.range(), 10.0, 1.0);
    // Tech 3341, case 16: a wave that peaks between its samples.
    let c = tone(48000, 1.0, 12000.0, PI / 4.0, 0.5);
    let s = Sound {
        rate: 48000,
        channels: vec![c.clone(), c],
    };
    near("sample peak", s.peak(), -9.0, 0.1);
    near("true peak", s.true_peak(), -6.0, 0.3);
}

/// The film in 5.1 on two speakers: the case of almost everyone, and where today's mpv distorts.
#[test]
fn a_film_in_surround_on_two_speakers() {
    let film = Film::new(48000);
    let studio = Studio::new("stereo");
    header("5.1 on two speakers, 48 kHz");
    let source = Heard::of_film(&film);
    source.row("The file itself, in 5.1", &film);

    let plain = Studio::before();
    let mpv = Heard::of(&plain, &film, false);
    mpv.row("Before: mpv alone", &film);
    plain.player.set_property("volume", "130").unwrap();
    Heard::of(&plain, &film, false).row("Before: mpv alone at 130 %", &film);
    plain.player.set_property("volume", "100").unwrap();
    plain.player.set_property("af", OLD_SWITCH).unwrap();
    let old = Heard::of(&plain, &film, false);
    old.row("Before: \"even out the volume\"", &film);

    let play = |name: &str, volume: &str| {
        studio.player.set_property("volume", volume).unwrap();
        studio.player.set_sound(mode(name));
        Heard::of(&studio, &film, false)
    };
    let original = play("original", "100");
    original.row("Original", &film);
    let louder = play("original", "130");
    louder.row("Original at 130 %", &film);
    let voices = play("voices", "100");
    voices.row("Clearer voices", &film);
    let even = play("even", "100");
    even.row("Even volume", &film);
    let night = play("night", "100");
    night.row("Night", &film);

    // The defect, as it was: past full scale in the loud scenes, at 100 % already.
    assert!(mpv.whole.over() > 0 && mpv.whole.true_peak() > 0.0);
    // And as it is: nothing past it, at any volume, in any mode.
    for heard in [&original, &louder, &voices, &even, &night] {
        assert_eq!(heard.whole.over(), 0);
        assert!(heard.whole.true_peak() < 0.0, "{}", heard.whole.true_peak());
    }
    // Original is the standard fold and nothing else: every quieter passage sample for sample.
    let gap = |a: &Sound, b: &Sound| {
        a.between(0.0, ACTION.0 - 0.1)
            .mixed(&b.between(0.0, ACTION.0 - 0.1), -1.0)
            .peak()
    };
    assert!(
        gap(&original.whole, &mpv.whole) < -100.0,
        "{}",
        gap(&original.whole, &mpv.whole)
    );
    // The fold doesn't bury the voice (that idea was measured and dropped).
    assert!((original.over_rest(TALK) - source.over_rest(TALK)).abs() < 0.6);

    // Clearer voices: over the music and over an action scene, without touching how it breathes.
    assert!(voices.over_rest(TALK) > original.over_rest(TALK) + 4.0);
    assert!(voices.over_rest(ACTION) > original.over_rest(ACTION) + 12.0);
    assert!(voices.breathing(&film) < 0.2);
    // Even volume: the whisper comes up and the action down, close to a conversation that stays as
    // loud as it was, with the music under it as it was. More is left of the film than in Night.
    assert!(even.voice_at(WHISPER) > original.voice_at(WHISPER) + 4.0);
    let climb = |h: &Heard| h.loud(ACTION) - h.loud(TALK);
    assert!(climb(&even) < climb(&original) - 9.0);
    assert!(climb(&even) > climb(&night) + 1.0);
    assert!((even.loud(TALK) - original.loud(TALK)).abs() < 1.5);
    assert!((even.over_rest(TALK) - original.over_rest(TALK)).abs() < 1.0);
    assert!(even.over_rest(ACTION) > 0.0);
    assert!(even.back_after_action() > original.back_after_action() - 1.0);
    assert!((8.0..13.0).contains(&even.whole.range()));
    assert!(even.breathing(&film) < night.breathing(&film));
    // Night: the whisper comes up, the action comes down to the conversation.
    assert!(night.voice_at(WHISPER) > original.voice_at(WHISPER) + 5.0);
    assert!(night.loud(ACTION) - night.loud(TALK) < 4.0);
    assert!(night.whole.range() < 8.0);
    assert!(night.whole.peak() <= -11.9, "{}", night.whole.peak());
    assert!(night.breathing(&film) < old.breathing(&film));
    // Changing modes in a conversation is no jump in volume.
    for heard in [&voices, &even, &night] {
        let step = heard.loud(TALK) - original.loud(TALK);
        assert!(step.abs() < 2.5, "{step}");
    }
}

/// The gain `after` gave to `before`, dB, ten a second, where `before` is loud enough to hear.
fn gains(before: &Sound, after: &Sound) -> Vec<Option<f64>> {
    before
        .momentary()
        .iter()
        .zip(after.momentary())
        .map(|(b, a)| (*b > -50.0).then_some(a - b))
        .collect()
}

/// How fast the gain comes back up and goes down, dB in half a second (95 % of the time, less).
/// Coming back up is what is heard as breathing; going down is a loud scene held back.
fn drift(gains: &[Option<f64>]) -> (f64, f64) {
    let steps: Vec<f64> = gains
        .windows(6)
        .filter_map(|w| Some(w[5]? - w[0]?))
        .collect();
    let most = |sign: f64| {
        let mut one: Vec<f64> = steps.iter().map(|s| (s * sign).max(0.0)).collect();
        one.sort_by(f64::total_cmp);
        one[((one.len() - 1) as f64 * 0.95) as usize]
    };
    (most(1.0), most(-1.0))
}

/// A real film's own 5.1 sound, on two speakers, then folded to stereo beforehand as the web's
/// releases are. Not for CI, which has no film: `TUTIO_SOUND_FILM` names a 5.1 WAV in 32-bit
/// float at 48 kHz (`docs/som.md`). The centre counts as the voice, as it does for the modes.
#[test]
#[ignore = "needs a film"]
fn a_real_film() {
    let path = std::env::var("TUTIO_SOUND_FILM").expect("TUTIO_SOUND_FILM names a WAV");
    let all = read_wav(Path::new(&path));
    assert_eq!((all.channels.len(), all.rate), (6, 48000), "5.1 at 48 kHz");
    let only = |centre: bool| Sound {
        rate: all.rate,
        channels: all
            .channels
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if (i == 2) == centre {
                    c.clone()
                } else {
                    vec![0.0; c.len()]
                }
            })
            .collect(),
    };
    let surround = Film {
        voice: only(true),
        rest: only(false),
    };
    let stereo = surround.in_stereo();
    // A stereo release was mixed to fit: not past full scale by itself.
    let fit = 10f64.powf((-1.0 - stereo.voice.mixed(&stereo.rest, 1.0).peak().max(-1.0)) / 20.0);
    let stereo = Film {
        voice: stereo.voice.scaled(fit as f32),
        rest: stereo.rest.scaled(fit as f32),
    };
    for (title, film) in [("5.1 on two speakers", surround), ("Stereo", stereo)] {
        let studio = Studio::new("stereo");
        let plain = Studio::before();
        let before = Heard::of(&plain, &film, false);
        println!("\n{title}\n");
        println!(
            "| | Loudness (LUFS) | Range (LU) | True peak (dBTP) | Samples over 0 dBFS | Voice over the rest | Voice's gain in 0.5 s, up and down (dB) | The rest's |"
        );
        println!("|---|---|---|---|---|---|---|---|");
        let row = |name: &str, h: &Heard| {
            let voice = drift(&gains(&before.voice, &h.voice));
            let rest = drift(&gains(&before.rest, &h.rest));
            // Only while the voice speaks.
            let mut over: Vec<f64> = before
                .voice
                .momentary()
                .iter()
                .zip(h.voice.momentary().iter().zip(h.rest.momentary()))
                .filter(|(was, _)| **was > -40.0)
                .map(|(_, (v, r))| v - r)
                .collect();
            over.sort_by(f64::total_cmp);
            println!(
                "| {name} | {:.1} | {:.1} | {:+.1} | {} | {:+.1} | {:.1}, {:.1} | {:.1}, {:.1} |",
                h.whole.loudness(),
                h.whole.range(),
                h.whole.true_peak(),
                h.whole.over(),
                over[over.len() / 2],
                voice.0,
                voice.1,
                rest.0,
                rest.1,
            );
        };
        row("Before", &before);
        plain.player.set_property("volume", "130").unwrap();
        row("Before at 130 %", &Heard::of(&plain, &film, false));
        plain.player.set_property("volume", "100").unwrap();
        plain.player.set_property("af", OLD_SWITCH).unwrap();
        row(
            "Before: \"even out the volume\"",
            &Heard::of(&plain, &film, false),
        );
        for (title, name, volume) in [
            ("Original", "original", "100"),
            ("Original at 130 %", "original", "130"),
            ("Clearer voices", "voices", "100"),
            ("Even volume", "even", "100"),
            ("Night", "night", "100"),
        ] {
            studio.player.set_property("volume", volume).unwrap();
            studio.player.set_sound(mode(name));
            let heard = Heard::of(&studio, &film, false);
            row(title, &heard);
            assert_eq!(heard.whole.over(), 0, "{title}");
            assert!(heard.whole.true_peak() < 0.0, "{title}");
        }
    }
}

/// The same film as the stereo track most web releases carry.
#[test]
fn a_film_in_stereo() {
    let film = Film::new(48000).in_stereo();
    let studio = Studio::new("stereo");
    header("Stereo file, 48 kHz");
    let source = Heard::of_film(&film);
    let plain = Studio::before();
    plain.player.set_property("af", OLD_SWITCH).unwrap();
    let old = Heard::of(&plain, &film, false);
    old.row("Before: \"even out the volume\"", &film);
    let play = |name: &str, volume: &str| {
        studio.player.set_property("volume", volume).unwrap();
        studio.player.set_sound(mode(name));
        Heard::of(&studio, &film, false)
    };
    let original = play("original", "100");
    original.row("Original", &film);
    let louder = play("original", "130");
    louder.row("Original at 130 %", &film);
    let voices = play("voices", "100");
    voices.row("Clearer voices", &film);
    let even = play("even", "100");
    even.row("Even volume", &film);
    let night = play("night", "100");
    night.row("Night", &film);

    // At 100 % the file reaches the sound card bit by bit.
    assert_eq!(original.whole.channels, source.whole.channels);
    // Louder than the file, still nothing distorts.
    assert!(louder.loud(TALK) > original.loud(TALK) + 6.5);
    for heard in [&louder, &voices, &even, &night] {
        assert_eq!(heard.whole.over(), 0);
        assert!(heard.whole.true_peak() < 0.0, "{}", heard.whole.true_peak());
    }
    // The voice can't be taken out of a stereo mix; the loud scenes can come closer to it.
    let climb = |h: &Heard| h.loud(ACTION) - h.loud(TALK);
    assert!(climb(&voices) < climb(&original) - 6.0);
    assert!(climb(&even) < climb(&original) - 9.0);
    assert!(climb(&night) < climb(&even));
    // The loud scenes come down as in Clearer voices; only Even brings the quiet lines up too.
    assert!(even.voice_at(WHISPER) > voices.voice_at(WHISPER) + 3.0);
    assert!(even.back_after_action() > original.back_after_action() - 1.0);
    assert!((even.loud(TALK) - original.loud(TALK)).abs() < 1.5);
    assert!(even.breathing(&film) < night.breathing(&film));
    assert!(night.voice_at(WHISPER) > original.voice_at(WHISPER) + 5.0);
    assert!(night.breathing(&film) < old.breathing(&film));
    for heard in [&voices, &even, &night] {
        let step = heard.loud(TALK) - original.loud(TALK);
        assert!(step.abs() < 2.5, "{step}");
    }
}

/// A receiver or soundbar that takes every channel: the modes work on the channels, unfolded.
#[test]
fn a_film_in_surround_on_a_surround_system() {
    let film = Film::new(48000);
    let studio = Studio::new("5.1");
    header("5.1 on a 5.1 system, 48 kHz");
    let play = |name: &str| {
        studio.player.set_sound(mode(name));
        Heard::of(&studio, &film, false)
    };
    let original = play("original");
    original.row("Original", &film);
    let voices = play("voices");
    voices.row("Clearer voices", &film);
    let even = play("even");
    even.row("Even volume", &film);
    let night = play("night");
    night.row("Night", &film);
    assert_eq!(
        original.whole.channels,
        film.voice.mixed(&film.rest, 1.0).channels
    );
    assert_eq!(voices.whole.channels.len(), 6);
    assert!(voices.over_rest(ACTION) > original.over_rest(ACTION) + 10.0);
    let climb = |h: &Heard| h.loud(ACTION) - h.loud(TALK);
    assert!(climb(&even) < climb(&original) - 8.0);
    assert!(even.voice_at(WHISPER) > original.voice_at(WHISPER) + 3.0);
    assert!(night.loud(ACTION) - night.loud(TALK) < 6.0);
    assert!(night.voice_at(WHISPER) > original.voice_at(WHISPER) + 3.0);
}

/// 7.1, 5.1 with the surrounds at the sides, stereo, mono, both sample rates, faster and slower:
/// nothing distorts, nothing gets lost, and no filter fails (mpv would drop it in silence).
#[test]
fn every_kind_of_file_plays_in_every_mode() {
    let studio = Studio::new("stereo");
    println!("\n| File | Mode | Speed | Loudness | True peak | Over |\n|---|---|---|---|---|---|");
    let tone = |rate: u32, hz: f64, db: f64| -> Vec<f32> {
        (0..rate as usize * 4)
            .map(|i| {
                (10f64.powf(db / 20.0) * (2.0 * PI * hz * i as f64 / f64::from(rate)).sin()) as f32
            })
            .collect()
    };
    // Every channel close to full scale at once, all in step: the worst case for a fold.
    let clip = |rate: u32, n: usize| Sound {
        rate,
        channels: vec![tone(rate, 500.0, -1.0); n],
    };
    for (name, n, sides, rate) in [
        ("mono", 1, false, 48000),
        ("stereo 44.1", 2, false, 44100),
        ("5.1", 6, false, 48000),
        ("5.1(side) 44.1", 6, true, 44100),
        ("7.1", 8, false, 48000),
    ] {
        let file = Clip::new(&clip(rate, n), sides);
        for m in ["original", "voices", "even", "night"] {
            for speed in ["1", "1.5"] {
                studio.player.set_sound(mode(m));
                studio.player.set_property("speed", speed).unwrap();
                let out = studio.record(&file.0);
                println!(
                    "| {name} | {m} | {speed} | {:.1} | {:.1} | {} |",
                    out.loudness(),
                    out.true_peak(),
                    out.over()
                );
                assert!(out.channels.len() <= 2, "{name}: not folded");
                assert_eq!(out.over(), 0, "{name} {m} {speed}");
                let secs = 4.0 / speed.parse::<f64>().unwrap();
                assert!(
                    (out.seconds() - secs).abs() < 0.1,
                    "{name} {m} {speed}: {} s",
                    out.seconds()
                );
                // The mode's filters are really there: a tone this loud comes out well under it.
                // (Clearer voices has no reason to turn a shouting centre channel down.)
                let quieter = matches!(m, "night" | "even") || (m == "voices" && n <= 2);
                assert_eq!(
                    out.loudness() < -5.0,
                    quieter,
                    "{name} {m} {speed}: {}",
                    out.loudness()
                );
            }
        }
    }
    studio.player.set_property("speed", "1").unwrap();
}

/// 44.1 kHz files on a 48 kHz mixer: what the conversion adds is far below hearing.
#[test]
fn resampling_is_clean() {
    let studio = Studio::new("stereo");
    for hz in [997.0, 10_000.0, 15_000.0, 18_000.0] {
        let c: Vec<f32> = (0..44100 * 4)
            .map(|i| (0.5 * (2.0 * PI * hz * f64::from(i) / 44100.0).sin()) as f32)
            .collect();
        let out = studio.record(
            &Clip::new(
                &Sound {
                    rate: 44100,
                    channels: vec![c.clone(), c],
                },
                false,
            )
            .0,
        );
        let x = out.between(1.0, 3.0).channels[0].clone();
        // The tone taken out by its own sine and cosine; the rest is what the conversion added.
        let w = 2.0 * PI * hz / 48000.0;
        let (mut s, mut k) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            s += f64::from(*v) * (w * i as f64).sin();
            k += f64::from(*v) * (w * i as f64).cos();
        }
        let n = x.len() as f64;
        let (s, k) = (2.0 * s / n, 2.0 * k / n);
        let left: f64 = x
            .iter()
            .enumerate()
            .map(|(i, v)| {
                (f64::from(*v) - s * (w * i as f64).sin() - k * (w * i as f64).cos()).powi(2)
            })
            .sum::<f64>()
            / n;
        let noise = 10.0 * (left / (0.125)).log10();
        let level = 20.0 * (s.hypot(k) / 0.5).log10();
        println!(
            "{hz} Hz, 44.1 to 48 kHz: level {level:+.2} dB, distortion and noise {noise:.0} dB"
        );
        assert!(noise < -80.0 && level.abs() < 0.5, "{hz}: {noise} {level}");
    }
}

/// Changing the mode, or crossing 100 %, while a film plays: no silence, no output closed and
/// opened again, no level outside the two modes'. Filters going in or out skip the 5 ms the
/// limiter was looking ahead; between two modes with filters nothing is skipped.
#[test]
fn changes_during_playback_leave_no_gap() {
    // A steady tone arriving at four times real time: the changes land all along it.
    let secs = 24.0;
    let tone = format!("sine=frequency=1000:sample_rate=48000:duration={secs},volume=-12dB");
    for (name, layout) in [("stereo", "stereo|c0=c0|c1=c0"), ("5.1", "5.1|FC=c0")] {
        let studio = Studio::new("stereo");
        studio.player.set_property("cache-pause", "no").unwrap();
        // As the app has it (mpv's default), so the recording is one file only if the output
        // stayed open all along.
        studio.player.set_property("gapless-audio", "weak").unwrap();
        studio.play(Path::new(&format!(
            "av://lavfi:{tone},pan={layout},arealtime=speed=4"
        )));
        let mut last = 0.0;
        // At this speed a step lasts about as long as new filters listen (`LISTEN`): after "original"
        // and its like, each step goes on up, or its level would be taken for a jump.
        for step in [
            "voices", "night", "original", "130", "115", "100", "night", "even", "voices",
            "original", "even",
        ] {
            studio.wait("position", |e| {
                matches!(e, PlayerEvent::Property { name, value }
                    if name == "time-pos" && value.as_f64().is_some_and(|t| t > last + 1.0 && { last = t; true }))
            });
            match step.parse::<u32>() {
                Ok(_) => studio.player.set_property("volume", step).unwrap(),
                Err(_) => studio.player.set_sound(mode(step)),
            }
        }
        assert!(
            last < secs - 1.0,
            "{name}: the last change came after the end"
        );
        let out = studio.end();
        // 5 ms windows (five turns of the tone): none silent, none far from its neighbour.
        let levels: Vec<f64> = out.channels[0]
            .as_chunks::<240>()
            .0
            .iter()
            .map(|w| {
                10.0 * (w.iter().map(|v| f64::from(v * v)).sum::<f64>() / 240.0)
                    .max(1e-12)
                    .log10()
            })
            .collect();
        // Around a change the level goes from the old one to the new one, never past either.
        let median = |w: &[f64]| {
            let mut w = w.to_vec();
            w.sort_by(f64::total_cmp);
            w[w.len() / 2]
        };
        let mut past = 0f64;
        for i in 44..levels.len() - 44 {
            let (was, will) = (
                median(&levels[i - 40..i - 10]),
                median(&levels[i + 10..i + 40]),
            );
            past = past
                .max(levels[i] - was.max(will))
                .max(was.min(will) - levels[i]);
        }
        println!(
            "{name}: {:.3} s of {secs}, {past:.1} dB past the levels around a change",
            out.seconds()
        );
        assert!(
            (out.seconds() - secs).abs() < 0.05,
            "{name}: {} s",
            out.seconds()
        );
        assert!(past < 1.5, "{name}: a jump of {past:.1} dB");
    }
}

/// mpv builds the filters again from the option on every seek and forgets the values it was given
/// since: a mode picked mid-film, or a volume moved past 100 %, must still be there after one.
#[test]
fn a_mode_picked_mid_film_is_still_there_after_a_seek() {
    let tone: Vec<f32> = (0..48000 * 20)
        .map(|i| (0.9 * (2.0 * PI * 500.0 * f64::from(i) / 48000.0).sin()) as f32)
        .collect();
    let file = |channels: usize| {
        let sound = Sound {
            rate: 48000,
            channels: vec![tone.clone(); channels],
        };
        Clip::new(&sound, false)
    };
    let tail = |out: &Sound| out.between(out.seconds() - 4.0, out.seconds()).loudness();
    for channels in [2, 6] {
        let file = file(channels);
        let studio = Studio::new("stereo");
        studio.player.set_sound(mode("night"));
        let night = tail(&studio.record(&file.0));
        for from in ["voices", "original"] {
            studio.player.set_sound(mode(from));
            // Paused, so the seek comes after the change and most of the film after the seek.
            studio.player.set_property("pause", "yes").unwrap();
            studio.player.load(file.0.to_str().unwrap(), None).unwrap();
            studio.wait("start", |e| *e == PlayerEvent::PlaybackRestart);
            std::thread::sleep(Duration::from_millis(400));
            studio.player.set_sound(mode("night"));
            std::thread::sleep(Duration::from_millis(400));
            studio.player.command(&["seek", "10", "absolute"]).unwrap();
            studio.wait("restart", |e| *e == PlayerEvent::PlaybackRestart);
            studio.player.set_property("pause", "no").unwrap();
            let after = tail(&studio.end());
            assert!(
                (after - night).abs() < 0.5,
                "{channels} channels, from {from}: {after:.1} LUFS after the seek, not {night:.1}"
            );
        }
    }
}

/// A stereo episode or trailer first, then the film in 5.1, the output open all along: mpv says
/// nothing new about it, and the film still has to be folded without distorting.
#[test]
fn a_surround_film_after_a_stereo_one_does_not_distort() {
    // At four times real time: the player finds out while the film goes on, as it does in the app.
    let film = |layout: &str| {
        format!(
            "av://lavfi:sine=frequency=500:sample_rate=48000:duration=8,volume=17dB,pan={layout},arealtime=speed=4"
        )
    };
    let stereo = film("stereo|c0=c0|c1=c0");
    let surround = film("5.1|FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0");
    let studio = Studio::fresh("stereo", PlayerOptions::default());
    studio.player.set_property("gapless-audio", "weak").unwrap();
    studio.play(Path::new(&stereo));
    studio.wait("end", |e| {
        matches!(e, PlayerEvent::Property { name, value } if name == "eof-reached" && *value == true)
    });
    studio.play(Path::new(&surround));
    studio.wait("the film", |e| *e == PlayerEvent::PlaybackRestart);
    let out = studio.end();
    // The film's own part, past the moment it takes to find out.
    let film = out.between(out.seconds() - 3.0, out.seconds());
    assert_eq!(film.over(), 0, "peak {:.1} dBTP", film.true_peak());
}

/// The reference the other two players are held to: tones in, levels out, in every mode.
#[test]
fn the_reference_cases_are_what_ffmpegs_filters_do() {
    let path = format!("{REPO}/crates/tutio-core/tests/sound-cases.json");
    let studio = Studio::new("stereo");
    // (length, centre, left and right), RMS dBFS; -120 is silence.
    let steady = |c: f64, s: f64| vec![(1.5, c, s)];
    let steps = vec![(1.0, -30.0, -45.0), (1.0, -30.0, -8.0), (2.5, -30.0, -45.0)];
    let mut cases = Vec::new();
    for m in ["original", "voices", "even", "night"] {
        for (layout, tones) in [
            ("5.1", steady(-50.0, -120.0)),
            ("5.1", steady(-30.0, -40.0)),
            ("5.1", steady(-24.0, -14.0)),
            ("5.1", steady(-9.0, -4.0)),
            ("5.1", steps.clone()),
            ("stereo", steady(-120.0, -50.0)),
            ("stereo", steady(-120.0, -30.0)),
            ("stereo", steady(-120.0, -10.0)),
            (
                "stereo",
                vec![
                    (1.0, -120.0, -40.0),
                    (1.0, -120.0, -10.0),
                    (2.5, -120.0, -40.0),
                ],
            ),
        ] {
            let tone = |hz: f64, which: fn(&(f64, f64, f64)) -> f64| -> Vec<f32> {
                let mut out = Vec::new();
                for t in &tones {
                    let k = 10f64.powf(which(t) / 20.0) * std::f64::consts::SQRT_2;
                    let from = out.len();
                    out.extend(
                        (from..from + (t.0 * 48000.0) as usize)
                            .map(|i| (k * (2.0 * PI * hz * i as f64 / 48000.0).sin()) as f32),
                    );
                }
                out
            };
            let (centre, side) = (tone(1000.0, |t| t.1), tone(3000.0, |t| t.2));
            let none = vec![0f32; side.len()];
            let channels = if layout == "5.1" {
                vec![side.clone(), side, centre, none.clone(), none.clone(), none]
            } else {
                vec![side.clone(), side]
            };
            studio.player.set_sound(mode(m));
            let out = studio.record(
                &Clip::new(
                    &Sound {
                        rate: 48000,
                        channels,
                    },
                    false,
                )
                .0,
            );
            let end: f64 = tones.iter().map(|t| t.0).sum();
            let heard: Vec<Value> = [
                0.05, 0.2, 0.5, 0.95, 1.02, 1.05, 1.2, 1.45, 1.95, 2.05, 2.2, 2.5, 3.0, 4.0,
            ]
            .into_iter()
            .filter(|at| *at < end)
            .map(|at| {
                let to = (at * 48000.0) as usize;
                let w = &out.channels[0][to - 960..to];
                let rms = 10.0
                    * (w.iter().map(|v| f64::from(v * v)).sum::<f64>() / 960.0)
                        .max(1e-12)
                        .log10();
                json!([at, (rms * 100.0).round() / 100.0])
            })
            .collect();
            cases.push(json!({
                "mode": m, "layout": layout,
                "tones": tones.iter().map(|t| json!([t.0, t.1, t.2])).collect::<Vec<_>>(),
                "heard": heard,
            }));
        }
    }
    if std::env::var("TUTIO_SOUND_WRITE").is_ok() {
        let lines: Vec<String> = cases.iter().map(|c| format!("  {c}")).collect();
        std::fs::write(&path, format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
        return;
    }
    let kept: Vec<Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept.len(), cases.len());
    for (kept, now) in kept.iter().zip(&cases) {
        assert_eq!(
            (&kept["mode"], &kept["layout"], &kept["tones"]),
            (&now["mode"], &now["layout"], &now["tones"])
        );
        for (a, b) in kept["heard"]
            .as_array()
            .unwrap()
            .iter()
            .zip(now["heard"].as_array().unwrap())
        {
            let (a1, b1) = (a[1].as_f64().unwrap(), b[1].as_f64().unwrap());
            assert!((a1 - b1).abs() < 0.1, "{}: {a} kept, {b} now", now);
        }
    }
}
