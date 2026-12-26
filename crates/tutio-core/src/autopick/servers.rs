//! Which server behind an add-on a source comes from. Web add-ons answer with the same title on
//! a dozen servers ("Servidor Nyx", "Eclipse"), and those fail apart: one that is down says
//! nothing about its neighbours. The protocol has no field for it, so it is read from what each
//! source says that its neighbours don't: no list of names to keep.

use std::collections::HashMap;

use super::traits::{Cache, has_word, is_torrent, traits};
use super::{LANGUAGES, OTHER_DUBS};
use crate::types::Stream;

/// At most this many names of one source are remembered.
const MAX_NAMES: usize = 3;

/// Words for any server: they name one only with its number ("Server 2").
const ANY_SERVER: &[&str] = &[
    "cdn", "fonte", "fuente", "host", "link", "mirror", "opção", "opcion", "opción", "option",
    "player", "server", "servidor", "serveur", "source", "stream",
];

/// Words that describe the file or its sound, never the server (languages and dubs are known
/// already: `LANGUAGES`, `OTHER_DUBS`).
const FACTS: &[&str] = &[
    "4k",
    "aac",
    "atmos",
    "audio",
    "auto",
    "av",
    "avc",
    "avi",
    "bit",
    "blu",
    "bluray",
    "br",
    "cam",
    "camrip",
    "ddp",
    "dl",
    "dts",
    "dual",
    "dublado",
    "dv",
    "eac",
    "eng",
    "english",
    "fhd",
    "filme",
    "full",
    "gb",
    "gib",
    "hd",
    "hdr",
    "hdtv",
    "hevc",
    "hls",
    "http",
    "https",
    "inglês",
    "kbps",
    "latino",
    "legendado",
    "mb",
    "mbps",
    "mib",
    "min",
    "mkv",
    "movie",
    "mp",
    "mpeg",
    "multi",
    "nacional",
    "original",
    "pack",
    "pt",
    "português",
    "ray",
    "remux",
    "rip",
    "sd",
    "season",
    "seeders",
    "seeds",
    "series",
    "série",
    "tb",
    "temporada",
    "ts",
    "uhd",
    "ultra",
    "url",
    "web",
    "webdl",
    "fullhd",
    "ultrahd",
    "bdrip",
    "brrip",
    "hdrip",
    "uhdrip",
    "bdremux",
    "hdcam",
    "hdts",
    "hdtc",
    "telesync",
    "telecine",
    "tsrip",
    "screener",
    "scr",
    "dovi",
    "dolbyvision",
    "sbs",
    "hsbs",
    "dolby",
    "vision",
    "truehd",
    "flac",
    "sdr",
    "imax",
    "vose",
    "vost",
    "vo",
    "subtitulado",
    "sub",
    "subs",
    "subbed",
    "subtitles",
    "legenda",
    "legendas",
    "dub",
    "dubbed",
    "doblado",
    "doublé",
    "untertitel",
    "japanese",
    "korean",
    "opus",
    "portugal",
    "dvdrip",
    "webrip",
    "áudio",
];

/// For each of an add-on's `streams` for one title, the names that tell it from the others, as
/// they are remembered (lower case), the one fewest neighbours share first. None for a torrent or
/// a debrid link: the swarm or the service answers for those, not the site that indexed them. The
/// title's own name may be among them (some
/// sources write it another way); it never comes back for another title, so it teaches nothing
/// and fades.
pub fn servers(streams: &[&Stream]) -> Vec<Vec<String>> {
    let names: Vec<Vec<String>> = streams.iter().map(|s| names(s)).collect();
    let mut shared: HashMap<&str, usize> = HashMap::new();
    for name in names.iter().flatten() {
        *shared.entry(name).or_default() += 1;
    }
    // Said by most of them, it is the add-on's own name, the title or a heading.
    let most = (streams.len() / 2).max(1);
    names
        .iter()
        .zip(streams)
        .map(|(own, s)| {
            if is_torrent(s) || s.info_hash.is_some() || traits(s).cache != Cache::Unknown {
                return Vec::new();
            }
            let mut own: Vec<&String> = own.iter().filter(|n| shared[n.as_str()] <= most).collect();
            own.sort_by_key(|n| shared[n.as_str()]);
            own.into_iter().take(MAX_NAMES).cloned().collect()
        })
        .collect()
}

/// The short phrases of a label that aren't facts about the file, each once.
fn names(s: &Stream) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for text in [&s.name, &s.title, &s.description].into_iter().flatten() {
        for phrase in text.split(['\n', '·', '|', '•', '/']) {
            let phrase = phrase.to_lowercase();
            let tokens = || phrase.split(|c: char| !c.is_alphanumeric());
            let words: Vec<&str> = tokens()
                .filter(|w| w.chars().count() > 1 && w.chars().all(char::is_alphabetic))
                .filter(|w| !is_fact(w))
                .collect();
            let mut name = words.join(" ");
            if words.iter().all(|w| ANY_SERVER.contains(w)) {
                let number = tokens()
                    .find(|t| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()));
                let Some(number) = number else { continue };
                name = format!("{name} {number}");
            }
            // A long phrase is a title or a file's name; an address is neither.
            if (1..=3).contains(&words.len())
                && (3..=32).contains(&name.chars().count())
                && !has_word(&phrase, "www")
                && !out.contains(&name)
            {
                out.push(name);
            }
        }
    }
    out
}

fn is_fact(word: &str) -> bool {
    let languages = LANGUAGES.iter().flat_map(|(_, markers)| markers.iter());
    FACTS.contains(&word) || languages.chain(OTHER_DUBS).any(|m| *m == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(labels: &[&str]) -> Vec<Vec<String>> {
        let streams: Vec<Stream> = labels
            .iter()
            .map(|l| {
                serde_json::from_value(serde_json::json!({ "name": "Site\n720p", "title": l }))
                    .unwrap()
            })
            .collect();
        servers(&streams.iter().collect::<Vec<_>>())
    }

    #[test]
    fn a_server_is_what_the_neighbours_do_not_say() {
        let found = read(&[
            "🎬 A Origem\n🌀 Filme\n⚡ Servidor Nyx\n🇧🇷 Dublado · AAC 2.0\n📦 HTTP MP4 · ⏱️ 2h28m",
            "🎬 A Origem\n🌀 Filme\n⚡ Servidor Apollo\n🇧🇷 Dublado\n🎞️ 1280×534 · H.264 · 1.7 Mbps",
            "🎬 A Origem\n🌀 Filme\n⚡ Servidor Kratos P2P\n🔀 Dual (🇧🇷 PT-BR)\n📦 2.15 GB · 👥 15",
        ]);
        assert_eq!(
            found,
            [["servidor nyx"], ["servidor apollo"], ["servidor kratos"]]
        );
        let found = read(&[
            "🎬 Série\n📺 T04 E21\n♦️ Rubi\n⚡ SmartSource: 85/100\n💾 163 MB",
            "🎬 Série\n📺 T04 E21\n🌘 Eclipse\n⚡ SmartSource: 82/100\n💾 163 MB",
        ]);
        assert_eq!(found, [["rubi"], ["eclipse"]]);
    }

    /// A swarm or a debrid service answers for its own failures: the site a torrent was indexed
    /// on has no part in them.
    #[test]
    fn torrents_and_debrid_links_have_no_server() {
        let of = |v: serde_json::Value| serde_json::from_value::<Stream>(v).unwrap();
        let streams = [
            of(
                serde_json::json!({ "name": "Site\n1080p", "title": "Film\n👤 12 💾 2 GB ⚙️ Indexer", "infoHash": "a" }),
            ),
            of(
                serde_json::json!({ "name": "[RD+] Site", "title": "Film\n⚙️ Indexer", "url": "https://x/1" }),
            ),
            of(
                serde_json::json!({ "name": "Site", "title": "Film\n🔎 Indexer", "url": "https://x/2", "infoHash": "b" }),
            ),
            of(serde_json::json!({ "name": "Site", "title": "Film\nNyx", "url": "https://x/3" })),
        ];
        let found = servers(&streams.iter().collect::<Vec<_>>());
        assert_eq!(found, [vec![], vec![], vec![], vec!["nyx".to_owned()]]);
    }

    /// Words for the sound are nobody's server, in any language; numbered servers are apart.
    #[test]
    fn languages_and_numbers_are_told_from_servers() {
        let found = read(&[
            "Fembed\nCastellano",
            "Streamtape\nCastellano",
            "Voe\nLatino",
            "Fembed\nSubtitulado",
            "Voe\nVOSE",
        ]);
        assert_eq!(
            found,
            [["fembed"], ["streamtape"], ["voe"], ["fembed"], ["voe"]]
        );
        let found = read(&[
            "Server 1",
            "Server 2",
            "VidCloud",
            "UpCloud",
            "MegaCloud",
            "Player",
        ]);
        assert_eq!(found[..3], [["server 1"], ["server 2"], ["vidcloud"]]);
        assert!(found[5].is_empty(), "a word for any server names none");
    }

    #[test]
    fn a_picture_or_a_rip_is_no_server() {
        let label = |quality: &str, server: &str| {
            serde_json::from_value::<Stream>(serde_json::json!({
                "name": format!("Site\n{quality}"), "title": server, "url": format!("https://x/{quality}{server}")
            }))
            .unwrap()
        };
        let streams = [
            label("FullHD 1080p", "Nyx"),
            label("BDRip 720p", "Nyx"),
            label("FullHD 1080p", "Apollo"),
            label("HDTS", "Apollo"),
        ];
        let found = servers(&streams.iter().collect::<Vec<_>>());
        assert_eq!(found, [["nyx"], ["nyx"], ["apollo"], ["apollo"]]);
    }

    /// The same server gets the same name whatever the title, the episode and the file.
    #[test]
    fn a_server_keeps_its_name_from_title_to_title() {
        let one = read(&[
            "🎬 A Origem (2010)\n🍃 MyEmbed\n💾 2 GB",
            "🎬 A Origem (2010)\n🍦 Argon",
        ]);
        let other = read(&[
            "🎬 Duna: Parte Dois\n🥏 T01·E03\n🍃 MyEmbed\n💾 900 MB",
            "🍦 Argon",
        ]);
        assert!(one[0].contains(&"myembed".into()) && other[0].contains(&"myembed".into()));
        // A lone source, and one that says nothing, never panic.
        assert_eq!(read(&["1080p"]).len(), 1);
        assert!(read(&[]).is_empty());
    }
}
