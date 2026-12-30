//! Households over a season: who watches, on what, over which networks, and what each source
//! would really do on each evening. Nothing here is seen by the choice but the labels.
//!
//! The numbers are assumptions, in one place on purpose. Those of the web servers and of the
//! torrents follow what real ones did (`docs/autopick.md`, *Reading the file*).

use tutio_core::autopick::{Prefs, Quality};
use tutio_core::types::Stream;

/// SplitMix64, so that a season is the same on every run and machine.
pub struct Rng(pub u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.f() * (hi - lo)
    }
    fn count(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() % (hi - lo + 1) as u64) as usize
    }
    fn weighted(&mut self, weights: &[f64]) -> usize {
        let mut at = self.f() * weights.iter().sum::<f64>();
        for (i, w) in weights.iter().enumerate() {
            at -= w;
            if at <= 0.0 {
                return i;
            }
        }
        weights.len() - 1
    }
    /// Around `median`, `spread` octaves to a side for most.
    fn around(&mut self, median: f64, spread: f64) -> f64 {
        let normal = (0..12).map(|_| self.f()).sum::<f64>() - 6.0;
        median * 2f64.powf(normal * spread)
    }
}

pub struct Network {
    pub name: String,
    mbps: f64,
    torrents: bool,
    /// Add-ons whose servers it doesn't let through.
    blocks: Vec<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Web,
    Torrents,
    Debrid,
}

struct Server {
    name: String,
    /// What is dead there opens all the same: a look sees a film, the player gets nowhere (a
    /// playlist whose pieces are refused).
    pretends: bool,
    health: f64,
    mbps: f64,
    ms: f64,
}

struct AddOn {
    url: String,
    kind: Kind,
    servers: Vec<Server>,
}

/// What somebody would pick by hand, and never said in Settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Likes {
    Nothing,
    SmallFiles,
    BigFiles,
    Uhd,
    NoTorrents,
    AddOn(usize),
}

/// What a source does tonight.
#[derive(Debug, Clone)]
pub struct Truth {
    pub ends: Ends,
    /// It opens, whatever the player makes of it.
    pub opens: bool,
    pub ms: u64,
    /// It plays, and stops for data every few minutes.
    pub stutters: bool,
    pub resolution: u32,
    pub kbps: u32,
    /// What its server really gives here.
    pub mbps: f64,
    /// How much whoever watches would like it.
    pub liked: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ends {
    Plays,
    Dead,
    Undecoded,
}

pub struct Source {
    pub addon: usize,
    pub addon_url: String,
    pub stream: Stream,
    pub truth: Truth,
}

pub struct Evening {
    pub day: f64,
    pub network: String,
    pub sources: Vec<Source>,
    /// Draws the evening makes whatever is chosen: whether a look ends in time, whether the
    /// person bothers to pick another source, whether the player knows why nothing showed.
    pub looks_in_time: bool,
    pub bothers: bool,
    pub knows_why: bool,
}

pub struct Household {
    pub prefs: Prefs,
    pub likes: Likes,
    pub evenings: Vec<Evening>,
}

fn health(rng: &mut Rng) -> f64 {
    [0.97, 0.70, 0.08][rng.weighted(&[0.45, 0.25, 0.30])]
}

fn usual_mbps(resolution: u32) -> f64 {
    match resolution {
        2160 => 16.0,
        1080 => 5.0,
        720 => 2.5,
        _ => 1.2,
    }
}

const SERVERS: [&str; 12] = [
    "Nyx", "Apollo", "Kratos", "Rubi", "Eclipse", "Argon", "Zephyr", "Orion", "Vega", "Lyra",
    "Titan", "Selene",
];

pub fn household(seed: u64, evenings: usize) -> Household {
    let mut rng = Rng(seed.wrapping_mul(0x5851_F42D_4C95_7F2D));
    let rng = &mut rng;
    let mobile = rng.chance(0.45);
    let quality = [Quality::Fhd, Quality::Best, Quality::Hd][rng.weighted(&[0.7, 0.2, 0.1])];
    let mut prefs = Prefs::for_language(quality, "en");
    prefs.mobile = mobile;
    // What this device decodes: AV1, 10-bit HEVC, Dolby Vision alone, 4K.
    let decodes = if mobile {
        [0.55, 0.80, 0.15, 0.85].map(|p| rng.chance(p))
    } else {
        [0.97, 0.99, 0.90, 0.95].map(|p| rng.chance(p))
    };
    let mut addons: Vec<AddOn> = Vec::new();
    // Drawn apart, so that everything else stays as it was without them.
    let mut pretenders = Rng(seed ^ 0xA5A5_5A5A);
    for i in 0..rng.count(2, 5) {
        let kind = [Kind::Web, Kind::Torrents, Kind::Debrid][rng.weighted(&[0.55, 0.25, 0.20])];
        let many = if kind == Kind::Web {
            rng.count(3, 9)
        } else {
            1
        };
        let first = rng.count(0, SERVERS.len() - 1);
        let servers = (0..many)
            .map(|s| Server {
                name: SERVERS[(first + s) % SERVERS.len()].to_owned(),
                pretends: pretenders.chance(0.15),
                health: if kind == Kind::Web { health(rng) } else { 0.95 },
                mbps: if rng.chance(0.15) {
                    rng.range(0.5, 3.0)
                } else {
                    rng.around(40.0, 0.8)
                },
                ms: rng.around(2500.0, 0.5),
            })
            .collect();
        addons.push(AddOn {
            url: format!("https://addon{i}.example/manifest.json"),
            kind,
            servers,
        });
    }
    let mut network = |name: &str, mbps: f64, stops_torrents: f64, blocks: f64| Network {
        name: name.into(),
        mbps: rng.around(mbps, 0.8),
        torrents: !rng.chance(stops_torrents),
        blocks: addons.iter().map(|_| rng.chance(blocks)).collect(),
    };
    let networks = [
        network("home", 80.0, 0.05, 0.03),
        network("mobile data", 10.0, 0.25, 0.08),
        network("elsewhere", 20.0, 0.60, 0.20),
    ];
    let away: [f64; 3] = if mobile {
        [0.6, 0.3, 0.1]
    } else {
        [0.95, 0.0, 0.05]
    };
    let likes = match rng.weighted(&[0.40, 0.14, 0.12, 0.10, 0.12, 0.12]) {
        1 => Likes::SmallFiles,
        2 => Likes::BigFiles,
        3 => Likes::Uhd,
        4 => Likes::NoTorrents,
        5 => Likes::AddOn(rng.count(0, addons.len() - 1)),
        _ => Likes::Nothing,
    };
    let mut day = 0.0;
    let evenings = (0..evenings)
        .map(|e| {
            day += rng.range(0.6, 2.4);
            for server in addons
                .iter_mut()
                .filter(|a| a.kind == Kind::Web)
                .flat_map(|a| &mut a.servers)
            {
                if rng.chance(1.0 / 70.0) {
                    server.health = health(rng);
                }
            }
            let network = &networks[rng.weighted(&away)];
            let secs = rng.range(5400.0, 8400.0);
            let mut sources = Vec::new();
            for (a, addon) in addons.iter().enumerate() {
                sources.extend(answers(rng, (e, a), addon, network, decodes, secs, likes));
            }
            Evening {
                day,
                network: network.name.clone(),
                sources,
                looks_in_time: rng.chance(0.75),
                bothers: rng.chance(0.4),
                knows_why: rng.chance(0.5),
            }
        })
        .collect();
    Household {
        prefs,
        likes,
        evenings,
    }
}

/// One add-on's sources for a film.
fn answers(
    rng: &mut Rng,
    (e, a): (usize, usize),
    addon: &AddOn,
    network: &Network,
    decodes: [bool; 4],
    secs: f64,
    likes: Likes,
) -> Vec<Source> {
    let mut servers: Vec<&Server> = Vec::new();
    if addon.kind == Kind::Web {
        for s in &addon.servers {
            servers.extend(std::iter::repeat_n(s, rng.weighted(&[0.25, 0.5, 0.25])));
        }
    } else {
        servers = vec![&addon.servers[0]; rng.count(3, 10)];
    }
    let mut out = Vec::new();
    for (n, server) in servers.into_iter().enumerate() {
        let resolution = [2160, 1080, 720, 480][rng.weighted(&[0.12, 0.48, 0.28, 0.12])];
        let mbps = rng.around(usual_mbps(resolution), 0.6);
        let gb = mbps * secs / 8.0 / 1024.0;
        let uhd = resolution == 2160;
        let has = [
            rng.chance(0.05),
            rng.chance(if uhd { 0.5 } else { 0.12 }),
            uhd && rng.chance(0.15),
            uhd,
        ];
        let undecoded = has.iter().zip(decodes).any(|(has, can)| *has && !can);
        let seeders = rng.around(18.0, 2.0).min(3000.0) as u32;
        // As many as opened of the real ones.
        let opens = match seeders {
            0 => 0.05,
            1..=4 => 0.19,
            5..=19 => 0.48,
            20..=49 => 0.60,
            _ => 0.92,
        };
        let through = !network.blocks[a] && (addon.kind != Kind::Torrents || network.torrents);
        let lives = rng.chance(if addon.kind == Kind::Torrents {
            opens
        } else {
            server.health
        });
        let ends = match (through && lives, undecoded) {
            (false, _) => Ends::Dead,
            (true, true) => Ends::Undecoded,
            (true, false) => Ends::Plays,
        };
        let slow = rng.f();
        let ms = match ends {
            Ends::Dead if addon.kind == Kind::Torrents => 40_000,
            Ends::Dead => {
                if slow < 0.7 {
                    2500
                } else {
                    20_000
                }
            }
            Ends::Undecoded => 4000,
            Ends::Plays if addon.kind == Kind::Torrents => 4000 + (slow * 8000.0) as u64,
            Ends::Plays => (server.ms * (0.7 + 0.6 * slow)) as u64,
        };
        let comes = network.mbps.min(server.mbps) * rng.range(0.8, 1.2);
        let mut label = format!("Film 2024 {resolution}p WEB-DL");
        for (on, word) in has.iter().zip(["AV1", "HEVC 10bit", "DV", ""]) {
            if *on && !word.is_empty() {
                label = format!("{label} {word}");
            }
        }
        if addon.kind != Kind::Web || rng.chance(0.7) {
            label = format!("{label}\n💾 {gb:.2} GB");
        }
        let stream = match addon.kind {
            Kind::Web => serde_json::json!({
                "name": format!("Site\n{resolution}p"),
                "title": format!("{label}\n🍃 {}", server.name),
                "url": format!("https://{}{a}.example/{e}/{n}.mkv", server.name.to_lowercase()),
            }),
            Kind::Torrents => serde_json::json!({
                "name": format!("Torrents\n{resolution}p"),
                "title": format!("{label}\n👤 {seeders}"),
                "infoHash": format!("{a:02x}{e:04x}{n:02x}"),
            }),
            Kind::Debrid => serde_json::json!({
                "name": format!("[RD+] Debrid\n{resolution}p"),
                "title": label,
                "url": format!("https://debrid{a}.example/{e}/{n}"),
            }),
        };
        let heavy = (mbps / usual_mbps(resolution)).log2();
        let liked = match likes {
            Likes::Nothing => 0.0,
            Likes::SmallFiles => -heavy,
            Likes::BigFiles => heavy,
            Likes::Uhd => f64::from(uhd) * 2.0,
            Likes::NoTorrents => -2.0 * f64::from(addon.kind == Kind::Torrents),
            Likes::AddOn(liked) => 2.0 * f64::from(liked == a),
        };
        out.push(Source {
            addon: a,
            addon_url: addon.url.clone(),
            stream: serde_json::from_value(stream).unwrap(),
            truth: Truth {
                ends,
                opens: ends != Ends::Dead || (through && server.pretends),
                ms,
                stutters: mbps > comes,
                resolution,
                kbps: (mbps * 1000.0) as u32,
                mbps: comes,
                liked,
            },
        });
    }
    // Add-ons list their sharpest first.
    out.sort_by_key(|s| std::cmp::Reverse(s.truth.resolution));
    out
}
