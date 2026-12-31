//! Smart Buffer (`docs/smart-buffer.md`) in mpv's terms. How much film to keep loaded, and how much
//! to wait for after a stop, is decided by the player page from how the connection has been
//! (`packages/ui/src/lib/player/buffer.ts`); mpv takes both while a film plays.

use serde::Deserialize;

const MIB: u64 = 1024 * 1024;

/// How far ahead mpv loads, as Tutio starts it: a minute of a good 4K film, four of a 1080p one.
pub(crate) const BYTES: u64 = 150 * MIB;
/// With how many seconds loaded a film that stopped for data goes on: mpv's own choice.
pub(crate) const WAIT: f64 = 1.0;
/// Never more than this many seconds ahead, whatever the bytes allow: a light film would fill the
/// memory with an hour nobody may watch.
pub(crate) const SECS: &str = "600";
/// The longest wait the page may ask for.
const LONGEST: f64 = 30.0;

/// What the page asks for.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Buffer {
    pub ahead: Ahead,
    /// With how many seconds loaded a film that stopped for data goes on.
    pub wait: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ahead {
    Normal,
    More,
    Most,
}

/// Which of the two are Tutio's to change: what somebody wrote in `mpv.conf` stands.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Ours {
    bytes: bool,
    wait: bool,
}

impl Ours {
    /// By what mpv has once it has read its own config.
    pub fn of(get: impl Fn(&str) -> Option<String>) -> Self {
        let is = |name: &str, ours: f64| {
            get(name)
                .and_then(|v| v.parse::<f64>().ok())
                .is_some_and(|v| (v - ours).abs() < 0.001)
        };
        Self {
            bytes: is("demuxer-max-bytes", BYTES as f64),
            wait: is("cache-pause-wait", WAIT),
        }
    }

    /// mpv's properties for what the page asks.
    pub fn properties(self, asked: Buffer) -> impl Iterator<Item = (&'static str, String)> {
        let bytes = match asked.ahead {
            Ahead::Normal => BYTES,
            Ahead::More => 300 * MIB,
            Ahead::Most => 500 * MIB,
        };
        let wait = asked.wait.clamp(WAIT, LONGEST);
        [
            self.bytes.then(|| ("demuxer-max-bytes", bytes.to_string())),
            self.wait.then(|| ("cache-pause-wait", wait.to_string())),
        ]
        .into_iter()
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(json: &str) -> Buffer {
        serde_json::from_str(json).unwrap()
    }

    fn told(ours: Ours, json: &str) -> Vec<(&'static str, String)> {
        ours.properties(asked(json)).collect()
    }

    fn started_with(bytes: &str, wait: &str) -> Ours {
        Ours::of(|name| {
            Some(match name {
                "demuxer-max-bytes" => bytes.to_owned(),
                "cache-pause-wait" => wait.to_owned(),
                other => panic!("{other}"),
            })
        })
    }

    #[test]
    fn the_page_asks_in_words_and_mpv_gets_numbers() {
        let ours = started_with("157286400", "1.000000");
        assert_eq!(
            told(ours, r#"{"ahead":"most","wait":10}"#),
            [
                ("demuxer-max-bytes", "524288000".to_owned()),
                ("cache-pause-wait", "10".to_owned())
            ]
        );
        // Back to how mpv started.
        assert_eq!(
            told(ours, r#"{"ahead":"normal","wait":1}"#),
            [
                ("demuxer-max-bytes", "157286400".to_owned()),
                ("cache-pause-wait", "1".to_owned())
            ]
        );
    }

    #[test]
    fn no_wait_is_endless_and_none_is_shorter_than_mpvs_own() {
        let ours = started_with("157286400", "1");
        for (wait, given) in [("1e300", "30"), ("-5", "1"), ("0", "1")] {
            let json = format!(r#"{{"ahead":"normal","wait":{wait}}}"#);
            assert_eq!(told(ours, &json)[1].1, given, "{wait}");
        }
        assert!(serde_json::from_str::<Buffer>(r#"{"ahead":"999GiB","wait":1}"#).is_err());
    }

    #[test]
    fn what_mpv_conf_says_stands() {
        let most = r#"{"ahead":"most","wait":10}"#;
        assert_eq!(told(started_with("41943040", "3.000000"), most), []);
        let bytes_alone = told(started_with("157286400", "3.000000"), most);
        assert_eq!(bytes_alone.len(), 1);
        assert_eq!(bytes_alone[0].0, "demuxer-max-bytes");
    }
}
