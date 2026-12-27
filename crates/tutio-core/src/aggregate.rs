//! Fan-out helpers that query many addons at once without letting a slow or broken
//! addon hold up the others.

use std::pin::pin;
use std::time::Duration;

use futures::stream::{FuturesUnordered, Stream as FutStream};
use futures::{FutureExt, StreamExt};
use serde::Serialize;

use crate::addon::{Addon, AddonClient, Resource};
use crate::error::{Error, Result};
use crate::types::{ManifestCatalog, Meta, MetaPreview, Stream};

/// One addon's answer, tagged so the UI can show results as they arrive.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonResult<T> {
    pub addon_name: String,
    /// Transport URL: identifies the addon for the source history (and stays on this device).
    pub addon_url: String,
    #[serde(flatten)]
    pub outcome: Outcome<T>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum Outcome<T> {
    Ok { data: T },
    Err { message: String },
}

impl<T> AddonResult<T> {
    pub(crate) fn new(addon: &Addon, result: Result<T>) -> Self {
        Self {
            addon_name: addon.manifest.name.clone(),
            addon_url: addon.transport_url.clone(),
            outcome: match result {
                Ok(data) => Outcome::Ok { data },
                Err(e) => Outcome::Err {
                    message: redact(&e.to_string(), &addon.transport_url),
                },
            },
        }
    }
}

/// Addon URLs often embed a personal key (debrid tokens, account configs). Errors are shown in
/// the UI and logs, so the addon's base URL is replaced by a placeholder.
fn redact(message: &str, transport_url: &str) -> String {
    let base = transport_url.trim_end_matches("manifest.json");
    if base.len() > 8 {
        message.replace(base, "<addon>/")
    } else {
        message.to_owned()
    }
}

/// A catalog that can be shown as a row on the home board.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRef {
    pub transport_url: String,
    pub addon_name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub name: String,
}

impl CatalogRef {
    /// Named by the catalog, or by its id when it has no name.
    fn new(addon: &Addon, catalog: &ManifestCatalog) -> Self {
        Self {
            transport_url: addon.transport_url.clone(),
            addon_name: addon.manifest.name.clone(),
            kind: catalog.kind.clone(),
            id: catalog.id.clone(),
            name: catalog.name.clone().unwrap_or_else(|| catalog.id.clone()),
        }
    }
}

/// A catalog the Explore page can browse: optionally filtered by genre (or year) and paged.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverCatalog {
    pub transport_url: String,
    pub addon_name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub name: String,
    /// Values the addon accepts for `genre` (genres, or years for "New" catalogs).
    pub genres: Vec<String>,
    /// The catalog only answers with a genre picked (e.g. Cinemeta's "New" by year).
    pub genre_required: bool,
    /// The catalog accepts `skip`, so the page can keep loading as the person scrolls.
    pub paged: bool,
}

/// Every catalog the Explore page can show: browsable ones plus those whose only required
/// extra is `genre`. Catalogs that need ids or a search query are left out.
pub fn discover_catalogs(addons: &[Addon]) -> Vec<DiscoverCatalog> {
    addons
        .iter()
        .flat_map(|a| {
            a.manifest.catalogs.iter().filter_map(move |c| {
                let required: Vec<&str> = c
                    .extra
                    .iter()
                    .filter(|e| e.is_required)
                    .map(|e| e.name.as_str())
                    .chain(c.extra_required.iter().map(String::as_str))
                    .collect();
                if required.iter().any(|r| *r != "genre") {
                    return None;
                }
                let genres = c
                    .extra
                    .iter()
                    .find(|e| e.name == "genre")
                    .and_then(|e| e.options.clone())
                    .unwrap_or_default();
                let genre_required = !required.is_empty();
                if genre_required && genres.is_empty() {
                    return None;
                }
                Some(DiscoverCatalog {
                    transport_url: a.transport_url.clone(),
                    addon_name: a.manifest.name.clone(),
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    name: c.name.clone().unwrap_or_else(|| c.id.clone()),
                    genres,
                    genre_required,
                    paged: c.supports_extra("skip"),
                })
            })
        })
        .collect()
}

/// Every catalog that needs no extra parameters, in addon order.
pub fn board_catalogs(addons: &[Addon]) -> Vec<CatalogRef> {
    addons
        .iter()
        .flat_map(|a| {
            a.manifest
                .catalogs
                .iter()
                .filter(|c| c.is_browsable())
                .map(move |c| CatalogRef::new(a, c))
        })
        .collect()
}

/// How long a list kept for `age` seconds waits for the fresh one before it is shown. Home paints
/// from what the device keeps, and a list a day or two old does no harm; after more days away it
/// would be another week's Top 10, so the add-on gets a moment first.
pub fn catalog_wait(age: i64) -> Duration {
    if age > 3 * 86_400 {
        Duration::from_secs(2)
    } else {
        Duration::ZERO
    }
}

/// Streams from every addon that supports the item, yielded in completion order.
pub fn streams_from_all<'a>(
    client: &'a AddonClient,
    addons: &'a [Addon],
    kind: &'a str,
    id: &'a str,
) -> impl FutStream<Item = AddonResult<Vec<Stream>>> + 'a {
    addons
        .iter()
        .filter(move |a| a.supports(Resource::Stream, kind, id))
        .map(move |a| async move { AddonResult::new(a, client.streams(a, kind, id).await) })
        .collect::<FuturesUnordered<_>>()
}

/// Full metadata from the first addon (in user order) that can provide it.
///
/// Every addon is asked at once, so add-ons that are down (free hosting asleep) cost one
/// timeout instead of one each. The answer still follows the person's order: an addon's
/// metadata is used once every addon above it has failed. One that hung over a page moments ago
/// is waited for only a little when another has the title ([`AddonClient::hung_on_a_page`]).
///
/// A series without episodes can't be watched: such a page gives way to the next add-on's, and
/// is used when none has them.
pub async fn first_meta(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
) -> Result<Meta> {
    let asked: Vec<&Addon> = (addons.iter())
        .filter(|a| a.supports(Resource::Meta, kind, id))
        .collect();
    let hung: Vec<bool> = asked.iter().map(|a| client.hung_on_a_page(a)).collect();
    let mut pending = (asked.iter().enumerate())
        .map(|(i, a)| async move { (i, client.meta(a, kind, id).await) })
        .collect::<FuturesUnordered<_>>();
    let mut answers: Vec<Option<Result<Meta>>> = asked.iter().map(|_| None).collect();
    let whole = |meta: &Meta| kind != "series" || !meta.videos.is_empty();
    let mut grace = pin!(crate::rt::sleep(client.page_grace()).fuse());
    let mut late = false;
    loop {
        futures::select! {
            answer = pending.next() => {
                let Some((i, result)) = answer else { break };
                if let Err(e) = &result {
                    tracing::warn!(addon = %asked[i].manifest.id, error = %e, "meta request failed");
                }
                answers[i] = Some(result);
            }
            () = grace => late = true,
        }
        // In order: up to the first addon still worth waiting for.
        let settled = (answers.iter().zip(&hung))
            .take_while(|(answer, hung)| answer.is_some() || (late && **hung))
            .position(|(answer, _)| matches!(answer, Some(Ok(meta)) if whole(meta)));
        if let Some(answer) = settled.and_then(|i| answers[i].take()) {
            return answer;
        }
    }
    let mut last_err = None;
    for answer in answers.into_iter().flatten() {
        match answer {
            Ok(meta) => return Ok(meta),
            // One that didn't answer may still have it: that is what is told.
            Err(e) if last_err.is_some() && e.is_no_details() => {}
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| Error::no_details(id)))
}

/// How long one catalog gets to answer a search before its row shows as failed (less right after
/// it hung: [`AddonClient::catalog_within`]).
const SEARCH_LIMIT: Duration = Duration::from_secs(4);

/// Search every catalog that supports the `search` extra, in parallel.
pub async fn search(
    client: &AddonClient,
    addons: &[Addon],
    query: &str,
) -> Vec<(CatalogRef, AddonResult<Vec<MetaPreview>>)> {
    let jobs = addons.iter().flat_map(|a| {
        a.manifest
            .catalogs
            .iter()
            .filter(|c| c.supports_extra("search"))
            .map(move |c| async move {
                let r = client
                    .catalog_within(a, &c.kind, &c.id, &[("search", query)], SEARCH_LIMIT)
                    .await
                    .map(unique);
                (CatalogRef::new(a, c), AddonResult::new(a, r))
            })
    });
    futures::future::join_all(jobs).await
}

/// Some add-ons list a title twice; a row shows each once.
fn unique(mut metas: Vec<MetaPreview>) -> Vec<MetaPreview> {
    let mut seen = std::collections::HashSet::new();
    metas.retain(|m| seen.insert(m.id.clone()));
    metas
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn meta_addon(name: &str, answer: ResponseTemplate) -> (MockServer, Addon) {
        let s = MockServer::start().await;
        let manifest = serde_json::json!({
            "id": name, "name": name, "types": ["movie", "series"], "resources": ["meta"]
        });
        Mock::given(method("GET"))
            .and(path("/manifest.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(manifest))
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("^/meta/(movie|series)/"))
            .respond_with(answer)
            .mount(&s)
            .await;
        let addon = AddonClient::default().install(&s.uri()).await.unwrap();
        (s, addon)
    }

    fn meta_from(name: &str) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(
            serde_json::json!({"meta": {"id": "tt1", "type": "movie", "name": name}}),
        )
    }

    #[tokio::test]
    async fn meta_follows_the_order_but_waits_for_no_one_who_failed() {
        let delay = std::time::Duration::from_secs(1);
        // Down (slow error), then a slow good answer, then a fast one.
        let (_a, down) = meta_addon("down", ResponseTemplate::new(503).set_delay(delay)).await;
        let (_b, slow) = meta_addon("slow", meta_from("Slow").set_delay(delay)).await;
        let (_c, fast) = meta_addon("fast", meta_from("Fast")).await;
        let client = AddonClient::default();
        let started = std::time::Instant::now();
        let got = first_meta(&client, &[down, slow, fast], "movie", "tt1")
            .await
            .unwrap();
        // The second addon wins over the faster third, and the two waits overlap.
        assert_eq!(got.preview.name, "Slow");
        // One after the other they would take two delays.
        assert!(
            started.elapsed() < delay * 19 / 10,
            "{:?}",
            started.elapsed()
        );
    }

    /// An add-on asleep above one that answers holds up the first title, not every one after it.
    /// Back in time, it is waited for again: the order decides, not the speed.
    #[tokio::test]
    async fn an_addon_that_hung_holds_up_only_the_first_title() {
        let limit = Duration::from_millis(1200);
        let client = AddonClient::new(limit);
        let (asleep, above) = meta_addon("above", meta_from("Above").set_delay(limit * 2)).await;
        let (_b, below) = meta_addon("below", meta_from("Below")).await;
        let addons = [above.clone(), below];
        let open = async || {
            let since = std::time::Instant::now();
            let meta = first_meta(&client, &addons, "movie", "tt1").await.unwrap();
            (meta.preview.name, since.elapsed())
        };
        let (name, took) = open().await;
        assert_eq!(name, "Below");
        assert!(took >= limit, "{took:?}");
        for _ in 0..2 {
            let (name, took) = open().await;
            assert_eq!(name, "Below");
            assert!(took >= limit / 4 && took < limit * 3 / 4, "{took:?}");
        }
        // Alone, it still has all of its time.
        let since = std::time::Instant::now();
        let alone = first_meta(&client, std::slice::from_ref(&above), "movie", "tt1").await;
        assert!(alone.is_err() && since.elapsed() >= limit);

        let answers = |delay: Duration| {
            Mock::given(path_regex("^/meta/")).respond_with(meta_from("Above").set_delay(delay))
        };
        asleep.reset().await;
        answers(Duration::ZERO).mount(&asleep).await;
        assert_eq!(open().await.0, "Above");
        asleep.reset().await;
        answers(limit / 2).mount(&asleep).await;
        assert_eq!(open().await.0, "Above", "slow, but it answers");
    }

    #[tokio::test]
    async fn meta_reports_the_failure_when_every_addon_fails() {
        let (_a, down) = meta_addon("down", ResponseTemplate::new(500)).await;
        let client = AddonClient::default();
        let failed = |addons: Vec<Addon>| {
            let client = client.clone();
            async move {
                let e = first_meta(&client, &addons, "movie", "tt1").await;
                e.unwrap_err().to_string()
            }
        };
        assert!(failed(vec![down]).await.starts_with("bad_answer: HTTP 500"));
        assert_eq!(failed(Vec::new()).await, "no_details: tt1");
    }

    /// An add-on that answered that it doesn't have the title isn't a connection to check.
    #[tokio::test]
    async fn a_title_no_addon_has_is_no_connection_problem() {
        let says = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
        let failed = |addons: Vec<Addon>| async move {
            let e = first_meta(&AddonClient::default(), &addons, "movie", "tt1").await;
            e.unwrap_err().to_string()
        };
        let (_down, down) = meta_addon("down", ResponseTemplate::new(500)).await;
        for answer in [
            ResponseTemplate::new(404),
            says(serde_json::json!({ "meta": null })),
            says(serde_json::json!({ "meta": {} })),
            says(serde_json::json!({})),
            // Cinemeta's, for a film it doesn't know.
            says(serde_json::json!({ "meta": {
                "id": "tt1", "type": "movie", "behaviorHints": { "hasScheduledVideos": false }
            } })),
        ] {
            let (_without, without) = meta_addon("without", answer).await;
            assert_eq!(failed(vec![without.clone()]).await, "no_details: tt1");
            // One that is down may have it, whichever comes first.
            for both in [[&without, &down], [&down, &without]] {
                let e = failed(both.map(Addon::clone).to_vec()).await;
                assert!(e.starts_with("bad_answer: HTTP 500"), "{e}");
            }
        }
        // A page that is there and can't be read is the add-on's trouble.
        let (_odd, odd) = meta_addon("odd", says(serde_json::json!({ "meta": "soon" }))).await;
        assert!(failed(vec![odd]).await.starts_with("bad_answer"));
    }

    /// An add-on that doesn't have the title leaves it to the one after it.
    #[tokio::test]
    async fn an_addon_without_the_title_gives_way_to_the_next() {
        let nothing = serde_json::json!({ "meta": { "id": "tt1", "type": "movie" } });
        let nothing = ResponseTemplate::new(200).set_body_json(nothing);
        let (_a, without) = meta_addon("without", nothing).await;
        let (_b, with) = meta_addon("with", meta_from("One")).await;
        let got = first_meta(&AddonClient::default(), &[without, with], "movie", "tt1").await;
        assert_eq!(got.unwrap().preview.name, "One");
    }

    /// A series can't be watched from a page without episodes (an add-on whose own source of them
    /// failed answers that): the next add-on's is used, and that one only when nobody has them.
    #[tokio::test]
    async fn a_series_page_without_episodes_gives_way_to_one_that_has_them() {
        let page = |name: &str, videos: serde_json::Value| {
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "meta": {
                "id": "tt1", "type": "series", "name": name, "videos": videos
            } }))
        };
        let one = serde_json::json!([{ "id": "tt1:1:1", "season": 1, "episode": 1 }]);
        let (_a, none) = meta_addon("none", page("None", serde_json::json!([]))).await;
        let (_b, less) = meta_addon("less", page("Less", serde_json::Value::Null)).await;
        let (_c, has) = meta_addon("has", page("Has", one)).await;
        let (_d, down) = meta_addon("down", ResponseTemplate::new(500)).await;
        let client = AddonClient::default();
        for (addons, kind, name) in [
            (vec![&none, &has], "series", "Has"),
            (vec![&down, &none, &has], "series", "Has"),
            (vec![&none, &less], "series", "None"),
            (vec![&none, &down], "series", "None"),
            (vec![&down, &less, &none], "series", "Less"),
            // A film has none to miss.
            (vec![&none, &has], "movie", "None"),
        ] {
            let addons: Vec<Addon> = addons.into_iter().cloned().collect();
            let got = first_meta(&client, &addons, kind, "tt1").await.unwrap();
            assert_eq!(got.preview.name, name, "{kind}");
        }
    }

    /// Some add-ons answer with their own id for a title asked by its IMDb one. The library, the
    /// seen marks and the sources go by the id asked for: two ids made one title two. The other
    /// way round the IMDb id stays: few add-ons have sources for `tmdb:7`.
    #[tokio::test]
    async fn a_title_keeps_the_id_it_was_asked_by() {
        for (asked, answered, kept) in [
            ("tt1", "tmdb:7", "tt1"),
            ("tt1", "tt2", "tt1"),
            ("kitsu:3", "mal:4", "kitsu:3"),
            ("tmdb:7", "tt1", "tt1"),
        ] {
            let answer = ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "meta": {"id": answered, "type": "movie", "name": "One"}
            }));
            let (_a, other) = meta_addon("other", answer).await;
            let got = first_meta(&AddonClient::default(), &[other], "movie", asked)
                .await
                .unwrap();
            assert_eq!(got.preview.id, kept, "{asked} answered as {answered}");
        }
    }

    /// TMDB's add-on keeps `tmdb:7` on a film's page and names the IMDb id as the video to play
    /// (`behaviorHints.defaultVideoId`): by the other one, most add-ons have no sources for it.
    #[tokio::test]
    async fn a_film_goes_by_the_imdb_id_its_page_says_to_play() {
        let episodes = r#"[{ "id": "tt1:1:1", "season": 1, "episode": 1 }]"#;
        for (asked, answered, videos, hint, kept) in [
            ("tmdb:7", "tmdb:7", "[]", r#""tt1""#, "tt1"),
            ("tt1", "tmdb:7", "[]", r#""tt2""#, "tt1"),
            ("tmdb:7", "tt1", "[]", r#""tt2""#, "tt1"),
            ("tmdb:7", "tmdb:7", "[]", r#""tmdb:7""#, "tmdb:7"),
            ("tmdb:7", "tmdb:7", "[]", r#""tt1:1:1""#, "tmdb:7"),
            ("tmdb:7", "tmdb:7", "[]", "null", "tmdb:7"),
            ("tmdb:7", "tmdb:7", "[]", r#"{ "id": "tt1" }"#, "tmdb:7"),
            // Its episodes are what is played.
            ("tmdb:7", "tmdb:7", episodes, r#""tt1""#, "tmdb:7"),
        ] {
            let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
            let answer = ResponseTemplate::new(200).set_body_json(serde_json::json!({ "meta": {
                "id": answered, "type": "movie", "name": "One", "videos": json(videos),
                "behaviorHints": { "defaultVideoId": json(hint) }
            } }));
            let (_a, tmdb) = meta_addon("tmdb", answer).await;
            let got = first_meta(&AddonClient::default(), &[tmdb], "movie", asked).await;
            let got = got.unwrap().preview.id;
            assert_eq!(got, kept, "{asked} answered as {answered} to play {hint}");
        }
    }

    #[test]
    fn rows_show_each_title_once() {
        let m = |id: &str| MetaPreview {
            id: id.into(),
            kind: "movie".into(),
            name: id.into(),
            poster: None,
            poster_shape: None,
            background: None,
            logo: None,
            description: None,
            release_info: None,
            imdb_rating: None,
            genres: Vec::new(),
            moviedb_id: None,
        };
        let ids: Vec<_> = unique(vec![m("a"), m("b"), m("a")])
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(ids, ["a", "b"]);
    }

    fn addon_with(url: &str, name: &str, catalogs: serde_json::Value) -> Addon {
        Addon {
            transport_url: url.into(),
            manifest: serde_json::from_value(serde_json::json!({
                "id": name, "name": name, "types": ["movie"], "catalogs": catalogs
            }))
            .unwrap(),
            enabled: true,
        }
    }

    /// The home board shows every catalog that needs nothing extra, add-on by add-on in the
    /// person's order, named by the catalog (or its id when it has no name).
    #[test]
    fn the_board_lists_catalogs_that_need_nothing_in_addon_order() {
        let a = addon_with(
            "https://a/manifest.json",
            "A",
            serde_json::json!([
                {"type": "movie", "id": "top", "name": "Popular"},
                {"type": "series", "id": "search", "extra": [{"name": "search", "isRequired": true}]},
                {"type": "movie", "id": "byyear", "extraRequired": ["genre"]},
                {"type": "movie", "id": "paged", "extra": [{"name": "skip"}]}
            ]),
        );
        let b = addon_with(
            "https://b/manifest.json",
            "B",
            serde_json::json!([{"type": "series", "id": "new"}]),
        );
        let rows: Vec<_> = board_catalogs(&[a, b])
            .into_iter()
            .map(|c| (c.addon_name, c.kind, c.id, c.name))
            .collect();
        let row = |a: &str, k: &str, i: &str, n: &str| {
            (a.to_string(), k.to_string(), i.to_string(), n.to_string())
        };
        assert_eq!(
            rows,
            [
                row("A", "movie", "top", "Popular"),
                row("A", "movie", "paged", "paged"),
                row("B", "series", "new", "new"),
            ]
        );
    }

    /// Whoever opens the app most days never waits; after a longer time away the lists get a
    /// moment to be today's.
    #[test]
    fn only_a_list_from_days_ago_waits_for_the_fresh_one() {
        let hour = 3600;
        for age in [-5, 0, hour, 24 * hour, 72 * hour] {
            assert_eq!(catalog_wait(age), Duration::ZERO, "{age}");
        }
        for age in [72 * hour + 1, 30 * 24 * hour] {
            assert_eq!(catalog_wait(age), Duration::from_secs(2), "{age}");
        }
    }

    /// A search asks every catalog that takes `search`, each as its own row: named by the
    /// catalog (or its id), repeats dropped, a failing catalog reported in its row.
    #[tokio::test]
    async fn search_gives_a_row_per_catalog_that_takes_a_query() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/catalog/movie/top/search=matrix.json"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"metas": [
                    {"id": "tt1", "type": "movie", "name": "The Matrix"},
                    {"id": "tt1", "type": "movie", "name": "The Matrix"},
                    {"id": "tt2", "type": "movie", "name": "Reloaded"}
                ]})),
            )
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path("/catalog/series/shows/search=matrix.json"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&s)
            .await;
        let url = format!("{}/manifest.json", s.uri());
        let a = addon_with(
            &url,
            "A",
            serde_json::json!([
                {"type": "movie", "id": "top", "name": "Popular", "extra": [{"name": "search"}]},
                {"type": "series", "id": "shows", "extraSupported": ["search"]},
                {"type": "movie", "id": "browse-only"}
            ]),
        );
        let rows = search(&AddonClient::default(), &[a], "matrix").await;
        assert_eq!(rows.len(), 2);
        let (catalog, result) = &rows[0];
        assert_eq!(
            *catalog,
            CatalogRef {
                transport_url: url.clone(),
                addon_name: "A".into(),
                kind: "movie".into(),
                id: "top".into(),
                name: "Popular".into(),
            }
        );
        match &result.outcome {
            Outcome::Ok { data } => {
                let ids: Vec<_> = data.iter().map(|m| m.id.as_str()).collect();
                assert_eq!(ids, ["tt1", "tt2"]);
            }
            Outcome::Err { message } => panic!("unexpected error: {message}"),
        }
        let (catalog, result) = &rows[1];
        assert_eq!(
            (catalog.kind.as_str(), catalog.id.as_str(), &*catalog.name),
            ("series", "shows", "shows")
        );
        assert!(matches!(result.outcome, Outcome::Err { .. }));
    }

    /// Explore takes browsable catalogs and those whose only requirement is a genre it can
    /// offer; anything that needs an id or a query stays out.
    #[test]
    fn explore_takes_catalogs_that_need_at_most_a_genre() {
        let a = addon_with(
            "https://a/manifest.json",
            "A",
            serde_json::json!([
                {"type": "movie", "id": "top", "name": "Popular",
                 "extra": [{"name": "genre", "options": ["Action", "Drama"]}, {"name": "skip"}]},
                {"type": "movie", "id": "year", "name": "New",
                 "extra": [{"name": "genre", "isRequired": true, "options": ["2026", "2025"]}]},
                {"type": "movie", "id": "nogenres", "extraRequired": ["genre"]},
                {"type": "movie", "id": "search", "extra": [{"name": "search", "isRequired": true}]},
                {"type": "movie", "id": "plain"},
                {"type": "series", "id": "calendar", "extraRequired": ["calendarVideosIds"]},
                {"type": "movie", "id": "skipreq", "extra": [{"name": "skip", "isRequired": true}]},
                // Offers genres, but also needs ids: still out.
                {"type": "series", "id": "lastvideos", "extra": [{"name": "genre", "options": ["Drama"]},
                 {"name": "lastVideosIds", "isRequired": true}]}
            ]),
        );
        let got = discover_catalogs(&[a]);
        let ids: Vec<_> = got.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["top", "year", "plain"]);
        let top = &got[0];
        assert_eq!(top.genres, ["Action", "Drama"]);
        assert!(!top.genre_required && top.paged);
        let year = &got[1];
        assert!(year.genre_required && !year.paged);
        assert_eq!(year.name, "New");
        let plain = &got[2];
        assert!(plain.genres.is_empty() && !plain.genre_required && !plain.paged);
        assert_eq!(plain.name, "plain");
        assert_eq!(
            serde_json::to_value(plain).unwrap(),
            serde_json::json!({"transportUrl": "https://a/manifest.json", "addonName": "A",
                "type": "movie", "id": "plain", "name": "plain", "genres": [],
                "genreRequired": false, "paged": false})
        );
    }

    /// The shape the UI reads (`AddonResult` in packages/ui/src/lib/types.ts), and the
    /// add-on's own address taken out of error messages.
    #[test]
    fn addon_results_have_the_shape_the_ui_reads() {
        let a = addon_with(
            "https://addon.example/KEY123/manifest.json",
            "A",
            serde_json::json!([]),
        );
        let ok = AddonResult::new(&a, Ok(vec![1, 2]));
        assert_eq!(
            serde_json::to_value(&ok).unwrap(),
            serde_json::json!({"addonName": "A",
                "addonUrl": "https://addon.example/KEY123/manifest.json",
                "status": "ok", "data": [1, 2]})
        );
        let err: AddonResult<Vec<i32>> = AddonResult::new(
            &a,
            Err(Error::Invalid(
                "could not read https://addon.example/KEY123/stream/movie/tt1.json".into(),
            )),
        );
        assert_eq!(
            serde_json::to_value(&err).unwrap(),
            serde_json::json!({"addonName": "A",
                "addonUrl": "https://addon.example/KEY123/manifest.json",
                "status": "err", "message": "could not read <addon>/stream/movie/tt1.json"})
        );
    }
}
