//! A look at a web source before it is chosen: the request the player would make, dropped after
//! the first few hundred kilobytes. It tells a dead link, a page of excuses and a notice of ten
//! seconds from the film, and reads from the file itself what the label can only promise: its
//! picture, its languages, whether the server is fast enough for it.
//!
//! It never speaks for the player: what a check calls dead is tried last, not dropped.

// In a browser nothing is looked at: only the types are used there.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports))]

use std::time::Duration;

use crate::addon::AddonClient;
use crate::rt::{self, Instant};
use crate::types::{Stream, StreamSource};

use super::container::{self, Facts, Opening};

/// How a source answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Its first bytes are a video's.
    Plays,
    /// Gone, refused, or something else than a video.
    Dead,
    /// The server has too many requests just now ("already watching on another device"): it says
    /// nothing of the source, and one more check would only make it worse.
    Busy,
    /// No answer: not in the time a check has, or nobody there. It may as well be this device
    /// that just lost its network.
    Silent,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub verdict: Verdict,
    pub facts: Facts,
    /// Bytes of the whole file; 0 when the server doesn't say.
    pub size: u64,
    /// How fast the bytes came, in kilobits per second; 0 when too few came to tell.
    pub kbps: u32,
    /// From the request to the first byte.
    pub first_ms: u32,
}

impl Check {
    fn of(verdict: Verdict, started: Instant) -> Self {
        Self {
            verdict,
            facts: Facts::default(),
            size: 0,
            kbps: 0,
            first_ms: started.elapsed().as_millis() as u32,
        }
    }

    /// How many times faster than the film goes by its bytes come, when both are known.
    pub fn pace(&self) -> Option<f64> {
        let needs = self.needs_kbps().filter(|_| self.kbps > 0)?;
        Some(self.kbps as f64 / needs.max(1) as f64)
    }

    /// Nothing says that the server is too slow for it.
    pub fn keeps_up(&self) -> bool {
        self.pace().is_none_or(|pace| pace >= SLOW)
    }

    /// The speed the file has to be read at to play without stopping, in kilobits per second.
    pub fn needs_kbps(&self) -> Option<u32> {
        (self.size > 0 && self.facts.secs >= 60.0)
            .then_some((self.size as f64 * 8.0 / 1000.0 / self.facts.secs) as u32)
    }
}

/// Below this [`Check::pace`] a film stops now and then: its bit rate moves around the average,
/// and so does the server.
pub(super) const SLOW: f64 = 1.2;

/// How long a source has to show its first byte.
const FIRST_BYTE: Duration = Duration::from_secs(8);
/// Enough to know the speed by, and the header of nearly every file.
const ENOUGH: usize = 256 << 10;
/// How long the bytes may take to come once they started.
const READING: Duration = Duration::from_millis(1200);
/// Fewer bytes than this tell nothing of the speed.
const SPEED_FROM: usize = 48 << 10;
/// A file shorter than this is a notice ("limit reached", "downloading…"), whatever its label
/// says: the player's own limit (`placeholderLimit`) for the shortest episode.
pub const NOTICE_SECS: f64 = 60.0;

/// The request headers an add-on asks for with a stream (`behaviorHints.proxyHeaders.request`).
/// One that is no header is left out.
fn headers(s: &Stream) -> reqwest::header::HeaderMap {
    let asked = s.behavior_hints.proxy_headers.as_ref();
    let asked = asked.and_then(|h| h.get("request")?.as_object());
    let read = |(k, v): (&String, &serde_json::Value)| {
        let name: reqwest::header::HeaderName = k.parse().ok()?;
        Some((name, v.as_str()?.trim().parse().ok()?))
    };
    asked.into_iter().flatten().filter_map(read).collect()
}

/// Looks at `s` as the player would open it. `None` for what isn't a web address. Not in a browser:
/// its pages may not read other sites' files.
#[cfg(not(target_arch = "wasm32"))]
pub async fn check(client: &AddonClient, s: &Stream) -> Option<Check> {
    let StreamSource::Http(url) = s.source() else {
        return None;
    };
    let started = Instant::now();
    let ask = |from: u64| {
        client
            .http()
            .get(url)
            // As the player asks: some servers refuse a range with an end.
            .header("Accept", "*/*")
            .header("Accept-Encoding", "identity")
            .header("Range", format!("bytes={from}-"))
            .headers(headers(s))
            .timeout(FIRST_BYTE + READING)
            .send()
    };
    let mut response = match rt::timeout(FIRST_BYTE, ask(0)).await {
        Err(_) | Ok(Err(_)) => return Some(Check::of(Verdict::Silent, started)),
        Ok(Ok(response)) => response,
    };
    match response.status().as_u16() {
        200..=299 => {}
        429 | 503 => return Some(Check::of(Verdict::Busy, started)),
        _ => return Some(Check::of(Verdict::Dead, started)),
    }
    let size = whole_size(&response);
    let page = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/html") || kind.starts_with("application/json"));
    let left = FIRST_BYTE.saturating_sub(started.elapsed());
    let first = match rt::timeout(left, response.chunk()).await {
        Err(_) | Ok(Err(_)) => return Some(Check::of(Verdict::Silent, started)),
        Ok(Ok(Some(first))) => first,
        // Nothing at all behind a good status.
        Ok(Ok(None)) => return Some(Check::of(Verdict::Dead, started)),
    };
    let first_ms = started.elapsed().as_millis() as u32;
    let mut bytes = first.to_vec();
    let kbps = read_on(&mut response, &mut bytes).await;
    drop(response);
    let facts = match container::opening(&bytes) {
        Opening::Video(facts) | Opening::Playlist(facts) => facts,
        Opening::HeaderAt(at) if at < size => {
            // The header is at the end: one more look, there.
            let header = async {
                let mut response = ask(at).await.ok()?.error_for_status().ok()?;
                let mut bytes = Vec::new();
                read_on(&mut response, &mut bytes).await;
                container::mp4_header(&bytes)
            };
            let header = rt::timeout(FIRST_BYTE.saturating_sub(started.elapsed()), header);
            header.await.ok().flatten().unwrap_or_default()
        }
        Opening::HeaderAt(_) => Facts::default(),
        Opening::NotVideo => return Some(Check::of(Verdict::Dead, started)),
        Opening::Unknown if page => return Some(Check::of(Verdict::Dead, started)),
        Opening::Unknown => Facts::default(),
    };
    let notice = facts.secs > 0.0 && facts.secs < NOTICE_SECS;
    Some(Check {
        verdict: if notice {
            Verdict::Dead
        } else {
            Verdict::Plays
        },
        facts,
        size,
        kbps,
        first_ms,
    })
}

/// Takes in more of the body, up to [`ENOUGH`] or [`READING`], and tells how fast it came.
#[cfg(not(target_arch = "wasm32"))]
async fn read_on(response: &mut reqwest::Response, bytes: &mut Vec<u8>) -> u32 {
    let (from, had) = (Instant::now(), bytes.len());
    let mut last = Duration::ZERO;
    while bytes.len() < ENOUGH {
        let left = READING.saturating_sub(from.elapsed());
        match rt::timeout(left, response.chunk()).await {
            Ok(Ok(Some(more))) => {
                bytes.extend_from_slice(&more);
                last = from.elapsed();
            }
            // The time is up: a server that trickles took all of it.
            Err(_) => {
                last = from.elapsed();
                break;
            }
            Ok(_) => break,
        }
    }
    let came = bytes.len() - had;
    if came < SPEED_FROM && last < READING {
        return 0;
    }
    (came as f64 * 8.0 / 1000.0 / last.as_secs_f64().max(0.001)) as u32
}

/// The file's length: after the slash of `Content-Range`, or the whole body's.
#[cfg(not(target_arch = "wasm32"))]
fn whole_size(response: &reqwest::Response) -> u64 {
    let header = |name: &str| response.headers().get(name)?.to_str().ok();
    match header("content-range") {
        Some(range) => range.rsplit('/').next().and_then(|n| n.trim().parse().ok()),
        None => header("content-length").and_then(|n| n.parse().ok()),
    }
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_keeps_up_when_its_bytes_come_faster_than_the_film_goes_by() {
        let check = |kbps: u32, size: u64, secs: f64| Check {
            verdict: Verdict::Plays,
            facts: Facts {
                secs,
                ..Facts::default()
            },
            size,
            kbps,
            first_ms: 0,
        };
        // 3 GB over 100 minutes: 4 Mb/s.
        let film = |kbps| check(kbps, 3_000_000_000, 6000.0);
        assert_eq!(film(8000).needs_kbps(), Some(4000));
        assert_eq!(film(8000).pace(), Some(2.0));
        assert!(film(8000).keeps_up() && !film(4000).keeps_up() && !film(900).keeps_up());
        // Speed, size or length not known: nothing against it.
        for unknown in [
            film(0),
            check(900, 0, 6000.0),
            check(900, 3_000_000_000, 0.0),
        ] {
            assert!(unknown.pace().is_none() && unknown.keeps_up());
        }
    }

    #[test]
    fn only_real_headers_are_sent_along() {
        let s: Stream = serde_json::from_value(serde_json::json!({
            "url": "https://a.example/1",
            "behaviorHints": { "proxyHeaders": { "request": {
                "Referer": "https://a.example/", "User-Agent": " Site ", "bad name": "x", "N": 7
            } } }
        }))
        .unwrap();
        let sent = headers(&s);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent["referer"], "https://a.example/");
        assert_eq!(sent["user-agent"], "Site");
        let plain = serde_json::json!({ "url": "https://a.example/1" });
        assert!(headers(&serde_json::from_value(plain).unwrap()).is_empty());
    }
}
