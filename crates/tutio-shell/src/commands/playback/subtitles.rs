//! Subtitles: the profile's last choice, the languages to try, local dubs, and subtitles
//! from subtitle add-ons.

use tauri::{AppHandle, Manager};
use tutio_core::Addon;
use tutio_core::keys;

use super::guards::web_url;
use super::prefs::{PlayerPrefs, default_langs, player_prefs};
use super::subfiles::SubFile;
use crate::commands::{CmdResult, err};
use crate::state::Shared;
/// What the active profile last did in the player's subtitle menu, Netflix-style: titles
/// start the way it left them. `Off`, `On(lang)` (lang may be empty when the track had no
/// language), or `Unset` when it never touched the menu (then the settings decide).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SubsChoice {
    Unset,
    Off,
    On(String),
}

fn subs_choice_key(profile: i64) -> String {
    keys::subs_choice(profile)
}

pub(super) fn subs_choice(state: &Shared<'_>) -> SubsChoice {
    let key = subs_choice_key(state.profile());
    match state.store.lock().unwrap().setting(&key).ok().flatten() {
        None => SubsChoice::Unset,
        Some(v) if v == "off" => SubsChoice::Off,
        Some(v) => SubsChoice::On(v.strip_prefix("on:").unwrap_or("").to_owned()),
    }
}

/// Remembers the subtitle choice made in the player for the active profile (`None` = off).
#[tauri::command]
pub fn subs_remember(state: Shared<'_>, lang: Option<String>) -> CmdResult<()> {
    let value = match lang {
        None => "off".to_owned(),
        Some(l) => format!("on:{}", l.trim()),
    };
    state
        .store
        .lock()
        .unwrap()
        .set_setting(&subs_choice_key(state.profile()), &value)
        .map_err(err)
}

/// Subtitle languages to try, the profile's last pick first.
pub(super) fn sub_langs_for(prefs: &PlayerPrefs, choice: &SubsChoice, language: &str) -> String {
    let base = prefs
        .sub_langs
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_langs(language));
    match choice {
        SubsChoice::On(l) if !l.is_empty() => format!("{l},{base}"),
        _ => base.to_owned(),
    }
}

/// Audio without a language tag is usually the original (often English), but Brazilian and
/// Latin releases named "dublado", "dual" or "nacional" carry the local dub untagged: subtitles
/// in that language would then sit on top of dialogue the person already understands.
pub(super) fn dubbed_hint(file_name: Option<&str>, language: &str) -> Option<String> {
    let name = file_name?.to_lowercase();
    // Words that mark a dub by themselves.
    let marks: &[&str] = match base_lang(language).as_str() {
        "pt" => &["dublado", "dublada", "dual", "nacional", "dub"],
        "es" => &["latino", "castellano", "dual", "doblad"],
        "fr" => &["vff", "vf2", "truefrench"],
        "de" => &[],
        _ => return None,
    };
    // Words that say the release is in that language, dubbed or only subtitled: a dub unless
    // the name says subtitled ("Legendado PT-BR" is the original audio with Portuguese subtitles).
    let local: &[&str] = match base_lang(language).as_str() {
        "pt" => &["pt-br", "ptbr"],
        _ => &[],
    };
    // The language's own name, which can just as well be part of a title ("French Kiss").
    let names: &[&str] = match base_lang(language).as_str() {
        "fr" => &["french"],
        "de" => &["german", "deutsch"],
        _ => &[],
    };
    let tokens: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|t| !t.is_empty())
        .collect();
    let is = |token: &str, w: &str| token == w || (w.len() > 4 && token.starts_with(w));
    if tokens.iter().any(|t| marks.iter().any(|w| is(t, w))) {
        return Some(base_lang(language));
    }
    let subtitled = tokens
        .iter()
        .flat_map(|t| t.split('-'))
        .any(|p| p == "leg" || p.starts_with("legend"));
    if !subtitled && tokens.iter().any(|t| local.iter().any(|w| is(t, w))) {
        return Some(base_lang(language));
    }
    // Release names put the year after the title and the tags after the year.
    let year = tokens.iter().position(|t| {
        t.len() == 4
            && (t.starts_with("19") || t.starts_with("20"))
            && t.chars().all(|c| c.is_ascii_digit())
    });
    let dub_word = tokens
        .iter()
        .any(|t| matches!(*t, "dub" | "dubbed" | "dual" | "multi" | "dl"));
    let named = tokens
        .iter()
        .enumerate()
        .any(|(i, t)| names.iter().any(|w| is(t, w)) && (dub_word || year.is_some_and(|y| i > y)));
    named.then(|| base_lang(language))
}

/// Wait (up to a minute: torrents can take a while) until the player has `url` loaded, for
/// this attempt. Right after `loadfile` the player still reports the previous file, so its
/// duration alone would say "loaded" too early.
pub(super) async fn wait_until_loaded(
    state: &crate::state::AppState,
    player: &crate::player::SharedPlayer,
    generation: u64,
    url: &str,
) -> bool {
    use std::sync::atomic::Ordering;
    for _ in 0..120 {
        if state.play_gen.load(Ordering::SeqCst) != generation {
            return false;
        }
        // Players that don't report the path (Android) open files synchronously.
        let path = player.get("path").await.ok().flatten();
        if path.as_deref().is_none_or(|p| p == url)
            && player.get("duration").await.ok().flatten().is_some()
        {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    false
}

/// Subtitles from subtitle addons (OpenSubtitles and others), looked up once the video plays
/// so a slow addon never delays the picture. The person's subtitle languages come first; one
/// of those may be switched on when the video has no subtitle selected. Empty when there are
/// none or a newer title started.
pub(super) async fn addon_subtitles(
    app: &AppHandle,
    player: &crate::player::SharedPlayer,
    generation: u64,
    kind: String,
    video_id: String,
    file_name: Option<String>,
) -> Vec<SubFile> {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use tutio_core::Resource;

    let state = app.state::<crate::state::AppState>();
    let addons: Vec<Addon> = state
        .enabled_addons()
        .await
        .into_iter()
        .filter(|a| a.supports(Resource::Subtitles, &kind, &video_id))
        .collect();
    if addons.is_empty() {
        return Vec::new();
    }
    let prefs = player_prefs(&state);
    let language = state
        .store
        .lock()
        .unwrap()
        .setting(keys::LANGUAGE)
        .ok()
        .flatten()
        .unwrap_or_default();
    let choice = subs_choice(&state);
    let mut wanted: Vec<String> = sub_langs_for(&prefs, &choice, &language)
        .split(',')
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect();
    // Choices saved before "pob" moved up still list it after European Portuguese.
    if let (Some(br), Some(pob)) = (
        wanted.iter().position(|l| l == "pt-br"),
        wanted.iter().position(|l| l == "pob"),
    ) && pob > br + 1
    {
        let code = wanted.remove(pob);
        wanted.insert(br + 1, code);
    }

    // What mpv chose on its own (embedded tracks). If this changes while the addons answer,
    // the person picked something in the menu and their choice stands.
    let sid_at_load = player.get("sid").await.ok().flatten();

    let client = state.client.clone();
    let extra: Vec<(&str, &str)> = file_name
        .as_deref()
        .map(|f| vec![("filename", f)])
        .unwrap_or_default();
    let answers = futures::future::join_all(addons.iter().map(|a| {
        tokio::time::timeout(
            Duration::from_secs(10),
            client.subtitles(a, &kind, &video_id, &extra),
        )
    }))
    .await;
    let mut seen = std::collections::HashSet::new();
    // Each subtitle keeps the name of the add-on it came from, shown in the player menu.
    let mut subs: Vec<(usize, &str, tutio_core::types::Subtitle)> = answers
        .into_iter()
        .zip(addons.iter())
        .filter_map(|(r, a)| Some((a.manifest.name.as_str(), r.ok()?.ok()?)))
        .flat_map(|(name, list)| list.into_iter().map(move |s| (name, s)))
        .filter(|(_, s)| web_url(&s.url) && seen.insert(s.url.clone()))
        .map(|(name, s)| {
            let rank = wanted
                .iter()
                .position(|w| *w == s.lang.to_lowercase())
                .unwrap_or(usize::MAX);
            (rank, name, s)
        })
        .collect();
    subs.sort_by_key(|(rank, _, _)| *rank);
    // A few per language is plenty; hundreds would only clutter the menu.
    let mut per_lang: std::collections::HashMap<String, usize> = Default::default();
    subs.retain(|(_, _, s)| {
        let n = per_lang.entry(s.lang.to_lowercase()).or_default();
        *n += 1;
        *n <= 3
    });
    subs.truncate(24);
    if subs.is_empty() || state.play_gen.load(Ordering::SeqCst) != generation {
        return Vec::new();
    }

    let sid_now = player.get("sid").await.ok().flatten();
    let untouched = sid_now == sid_at_load;
    let none_selected = matches!(sid_now.as_deref(), None | Some("no") | Some("auto"));
    // No subtitles needed when the audio is already in that language (English film, English
    // speaker). Untagged audio is usually the English original, unless the file is named as a
    // local dub.
    let audio = player
        .get("current-tracks/audio/lang")
        .await
        .ok()
        .flatten()
        .filter(|l| !l.trim().is_empty() && !matches!(l.trim(), "und" | "unknown"))
        .map(|l| base_lang(&l))
        .or_else(|| dubbed_hint(file_name.as_deref(), &language))
        .unwrap_or_else(|| "en".into());
    let wants_subs = match &choice {
        SubsChoice::Off => false,
        SubsChoice::On(_) => true,
        SubsChoice::Unset => prefs.subs_off != Some(true),
    };
    let select = wants_subs && untouched && none_selected;
    // Only the person's own language is switched on: English (the list's fallback) on a
    // Portuguese dub would be noise. Any of them may be: the first that downloads goes on.
    let top = wanted.first().map(|w| base_lang(w));
    subs.into_iter()
        .map(|(_rank, addon_name, s)| {
            let lang = base_lang(&s.lang);
            SubFile {
                select: select && Some(&lang) == top.as_ref() && lang != audio,
                title: addon_name.to_owned(),
                lang: s.lang,
                url: s.url,
                // Other add-ons' servers never get the video's headers.
                headers: Vec::new(),
            }
        })
        .collect()
}

/// "eng", "en-US" and "en" are the same language; so are "por", "pob" and "pt-BR".
pub(super) fn base_lang(code: &str) -> String {
    let c = code.trim().to_lowercase();
    let head = c.split(['-', '_']).next().unwrap_or("");
    let two = match head {
        "eng" => "en",
        "por" | "pob" | "pb" => "pt",
        "spa" | "spl" | "spn" => "es",
        "fre" | "fra" => "fr",
        "ger" | "deu" => "de",
        "ita" => "it",
        "jpn" => "ja",
        "kor" => "ko",
        "chi" | "zho" => "zh",
        "rus" => "ru",
        "dut" | "nld" => "nl",
        "pol" => "pl",
        "tur" => "tr",
        "ara" => "ar",
        other => other,
    };
    two.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dub_names_count_as_local_audio() {
        assert_eq!(
            dubbed_hint(Some("Filme.2024.1080p.DUBLADO.mkv"), "pt-BR").as_deref(),
            Some("pt")
        );
        assert_eq!(
            dubbed_hint(Some("Serie.S01E01.DUAL.Audio.mkv"), "pt-BR").as_deref(),
            Some("pt")
        );
        assert_eq!(dubbed_hint(Some("Movie.2024.1080p.WEB.mkv"), "pt-BR"), None);
        // "dub" only as a whole word: "Dubai" is not a dub.
        assert_eq!(dubbed_hint(Some("Dubai.Nights.2024.mkv"), "pt-BR"), None);
        assert_eq!(
            dubbed_hint(Some("Pelicula.LATINO.mkv"), "es").as_deref(),
            Some("es")
        );
        assert_eq!(dubbed_hint(None, "pt-BR"), None);
        assert_eq!(dubbed_hint(Some("Movie.DUAL.mkv"), "en"), None);
    }

    /// "PT-BR" alone names a local release; next to "Legendado" it is the original audio with
    /// Portuguese subtitles, which must stay on.
    #[test]
    fn subtitled_pt_br_releases_are_not_dubs() {
        assert_eq!(
            dubbed_hint(Some("Filme.2023.1080p.WEB-DL.Legendado.PT-BR.mkv"), "pt-BR"),
            None
        );
        assert_eq!(
            dubbed_hint(Some("Filme 2023 PT-BR-LEGENDADO"), "pt-BR"),
            None
        );
        assert_eq!(
            dubbed_hint(Some("Serie.S01E02.LEG.PTBR.mkv"), "pt-BR"),
            None
        );
        assert_eq!(
            dubbed_hint(Some("Filme.2023.1080p.PT-BR.mkv"), "pt-BR").as_deref(),
            Some("pt")
        );
        // A dual-audio release carries the dub whatever else the name says.
        assert_eq!(
            dubbed_hint(Some("Filme.2023.DUAL.Legendado.mkv"), "pt-BR").as_deref(),
            Some("pt")
        );
    }

    /// A language's name in the title itself ("French Kiss") is not a dub; after the year
    /// (where release names put their tags) or next to a dub marker it is.
    #[test]
    fn a_language_in_a_title_is_not_a_dub() {
        assert_eq!(dubbed_hint(Some("French Kiss 1995 1080p"), "fr"), None);
        assert_eq!(dubbed_hint(Some("German.Shepherd.2019.mkv"), "de"), None);
        assert_eq!(
            dubbed_hint(Some("Movie DUAL Audio French Dub"), "fr").as_deref(),
            Some("fr")
        );
        assert_eq!(
            dubbed_hint(Some("Film.2019.German.DL.1080p.mkv"), "de").as_deref(),
            Some("de")
        );
        assert_eq!(
            dubbed_hint(Some("Film.2019.TRUEFRENCH.mkv"), "fr").as_deref(),
            Some("fr")
        );
    }

    #[test]
    fn the_profiles_last_language_comes_first() {
        let prefs = PlayerPrefs::default();
        assert_eq!(sub_langs_for(&prefs, &SubsChoice::Unset, "en"), "en,eng");
        assert_eq!(
            sub_langs_for(&prefs, &SubsChoice::On("spa".into()), "en"),
            "spa,en,eng"
        );
        assert_eq!(
            sub_langs_for(&prefs, &SubsChoice::On(String::new()), "en"),
            "en,eng"
        );
        assert_eq!(sub_langs_for(&prefs, &SubsChoice::Off, "en"), "en,eng");
    }
}
