//! "Plays in this browser": which sources a browser's `<video>` can play (Tutio in the browser,
//! docs/superpowers/specs/2026-12-20-tutio-no-navegador-design.md, section 3). The page measures
//! what this browser decodes once ([`BrowserCaps`]); this decides from the source's address,
//! its hints and its labels. A source that passes and still fails in the `<video>` is skipped by
//! the player like any broken source.

use serde::{Deserialize, Serialize};

use super::traits::{self, has_word, label};
use crate::types::{Stream, StreamSource};

/// What this browser's `<video>` decodes, measured by the page (`canPlayType` and
/// MediaCapabilities). Unknown means no: a source that needs it is left for the apps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserCaps {
    /// H.265 (only with a hardware decoder, on most browsers).
    pub hevc: bool,
    pub av1: bool,
    /// Dolby Vision with no HDR10 under it: elsewhere it shows in purple and green.
    pub dolby_vision: bool,
    /// Not a format: the screen is in HDR, and the browser shows films in it.
    pub hdr: bool,
    /// Dolby Digital (AC-3) and Dolby Digital Plus (E-AC-3): Edge and Safari on some systems.
    pub ac3: bool,
    pub eac3: bool,
    /// HLS playlists, natively (Safari) or through the page's own player (hls.js).
    pub hls: bool,
}

/// Why a source can't play here. The order is the order checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unplayable {
    /// Torrents and magnets: a browser can't reach the peers.
    Torrent,
    /// Not a video address (YouTube, an outside link, nothing usable).
    NotVideo,
    /// The add-on says so (`notWebReady`), or it needs request headers a `<video>` can't send.
    NeedsApp,
    /// `http://` (mixed content on an https page) or a bare IP address.
    Insecure,
    /// A codec or format this browser doesn't decode.
    Codec,
}

/// Whether `stream` plays in a browser that decodes `caps`; `Err` says why not.
pub fn browser_playable(stream: &Stream, caps: &BrowserCaps) -> Result<(), Unplayable> {
    let url = match stream.source() {
        StreamSource::Http(url) => url,
        StreamSource::Torrent { .. } | StreamSource::Magnet(_) => {
            return Err(Unplayable::Torrent);
        }
        StreamSource::YouTube(_) | StreamSource::External(_) | StreamSource::Unsupported => {
            return Err(Unplayable::NotVideo);
        }
    };
    let hints = &stream.behavior_hints;
    let wants_headers = hints
        .proxy_headers
        .as_ref()
        .and_then(|h| h.get("request"))
        .and_then(|r| r.as_object())
        .is_some_and(|r| !r.is_empty());
    if hints.not_web_ready || wants_headers {
        return Err(Unplayable::NeedsApp);
    }
    if !browser_url_allowed(url) {
        return Err(Unplayable::Insecure);
    }
    let text = label(stream);
    let path = url::Url::parse(url.trim())
        .map(|u| u.path().to_ascii_lowercase())
        .unwrap_or_default();
    let any = |words: &[&str]| words.iter().any(|w| has_word(&text, w));
    let hls = path.ends_with(".m3u8") || any(&["m3u8", "hls"]);
    let missing = [
        (any(&["x265", "h265", "h.265", "hevc"]), caps.hevc),
        (any(&["av1"]), caps.av1),
        (traits::hdr(&text).1, caps.dolby_vision),
        // Hi10P H.264: no browser decodes it.
        (any(&["hi10", "hi10p"]), false),
        (any(&["dts", "dts-hd", "dts-x", "dtsx", "dts-ma"]), false),
        (any(&["truehd", "true-hd"]), false),
        (any(&["ac3", "dd5.1", "dd 5.1", "dd2.0"]), caps.ac3),
        (
            any(&["eac3", "e-ac3", "e-ac-3", "ddp", "dd+", "ddp5.1", "atmos"]),
            caps.eac3,
        ),
        (hls, caps.hls),
    ]
    .iter()
    .any(|(needed, have)| *needed && !*have);
    if missing {
        return Err(Unplayable::Codec);
    }
    Ok(())
}

/// Whether a page may fetch `url` for an add-on (a source, a subtitle): https to a named host
/// on the internet. Never this computer or the home network: the address comes from an
/// add-on, and a page that asks loopback or a bare IP for it would let any add-on poke at the
/// person's own devices (the app's CSP refuses those too, `site/app/build.mjs`).
pub fn browser_url_allowed(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url.trim()) else {
        return false;
    };
    let Some(url::Host::Domain(host)) = u.host() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    u.scheme() == "https"
        && host != "localhost"
        && !host.ends_with(".localhost")
        && host.contains('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stream(v: serde_json::Value) -> Stream {
        serde_json::from_value(v).unwrap()
    }

    fn every() -> BrowserCaps {
        BrowserCaps {
            hevc: true,
            av1: true,
            ac3: true,
            eac3: true,
            hls: true,
            dolby_vision: true,
            hdr: true,
        }
    }

    #[test]
    fn a_plain_https_file_plays() {
        let s = stream(json!({"url": "https://cdn.example.com/Film.2020.1080p.WEB-DL.x264.mp4"}));
        assert_eq!(browser_playable(&s, &BrowserCaps::default()), Ok(()));
    }

    #[test]
    fn torrents_and_other_links_are_for_the_apps() {
        let caps = every();
        let t = stream(json!({"infoHash": "abc", "fileIdx": 1}));
        assert_eq!(browser_playable(&t, &caps), Err(Unplayable::Torrent));
        let m = stream(json!({"url": "magnet:?xt=urn:btih:abc"}));
        assert_eq!(browser_playable(&m, &caps), Err(Unplayable::Torrent));
        let y = stream(json!({"ytId": "dQw4w9WgXcQ"}));
        assert_eq!(browser_playable(&y, &caps), Err(Unplayable::NotVideo));
        let e = stream(json!({"externalUrl": "https://example.com"}));
        assert_eq!(browser_playable(&e, &caps), Err(Unplayable::NotVideo));
    }

    #[test]
    fn headers_and_not_web_ready_need_the_app() {
        let caps = every();
        let h = stream(json!({
            "url": "https://cdn.example.com/a.mp4",
            "behaviorHints": {"proxyHeaders": {"request": {"Referer": "https://x"}}}
        }));
        assert_eq!(browser_playable(&h, &caps), Err(Unplayable::NeedsApp));
        let n = stream(
            json!({"url": "https://cdn.example.com/a.mp4", "behaviorHints": {"notWebReady": true}}),
        );
        assert_eq!(browser_playable(&n, &caps), Err(Unplayable::NeedsApp));
        // Response headers only (or none) are no obstacle.
        let r = stream(json!({
            "url": "https://cdn.example.com/a.mp4",
            "behaviorHints": {"proxyHeaders": {"response": {"Content-Type": "video/mp4"}}}
        }));
        assert_eq!(browser_playable(&r, &caps), Ok(()));
    }

    #[test]
    fn http_and_bare_addresses_are_blocked_on_an_https_page() {
        let caps = every();
        for url in [
            "http://cdn.example.com/a.mp4",
            "https://203.0.113.5/a.mp4",
            "https://[2001:db8::1]/a.mp4",
            "http://192.168.1.10:8080/a.mp4",
            // Nothing on this computer either: the address is an add-on's.
            "http://127.0.0.1:11470/a.mp4",
            "http://localhost:8080/a.mp4",
            "https://localhost/a.mp4",
            "https://app.localhost/a.mp4",
            "https://nas/a.mp4",
        ] {
            let s = stream(json!({"url": url}));
            assert_eq!(
                browser_playable(&s, &caps),
                Err(Unplayable::Insecure),
                "{url}"
            );
        }
        assert!(browser_url_allowed("https://cdn.example.com/a.mp4"));
    }

    #[test]
    fn codecs_this_browser_lacks_rule_a_source_out() {
        let none = BrowserCaps::default();
        let hevc =
            stream(json!({"url": "https://c.example/a.mkv", "title": "Film 2160p HEVC 10bit"}));
        assert_eq!(browser_playable(&hevc, &none), Err(Unplayable::Codec));
        assert_eq!(
            browser_playable(
                &hevc,
                &BrowserCaps {
                    hevc: true,
                    ..none.clone()
                }
            ),
            Ok(())
        );
        let dts = stream(
            json!({"url": "https://c.example/a.mkv", "title": "Film 1080p BluRay DTS-HD MA"}),
        );
        assert_eq!(
            browser_playable(&dts, &every()),
            Err(Unplayable::Codec),
            "no browser decodes DTS"
        );
        let truehd =
            stream(json!({"url": "https://c.example/a.mkv", "description": "TrueHD Atmos 7.1"}));
        assert_eq!(browser_playable(&truehd, &every()), Err(Unplayable::Codec));
        let ddp = stream(json!({"url": "https://c.example/a.mp4", "name": "WEB-DL DDP5.1"}));
        assert_eq!(browser_playable(&ddp, &none), Err(Unplayable::Codec));
        assert_eq!(
            browser_playable(
                &ddp,
                &BrowserCaps {
                    eac3: true,
                    ..none.clone()
                }
            ),
            Ok(())
        );
        let av1 = stream(
            json!({"url": "https://c.example/a.mp4", "behaviorHints": {"filename": "Film.AV1.mp4"}}),
        );
        assert_eq!(browser_playable(&av1, &none), Err(Unplayable::Codec));
        // Dolby Vision alone shows in purple and green; with HDR10 under it, that is what shows.
        let titled = |title| stream(json!({"url": "https://c.example/a.mp4", "title": title}));
        let hevc = BrowserCaps {
            hevc: true,
            ..none.clone()
        };
        let alone = titled("Film 2160p WEB-DL DV HEVC");
        assert_eq!(browser_playable(&alone, &hevc), Err(Unplayable::Codec));
        assert_eq!(browser_playable(&alone, &every()), Ok(()));
        let both = titled("Film 2160p WEB-DL DV HDR10 HEVC");
        assert_eq!(browser_playable(&both, &hevc), Ok(()));
    }

    #[test]
    fn playlists_need_hls() {
        let s = stream(json!({"url": "https://live.example.com/channel/index.m3u8"}));
        assert_eq!(
            browser_playable(&s, &BrowserCaps::default()),
            Err(Unplayable::Codec)
        );
        assert_eq!(
            browser_playable(
                &s,
                &BrowserCaps {
                    hls: true,
                    ..BrowserCaps::default()
                }
            ),
            Ok(())
        );
    }

    #[test]
    fn words_inside_titles_are_not_codecs() {
        // "Hevcland" and "Midtsummer" name no codec.
        let s =
            stream(json!({"url": "https://c.example/a.mp4", "title": "Hevcland Midtsummer 1080p"}));
        assert_eq!(browser_playable(&s, &BrowserCaps::default()), Ok(()));
    }
}
