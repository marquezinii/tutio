//! Audio track choice from the file's real languages and labels. Source names are only hints:
//! a source marked "dual" may contain several tracks, so the actual Brazilian track wins over
//! generic Portuguese. No language is guessed from `und`.

use crate::subtitles::base_lang;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrack {
    pub language: Option<String>,
    pub label: Option<String>,
}

impl AudioTrack {
    pub fn new(language: Option<&str>, label: Option<&str>) -> Self {
        Self {
            language: language.map(str::to_owned),
            label: label.map(str::to_owned),
        }
    }

    fn brazilian(&self) -> bool {
        let language = self
            .language
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if matches!(language.as_str(), "pt-br" | "pt_br" | "pob" | "pb") {
            return true;
        }
        // The label disambiguates generic Portuguese only: `und` and explicitly European
        // tracks cannot become Brazilian by carrying a misleading label.
        if !matches!(language.as_str(), "pt" | "por") {
            return false;
        }
        self.label.as_deref().is_some_and(|l| {
            let normalized = l.to_lowercase();
            normalized.contains("português (brasil)")
                || normalized.contains("portugues (brasil)")
                || normalized.contains("português brasileiro")
                || normalized.contains("portugues brasileiro")
                || normalized.contains("brazilian portuguese")
                || normalized.contains("pt-br")
        })
    }
}

fn portuguese(code: &str) -> bool {
    matches!(
        code,
        "pt" | "por" | "pt-pt" | "pt-br" | "pt_br" | "pob" | "pb"
    )
}

/// The track at the best position. Portuguese aliases form one tier: real Brazilian first,
/// generic Portuguese (including `pt-PT`) next. Other wishes retain their configured order;
/// stable ties keep the file's original order.
pub fn preferred_audio_index(preferences: &str, tracks: &[AudioTrack]) -> Option<usize> {
    let wanted: Vec<String> = preferences
        .split(',')
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .map(|code| code.to_ascii_lowercase())
        .collect();
    let brazil_wanted = wanted
        .iter()
        .any(|code| matches!(code.as_str(), "pt-br" | "pt_br" | "pob" | "pb"));
    let generic_wanted = wanted
        .iter()
        .any(|code| matches!(code.as_str(), "pt" | "por" | "pt-pt"));
    let mut portuguese_done = false;
    for wanted in wanted {
        if portuguese(&wanted) {
            if portuguese_done {
                continue;
            }
            portuguese_done = true;
            // Portuguese's two tiers are considered at the first Portuguese wish's position.
            // If only a regional code was requested, European Portuguese is not its fallback.
            if brazil_wanted && let Some(index) = tracks.iter().position(AudioTrack::brazilian) {
                return Some(index);
            }
            if generic_wanted
                && let Some(index) = tracks.iter().position(|track| {
                    matches!(
                        track
                            .language
                            .as_deref()
                            .map(str::trim)
                            .map(str::to_ascii_lowercase)
                            .as_deref(),
                        Some("pt" | "por" | "pt-pt")
                    )
                })
            {
                return Some(index);
            }
            continue;
        }
        if let Some(index) = tracks.iter().position(|track| {
            track
                .language
                .as_deref()
                .is_some_and(|language| base_lang(language) == base_lang(&wanted))
        }) {
            return Some(index);
        }
    }
    None
}

/// Exact language of [`preferred_audio_index`]. Kept for callers that need the code itself.
pub fn preferred_audio_language(preferences: &str, tracks: &[AudioTrack]) -> Option<String> {
    preferred_audio_index(preferences, tracks).and_then(|index| tracks[index].language.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brazilian_beats_generic_portuguese_but_not_by_assumption() {
        let tracks = vec![
            AudioTrack::new(Some("eng"), Some("English")),
            AudioTrack::new(Some("por"), Some("Português")),
            AudioTrack::new(Some("pt-BR"), Some("Português (Brasil)")),
        ];
        assert_eq!(
            preferred_audio_language("pt-BR,pob,pt,por,en", &tracks).as_deref(),
            Some("pt-BR")
        );
        assert_eq!(
            preferred_audio_language("pt,por,en", &tracks).as_deref(),
            Some("por")
        );
        assert_eq!(
            preferred_audio_language("pt-BR,pt,en", &tracks[..2]).as_deref(),
            Some("por")
        );
        assert_eq!(
            preferred_audio_language("pt,en,pt-BR", &tracks).as_deref(),
            Some("pt-BR")
        );
        assert_eq!(
            preferred_audio_language("en,pt,pt-BR", &tracks).as_deref(),
            Some("eng")
        );
    }

    #[test]
    fn unknown_and_european_codes_are_not_brazilian() {
        let tracks = vec![
            AudioTrack::new(None, None),
            AudioTrack::new(Some("und"), Some("Unknown")),
            AudioTrack::new(Some("pt-PT"), Some("Português (Portugal)")),
        ];
        assert_eq!(preferred_audio_language("pt-BR,pob", &tracks), None);
        assert_eq!(
            preferred_audio_language("pt,en", &tracks).as_deref(),
            Some("pt-PT")
        );
        assert_eq!(
            preferred_audio_language(
                "pt-BR",
                &[AudioTrack::new(Some("und"), Some("Português (Brasil)"))]
            ),
            None
        );
        assert_eq!(
            preferred_audio_language(
                "pt-BR",
                &[AudioTrack::new(Some("pt-PT"), Some("Português (Brasil)"))]
            ),
            None
        );
    }

    #[test]
    fn labels_and_order_are_stable() {
        let tracks = vec![
            AudioTrack::new(Some("por"), Some("Dublagem")),
            AudioTrack::new(Some("por"), Some("Brazilian Portuguese")),
            AudioTrack::new(Some("eng"), Some("English")),
        ];
        assert_eq!(preferred_audio_index("pt-BR,por", &tracks), Some(1));
        assert_eq!(
            preferred_audio_language("en,por", &tracks).as_deref(),
            Some("eng")
        );
        assert_eq!(preferred_audio_index("pt-BR,pob", &tracks[..1]), None);
    }
}
