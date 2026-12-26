//! Subtitle files: asking the subtitle add-ons for a title's, downloading one, telling its format
//! apart, and turning it into WebVTT for a browser's `<video>` (the web version; the apps' players
//! read the file as it came). Which ones a person wants, in which order, and which goes on are
//! [`crate::subtitles`].

use std::time::Duration;

use crate::Addon;
use crate::addon::{AddonClient, Resource, read_capped};
use crate::rt::{self, Limited};
use crate::types::Subtitle;

/// Subtitles are small; ASS files with styling stay well under this.
pub const MAX_SUBTITLE: usize = 8 * 1024 * 1024;
/// How long a subtitle add-on gets to answer: the video plays meanwhile.
const ADDON_WAIT: Duration = Duration::from_secs(10);
/// How long one subtitle file gets, from asking to the last byte. In a browser a request's own
/// limit stops at the answer's headers, and a body that stalls would hold the subtitles back
/// for good.
pub const DOWNLOAD_WAIT: Duration = Duration::from_secs(20);

/// How long after the first answers the add-ons that gave none are asked once more: the film was
/// filling its buffer then, and may have left them no room on a slow connection.
pub const ASK_AGAIN_AFTER: Duration = Duration::from_secs(10);

/// What the subtitle add-ons said of a video.
#[derive(Debug, Default)]
pub struct Answers {
    /// Each add-on's name (shown in the player's menu) and its subtitles.
    pub given: Vec<(String, Vec<Subtitle>)>,
    /// Those that failed or took too long, to be asked once more.
    pub silent: Vec<Addon>,
}

/// Every subtitle add-on's subtitles for the video `video_id` of this `kind`. `file_name` helps
/// add-ons that match by release.
pub async fn from_addons(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    video_id: &str,
    file_name: Option<&str>,
) -> Answers {
    let asked: Vec<&Addon> = addons
        .iter()
        .filter(|a| a.supports(Resource::Subtitles, kind, video_id))
        .collect();
    let extra: Vec<(&str, &str)> = file_name.map(|f| vec![("filename", f)]).unwrap_or_default();
    let answers = futures::future::join_all(
        asked
            .iter()
            .map(|a| rt::timeout(ADDON_WAIT, client.subtitles(a, kind, video_id, &extra))),
    )
    .await;
    let mut all = Answers::default();
    for (answer, addon) in answers.into_iter().zip(asked) {
        match answer {
            Ok(Ok(subtitles)) => all.given.push((addon.manifest.name.clone(), subtitles)),
            _ => {
                tracing::debug!(addon = %addon.manifest.id, "no subtitles answer");
                all.silent.push(addon.clone());
            }
        }
    }
    all
}

/// The subtitle at `url`, with these request `headers`. `None` when the server fails, answers
/// with an error, or sends too much: the subtitle is left out and the film plays on. The
/// address is not logged (some carry an add-on's key).
pub async fn download(
    client: &AddonClient,
    url: &str,
    headers: &[(String, String)],
) -> Option<Vec<u8>> {
    rt::timeout(DOWNLOAD_WAIT, download_whole(client, url, headers))
        .await
        .ok()
        .flatten()
}

async fn download_whole(
    client: &AddonClient,
    url: &str,
    headers: &[(String, String)],
) -> Option<Vec<u8>> {
    let mut request = client.http().get(url);
    for (k, v) in headers {
        request = request.header(k.as_str(), v.as_str());
    }
    let res = match request.limited().send().await {
        Ok(res) => res,
        Err(e) => {
            tracing::debug!(error = %e.without_url(), "subtitle download failed");
            return None;
        }
    };
    if !res.status().is_success() {
        tracing::debug!(status = res.status().as_u16(), "subtitle download refused");
        return None;
    }
    if res
        .content_length()
        .is_some_and(|n| n > MAX_SUBTITLE as u64)
    {
        return None;
    }
    // Read a piece at a time: a server that lies about the length can't fill memory.
    let body = read_capped(res, url, MAX_SUBTITLE).await.ok()?;
    (!body.is_empty()).then_some(body)
}

/// The format, as a file extension the players recognise: from the text itself when it says
/// (add-ons often serve WebVTT or ASS from addresses with no extension), else the address's.
pub fn format_of(url: &str, body: &[u8]) -> &'static str {
    let head = &body[..body.len().min(2048)];
    let head = utf16(head).unwrap_or_else(|| String::from_utf8_lossy(head).into_owned());
    let head = head.trim_start_matches('\u{feff}').trim_start();
    if head.starts_with("WEBVTT") {
        return "vtt";
    }
    if head.starts_with("[Script Info]") || head.contains("[V4+ Styles]") {
        return "ass";
    }
    let path = url::Url::parse(url)
        .map(|u| u.path().to_ascii_lowercase())
        .unwrap_or_default();
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("vtt") => "vtt",
        Some("ass") => "ass",
        Some("ssa") => "ssa",
        Some("ttml") => "ttml",
        Some("sub") => "sub",
        _ => "srt",
    }
}

/// The text of a subtitle file: UTF-16 or UTF-8 (a byte-order mark dropped), else
/// Windows-1252, as older Portuguese and Spanish SRTs often are.
fn decode(body: &[u8]) -> String {
    utf16(body).unwrap_or_else(|| {
        let text = String::from_utf8_lossy(body);
        if std::str::from_utf8(body).is_ok() || mostly_utf8(&text) {
            text.trim_start_matches('\u{feff}').to_owned()
        } else {
            body.iter().map(|&b| windows_1252(b)).collect()
        }
    })
}

/// Whether text that isn't all UTF-8 is so but for a byte here and there (a line added in another
/// encoding): more of its accents could be read than not. In Windows-1252 next to none can.
fn mostly_utf8(text: &str) -> bool {
    let accents = text.chars().filter(|c| !c.is_ascii()).count();
    let lost = text.matches(char::REPLACEMENT_CHARACTER).count();
    accents > 2 * lost
}

/// A file saved as "Unicode" on Windows: UTF-16, which its byte-order mark tells.
fn utf16(body: &[u8]) -> Option<String> {
    let unit = match body {
        [0xFF, 0xFE, ..] => u16::from_le_bytes,
        [0xFE, 0xFF, ..] => u16::from_be_bytes,
        _ => return None,
    };
    let units = body[2..].as_chunks().0.iter().map(|b| unit(*b));
    Some(
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
    )
}

/// A subtitle file for a player that only reads UTF-8 and UTF-16 with its mark (Android's
/// Media3): any other text is taken for Windows-1252, as [`to_webvtt`] does. Formats that say
/// their own encoding stay as they are.
pub fn as_utf8(body: Vec<u8>, format: &str) -> Vec<u8> {
    let plain = matches!(format, "srt" | "ass" | "ssa" | "vtt");
    let marked = matches!(body[..], [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]);
    if !plain || marked || std::str::from_utf8(&body).is_ok() {
        return body;
    }
    decode(&body).into_bytes()
}

/// Latin-1, but for the row Windows gave to curly quotes, dashes and the ellipsis.
fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => byte as char,
    }
}

/// `body` (a subtitle file found to be `format`, see [`format_of`]) as WebVTT, which is the
/// only format a `<video>` reads. SRT, ASS/SSA and WebVTT itself; `None` for anything else or
/// a file with no cue.
pub fn to_webvtt(body: &[u8], format: &str) -> Option<String> {
    let text = decode(body).replace("\r\n", "\n").replace('\r', "\n");
    let cues = match format {
        "vtt" => return text.trim_start().starts_with("WEBVTT").then_some(text),
        "srt" => srt_cues(&text),
        "ass" | "ssa" => ass_cues(&text),
        _ => return None,
    };
    if cues.is_empty() {
        return None;
    }
    let mut out = String::from("WEBVTT\n\n");
    for Cue {
        start,
        end,
        top,
        text,
    } in cues
    {
        let place = if top { " line:0" } else { "" };
        out.push_str(&format!(
            "{} --> {}{place}\n{text}\n\n",
            stamp(start),
            stamp(end)
        ));
    }
    Some(out)
}

/// What is said from `start` to `end` (in milliseconds), at the bottom of the picture or its top.
struct Cue {
    start: u64,
    end: u64,
    top: bool,
    text: String,
}

/// Whether the codes in a cue put it at the top of the picture (`{\an8}`: 7 to 9, as on a numeric
/// keypad).
fn at_top(text: &str) -> bool {
    has_code(text, "\\an", b'7'..=b'9')
}

/// Whether `text` has the ASS code `name` with one of these digits.
fn has_code(text: &str, name: &str, digits: std::ops::RangeInclusive<u8>) -> bool {
    text.match_indices(name).any(|(i, _)| {
        let after = text.as_bytes().get(i + name.len());
        after.is_some_and(|d| digits.contains(d))
    })
}

/// `hh:mm:ss.mmm`, as WebVTT writes times.
fn stamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// An SRT time (`00:01:02,345`, also with a dot) in milliseconds.
fn srt_time(t: &str) -> Option<u64> {
    let t = t.trim().replace(',', ".");
    let (hms, frac) = t.split_once('.').unwrap_or((&t, "0"));
    // Read as u32, so that no hour count overflows below.
    let parts: Vec<u64> = hms
        .split(':')
        .map(|p| p.trim().parse::<u32>().ok().map(u64::from))
        .collect::<Option<_>>()?;
    let secs = match parts[..] {
        [h, m, s] => h * 3600 + m * 60 + s,
        [m, s] => m * 60 + s,
        _ => return None,
    };
    let frac: String = frac.chars().take(3).collect();
    let ms: u64 = format!("{frac:0<3}").parse().ok()?;
    Some(secs * 1000 + ms)
}

/// Cue lines made safe for WebVTT: no blank lines inside a cue and no `-->` (which starts a
/// timing line).
fn cue_lines(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .map(|l| l.trim_end().replace("-->", "→"))
        .filter(|l| !l.is_empty())
        .collect()
}

/// SRT cue text for WebVTT: safe lines (see [`cue_lines`]) without the codes borrowed from ASS,
/// keeping only the tags WebVTT knows.
fn cue_text(lines: &[&str]) -> String {
    let lines: Vec<String> = lines.iter().map(|l| strip_codes(l)).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    cue_lines(&lines)
        .iter()
        .map(|l| strip_unknown_tags(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Drops ASS codes (`{\an8}`) from a line. Other braces are the dialogue's own.
fn strip_codes(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((before, code)) = rest.split_once("{\\") {
        let Some((_, after)) = code.split_once('}') else {
            break;
        };
        out.push_str(before);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// An SRT timing line (`00:00:01,000 --> 00:00:02,000`, maybe with positions after it).
fn timing(line: &str) -> Option<(u64, u64)> {
    let (a, b) = line.split_once("-->")?;
    // Some files add positions after the end time (`X1:… Y1:…`).
    let end = b.split_whitespace().next()?;
    Some((srt_time(a)?, srt_time(end)?))
}

/// Keeps `<i>`, `<b>`, `<u>` (and their closing tags), drops the rest (`<font …>`).
fn strip_unknown_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            out.push_str(&rest[open..].replace('<', "&lt;"));
            return out;
        };
        let tag = &rest[open..open + close + 1];
        let name = tag
            .trim_start_matches('<')
            .trim_start_matches('/')
            .trim_end_matches('>')
            .trim()
            .to_ascii_lowercase();
        if ["i", "b", "u"].contains(&name.as_str()) {
            out.push_str(&tag.to_ascii_lowercase());
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

fn srt_cues(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let Some((start, end)) = timing(lines[i]) else {
            i += 1;
            continue;
        };
        i += 1;
        let from = i;
        while i < lines.len() && !lines[i].trim().is_empty() && timing(lines[i]).is_none() {
            i += 1;
        }
        // A cue number right before the next timing line belongs to that cue.
        let mut to = i;
        if i < lines.len()
            && timing(lines[i]).is_some()
            && to > from
            && lines[to - 1].trim().chars().all(|c| c.is_ascii_digit())
        {
            to -= 1;
        }
        let lines = &lines[from..to];
        let text = cue_text(lines);
        if !text.is_empty() && end > start {
            cues.push(Cue {
                start,
                end,
                top: lines.iter().any(|l| at_top(l)),
                text,
            });
        }
    }
    cues
}

/// An ASS time (`0:01:02.34`, centiseconds) in milliseconds.
fn ass_time(t: &str) -> Option<u64> {
    srt_time(t)
}

fn ass_cues(text: &str) -> Vec<Cue> {
    let mut fields: Vec<String> = Vec::new();
    let mut in_events = false;
    let mut cues = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_events = line.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Format:") {
            fields = rest
                .split(',')
                .map(|f| f.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        let Some(rest) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        if fields.is_empty() {
            fields = [
                "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv",
                "effect", "text",
            ]
            .map(String::from)
            .to_vec();
        }
        // The text is the last field and may itself hold commas.
        let parts: Vec<&str> = rest.splitn(fields.len(), ',').collect();
        let at = |name: &str| {
            fields
                .iter()
                .position(|f| f == name)
                .and_then(|i| parts.get(i))
        };
        let (Some(start), Some(end), Some(text)) = (
            at("start").and_then(|t| ass_time(t)),
            at("end").and_then(|t| ass_time(t)),
            at("text"),
        ) else {
            continue;
        };
        let top = at_top(text);
        let text = ass_text(text);
        if !text.is_empty() && end > start {
            cues.push(Cue {
                start,
                end,
                top,
                text,
            });
        }
    }
    cues.sort_by_key(|c| c.start);
    cues
}

/// ASS dialogue text as plain lines: override blocks (`{\an8}`) dropped, `\N` and `\n` line
/// breaks, `\h` a space. Drawings (`{\p1}…`, at any scale) are no text at all.
fn ass_text(text: &str) -> String {
    if has_code(text, "\\p", b'1'..=b'9') {
        return String::new();
    }
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ");
    let lines: Vec<&str> = out.lines().collect();
    // ASS has no markup of its own left here: any `<` is text.
    cue_lines(&lines)
        .join("\n")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_format_from_the_text_then_the_address() {
        assert_eq!(
            format_of("https://a/x", b"WEBVTT\n\n00:01.000 --> 00:02.000\nHi"),
            "vtt"
        );
        assert_eq!(
            format_of("https://a/x.srt", "\u{feff}WEBVTT\n".as_bytes()),
            "vtt"
        );
        assert_eq!(format_of("https://a/x", b"[Script Info]\nTitle: x"), "ass");
        assert_eq!(
            format_of("https://a/sub.VTT?k=1", b"1\n00:00:01,000 --> 00:00:02,000"),
            "vtt"
        );
        assert_eq!(
            format_of(
                "https://a/download/123",
                b"1\n00:00:01,000 --> 00:00:02,000"
            ),
            "srt"
        );
        // Latin-1 text (common in Portuguese SRTs) is not mistaken for anything else.
        assert_eq!(
            format_of("https://a/f.srt", b"1\n00:00:01,000 --> x\nCora\xe7\xe3o"),
            "srt"
        );
    }

    #[test]
    fn srt_becomes_webvtt() {
        let srt = "\u{feff}1\r\n00:00:01,500 --> 00:00:03,000\r\n<font color=\"#fff\">Olá</font>, <i>mundo</i>\r\n\r\n2\r\n00:01:02,000 --> 00:01:04,250 X1:10 Y1:20\r\nA --> B\r\nsegunda linha\r\n\r\n";
        let vtt = to_webvtt(srt.as_bytes(), "srt").unwrap();
        assert_eq!(
            vtt,
            "WEBVTT\n\n00:00:01.500 --> 00:00:03.000\nOlá, <i>mundo</i>\n\n00:01:02.000 --> 00:01:04.250\nA → B\nsegunda linha\n\n"
        );
    }

    /// Codes SRT borrowed from ASS: the place is kept, the code is no text.
    #[test]
    fn position_codes_in_an_srt_are_not_text() {
        let cue = |text: &str| {
            let srt = format!("1\n00:00:01,000 --> 00:00:02,000\n{text}\n");
            to_webvtt(srt.as_bytes(), "srt").map(|vtt| {
                let cue = vtt.strip_prefix("WEBVTT\n\n00:00:01.000 --> 00:00:02.000");
                cue.unwrap().trim_end().to_owned()
            })
        };
        let is = |text: &str, cue_is: &str| assert_eq!(cue(text).as_deref(), Some(cue_is));
        is("{\\an8}Three years earlier", " line:0\nThree years earlier");
        is("{\\an2}{\\i1}Low{\\i0}", "\nLow");
        is(
            "<i>{\\pos(10,20)\\an9}High</i>\ntoo",
            " line:0\n<i>High</i>\ntoo",
        );
        // A line of its own, then the text; and nothing but codes is no cue.
        is("{\\an8}\nHigh", " line:0\nHigh");
        assert_eq!(cue("{\\an8}"), None);
        // Braces of the dialogue's own stay.
        is("{sighs} so {\\i1", "\n{sighs} so {\\i1");
    }

    #[test]
    fn drawings_in_an_ass_are_not_text() {
        let ass = |text: &str| {
            let line =
                format!("[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{text}\n");
            to_webvtt(line.as_bytes(), "ass")
        };
        for scale in 1..=4 {
            let drawing = format!("{{\\an7\\p{scale}}}m 0 0 l 100 0{{\\p0}}");
            assert_eq!(ass(&drawing), None, "{drawing}");
        }
        for sign in ["{\\pos(1,2)}Sign", "{\\pbo4}Sign", "{\\p0}Sign"] {
            assert!(
                ass(sign).is_some_and(|vtt| vtt.contains("\nSign\n")),
                "{sign}"
            );
        }
    }

    /// Media3 takes for UTF-8 whatever has no UTF-16 mark.
    #[test]
    fn an_old_text_subtitle_becomes_utf8_and_others_stay() {
        let old = b"1\n00:00:01,000 --> 00:00:02,000\nCora\xe7\xe3o \x96 \x93\xc9\x94\n";
        let read = "1\n00:00:01,000 --> 00:00:02,000\nCoração – “É”\n".as_bytes();
        for format in ["srt", "ass", "ssa", "vtt"] {
            assert_eq!(as_utf8(old.to_vec(), format), read, "{format}");
            assert_eq!(as_utf8(read.to_vec(), format), read, "{format}");
        }
        let marked: Vec<u8> = "\u{feff}Coração"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(as_utf8(marked.clone(), "srt"), marked);
        // XML says its own encoding, which has to stay true.
        assert_eq!(as_utf8(old.to_vec(), "ttml"), old);
        // UTF-8 with a byte out of place (a credits line in another encoding) loses only that one.
        let mixed = [
            read,
            b"\n2\n00:00:03,000 --> 00:00:04,000\nLegendas: Jo\xe3o\n",
        ]
        .concat();
        let kept = String::from_utf8(as_utf8(mixed, "srt")).unwrap();
        assert!(kept.contains("Coração – “É”"), "{kept}");
        assert!(kept.contains("Jo\u{fffd}o"), "{kept}");
    }

    #[test]
    fn srt_without_blank_lines_between_cues_still_splits() {
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nUm\n2\n00:00:03,000 --> 00:00:04,000\nDois\n";
        let vtt = to_webvtt(srt.as_bytes(), "srt").unwrap();
        assert!(
            vtt.contains("00:00:01.000 --> 00:00:02.000\nUm\n\n"),
            "{vtt}"
        );
        assert!(
            vtt.contains("00:00:03.000 --> 00:00:04.000\nDois\n"),
            "{vtt}"
        );
    }

    #[test]
    fn latin1_srt_is_read() {
        let vtt = to_webvtt(b"1\n00:00:01,000 --> 00:00:02,000\nCora\xe7\xe3o\n", "srt").unwrap();
        assert!(vtt.contains("Coração"));
        // Windows' own quotes and dashes, where Latin-1 has control characters.
        let vtt = to_webvtt(
            b"1\n00:00:01,000 --> 00:00:02,000\n\x93\xc9\x94 \x97 n\xe3o\x85\n",
            "srt",
        )
        .unwrap();
        assert!(vtt.contains("“É” — não…"), "{vtt}");
    }

    #[test]
    fn a_file_saved_as_unicode_is_read() {
        let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,000\r\nCoração 🎬\r\n";
        let le: Vec<u8> = srt.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = srt.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for body in [le, be] {
            assert_eq!(format_of("https://x/a", &body), "srt");
            let vtt = to_webvtt(&body, "srt").unwrap();
            assert!(vtt.contains("Coração 🎬"), "{vtt}");
        }
        let vtt = "\u{feff}WEBVTT\n\n00:01.000 --> 00:02.000\nHi\n";
        let body: Vec<u8> = vtt.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(format_of("https://x/a.srt", &body), "vtt");
        assert!(to_webvtt(&body, "vtt").is_some());
    }

    #[test]
    fn a_time_no_film_has_is_not_a_cue() {
        let srt = b"1\n00:00:01,000 --> 99999999999999999:00:00,000\nHi\n\n2\n4294967295:59:59,999 --> 4294967295:59:59,9999\nHi\n";
        assert_eq!(to_webvtt(srt, "srt"), None);
    }

    #[test]
    fn ass_becomes_webvtt() {
        let ass = "[Script Info]\nTitle: x\n\n[V4+ Styles]\nFormat: Name, Fontname\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:05.00,0:00:07.50,Default,,0,0,0,,{\\an8}Line one\\Nline, two\nDialogue: 0,0:00:01.10,0:00:02.00,Default,,0,0,0,,First <here>\nDialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\p1}m 0 0 l 100 0{\\p0}\n";
        let vtt = to_webvtt(ass.as_bytes(), "ass").unwrap();
        assert_eq!(
            vtt,
            "WEBVTT\n\n00:00:01.100 --> 00:00:02.000\nFirst &lt;here&gt;\n\n00:00:05.000 --> 00:00:07.500 line:0\nLine one\nline, two\n\n"
        );
    }

    #[test]
    fn webvtt_passes_and_unknown_formats_dont() {
        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.000\nHi\n";
        assert_eq!(to_webvtt(vtt.as_bytes(), "vtt").as_deref(), Some(vtt));
        assert_eq!(to_webvtt(b"<tt></tt>", "ttml"), None);
        assert_eq!(to_webvtt(b"nothing here", "srt"), None);
    }

    #[test]
    fn overflowing_srt_timestamp_returns_none_instead_of_panicking() {
        assert_eq!(srt_time("99999999999999999:00:00,000"), None);
        let hostile = "1\n99999999999999999:00:00,000 --> 99999999999999999:00:01,000\nBad\n";
        assert_eq!(to_webvtt(hostile.as_bytes(), "srt"), None);
    }
}
