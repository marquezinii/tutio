//! What libmpv does to the sound: the sound mode's filters, the fold from surround to stereo
//! without distortion, volume above 100 % and handing Dolby/DTS to a receiver undecoded.
//!
//! mpv by itself folds 5.1 into two speakers and multiplies the volume without looking at the
//! result: loud scenes go past full scale and distort (measured in `tests/sound`). A lookahead
//! limiter at the end of the chain holds those peaks back. A stereo file at 100 % in the
//! original mode has no filter at all.
//!
//! [`Desk`] only decides: it hears what mpv reports and what the app asked for and answers with
//! the changes to make, so its rules are tested without mpv.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

/// Turns loud passages down past a level, then the whole up (ffmpeg's `acompressor`).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Squeeze {
    pub threshold_db: f64,
    pub ratio: f64,
    pub knee_db: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
    pub makeup_db: f64,
}

/// How to shape the sound. The numbers come from the app (`tutio_core::sound`, as JSON with
/// these names); the default changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sound {
    /// The centre channel's gain, where a surround film keeps its voices.
    pub voice_db: f64,
    /// The other channels' gain, after `rest`.
    pub rest_db: f64,
    pub rest: Option<Squeeze>,
    /// On the whole mix of a surround file.
    pub surround: Option<Squeeze>,
    /// On a stereo or mono file, and on a surround one without a centre channel.
    pub stereo: Option<Squeeze>,
    /// No sample leaves over this, the volume above 100 % included.
    pub ceiling_db: f64,
}

/// Full scale with room for what a converter draws between two samples.
const CEILING_DB: f64 = -1.0;

impl Default for Sound {
    fn default() -> Self {
        Self {
            voice_db: 0.0,
            rest_db: 0.0,
            rest: None,
            surround: None,
            stereo: None,
            ceiling_db: CEILING_DB,
        }
    }
}

/// The file's sound as mpv decodes it: how many channels, and the layout's name.
#[derive(Debug, Clone, PartialEq)]
struct Source {
    channels: u64,
    layout: String,
}

/// The speakers behind the audio output, learned from what it opened with.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Speakers {
    Stereo,
    Surround,
}

/// One change for mpv.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    /// The `af` property.
    Filters(String),
    /// One value of a filter in place: the filter, the option, the value.
    Dial(Dial),
    /// The `audio-spdif` property.
    Passthrough(String),
}

type Dial = (&'static str, &'static str, String);

/// The codecs a receiver may take undecoded: mpv's name for the stream, and the option's (also
/// the codec's in `track-list`, but for DTS-HD).
const DIRECT: &[(&str, &str)] = &[
    ("spdif-ac3", "ac3"),
    ("spdif-eac3", "eac3"),
    ("spdif-dts", "dts"),
    ("spdif-dtshd", "dts-hd"),
    ("spdif-truehd", "truehd"),
];

/// Which filters are in place. Within one kind only their values change, so a new mode reaches
/// the film without a gap; the kind follows the file and the speakers.
#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// None: the sound goes out as decoded.
    Untouched,
    /// One compressor on the whole mix. `folds`: a surround file without a centre, to stereo.
    Mixed { folds: bool },
    /// The centre by itself, then the whole. `None` folds to stereo; else every channel goes
    /// out, in this layout.
    Split(Option<String>),
}

/// How long a filter just put in listens before it acts: its level meter starts at silence, and
/// a compressor that hears silence only turns the sound up.
pub(crate) const LISTEN: std::time::Duration = std::time::Duration::from_millis(250);

pub(crate) struct Desk {
    sound: Sound,
    volume: f64,
    muted: bool,
    speed: f64,
    source: Option<Source>,
    speakers: Option<Speakers>,
    passthrough: bool,
    /// Streams this device didn't take ([`DIRECT`]'s first names).
    refused: BTreeSet<&'static str>,
    /// The audio devices, as last listed, and whether that changed since `speakers` was learned.
    devices: Option<Value>,
    stale: bool,
    /// What mpv was last told.
    kind: Kind,
    dials: Vec<Dial>,
    direct: String,
    /// Values changed since the filters were put in: mpv holds them only until it builds the
    /// filters again.
    adjusted: bool,
    /// The filters just put in are still listening.
    listening: bool,
    /// A file is open, and the output took its sound.
    open: bool,
    heard: bool,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            sound: Sound::default(),
            volume: 100.0,
            muted: false,
            speed: 1.0,
            source: None,
            speakers: None,
            passthrough: false,
            refused: BTreeSet::new(),
            devices: None,
            stale: false,
            kind: Kind::Untouched,
            dials: Vec::new(),
            direct: String::new(),
            adjusted: false,
            listening: false,
            open: false,
            heard: false,
        }
    }
}

impl Desk {
    pub(crate) fn set_sound(&mut self, sound: Sound) -> Vec<Change> {
        self.sound = sound;
        self.settle(true)
    }

    /// Hand Dolby and DTS to the receiver. It happens only while nothing asks Tutio to touch
    /// the sound: undecoded, there is nothing to turn down, speed up or shape.
    pub(crate) fn set_passthrough(&mut self, on: bool) -> Vec<Change> {
        if on != self.passthrough {
            self.passthrough = on;
            self.refused.clear();
        }
        self.settle(true)
    }

    pub(crate) fn set_volume(&mut self, volume: f64) -> Vec<Change> {
        self.volume = volume;
        self.settle(true)
    }

    pub(crate) fn volume(&self) -> f64 {
        self.volume
    }

    /// A file is about to play `track` (its entry in `track-list`): its filters go in before its
    /// first sound.
    pub(crate) fn open(&mut self, track: &Value) -> Vec<Change> {
        if std::mem::take(&mut self.stale) {
            // The output may be another one by now: show it every channel again.
            self.speakers = None;
        }
        self.open = true;
        let codec = text(track, "codec");
        self.source = match track.get("demux-channel-count").and_then(Value::as_u64) {
            Some(channels) if !self.direct.split(',').any(|c| c == codec) => Some(Source {
                channels,
                layout: text(track, "demux-channels").to_owned(),
            }),
            _ => None,
        };
        self.settle(false)
    }

    /// The file is over: until the next one opens there is no sound to look after.
    pub(crate) fn close(&mut self) -> Vec<Change> {
        self.source = None;
        self.open = false;
        self.settle(false)
    }

    /// Hears a property mpv reported.
    pub(crate) fn hear(&mut self, name: &str, value: &Value) -> Vec<Change> {
        match name {
            "volume" => self.volume = value.as_f64().unwrap_or(self.volume),
            "mute" => self.muted = value.as_bool().unwrap_or(self.muted),
            "speed" => self.speed = value.as_f64().unwrap_or(self.speed),
            "audio-params" => {
                // Null while nothing is decoded: `close` and `open` see to that.
                let Some(channels) = value.get("channel-count").and_then(Value::as_u64) else {
                    return Vec::new();
                };
                self.source = direct_stream(value).is_none().then(|| Source {
                    channels,
                    layout: text(value, "channels").to_owned(),
                });
                return self.settle(false);
            }
            "audio-out-params" => {
                self.heard = !value.is_null();
                let Some(out) = value.get("channel-count").and_then(Value::as_u64) else {
                    return Vec::new();
                };
                let asked = self.source.as_ref().map_or(0, |s| s.channels);
                if out > 2 {
                    self.speakers = Some(Speakers::Surround);
                } else if asked > 2 && !self.kind.folds() && direct_stream(value).is_none() {
                    // Offered every channel, it took two. Undecoded, any sound goes out as two, and
                    // word of that may come late, with the sound already decoded.
                    self.speakers = Some(Speakers::Stereo);
                }
                return self.settle(false);
            }
            "audio-device-list" => {
                let before = self.devices.replace(value.clone());
                if before.is_some_and(|b| b != *value) {
                    self.refused.clear();
                    self.stale = true;
                }
                return Vec::new();
            }
            _ => return Vec::new(),
        }
        self.settle(true)
    }

    /// The device didn't open for the undecoded `stream`: decode that kind from now on.
    pub(crate) fn refuse(&mut self, stream: &str) -> Vec<Change> {
        if let Some((name, _)) = DIRECT.iter().find(|(s, _)| *s == stream) {
            self.refused.insert(name);
        }
        self.settle(false)
    }

    /// Whether an undecoded stream may be waiting for an output that takes it.
    pub(crate) fn offering(&self) -> bool {
        self.open && !self.heard && !self.direct.is_empty()
    }

    /// Whether filters were put in that still have to be [`Desk::heard`].
    pub(crate) fn listening(&self) -> bool {
        self.listening
    }

    /// The new filters know the level by now: they may act.
    pub(crate) fn heard(&mut self) -> Vec<Change> {
        self.listening = false;
        self.settle(true)
    }

    /// mpv is building the filters again (a seek, another audio track), from the option as it was
    /// last written: the values changed since go there too.
    pub(crate) fn rebuilt(&mut self) -> Vec<Change> {
        if !std::mem::take(&mut self.adjusted) {
            return Vec::new();
        }
        vec![Change::Filters(self.filters())]
    }

    /// The filters in place with their values, for when mpv refused to change one of them.
    pub(crate) fn filters(&self) -> String {
        chain(&self.kind, &self.dials)
    }

    /// What must change in mpv for the sound to be as asked. `playing`: in the middle of a film,
    /// where a filter put in must not make the sound jump.
    fn settle(&mut self, playing: bool) -> Vec<Change> {
        let mut out = Vec::new();
        let untouched = self.sound == Sound::default()
            && self.volume == 100.0
            && !self.muted
            && self.speed == 1.0;
        let direct = if self.passthrough && untouched {
            let left: Vec<&str> = DIRECT
                .iter()
                .filter(|(stream, _)| !self.refused.contains(stream))
                .map(|(_, codec)| *codec)
                .collect();
            left.join(",")
        } else {
            String::new()
        };
        if direct != self.direct {
            self.direct.clone_from(&direct);
            out.push(Change::Passthrough(direct));
        }
        // mpv amplifies after the filters (cubed, like its slider): what will be added there is
        // taken off the ceiling here.
        let gain_db = (60.0 * (self.volume / 100.0).max(0.01).log10()).max(0.0);
        let ceiling = db(self.sound.ceiling_db.min(CEILING_DB - gain_db));
        let kind = self.kind_for(gain_db > 0.0);
        let changed = kind != self.kind;
        if changed {
            self.kind = kind;
            self.listening = playing && self.kind != Kind::Untouched;
        }
        self.listening &= playing;
        let dials = dials(&self.kind, &self.sound, ceiling, !self.listening);
        if changed {
            self.dials = dials;
            self.adjusted = false;
            out.push(Change::Filters(self.filters()));
            return out;
        }
        let mut moved: Vec<(bool, Dial)> = Vec::new();
        for (new, old) in dials.iter().zip(&self.dials) {
            if new.2 != old.2 {
                // What turns the sound down goes first and what turns it up last: the values
                // reach mpv one by one, with a little sound in between.
                let up = new.2.parse::<f64>().unwrap_or(0.0) > old.2.parse().unwrap_or(0.0);
                moved.push((up == (new.1 != "ratio"), new.clone()));
            }
        }
        moved.sort_by_key(|(louder, _)| *louder);
        self.adjusted |= !moved.is_empty();
        self.dials = dials;
        out.extend(moved.into_iter().map(|(_, d)| Change::Dial(d)));
        out
    }

    fn kind_for(&self, louder: bool) -> Kind {
        let Some(source) = &self.source else {
            return Kind::Untouched;
        };
        let folds = source.channels > 2 && self.speakers == Some(Speakers::Stereo);
        let split = source.channels > 2 && channels_of(&source.layout).is_some();
        if folds && split {
            Kind::Split(None)
        } else if folds {
            Kind::Mixed { folds }
        } else if !louder && !self.sound.shapes() {
            Kind::Untouched
        } else if split {
            Kind::Split(Some(source.layout.clone()))
        } else {
            Kind::Mixed { folds }
        }
    }
}

impl Kind {
    fn folds(&self) -> bool {
        matches!(self, Kind::Split(None) | Kind::Mixed { folds: true })
    }
}

impl Sound {
    /// Whether it does anything but hold back what would distort.
    fn shapes(&self) -> bool {
        Self {
            ceiling_db: CEILING_DB,
            ..*self
        } != Self::default()
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The undecoded stream these `audio-params` describe (`spdif-ac3`), if they do.
pub(crate) fn direct_stream(params: &Value) -> Option<&str> {
    Some(text(params, "format")).filter(|f| f.starts_with("spdif-"))
}

fn db(gain: f64) -> f64 {
    10f64.powf(gain / 20.0)
}

fn number(v: f64) -> String {
    format!("{v:.6}")
}

/// ffmpeg's names for the channels of the layouts films come in that have a centre.
fn channels_of(layout: &str) -> Option<&'static [&'static str]> {
    Some(match layout {
        "3.0" => &["FL", "FR", "FC"],
        "5.0" => &["FL", "FR", "FC", "BL", "BR"],
        "5.0(side)" => &["FL", "FR", "FC", "SL", "SR"],
        "5.1" => &["FL", "FR", "FC", "LFE", "BL", "BR"],
        "5.1(side)" => &["FL", "FR", "FC", "LFE", "SL", "SR"],
        "6.1" => &["FL", "FR", "FC", "LFE", "BC", "SL", "SR"],
        "7.1" => &["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"],
        _ => return None,
    })
}

/// The standard fold to stereo (ITU-R BS.775): the centre and the surrounds 3 dB down on each
/// side, no LFE, as mpv does by itself. `centre`: 0 leaves it out.
fn fold(centre: f64) -> String {
    format!(
        "aresample=clev={centre:.6}:slev=0.707107:rematrix_maxval=1000,aformat=channel_layouts=stereo"
    )
}

/// A squeeze that lets everything through, for the filters a sound doesn't use.
const OPEN: Squeeze = Squeeze {
    threshold_db: 0.0,
    ratio: 1.0,
    knee_db: 0.0,
    attack_ms: 20.0,
    release_ms: 1000.0,
    makeup_db: 0.0,
};

/// Every value of this kind's filters, always in the same order. `acting`: false while the
/// compressors only listen.
fn dials(kind: &Kind, sound: &Sound, ceiling: f64, acting: bool) -> Vec<Dial> {
    let squeeze = |filter: &'static str, q: &Option<Squeeze>| -> [Dial; 6] {
        let q = q.unwrap_or(OPEN);
        let (ratio, makeup) = if acting {
            (q.ratio, q.makeup_db)
        } else {
            (1.0, 0.0)
        };
        [
            (filter, "threshold", number(db(q.threshold_db))),
            (filter, "ratio", number(ratio)),
            (filter, "knee", number(db(q.knee_db))),
            (filter, "attack", number(q.attack_ms)),
            (filter, "release", number(q.release_ms)),
            (filter, "makeup", number(db(makeup))),
        ]
    };
    let mut out = Vec::new();
    match kind {
        Kind::Untouched => return out,
        Kind::Mixed { .. } => out.extend(squeeze("acompressor@whole", &sound.stereo)),
        Kind::Split(_) => {
            out.push(("volume@voice", "volume", number(db(sound.voice_db))));
            out.extend(squeeze("acompressor@rest", &sound.rest));
            out.push(("volume@rest", "volume", number(db(sound.rest_db))));
            out.extend(squeeze("acompressor@whole", &sound.surround));
        }
    }
    out.push(("alimiter@ceiling", "limit", number(ceiling)));
    out
}

/// mpv's `af` for this kind of filters at these values.
fn chain(kind: &Kind, dials: &[Dial]) -> String {
    let with = |filter: &str, fixed: &str| {
        let mut options: Vec<String> = dials
            .iter()
            .filter(|(f, _, _)| *f == filter)
            .map(|(_, option, value)| format!("{option}={value}"))
            .collect();
        options.push(fixed.to_owned());
        format!("{filter}={}", options.join(":"))
    };
    let comp = |filter: &str| with(filter, "link=maximum:detection=rms");
    let gain = |filter: &str| with(filter, "precision=double");
    let split = match kind {
        Kind::Untouched => return String::new(),
        Kind::Mixed { folds: false } => None,
        Kind::Mixed { folds: true } => Some(fold(std::f64::consts::FRAC_1_SQRT_2)),
        Kind::Split(layout) => {
            let (voice, rest) = match layout {
                None => (
                    "pan=stereo|c0=0.707107*FC|c1=0.707107*FC".to_owned(),
                    fold(0.0),
                ),
                Some(layout) => {
                    let only = |centre: bool| {
                        let gains: Vec<String> = channels_of(layout)
                            .unwrap_or_default()
                            .iter()
                            .map(|n| format!("{n}={}*{n}", u8::from((*n == "FC") == centre)))
                            .collect();
                        format!("pan={layout}|{}", gains.join("|"))
                    };
                    (only(true), only(false))
                }
            };
            Some(format!(
                "asplit=2[c][o];[c]{voice},{}[voice];[o]{rest},{},{}[rest];[voice][rest]amix=inputs=2:normalize=0",
                gain("volume@voice"),
                comp("acompressor@rest"),
                gain("volume@rest"),
            ))
        }
    };
    let steps: Vec<String> = split
        .into_iter()
        .chain([
            comp("acompressor@whole"),
            with(
                "alimiter@ceiling",
                "attack=5:release=50:level=disabled:latency=1",
            ),
        ])
        .collect();
    format!("@sound:lavfi=[{}]", steps.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SQUEEZE: Squeeze = Squeeze {
        threshold_db: -30.0,
        ratio: 3.0,
        knee_db: 12.0,
        attack_ms: 10.0,
        release_ms: 1000.0,
        makeup_db: 0.0,
    };

    fn voices() -> Sound {
        Sound {
            voice_db: 2.0,
            rest_db: -2.0,
            rest: Some(SQUEEZE),
            stereo: Some(SQUEEZE),
            ..Sound::default()
        }
    }

    fn decoded(channels: u64, layout: &str) -> Value {
        json!({"channel-count": channels, "channels": layout, "format": "floatp"})
    }

    fn opened(channels: u64) -> Value {
        json!({"channel-count": channels, "channels": "x", "format": "float"})
    }

    /// The entry of `track-list` for a file about to play.
    fn track(codec: &str, channels: u64, layout: &str) -> Value {
        json!({"type": "audio", "codec": codec, "demux-channel-count": channels, "demux-channels": layout})
    }

    #[test]
    fn values_changed_since_go_in_again_when_mpv_builds_the_filters_again() {
        let mut d = Desk::default();
        d.set_sound(voices());
        d.open(&track("aac", 2, "stereo"));
        assert_eq!(d.rebuilt(), [], "as they were put in");
        let night = Sound {
            ceiling_db: -12.0,
            ..voices()
        };
        assert!(matches!(d.set_sound(night)[..], [Change::Dial(_)]));
        let again = d.rebuilt();
        let af = filters(&again).expect("the filters with their values now");
        assert!(af.contains("limit=0.251189"), "{af}");
        assert_eq!(d.rebuilt(), [], "once is enough");
    }

    fn filters(changes: &[Change]) -> Option<&str> {
        changes.iter().find_map(|c| match c {
            Change::Filters(f) => Some(f.as_str()),
            _ => None,
        })
    }

    /// A desk whose device took two channels of a surround film.
    fn on_two_speakers() -> Desk {
        let mut d = Desk::default();
        d.hear("audio-params", &decoded(6, "5.1"));
        d.hear("audio-out-params", &opened(2));
        d
    }

    #[test]
    fn a_stereo_file_at_full_volume_is_left_alone() {
        let mut d = Desk::default();
        assert_eq!(d.open(&track("aac", 2, "stereo")), []);
        assert_eq!(d.hear("audio-params", &decoded(2, "stereo")), []);
        assert_eq!(d.hear("audio-out-params", &opened(2)), []);
        assert_eq!(d.set_volume(100.0), []);
        assert_eq!(d.set_volume(40.0), []);
        // Also right after a surround film, before its first sound.
        let mut d = on_two_speakers();
        assert_eq!(
            d.open(&track("aac", 2, "stereo")),
            [Change::Filters(String::new())]
        );
    }

    #[test]
    fn above_full_volume_the_limiter_takes_what_the_volume_will_add() {
        let mut d = Desk::default();
        d.open(&track("aac", 2, "stereo"));
        let up = d.set_volume(130.0);
        // -1 dB less the 6.84 dB mpv adds at 130 %.
        assert!(
            filters(&up)
                .unwrap()
                .contains("alimiter@ceiling=limit=0.405"),
            "{up:?}"
        );
        // Along the slider only the ceiling moves: the filters aren't rebuilt.
        assert!(
            matches!(&d.set_volume(110.0)[..], [Change::Dial(("alimiter@ceiling", "limit", v))] if v.starts_with("0.66"))
        );
        assert_eq!(d.set_volume(100.0), [Change::Filters(String::new())]);
    }

    #[test]
    fn surround_folds_to_stereo_here_only_once_the_speakers_are_known_to_be_two() {
        let mut d = Desk::default();
        assert_eq!(d.open(&track("ac3", 6, "5.1(side)")), []);
        assert_eq!(d.hear("audio-params", &decoded(6, "5.1(side)")), []);
        let two = d.hear("audio-out-params", &opened(2));
        let f = filters(&two).unwrap();
        assert!(
            f.contains("aformat=channel_layouts=stereo") && f.contains("alimiter"),
            "{f}"
        );
        // In the original mode every other filter lets the sound through.
        assert_eq!(f.matches("ratio=1.000000").count(), 2, "{f}");
        assert_eq!(f.matches("volume=1.000000").count(), 2, "{f}");
        // Opened with the folded sound: that says nothing new about the speakers.
        assert_eq!(d.hear("audio-out-params", &opened(2)), []);
        // The next films fold from their first moment, with the filters already there.
        assert_eq!(d.open(&track("eac3", 8, "7.1")), []);
        d.open(&track("aac", 2, "stereo"));
        assert!(
            filters(&d.open(&track("aac", 6, "5.1")))
                .unwrap()
                .contains("stereo")
        );
    }

    #[test]
    fn after_a_device_change_the_next_film_learns_the_speakers_again() {
        let mut d = Desk::default();
        // The first list says what there is, not that it changed.
        d.hear("audio-device-list", &json!(["speakers"]));
        d.hear("audio-params", &decoded(6, "5.1"));
        d.hear("audio-out-params", &opened(2));
        assert_eq!(d.open(&track("ac3", 6, "5.1")), []);
        // A receiver plugged in while the film plays: the film goes on as it is.
        assert_eq!(
            d.hear("audio-device-list", &json!(["speakers", "receiver"])),
            []
        );
        // The next one offers every channel, and this time they are taken.
        assert_eq!(filters(&d.open(&track("ac3", 6, "5.1"))), Some(""));
        assert_eq!(d.hear("audio-out-params", &opened(6)), []);
    }

    #[test]
    fn a_surround_system_gets_every_channel() {
        let mut d = Desk::default();
        d.hear("audio-params", &decoded(6, "5.1"));
        assert_eq!(d.hear("audio-out-params", &opened(6)), []);
        let v = d.set_sound(voices());
        let f = filters(&v).unwrap();
        assert!(!f.contains("stereo"), "{f}");
        assert!(
            f.contains("pan=5.1|FL=0*FL|FR=0*FR|FC=1*FC|LFE=0*LFE|BL=0*BL|BR=0*BR"),
            "{f}"
        );
        assert!(
            f.contains("pan=5.1|FL=1*FL|FR=1*FR|FC=0*FC|LFE=1*LFE|BL=1*BL|BR=1*BR,"),
            "{f}"
        );
    }

    #[test]
    fn a_new_mode_turns_the_filters_in_place() {
        let mut d = on_two_speakers();
        let changes = d.set_sound(voices());
        assert_eq!(filters(&changes), None, "{changes:?}");
        // What turns down comes before what turns up.
        let at = |filter: &str, option: &str| {
            changes
                .iter()
                .position(|c| matches!(c, Change::Dial((f, o, _)) if *f == filter && *o == option))
                .unwrap_or_else(|| panic!("no {filter} {option} in {changes:?}"))
        };
        assert!(at("acompressor@rest", "ratio") < at("volume@voice", "volume"));
        assert!(at("volume@rest", "volume") < at("volume@voice", "volume"));
        // Asked again, there is nothing left to do.
        assert_eq!(d.set_sound(voices()), []);
    }

    #[test]
    fn filters_put_into_a_playing_film_listen_before_they_act() {
        let loud = Squeeze {
            makeup_db: 12.0,
            ..SQUEEZE
        };
        let night = Sound {
            stereo: Some(loud),
            ..Sound::default()
        };
        let mut d = Desk::default();
        d.open(&track("aac", 2, "stereo"));
        let put = d.set_sound(night);
        let f = filters(&put).unwrap();
        assert!(
            f.contains("ratio=1.000000") && f.contains("makeup=1.000000"),
            "{f}"
        );
        assert!(d.listening());
        let act = d.heard();
        assert!(!d.listening());
        // Down first, then the gain that makes up for it.
        assert!(
            matches!(
                &act[..],
                [
                    Change::Dial((_, "ratio", _)),
                    Change::Dial((_, "makeup", _))
                ]
            ),
            "{act:?}"
        );
        // A film that starts in that mode has nothing playing to protect: at once.
        d.open(&track("aac", 6, "5.1"));
        let f = d.open(&track("aac", 2, "stereo"));
        assert!(filters(&f).unwrap().contains("ratio=3.000000"), "{f:?}");
        assert!(!d.listening());
    }

    #[test]
    fn an_undecoded_stream_is_looked_after_until_the_output_opens() {
        let mut d = Desk::default();
        d.set_passthrough(true);
        assert!(!d.offering(), "nothing plays");
        d.open(&track("ac3", 6, "5.1"));
        assert!(d.offering());
        d.hear("audio-out-params", &opened(2));
        assert!(!d.offering());
        // Another audio track: the output opens again.
        d.hear("audio-out-params", &Value::Null);
        assert!(d.offering());
        d.close();
        assert!(!d.offering());
    }

    #[test]
    fn late_word_of_an_undecoded_stream_says_nothing_of_the_speakers() {
        let mut d = Desk::default();
        d.set_passthrough(true);
        d.open(&track("ac3", 6, "5.1(side)"));
        d.set_passthrough(false);
        d.hear("audio-params", &decoded(6, "5.1(side)"));
        let direct = json!({"channel-count": 2, "channels": "stereo", "format": "spdif-ac3"});
        assert_eq!(d.hear("audio-out-params", &direct), []);
        // The output's own word still counts.
        assert!(filters(&d.hear("audio-out-params", &opened(2))).is_some());
    }

    #[test]
    fn a_file_without_a_centre_is_shaped_as_stereo() {
        let mut d = Desk::default();
        d.set_sound(voices());
        let f = d.open(&track("aac", 2, "stereo"));
        assert!(
            filters(&f)
                .unwrap()
                .starts_with("@sound:lavfi=[acompressor@whole=")
        );
        // The same filter, so nothing to change until the speakers are known.
        assert_eq!(d.open(&track("aac", 4, "quad")), []);
        let f = d.hear("audio-out-params", &opened(2));
        let f = filters(&f).unwrap();
        assert!(
            f.contains("aformat=channel_layouts=stereo") && !f.contains("asplit"),
            "{f}"
        );
    }

    #[test]
    fn a_mode_chosen_with_nothing_playing_waits_for_the_next_file() {
        let mut d = on_two_speakers();
        assert_eq!(d.hear("audio-params", &Value::Null), []);
        assert_eq!(d.hear("audio-out-params", &Value::Null), []);
        assert_eq!(d.close(), [Change::Filters(String::new())]);
        assert_eq!(d.set_sound(voices()), []);
        let f = d.open(&track("ac3", 6, "5.1(side)"));
        assert!(
            filters(&f)
                .unwrap()
                .contains("volume@voice=volume=1.258925"),
            "{f:?}"
        );
        assert!(!d.listening());
    }

    #[test]
    fn passthrough_only_while_nothing_touches_the_sound() {
        let on = |c: &[Change]| {
            c.iter().find_map(|c| match c {
                Change::Passthrough(l) => Some(l.clone()),
                _ => None,
            })
        };
        let mut d = Desk::default();
        assert_eq!(
            on(&d.set_passthrough(true)).as_deref(),
            Some("ac3,eac3,dts,dts-hd,truehd")
        );
        // Undecoded: no filter could work on it, so none is put in.
        assert_eq!(d.open(&track("ac3", 6, "5.1(side)")), []);
        let direct = json!({"channel-count": 2, "channels": "stereo", "format": "spdif-ac3"});
        assert_eq!(d.hear("audio-params", &direct), []);
        // Every control still works: Tutio decodes for as long as one is used.
        assert_eq!(on(&d.set_volume(80.0)).as_deref(), Some(""));
        assert!(on(&d.set_volume(100.0)).is_some_and(|l| !l.is_empty()));
        assert_eq!(on(&d.hear("mute", &json!(true))).as_deref(), Some(""));
        assert!(on(&d.hear("mute", &json!(false))).is_some_and(|l| !l.is_empty()));
        assert_eq!(on(&d.hear("speed", &json!(1.5))).as_deref(), Some(""));
        assert!(on(&d.hear("speed", &json!(1.0))).is_some_and(|l| !l.is_empty()));
        assert_eq!(on(&d.set_sound(voices())).as_deref(), Some(""));
        assert!(on(&d.set_sound(Sound::default())).is_some_and(|l| !l.is_empty()));
        assert_eq!(on(&d.set_passthrough(false)).as_deref(), Some(""));
    }

    #[test]
    fn a_stream_the_device_refused_is_decoded_and_the_others_still_go() {
        let mut d = Desk::default();
        d.set_passthrough(true);
        assert_eq!(
            d.refuse("spdif-dtshd"),
            [Change::Passthrough("ac3,eac3,dts,truehd".into())]
        );
        assert_eq!(d.refuse("spdif-dtshd"), []);
        // Another device plugged in is asked again at the next change.
        d.hear("audio-device-list", &json!(["speakers"]));
        d.hear("audio-device-list", &json!(["receiver"]));
        assert_eq!(
            d.refuse("spdif-ac3"),
            [Change::Passthrough("eac3,dts,dts-hd,truehd".into())]
        );
    }
}
