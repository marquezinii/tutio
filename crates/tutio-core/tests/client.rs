use futures::StreamExt;
use tutio_core::aggregate::{Outcome, board_catalogs, first_meta, streams_from_all};
use tutio_core::{AddonClient, Error};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MANIFEST: &str = r#"{
  "id": "test.addon", "version": "1.0.0", "name": "Test",
  "types": ["movie", "series"], "idPrefixes": ["tt"],
  "resources": ["catalog", "meta", "stream"],
  "catalogs": [
    {"type": "movie", "id": "top", "name": "Popular", "extra": [{"name": "search"}]},
    {"type": "movie", "id": "by-genre", "extra": [{"name": "genre", "isRequired": true}]}
  ]
}"#;

async fn server() -> MockServer {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MANIFEST, "application/json"))
        .mount(&s)
        .await;
    s
}

#[tokio::test]
async fn installs_and_reads_catalog_meta_and_streams() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/catalog/movie/top.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"metas":[{"id":"tt1","type":"movie","name":"One"}]}"#,
            "application/json",
        ))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/meta/movie/tt1.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"meta":{"id":"tt1","type":"movie","name":"One","runtime":"120 min"}}"#,
            "application/json",
        ))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/stream/movie/tt1.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"streams":[{"url":"https://cdn/1.mkv","name":"1080p"}]}"#,
            "application/json",
        ))
        .mount(&s)
        .await;

    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    assert_eq!(addon.manifest.id, "test.addon");

    let board = board_catalogs(std::slice::from_ref(&addon));
    assert_eq!(
        board.len(),
        1,
        "catalogs with required extras are not browsable"
    );

    let metas = client.catalog(&addon, "movie", "top", &[]).await.unwrap();
    assert_eq!(metas[0].name, "One");

    let addons = vec![addon];
    let meta = first_meta(&client, &addons, "movie", "tt1").await.unwrap();
    assert_eq!(meta.runtime.as_deref(), Some("120 min"));

    let results: Vec<_> = streams_from_all(&client, &addons, "movie", "tt1")
        .collect()
        .await;
    assert_eq!(results.len(), 1);
    match &results[0].outcome {
        Outcome::Ok { data } => assert_eq!(data[0].name.as_deref(), Some("1080p")),
        Outcome::Err { message } => panic!("unexpected error: {message}"),
    }

    // Items outside the addon's idPrefixes are never requested.
    let none: Vec<_> = streams_from_all(&client, &addons, "movie", "kitsu:1")
        .collect()
        .await;
    assert!(none.is_empty());
}

#[tokio::test]
async fn reports_http_errors_without_panicking() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/stream/movie/tt9.json"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let err = client.streams(&addon, "movie", "tt9").await.unwrap_err();
    assert!(matches!(err, Error::Status(_, 500)));
}

// An add-on is a stranger's server: an answer far larger than any catalog is refused before it
// is read whole (the app aborts on a failed allocation).
#[tokio::test]
async fn an_oversized_answer_is_refused() {
    let s = server().await;
    let huge = format!(r#"{{"metas":[],"pad":"{}"}}"#, "x".repeat(17 * 1024 * 1024));
    Mock::given(method("GET"))
        .and(path("/catalog/movie/top.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(huge, "application/json"))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let err = client
        .catalog(&addon, "movie", "top", &[])
        .await
        .unwrap_err();
    assert!(matches!(err, Error::TooLarge(_)), "{err}");
}

#[tokio::test]
async fn a_normal_answer_still_loads() {
    let s = server().await;
    let metas: Vec<String> = (0..4000)
        .map(|i| {
            format!(
                r#"{{"id":"tt{i}","type":"movie","name":"{}"}}"#,
                "n".repeat(200)
            )
        })
        .collect();
    let body = format!(r#"{{"metas":[{}]}}"#, metas.join(","));
    assert!(body.len() > 512 * 1024);
    Mock::given(method("GET"))
        .and(path("/catalog/movie/top.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let got = client.catalog(&addon, "movie", "top", &[]).await.unwrap();
    assert_eq!(got.len(), 4000);
}

// Anime add-ons repeat episode ids; a title page lists each episode once (first copy kept).
#[tokio::test]
async fn repeated_episodes_are_listed_once() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/meta/series/tt5.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"meta":{"id":"tt5","type":"series","name":"Five","videos":[
                {"id":"tt5:1:1","title":"First"},{"id":"tt5:1:2","title":"Second"},
                {"id":"tt5:1:1","title":"Copy"}]}}"#,
            "application/json",
        ))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let meta = client.meta(&addon, "series", "tt5").await.unwrap();
    let got: Vec<_> = meta
        .videos
        .iter()
        .map(|v| (v.id.as_str(), v.title.as_deref()))
        .collect();
    assert_eq!(
        got,
        [("tt5:1:1", Some("First")), ("tt5:1:2", Some("Second"))]
    );
}

// Catalog pages keep repeats: the next page's `skip` is the number of items the add-on sent.
#[tokio::test]
async fn catalog_pages_keep_repeats_for_paging() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/catalog/movie/top.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"metas":[{"id":"tt1","type":"movie","name":"One"},{"id":"tt1","type":"movie","name":"One"}]}"#,
            "application/json",
        ))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    assert_eq!(
        client
            .catalog(&addon, "movie", "top", &[])
            .await
            .unwrap()
            .len(),
        2
    );
}

// A configured add-on's query (`?key=`) goes with every request, and its key never shows in
// the error text.
#[tokio::test]
async fn a_configured_addon_sends_its_key_and_hides_it_in_errors() {
    use wiremock::matchers::query_param;
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/cfg/manifest.json"))
        .and(query_param("key", "SECRET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MANIFEST, "application/json"))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/cfg/stream/movie/tt1.json"))
        .and(query_param("key", "SECRET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client
        .install(&format!("{}/cfg?key=SECRET", s.uri()))
        .await
        .unwrap();
    assert_eq!(
        addon.transport_url,
        format!("{}/cfg/manifest.json?key=SECRET", s.uri())
    );
    let err = client.streams(&addon, "movie", "tt1").await.unwrap_err();
    assert!(matches!(err, Error::Status(_, 403)), "{err}");
    let text = err.to_string();
    assert!(!text.contains("SECRET") && !text.contains("/cfg"), "{text}");
}

// An answer that isn't the expected JSON is a parse error, not a panic or an empty list.
#[tokio::test]
async fn an_answer_that_is_not_json_is_a_parse_error() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/stream/movie/tt2.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("<html>busy</html>", "text/html"))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/stream/movie/tt3.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("{}", "application/json"))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let err = client.streams(&addon, "movie", "tt2").await.unwrap_err();
    assert!(matches!(err, Error::Parse(..)), "{err}");
    // Current behaviour: an object without `streams` is read as no streams.
    assert!(
        client
            .streams(&addon, "movie", "tt3")
            .await
            .unwrap()
            .is_empty()
    );
}

// Installing checks the manifest: a missing one or a page that isn't one is refused.
#[tokio::test]
async fn installing_something_that_is_not_an_addon_fails() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(r#"{"hello":1}"#, "application/json"))
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let missing = client.install(&format!("{}/none", s.uri())).await;
    assert!(matches!(missing, Err(Error::Status(_, 404))), "{missing:?}");
    let not_manifest = client.install(&format!("{}/page", s.uri())).await;
    assert!(
        matches!(not_manifest, Err(Error::Parse(..))),
        "{not_manifest:?}"
    );
    assert!(matches!(
        client.install("file:///C:/addon/manifest.json").await,
        Err(Error::InvalidUrl(_))
    ));
}

// A slow catalog in a search gives up after its own limit, with the add-on named by host only.
#[tokio::test]
async fn a_slow_catalog_gives_up_after_its_limit() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/catalog/movie/top.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"metas":[]}"#, "application/json")
                .set_delay(std::time::Duration::from_secs(2)),
        )
        .mount(&s)
        .await;
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let err = client
        .catalog_within(
            &addon,
            "movie",
            "top",
            &[],
            std::time::Duration::from_millis(100),
        )
        .await
        .unwrap_err();
    let text = err.to_string();
    assert!(text.ends_with("took too long to answer"), "{text}");
    assert!(
        text.starts_with("request_failed: http://127.0.0.1"),
        "{text}"
    );
}

// An add-on asleep on free hosting costs a search its whole limit once, not at every letter; one
// that answers again gets its time back, and so does one asked for the same words again.
#[tokio::test]
async fn a_catalog_that_hung_holds_back_only_the_first_search() {
    use std::time::{Duration, Instant};
    const LIMIT: Duration = Duration::from_secs(2);
    let s = server().await;
    let answers = |words: &str, delay: u64, times: u64| {
        let answer = ResponseTemplate::new(200)
            .set_body_raw(r#"{"metas":[]}"#, "application/json")
            .set_delay(Duration::from_secs(delay));
        Mock::given(method("GET"))
            .and(path(format!("/catalog/movie/top/search={words}.json")))
            .respond_with(answer)
            .up_to_n_times(times)
    };
    let client = AddonClient::default();
    let addon = client.install(&s.uri()).await.unwrap();
    let ask = async |words: &str| {
        let started = Instant::now();
        let extra = [("search", words)];
        let answer = client.catalog_within(&addon, "movie", "top", &extra, LIMIT);
        (answer.await.is_ok(), started.elapsed())
    };
    // Slower than a catalog that hung is given, but within the limit.
    const SLOW: u64 = 1;
    answers("da", 9, 1).mount(&s).await;
    answers("dar", 9, 1).mount(&s).await;
    answers("dark", SLOW, 2).mount(&s).await;
    let (ok, took) = ask("da").await;
    assert!(!ok && took >= LIMIT, "{took:?}");
    let (ok, took) = ask("dar").await;
    assert!(!ok && took < LIMIT * 3 / 4, "the next letter: {took:?}");
    assert!(!ask("dark").await.0, "and the one after it");
    assert!(ask("dark").await.0, "Try again waits all of it");
    answers("darkn", SLOW, 1).mount(&s).await;
    assert!(ask("darkn").await.0, "awake: with all of its time again");
}
