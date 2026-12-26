//! Which subtitles a title starts with: the profile's last choice, the languages to try, a
//! local dub that needs none, and the order (and the one switched on) among the subtitles that
//! subtitle add-ons offer. Pure rules; the shell reads the settings and the player and applies
//! the answers.

use crate::types::{Subtitle, is_web_url};

/// What the active profile last did in the player's subtitle menu, Netflix-style: titles
/// start the way it left them. `Off`, `On(lang)` (lang may be empty when the track had no
/// language), or `Unset` when it never touched the menu (then the settings decide).
#[derive(Debug, Clone, PartialEq)]
pub enum SubsChoice {
    Unset,
    Off,
    On(String),
}

impl SubsChoice {
    /// The choice saved under [`crate::keys::subs_choice`] (`None`: never saved).
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            None => Self::Unset,
            Some("off") => Self::Off,
            Some(v) => Self::On(v.strip_prefix("on:").unwrap_or("").to_owned()),
        }
    }

    /// What to save for a choice made in the player (`None` = subtitles off).
    pub fn setting_value(lang: Option<&str>) -> String {
        match lang {
            None => "off".to_owned(),
            Some(l) => format!("on:{}", l.trim()),
        }
    }
}

/// Audio/subtitle preference list that follows the app language when the person set none.
pub fn default_langs(language: &str) -> &'static str {
    match language {
        // Brazilian before European Portuguese ("pob" is OpenSubtitles' code for pt-BR).
        "pt-BR" => "pt-BR,pob,pt,por,en,eng",
        "es" => "es,spa,en,eng",
        "fr" => "fr,fre,fra,en,eng",
        "de" => "de,ger,deu,en,eng",
        _ => "en,eng",
    }
}

/// Subtitle languages to try, the profile's last pick first. `sub_langs`: the list set in
/// Settings, if any; otherwise the app language's [`default_langs`]. A pick in the list's own first
/// language that names no country ("por", as files tag Brazilian and European Portuguese alike)
/// changes nothing: the list has that language first already, the person's own country's before.
pub fn sub_langs_for(sub_langs: Option<&str>, choice: &SubsChoice, language: &str) -> String {
    let base = sub_langs
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_langs(language));
    match choice {
        SubsChoice::On(l) if !l.is_empty() && !(names_no_country(l) && leads(l, base)) => {
            format!("{l},{base}")
        }
        _ => base.to_owned(),
    }
}

/// Whether the list `langs` starts in the language of `code`.
fn leads(code: &str, langs: &str) -> bool {
    langs
        .split(',')
        .next()
        .is_some_and(|l| base_lang(l) == base_lang(code))
}

/// Whether a code says the language and not whose: neither "pt-BR" nor "pob" (Brazilian
/// Portuguese), "spl" (Latin American Spanish) and the like.
fn names_no_country(code: &str) -> bool {
    let code = code.trim().to_lowercase();
    !code.contains(['-', '_']) && !matches!(code.as_str(), "pob" | "pb" | "spl" | "spn")
}

/// Whether a title starts with subtitles off. The profile's own last choice wins over the
/// setting (`subs_off`); the setting decides until the profile picks something. A dub in the
/// subtitle language (`dub`, from [`dubbed_hint`]: untagged audio, so the player can't tell)
/// needs no subtitles.
pub fn starts_off(choice: &SubsChoice, subs_off: bool, dub: Option<&str>, language: &str) -> bool {
    match choice {
        SubsChoice::Off => true,
        SubsChoice::On(l) => {
            let wanted = if l.is_empty() {
                base_lang(language)
            } else {
                base_lang(l)
            };
            dub == Some(wanted.as_str())
        }
        SubsChoice::Unset => subs_off || dub.is_some(),
    }
}

/// Audio without a language tag is usually the original (often English), but Brazilian and
/// Latin releases named "dublado", "dual" or "nacional" carry the local dub untagged: subtitles
/// in that language would then sit on top of dialogue the person already understands.
pub fn dubbed_hint(file_name: Option<&str>, language: &str) -> Option<String> {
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

/// "eng", "en-US" and "en" are the same language; so are "por", "pob" and "pt-BR".
pub fn base_lang(code: &str) -> String {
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

/// The person's subtitle languages (a [`sub_langs_for`] list) as add-ons tag subtitles:
/// lowercase, in order.
pub fn wanted_langs(list: &str) -> Vec<String> {
    let mut wanted: Vec<String> = list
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
    wanted
}

/// A few per language is plenty; hundreds would only clutter the menu.
pub const ADDON_SUBTITLES_PER_LANG: usize = 3;
/// At most this many add-on subtitles in all.
pub const MAX_ADDON_SUBTITLES: usize = 24;

/// A subtitle from outside the video, with the name of the subtitle add-on that gave it (the
/// player menu shows it); empty for one that came with the stream playing.
#[derive(Debug, Clone, PartialEq)]
pub struct AddonSubtitle {
    pub addon_name: String,
    pub subtitle: Subtitle,
    /// Switch it on as the title starts ([`switch_one_on`]).
    pub select: bool,
}

/// The subtitle add-ons' answers (each add-on's name and its list, in the person's add-on
/// order) as the player menu gets them: web addresses only (any other scheme could make the
/// player open local files), each address once, the person's languages first in their order
/// (whatever code says them: `spl` right after the `es` and `spa` of the list), at most
/// [`ADDON_SUBTITLES_PER_LANG`] per language and [`MAX_ADDON_SUBTITLES`] in all.
pub fn rank_addon_subtitles(
    answers: Vec<(String, Vec<Subtitle>)>,
    wanted: &[String],
) -> Vec<AddonSubtitle> {
    let mut seen = std::collections::HashSet::new();
    // Where the list first names the language, then where it has this very code (or not at all).
    let rank = |code: &str| {
        let (code, lang) = (code.to_lowercase(), base_lang(code));
        let language = wanted.iter().position(|w| base_lang(w) == lang);
        let exact = wanted.iter().position(|w| *w == code);
        (language.unwrap_or(usize::MAX), exact.unwrap_or(usize::MAX))
    };
    let mut subs: Vec<((usize, usize), AddonSubtitle)> = answers
        .into_iter()
        .flat_map(|(name, list)| list.into_iter().map(move |s| (name.clone(), s)))
        .filter(|(_, s)| is_web_url(&s.url) && seen.insert(s.url.clone()))
        .map(|(addon_name, subtitle)| {
            let rank = rank(&subtitle.lang);
            let sub = AddonSubtitle {
                addon_name,
                subtitle,
                select: false,
            };
            (rank, sub)
        })
        .collect();
    // Stable: equal ranks keep the add-ons' order.
    subs.sort_by_key(|(rank, _)| *rank);
    let mut per_lang: std::collections::HashMap<String, usize> = Default::default();
    subs.retain(|(_, s)| {
        let n = per_lang.entry(s.subtitle.lang.to_lowercase()).or_default();
        *n += 1;
        *n <= ADDON_SUBTITLES_PER_LANG
    });
    subs.truncate(MAX_ADDON_SUBTITLES);
    subs.into_iter().map(|(_, s)| s).collect()
}

/// The language of the audio playing, as [`base_lang`]: what the player reports, else a local
/// dub the file name gives away ([`dubbed_hint`]), else English (untagged audio is usually the
/// original).
pub fn audio_lang(reported: Option<&str>, file_name: Option<&str>, language: &str) -> String {
    said_lang(reported)
        .or_else(|| dubbed_hint(file_name, language))
        .unwrap_or_else(|| "en".into())
}

/// The language a track says it is in, as [`base_lang`], if it does.
fn said_lang(code: Option<&str>) -> Option<String> {
    code.map(str::trim)
        .filter(|l| !l.is_empty() && !matches!(*l, "und" | "unknown"))
        .map(base_lang)
}

/// Whether the person wants subtitles on as a title starts: their last choice, else the
/// setting (`subs_off`).
pub fn wants_subs(choice: &SubsChoice, subs_off: bool) -> bool {
    match choice {
        SubsChoice::Off => false,
        SubsChoice::On(_) => true,
        SubsChoice::Unset => !subs_off,
    }
}

/// Whether the subtitle on, which the player chose by itself, gives its place to one in the
/// person's own language: when it says it is in another one (the file's English, on because the
/// list of languages ends there). One that doesn't say its language (`on`) may be theirs, and
/// stays. Someone who prefers English and picked it in the menu has it first in `wanted`.
pub fn gives_way(on: Option<&str>, wanted: &[String]) -> bool {
    matches!((said_lang(on), wanted.first()), (Some(on), Some(own)) if on != base_lang(own))
}

/// Marks which add-on subtitles go on once they arrive. Only when `may_select` (the person
/// wants subtitles, didn't pick a track meanwhile and none is on, or only one that
/// [`gives_way`]), and only in the person's own language (the first of `wanted`: English, the
/// list's fallback, on a Portuguese dub would be noise) and not the language already spoken
/// (`audio`, from [`audio_lang`]). Any of those may be marked: the first that downloads goes on.
pub fn switch_one_on(subs: &mut [AddonSubtitle], wanted: &[String], may_select: bool, audio: &str) {
    let top = wanted.first().map(|w| base_lang(w));
    for s in subs {
        let lang = base_lang(&s.subtitle.lang);
        s.select = may_select && Some(&lang) == top.as_ref() && lang != audio;
    }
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
        assert_eq!(sub_langs_for(None, &SubsChoice::Unset, "en"), "en,eng");
        assert_eq!(
            sub_langs_for(None, &SubsChoice::On("spa".into()), "en"),
            "spa,en,eng"
        );
        assert_eq!(
            sub_langs_for(None, &SubsChoice::On(String::new()), "en"),
            "en,eng"
        );
        assert_eq!(sub_langs_for(None, &SubsChoice::Off, "en"), "en,eng");
        // The list set in Settings replaces the app language's; a blank one doesn't.
        assert_eq!(
            sub_langs_for(Some(" it,ita "), &SubsChoice::On("spa".into()), "en"),
            "spa,it,ita"
        );
        assert_eq!(
            sub_langs_for(Some("  "), &SubsChoice::Unset, "es"),
            "es,spa,en,eng"
        );
    }

    /// Files tag Brazilian and European Portuguese alike, "por": picking that track says
    /// Portuguese, not whose. An add-on's "por" is Portugal's, and must not pass "pob".
    #[test]
    fn a_pick_that_names_no_country_keeps_the_persons_own_first() {
        let on = |l: &str| SubsChoice::On(l.into());
        let brazil = default_langs("pt-BR");
        for code in ["por", "pt", "PT"] {
            assert_eq!(sub_langs_for(None, &on(code), "pt-BR"), brazil, "{code}");
        }
        let portugal = Some("pt-PT,pt,por");
        assert_eq!(sub_langs_for(portugal, &on("por"), "pt-BR"), "pt-PT,pt,por");
        // A code that names one still comes first.
        for code in ["pob", "pt-PT", "pt_BR"] {
            let first = format!("{code},pt-PT,pt,por");
            assert_eq!(sub_langs_for(portugal, &on(code), "pt-BR"), first);
        }
        assert_eq!(sub_langs_for(None, &on("spl"), "es"), "spl,es,spa,en,eng");
    }

    #[test]
    fn the_choice_is_saved_and_read_back() {
        for lang in [None, Some("pt-BR"), Some("")] {
            let saved = SubsChoice::setting_value(lang);
            let read = SubsChoice::from_setting(Some(&saved));
            match lang {
                None => assert_eq!(read, SubsChoice::Off),
                Some(l) => assert_eq!(read, SubsChoice::On(l.to_owned())),
            }
        }
        assert_eq!(SubsChoice::setting_value(Some(" en ")), "on:en");
        assert_eq!(SubsChoice::from_setting(None), SubsChoice::Unset);
        // Something unreadable is "on" without a language, as before.
        assert_eq!(
            SubsChoice::from_setting(Some("garbage")),
            SubsChoice::On(String::new())
        );
    }

    #[test]
    fn the_profiles_choice_wins_over_the_setting_and_a_dub_needs_none() {
        let on = |l: &str| SubsChoice::On(l.into());
        assert!(starts_off(&SubsChoice::Off, false, None, "en"));
        assert!(!starts_off(&on("pt"), true, None, "pt-BR"));
        // On in Portuguese, the file a Portuguese dub: off.
        assert!(starts_off(&on("pob"), false, Some("pt"), "pt-BR"));
        // On without a language: the app language's.
        assert!(starts_off(&on(""), false, Some("pt"), "pt-BR"));
        assert!(!starts_off(&on("en"), false, Some("pt"), "pt-BR"));
        assert!(starts_off(&SubsChoice::Unset, true, None, "en"));
        assert!(starts_off(&SubsChoice::Unset, false, Some("pt"), "pt-BR"));
        assert!(!starts_off(&SubsChoice::Unset, false, None, "en"));
    }

    #[test]
    fn old_choices_put_pob_after_brazilian_portuguese() {
        assert_eq!(
            wanted_langs("pt-BR, pt, POR, pob ,en"),
            ["pt-br", "pob", "pt", "por", "en"]
        );
        assert_eq!(wanted_langs("pt-BR,pob,pt"), ["pt-br", "pob", "pt"]);
        assert_eq!(wanted_langs(" ,en,"), ["en"]);
    }

    fn sub(lang: &str, url: &str) -> Subtitle {
        Subtitle {
            id: None,
            url: url.into(),
            lang: lang.into(),
        }
    }

    #[test]
    fn addon_subtitles_come_in_the_persons_languages_capped_and_once() {
        let wanted = wanted_langs("pt-BR,pob,en");
        let first: Vec<Subtitle> = (0..5)
            .map(|i| sub("eng", &format!("https://a/en{i}")))
            .chain([
                sub("pob", "https://a/pob"),
                sub("pob", "file:///C:/Windows/win.ini"),
                sub("en", "https://a/plain-en"),
            ])
            .collect();
        let second = vec![
            sub("POB", "https://a/pob"),
            sub("pob", "https://b/pob"),
            sub("pt-br", "https://b/ptbr"),
        ];
        let ranked = rank_addon_subtitles(
            vec![("First".into(), first), ("Second".into(), second)],
            &wanted,
        );
        let got: Vec<(&str, &str)> = ranked
            .iter()
            .map(|s| (s.addon_name.as_str(), s.subtitle.url.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("Second", "https://b/ptbr"),
                ("First", "https://a/pob"),
                ("Second", "https://b/pob"),
                ("First", "https://a/plain-en"),
                // The same language under another code: right after it, three at most.
                ("First", "https://a/en0"),
                ("First", "https://a/en1"),
                ("First", "https://a/en2"),
            ]
        );
        let many: Vec<Subtitle> = (0..40)
            .map(|i| sub(&format!("l{i}"), &format!("https://x/{i}")))
            .collect();
        assert_eq!(
            rank_addon_subtitles(vec![("X".into(), many)], &wanted).len(),
            MAX_ADDON_SUBTITLES
        );
    }

    /// Add-ons and files name a language in several ways: whichever this one uses, it comes with
    /// the person's, before their next language and never cut.
    #[test]
    fn a_language_under_another_code_is_still_the_persons() {
        let first = |wanted: &str, own: &str| {
            let list: Vec<Subtitle> = (0..MAX_ADDON_SUBTITLES)
                .map(|i| sub(&format!("l{i}"), &format!("https://x/{i}")))
                .chain([sub("eng", "https://x/en"), sub(own, "https://x/own")])
                .collect();
            let ranked = rank_addon_subtitles(vec![("X".into(), list)], &wanted_langs(wanted));
            assert_eq!(ranked.len(), MAX_ADDON_SUBTITLES);
            ranked[0].subtitle.lang.clone()
        };
        // Latin American Spanish.
        assert_eq!(first(default_langs("es"), "spl"), "spl");
        // French picked on Android, whose player names languages in two letters.
        let french = sub_langs_for(None, &SubsChoice::On("fr".into()), "pt-BR");
        assert_eq!(first(&french, "fre"), "fre");
        // English picked there: it is also at the end of the app's own list, under its other code.
        let english = wanted_langs(&sub_langs_for(None, &SubsChoice::On("en".into()), "pt-BR"));
        let list = ["pob", "por", "eng"].map(|l| sub(l, &format!("https://x/{l}")));
        let ranked = rank_addon_subtitles(vec![("X".into(), list.to_vec())], &english);
        let langs: Vec<&str> = ranked.iter().map(|s| s.subtitle.lang.as_str()).collect();
        assert_eq!(langs, ["eng", "pob", "por"]);
    }

    #[test]
    fn only_the_persons_own_language_goes_on_and_not_over_the_same_audio() {
        let wanted = wanted_langs("pt-BR,pob,en");
        let ranked = || {
            rank_addon_subtitles(
                vec![(
                    "Subs".into(),
                    vec![sub("pob", "https://s/1"), sub("eng", "https://s/2")],
                )],
                &wanted,
            )
        };
        let on = |subs: &[AddonSubtitle]| subs.iter().map(|s| s.select).collect::<Vec<_>>();
        let mut subs = ranked();
        switch_one_on(&mut subs, &wanted, true, "en");
        assert_eq!(on(&subs), [true, false]);
        // A Portuguese dub playing: no Portuguese subtitles on top.
        switch_one_on(&mut subs, &wanted, true, "pt");
        assert_eq!(on(&subs), [false, false]);
        switch_one_on(&mut subs, &wanted, false, "en");
        assert_eq!(on(&subs), [false, false]);
    }

    #[test]
    fn the_files_fallback_gives_way_to_the_persons_own_language() {
        let wanted = wanted_langs(default_langs("pt-BR"));
        // An anime with English subtitles inside: Portuguese ones from an add-on take over.
        assert!(gives_way(Some("eng"), &wanted));
        assert!(gives_way(Some("jpn"), &wanted));
        // Already in the person's language, whichever code says so.
        assert!(!gives_way(Some("por"), &wanted));
        assert!(!gives_way(Some("pt-PT"), &wanted));
        // One that doesn't say its language may be the person's.
        for unsaid in [None, Some(""), Some("und"), Some(" unknown ")] {
            assert!(!gives_way(unsaid, &wanted), "{unsaid:?}");
        }
        // English picked in the last title comes first in this one.
        let picked = SubsChoice::On("eng".into());
        let wanted = wanted_langs(&sub_langs_for(None, &picked, "pt-BR"));
        assert!(!gives_way(Some("en"), &wanted));
        assert!(!gives_way(Some("eng"), &[]));
    }

    #[test]
    fn the_audio_language_comes_from_the_player_then_the_file_name() {
        assert_eq!(audio_lang(Some("por"), None, "en"), "pt");
        assert_eq!(
            audio_lang(Some(" und "), Some("Filme.DUBLADO.mkv"), "pt-BR"),
            "pt"
        );
        assert_eq!(audio_lang(Some(""), None, "pt-BR"), "en");
        assert_eq!(audio_lang(None, Some("Movie.2024.mkv"), "pt-BR"), "en");
    }

    #[test]
    fn whether_subtitles_are_wanted() {
        assert!(!wants_subs(&SubsChoice::Off, false));
        assert!(wants_subs(&SubsChoice::On(String::new()), true));
        assert!(wants_subs(&SubsChoice::Unset, false));
        assert!(!wants_subs(&SubsChoice::Unset, true));
    }
}
