//! What the first bytes of a file say about it: whether it is a video at all, how long it is,
//! how big its picture is and which languages its sound has. Labels promise; this is the file.
//!
//! The bytes come from a stranger's server and may be cut anywhere, so every read is bounds
//! checked, every loop has an end, and nothing inside a box reaches past it, so the work stays in
//! proportion to the bytes: a broken file reads as "says nothing", never as a panic.

/// What a file says about itself. Zero and empty mean that it doesn't say (or not this early).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub width: u32,
    pub height: u32,
    pub secs: f64,
    /// Languages of the audio tracks as the file writes them (`por`, `eng`, `pt-BR`), without the
    /// ones that say nothing (`und`).
    pub audio: Vec<String>,
}

impl Facts {
    /// The class of its picture, as labels name them (2160, 1440, 1080, 720, 480).
    pub fn class(&self) -> Option<u32> {
        (self.width > 0 && self.height > 0).then(|| picture_class(self.width, self.height))
    }
}

/// The height class of a frame. Wide films are cut in height, square pictures in width: the
/// larger class is theirs.
pub(super) fn picture_class(width: u32, height: u32) -> u32 {
    match (width, height) {
        (3000.., _) | (_, 2000..) => 2160,
        (2300.., _) | (_, 1300..) => 1440,
        (1700.., _) | (_, 1000..) => 1080,
        (1100.., _) | (_, 700..) => 720,
        _ => 480,
    }
}

/// What the first bytes are.
#[derive(Debug, Clone, PartialEq)]
pub enum Opening {
    /// A video, with what its header says so far.
    Video(Facts),
    /// An MP4 whose header comes after the pictures, at this offset.
    HeaderAt(u64),
    /// A streamed playlist (HLS), with the best picture it lists.
    Playlist(Facts),
    /// A page, a message, a picture: no video.
    NotVideo,
    /// Nothing known: no judgement.
    Unknown,
}

/// Reads the first bytes of a file.
pub fn opening(bytes: &[u8]) -> Opening {
    let text = text_start(bytes);
    if text.starts_with(b"#EXTM3U") {
        return Opening::Playlist(playlist(text));
    }
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Opening::Video(matroska(bytes));
    }
    if bytes
        .get(4..8)
        .is_some_and(|kind| MP4_BOXES.contains(&kind))
    {
        return mp4(bytes);
    }
    let transport = |at: usize| bytes.get(at) == Some(&0x47);
    let known = bytes.starts_with(b"FLV\x01")
        || bytes.starts_with(b"OggS")
        || bytes.starts_with(&[0x30, 0x26, 0xB2, 0x75])
        || bytes.starts_with(&[0, 0, 1, 0xBA])
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"AVI "))
        || (transport(0) && transport(188))
        || (transport(4) && transport(196));
    if known {
        return Opening::Video(Facts::default());
    }
    let picture = bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(b"GIF8")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    if picture || is_message(text) {
        return Opening::NotVideo;
    }
    Opening::Unknown
}

/// Without the byte order mark and the room some servers put first.
fn text_start(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(bytes)
        .trim_ascii_start()
}

/// Words for a person (a page, an error in JSON, "Security error"): readable from end to end. A
/// DASH manifest is text too, and plays.
fn is_message(text: &[u8]) -> bool {
    let start = &text[..text.len().min(512)];
    let has = |what: &[u8]| {
        start
            .windows(what.len())
            .any(|w| w.eq_ignore_ascii_case(what))
    };
    !start.is_empty()
        && !has(b"<MPD")
        && start
            .iter()
            .all(|b| *b >= 0x20 || matches!(b, b'\t' | b'\r' | b'\n'))
}

// ---- MP4 ------------------------------------------------------------------------------

/// The boxes a file may start with.
const MP4_BOXES: &[&[u8]] = &[
    b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"styp", b"pnot",
];

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        b.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// One box: its kind, where its content starts and where it ends (which may be past what was
/// read, or past the file when it says "to the end").
fn mp4_box(b: &[u8], at: usize) -> Option<(&[u8], usize, u64)> {
    let size = be32(b, at)? as u64;
    let kind = b.get(at + 4..at + 8)?;
    let (head, size) = match size {
        0 => (8, u64::MAX),
        1 => (16, be64(b, at + 8)?),
        n => (8, n),
    };
    (size >= head).then(|| (kind, at + head as usize, (at as u64).saturating_add(size)))
}

/// The boxes from `from` to `to`, as far as they were read. None ends after `to`, whatever it
/// says: one that did would have its neighbours read once more for each like it.
fn mp4_boxes(b: &[u8], from: usize, to: u64) -> impl Iterator<Item = (&[u8], usize, u64)> {
    let mut at = from as u64;
    std::iter::from_fn(move || {
        if at >= to {
            return None;
        }
        let (kind, start, end) = mp4_box(b, usize::try_from(at).ok()?)?;
        at = end.min(to);
        Some((kind, start, at))
    })
}

fn mp4(b: &[u8]) -> Opening {
    let mut end = 0;
    for (kind, start, to) in mp4_boxes(b, 0, u64::MAX) {
        if kind == b"moov" {
            return Opening::Video(movie(b, start, to));
        }
        // A file sent in pieces says nothing of its length up front, and has no header after.
        if kind == b"moof" {
            return Opening::Video(Facts::default());
        }
        end = to;
    }
    // Every box so far was skipped: the header is where the last one ends.
    if end > b.len() as u64 && end < u64::MAX {
        Opening::HeaderAt(end)
    } else {
        Opening::Video(Facts::default())
    }
}

/// The header asked for on its own ([`Opening::HeaderAt`]).
pub fn mp4_header(b: &[u8]) -> Option<Facts> {
    mp4_boxes(b, 0, u64::MAX)
        .find(|(kind, ..)| *kind == b"moov")
        .map(|(_, start, to)| movie(b, start, to))
}

fn movie(b: &[u8], start: usize, to: u64) -> Facts {
    let mut facts = Facts::default();
    for (kind, at, end) in mp4_boxes(b, start, to) {
        match kind {
            b"mvhd" => facts.secs = mp4_length(b, at).unwrap_or(0.0),
            b"trak" => track(b, at, end, &mut facts),
            _ => {}
        }
    }
    facts
}

/// Seconds, from a `mvhd` or `mdhd` box: the clock's ticks per second and how many of them.
fn mp4_length(b: &[u8], at: usize) -> Option<f64> {
    let (scale, ticks) = match b.get(at)? {
        1 => (be32(b, at + 20)?, be64(b, at + 24)?),
        _ => (be32(b, at + 12)?, be32(b, at + 16)? as u64),
    };
    // All ones: "not known".
    let known = scale > 0 && ticks != u64::MAX && ticks != u32::MAX as u64;
    known.then_some(ticks as f64 / scale as f64)
}

fn track(b: &[u8], start: usize, end: u64, facts: &mut Facts) {
    let (mut size, mut language, mut handler) = ((0, 0), None, None);
    for (kind, at, to) in mp4_boxes(b, start, end) {
        match kind {
            b"tkhd" => {
                let sides = at + if b.get(at) == Some(&1) { 88 } else { 76 };
                // Fixed point: the whole pixels are in the upper half.
                if let (Some(w), Some(h)) = (be32(b, sides), be32(b, sides + 4)) {
                    size = (w >> 16, h >> 16);
                }
            }
            b"mdia" => {
                for (kind, at, _) in mp4_boxes(b, at, to) {
                    match kind {
                        b"mdhd" => {
                            let at = at + if b.get(at) == Some(&1) { 32 } else { 20 };
                            language = b.get(at..at + 2).and_then(packed_language);
                        }
                        b"hdlr" => handler = b.get(at + 8..at + 12),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    match handler {
        Some(b"vide") if size.0 * size.1 > facts.width * facts.height => {
            (facts.width, facts.height) = size;
        }
        Some(b"soun") => add_language(facts, language),
        _ => {}
    }
}

/// Three letters of five bits each.
fn packed_language(b: &[u8]) -> Option<String> {
    let bits = u16::from_be_bytes([b[0], b[1]]);
    let letters: String = [10, 5, 0]
        .iter()
        .map(|shift| ((bits >> shift & 0x1F) as u8 + 0x60) as char)
        .collect();
    letters
        .bytes()
        .all(|c| c.is_ascii_lowercase())
        .then_some(letters)
}

fn add_language(facts: &mut Facts, language: Option<String>) {
    let says = |l: &str| !l.is_empty() && !["und", "unk", "mul", "zxx", "mis"].contains(&l);
    if let Some(l) = language.map(|l| l.to_lowercase()).filter(|l| says(l))
        && !facts.audio.contains(&l)
        && facts.audio.len() < 32
    {
        facts.audio.push(l);
    }
}

// ---- Matroska (MKV, WebM) -------------------------------------------------------------

/// An element's id (with its marker bits) and where its content starts and ends.
fn ebml(b: &[u8], at: usize) -> Option<(u32, usize, u64)> {
    let first = *b.get(at)?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 {
        return None;
    }
    let id = b
        .get(at..at + id_len)?
        .iter()
        .fold(0u32, |n, byte| n << 8 | *byte as u32);
    let at = at + id_len;
    let first = *b.get(at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let bytes = b.get(at..at + len)?;
    let mask = if len == 8 { 0 } else { 0xFF >> len };
    let size = bytes[1..]
        .iter()
        .fold((bytes[0] & mask) as u64, |n, byte| n << 8 | *byte as u64);
    // All ones: "unknown", up to the end of what holds it.
    let unknown = size == (1u64 << (7 * len)) - 1;
    let start = at + len;
    let end = if unknown {
        u64::MAX
    } else {
        (start as u64).saturating_add(size)
    };
    Some((id, start, end))
}

/// The elements from `from` to `to`; none ends after it, as in [`mp4_boxes`].
fn elements(b: &[u8], from: usize, to: u64) -> impl Iterator<Item = (u32, usize, u64)> {
    let mut at = from as u64;
    std::iter::from_fn(move || {
        if at >= to {
            return None;
        }
        let (id, start, end) = ebml(b, usize::try_from(at).ok()?)?;
        at = end.min(to);
        Some((id, start, at))
    })
}

fn matroska(b: &[u8]) -> Facts {
    const SEGMENT: u32 = 0x1853_8067;
    const INFO: u32 = 0x1549_A966;
    const TRACKS: u32 = 0x1654_AE6B;
    const CLUSTER: u32 = 0x1F43_B675;
    let mut facts = Facts::default();
    let Some((_, start, end)) = elements(b, 0, u64::MAX).find(|(id, ..)| *id == SEGMENT) else {
        return facts;
    };
    for (id, at, to) in elements(b, start, end) {
        match id {
            INFO => {
                let (mut scale, mut ticks) = (1_000_000, 0.0);
                for (id, at, to) in elements(b, at, to) {
                    match id {
                        0x2A_D7B1 => scale = number(b, at, to).unwrap_or(scale),
                        0x4489 => ticks = float(b, at, to).unwrap_or(0.0),
                        _ => {}
                    }
                }
                let secs = ticks * scale as f64 / 1e9;
                facts.secs = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
            }
            TRACKS => {
                for (id, at, to) in elements(b, at, to) {
                    if id == 0xAE {
                        matroska_track(b, at, to, &mut facts);
                    }
                }
            }
            // The pictures start: everything that matters came before.
            CLUSTER => break,
            _ => {}
        }
    }
    facts
}

fn matroska_track(b: &[u8], at: usize, to: u64, facts: &mut Facts) {
    let (mut kind, mut size, mut language, mut newer) = (0, (0, 0), None, None);
    for (id, at, to) in elements(b, at, to) {
        let text = || {
            let bytes = b.get(at..usize::try_from(to).ok()?)?;
            let bytes = &bytes[..bytes.len().min(16)];
            let end = bytes.iter().position(|c| *c == 0).unwrap_or(bytes.len());
            Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
        };
        match id {
            0x83 => kind = number(b, at, to).unwrap_or(0),
            0x22_B59C => language = text(),
            0x22_B59D => newer = text(),
            0xE0 => {
                for (id, at, to) in elements(b, at, to) {
                    match id {
                        0xB0 => size.0 = number(b, at, to).unwrap_or(0) as u32,
                        0xBA => size.1 = number(b, at, to).unwrap_or(0) as u32,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    match kind {
        1 if size.0 as u64 * size.1 as u64 > facts.width as u64 * facts.height as u64 => {
            (facts.width, facts.height) = size;
        }
        // No language written means English in the format, and nothing in practice: rippers
        // leave it out of any file.
        2 => add_language(facts, newer.or(language)),
        _ => {}
    }
}

fn number(b: &[u8], at: usize, to: u64) -> Option<u64> {
    let bytes = b.get(at..usize::try_from(to).ok()?)?;
    (1..=8)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0, |n, byte| n << 8 | *byte as u64))
}

fn float(b: &[u8], at: usize, to: u64) -> Option<f64> {
    let bytes = b.get(at..usize::try_from(to).ok()?)?;
    match bytes.len() {
        4 => Some(f32::from_be_bytes(bytes.try_into().ok()?) as f64),
        8 => Some(f64::from_be_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

// ---- Playlists (HLS) --------------------------------------------------------------------

fn playlist(text: &[u8]) -> Facts {
    let text = String::from_utf8_lossy(text);
    let mut facts = Facts::default();
    // Whole only when it says that it ends: a longer list than what was read, or a live channel,
    // tells no length.
    let (mut secs, mut ends) = (0.0, false);
    for line in text.lines() {
        if let Some(list) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let frame = attribute(list, "RESOLUTION").and_then(|r| {
                let (w, h) = r.split_once(['x', 'X'])?;
                Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
            });
            if let Some((w, h)) = frame.filter(|(w, h): &(u32, u32)| *w < 20_000 && *h < 20_000)
                && w * h > facts.width * facts.height
            {
                (facts.width, facts.height) = (w, h);
            }
        } else if let Some(list) = line.strip_prefix("#EXT-X-MEDIA:")
            && attribute(list, "TYPE") == Some("AUDIO")
        {
            add_language(&mut facts, attribute(list, "LANGUAGE").map(String::from));
        } else if let Some(length) = line.strip_prefix("#EXTINF:") {
            let length = length.split(',').next().unwrap_or_default();
            // "nan" and "inf" are numbers to `parse`.
            let length = length.trim().parse().ok().filter(|s: &f64| s.is_finite());
            secs += length.unwrap_or(0.0).clamp(0.0, 3600.0);
        } else if line.starts_with("#EXT-X-ENDLIST") {
            ends = true;
        }
    }
    if ends {
        facts.secs = secs;
    }
    facts
}

/// The value of `NAME=value` or `NAME="a, value"` in a playlist's list.
fn attribute<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = list;
    while let Some((key, after)) = rest.split_once('=') {
        let (value, next) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => after.split_at(after.find(',').unwrap_or(after.len())),
        };
        if key.trim_matches([',', ' ']) == name {
            return Some(value);
        }
        rest = next;
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut out = (content.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(content);
        out
    }

    fn mp4_track(handler: &[u8; 4], (w, h): (u32, u32), language: &str) -> Vec<u8> {
        let mut tkhd = vec![0; 76];
        tkhd.extend((w << 16).to_be_bytes());
        tkhd.extend((h << 16).to_be_bytes());
        let mut mdhd = vec![0; 20];
        let packed = language
            .bytes()
            .fold(0u16, |n, c| n << 5 | (c - 0x60) as u16);
        mdhd.extend(packed.to_be_bytes());
        let mut hdlr = vec![0; 8];
        hdlr.extend(handler);
        hdlr.extend([0; 12]);
        // The sample tables: most of a real track.
        let tables = boxed(b"minf", &[7; 3000]);
        let mdia = [boxed(b"mdhd", &mdhd), boxed(b"hdlr", &hdlr), tables].concat();
        boxed(
            b"trak",
            &[boxed(b"tkhd", &tkhd), boxed(b"mdia", &mdia)].concat(),
        )
    }

    /// An MP4's start, as long as `secs`: its header first, or after the pictures.
    pub(crate) fn mp4_file(
        secs: u32,
        size: (u32, u32),
        audio: &[&str],
        header_last: bool,
    ) -> Vec<u8> {
        let mut mvhd = vec![0; 12];
        mvhd.extend(1000u32.to_be_bytes());
        mvhd.extend((secs * 1000).to_be_bytes());
        mvhd.extend([0; 80]);
        let mut moov = vec![boxed(b"mvhd", &mvhd), mp4_track(b"vide", size, "und")];
        moov.extend(audio.iter().map(|l| mp4_track(b"soun", (0, 0), l)));
        let moov = boxed(b"moov", &moov.concat());
        let ftyp = boxed(b"ftyp", b"isomiso2avc1mp41");
        let mdat = boxed(b"mdat", &[9; 5000]);
        if header_last {
            [ftyp, mdat, moov].concat()
        } else {
            [ftyp, moov, mdat].concat()
        }
    }

    fn facts(width: u32, height: u32, secs: f64, audio: &[&str]) -> Facts {
        Facts {
            width,
            height,
            secs,
            audio: audio.iter().map(|l| l.to_string()).collect(),
        }
    }

    #[test]
    fn an_mp4_says_its_length_picture_and_languages() {
        let file = mp4_file(5400, (1280, 534), &["por", "eng", "und"], false);
        let whole = Opening::Video(facts(1280, 534, 5400.0, &["por", "eng"]));
        assert_eq!(opening(&file), whole);
        // Cut after the picture's track began: what was read still counts.
        assert_eq!(
            opening(&file[..700]),
            Opening::Video(facts(1280, 534, 5400.0, &[]))
        );
    }

    #[test]
    fn an_mp4_with_its_header_last_says_where_it_is() {
        let file = mp4_file(60, (1920, 1080), &["por"], true);
        let Opening::HeaderAt(at) = opening(&file[..1000]) else {
            panic!("{:?}", opening(&file[..1000]));
        };
        assert_eq!(
            mp4_header(&file[at as usize..]),
            Some(facts(1920, 1080, 60.0, &["por"]))
        );
        assert_eq!(mp4_header(b"nothing of the kind"), None);
    }

    fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend((content.len() as u64 | 1 << 56).to_be_bytes());
        out.extend(content);
        out
    }

    pub(crate) fn mkv_file(secs: f64, (w, h): (u16, u16), audio: &[&str]) -> Vec<u8> {
        let info = [
            element(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
            element(&[0x44, 0x89], &(secs * 1000.0).to_be_bytes()),
        ]
        .concat();
        let video = [
            element(&[0xB0], &w.to_be_bytes()),
            element(&[0xBA], &h.to_be_bytes()),
        ]
        .concat();
        let mut tracks = element(
            &[0xAE],
            &[element(&[0x83], &[1]), element(&[0xE0], &video)].concat(),
        );
        for l in audio {
            let track = [
                element(&[0x83], &[2]),
                element(&[0x22, 0xB5, 0x9C], l.as_bytes()),
            ];
            tracks.extend(element(&[0xAE], &track.concat()));
        }
        // A segment of unknown size, as a live muxer writes it.
        let mut out = element(&[0x1A, 0x45, 0xDF, 0xA3], b"\x42\x82\x84webm");
        out.extend([0x18, 0x53, 0x80, 0x67, 0x01]);
        out.extend([0xFF; 7]);
        out.extend(element(&[0x15, 0x49, 0xA9, 0x66], &info));
        out.extend(element(&[0x16, 0x54, 0xAE, 0x6B], &tracks));
        out.extend(element(&[0x1F, 0x43, 0xB6, 0x75], &[1; 900]));
        out
    }

    #[test]
    fn a_matroska_file_says_the_same() {
        let file = mkv_file(7265.5, (3840, 1606), &["por", "eng"]);
        let whole = Opening::Video(facts(3840, 1606, 7265.5, &["por", "eng"]));
        assert_eq!(opening(&file), whole);
    }

    #[test]
    fn a_playlist_says_its_best_picture() {
        let master =
            b"#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"A, b\",LANGUAGE=\"pt-BR\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=800000,CODECS=\"avc1,mp4a\",RESOLUTION=640x360\nlow.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080\nhigh.m3u8\n";
        assert_eq!(
            opening(master),
            Opening::Playlist(facts(1920, 1080, 0.0, &["pt-br"]))
        );
        let list = b"\xEF\xBB\xBF#EXTM3U\n#EXTINF:10.5,\na.ts\n#EXTINF:9.5,\nb.ts\n";
        assert_eq!(opening(list), Opening::Playlist(Facts::default()));
        let whole = [&list[..], b"#EXT-X-ENDLIST\n"].concat();
        assert_eq!(opening(&whole), Opening::Playlist(facts(0, 0, 20.0, &[])));
        let odd = b"#EXTM3U\n#EXTINF:nan,\n#EXTINF:inf,\n#EXTINF:-5,\n#EXTINF:7,\n#EXT-X-ENDLIST\n";
        assert_eq!(opening(odd), Opening::Playlist(facts(0, 0, 7.0, &[])));
    }

    #[test]
    fn a_message_is_no_video() {
        for text in [
            &b"<!DOCTYPE html><html><head>"[..],
            b"\r\n  <html>",
            b"{\"error\":\"N\xC3\xA3o deu pra abrir agora.\"}",
            b"Security error",
            b"\x89PNG\r\n\x1A\n0000",
            b"\xFF\xD8\xFF\xE0",
        ] {
            assert_eq!(opening(text), Opening::NotVideo, "{text:?}");
        }
        for unsure in [
            &b""[..],
            b"\x00\x01\x02\x03\x04",
            b"<?xml version=\"1.0\"?><MPD>",
        ] {
            assert_eq!(opening(unsure), Opening::Unknown, "{unsure:?}");
        }
        let mut ts = vec![0; 400];
        (ts[0], ts[188]) = (0x47, 0x47);
        assert_eq!(opening(&ts), Opening::Video(Facts::default()));
    }

    /// Thousands of small tracks whose first child claims to reach the end of the file: each is
    /// read within its own track, not to the end once per track.
    #[test]
    fn nothing_reaches_past_its_box() {
        // A video element (E0) of unknown size, alone in its track.
        let track = element(&[0xAE], &[0xE0, 0xFF]);
        let mut file = element(&[0x1A, 0x45, 0xDF, 0xA3], b"");
        file.extend([0x18, 0x53, 0x80, 0x67, 0xFF]);
        file.extend(element(&[0x16, 0x54, 0xAE, 0x6B], &track.repeat(20_000)));
        let tracks = elements(&file, 0, u64::MAX).last().unwrap();
        let inside = elements(&file, tracks.1, tracks.2).find(|(id, ..)| *id == 0x1654_AE6B);
        let (_, at, to) = inside.unwrap();
        let mut visited = 0;
        for (_, at, to) in elements(&file, at, to) {
            for (_, at, end) in elements(&file, at, to) {
                assert!(end <= to);
                visited += 1 + elements(&file, at, end).count();
            }
        }
        assert_eq!(visited, 20_000);
        // The same in an MP4: a size of zero means "to the end".
        let nested = [0, 0, 0, 0, b'm', b'd', b'i', b'a'];
        let moov = boxed(b"moov", &boxed(b"trak", &nested).repeat(20_000));
        let (_, at, to) = mp4_boxes(&moov, 0, u64::MAX).next().unwrap();
        for (_, at, to) in mp4_boxes(&moov, at, to) {
            assert!(mp4_boxes(&moov, at, to).all(|(_, _, end)| end <= to));
        }
        assert_eq!(opening(&file), Opening::Video(Facts::default()));
        assert_eq!(opening(&moov), Opening::Video(Facts::default()));
    }

    /// Cut anywhere, or with any byte changed, a file is read or not: never a panic, never a
    /// loop without end.
    #[test]
    fn broken_files_never_panic() {
        let files = [
            mp4_file(5400, (1280, 534), &["por"], false),
            mp4_file(5400, (1280, 534), &["por"], true),
            mkv_file(7265.5, (3840, 1606), &["por", "eng"]),
            b"#EXTM3U\n#EXTINF:10.5,\na\n#EXTINF:1e9,\nb\n#EXT-X-ENDLIST\n".to_vec(),
        ];
        // A length that is no number would never equal itself.
        let read = |bytes: &[u8]| match opening(bytes) {
            Opening::Video(f) | Opening::Playlist(f) => assert!(f.secs.is_finite(), "{bytes:?}"),
            _ => {}
        };
        let mut seed = 7u32;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize
        };
        for file in &files {
            for cut in 0..file.len().min(900) {
                read(&file[..cut]);
                mp4_header(&file[cut..]);
            }
            for _ in 0..20_000 {
                let mut broken = file[..file.len().min(1200)].to_vec();
                for _ in 0..3 {
                    let at = random() % broken.len();
                    broken[at] = [0, 1, 0x7F, 0x80, 0xFF, random() as u8][random() % 6];
                }
                read(&broken);
                mp4_header(&broken[random() % broken.len()..]);
            }
        }
    }
}
