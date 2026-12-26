//! Which titles a profile has seen (R-LIB-11): the posters' check, and what "Hide what I've
//! seen" leaves out of the rows (R-LIB-12).
//!
//! A film is one mark. A series is every episode out (`episodes::all_seen`), which only its
//! title page tells: the one this device keeps. No add-on is ever asked for this, and a series
//! whose page isn't here is left out, not guessed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

use serde::Deserialize;

use crate::calendar::title_of_page_key;
use crate::clock::now;
use crate::episodes::all_seen;
use crate::error::Result;
use crate::store::Store;
use crate::tmdb::is_imdb;
use crate::types::Video;

/// Series looked at, the most recently marked first: each costs reading its title page.
const MAX_SERIES: usize = 300;
/// Pages opened from a card with another id than their own, looked at for that.
const MAX_OTHER_IDS: usize = 300;

/// What is needed of a saved title page. The rest (synopses, stills, cast) is most of it and is
/// skipped, not kept.
#[derive(Deserialize)]
struct Page {
    id: String,
    #[serde(default)]
    videos: Vec<Episode>,
}

#[derive(Deserialize)]
struct Episode {
    id: String,
    released: Option<String>,
    season: Option<u32>,
    episode: Option<u32>,
}

impl From<Episode> for Video {
    fn from(e: Episode) -> Self {
        Self {
            id: e.id,
            title: None,
            released: e.released,
            season: e.season,
            episode: e.episode,
            thumbnail: None,
            overview: None,
        }
    }
}

/// The ids of the titles `profile` has seen, as the cards may have them. The store is locked
/// only for each read, never while a page is parsed.
pub fn seen_titles(store: &Mutex<Store>, profile: i64) -> Result<Vec<String>> {
    seen_titles_at(store, profile, now())
}

fn seen_titles_at(store: &Mutex<Store>, profile: i64, now: i64) -> Result<Vec<String>> {
    let (films, series, keys) = {
        let store = store.lock().unwrap();
        let (films, series) = store.seen_by_title(profile, MAX_SERIES)?;
        if films.is_empty() && series.is_empty() {
            return Ok(Vec::new());
        }
        (films, series, store.title_page_keys()?)
    };
    // Every page kept of a title, whatever the add-ons it came from. In order: the cap below
    // always looks at the same ones.
    let mut pages: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for key in &keys {
        if let Some(id) = title_of_page_key(key) {
            pages.entry(id).or_default().push(key);
        }
    }
    // Some add-ons list a title as `tmdb:123` and answer its page with the IMDb id, which
    // everything kept about it goes by (`AddonClient::meta`): the card still has the other.
    let mut cards: HashMap<String, Vec<&str>> = HashMap::new();
    let others = pages.iter().filter(|(id, _)| !is_imdb(id));
    for (card, keys) in others.take(MAX_OTHER_IDS) {
        if let Some(page) = newest(store, keys)?
            && page.id != **card
        {
            cards.entry(page.id).or_default().push(card);
        }
    }
    let mut seen: BTreeSet<String> = films.into_iter().collect();
    for s in series {
        let others = cards.get(&s.meta_id).into_iter().flatten();
        let keys: Vec<&str> = others
            .copied()
            .chain([s.meta_id.as_str()])
            .filter_map(|id| pages.get(id))
            .flatten()
            .copied()
            .collect();
        let Some(page) = newest(store, &keys)? else {
            continue;
        };
        // Without episodes it is one video, marked by the title's own id (an anime film that
        // its add-on lists among the series).
        let all = if page.videos.is_empty() {
            s.marks.contains(&s.meta_id)
        } else {
            let videos: Vec<Video> = page.videos.into_iter().map(Video::from).collect();
            all_seen(&videos, &s.marks, now)
        };
        if all {
            seen.insert(s.meta_id);
        }
    }
    let other_ids: Vec<String> = seen
        .iter()
        .filter_map(|id| cards.get(id))
        .flatten()
        .map(|id| (*id).to_owned())
        .collect();
    seen.extend(other_ids);
    Ok(seen.into_iter().collect())
}

/// The page saved last under these keys; `None` without one, or when it can't be read.
fn newest(store: &Mutex<Store>, keys: &[&str]) -> Result<Option<Page>> {
    let mut last: Option<(String, i64)> = None;
    for key in keys {
        // Locked for this read alone: the pages of a long history take a while.
        let found = store.lock().unwrap().cache_get(key)?;
        if let Some((json, age)) = found
            && last.as_ref().is_none_or(|(_, least)| age < *least)
        {
            last = Some((json, age));
        }
    }
    Ok(last.and_then(|(json, _)| serde_json::from_str(&json).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episodes::tests::{NOW, day, meta, video};
    use crate::store::{SEEDED_PROFILE as P, SeenMark};
    use crate::types::Meta;

    fn mark(item: &str, title: &str, kind: &str) -> SeenMark {
        SeenMark {
            item_id: item.into(),
            meta_id: title.into(),
            meta_type: kind.into(),
            name: title.into(),
            marked_at: 0,
        }
    }

    /// Two episodes out and one announced.
    fn series(id: &str) -> Meta {
        let of = |n: u32, at: i64| video(&format!("{id}:1:{n}"), Some(1), n, Some(&day(at)));
        meta(id, vec![of(1, -20), of(2, -10), of(3, 5)])
    }

    /// Keeps `page` as the title page of the card `card`, as opening it does.
    fn keep(store: &Mutex<Store>, card: &str, addon: &str, page: &Meta) {
        let key = format!("meta|{}|{card}|{addon}", page.preview.kind);
        let json = serde_json::to_string(page).unwrap();
        store.lock().unwrap().cache_put(&key, &json).unwrap();
    }

    fn see(store: &Mutex<Store>, profile: i64, marks: &[SeenMark]) {
        let store = store.lock().unwrap();
        store.set_seen_marks(profile, marks, true).unwrap();
    }

    fn seen(store: &Mutex<Store>, profile: i64) -> Vec<String> {
        seen_titles_at(store, profile, NOW).unwrap()
    }

    /// A film is seen by its mark, and stops being when it is unmarked. Another profile's marks
    /// are its own.
    #[test]
    fn films_are_seen_by_their_mark() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let film = mark("tt1", "tt1", "movie");
        see(&store, P, std::slice::from_ref(&film));
        assert_eq!(seen(&store, P), ["tt1"]);
        assert!(seen(&store, P + 1).is_empty());
        store.lock().unwrap().unmark_seen(P, "tt1").unwrap();
        assert!(seen(&store, P).is_empty());
    }

    /// A series needs its page: without one here nothing is said of it, whatever is marked.
    #[test]
    fn a_series_is_seen_by_its_saved_page() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let first = mark("tt2:1:1", "tt2", "series");
        let second = mark("tt2:1:2", "tt2", "series");
        see(&store, P, &[first, second]);
        assert!(seen(&store, P).is_empty(), "no page");
        keep(&store, "tt2", "https://a", &series("tt2"));
        assert_eq!(seen(&store, P), ["tt2"]);
        store.lock().unwrap().unmark_seen(P, "tt2:1:1").unwrap();
        assert!(seen(&store, P).is_empty(), "one episode left");
    }

    /// The add-ons changed since: the page saved last knows of the new season.
    #[test]
    fn the_newest_page_decides() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        see(&store, P, &[mark("tt2:1:1", "tt2", "series")]);
        let short = meta("tt2", vec![video("tt2:1:1", Some(1), 1, Some(&day(-20)))]);
        keep(&store, "tt2", "https://a|x=1,https://b", &series("tt2"));
        let old = "UPDATE cache SET fetched_at = 5";
        store.lock().unwrap().conn.execute(old, []).unwrap();
        keep(&store, "tt2", "https://b", &short);
        assert_eq!(seen(&store, P), ["tt2"]);
        store.lock().unwrap().conn.execute(old, []).unwrap();
        keep(&store, "tt2", "https://a|x=1,https://b", &series("tt2"));
        assert!(seen(&store, P).is_empty());
    }

    /// An add-on lists a title as `tmdb:1` and answers its page with the IMDb id, which its
    /// marks go by: both ids are seen, the one on the card too.
    #[test]
    fn a_card_with_another_id_than_its_page_is_seen_too() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        see(&store, P, &[mark("tt1", "tt1", "movie")]);
        let marks = [1, 2].map(|n| mark(&format!("tt2:1:{n}"), "tt2", "series"));
        see(&store, P, &marks);
        let mut film = meta("tt1", vec![]);
        film.preview.kind = "movie".into();
        keep(&store, "tmdb:1", "https://a", &film);
        keep(&store, "tmdb:2", "https://a", &series("tt2"));
        keep(&store, "tmdb:3", "https://a", &series("tt3"));
        keep(&store, "kitsu:4", "https://a", &series("kitsu:4"));
        assert_eq!(seen(&store, P), ["tmdb:1", "tmdb:2", "tt1", "tt2"]);
    }

    /// An anime film listed as a series: its page has no episodes, so the page of the title marks
    /// the title itself.
    #[test]
    fn a_series_without_episodes_is_seen_by_its_own_mark() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        see(&store, P, &[mark("kitsu:7", "kitsu:7", "anime")]);
        assert!(
            seen(&store, P).is_empty(),
            "no page: not known to be a film"
        );
        keep(&store, "kitsu:7", "https://a", &meta("kitsu:7", vec![]));
        assert_eq!(seen(&store, P), ["kitsu:7"]);
        // With episodes, the mark on the whole says nothing of them.
        keep(&store, "kitsu:7", "https://a", &series("kitsu:7"));
        assert!(seen(&store, P).is_empty());
    }

    /// What a long history costs, printed: `cargo test -p tutio-core --release seen -- --ignored
    /// --nocapture`. Three hundred finished series of sixty episodes, as Cinemeta writes them.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_three_hundred_series_take() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        for s in 0..300 {
            let id = format!("tt{}", 1000 + s);
            let mut page = meta(&id, vec![]);
            page.videos = (0..60)
                .map(|n| {
                    let (season, episode) = (n / 10 + 1, n % 10 + 1);
                    let mut v = video(
                        &format!("{id}:{season}:{episode}"),
                        Some(season),
                        episode,
                        Some(&day(-900 + i64::from(n))),
                    );
                    v.overview = Some("Someone comes back to town. ".repeat(12));
                    v.thumbnail = Some(format!(
                        "https://episodes.example/{id}/{season}/{episode}/w780.jpg"
                    ));
                    v
                })
                .collect();
            let marks: Vec<SeenMark> = (page.videos.iter())
                .map(|v| mark(&v.id, &id, "series"))
                .collect();
            see(&store, P, &marks);
            keep(&store, &id, "https://a", &page);
        }
        let started = std::time::Instant::now();
        assert_eq!(seen(&store, P).len(), 300);
        println!("300 series: {:?}", started.elapsed());
    }

    /// A page that can't be read is no page.
    #[test]
    fn a_damaged_page_says_nothing() {
        let store = Mutex::new(Store::open_in_memory().unwrap());
        see(&store, P, &[mark("tt2:1:1", "tt2", "series")]);
        let put = |json| store.lock().unwrap().cache_put("meta|series|tt2|a", json);
        put("{").unwrap();
        assert!(seen(&store, P).is_empty());
    }
}
