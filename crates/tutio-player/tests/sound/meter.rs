//! What a loudness meter reads off a finished mix: ITU-R BS.1770-4 loudness (EBU R 128), the
//! loudness range of EBU Tech 3342, the true peak and the samples past full scale. Written out
//! here so the tests need no tool on the machine; `the_meter_agrees_with_the_standard` holds it
//! to the standard's own reference signals.

use std::f64::consts::PI;

/// Loudness weights by channel, in the order FL FR FC LFE BL/SL BR/SR: the LFE isn't counted and
/// the surrounds weigh 1.5 dB more.
const WEIGHTS: [f64; 6] = [1.0, 1.0, 1.0, 0.0, 1.41, 1.41];

/// A direct-form biquad, `a0` already divided out.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn run(self, x: &[f64]) -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        x.iter()
            .map(|&x0| {
                let y0 = self.b[0] * x0 + self.b[1] * x1 + self.b[2] * x2
                    - self.a[0] * y1
                    - self.a[1] * y2;
                (x2, x1, y2, y1) = (x1, x0, y1, y0);
                y0
            })
            .collect()
    }
}

/// The K weighting (a high shelf, then a high pass) at any sample rate.
fn k_weight(x: &[f32], rate: f64) -> Vec<f64> {
    let k = (PI * 1681.974450955533 / rate).tan();
    let q = 0.7071752369554196;
    let vh = 10f64.powf(3.999843853973347 / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };
    let k = (PI * 38.13547087602444 / rate).tan();
    let q = 0.5003270373238773;
    let a0 = 1.0 + k / q + k * k;
    let pass = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };
    let x: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
    pass.run(&shelf.run(&x))
}

fn lufs(power: f64) -> f64 {
    -0.691 + 10.0 * power.max(1e-20).log10()
}

fn mean_power(powers: &[f64]) -> f64 {
    powers.iter().sum::<f64>() / powers.len().max(1) as f64
}

/// Decoded sound, one `Vec` per channel (FL FR, or FL FR FC LFE and two surrounds).
#[derive(Clone)]
pub struct Sound {
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Sound {
    pub fn seconds(&self) -> f64 {
        self.channels[0].len() as f64 / f64::from(self.rate)
    }

    pub fn between(&self, from: f64, to: f64) -> Sound {
        let at = |s: f64| ((s * f64::from(self.rate)) as usize).min(self.channels[0].len());
        Sound {
            rate: self.rate,
            channels: self
                .channels
                .iter()
                .map(|c| c[at(from)..at(to)].to_vec())
                .collect(),
        }
    }

    /// `self` + `other` times `k`, sample by sample.
    pub fn mixed(&self, other: &Sound, k: f32) -> Sound {
        Sound {
            rate: self.rate,
            channels: self
                .channels
                .iter()
                .zip(&other.channels)
                .map(|(a, b)| a.iter().zip(b).map(|(a, b)| a + b * k).collect())
                .collect(),
        }
    }

    pub fn scaled(&self, k: f32) -> Sound {
        Sound {
            rate: self.rate,
            channels: self
                .channels
                .iter()
                .map(|c| c.iter().map(|v| v * k).collect())
                .collect(),
        }
    }

    /// Weighted power of every `window` seconds, one value each `hop` seconds.
    fn powers(&self, window: f64, hop: f64) -> Vec<f64> {
        let rate = f64::from(self.rate);
        let (window, hop) = ((window * rate) as usize, (hop * rate) as usize);
        let len = self.channels[0].len();
        if len < window {
            return Vec::new();
        }
        let weighted: Vec<Vec<f64>> = self
            .channels
            .iter()
            .enumerate()
            .map(|(i, c)| {
                // Running sums, so every window costs the same.
                let mut sum = 0.0;
                let mut out = Vec::with_capacity(len + 1);
                out.push(0.0);
                for v in k_weight(c, rate) {
                    sum += v * v * WEIGHTS[i];
                    out.push(sum);
                }
                out
            })
            .collect();
        (0..=(len - window) / hop)
            .map(|i| {
                let at = i * hop;
                weighted
                    .iter()
                    .map(|c| (c[at + window] - c[at]) / window as f64)
                    .sum()
            })
            .collect()
    }

    /// Integrated loudness, LUFS: 400 ms blocks, gated at -70 LUFS and at 10 LU under the rest.
    pub fn loudness(&self) -> f64 {
        let blocks = self.powers(0.4, 0.1);
        let heard: Vec<f64> = blocks.into_iter().filter(|p| lufs(*p) > -70.0).collect();
        let gate = lufs(mean_power(&heard)) - 10.0;
        let kept: Vec<f64> = heard.into_iter().filter(|p| lufs(*p) > gate).collect();
        lufs(mean_power(&kept))
    }

    /// Momentary loudness (400 ms), ten a second.
    pub fn momentary(&self) -> Vec<f64> {
        self.powers(0.4, 0.1).into_iter().map(lufs).collect()
    }

    /// Loudness range, LU: how far apart the quiet and the loud passages are (3 s blocks, their
    /// 10th to 95th percentile).
    pub fn range(&self) -> f64 {
        let blocks = self.powers(3.0, 0.1);
        let heard: Vec<f64> = blocks.into_iter().filter(|p| lufs(*p) > -70.0).collect();
        let gate = lufs(mean_power(&heard)) - 20.0;
        let mut kept: Vec<f64> = heard.into_iter().map(lufs).filter(|l| *l > gate).collect();
        kept.sort_by(f64::total_cmp);
        let at = |p: f64| kept[((kept.len() - 1) as f64 * p).round() as usize];
        if kept.is_empty() {
            0.0
        } else {
            at(0.95) - at(0.10)
        }
    }

    /// The highest sample, dBFS.
    pub fn peak(&self) -> f64 {
        let top = self
            .channels
            .iter()
            .flatten()
            .fold(0f32, |m, v| m.max(v.abs()));
        20.0 * f64::from(top).max(1e-10).log10()
    }

    /// The highest point of the wave between the samples too (4 times oversampled), dBTP.
    pub fn true_peak(&self) -> f64 {
        const TAPS: i32 = 12;
        // A windowed sinc for each quarter of a sample.
        let phases: Vec<Vec<f64>> = (0..4)
            .map(|p| {
                let shift = f64::from(p) / 4.0;
                let raw: Vec<f64> = (-TAPS + 1..=TAPS)
                    .map(|n| {
                        let t = f64::from(n) - shift;
                        let sinc = if t.abs() < 1e-9 {
                            1.0
                        } else {
                            (PI * t).sin() / (PI * t)
                        };
                        sinc * (PI * t / (2.0 * f64::from(TAPS))).cos().powi(2)
                    })
                    .collect();
                let sum: f64 = raw.iter().sum();
                raw.into_iter().map(|v| v / sum).collect()
            })
            .collect();
        let mut top = 0f64;
        for c in &self.channels {
            for w in c.windows(2 * TAPS as usize) {
                // Only near a peak can a higher one hide.
                if f64::from(w[TAPS as usize - 1].abs().max(w[TAPS as usize].abs())) * 2.0 < top {
                    continue;
                }
                for p in &phases {
                    let v: f64 = p.iter().zip(w).map(|(k, v)| k * f64::from(*v)).sum();
                    top = top.max(v.abs());
                }
            }
        }
        20.0 * top.max(1e-10).log10()
    }

    /// Samples past full scale: what any whole-number output (or Windows' own limiter) has to cut.
    pub fn over(&self) -> usize {
        self.channels
            .iter()
            .flatten()
            .filter(|v| v.abs() > 1.0)
            .count()
    }
}
