//! What to play: a torrent from a magnet link or a Stremio stream, and the hint for the file.

/// A torrent the app wants to play.
#[derive(Debug, Clone)]
pub enum TorrentSource {
    /// Stremio-style stream: info hash, optional file index and `sources` hints.
    InfoHash {
        info_hash: String,
        file_idx: Option<u32>,
        sources: Vec<String>,
    },
    Magnet(String),
}

impl TorrentSource {
    pub(crate) fn to_magnet(&self) -> String {
        match self {
            // The engine only knows the scheme in lower case.
            Self::Magnet(m) => match m.split_once(':') {
                Some((scheme, rest)) if scheme.eq_ignore_ascii_case("magnet") => {
                    format!("magnet:{rest}")
                }
                _ => m.clone(),
            },
            Self::InfoHash {
                info_hash, sources, ..
            } => {
                let mut m = format!("magnet:?xt=urn:btih:{}", info_hash.to_lowercase());
                for tracker in sources.iter().filter_map(|s| s.strip_prefix("tracker:")) {
                    m.push_str("&tr=");
                    m.push_str(&encode_query_value(tracker));
                }
                m
            }
        }
    }

    pub(crate) fn file_idx(&self) -> Option<usize> {
        match self {
            Self::InfoHash { file_idx, .. } => file_idx.map(|i| i as usize),
            // `so=` (select only) names the file a magnet is meant for.
            Self::Magnet(m) => {
                magnet_param(m, "so").and_then(|v| v.split([',', '-']).next()?.trim().parse().ok())
            }
        }
    }

    /// The info hash (40 lowercase hex digits), when it can be read without asking the
    /// network: hex, or a magnet's base32 form of the same 20 bytes.
    pub(crate) fn info_hash(&self) -> Option<String> {
        let hash = match self {
            Self::InfoHash { info_hash, .. } => info_hash.as_str(),
            Self::Magnet(m) => {
                let xt = magnet_param(m, "xt")?;
                let (urn, hash) = xt.split_at_checked("urn:btih:".len())?;
                if !urn.eq_ignore_ascii_case("urn:btih:") {
                    return None;
                }
                if hash.len() == 32 {
                    return base32_hex(hash);
                }
                hash
            }
        };
        (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    }
}

/// RFC 4648 base32 (no padding, any case) of 20 bytes, as lowercase hex.
fn base32_hex(text: &str) -> Option<String> {
    let mut bits: u64 = 0;
    let mut held = 0;
    let mut hex = String::with_capacity(40);
    for b in text.bytes() {
        let v = match b.to_ascii_uppercase() {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u64::from(v);
        held += 5;
        if held >= 8 {
            held -= 8;
            hex.push_str(&format!("{:02x}", (bits >> held) & 0xff));
        }
    }
    (hex.len() == 40).then_some(hex)
}

fn magnet_param<'a>(magnet: &'a str, key: &str) -> Option<&'a str> {
    let query = magnet.split_once('?')?.1;
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

/// What the add-on and the app know about the file to play, for torrents holding several
/// (season packs).
#[derive(Debug, Clone, Default)]
pub struct FileHint {
    /// `behaviorHints.filename` from the add-on.
    pub name: Option<String>,
    /// Season and episode being played; no season for shows numbered without them (anime).
    pub episode: Option<(Option<u32>, u32)>,
}

fn encode_query_value(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hash_and_selected_file_from_a_magnet() {
        let m = TorrentSource::Magnet(
            "magnet:?xt=urn:btih:ABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD&dn=x&so=3,5".into(),
        );
        assert_eq!(
            m.info_hash().as_deref(),
            Some("abcdefabcdefabcdefabcdefabcdefabcdefabcd")
        );
        assert_eq!(m.file_idx(), Some(3));
        let short = TorrentSource::Magnet("magnet:?xt=urn:btih:SHORT".into());
        assert_eq!(short.info_hash(), None);
        // The engine refuses a scheme in capitals.
        let loud = TorrentSource::Magnet("MAGNET:?xt=urn:btih:ABC&dn=A:B".into());
        assert_eq!(loud.to_magnet(), "magnet:?xt=urn:btih:ABC&dn=A:B");
    }

    #[test]
    fn builds_magnet_with_trackers() {
        let s = TorrentSource::InfoHash {
            info_hash: "ABCDEF".into(),
            file_idx: Some(1),
            sources: vec![
                "tracker:udp://tracker.example:1337/announce".into(),
                "dht:abcdef".into(),
            ],
        };
        assert_eq!(
            s.to_magnet(),
            "magnet:?xt=urn:btih:abcdef&tr=udp%3A%2F%2Ftracker.example%3A1337%2Fannounce"
        );
        assert_eq!(s.file_idx(), Some(1));
    }

    #[test]
    fn magnets_and_hashes_name_their_torrent_and_file() {
        let m = |s: &str| TorrentSource::Magnet(s.into());
        let hash = "ABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD";
        assert_eq!(
            m(&format!("magnet:?xt=urn:btih:{hash}&so=2-4")).file_idx(),
            Some(2)
        );
        assert_eq!(
            m(&format!("magnet:?XT=urn:btih:{hash}&SO= 7 ")).file_idx(),
            Some(7)
        );
        assert_eq!(m(&format!("magnet:?xt=urn:btih:{hash}")).file_idx(), None);
        assert_eq!(
            m(&format!("magnet:?xt=urn:btih:{hash}&so=x")).file_idx(),
            None
        );
        assert_eq!(m("not a magnet").info_hash(), None);
        // A base32 hash (32 letters) is the same 20 bytes: read too, so the torrent is held
        // before it is added, like a hex one (a close of the same torrent can't remove it from
        // under this play). Any case in the prefix.
        assert_eq!(
            m("magnet:?xt=urn:btih:ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")
                .info_hash()
                .as_deref(),
            Some("00443214c74254b635cf84653a56d7c675be77df")
        );
        assert_eq!(
            m("magnet:?xt=urn:btih:abcdefghijklmnopqrstuvwxyz234567")
                .info_hash()
                .as_deref(),
            Some("00443214c74254b635cf84653a56d7c675be77df")
        );
        assert_eq!(
            m(&format!("magnet:?xt=urn:BTIH:{hash}"))
                .info_hash()
                .as_deref(),
            Some(&*hash.to_lowercase())
        );
        // Not base32 (a 1, an 8) or the wrong length: needs the network.
        assert_eq!(
            m("magnet:?xt=urn:btih:ABCDEFGHIJKLMNOPQRSTUVWXYZ234561").info_hash(),
            None
        );
        assert_eq!(m("magnet:?xt=urn:btih:ABCDEFGH").info_hash(), None);
        let source = TorrentSource::InfoHash {
            info_hash: hash.into(),
            file_idx: None,
            sources: vec![],
        };
        assert_eq!(source.info_hash().as_deref(), Some(&*hash.to_lowercase()));
        assert_eq!(source.file_idx(), None);
        assert_eq!(
            source.to_magnet(),
            format!("magnet:?xt=urn:btih:{}", hash.to_lowercase())
        );
        assert_eq!(encode_query_value("a b/é~"), "a%20b%2F%C3%A9~");
    }
}
