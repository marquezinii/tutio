//! Gathering links for automatic mode against real HTTP addons (local mock servers): how long
//! it waits for the slow ones.

use std::time::{Duration, Instant};

use tutio_core::autopick::{Prefs, Timing, gather, good_enough};
use tutio_core::{Addon, AddonClient};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MANIFEST: &str = r#"{
  "id": "test.addon", "version": "1.0.0", "name": "Test",
  "types": ["movie", "series"], "idPrefixes": ["tt"],
  "resources": ["stream"], "catalogs": []
}"#;

/// An addon answering `streams` (JSON) for tt1 after `delay`.
async fn addon(client: &AddonClient, streams: &str, delay: Duration) -> (MockServer, Addon) {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MANIFEST, "application/json"))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/stream/movie/tt1.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(format!(r#"{{"streams":{streams}}}"#), "application/json")
                .set_delay(delay),
        )
        .mount(&s)
        .await;
    let a = client.install(&s.uri()).await.unwrap();
    (s, a)
}

const CAM: &str = r#"[{"url":"https://cdn/cam.mp4","name":"Fast\nMovie HDCAM 1080p"}]"#;
const GOOD: &str = r#"[{"url":"https://cdn/ok.mkv","name":"Slow\nMovie 1080p WEB-DL"}]"#;

fn timing() -> Timing {
    Timing {
        grace: Duration::from_millis(200),
        grace_weak: Duration::from_millis(2500),
        limit: Duration::from_secs(5),
    }
}

/// A fast addon with only a cinema recording doesn't cut off a slower one with the real
/// thing (the window before the 2026-12-19 round did: it started at the first playable link).
#[tokio::test]
async fn a_weak_first_answer_waits_for_better() {
    let client = AddonClient::default();
    let (_a, fast) = addon(&client, CAM, Duration::ZERO).await;
    let (_b, slow) = addon(&client, GOOD, Duration::from_millis(900)).await;
    let prefs = Prefs::default();
    let found = gather(
        &client,
        &[fast.clone(), slow.clone()],
        "movie",
        "tt1",
        timing(),
        |s| good_enough(s, &prefs),
    )
    .await
    .found;
    assert_eq!(found.len(), 2, "both addons heard");
    // With the old rule (one short window after any playable link) the slow one was lost.
    let old = Timing {
        grace_weak: Duration::from_millis(200),
        ..timing()
    };
    let found = gather(&client, &[fast, slow], "movie", "tt1", old, |s| {
        good_enough(s, &prefs)
    })
    .await
    .found;
    assert_eq!(found.len(), 1);
}

/// Once a link worth playing is in, a very slow addon is not waited for.
#[tokio::test]
async fn a_good_first_answer_does_not_wait_long() {
    let client = AddonClient::default();
    let (_a, slow) = addon(&client, CAM, Duration::from_secs(4)).await;
    let (_b, fast) = addon(&client, GOOD, Duration::ZERO).await;
    let prefs = Prefs::default();
    let started = Instant::now();
    let found = gather(&client, &[slow, fast], "movie", "tt1", timing(), |s| {
        good_enough(s, &prefs)
    })
    .await
    .found;
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(found.len(), 1);
    // Reported in the person's addon order, whatever order they answered in.
    assert_eq!(found[0].position, 1);
}

#[tokio::test]
async fn answers_come_back_in_addon_order() {
    let client = AddonClient::default();
    let (_a, first) = addon(&client, GOOD, Duration::from_millis(100)).await;
    let (_b, second) = addon(&client, CAM, Duration::ZERO).await;
    let found = gather(&client, &[first, second], "movie", "tt1", timing(), |_| {
        true
    })
    .await
    .found;
    let positions: Vec<_> = found.iter().map(|f| f.position).collect();
    assert_eq!(positions, [0, 1]);
}

/// The addon cut off by the window still answers: its links come later, for the title's next
/// batch or next try, instead of being lost for as long as the gathered links are kept.
#[tokio::test]
async fn a_slow_answer_comes_late_instead_of_never() {
    let client = AddonClient::default();
    let (_a, fast) = addon(&client, GOOD, Duration::ZERO).await;
    let (_b, slow) = addon(&client, CAM, Duration::from_millis(1200)).await;
    let prefs = Prefs::default();
    let started = Instant::now();
    let gathered = gather(&client, &[fast, slow], "movie", "tt1", timing(), |s| {
        good_enough(s, &prefs)
    })
    .await;
    assert!(started.elapsed() < Duration::from_millis(1000));
    assert_eq!(gathered.found.len(), 1);
    let late = gathered.late.expect("the slow addon is still asking").await;
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].position, 1);
    // Everyone answered in time: nothing left to come.
    let (_c, quick) = addon(&client, GOOD, Duration::ZERO).await;
    let gathered = gather(&client, &[quick], "movie", "tt1", timing(), |_| true).await;
    assert!(gathered.late.is_none());
}

/// An addon that failed is asked once more, after the window: a passing hiccup (a rate limit,
/// a restart) doesn't keep its links away for the whole evening.
#[tokio::test]
async fn a_failed_addon_is_asked_once_more() {
    let client = AddonClient::default();
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MANIFEST, "application/json"))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/stream/"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/stream/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(format!(r#"{{"streams":{GOOD}}}"#), "application/json"),
        )
        .mount(&s)
        .await;
    let flaky = client.install(&s.uri()).await.unwrap();
    let gathered = gather(&client, &[flaky], "movie", "tt1", timing(), |_| true).await;
    assert!(gathered.found.is_empty());
    let late = gathered.late.expect("asked once more").await;
    assert_eq!(late.len(), 1);
}

/// Nobody waits on a prefetch: every addon gets until the limit.
#[tokio::test]
async fn a_patient_gathering_hears_everyone() {
    let client = AddonClient::default();
    let (_a, fast) = addon(&client, GOOD, Duration::ZERO).await;
    let (_b, slow) = addon(&client, CAM, Duration::from_millis(3000)).await;
    let gathered = gather(
        &client,
        &[fast, slow],
        "movie",
        "tt1",
        Timing::patient(),
        |_| true,
    )
    .await;
    assert_eq!(gathered.found.len(), 2);
    assert!(gathered.late.is_none());
}
