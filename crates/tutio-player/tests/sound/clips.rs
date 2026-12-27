//! Film-like sound made from numbers: a voice in the centre, music and effects around it and a
//! rumble in the LFE, at the levels film mixes use. The same bytes on every machine.

use std::f64::consts::PI;
use std::path::Path;

use crate::meter::Sound;

/// xorshift64*: plain, seeded noise.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        v as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// One-pole low pass.
fn low(x: &[f64], hz: f64, rate: f64) -> Vec<f64> {
    let k = 1.0 - (-2.0 * PI * hz / rate).exp();
    let mut y = 0.0;
    x.iter()
        .map(|v| {
            y += k * (v - y);
            y
        })
        .collect()
}

fn high(x: &[f64], hz: f64, rate: f64) -> Vec<f64> {
    low(x, hz, rate).iter().zip(x).map(|(l, v)| v - l).collect()
}

fn noise(seed: u64, n: usize) -> Vec<f64> {
    let mut r = Noise(seed);
    (0..n).map(|_| r.next()).collect()
}

/// Speech by its long-term spectrum (a hump at 200 to 800 Hz, falling above) and its rhythm:
/// about four syllables a second, a pause after each phrase.
fn voice(n: usize, rate: f64) -> Vec<f64> {
    let white = noise(0x0DDB_1A5E_5BAD_5EED, n);
    let body = low(
        &low(&high(&high(&white, 150.0, rate), 150.0, rate), 700.0, rate),
        4000.0,
        rate,
    );
    body.iter()
        .enumerate()
        .map(|(i, v)| {
            let t = i as f64 / rate;
            let syllable = (PI * 4.1 * t).sin().abs().powf(0.8);
            let word = 0.65 + 0.35 * (2.0 * PI * 0.9 * t + 1.3).sin();
            // 2.2 s of a phrase, 0.5 s of breath, with 20 ms edges.
            let at = t % 2.7;
            let phrase = (at / 0.02).min((2.2 - at) / 0.02).clamp(0.0, 1.0);
            v * syllable * word * phrase
        })
        .collect()
}

/// Music and ambience: steady, pinkish.
fn bed(seed: u64, n: usize, rate: f64) -> Vec<f64> {
    let white = noise(seed, n);
    let deep = low(&white, 300.0, rate);
    let wide = low(&white, 5000.0, rate);
    high(
        &deep
            .iter()
            .zip(&wide)
            .map(|(d, w)| d * 3.0 + w * 0.6)
            .collect::<Vec<_>>(),
        50.0,
        rate,
    )
}

/// Explosions: a hit every 1.3 s that decays, over a roar.
fn blasts(seed: u64, n: usize, rate: f64) -> Vec<f64> {
    bed(seed, n, rate)
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let at = (i as f64 / rate) % 1.3;
            v * (0.25 + (at / 0.004).min(1.0) * (-at / 0.35).exp())
        })
        .collect()
}

fn gain_to(x: &mut [f64], target_db: f64, measured_db: f64) {
    let k = 10f64.powf((target_db - measured_db) / 20.0);
    x.iter_mut().for_each(|v| *v *= k);
}

/// Loudness of one channel by itself.
fn level(x: &[f64], rate: u32) -> f64 {
    Sound {
        rate,
        channels: vec![x.iter().map(|v| *v as f32).collect()],
    }
    .loudness()
}

fn peak_db(x: &[f64]) -> f64 {
    20.0 * x.iter().fold(0f64, |m, v| m.max(v.abs())).log10()
}

/// The passages of the film clip, in seconds.
pub const WHISPER: (f64, f64) = (0.0, 12.0);
pub const TALK: (f64, f64) = (12.0, 24.0);
pub const ACTION: (f64, f64) = (24.0, 36.0);
pub const AFTER: (f64, f64) = (36.0, 48.0);

/// A film's sound in 5.1 and its two halves: the voice (centre) and everything else.
pub struct Film {
    pub voice: Sound,
    pub rest: Sound,
}

impl Film {
    /// 48 seconds: a whisper, a conversation over music, an action scene, the conversation again.
    /// The conversation is at -27 LUFS (Netflix's and Dolby's dialogue level), the whisper 10 dB
    /// under it, the action peaks near full scale in each speaker.
    pub fn new(rate: u32) -> Self {
        let r = f64::from(rate);
        let n = (AFTER.1 * r) as usize;
        let within = |x: Vec<f64>, plan: &[(f64, f64, f64)]| -> Vec<f64> {
            // Each passage at its own level, 50 ms edges.
            x.iter()
                .enumerate()
                .map(|(i, v)| {
                    let t = i as f64 / r;
                    let k: f64 = plan
                        .iter()
                        .map(|(from, to, db)| {
                            let edge = ((t - from) / 0.05).min((to - t) / 0.05).clamp(0.0, 1.0);
                            edge * 10f64.powf(db / 20.0)
                        })
                        .sum();
                    v * k
                })
                .collect()
        };
        let mut voice = voice(n, r);
        let was = level(&voice, rate);
        gain_to(&mut voice, 0.0, was);
        let voice = within(
            voice,
            &[
                (WHISPER.0, WHISPER.1, -37.0),
                (TALK.0, TALK.1, -27.0),
                (ACTION.0, ACTION.1, -21.0),
                (AFTER.0, AFTER.1, -27.0),
            ],
        );
        // Left and right share part of what they play (a hit in the middle of the picture).
        let shared_bed = bed(11, n, r);
        let shared_blast = blasts(12, n, r);
        let side = |seed: u64, bed_db: f64, peak: f64| -> Vec<f64> {
            let mix = |own: Vec<f64>, shared: &[f64]| -> Vec<f64> {
                own.iter()
                    .zip(shared)
                    .map(|(o, s)| 0.7 * o + 0.7 * s)
                    .collect()
            };
            let mut music = mix(bed(seed, n, r), &shared_bed);
            let was = level(&music, rate);
            gain_to(&mut music, 0.0, was);
            let mut blast = mix(blasts(seed + 1, n, r), &shared_blast);
            let was = peak_db(&blast);
            gain_to(&mut blast, 0.0, was);
            let music = within(
                music,
                &[
                    (WHISPER.0, WHISPER.1, bed_db - 14.0),
                    (TALK.0, TALK.1, bed_db),
                    (AFTER.0, AFTER.1, bed_db),
                ],
            );
            let blast = within(blast, &[(ACTION.0, ACTION.1, peak)]);
            music.iter().zip(blast).map(|(m, b)| m + b).collect()
        };
        let mut lfe: Vec<f64> = within(
            low(&low(&blasts(31, n, r), 80.0, r), 80.0, r),
            &[(ACTION.0, ACTION.1, 0.0)],
        );
        let was = peak_db(&lfe);
        gain_to(&mut lfe, -3.0, was);
        let f32s = |x: Vec<f64>| x.into_iter().map(|v| v as f32).collect::<Vec<f32>>();
        let silent = || vec![0f32; n];
        Film {
            voice: Sound {
                rate,
                channels: vec![
                    silent(),
                    silent(),
                    f32s(voice),
                    silent(),
                    silent(),
                    silent(),
                ],
            },
            rest: Sound {
                rate,
                channels: vec![
                    f32s(side(21, -36.0, -0.5)),
                    f32s(side(23, -36.0, -0.5)),
                    silent(),
                    f32s(lfe),
                    f32s(side(25, -42.0, -4.0)),
                    f32s(side(27, -42.0, -4.0)),
                ],
            },
        }
    }

    /// The same film as a stereo track: the standard fold, 2 dB down so nothing clips in it.
    pub fn in_stereo(&self) -> Film {
        let fold = |s: &Sound| {
            let c = &s.channels;
            let (k, h) = (0.7943f32, std::f32::consts::FRAC_1_SQRT_2);
            let side = |front: usize, back: usize| {
                (0..c[0].len())
                    .map(|i| k * (c[front][i] + h * c[2][i] + h * c[back][i]))
                    .collect::<Vec<f32>>()
            };
            Sound {
                rate: s.rate,
                channels: vec![side(0, 4), side(1, 5)],
            }
        };
        Film {
            voice: fold(&self.voice),
            rest: fold(&self.rest),
        }
    }
}

/// `WAVE_FORMAT_EXTENSIBLE`, 32-bit float. 5.1 with the surrounds at the back (0x3F) or at the
/// sides (0x60F), as films come in both.
pub fn write_wav(path: &Path, sound: &Sound, sides: bool) {
    let channels = sound.channels.len() as u32;
    let mask: u32 = match (channels, sides) {
        (1, _) => 0x4,
        (2, _) => 0x3,
        (6, false) => 0x3F,
        (6, true) => 0x60F,
        (8, _) => 0x63F,
        other => panic!("no layout for {other:?}"),
    };
    let frames = sound.channels[0].len() as u32;
    let data = frames * channels * 4;
    let mut out: Vec<u8> = Vec::with_capacity(data as usize + 68);
    out.extend(b"RIFF");
    out.extend((60 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(40u32.to_le_bytes());
    out.extend(0xFFFEu16.to_le_bytes());
    out.extend((channels as u16).to_le_bytes());
    out.extend(sound.rate.to_le_bytes());
    out.extend((sound.rate * channels * 4).to_le_bytes());
    out.extend(((channels * 4) as u16).to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(22u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(mask.to_le_bytes());
    // KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
    out.extend([
        3, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71,
    ]);
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for i in 0..frames as usize {
        for c in &sound.channels {
            out.extend(c[i].to_le_bytes());
        }
    }
    std::fs::write(path, out).unwrap();
}

/// What `ao=pcm` wrote: the header's channels and rate, the samples as 32-bit float.
pub fn read_wav(path: &Path) -> Sound {
    let b = std::fs::read(path).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (mut at, mut channels, mut rate, mut bits) = (12, 0, 0, 0);
    while at + 8 <= b.len() {
        let size = u32_at(at + 4) as usize;
        match &b[at..at + 4] {
            b"fmt " => {
                channels = usize::from(u16_at(at + 10));
                rate = u32_at(at + 12);
                bits = u16_at(at + 22);
            }
            b"data" => {
                assert_eq!(bits, 32, "ao=pcm must write 32-bit float");
                let mut out = vec![Vec::new(); channels];
                // To the end of the file: the header's own size is only written as mpv closes it.
                for (i, s) in b[at + 8..].as_chunks::<4>().0.iter().enumerate() {
                    out[i % channels].push(f32::from_le_bytes(*s));
                }
                let whole = out.last().unwrap().len();
                out.iter_mut().for_each(|c| c.truncate(whole));
                return Sound {
                    rate,
                    channels: out,
                };
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    panic!("{} has no sound in it", path.display());
}
