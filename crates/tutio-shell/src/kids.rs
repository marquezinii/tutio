//! What a kids profile may see (R-PROF-10): the rule is the core's (`tutio_core::kids`); this
//! asks TMDB for the ratings it needs, through the same gate and rest as the localized titles,
//! keeps them a month (per TMDB id, every country at once), and never lets one slow answer
//! hold a whole row: what isn't known when the deadline passes is hidden. Part of the app state.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures::StreamExt;
use serde::Serialize;
use tutio_core::kids::{self, Ratings};
use tutio_core::tmdb::{self, Tmdb};
use tutio_core::{Store, keys};

use crate::state::AppState;
use crate::tmdb_gate::{PARALLEL, TitleRef, resolve_id, tally};

/// Ratings are kept a month (the cache's own limit): they rarely change.
const MAX_AGE: i64 = 30 * 24 * 3600;
/// "TMDB has no rating for it" is believed for two days: new releases get theirs later.
const UNRATED_MAX_AGE: i64 = 2 * 24 * 3600;
/// How long a batch of titles waits for TMDB. What isn't known by then is hidden this time and
/// asked again next time (the lookups that finish keep their answers in the cache).
const DEADLINE: Duration = Duration::from_secs(4);

/// Whether the profile in use is a kids profile, and when it is, why nothing can be shown (the
/// interface explains it): `no_tmdb` (this build has no TMDB access), `off` ("Titles and
/// posters in your language" is off), `resting` (TMDB doesn't answer for now).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KidsStatus {
    pub kids: bool,
    pub blocked: Option<&'static str>,
}

fn ratings_key(kind: &str, id: u64) -> Option<String> {
    Some(format!("ratings|{}|{id}", tmdb::media(kind)?))
}

fn cached_ratings(store: &Store, kind: &str, id: u64) -> Option<Ratings> {
    let (json, age) = store.cache_get(&ratings_key(kind, id)?).ok()??;
    let ratings: Ratings = serde_json::from_str(&json).ok()?;
    let max = if ratings.0.is_empty() {
        UNRATED_MAX_AGE
    } else {
        MAX_AGE
    };
    (age <= max).then_some(ratings)
}

impl AppState {
    fn active_is_kids(&self) -> bool {
        let active = self.profile();
        self.store.lock().unwrap().is_kids(active).unwrap_or(false)
    }

    /// See [`KidsStatus`].
    pub fn kids_status(&self) -> KidsStatus {
        if !self.active_is_kids() {
            return KidsStatus {
                kids: false,
                blocked: None,
            };
        }
        let ui = self.store.lock().unwrap().setting(keys::UI).ok().flatten();
        let blocked = if self.tmdb.is_none() {
            Some("no_tmdb")
        } else if !kids::tmdb_switch_on(ui.as_deref()) {
            Some("off")
        } else if !self.tmdb_breaker.lock().unwrap().allows(Instant::now()) {
            Some("resting")
        } else {
            None
        };
        KidsStatus {
            kids: true,
            blocked,
        }
    }

    /// For a kids profile, which of `items` it may see (in order); `None` for anyone else.
    /// Unknown ratings, titles TMDB doesn't know and answers past the deadline are hidden.
    pub async fn kids_allowed(&self, items: &[TitleRef]) -> Option<Vec<bool>> {
        let status = self.kids_status();
        if !status.kids {
            return None;
        }
        let mut allowed = vec![false; items.len()];
        let (Some(tmdb), None) = (self.tmdb.clone(), status.blocked) else {
            return Some(allowed);
        };
        let country = {
            let store = self.store.lock().unwrap();
            let language = store.setting(keys::LANGUAGE).ok().flatten();
            kids::country_for(language.as_deref().unwrap_or("en"))
        };
        let items: Vec<TitleRef> = items
            .iter()
            .map(|i| TitleRef {
                id: kids::title_of(&i.id).to_owned(),
                ..i.clone()
            })
            .collect();
        let mut missing = Vec::new();
        {
            let store = self.store.lock().unwrap();
            for (i, item) in items.iter().enumerate() {
                match crate::tmdb_gate::known_id(&store, item) {
                    Some(None) => {}
                    Some(Some(id)) => match cached_ratings(&store, &item.kind, id) {
                        Some(r) => allowed[i] = kids::for_children(&r, &country),
                        None => missing.push(i),
                    },
                    None => missing.push(i),
                }
            }
        }
        if missing.is_empty() {
            return Some(allowed);
        }
        let found = Mutex::new(Vec::new());
        let work = futures::stream::iter(missing).for_each_concurrent(PARALLEL, |i| {
            let (tmdb, item, found) = (&tmdb, &items[i], &found);
            async move {
                if let Some(r) = self.ratings_of(tmdb, item).await {
                    found.lock().unwrap().push((i, r));
                }
            }
        });
        let _ = tokio::time::timeout(DEADLINE, work).await;
        for (i, r) in found.into_inner().unwrap() {
            allowed[i] = kids::for_children(&r, &country);
        }
        Some(allowed)
    }

    /// The ratings of one title, cached or asked (`None`: TMDB couldn't be asked). A title TMDB
    /// doesn't know has none.
    async fn ratings_of(&self, tmdb: &Tmdb, item: &TitleRef) -> Option<Ratings> {
        let _turn = self.tmdb_gate.acquire().await.ok()?;
        if !self.tmdb_breaker.lock().unwrap().allows(Instant::now()) {
            return None;
        }
        let Some(id) = resolve_id(self, tmdb, item).await? else {
            return Some(Ratings::default());
        };
        if let Some(r) = cached_ratings(&self.store.lock().unwrap(), &item.kind, id) {
            return Some(r);
        }
        let ratings = tally(self, tmdb.ratings(&item.kind, id).await)?;
        if let (Some(key), Ok(json)) =
            (ratings_key(&item.kind, id), serde_json::to_string(&ratings))
        {
            let _ = self.store.lock().unwrap().cache_put(&key, &json);
        }
        Some(ratings)
    }

    /// Refuses `kind`/`id` for a kids profile that may not see it (`kids_blocked`): a title page
    /// opened directly, a source asked for from Continue watching.
    pub async fn check_kids_title(&self, kind: &str, id: &str) -> Result<(), String> {
        let item = TitleRef {
            kind: kind.to_owned(),
            id: id.to_owned(),
            tmdb_id: None,
        };
        match self.kids_allowed(std::slice::from_ref(&item)).await {
            Some(allowed) if !allowed[0] => Err("kids_blocked".into()),
            _ => Ok(()),
        }
    }

    /// Keeps the entries of `list` a kids profile may see (all of them for anyone else).
    pub async fn kids_keep<T>(&self, list: Vec<T>, title: impl Fn(&T) -> TitleRef) -> Vec<T> {
        let refs: Vec<TitleRef> = list.iter().map(&title).collect();
        match self.kids_allowed(&refs).await {
            None => list,
            Some(allowed) => list
                .into_iter()
                .zip(allowed)
                .filter_map(|(x, ok)| ok.then_some(x))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(kind: &str, id: &str) -> TitleRef {
        TitleRef {
            kind: kind.into(),
            id: id.into(),
            tmdb_id: None,
        }
    }

    fn kid_state() -> AppState {
        let store = Store::open_in_memory().unwrap();
        let kid = store.create_profile("Kid", "#fff", None).unwrap().id;
        store.set_account_kids(kid, true).unwrap();
        let state = AppState::for_tests(store);
        *state.profile.lock().unwrap() = kid;
        state
    }

    /// Anyone but a kids profile sees everything, and nothing is asked.
    #[tokio::test]
    async fn only_a_kids_profile_is_filtered() {
        let state = AppState::for_tests(Store::open_in_memory().unwrap());
        assert_eq!(state.kids_allowed(&[title("movie", "tt1")]).await, None);
        assert_eq!(
            state.kids_status(),
            KidsStatus {
                kids: false,
                blocked: None
            }
        );
        let kept = state.kids_keep(vec![1, 2], |_| title("movie", "tt1")).await;
        assert_eq!(kept, [1, 2]);
    }

    /// Without TMDB a kids profile sees nothing, and is told why.
    #[tokio::test]
    async fn without_tmdb_a_kids_profile_sees_nothing() {
        let state = kid_state();
        assert_eq!(state.kids_status().blocked, Some("no_tmdb"));
        assert_eq!(
            state
                .kids_allowed(&[title("movie", "tt1"), title("series", "tt2")])
                .await,
            Some(vec![false, false])
        );
        assert_eq!(
            state.check_kids_title("movie", "tt1").await,
            Err("kids_blocked".into())
        );
    }

    /// Known ratings decide without the network; an episode is judged by its series.
    #[tokio::test]
    async fn cached_ratings_decide_in_the_app_languages_country() {
        let mut state = kid_state();
        state.tmdb = Tmdb::new(state.client.http().clone(), "token")
            .map(|t| t.with_base("http://127.0.0.1:9"));
        {
            let st = state.store.lock().unwrap();
            st.set_setting(keys::LANGUAGE, "pt-BR").unwrap();
            st.cache_put("tmdbid|series|tt2", "22").unwrap();
            let rated = |pairs: &[(&str, &str)]| {
                let mut r = Ratings::default();
                for (c, v) in pairs {
                    r.0.entry((*c).into()).or_default().push((*v).into());
                }
                serde_json::to_string(&r).unwrap()
            };
            st.cache_put("ratings|movie|11", &rated(&[("BR", "L")]))
                .unwrap();
            st.cache_put("ratings|tv|22", &rated(&[("BR", "16")]))
                .unwrap();
        }
        let items = [
            TitleRef {
                tmdb_id: Some("11".into()),
                ..title("movie", "tt1")
            },
            title("series", "tt2:1:3"),
            title("channel", "x"),
        ];
        assert_eq!(
            state.kids_allowed(&items).await,
            Some(vec![true, false, false])
        );
        // Off in Settings: nothing, and said so.
        state
            .store
            .lock()
            .unwrap()
            .set_setting(keys::UI, r#"{"localizedArt":false}"#)
            .unwrap();
        assert_eq!(state.kids_status().blocked, Some("off"));
        assert_eq!(state.kids_allowed(&items).await, Some(vec![false; 3]));
    }
}
