//! Gathering links for automatic mode against real HTTP addons (local mock servers): how long
//! it waits for the slow ones.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tutio_core::autopick::{BrowserCaps, History, Prefs, Timing, gather, good_enough};
use tutio_core::sources::{Ask, SourceCache};
use tutio_core::types::Stream;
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
const TORRENT: &str = r#"[{"infoHash":"abc","name":"Fast\nMovie 1080p WEB-DL 👤 50"}]"#;
// A named host: a browser plays nothing on a bare one.
const DEBRID: &str =
    r#"[{"url":"https://cdn.example.com/ok.mp4","name":"Slow\nMovie 1080p WEB-DL"}]"#;

/// Every source is one this device can play.
fn any(_: &Stream) -> bool {
    true
}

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
        any,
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
    let found = gather(&client, &[fast, slow], "movie", "tt1", old, any, |s| {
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
    let found = gather(&client, &[slow, fast], "movie", "tt1", timing(), any, |s| {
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
    let found = gather(
        &client,
        &[first, second],
        "movie",
        "tt1",
        timing(),
        any,
        any,
    )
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
    let gathered = gather(&client, &[fast, slow], "movie", "tt1", timing(), any, |s| {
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
    let gathered = gather(&client, &[quick], "movie", "tt1", timing(), any, any).await;
    assert!(gathered.late.is_none());
}

/// An add-on answering 429 `times` times, then `GOOD`.
async fn flaky(client: &AddonClient, times: u64) -> (MockServer, Addon) {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MANIFEST, "application/json"))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/stream/"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(times)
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
    let a = client.install(&s.uri()).await.unwrap();
    (s, a)
}

async fn stream_requests(server: &MockServer) -> usize {
    let all = server.received_requests().await.unwrap();
    all.iter()
        .filter(|r| r.url.path().starts_with("/stream/"))
        .count()
}

/// An addon that failed is asked once more: a passing hiccup (a rate limit, a restart) doesn't
/// keep its links away for the whole evening. With nothing else to play, the wait includes it.
#[tokio::test]
async fn a_failed_addon_is_asked_once_more() {
    let client = AddonClient::default();
    let (_s, addon) = flaky(&client, 1).await;
    let gathered = gather(&client, &[addon], "movie", "tt1", timing(), any, any).await;
    assert_eq!(gathered.found.len(), 1);
    assert!(gathered.late.is_none());
}

/// Once, not for ever: one that fails again is given up on.
#[tokio::test]
async fn a_failed_addon_is_asked_only_once_more() {
    let client = AddonClient::default();
    let (server, addon) = flaky(&client, 5).await;
    let gathered = gather(&client, &[addon], "movie", "tt1", timing(), any, any).await;
    assert!(gathered.found.is_empty());
    assert!(gathered.late.is_none());
    assert_eq!(stream_requests(&server).await, 2);
}

/// With something to play already, the retry holds nothing up: it comes late.
#[tokio::test]
async fn a_retry_beside_a_good_source_is_not_waited_for() {
    let client = AddonClient::default();
    let (_a, fast) = addon(&client, GOOD, Duration::ZERO).await;
    let (server, failing) = flaky(&client, 1).await;
    let started = Instant::now();
    let gathered = gather(
        &client,
        &[fast, failing],
        "movie",
        "tt1",
        // The waits the apps use: the retry would start inside them.
        Timing::default(),
        any,
        any,
    )
    .await;
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(gathered.found.len(), 1);
    let late = gathered.late.expect("asked once more").await;
    assert_eq!(late.len(), 1);
    assert_eq!(stream_requests(&server).await, 2);
}

/// The only add-on is slower than the wait's limit (a debrid one checking its cache): "nothing
/// plays this" would be a lie while it is still asking.
#[tokio::test]
async fn with_nothing_to_play_the_limit_does_not_end_the_wait() {
    let client = AddonClient::default();
    let (_a, slow) = addon(&client, GOOD, Duration::from_millis(1200)).await;
    let short = Timing {
        limit: Duration::from_millis(400),
        ..timing()
    };
    let gathered = gather(&client, &[slow], "movie", "tt1", short, any, any).await;
    assert_eq!(gathered.found.len(), 1);
}

/// A source this device won't play (a torrent in a browser) starts no countdown.
#[tokio::test]
async fn a_source_this_device_cannot_play_does_not_end_the_wait() {
    let client = AddonClient::default();
    let (_a, torrents) = addon(&client, TORRENT, Duration::ZERO).await;
    let (_b, debrid) = addon(&client, DEBRID, Duration::from_millis(900)).await;
    let short = Timing {
        grace: Duration::from_millis(100),
        grace_weak: Duration::from_millis(300),
        limit: Duration::from_secs(5),
    };
    let found = gather(
        &client,
        &[torrents, debrid],
        "movie",
        "tt1",
        short,
        |s| s.url.is_some(),
        any,
    )
    .await
    .found;
    assert_eq!(found.len(), 2);
}

/// Short waits, so the tests don't take the app's seconds.
fn quick() -> Timing {
    Timing {
        grace: Duration::from_millis(100),
        grace_weak: Duration::from_millis(300),
        limit: Duration::from_secs(5),
    }
}

async fn next_batch(cache: &Arc<SourceCache>, ask: Ask<'_>, exclude: &[String]) -> Vec<String> {
    cache
        .auto_batch(ask, exclude, History::default, |later| {
            tokio::spawn(later);
        })
        .await
        .into_iter()
        .filter_map(|c| c.stream.url)
        .collect()
}

/// In a browser, and with torrents off: the batch waits for the add-on whose source plays.
#[tokio::test]
async fn the_batch_waits_for_a_source_this_device_plays() {
    let client = AddonClient::default();
    let (_a, torrents) = addon(&client, TORRENT, Duration::ZERO).await;
    let (_b, debrid) = addon(&client, DEBRID, Duration::from_millis(900)).await;
    let addons = [torrents, debrid];
    let caps = BrowserCaps::default();
    let apps = Prefs::default();
    let never = Prefs {
        torrents: tutio_core::autopick::TorrentPolicy::Never,
        ..Prefs::default()
    };
    for (prefs, browser) in [(&apps, Some(&caps)), (&never, None)] {
        let ask = Ask {
            client: &client,
            addons: &addons,
            kind: "movie",
            id: "tt1",
            prefs,
            browser,
            timing: quick(),
        };
        let batch = next_batch(&Arc::default(), ask, &[]).await;
        assert_eq!(batch, ["https://cdn.example.com/ok.mp4"]);
    }
}

/// The first batch held one source and it failed, while a slower add-on is still asking: the
/// next batch waits for its sources instead of coming back empty.
#[tokio::test]
async fn an_emptied_batch_waits_for_the_add_ons_still_asking() {
    let client = AddonClient::default();
    let (_a, fast) = addon(&client, CAM, Duration::ZERO).await;
    let (_b, slow) = addon(&client, GOOD, Duration::from_millis(1500)).await;
    let addons = [fast, slow];
    let prefs = Prefs::default();
    let ask = Ask {
        client: &client,
        addons: &addons,
        kind: "movie",
        id: "tt1",
        prefs: &prefs,
        browser: None,
        timing: quick(),
    };
    let cache = Arc::default();
    let first = next_batch(&cache, ask, &[]).await;
    assert_eq!(first, ["https://cdn/cam.mp4"]);
    // A batch that has something never waits (a plain "watch again").
    let started = Instant::now();
    assert_eq!(next_batch(&cache, ask, &[]).await, first);
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(
        next_batch(&cache, ask, &first).await,
        ["https://cdn/ok.mkv"]
    );
    // Everyone heard and all tried: nothing left, at once.
    let both = ["https://cdn/cam.mp4".into(), "https://cdn/ok.mkv".into()];
    assert!(next_batch(&cache, ask, &both).await.is_empty());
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
        any,
        any,
    )
    .await;
    assert_eq!(gathered.found.len(), 2);
    assert!(gathered.late.is_none());
}
