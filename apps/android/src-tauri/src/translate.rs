//! The player page and the commands speak mpv's vocabulary (`set_property("pause", "yes")`,
//! `command(["seek", "10", "relative"])`). On Android the video comes from Media3 instead, so
//! this module turns that vocabulary into the small set of calls the Kotlin `PlayerPlugin`
//! understands. Pure functions: tested on any platform.

use serde_json::{Value, json};

/// One call to the Android player plugin.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub method: &'static str,
    pub payload: Value,
}

fn call(method: &'static str, payload: Value) -> Option<Call> {
    Some(Call { method, payload })
}

fn yes(v: &str) -> bool {
    matches!(v, "yes" | "true" | "1")
}

fn finite(v: &str) -> Option<f64> {
    v.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `aid`/`sid` values: `no` turns the track type off, `auto` lets the player choose,
/// a number picks that track (mpv numbering: 1-based per type).
fn track(kind: &str, value: &str) -> Option<Call> {
    let id = match value {
        "no" | "false" => Value::Null,
        "auto" => json!(-1),
        n => json!(n.parse::<i64>().ok()?),
    };
    call("selectTrack", json!({ "kind": kind, "id": id }))
}

/// Subtitle look: each mpv property becomes one key of a partial style the plugin merges.
fn sub_style(name: &str, value: &str) -> Option<Call> {
    let (key, v) = match name {
        "sub-scale" => ("scale", json!(finite(value)?)),
        "sub-color" => ("color", json!(value)),
        "sub-bold" => ("bold", json!(yes(value))),
        "sub-pos" => ("position", json!(finite(value)?)),
        "sub-margin-y" => ("marginY", json!(finite(value)?)),
        "sub-back-color" => ("backColor", json!(value)),
        "sub-border-size" => ("borderSize", json!(finite(value)?)),
        "sub-shadow-offset" => ("shadowOffset", json!(finite(value)?)),
        _ => return None,
    };
    call("subStyle", json!({ key: v }))
}

/// The small window's buttons, named in the app's language, and how far back and forward go.
#[derive(serde::Serialize, serde::Deserialize)]
struct PipLabels {
    play: String,
    pause: String,
    back: String,
    forward: String,
    step: u16,
}

/// What headsets, cars and watches are told is on: the film, or the episode and its series.
#[derive(serde::Serialize, serde::Deserialize)]
struct NowPlaying {
    title: String,
    show: Option<String>,
}

/// Translates `set_property(name, value)`. `None`: nothing to do on Android (mpv-only knobs
/// such as `hwdec` or audio filters).
pub fn set(name: &str, value: &str) -> Option<Call> {
    match name {
        "pause" => call("pause", json!({ "paused": yes(value) })),
        "volume" => call("volume", json!({ "volume": finite(value)? })),
        // The sound mode's numbers (`tutio_core::sound`), as the plugin's own processor reads them.
        "sound" => call("sound", serde_json::from_str(value).ok()?),
        "speed" => call("speed", json!({ "speed": finite(value)? })),
        "aid" => track("audio", value),
        "sid" => track("sub", value),
        // Android only: the player screen goes landscape without system bars; brightness
        // follows the swipe gesture (-1 = system setting).
        "fullscreen" => call("fullscreen", json!({ "on": yes(value) })),
        "brightness" => call("brightness", json!({ "value": finite(value)? })),
        // The screen stays on while the page finds and opens a source, when nothing plays yet.
        "keep-awake" => call("keepAwake", json!({ "on": yes(value) })),
        // Picture-in-picture: into the small window now (the player's button), and its buttons.
        "pip" if yes(value) => call("pip", json!({})),
        "pip-labels" => {
            let labels: PipLabels = serde_json::from_str(value).ok()?;
            (labels.step > 0).then(|| call("pipLabels", json!(labels)))?
        }
        "now-playing" => call(
            "nowPlaying",
            json!(serde_json::from_str::<NowPlaying>(value).ok()?),
        ),
        // Subtitles later (positive) or earlier, in seconds: the plugin shifts its text
        // renderer. Before the `sub-` style arm below, which would swallow it. `audio-delay`
        // has no equivalent (Media3 keeps time by the audio) and falls through to `None`: the
        // page doesn't offer it on Android.
        "sub-delay" => call("subDelay", json!({ "seconds": finite(value)? })),
        "alang" => call("languages", json!({ "audio": value })),
        "slang" => call("languages", json!({ "subs": value })),
        _ if name.starts_with("sub-") => sub_style(name, value),
        _ => None,
    }
}

/// Translates `command(args)`.
pub fn command(args: &[&str]) -> Option<Call> {
    match args {
        ["cycle", "pause"] => call("togglePause", json!({})),
        ["cycle", "mute"] => call("toggleMute", json!({})),
        // 0-9 on a keyboard: a share of the title, which the plugin turns into a position.
        ["seek", pct, "absolute-percent"] => call(
            "seek",
            json!({ "percent": finite(pct)?, "relative": false }),
        ),
        ["seek", secs, rest @ ..] => {
            let relative = !matches!(rest.first(), Some(&"absolute"));
            call(
                "seek",
                json!({ "seconds": finite(secs)?, "relative": relative }),
            )
        }
        ["sub-add", url, rest @ ..] => call(
            "addSubtitle",
            json!({
                "url": url,
                "select": rest.first() == Some(&"select"),
                "title": rest.get(1).copied().unwrap_or(""),
                "lang": rest.get(2).copied().unwrap_or(""),
            }),
        ),
        ["stop"] => call("stop", json!({})),
        _ => None,
    }
}

/// mpv's `http-header-fields` list (`Name: value,Other: v\,with comma`) as a map.
pub fn headers(fields: &str) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let mut item = String::new();
    let mut chars = fields.chars().peekable();
    let mut push = |item: &mut String| {
        if let Some((k, v)) = item.split_once(':') {
            let k = k.trim();
            if !k.is_empty() {
                out.insert(k.to_owned(), json!(v.trim()));
            }
        }
        item.clear();
    };
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&',') => item.push(chars.next().unwrap()),
            ',' => push(&mut item),
            c => item.push(c),
        }
    }
    push(&mut item);
    out
}

/// What `get_property(name)` reads from the plugin's `state` answer, in mpv's string form.
pub fn read(state: &Value, name: &str) -> Option<String> {
    let v = match name {
        "duration" => state.get("duration")?,
        "sid" => state.get("sid")?,
        "current-tracks/audio/lang" => state.get("audioLang")?,
        "current-tracks/sub/lang" => state.get("subLang")?,
        _ => return None,
    };
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        other => Some(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_delay_reaches_the_plugin_and_audio_delay_does_not() {
        assert_eq!(
            set("sub-delay", "-1.5"),
            call("subDelay", json!({ "seconds": -1.5 }))
        );
        assert_eq!(set("sub-delay", "soon"), None);
        assert_eq!(set("audio-delay", "0.2"), None);
    }

    #[test]
    fn the_sound_mode_reaches_the_plugin_as_numbers() {
        assert_eq!(
            set("sound", r#"{"voiceDb":2.0,"rest":null}"#),
            call("sound", json!({ "voiceDb": 2.0, "rest": null }))
        );
        assert_eq!(set("sound", "night"), None);
        // Windows only: Android decides by itself what a receiver gets.
        assert_eq!(set("passthrough", "yes"), None);
    }

    #[test]
    fn picture_in_picture_from_the_button_with_its_labels() {
        assert_eq!(set("pip", "yes"), call("pip", json!({})));
        assert_eq!(set("pip", "no"), None);
        let labels = r#"{"play":"Reproduzir","pause":"Pausar","back":"Voltar 10 segundos","forward":"Avançar 10 segundos","step":10}"#;
        assert_eq!(
            set("pip-labels", labels),
            call(
                "pipLabels",
                json!({
                    "play": "Reproduzir",
                    "pause": "Pausar",
                    "back": "Voltar 10 segundos",
                    "forward": "Avançar 10 segundos",
                    "step": 10,
                })
            )
        );
        for refused in [
            "one label",
            r#"{"play":"Play","pause":"Pause"}"#,
            &labels.replace("10}", "0}"),
            &labels.replace("10}", "-10}"),
        ] {
            assert_eq!(set("pip-labels", refused), None, "{refused}");
        }
    }

    #[test]
    fn what_is_playing_reaches_the_plugin_as_two_texts() {
        assert_eq!(
            set(
                "now-playing",
                r#"{"title":"S1 E2 · Piloto","show":"A série"}"#
            ),
            call(
                "nowPlaying",
                json!({ "title": "S1 E2 · Piloto", "show": "A série" })
            )
        );
        // A film has no series, and nothing else of the page's goes along.
        assert_eq!(
            set(
                "now-playing",
                r#"{"title":"Um filme","poster":"https://x/p.jpg"}"#
            ),
            call("nowPlaying", json!({ "title": "Um filme", "show": null }))
        );
        assert_eq!(set("now-playing", "Um filme"), None);
    }

    #[test]
    fn the_screen_is_held_and_let_go() {
        assert_eq!(
            set("keep-awake", "yes"),
            call("keepAwake", json!({ "on": true }))
        );
        assert_eq!(
            set("keep-awake", "no"),
            call("keepAwake", json!({ "on": false }))
        );
    }

    #[test]
    fn seek_absolute() {
        assert_eq!(
            command(&["seek", "42.5", "absolute"]),
            call("seek", json!({ "seconds": 42.5, "relative": false }))
        );
    }

    #[test]
    fn seek_to_a_share_of_the_title() {
        assert_eq!(
            command(&["seek", "50", "absolute-percent"]),
            call("seek", json!({ "percent": 50.0, "relative": false }))
        );
    }

    #[test]
    fn seek_relative() {
        assert_eq!(
            command(&["seek", "-10", "relative"]),
            call("seek", json!({ "seconds": -10.0, "relative": true }))
        );
        assert_eq!(
            command(&["seek", "5"]).unwrap().payload["relative"],
            json!(true)
        );
    }

    #[test]
    fn pause_yes_no() {
        assert_eq!(
            set("pause", "yes").unwrap().payload,
            json!({ "paused": true })
        );
        assert_eq!(
            set("pause", "no").unwrap().payload,
            json!({ "paused": false })
        );
        assert_eq!(command(&["cycle", "pause"]).unwrap().method, "togglePause");
    }

    #[test]
    fn sid_no_disables_text() {
        assert_eq!(
            set("sid", "no"),
            call("selectTrack", json!({ "kind": "sub", "id": null }))
        );
        assert_eq!(set("sid", "auto").unwrap().payload["id"], json!(-1));
        assert_eq!(
            set("aid", "2").unwrap().payload,
            json!({ "kind": "audio", "id": 2 })
        );
        assert_eq!(set("aid", "x"), None);
    }

    #[test]
    fn sub_add_keeps_lang_and_title() {
        assert_eq!(
            command(&[
                "sub-add",
                "https://s/x.srt",
                "select",
                "OpenSubtitles",
                "pob"
            ]),
            call(
                "addSubtitle",
                json!({ "url": "https://s/x.srt", "select": true, "title": "OpenSubtitles", "lang": "pob" })
            )
        );
        assert_eq!(
            command(&["sub-add", "https://s/y.srt"]).unwrap().payload["select"],
            json!(false)
        );
    }

    #[test]
    fn android_screen_controls() {
        assert_eq!(
            set("fullscreen", "yes").unwrap().payload,
            json!({ "on": true })
        );
        assert_eq!(
            set("brightness", "-1").unwrap().payload,
            json!({ "value": -1.0 })
        );
    }

    #[test]
    fn unknown_property_ignored() {
        assert_eq!(set("hwdec", "auto-safe"), None);
        assert_eq!(set("af", ""), None);
        assert_eq!(set("sub-border-style", "background-box"), None);
        assert_eq!(command(&["frame-step"]), None);
    }

    #[test]
    fn subtitle_style_is_partial() {
        assert_eq!(
            set("sub-scale", "1.30").unwrap().payload,
            json!({ "scale": 1.3 })
        );
        assert_eq!(
            set("sub-color", "#FFFF00").unwrap().payload,
            json!({ "color": "#FFFF00" })
        );
        assert_eq!(
            set("sub-margin-y", "120").unwrap().payload,
            json!({ "marginY": 120.0 })
        );
    }

    #[test]
    fn header_list_with_escaped_commas() {
        let h = headers(r"User-Agent: Tutio/1,Referer: https://a.b/?x=1\,2");
        assert_eq!(h["User-Agent"], json!("Tutio/1"));
        assert_eq!(h["Referer"], json!("https://a.b/?x=1,2"));
        assert!(headers("").is_empty());
    }

    #[test]
    fn state_reads_in_mpv_form() {
        let s = json!({ "duration": 5400.5, "sid": 1, "audioLang": "en" });
        assert_eq!(read(&s, "duration").as_deref(), Some("5400.5"));
        assert_eq!(read(&s, "sid").as_deref(), Some("1"));
        assert_eq!(read(&s, "current-tracks/audio/lang").as_deref(), Some("en"));
        let s = json!({ "sid": 1, "subLang": "eng" });
        assert_eq!(read(&s, "current-tracks/sub/lang").as_deref(), Some("eng"));
        let s = json!({ "sid": 1, "subLang": null });
        assert_eq!(read(&s, "current-tracks/sub/lang"), None);
        assert_eq!(read(&json!({ "sid": "no" }), "sid").as_deref(), Some("no"));
        assert_eq!(read(&json!({ "duration": null }), "duration"), None);
        assert_eq!(read(&s, "volume"), None);
    }

    #[test]
    fn non_finite_numbers_are_rejected() {
        assert_eq!(set("volume", "NaN"), None);
        assert_eq!(set("speed", "inf"), None);
        assert_eq!(set("sub-scale", "-inf"), None);
        assert_eq!(command(&["seek", "NaN", "relative"]), None);
        assert_eq!(command(&["seek", "inf", "absolute-percent"]), None);
    }
}
