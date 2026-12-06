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
