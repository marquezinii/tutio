//! Search, as every app answers it: each catalog that takes a query is asked, a kids profile
//! keeps only what it may see, TMDB is asked how well known the likely titles are (when it may
//! be, for a moment at most), and [`relevance`] puts what the person most likely wants first
//! (R-DESC-4).

use std::sync::Mutex;

use serde::Serialize;

use crate::addon::{Addon, AddonClient};
use crate::aggregate::{self, AddonResult, CatalogRef, Outcome};
use crate::relevance;
use crate::store::Store;
use crate::tmdb_service::{TitleRef, TmdbService};
use crate::types::MetaPreview;

/// What one add-on's catalog answered.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRow {
    pub catalog: CatalogRef,
    pub result: AddonResult<Vec<MetaPreview>>,
}

/// A search as the screen shows it.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    /// The title that stands out: none when nothing convinces, two when a film and a series
    /// answer equally well.
    pub top: Vec<MetaPreview>,
    /// One per catalog asked, the most relevant first; no row means no add-on searches.
    pub rows: Vec<SearchRow>,
}

fn title_ref(m: &MetaPreview) -> TitleRef {
    TitleRef::new(&m.kind, &m.id, m.moviedb_id.as_deref())
}

/// Searches `addons` (in the person's order) as `profile` may see it.
pub async fn search(
    client: &AddonClient,
    addons: &[Addon],
    tmdb: &TmdbService,
    store: &Mutex<Store>,
    profile: i64,
    query: &str,
) -> SearchResults {
    let query = query.trim();
    if query.is_empty() {
        return SearchResults::default();
    }
    let answers = aggregate::search(client, addons, query).await;
    let rows = answers.into_iter().map(|(catalog, mut result)| async move {
        if let Outcome::Ok { data } = &mut result.outcome {
            // A kids profile sees only what is rated for children (R-PROF-10), so nothing
            // hidden from it can be the top result either.
            let list = std::mem::take(data);
            *data = tmdb.kids_keep(store, profile, list, title_ref).await;
        }
        SearchRow { catalog, result }
    });
    let rows = futures::future::join_all(rows).await;
    let likely = relevance::worth_asking(query, &rows);
    let asked: Vec<TitleRef> = likely.iter().map(title_ref).collect();
    let known = tmdb.renown(store, profile, &asked).await;
    let (top, rows) = relevance::arrange(query, rows, &known);
    SearchResults { top, rows }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use crate::tmdb::Tmdb;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn answers(server: &MockServer, at: &str, body: serde_json::Value) {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
    }

    /// An add-on that sends films first, as Cinemeta does.
    async fn addon() -> (MockServer, Addon) {
        let s = MockServer::start().await;
        answers(
            &s,
            "/catalog/movie/top/search=dark.json",
            serde_json::json!({"metas": [
                {"id": "tt1", "type": "movie", "name": "The Dark Knight", "releaseInfo": "2008"},
                {"id": "tt2", "type": "movie", "name": "Dark City", "releaseInfo": "1998"}
            ]}),
        )
        .await;
        answers(
            &s,
            "/catalog/series/top/search=dark.json",
            serde_json::json!({"metas": [
                {"id": "tt3", "type": "series", "name": "Dark", "releaseInfo": "2017"}
            ]}),
        )
        .await;
        let addon = serde_json::from_value(serde_json::json!({
            "transportUrl": format!("{}/manifest.json", s.uri()),
            "enabled": true,
            "manifest": {"id": "a", "name": "A", "types": ["movie", "series"], "catalogs": [
                {"type": "movie", "id": "top", "extra": [{"name": "search"}]},
                {"type": "series", "id": "top", "extra": [{"name": "search"}]}
            ]}
        }))
        .unwrap();
        (s, addon)
    }

    /// The whole path without TMDB (no token): the series that was typed is the top result and
    /// its row comes first, though the add-on sends films first.
    #[tokio::test]
    async fn the_series_typed_comes_before_other_films() {
        let (_server, addon) = addon().await;
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let tmdb = TmdbService::new(None);
        let got = search(
            &AddonClient::default(),
            &[addon],
            &tmdb,
            &store,
            1,
            " dark ",
        )
        .await;
        assert_eq!(got.top.len(), 1);
        assert_eq!(got.top[0].id, "tt3");
        let kinds: Vec<&str> = got.rows.iter().map(|r| r.catalog.kind.as_str()).collect();
        assert_eq!(kinds, ["series", "movie"]);
        // The shape the interface reads (`SearchResults` in packages/ui/src/lib/types.ts).
        let json = serde_json::to_value(&got).unwrap();
        assert_eq!(json["top"][0]["type"], "series");
        assert_eq!(json["rows"][0]["catalog"]["type"], "series");
        assert_eq!(json["rows"][0]["result"]["status"], "ok");
    }

    #[tokio::test]
    async fn an_empty_query_asks_nobody() {
        let (server, addon) = addon().await;
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let tmdb = TmdbService::new(None);
        let got = search(&AddonClient::default(), &[addon], &tmdb, &store, 1, "  ").await;
        assert!(got.top.is_empty() && got.rows.is_empty());
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    /// What a kids profile may not see is neither in its rows nor on top (R-PROF-10).
    #[tokio::test]
    async fn a_kids_profile_gets_no_top_result_it_may_not_see() {
        let (_server, addon) = addon().await;
        let store = Mutex::new(Store::open_in_memory().unwrap());
        let kid = {
            let st = store.lock().unwrap();
            let kid = st.create_profile("Kid", "#fff", None).unwrap().id;
            st.set_account_kids(kid, true).unwrap();
            st.set_setting(keys::LANGUAGE, "en").unwrap();
            // The film is rated for children, the series isn't.
            st.cache_put("tmdbid|movie|tt2", "2").unwrap();
            st.cache_put("ratings|movie|2", r#"{"US":["PG"]}"#).unwrap();
            st.cache_put("tmdbid|series|tt3", "3").unwrap();
            st.cache_put("ratings|tv|3", r#"{"US":["TV-MA"]}"#).unwrap();
            kid
        };
        // Everything else TMDB is asked fails: unknown ratings are hidden.
        let down = MockServer::start().await;
        let tmdb = Tmdb::new(reqwest::Client::new(), "token").unwrap();
        let tmdb = TmdbService::new(Some(tmdb.with_base(&down.uri())));
        let got = search(
            &AddonClient::default(),
            &[addon],
            &tmdb,
            &store,
            kid,
            "dark",
        )
        .await;
        let shown: Vec<&str> = got
            .rows
            .iter()
            .flat_map(|r| match &r.result.outcome {
                Outcome::Ok { data } => data.iter().map(|m| m.id.as_str()).collect(),
                Outcome::Err { .. } => Vec::new(),
            })
            .collect();
        assert_eq!(shown, ["tt2"]);
        assert!(got.top.iter().all(|m| m.id == "tt2"));
    }
}
