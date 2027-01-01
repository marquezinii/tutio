//! Decoder AutoTune (`docs/decoder-autotune.md`): which way of decoding and drawing keeps up with
//! each kind of film on this computer, found out while the film plays and remembered.
//!
//! A film that loses frames has one of two reasons: its pictures are decoded too slowly, or drawn
//! too slowly. They look the same and ask for opposite things, so [`Tuner`] asks mpv how long
//! drawing takes before it changes anything. Pure: no mpv, no clock, no disk; `lib.rs` carries out
//! what it answers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What mpv calls the graphics card's decoder (its own choice among the safe ones, and the
/// processor for what none of them takes), and the processor's.
pub(crate) const GPU: &str = "auto-safe";
pub(crate) const CPU: &str = "no";

/// Drawing at its lightest: mpv's own `fast` profile. On a slow graphics card it is what makes the
/// difference; the picture is a little softer.
pub(crate) const LIGHT: &[(&str, &str)] = &[
    ("scale", "bilinear"),
    ("dscale", "bilinear"),
    ("dither", "no"),
    ("correct-downscaling", "no"),
    ("linear-downscaling", "no"),
    ("sigmoid-upscaling", "no"),
    ("hdr-compute-peak", "no"),
    ("allow-delayed-peak-detect", "yes"),
];

/// Lost frames nobody sees, as a share of them all.
const UNSEEN: f64 = 0.03;
/// How much loss is trouble: seconds of film lost, beyond what nobody sees. A film that loses
/// three frames in four gets there in a second and a half, one that loses one in ten in fourteen,
/// and a computer that was busy for a moment doesn't.
const TROUBLE: f64 = 1.0;
/// A way that loses nothing for this long keeps up.
const CALM_SECS: f64 = 10.0;
/// What opens, or lands somewhere else, loses a few frames whatever the computer.
const SETTLE_SECS: f64 = 2.0;
/// A decoder changed under the film has this long to show it again: a processor too slow for it
/// would take longer than that just to get back to where the film was.
const BACK_SECS: f64 = 4.0;
/// Drawing that takes this much of a frame's time is what makes the film late...
const DRAWS_SLOWLY: f64 = 0.7;
/// ...and one that takes less than this has nothing to do with it.
const DRAWS_FAST: f64 = 0.3;
/// A second way has to lose this much less than the first to be worth it.
const BETTER: f64 = 0.8;
/// The best way still loses this much: another source would be better.
const TOO_MUCH: f64 = 0.1;
/// What was learned holds for this long: then the best way is tried again. Something else may have
/// kept the computer busy that evening.
const HOLDS_SECS: u64 = 30 * 24 * 60 * 60;
/// Tutio went away this many times in a row while the graphics card opened a kind of film: its
/// driver is what takes it down. Once may be a power cut.
const CRASHES: u32 = 2;

/// How a film gets to the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Way {
    /// Decoded by the processor instead of the graphics card.
    cpu: bool,
    /// Drawn as in [`LIGHT`].
    light: bool,
}

/// What a film asks of the computer, as far as it is known before anything is decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kind {
    codec: String,
    /// The size it counts as: 720, 1080, 1440 or 2160.
    lines: u32,
    /// More than 30 frames a second.
    fast: bool,
}

impl Kind {
    /// Of mpv's `current-tracks/video`; `None` for a cover or what says too little of itself.
    fn of(track: &Value) -> Option<Self> {
        if track["image"] == true || track["albumart"] == true {
            return None;
        }
        let pixels = track["demux-w"].as_u64()? * track["demux-h"].as_u64()?;
        if pixels == 0 {
            return None;
        }
        // By area: a wide film has fewer lines than its name says, and a tall one more.
        let lines = [(1_200_000, 720), (2_800_000, 1080), (5_000_000, 1440)]
            .into_iter()
            .find(|(under, _)| pixels < *under)
            .map_or(2160, |(_, lines)| lines);
        Some(Self {
            codec: track["codec"].as_str()?.to_owned(),
            lines,
            fast: track["demux-fps"].as_f64().is_some_and(|f| f > 31.0),
        })
    }

    /// As it is remembered: `hevc 2160 60`.
    fn key(&self) -> String {
        let fps = if self.fast { 60 } else { 30 };
        format!("{} {} {fps}", self.codec, self.lines)
    }

    fn parse(key: &str) -> Option<Self> {
        let mut parts = key.split(' ');
        let (codec, lines, fps) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Self {
            codec: codec.to_owned(),
            lines: lines.parse().ok()?,
            fast: fps == "60",
        })
    }

    /// Whether drawing `other` takes at least as much as this one: the codec has no part in it.
    fn no_heavier_to_draw_than(&self, other: &Self) -> bool {
        self.lines <= other.lines && self.fast <= other.fast
    }
}

/// What was learned of one kind of film.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    cpu: bool,
    light: bool,
    /// It keeps up this way; if not, this is the least bad one.
    fits: bool,
    /// Asked to decode it, the graphics card left it to the processor. Only for Settings to show.
    left: bool,
    /// The graphics card's driver took Tutio down with it.
    crashed: bool,
    /// When, in seconds since 1970.
    at: u64,
}

impl Record {
    fn holds(&self, now: u64) -> bool {
        // A clock set back doesn't make it last forever.
        now.abs_diff(self.at) < HOLDS_SECS
    }
}

/// The graphics card is opening a kind of film that nobody saw play here yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Opening {
    kind: String,
    times: u32,
}

/// Everything learned on this computer, as the app keeps it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Learned {
    /// The computer it was learned on: another graphics card, driver or mpv starts over.
    machine: String,
    kinds: BTreeMap<String, Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    opening: Option<Opening>,
}

/// What mpv is to be told, or the app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    /// mpv's `hwdec`.
    Decoder(&'static str),
    /// [`LIGHT`], or back to how mpv draws by itself.
    Light(bool),
    /// What was learned changed ([`Tuner::learned`]).
    Learned,
    /// No way keeps up with this film: a picture of about so many lines, in this codec.
    Overwhelmed { lines: u32, codec: String },
}

/// How the film is going, asked once a second.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Look {
    /// It goes by at its own pace: not paused, jumping, waiting for data or sped up.
    pub running: bool,
    /// Paused, or waiting for data: nothing the decoder could help.
    pub held: bool,
    /// Frames lost since the decoder started.
    pub dropped: u64,
    pub pos: f64,
    /// The film's frames a second, and the screen's when known.
    pub fps: f64,
    pub screen: Option<f64>,
    /// The graphics card does decode it: asked to, it may have left it to the processor.
    pub on_gpu: bool,
}

/// How much of the film was lost, until that says something.
#[derive(Debug, Default)]
struct Watch {
    /// Seconds still not counted.
    settling: f64,
    last: Option<(u64, f64)>,
    evidence: f64,
    secs: f64,
    lost: f64,
}

impl Watch {
    fn new() -> Self {
        Self {
            settling: SETTLE_SECS,
            ..Self::default()
        }
    }

    /// The share of the film lost since the last look, `secs` ago; `None` when that can't be told.
    fn count(&mut self, look: &Look, secs: f64) -> Option<f64> {
        if !look.running || !(1.0..=250.0).contains(&look.fps) {
            self.last = None;
            return None;
        }
        if self.settling > 0.0 {
            self.settling -= secs;
            return None;
        }
        let (dropped, pos) = self.last.replace((look.dropped, look.pos))?;
        // A screen slower than the film can't show every frame: that is no loss.
        let shown = look.screen.map_or(look.fps, |s| s.clamp(1.0, look.fps));
        let spared = (look.fps - shown) * secs;
        let frames = (look.dropped.saturating_sub(dropped) as f64 - spared) / (shown * secs);
        // So late that mpv gave up dropping frames: the film itself goes by slower than it should.
        let late = 1.0 - (look.pos - pos) / secs;
        let share = if late > 0.25 {
            frames.max(late)
        } else {
            frames
        };
        let share = share.clamp(0.0, 1.0);
        self.secs += secs;
        self.lost += share * secs;
        self.evidence = (self.evidence + (share - UNSEEN) * secs).max(0.0);
        Some(share)
    }

    fn share(&self) -> f64 {
        if self.secs > 0.0 {
            self.lost / self.secs
        } else {
            0.0
        }
    }
}

/// The film that is open.
#[derive(Debug)]
struct Film {
    kind: Kind,
    way: Way,
    /// The ways that didn't keep up, in order, with the share of the film each lost.
    tried: Vec<(Way, f64)>,
    watch: Watch,
    /// How much of a frame's time drawing took, each time frames were lost. Who decodes has no part
    /// in it.
    drawing: Vec<f64>,
    /// The decoder was changed under it, this many seconds ago, and it isn't back yet.
    away: Option<f64>,
    /// Nothing is left to try.
    over: bool,
    /// [`Record::left`].
    left: bool,
}

impl Film {
    /// How much of a frame's time drawing takes; `None` when nobody could say.
    fn drawing(&self) -> Option<f64> {
        let n = self.drawing.len();
        (n > 0).then(|| self.drawing.iter().sum::<f64>() / n as f64)
    }
}

pub(crate) struct Tuner {
    learned: Learned,
    /// Whether the graphics card may decode at all (the switch in Settings).
    gpu: bool,
    /// What mpv was told last.
    told: Way,
    film: Option<Film>,
}

impl Tuner {
    /// `machine`: what this computer goes by.
    pub fn new(machine: String) -> Self {
        Self {
            learned: Learned {
                machine,
                ..Learned::default()
            },
            gpu: true,
            told: Way::default(),
            film: None,
        }
    }

    /// What the app kept. On another computer, or unreadable, it is as if nothing was.
    pub fn remember(&mut self, kept: &str) {
        let machine = std::mem::take(&mut self.learned.machine);
        self.learned = serde_json::from_str(kept)
            .ok()
            .filter(|l: &Learned| l.machine == machine)
            .unwrap_or_default();
        self.learned.machine = machine;
    }

    /// For the app to keep.
    pub fn learned(&self) -> String {
        serde_json::to_string(&self.learned).unwrap_or_default()
    }

    /// Whether the graphics card may decode, from the next film on.
    pub fn allow_gpu(&mut self, on: bool) {
        self.gpu = on;
    }

    /// Whether there is a film to look at.
    pub fn watching(&self) -> bool {
        self.film.as_ref().is_some_and(|f| !f.over)
    }

    /// A film opens: `track` is its picture (`current-tracks/video`), `now` the time in seconds since
    /// 1970. Nothing of it is decoded yet, so it starts the right way.
    pub fn open(&mut self, track: &Value, now: u64) -> Vec<Change> {
        // With none open, what was opening is from before Tutio went away.
        let mut out = match self.film {
            Some(_) => self.close(),
            None => Vec::new(),
        };
        let Some(kind) = Kind::of(track) else {
            return out;
        };
        let key = kind.key();
        self.learned.kinds.retain(|_, r| r.holds(now));
        // Forgotten a few seconds into the film; still there, Tutio never got that far.
        let crashes = match self.learned.opening.take() {
            Some(o) if o.kind == key => o.times,
            _ => 0,
        };
        if self.gpu && crashes >= CRASHES {
            tracing::warn!(
                key,
                "the graphics card's decoder took Tutio down: not used for these"
            );
            let crashed = Record {
                cpu: true,
                fits: true,
                crashed: true,
                at: now,
                ..Record::default()
            };
            self.learned.kinds.insert(key.clone(), crashed);
            out.push(Change::Learned);
        }
        let known = self.learned.kinds.get(&key).copied();
        let way = Way {
            cpu: !self.gpu || known.is_some_and(|r| r.cpu),
            light: known.map_or_else(|| self.likely_light(&kind), |r| r.light),
        };
        if known.is_none() && !way.cpu {
            self.learned.opening = Some(Opening {
                kind: key,
                times: crashes + 1,
            });
            out.push(Change::Learned);
        }
        // Every way was tried before, and this was the best: no use in going through them again.
        let hopeless = known.is_some_and(|r| !r.fits);
        out.extend(self.tell(way));
        self.film = Some(Film {
            kind,
            way,
            tried: Vec::new(),
            watch: Watch::new(),
            drawing: Vec::new(),
            away: None,
            over: false,
            left: false,
        });
        if hopeless && let Some(film) = &mut self.film {
            film.tried = all_ways().filter(|w| *w != way).map(|w| (w, 1.0)).collect();
        }
        out
    }

    /// A graphics card that had to draw something lighter as lightly as it can won't do better here.
    fn likely_light(&self, kind: &Kind) -> bool {
        self.learned
            .kinds
            .iter()
            .filter(|(_, r)| r.light)
            .filter_map(|(key, _)| Kind::parse(key))
            .any(|k| k.no_heavier_to_draw_than(kind))
    }

    /// The film is over with, and Tutio still here.
    pub fn close(&mut self) -> Vec<Change> {
        self.film = None;
        self.opened()
    }

    /// The film shows its picture, or shows it again: after a jump, or a change of decoder.
    pub fn shown(&mut self) {
        if let Some(film) = &mut self.film {
            film.away = None;
            film.watch.settling = SETTLE_SECS;
            film.watch.last = None;
        }
    }

    /// How the film is going, `secs` after the last look at it. `drawing`: how much of a frame's time
    /// drawing takes, asked only when it matters.
    pub fn look(
        &mut self,
        look: &Look,
        secs: f64,
        now: u64,
        drawing: impl FnOnce() -> Option<f64>,
    ) -> Vec<Change> {
        let Some(film) = self.film.as_mut().filter(|f| !f.over) else {
            return Vec::new();
        };
        if let Some(away) = &mut film.away {
            if !look.held {
                *away += secs;
            }
            if *away < BACK_SECS {
                return Vec::new();
            }
            film.away = None;
            film.tried.push((film.way, 1.0));
            return self.next(look, now);
        }
        if look.running {
            film.left = !film.way.cpu && !look.on_gpu;
        }
        let lost = film.watch.count(look, secs);
        if lost.is_some_and(|s| s > UNSEEN) {
            film.drawing.extend(drawing());
        }
        if film.watch.evidence >= TROUBLE {
            film.tried.push((film.way, film.watch.share()));
            return self.next(look, now);
        }
        if film.watch.secs >= CALM_SECS && film.watch.share() < UNSEEN {
            film.watch = Watch {
                last: film.watch.last,
                ..Watch::default()
            };
            let way = film.way;
            return self.learn(way, true, now);
        }
        // A driver takes Tutio down with the first pictures. Seconds into the film, who ended Tutio
        // was somebody else.
        match lost {
            Some(_) => self.opened(),
            None => Vec::new(),
        }
    }

    /// The way the film plays now doesn't keep up: the next one to try, or the best of them all.
    fn next(&mut self, look: &Look, now: u64) -> Vec<Change> {
        let Some(film) = &mut self.film else {
            return Vec::new();
        };
        let way = film.way;
        let drawing = film.drawing();
        let crashed = self.learned.kinds.get(&film.kind.key());
        let crashed = crashed.is_some_and(|r| r.crashed);
        // Where the graphics card left it to the processor, the two are the same.
        let decodes_elsewhere = if way.cpu {
            self.gpu && !crashed
        } else {
            look.on_gpu
        };
        let other = decodes_elsewhere.then_some(Way {
            cpu: !way.cpu,
            ..way
        });
        let lighter = drawing
            .is_none_or(|d| d >= DRAWS_FAST)
            .then_some(Way { light: true, ..way });
        let order = if drawing.is_some_and(|d| d >= DRAWS_SLOWLY) {
            [lighter, other]
        } else {
            [other, lighter]
        };
        let untried = |w: &Way| film.tried.iter().all(|(t, _)| t != w);
        let next = order.into_iter().flatten().find(untried);
        tracing::info!(
            kind = film.kind.key(),
            ?way,
            lost = film.watch.share(),
            ?drawing,
            ?next,
            "the film loses frames"
        );
        film.watch = Watch::new();
        if let Some(next) = next {
            return self.change(next);
        }
        // Each way lost too much: the one that lost the least, an earlier one unless it is clearly worse.
        let (best, lost) = film
            .tried
            .iter()
            .copied()
            .reduce(|a, b| if b.1 < a.1 * BETTER { b } else { a })
            .unwrap_or((way, 1.0));
        film.over = true;
        let (lines, codec) = (film.kind.lines, film.kind.codec.clone());
        let mut out = self.learn(best, false, now);
        out.extend(self.change(best));
        if lost >= TOO_MUCH {
            out.push(Change::Overwhelmed { lines, codec });
        }
        out
    }

    /// Goes on with the film this way.
    fn change(&mut self, way: Way) -> Vec<Change> {
        if let Some(film) = &mut self.film {
            film.away = (way.cpu != film.way.cpu).then_some(0.0);
            film.way = way;
        }
        self.tell(way)
    }

    /// What of `way` mpv doesn't have yet.
    fn tell(&mut self, way: Way) -> Vec<Change> {
        let was = std::mem::replace(&mut self.told, way);
        let light = (was.light != way.light).then_some(Change::Light(way.light));
        let decoder = if way.cpu { CPU } else { GPU };
        let decoder = (was.cpu != way.cpu).then_some(Change::Decoder(decoder));
        light.into_iter().chain(decoder).collect()
    }

    /// The film opened: nothing took Tutio down.
    fn opened(&mut self) -> Vec<Change> {
        let opened = self.learned.opening.take();
        opened.map(|_| Change::Learned).into_iter().collect()
    }

    fn learn(&mut self, way: Way, fits: bool, now: u64) -> Vec<Change> {
        let out = self.opened();
        // With the graphics card out of it there is nothing to choose, and what the processor does
        // must not count once it is back.
        let Some(film) = self.film.as_ref().filter(|_| self.gpu) else {
            return out;
        };
        let key = film.kind.key();
        let known = self.learned.kinds.get(&key).copied();
        let same = |k: &Record| (k.cpu, k.light, k.fits) == (way.cpu, way.light, fits);
        let record = Record {
            cpu: way.cpu,
            light: way.light,
            fits,
            left: film.left,
            crashed: known.is_some_and(|r| r.crashed),
            // The same again keeps its date: it has to be tried anew some day.
            at: known.filter(same).map_or(now, |k| k.at),
        };
        if known == Some(record) {
            return out;
        }
        self.learned.kinds.insert(key, record);
        vec![Change::Learned]
    }
}

fn all_ways() -> impl Iterator<Item = Way> {
    [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .map(|(cpu, light)| Way { cpu, light })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 24 * 60 * 60;

    fn film(codec: &str, h: u64, fps: f64) -> Value {
        json!({ "codec": codec, "demux-w": h * 16 / 9, "demux-h": h, "demux-fps": fps })
    }

    /// A computer, by what it does with the film of the test.
    #[derive(Clone, Copy)]
    struct Pc {
        /// Frames a second each decodes; the card's is `None` for a codec it doesn't know.
        card: Option<f64>,
        processor: f64,
        /// Milliseconds to draw a frame, and to draw it lightly.
        draws: (f64, f64),
        screen: f64,
    }

    /// A good one.
    const GOOD: Pc = Pc {
        card: Some(300.0),
        processor: 90.0,
        draws: (3.0, 0.5),
        screen: 60.0,
    };

    /// An evening with a film on a computer, and what was seen of it.
    struct Evening {
        tuner: Tuner,
        pc: Pc,
        kept: String,
        at: u64,
        /// Seconds of film lost.
        lost: f64,
        overwhelmed: bool,
        /// How often the decoder was changed with the film playing.
        switches: usize,
        dropped: f64,
        pos: f64,
    }

    impl Evening {
        fn on(pc: Pc) -> Self {
            Self {
                tuner: Tuner::new("this".into()),
                pc,
                kept: String::new(),
                at: NOW,
                lost: 0.0,
                overwhelmed: false,
                switches: 0,
                dropped: 0.0,
                pos: 0.0,
            }
        }

        fn carry_out(&mut self, changes: Vec<Change>) {
            for change in changes {
                match change {
                    Change::Learned => self.kept = self.tuner.learned(),
                    Change::Overwhelmed { .. } => self.overwhelmed = true,
                    Change::Decoder(_) | Change::Light(_) => {}
                }
            }
        }

        /// Plays `secs` of it, as the app does: what it kept goes to the player first.
        fn watch(&mut self, track: &Value, secs: u32) -> &mut Self {
            (self.lost, self.overwhelmed, self.switches) = (0.0, false, 0);
            (self.dropped, self.pos) = (0.0, 0.0);
            self.tuner.remember(&self.kept.clone());
            let changes = self.tuner.open(track, self.at);
            self.carry_out(changes);
            self.tuner.shown();
            self.go_on(track, secs)
        }

        fn go_on(&mut self, track: &Value, secs: u32) -> &mut Self {
            let fps = track["demux-fps"].as_f64().unwrap();
            for _ in 0..secs {
                let Way { cpu, light } = self.tuner.told;
                let on_gpu = !cpu && self.pc.card.is_some();
                let decodes = if on_gpu {
                    self.pc.card.unwrap()
                } else {
                    self.pc.processor
                };
                let ms = if light {
                    self.pc.draws.1
                } else {
                    self.pc.draws.0
                };
                let shown = decodes.min(1000.0 / ms).min(self.pc.screen).min(fps);
                let due = self.pc.screen.min(fps);
                self.lost += 1.0 - shown / due;
                self.dropped += fps - shown;
                self.pos += 1.0;
                let look = Look {
                    running: true,
                    held: false,
                    dropped: self.dropped as u64,
                    pos: self.pos,
                    fps,
                    screen: Some(self.pc.screen),
                    on_gpu,
                };
                let changes = self
                    .tuner
                    .look(&look, 1.0, self.at, || Some(ms * due / 1000.0));
                let switched = changes.iter().any(|c| matches!(c, Change::Decoder(_)));
                self.carry_out(changes);
                if switched {
                    self.switches += 1;
                    self.tuner.shown();
                    self.dropped = 0.0;
                }
            }
            self
        }

        fn way(&self) -> (&'static str, &'static str) {
            let Way { cpu, light } = self.tuner.told;
            (
                if cpu { "processor" } else { "card" },
                if light { "light" } else { "full" },
            )
        }
    }

    #[test]
    fn a_computer_that_keeps_up_is_left_alone() {
        let uhd = film("hevc", 2160, 24.0);
        let mut e = Evening::on(GOOD);
        e.watch(&uhd, 600);
        assert_eq!((e.way(), e.switches, e.lost), (("card", "full"), 0, 0.0));
        let kept: Value = serde_json::from_str(&e.kept).unwrap();
        assert_eq!(
            kept["kinds"]["hevc 2160 30"],
            json!({
                "cpu": false, "light": false, "fits": true, "left": false, "crashed": false,
                "at": NOW
            })
        );
        assert!(kept.get("opening").is_none());
    }

    /// Measured with the card's drawing done by the processor (WARP): 170 ms a frame, 6.6 lightly.
    #[test]
    fn a_card_that_draws_slowly_draws_lightly_and_goes_on_decoding() {
        let hd = film("h264", 1080, 24.0);
        let slow = Pc {
            draws: (170.0, 6.6),
            ..GOOD
        };
        let mut e = Evening::on(slow);
        e.watch(&hd, 120);
        assert_eq!((e.way(), e.switches), (("card", "light"), 0));
        assert!(e.lost < 6.0, "lost {} s", e.lost);
        // The next one starts that way, and so does a heavier one never seen here.
        assert_eq!(e.watch(&hd, 60).lost, 0.0);
        assert_eq!(e.watch(&film("av1", 2160, 60.0), 60).lost, 0.0);
        // A lighter one may still be drawn in full.
        e.watch(&film("h264", 720, 24.0), 1);
        assert_eq!(e.way(), ("card", "full"));
    }

    #[test]
    fn a_card_that_decodes_slowly_leaves_it_to_the_processor() {
        let uhd = film("hevc", 2160, 24.0);
        let hybrid = Pc {
            card: Some(11.0),
            ..GOOD
        };
        let mut e = Evening::on(hybrid);
        e.watch(&uhd, 120);
        assert_eq!((e.way(), e.switches), (("processor", "full"), 1));
        assert!(!e.overwhelmed && e.lost < 6.0, "lost {} s", e.lost);
        assert_eq!(e.watch(&uhd, 60).lost, 0.0);
        // Only for these: what it does well stays with it.
        e.watch(&film("h264", 1080, 24.0), 1);
        assert_eq!(e.way(), ("card", "full"));
    }

    #[test]
    fn with_no_way_to_keep_up_the_best_one_stays_and_the_page_hears_of_it() {
        let uhd = film("hevc", 2160, 60.0);
        let weak = Pc {
            card: Some(40.0),
            processor: 6.0,
            ..GOOD
        };
        let mut e = Evening::on(weak);
        e.watch(&uhd, 120);
        assert_eq!(e.way(), ("card", "full"));
        assert!(e.overwhelmed);
        assert_eq!(e.switches, 2, "there and back");
        // The next one goes straight to that, and nothing is tried again.
        e.watch(&uhd, 120);
        assert!(e.overwhelmed);
        assert_eq!((e.way(), e.switches), (("card", "full"), 0));
        // It was the computer's bad day: a film that does keep up says so.
        e.pc = GOOD;
        assert!(!e.watch(&uhd, 60).overwhelmed);
        assert!(e.kept.contains(r#""fits":true"#), "{}", e.kept);
    }

    /// AV1 on most graphics cards from before 2020: asked to, they leave it to the processor.
    #[test]
    fn a_codec_the_card_doesnt_know_isnt_tried_twice_on_the_processor() {
        let av1 = film("av1", 2160, 24.0);
        let old = Pc {
            card: None,
            processor: 6.0,
            ..GOOD
        };
        let mut e = Evening::on(old);
        e.watch(&av1, 60);
        assert!(e.overwhelmed);
        assert_eq!(e.switches, 0);
        let mut e = Evening::on(Pc { card: None, ..GOOD });
        e.watch(&av1, 60);
        assert!(!e.overwhelmed && e.lost == 0.0);
        assert!(e.kept.contains(r#""left":true"#), "{}", e.kept);
    }

    #[test]
    fn a_processor_that_never_gets_back_to_the_film_gives_it_back() {
        let uhd = film("hevc", 2160, 24.0);
        let mut t = Tuner::new("this".into());
        t.open(&uhd, NOW);
        t.shown();
        let mut dropped = 0;
        let mut look = |t: &mut Tuner, running: bool, held: bool| {
            dropped += 12;
            let look = Look {
                running,
                held,
                dropped,
                pos: dropped as f64 / 12.0,
                fps: 24.0,
                on_gpu: !t.told.cpu,
                ..Look::default()
            };
            t.look(&look, 1.0, NOW, || Some(0.05))
        };
        let told = (0..10)
            .map(|_| look(&mut t, true, false))
            .find(|c| !c.is_empty() && *c != [Change::Learned]);
        assert_eq!(told, Some(vec![Change::Decoder(CPU)]));
        // Waiting for data, or paused, says nothing of the processor.
        for _ in 0..20 {
            assert_eq!(look(&mut t, false, true), []);
        }
        let back: Vec<_> = (0..4).flat_map(|_| look(&mut t, false, false)).collect();
        assert_eq!(
            back,
            [
                Change::Learned,
                Change::Decoder(GPU),
                Change::Overwhelmed {
                    lines: 2160,
                    codec: "hevc".into()
                }
            ]
        );
        assert!(!t.watching());
    }

    #[test]
    fn a_moment_of_trouble_changes_nothing() {
        let uhd = film("hevc", 2160, 24.0);
        let mut e = Evening::on(GOOD);
        e.watch(&uhd, 30);
        for _ in 0..20 {
            // A second the computer was busy with something else, every half a minute.
            e.pc.card = Some(4.0);
            e.go_on(&uhd, 1);
            e.pc = GOOD;
            e.go_on(&uhd, 29);
        }
        assert_eq!((e.way(), e.switches), (("card", "full"), 0));
    }

    /// 60 frames a second on a television that shows 30: half of them are never shown, and no decoder
    /// would change that.
    #[test]
    fn a_screen_slower_than_the_film_is_no_trouble() {
        let tv = Pc {
            screen: 30.0,
            ..GOOD
        };
        let mut e = Evening::on(tv);
        e.watch(&film("hevc", 2160, 60.0), 120);
        assert_eq!(
            (e.way(), e.switches, e.overwhelmed),
            (("card", "full"), 0, false)
        );
    }

    /// Below ten frames a second mpv stops dropping them: the film falls behind instead.
    #[test]
    fn a_film_that_goes_by_slower_than_it_should_is_in_trouble() {
        let mut t = Tuner::new("this".into());
        t.open(&film("hevc", 2160, 24.0), NOW);
        t.shown();
        let changes: Vec<_> = (0..8)
            .flat_map(|s| {
                let look = Look {
                    running: true,
                    dropped: 8,
                    pos: f64::from(s) * 0.17,
                    fps: 24.0,
                    on_gpu: true,
                    ..Look::default()
                };
                t.look(&look, 1.0, NOW, || Some(5.7))
            })
            .collect();
        // That the card took it well comes first.
        assert_eq!(changes[..2], [Change::Learned, Change::Light(true)]);
    }

    #[test]
    fn a_pause_a_jump_or_a_film_sped_up_is_not_counted() {
        let mut t = Tuner::new("this".into());
        t.open(&film("hevc", 2160, 24.0), NOW);
        for s in 0..60 {
            let look = Look {
                running: false,
                dropped: s * 24,
                fps: 24.0,
                on_gpu: true,
                ..Look::default()
            };
            assert_eq!(t.look(&look, 1.0, NOW, || None), []);
        }
    }

    #[test]
    fn what_was_learned_is_tried_again_after_a_month_and_on_another_computer() {
        let uhd = film("hevc", 2160, 24.0);
        let hybrid = Pc {
            card: Some(11.0),
            ..GOOD
        };
        let mut e = Evening::on(hybrid);
        e.watch(&uhd, 60);
        e.at += 29 * DAY;
        e.watch(&uhd, 60);
        assert_eq!(e.way(), ("processor", "full"));
        // Watching meanwhile doesn't put it off.
        e.at += 2 * DAY;
        e.pc = GOOD;
        e.watch(&uhd, 60);
        assert_eq!(e.way(), ("card", "full"));

        let mut e = Evening::on(hybrid);
        e.watch(&uhd, 60);
        e.tuner = Tuner::new("this, with a new driver".into());
        e.pc = GOOD;
        e.watch(&uhd, 60);
        assert_eq!(e.way(), ("card", "full"));
    }

    #[test]
    fn a_driver_that_takes_tutio_down_twice_isnt_asked_again() {
        let (uhd, hd) = (film("hevc", 2160, 24.0), film("hevc", 1080, 24.0));
        let mut e = Evening::on(GOOD);
        for _ in 0..2 {
            e.watch(&uhd, 2);
            assert_eq!(e.way(), ("card", "full"));
            // Gone, with no word: only what was kept is left.
            e.tuner = Tuner::new("this".into());
        }
        e.watch(&uhd, 60);
        assert_eq!((e.way(), e.lost), (("processor", "full"), 0.0));
        e.watch(&hd, 60);
        assert_eq!(e.way(), ("card", "full"));
        // Not even when the processor can't keep up: a film that stutters is better than no Tutio.
        e.pc.processor = 6.0;
        e.watch(&uhd, 60);
        assert_eq!((e.way(), e.overwhelmed), (("processor", "full"), true));
    }

    #[test]
    fn a_film_left_early_is_no_crash() {
        let uhd = film("hevc", 2160, 24.0);
        let mut e = Evening::on(GOOD);
        for _ in 0..5 {
            e.watch(&uhd, 2);
            let changes = e.tuner.close();
            e.carry_out(changes);
        }
        // Nor is Tutio ended, or the power gone, once the film has been going for a while.
        for _ in 0..5 {
            e.watch(&uhd, 6);
            e.tuner = Tuner::new("this".into());
        }
        e.watch(&uhd, 3);
        assert_eq!(e.way(), ("card", "full"));
    }

    #[test]
    fn the_switch_in_settings_keeps_the_card_out_of_it() {
        let uhd = film("hevc", 2160, 24.0);
        let mut e = Evening::on(Pc {
            processor: 6.0,
            ..GOOD
        });
        e.tuner.allow_gpu(false);
        e.watch(&uhd, 60);
        assert_eq!((e.way(), e.overwhelmed), (("processor", "full"), true));
        // And leaves no mark on what it does once it is back.
        e.tuner.allow_gpu(true);
        e.watch(&uhd, 60);
        assert_eq!((e.way(), e.lost), (("card", "full"), 0.0));
    }

    #[test]
    fn sizes_are_told_by_area_and_covers_are_no_film() {
        let size = |w: u64, h: u64| {
            Kind::of(&json!({ "codec": "h264", "demux-w": w, "demux-h": h })).map(|k| k.key())
        };
        assert_eq!(size(1920, 800).as_deref(), Some("h264 1080 30"));
        assert_eq!(size(3840, 1600).as_deref(), Some("h264 2160 30"));
        assert_eq!(size(1440, 1080).as_deref(), Some("h264 1080 30"));
        assert_eq!(size(1280, 720).as_deref(), Some("h264 720 30"));
        assert_eq!(size(2560, 1440).as_deref(), Some("h264 1440 30"));
        assert_eq!(size(0, 0), None);
        assert_eq!(Kind::of(&Value::Null), None);
        let cover = json!({ "codec": "mjpeg", "demux-w": 600, "demux-h": 600, "albumart": true });
        assert_eq!(Kind::of(&cover), None);
        let kind = Kind::of(&film("av1", 2160, 59.94)).unwrap();
        assert_eq!(Kind::parse(&kind.key()), Some(kind));
    }

    #[test]
    fn what_cant_be_read_is_nothing() {
        let mut t = Tuner::new("this".into());
        for kept in ["", "null", "[]", r#"{"machine":"this","kinds":{"x":5}}"#] {
            t.remember(kept);
            assert_eq!(t.learned(), r#"{"machine":"this","kinds":{}}"#, "{kept}");
        }
        t.remember(r#"{"machine":"this","kinds":{"odd":{"light":true,"at":1}}}"#);
        t.open(&film("h264", 1080, 24.0), 2);
        assert!(!t.told.light);
    }
}
