//! The scenarios the evaluation plays. Each holds what the addons send (labels written the way
//! real addons write them: Torrentio, Comet, MediaFusion, plain web addons) and, hidden from
//! every strategy, what each link really does when played.
//!
//! Two sets:
//! - [`regressions`]: hand-written cases, one per failure the 2026-12-19 round set out to fix,
//!   plus controls where the old choice was already right;
//! - [`generated`]: a seeded random corpus drawn from the model in [`Model`]. Its numbers are
//!   assumptions (documented there), not measurements: the evaluation shows how each strategy
//!   does *if* links behave like this, which is what an offline test can show.

use std::collections::HashMap;

use tutio_core::autopick::{Binge, Quality, TorrentPolicy};
use tutio_core::types::Stream;

/// What happens when the player tries a link.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// First picture after this many ms.
    Plays(u64),
    /// An error after this many ms.
    Fails(u64),
    /// A torrent nobody seeds: its metadata never arrives (the player's 40 s watchdog).
    NoMetadata,
    /// A torrent that opens after this many ms but has no peer to send data.
    NoPeers(u64),
    /// A web link that connects and never shows a picture.
    Stalls,
    /// A debrid service's few seconds of "downloading…" instead of the file.
    Placeholder,
}

/// What the picture is like once it plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Picture {
    Fine,
    /// A cinema recording.
    Cam,
    /// Two pictures side by side.
    ThreeD,
    /// Dolby Vision without a fallback, on a screen that can't show it.
    WrongColours,
}

/// The hidden truth about a link.
#[derive(Debug, Clone)]
pub struct Truth {
    pub outcome: Outcome,
    pub right_episode: bool,
    /// The person can follow it: their own language or the original audio.
    pub wanted_audio: bool,
    /// A dub in the person's own language (only means something when it isn't English).
    pub own_language: bool,
    pub picture: Picture,
    pub resolution: u32,
}

pub struct Link {
    pub stream: Stream,
    pub truth: Truth,
}

pub struct Addon {
    pub url: String,
    /// When its answer arrives; past 12 s it never counts.
    pub answer_ms: u64,
    pub links: Vec<Link>,
    /// Believed to be down: asked, and not waited for with something to play in hand.
    pub down: bool,
}

impl Addon {
    /// One that never answers: its request ends with its time.
    pub fn silent(down: bool) -> Self {
        Self {
            down,
            ..addon("silent", 20_000, Vec::new())
        }
    }
}

/// An addon's past with one kind of link, as the store keeps it.
#[derive(Debug, Clone, Copy)]
pub struct Past {
    pub ok: f64,
    pub fail: f64,
    pub avg_ms: f64,
    pub age_days: f64,
}

pub struct Scenario {
    pub name: String,
    pub app_language: &'static str,
    pub audio_langs: Option<&'static str>,
    pub quality: Quality,
    pub torrents: TorrentPolicy,
    pub max_size_gb: Option<f64>,
    pub mobile: bool,
    /// `tt…` for a film, `tt…:s:e` for an episode.
    pub id: String,
    pub binge: Option<Binge>,
    pub addons: Vec<Addon>,
    /// Per addon URL: its past with direct links and with torrents.
    pub past: HashMap<String, (Option<Past>, Option<Past>)>,
    /// Links tried here lately, by link key: (ok, fail, age in days).
    pub link_past: HashMap<String, (f64, f64, f64)>,
}

// ---- building links the way addons write them -----------------------------------------

pub fn torrent(title: &str, hash: &str, file_idx: Option<u32>) -> Stream {
    let mut v = serde_json::json!({ "name": "Torrentio\n", "title": title, "infoHash": hash });
    if let Some(i) = file_idx {
        v["fileIdx"] = i.into();
    }
    serde_json::from_value(v).unwrap()
}

/// A Torrentio-style P2P link: name "Torrentio\n1080p", title with the release, seeders, size
/// and language line.
pub fn torrentio(
    res: &str,
    release: &str,
    seeders: u32,
    size: &str,
    langs: &str,
    hash: &str,
) -> Stream {
    let title = format!("{release}\n👤 {seeders} 💾 {size} ⚙️ ThePirateBay\n{langs}");
    let mut s = torrent(title.trim_end(), hash, None);
    s.name = Some(format!("Torrentio\n{res}"));
    s
}

pub fn direct(name: &str, title: &str, url: &str) -> Stream {
    serde_json::from_value(serde_json::json!({ "name": name, "title": title, "url": url })).unwrap()
}

pub fn with_group(mut s: Stream, group: &str) -> Stream {
    s.behavior_hints.binge_group = Some(group.into());
    s
}

pub fn plays(ms: u64, resolution: u32) -> Truth {
    Truth {
        outcome: Outcome::Plays(ms),
        right_episode: true,
        wanted_audio: true,
        own_language: false,
        picture: Picture::Fine,
        resolution,
    }
}

pub fn outcome(outcome: Outcome, resolution: u32) -> Truth {
    Truth {
        outcome,
        ..plays(0, resolution)
    }
}

fn scenario(name: &str, app_language: &'static str, id: &str, addons: Vec<Addon>) -> Scenario {
    Scenario {
        name: name.into(),
        app_language,
        audio_langs: None,
        quality: Quality::Fhd,
        torrents: TorrentPolicy::Allow,
        max_size_gb: None,
        mobile: false,
        id: id.into(),
        binge: None,
        addons,
        past: HashMap::new(),
        link_past: HashMap::new(),
    }
}

fn addon(url: &str, answer_ms: u64, links: Vec<(Stream, Truth)>) -> Addon {
    Addon {
        url: url.into(),
        answer_ms,
        links: links
            .into_iter()
            .map(|(stream, truth)| Link { stream, truth })
            .collect(),
        down: false,
    }
}

// ---- hand-written regressions ----------------------------------------------------------

/// One scenario per failure the round set out to fix, and controls where the old choice was
/// already right. Each says what a person would have seen.
pub fn regressions() -> Vec<Scenario> {
    let mut out = Vec::new();

    // Control: an English film, healthy torrents. Everyone plays the 1080p.
    out.push(scenario(
        "control: healthy torrents (en)",
        "en",
        "tt1",
        vec![addon(
            "torrentio",
            600,
            vec![
                (
                    torrentio(
                        "4k",
                        "Film.2024.2160p.WEB-DL.DDP5.1.HDR",
                        300,
                        "14.2 GB",
                        "",
                        "a1",
                    ),
                    plays(9000, 2160),
                ),
                (
                    torrentio(
                        "1080p",
                        "Film.2024.1080p.WEB-DL.x264",
                        900,
                        "2.1 GB",
                        "",
                        "a2",
                    ),
                    plays(4000, 1080),
                ),
                (
                    torrentio(
                        "720p",
                        "Film.2024.720p.WEB-DL.x264",
                        400,
                        "1.1 GB",
                        "",
                        "a3",
                    ),
                    plays(3500, 720),
                ),
            ],
        )],
    ));

    // Control: a debrid user whose links are all cached.
    out.push(scenario(
        "control: all cached (pt-BR)",
        "pt-BR",
        "tt2",
        vec![addon(
            "torrentio-rd",
            900,
            vec![
                (
                    direct(
                        "[RD+] Torrentio\n1080p",
                        "Filme.2024.1080p.WEB-DL\n💾 2.3 GB",
                        "https://rd/1",
                    ),
                    plays(2000, 1080),
                ),
                (
                    direct(
                        "[RD+] Torrentio\n720p",
                        "Filme.2024.720p.WEB-DL\n💾 1.1 GB",
                        "https://rd/2",
                    ),
                    plays(1800, 720),
                ),
            ],
        )],
    ));

    // Torrentio marks Brazilian dubs with 🇵🇹 only: the old markers missed them, and a
    // pt-BR viewer got the original before the dub.
    {
        let mut s = scenario(
            "pt-BR dub flagged 🇵🇹 by a torrent add-on",
            "pt-BR",
            "tt3",
            vec![addon(
                "torrentio",
                700,
                vec![
                    (
                        torrentio(
                            "1080p",
                            "Film.2024.1080p.WEB-DL.x264",
                            900,
                            "2.1 GB",
                            "",
                            "b1",
                        ),
                        plays(4000, 1080),
                    ),
                    (
                        torrentio(
                            "1080p",
                            "Film.2024.1080p.WEB-DL.x264-GRP",
                            150,
                            "2.3 GB",
                            "🇵🇹",
                            "b2",
                        ),
                        Truth {
                            own_language: true,
                            ..plays(5000, 1080)
                        },
                    ),
                ],
            )],
        );
        s.quality = Quality::Fhd;
        out.push(s);
    }

    // An English viewer, and the best-seeded links are Russian and Italian dubs.
    out.push(scenario(
        "foreign dubs on top (en)",
        "en",
        "tt4",
        vec![addon(
            "torrentio",
            600,
            vec![
                (
                    torrentio(
                        "1080p",
                        "Film.2024.1080p.WEB-DL.RUS",
                        2400,
                        "2.2 GB",
                        "🇷🇺",
                        "c1",
                    ),
                    Truth {
                        wanted_audio: false,
                        ..plays(3500, 1080)
                    },
                ),
                (
                    torrentio(
                        "1080p",
                        "Film.2024.1080p.iTA.WEBDL",
                        1900,
                        "2.0 GB",
                        "🇮🇹",
                        "c2",
                    ),
                    Truth {
                        wanted_audio: false,
                        ..plays(3500, 1080)
                    },
                ),
                (
                    torrentio("1080p", "Film.2024.1080p.WEB-DL", 120, "2.1 GB", "", "c3"),
                    plays(6000, 1080),
                ),
            ],
        )],
    ));

    // The best-seeded link of the episode is in fact the episode before it.
    out.push(scenario(
        "wrong episode on top (en)",
        "en",
        "tt5:2:5",
        vec![addon(
            "torrentio",
            600,
            vec![
                (
                    torrentio(
                        "1080p",
                        "Show.S02E04.1080p.WEB-DL",
                        3000,
                        "1.4 GB",
                        "",
                        "d1",
                    ),
                    Truth {
                        right_episode: false,
                        ..plays(3000, 1080)
                    },
                ),
                (
                    torrentio("1080p", "Show.S02E05.1080p.WEB-DL", 200, "1.4 GB", "", "d2"),
                    plays(5000, 1080),
                ),
            ],
        )],
    ));

    // A debrid addon lists an uncached 4K first: the service answers with a "downloading…"
    // clip, which the old player counted as the film playing (and ending).
    {
        let mut s = scenario(
            "uncached debrid first (en, best)",
            "en",
            "tt6",
            vec![addon(
                "torrentio-rd",
                900,
                vec![
                    (
                        direct(
                            "[RD download] Torrentio\n4k",
                            "Film.2024.2160p.BluRay.REMUX\n💾 61 GB",
                            "https://rd/u1",
                        ),
                        outcome(Outcome::Placeholder, 2160),
                    ),
                    (
                        direct(
                            "[RD+] Torrentio\n4k",
                            "Film.2024.2160p.WEB-DL\n💾 15 GB",
                            "https://rd/c1",
                        ),
                        plays(2500, 2160),
                    ),
                ],
            )],
        );
        s.quality = Quality::Best;
        out.push(s);
    }

    // A fast addon with only a cam; a slower one (3.5 s) with the real thing. The old window
    // closed 2.5 s after the first playable answer.
    out.push(scenario(
        "fast cam, slow good addon (en)",
        "en",
        "tt7",
        vec![
            addon(
                "fast",
                400,
                vec![(
                    direct("Fast\n1080p", "Film 2024 HDCAM 1080p", "https://fast/cam"),
                    Truth {
                        picture: Picture::Cam,
                        ..plays(1500, 1080)
                    },
                )],
            ),
            addon(
                "slow",
                3500,
                vec![(
                    direct("Slow\n1080p", "Film.2024.1080p.WEB-DL", "https://slow/ok"),
                    plays(2000, 1080),
                )],
            ),
        ],
    ));

    // Opened again after a failure: the top link is the dead one from last night.
    {
        let mut s = scenario(
            "dead source from last night (en)",
            "en",
            "tt8",
            vec![addon(
                "torrentio",
                600,
                vec![
                    (
                        torrentio("1080p", "Film.2024.1080p.BluRay", 1500, "9.8 GB", "", "e1"),
                        outcome(Outcome::NoMetadata, 1080),
                    ),
                    (
                        torrentio("1080p", "Film.2024.1080p.WEB-DL", 500, "2.2 GB", "", "e2"),
                        plays(5000, 1080),
                    ),
                ],
            )],
        );
        s.link_past.insert("e1:4294967295".into(), (0.0, 1.0, 0.5));
        out.push(s);
    }

    // An addon that failed a few times two months ago and works now. The old history never
    // faded with time, so it stayed below a worse addon for good.
    {
        let mut s = scenario(
            "old failures, works now (en)",
            "en",
            "tt9",
            vec![
                addon(
                    "recovered",
                    600,
                    vec![(
                        direct("R\n1080p", "Film.2024.1080p.WEB-DL", "https://rec/1"),
                        plays(2000, 1080),
                    )],
                ),
                addon(
                    "mediocre",
                    600,
                    vec![(
                        direct("M\n720p", "Film.2024.720p.WEB-DL", "https://med/1"),
                        plays(2500, 720),
                    )],
                ),
            ],
        );
        s.past.insert(
            "recovered".into(),
            (
                Some(Past {
                    ok: 0.0,
                    fail: 8.0,
                    avg_ms: 0.0,
                    age_days: 60.0,
                }),
                None,
            ),
        );
        out.push(s);
    }

    // A debrid addon whose torrents crawl here but whose direct links are instant; another
    // addon's links fail today. Mixed history dragged the good direct links down.
    {
        let mut s = scenario(
            "torrents drag direct sources (en)",
            "en",
            "tt10",
            vec![
                addon(
                    "debrid",
                    800,
                    vec![(
                        direct("[RD+] D\n1080p", "Film.2024.1080p.WEB-DL", "https://deb/1"),
                        plays(2000, 1080),
                    )],
                ),
                addon(
                    "other",
                    700,
                    vec![
                        (
                            direct("O\n1080p", "Film.2024.1080p.WEB-DL", "https://oth/1"),
                            outcome(Outcome::Fails(4000), 1080),
                        ),
                        (
                            direct("O\n1080p", "Film.2024.1080p.WEBRip", "https://oth/2"),
                            outcome(Outcome::Stalls, 1080),
                        ),
                    ],
                ),
            ],
        );
        s.past.insert(
            "debrid".into(),
            (
                Some(Past {
                    ok: 3.0,
                    fail: 0.0,
                    avg_ms: 2000.0,
                    age_days: 2.0,
                }),
                Some(Past {
                    ok: 2.0,
                    fail: 6.0,
                    avg_ms: 30_000.0,
                    age_days: 2.0,
                }),
            ),
        );
        out.push(s);
    }

    // The next episode: the release the last one played from (a season pack, partly
    // downloaded) against a better-seeded release in a foreign dub.
    {
        let mut s = scenario(
            "binge: same release next (pt-BR)",
            "pt-BR",
            "tt11:1:4",
            vec![addon(
                "torrentio",
                600,
                vec![
                    (
                        torrentio(
                            "1080p",
                            "Show.S01E04.1080p.WEB-DL.LATINO",
                            2500,
                            "1.5 GB",
                            "🇲🇽",
                            "f1",
                        ),
                        Truth {
                            wanted_audio: false,
                            ..plays(4000, 1080)
                        },
                    ),
                    (
                        with_group(
                            torrent(
                                "Show.S01.1080p.WEB-DL\nShow.S01E04.mkv\n👤 60 💾 12 GB ⚙️ ThePirateBay",
                                "pack",
                                Some(3),
                            ),
                            "torrentio|1080p|pack",
                        ),
                        Truth {
                            own_language: false,
                            ..plays(2500, 1080)
                        },
                    ),
                    (
                        torrentio("1080p", "Show.S01E04.1080p.WEB-DL", 400, "1.4 GB", "", "f3"),
                        plays(6000, 1080),
                    ),
                ],
            )],
        );
        s.binge = Some(Binge {
            addon_url: "torrentio".into(),
            binge_group: Some("torrentio|1080p|pack".into()),
            info_hash: Some("pack".into()),
        });
        out.push(s);
    }

    // Stale seeders: the label says hundreds, the swarm is gone once the torrent opens.
    out.push(scenario(
        "stale seeders, no peers (en)",
        "en",
        "tt12",
        vec![addon(
            "torrentio",
            600,
            vec![
                (
                    torrentio("1080p", "Film.2024.1080p.BluRay", 800, "8 GB", "", "g1"),
                    outcome(Outcome::NoPeers(6000), 1080),
                ),
                (
                    torrentio("1080p", "Film.2024.1080p.WEB-DL", 700, "2 GB", "", "g2"),
                    outcome(Outcome::NoPeers(5000), 1080),
                ),
                (
                    torrentio("1080p", "Film.2024.1080p.WEBRip", 300, "2 GB", "", "g3"),
                    plays(6000, 1080),
                ),
            ],
        )],
    ));

    // A whole-series pack of 1.2 TB, read as 1.2 GB: it passed a 20 GB size limit.
    {
        let mut s = scenario(
            "1.2 TB pack under a 20 GB limit (en)",
            "en",
            "tt13:3:2",
            vec![addon(
                "torrentio",
                600,
                vec![
                    (
                        torrentio(
                            "1080p",
                            "Show.Complete.Series.S01-S09.1080p.BluRay\nShow.S03E02.mkv",
                            2500,
                            "1.2 TB",
                            "",
                            "h1",
                        ),
                        outcome(Outcome::NoPeers(15000), 1080),
                    ),
                    (
                        torrentio("1080p", "Show.S03E02.1080p.WEB-DL", 90, "1.3 GB", "", "h2"),
                        plays(6000, 1080),
                    ),
                ],
            )],
        );
        s.max_size_gb = Some(20.0);
        out.push(s);
    }

    // A phone: the top 4K link is Dolby Vision only (wrong colours there).
    {
        let mut s = scenario(
            "Dolby Vision only on a phone (en, best)",
            "en",
            "tt14",
            vec![addon(
                "torrentio-rd",
                800,
                vec![
                    (
                        direct(
                            "[RD+] Torrentio\n4k DV",
                            "Film.2024.2160p.WEB-DL.DV\n💾 16 GB",
                            "https://rd/dv",
                        ),
                        Truth {
                            picture: Picture::WrongColours,
                            ..plays(2500, 2160)
                        },
                    ),
                    (
                        direct(
                            "[RD+] Torrentio\n4k HDR",
                            "Film.2024.2160p.WEB-DL.HDR10\n💾 15 GB",
                            "https://rd/hdr",
                        ),
                        plays(2500, 2160),
                    ),
                ],
            )],
        );
        s.quality = Quality::Best;
        s.mobile = true;
        out.push(s);
    }

    // Twelve links fail (an addon down today), the thirteenth plays. The old player gave up
    // after twelve.
    {
        let mut dead: Vec<(Stream, Truth)> = (0..12)
            .map(|i| {
                (
                    direct(
                        "Down\n1080p",
                        "Film.2024.1080p.WEB-DL",
                        &format!("https://down/{i}"),
                    ),
                    outcome(Outcome::Fails(1500), 1080),
                )
            })
            .collect();
        dead.push((
            direct("Down\n720p", "Film.2024.720p.WEB-DL", "https://down/ok"),
            plays(2000, 720),
        ));
        out.push(scenario(
            "twelve dead, then one (en)",
            "en",
            "tt15",
            vec![addon("down", 500, dead)],
        ));
    }

    // A debrid addon is down (or its subscription ended) with more links than there are tries;
    // a plain one has the film a step below in picture.
    {
        let dead = (0..26)
            .map(|i| {
                (
                    direct(
                        "[RD+] Down\n1080p",
                        "Film.2024.1080p.WEB-DL",
                        &format!("https://down/{i}"),
                    ),
                    outcome(Outcome::Fails(1500), 1080),
                )
            })
            .collect();
        let fine = vec![(
            direct("Site\n720p", "Film.2024.720p", "https://site/ok"),
            plays(2000, 720),
        )];
        out.push(scenario(
            "an addon down with 26 links, another works (en)",
            "en",
            "tt17",
            vec![addon("down", 500, dead), addon("site", 600, fine)],
        ));
    }

    // The sharpest picture: a healthy 4K torrent of 25 GB beside a web 1080p.
    {
        let mut s = scenario(
            "4K torrent beside a web 1080p (en, best)",
            "en",
            "tt18",
            vec![
                addon(
                    "torrentio",
                    600,
                    vec![(
                        torrentio(
                            "4k HDR",
                            "Film.2023.2160p.WEB-DL.HDR10",
                            500,
                            "25 GB",
                            "",
                            "k4",
                        ),
                        plays(7000, 2160),
                    )],
                ),
                addon(
                    "site",
                    500,
                    vec![(
                        direct("Site\n1080p", "Film.2023.1080p", "https://site/hd"),
                        plays(2000, 1080),
                    )],
                ),
            ],
        );
        s.quality = Quality::Best;
        out.push(s);
    }

    // App in English, audio set to Portuguese: the dub is what this person wants.
    {
        let mut s = scenario(
            "audio preference over app language",
            "en",
            "tt16",
            vec![addon(
                "torrentio",
                600,
                vec![
                    (
                        torrentio("1080p", "Film.2024.1080p.WEB-DL", 900, "2.1 GB", "", "i1"),
                        plays(4000, 1080),
                    ),
                    (
                        torrentio(
                            "1080p",
                            "Filme.2024.1080p.WEB-DL.DUAL",
                            300,
                            "2.3 GB",
                            "Dual Audio / 🇬🇧 / 🇵🇹",
                            "i2",
                        ),
                        Truth {
                            own_language: true,
                            ..plays(4500, 1080)
                        },
                    ),
                ],
            )],
        );
        s.audio_langs = Some("por,eng");
        out.push(s);
    }

    out
}

// ---- generated corpus --------------------------------------------------------------------

/// SplitMix64: a tiny seeded generator, so the corpus is the same on every run and machine.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.next() as usize % items.len()]
    }
    /// Index chosen with these weights.
    pub fn weighted(&mut self, weights: &[f64]) -> usize {
        let total: f64 = weights.iter().sum();
        let mut x = self.f() * total;
        for (i, w) in weights.iter().enumerate() {
            if x < *w {
                return i;
            }
            x -= w;
        }
        weights.len() - 1
    }
}

/// The assumptions of the generated corpus, in one place. Change them and the evaluation
/// says how each strategy fares in that world.
#[derive(Debug, Clone)]
pub struct Model {
    /// Share of P2P links whose swarm is gone (the label's seeders may still say otherwise).
    pub dead_swarm: f64,
    /// Share of labels whose seeder count is stale (high, while the swarm is gone).
    pub stale_seeders: f64,
    /// A cached debrid link plays this often; an uncached one shows a clip this often.
    pub cached_plays: f64,
    pub uncached_clip: f64,
    /// Uncached debrid links whose name says nothing about it (Jackettio, StremThru).
    pub unmarked_uncached: f64,
    /// Plain web addons: plays, fails, stalls.
    pub web: [f64; 3],
    /// Wrong episodes labelled as such, and wrong ones that say nothing.
    pub wrong_episode: f64,
    pub wrong_episode_silent: f64,
    pub cam: f64,
    pub three_d: f64,
    /// Dolby Vision without HDR10 among 4K links, and how often it shows wrong colours.
    pub dv_only: f64,
    pub dv_wrong_mobile: f64,
    pub dv_wrong_desktop: f64,
    /// AV1 links, and how often a phone can't decode one.
    pub av1: f64,
    pub av1_fails_mobile: f64,
    /// Audio of a link: original, own-language dub (non-English viewers), another language's
    /// dub, multi-audio (original included). Plus untagged foreign dubs.
    pub audio: [f64; 4],
    pub silent_foreign: f64,
    /// An addon's health today drifted away from what its history says.
    pub drift: f64,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            dead_swarm: 0.12,
            stale_seeders: 0.15,
            cached_plays: 0.97,
            uncached_clip: 0.85,
            unmarked_uncached: 0.15,
            web: [0.80, 0.12, 0.08],
            wrong_episode: 0.06,
            wrong_episode_silent: 0.02,
            cam: 0.03,
            three_d: 0.01,
            dv_only: 0.3,
            dv_wrong_mobile: 0.9,
            dv_wrong_desktop: 0.2,
            av1: 0.03,
            av1_fails_mobile: 0.5,
            audio: [0.60, 0.15, 0.15, 0.10],
            silent_foreign: 0.03,
            drift: 0.2,
        }
    }
}

impl Model {
    /// Web add-ons as they were on 2026-12-29 in a Brazilian household (`docs/autopick.md`,
    /// *Reading the file*): half of the web links opened didn't play.
    pub fn half_dead_web() -> Self {
        Self {
            web: [0.50, 0.44, 0.06],
            ..Self::default()
        }
    }

    /// A world where labels say much less: most uncached links unmarked, many wrong episodes
    /// and foreign dubs untagged, histories that no longer match the addons.
    pub fn harsh() -> Self {
        Self {
            unmarked_uncached: 0.6,
            wrong_episode: 0.03,
            wrong_episode_silent: 0.08,
            silent_foreign: 0.12,
            stale_seeders: 0.4,
            drift: 0.6,
            ..Self::default()
        }
    }
}

/// Language groups: (app language, flag, words in release names).
const LANGS: &[(&str, &str, &[&str])] = &[
    ("pt-BR", "🇵🇹", &["DUAL", "Dublado", "NACIONAL"]),
    ("es", "🇲🇽", &["LATINO", "CASTELLANO", "Spanish"]),
    ("fr", "🇫🇷", &["FRENCH", "VFF", "TRUEFRENCH"]),
    ("de", "🇩🇪", &["GERMAN", "German.DL"]),
    ("it", "🇮🇹", &["iTA", "ITALIAN"]),
    ("ru", "🇷🇺", &["RUS", "Russian"]),
    ("hi", "🇮🇳", &["Hindi"]),
    ("pl", "🇵🇱", &["PL", "Lektor"]),
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    TorrentioP2p,
    TorrentioDebrid,
    CometDebrid,
    MediaFusionDebrid,
    Web,
}

/// A seeded corpus of `n` evenings.
pub fn generated(n: usize, seed: u64) -> Vec<Scenario> {
    generated_in(&Model::default(), n, seed)
}

/// A seeded corpus drawn from the model `m`.
pub fn generated_in(m: &Model, n: usize, seed: u64) -> Vec<Scenario> {
    let mut rng = Rng::new(seed);
    (0..n).map(|i| one(m, &mut rng, i)).collect()
}

fn one(m: &Model, rng: &mut Rng, index: usize) -> Scenario {
    // Who is watching.
    let lang = ["pt-BR", "en", "es", "fr", "de"][rng.weighted(&[0.40, 0.25, 0.15, 0.10, 0.10])];
    let audio_langs = if rng.chance(0.10) {
        Some(*rng.pick(&["por,eng", "eng", "spa,eng", "fre", "ger,eng"]))
    } else {
        None
    };
    // The language whose dubs this person wants (the audio preference wins).
    let listening = match audio_langs {
        Some(a) if a.starts_with("por") => "pt-BR",
        Some(a) if a.starts_with("eng") => "en",
        Some(a) if a.starts_with("spa") => "es",
        Some(a) if a.starts_with("fre") => "fr",
        Some(a) if a.starts_with("ger") => "de",
        _ => lang,
    };
    let quality = [Quality::Fhd, Quality::Best, Quality::Hd][rng.weighted(&[0.7, 0.2, 0.1])];
    let torrents = [
        TorrentPolicy::Allow,
        TorrentPolicy::Avoid,
        TorrentPolicy::Never,
    ][rng.weighted(&[0.8, 0.12, 0.08])];
    let mobile = rng.chance(0.35);
    let series = rng.chance(0.5);
    let (season, episode) = (rng.range(1, 6) as u32, rng.range(1, 12) as u32);
    let id = if series {
        format!("tt{index}:{season}:{episode}")
    } else {
        format!("tt{index}")
    };
    let title = if series { "Show" } else { "Film" };

    // Which addons this person has.
    let kinds = [
        Kind::TorrentioP2p,
        Kind::TorrentioDebrid,
        Kind::CometDebrid,
        Kind::MediaFusionDebrid,
        Kind::Web,
    ];
    let mut chosen: Vec<Kind> = kinds.iter().copied().filter(|_| rng.chance(0.4)).collect();
    if chosen.is_empty() {
        chosen.push(*rng.pick(&kinds));
    }
    let mut addons = Vec::new();
    let mut past = HashMap::new();
    let mut link_past = HashMap::new();
    let mut binge = None;
    for (a, kind) in chosen.iter().enumerate() {
        let url = format!("addon{a}-{}", kind_name(*kind));
        // How fast it answers: most within a second or two, some slow, a few too slow.
        let answer_ms = match rng.weighted(&[0.80, 0.15, 0.05]) {
            0 => rng.range(250, 2500),
            1 => rng.range(3000, 9000),
            _ => rng.range(12_500, 20_000),
        };
        // Its health today, per kind of link, and the history it left here.
        let health_draw = |rng: &mut Rng| [1.0, 0.6, 0.15][rng.weighted(&[0.7, 0.2, 0.1])];
        let (h_direct_past, h_torrent_past) = (health_draw(rng), health_draw(rng));
        let drift = rng.chance(m.drift);
        let (h_direct, h_torrent) = if drift {
            (health_draw(rng), health_draw(rng))
        } else {
            (h_direct_past, h_torrent_past)
        };
        let history = |rng: &mut Rng, h: f64| {
            let n = rng.range(0, 8) as f64;
            (n > 0.0).then(|| {
                let ok = (n * h).round();
                Past {
                    ok,
                    fail: n - ok,
                    avg_ms: if ok > 0.0 {
                        rng.range(1500, 15_000) as f64
                    } else {
                        0.0
                    },
                    age_days: rng.f() * 90.0,
                }
            })
        };
        let p_direct = history(rng, h_direct_past);
        let p_torrent = history(rng, h_torrent_past);
        past.insert(url.clone(), (p_direct, p_torrent));

        let count = rng.range(3, 30) as usize;
        let mut links = Vec::new();
        for l in 0..count {
            let (stream, truth) = link(
                m,
                rng,
                *kind,
                &url,
                l,
                title,
                series,
                (season, episode),
                listening,
                mobile,
                h_direct,
                h_torrent,
            );
            links.push(Link { stream, truth });
        }
        // Addons list their best first: by resolution, then seeders (Torrentio's order).
        links.sort_by_key(|l| std::cmp::Reverse((l.truth.resolution, seeders_of(&l.stream))));
        // A link tried here lately (a third of evenings): its past matches what it does now
        // most of the time.
        if rng.chance(0.33) && !links.is_empty() {
            let l = rng.pick(&links);
            let works = matches!(l.truth.outcome, Outcome::Plays(_));
            let agrees = rng.chance(0.85);
            let (ok, fail) = if works == agrees {
                (1.0, 0.0)
            } else {
                (0.0, 1.0)
            };
            link_past.insert(
                tutio_core::autopick::source_key(&l.stream),
                (ok, fail, rng.f() * 5.0),
            );
        }
        // The previous episode played from one of this addon's releases: usually one in the
        // picture the person asks for (this app chose it), sometimes another.
        if series && binge.is_none() && rng.chance(0.4) {
            let asked = match quality {
                Quality::Best => 2160,
                Quality::Fhd => 1080,
                Quality::Hd => 720,
            };
            let usual = rng.chance(0.7);
            let candidates: Vec<&Link> = links
                .iter()
                .filter(|l| l.stream.behavior_hints.binge_group.is_some())
                .filter(|l| !usual || l.truth.resolution == asked)
                .collect();
            if !candidates.is_empty() {
                let l = *rng.pick(&candidates);
                binge = Some(Binge {
                    addon_url: url.clone(),
                    binge_group: l.stream.behavior_hints.binge_group.clone(),
                    // Only a season pack shares its torrent between episodes: a release of
                    // single episodes has another hash every week.
                    info_hash: l.stream.file_idx.and(l.stream.info_hash.clone()),
                });
            }
        }
        addons.push(Addon {
            url,
            answer_ms,
            down: false,
            links,
        });
    }
    // The release the last episode played from: the person kept its audio. Tonight's file is
    // another one, as healthy as any (its own seeders, its own place in the debrid cache);
    // only a season pack's torrent is already known to the engine and starts faster.
    if let Some(b) = &binge {
        for a in addons.iter_mut().filter(|a| a.url == b.addon_url) {
            for l in a.links.iter_mut() {
                if l.stream.behavior_hints.binge_group == b.binge_group && l.truth.right_episode {
                    let same_pack = b.info_hash.is_some() && l.stream.info_hash == b.info_hash;
                    l.truth.outcome = match l.truth.outcome {
                        Outcome::Plays(ms) if same_pack => Outcome::Plays(ms / 2),
                        Outcome::Plays(ms) => Outcome::Plays(ms),
                        other => {
                            // The draws the corpus always made here, so every other evening
                            // stays the one it was.
                            if rng.chance(0.8) {
                                rng.range(1500, 4000);
                            }
                            other
                        }
                    };
                    l.truth.wanted_audio = true;
                }
            }
        }
    }
    Scenario {
        name: format!("generated #{index}"),
        app_language: lang,
        audio_langs,
        quality,
        torrents,
        max_size_gb: rng.chance(0.1).then_some(20.0),
        mobile,
        id,
        binge,
        addons,
        past,
        link_past,
    }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::TorrentioP2p => "torrentio",
        Kind::TorrentioDebrid => "torrentio-rd",
        Kind::CometDebrid => "comet",
        Kind::MediaFusionDebrid => "mediafusion",
        Kind::Web => "web",
    }
}

fn seeders_of(s: &Stream) -> u32 {
    tutio_core::autopick::traits(s).seeders.unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn link(
    m: &Model,
    rng: &mut Rng,
    kind: Kind,
    addon_url: &str,
    l: usize,
    title: &str,
    series: bool,
    (season, episode): (u32, u32),
    listening: &str,
    mobile: bool,
    h_direct: f64,
    h_torrent: f64,
) -> (Stream, Truth) {
    // The release.
    let resolution = [2160u32, 1080, 720, 480, 0][rng.weighted(&[0.15, 0.45, 0.25, 0.10, 0.05])];
    let true_res = if resolution == 0 { 1080 } else { resolution };
    let res_label = match resolution {
        2160 => "2160p",
        0 => "",
        1080 => "1080p",
        720 => "720p",
        _ => "480p",
    };
    let mut source = *rng.pick(&["WEB-DL", "WEB-DL", "WEBRip", "BluRay", "HDTV"]);
    let mut tags: Vec<String> = Vec::new();
    let mut truth = plays(0, true_res);
    // Episode.
    let mut name_ep = String::new();
    let mut file_idx = None;
    if series {
        let r = rng.f();
        if r < m.wrong_episode {
            name_ep = format!("S{season:02}E{:02}", episode + 1);
            truth.right_episode = false;
        } else if r < m.wrong_episode + m.wrong_episode_silent {
            truth.right_episode = false;
        } else if r < 0.2 {
            // A season pack, with the episode's file named and indexed.
            name_ep = format!("S{season:02}");
            file_idx = Some(episode);
        } else {
            name_ep = format!("S{season:02}E{episode:02}");
        }
    }
    // Audio.
    let own = LANGS.iter().find(|(code, _, _)| *code == listening);
    let mut flags = Vec::new();
    match rng.weighted(&m.audio) {
        // A dub in the person's language (for an English speaker: the original).
        1 => {
            if let Some((_, flag, words)) = own {
                tags.push(rng.pick(words).to_string());
                flags.push(flag.to_string());
                truth.own_language = true;
            }
        }
        2 => {
            let foreign: Vec<_> = LANGS
                .iter()
                .filter(|(code, _, _)| *code != listening)
                .collect();
            let (_, flag, words) = *rng.pick(&foreign);
            let word = rng.pick(words).to_string();
            // "DUAL" and "German DL" releases carry the original audio too.
            truth.wanted_audio = word == "DUAL" || word == "German.DL";
            tags.push(word);
            flags.push(flag.to_string());
        }
        3 => {
            tags.push("MULTi".into());
            flags.extend(["Multi Audio".to_string(), "🇬🇧".to_string()]);
            if let Some((_, flag, _)) = own
                && rng.chance(0.5)
            {
                flags.push(flag.to_string());
                truth.own_language = true;
            }
        }
        _ => {}
    }
    if rng.chance(m.silent_foreign) {
        truth.wanted_audio = false;
        truth.own_language = false;
    }
    // Picture.
    if rng.chance(m.cam) {
        // A recording names no real source.
        source = *rng.pick(&["HDCAM", "CAM", "TS", "HDTS"]);
        truth.picture = Picture::Cam;
    } else if rng.chance(m.three_d) {
        tags.push("3D.HSBS".into());
        truth.picture = Picture::ThreeD;
    }
    if true_res == 2160 && rng.chance(m.dv_only) {
        tags.push("DV".into());
        let wrong = if mobile {
            m.dv_wrong_mobile
        } else {
            m.dv_wrong_desktop
        };
        if rng.chance(wrong) {
            truth.picture = Picture::WrongColours;
        }
    } else if true_res == 2160 {
        tags.push("HDR10".into());
    }
    let av1 = rng.chance(m.av1);
    if av1 {
        tags.push("AV1".into());
    } else {
        tags.push((*rng.pick(&["x264", "x265", "H.264"])).into());
    }
    let size_gb = {
        let base = match true_res {
            2160 => 8.0 + rng.f() * 40.0,
            1080 => 1.5 + rng.f() * 9.0,
            720 => 0.7 + rng.f() * 3.0,
            _ => 0.3 + rng.f() * 1.0,
        };
        let base = if series && file_idx.is_none() {
            base / 4.0
        } else {
            base
        };
        if file_idx.is_some() {
            base * 10.0
        } else {
            base
        }
    };
    let size = if size_gb < 1.0 {
        format!("{:.0} MB", size_gb * 1024.0)
    } else {
        format!("{size_gb:.2} GB")
    };
    let release = [
        title.to_string(),
        name_ep,
        "2024".into(),
        res_label.into(),
        source.into(),
    ]
    .into_iter()
    .chain(tags)
    .filter(|t| !t.is_empty())
    .collect::<Vec<_>>()
    .join(".");
    let release = if file_idx.is_some() {
        format!("{release}\n{title}.S{season:02}E{episode:02}.mkv")
    } else {
        release
    };
    let flags = flags.join(" / ");
    let group = format!("{}|{res_label}|{source}", kind_name(kind));
    let hash = format!("{:040x}", rng.next() as u128 * 31 + l as u128);

    let (stream, outcome) = match kind {
        Kind::TorrentioP2p => {
            let dead = rng.chance(m.dead_swarm);
            let true_seeders = if dead {
                0
            } else {
                (rng.f() * 7.0).exp() as u32
            };
            let shown = if dead && rng.chance(m.stale_seeders / m.dead_swarm) {
                rng.range(30, 900) as u32
            } else {
                true_seeders
            };
            let mut s = torrentio(res_label, &release, shown, &size, &flags, &hash);
            s.file_idx = file_idx;
            let outcome = if true_seeders == 0 {
                if rng.chance(0.6) {
                    Outcome::NoMetadata
                } else {
                    Outcome::NoPeers(rng.range(4000, 15_000))
                }
            } else {
                let p = (1.0 - 0.5 / (1.0 + true_seeders as f64).sqrt()) * h_torrent;
                if rng.chance(p) {
                    // The metadata from the swarm, then the first pieces of the file. The
                    // player waits 40 s for the one and 35 s more for the other: a thin swarm
                    // serving a huge file is given up before its picture would come.
                    let swarm = (1.0 + true_seeders as f64).sqrt();
                    let open = 2000.0 + 12_000.0 / swarm;
                    let picture = 1000.0 + 28_000.0 / swarm + size_gb * 300.0;
                    if picture > 35_000.0 {
                        Outcome::Fails((open + 35_000.0) as u64)
                    } else {
                        Outcome::Plays((open + picture) as u64)
                    }
                } else {
                    Outcome::Fails(rng.range(5000, 20_000))
                }
            };
            (with_group(s, &group), outcome)
        }
        Kind::TorrentioDebrid | Kind::CometDebrid | Kind::MediaFusionDebrid => {
            let cached = rng.chance(0.75);
            let marked = cached || !rng.chance(m.unmarked_uncached);
            let mark = |cached: bool| match (kind, cached, marked) {
                (_, _, false) => format!("[RD] {}", kind_name(kind)),
                (Kind::TorrentioDebrid, true, _) => "[RD+] Torrentio".to_string(),
                (Kind::TorrentioDebrid, false, _) => "[RD download] Torrentio".to_string(),
                (Kind::CometDebrid, true, _) => "[RD⚡] Comet".to_string(),
                (Kind::CometDebrid, false, _) => "[RD⬇\u{fe0f}] Comet".to_string(),
                (_, true, _) => "MediaFusion 🧲 RD ⚡\u{fe0f}".to_string(),
                (_, false, _) => "MediaFusion 🧲 RD ⏳".to_string(),
            };
            let name = format!("{}\n{res_label}", mark(cached));
            let title = format!("{release}\n💾 {size}\n{flags}");
            let s = direct(
                &name,
                title.trim_end(),
                &format!("https://{addon_url}/{hash}"),
            );
            let outcome = if cached {
                if rng.chance(m.cached_plays * h_direct) {
                    Outcome::Plays(rng.range(1200, 4000))
                } else {
                    Outcome::Fails(rng.range(1000, 3000))
                }
            } else if rng.chance(m.uncached_clip) {
                Outcome::Placeholder
            } else {
                Outcome::Fails(rng.range(1500, 4000))
            };
            (with_group(s, &group), outcome)
        }
        Kind::Web => {
            let s = direct(
                &format!("Web\n{res_label}"),
                &release,
                &format!("https://{addon_url}/{hash}.mp4"),
            );
            let outcome = match rng.weighted(&m.web) {
                0 if rng.chance(h_direct) => Outcome::Plays(rng.range(1500, 6000)),
                2 => Outcome::Stalls,
                _ => Outcome::Fails(rng.range(1000, 4000)),
            };
            (s, outcome)
        }
    };
    truth.outcome = outcome;
    if av1 && mobile && rng.chance(m.av1_fails_mobile) {
        truth.outcome = Outcome::Fails(3000);
    }
    (stream, truth)
}
