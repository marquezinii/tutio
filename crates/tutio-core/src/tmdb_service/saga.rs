//! The saga a film is part of (R-DESC-12): a collection of TMDB's, as one profile may see it. The
//! rules on its films are [`crate::saga`]'s; here is what is asked, what is kept and for how long.

use std::collections::HashSet;
use std::sync::Mutex;

use super::{SUGGESTIONS_MAX_AGE, TitleRef, TmdbService, cached_ratings, known_id};
use crate::clock::now;
use crate::saga::{Saga, in_order};
use crate::store::Store;
use crate::tmdb::{self, Collection, Lang};
use crate::types::MetaPreview;

impl TmdbService {
    /// The saga `title` is part of, named in `locale`. `None` when there is none to show: not a
    /// film, a film on its own, fewer than two films this profile can open, the switch is off
    /// ("Titles and posters in your language"), or TMDB couldn't be asked about all of it: with a
    /// film missing, the order and the next one would be wrong.
    pub async fn saga(
        &self,
        store: &Mutex<Store>,
        profile: i64,
        title: &TitleRef,
        locale: &str,
    ) -> Option<Saga> {
        let tmdb = self.tmdb.as_ref()?;
        if tmdb::media(&title.kind) != Some("movie") || !self.switched_on(store) {
            return None;
        }
        let movie = self.id_in_turn(store, tmdb, title).await??;
        let belongs = async { Ok(tmdb.collection_of(movie).await?.unwrap_or(0)) };
        let id = self
            .kept(store, &format!("sagaof|{movie}"), |id| *id != 0, belongs)
            .await
            .filter(|id| *id != 0)?;
        let language = match Lang::from_locale(locale) {
            Some(lang) => format!("{}-{}", lang.language, lang.region),
            None => tmdb::ENGLISH.to_owned(),
        };
        let Collection { name, parts } = self
            .kept_while(
                store,
                &format!("saga|{language}|{id}"),
                |_, age| age <= SUGGESTIONS_MAX_AGE,
                tmdb.collection(id, &language),
            )
            .await?;
        let films = in_order(parts, now());
        if films.len() < 2 {
            return None;
        }
        let ids = films.iter().map(|f| ("movie", f.id)).collect();
        let ids: Option<Vec<Option<String>>> =
            self.imdb_answers(store, ids).await.into_iter().collect();
        // Without an IMDb id no add-on knows the film: its page wouldn't open.
        let mut parts: Vec<MetaPreview> = films
            .iter()
            .zip(ids?)
            .filter_map(|(film, imdb)| film.preview("movie", &imdb?))
            .collect();
        let title_of = |p: &MetaPreview| TitleRef::new("movie", &p.id, p.moviedb_id.as_deref());
        let refs: Vec<TitleRef> = parts.iter().map(title_of).collect();
        if let Some(allowed) = self.kids_allowed(store, profile, &refs).await {
            // A film is hidden too when its rating didn't come: that is a hole, not a rule.
            if !all_rated(&store.lock().unwrap(), &refs) {
                return None;
            }
            let mut allowed = allowed.into_iter();
            parts.retain(|_| allowed.next() == Some(true));
        }
        let here = parts.iter().find(|p| is_film(p, movie));
        let current = here.map(|p| p.id.clone());
        // The add-on sent another film's TMDB id: that film's saga isn't this one's.
        if tmdb::is_imdb(&title.id) && current.as_ref().is_some_and(|id| *id != title.id) {
            return None;
        }
        let seen = seen_of(store, profile, &parts);
        Saga::new(name?, parts, current, &seen)
    }
}

fn is_film(part: &MetaPreview, tmdb_id: u64) -> bool {
    part.moviedb_id.as_deref() == Some(tmdb_id.to_string().as_str())
}

fn all_rated(store: &Store, films: &[TitleRef]) -> bool {
    let rated = |film: &TitleRef| cached_ratings(store, "movie", known_id(store, film)??);
    films.iter().all(|film| rated(film).is_some())
}

/// The films `profile` has seen, by their IMDb ids, whichever id the mark is under: an add-on
/// that goes by TMDB's ids marks them so.
fn seen_of(store: &Mutex<Store>, profile: i64, parts: &[MetaPreview]) -> HashSet<String> {
    let store = store.lock().unwrap();
    let marked = |id: &str| store.is_seen(profile, id).unwrap_or(false);
    parts
        .iter()
        .filter(|p| {
            let tmdb_id = p.moviedb_id.as_deref().unwrap_or_default();
            marked(&p.id) || marked(&format!("tmdb:{tmdb_id}"))
        })
        .map(|p| p.id.clone())
        .collect()
}

#[cfg(test)]
mod tests;
