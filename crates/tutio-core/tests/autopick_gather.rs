//! Gathering links for automatic mode against real HTTP addons (local mock servers): how long
//! it waits for the slow ones.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tutio_core::autopick::{
    BrowserCaps, Found, Gathering, History, Prefs, Timing, Worth, good_enough,
};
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

/// Every source is one this device can play, and worth it.
fn any(_: &Stream) -> bool {
    true
}

/// What a wait heard, and the gathering that goes on.
struct Heard {
    found: Vec<Found>,
    gathering: Arc<Gathering>,
}

impl Heard {
    /// How many add-ons with sources came after the wait.
    async fn late(&self) -> usize {
        self.gathering.wait_for_all().await.len() - self.found.len()
    }
}

/// Asks every add-on and waits as somebody pressing play at once would.
async fn gather(
    client: &AddonClient,
    addons: &[Addon],
    kind: &str,
    id: &str,
    timing: Timing,
    usable: impl Fn(&Stream) -> bool,
    good: impl Fn(&Stream) -> bool,
) -> Heard {
    let (gathering, work) = Gathering::start(client, addons, kind, id);
    tokio::spawn(work);
    let worth = |f: &Found| {
        let of = |s: &Stream| match (usable(s), good(s)) {
            (false, _) => Worth::Nothing,
            (true, false) => Worth::Usable,
            (true, true) => Worth::Good,
        };
        f.streams.iter().map(of).max().unwrap_or_default()
    };
    let found = gathering.wait(timing, worth).await;
    Heard { found, gathering }
}

fn timing() -> Timing {
    Timing {
        grace_best: Duration::from_millis(50),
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
    assert_eq!(gathered.late().await, 1);
    let all = gathered.gathering.wait_for_all().await;
    assert_eq!(all.iter().map(|f| f.position).collect::<Vec<_>>(), [0, 1]);
    // Everyone answered in time: nothing left to come.
    let (_c, quick) = addon(&client, GOOD, Duration::ZERO).await;
    let gathered = gather(&client, &[quick], "movie", "tt1", timing(), any, any).await;
    assert_eq!(gathered.late().await, 0);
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
    assert_eq!(gathered.late().await, 0);
}

/// Once, not for ever: one that fails again is given up on.
#[tokio::test]
async fn a_failed_addon_is_asked_only_once_more() {
    let client = AddonClient::default();
    let (server, addon) = flaky(&client, 5).await;
    let gathered = gather(&client, &[addon], "movie", "tt1", timing(), any, any).await;
    assert!(gathered.found.is_empty());
    assert_eq!(gathered.late().await, 0);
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
    assert_eq!(gathered.late().await, 1);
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
        grace_best: Duration::from_millis(50),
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
        grace_best: Duration::from_millis(50),
        grace: Duration::from_millis(100),
        grace_weak: Duration::from_millis(300),
        limit: Duration::from_secs(5),
    }
}

async fn next_batch(cache: &Arc<SourceCache>, ask: Ask<'_>, exclude: &[String]) -> Vec<String> {
    cache
        .auto_batch(ask, exclude, &History::default(), |work| {
            tokio::spawn(work);
        })
        .await
        .unwrap()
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

/// The title's page asks the add-ons as it opens; a play pressed meanwhile joins that gathering
/// with its own patience: nobody is asked twice, and the wait that already went by counts.
#[tokio::test]
async fn a_play_joins_the_gathering_its_page_started() {
    let client = AddonClient::default();
    let (fast_server, fast) = addon(&client, GOOD, Duration::ZERO).await;
    let (_b, slow) = addon(&client, CAM, Duration::from_millis(2500)).await;
    let addons = [fast, slow];
    let prefs = Prefs::default();
    let ask = Ask {
        client: &client,
        addons: &addons,
        kind: "movie",
        id: "tt1",
        prefs: &prefs,
        browser: None,
        timing: Timing {
            grace_best: Duration::from_millis(600),
            ..Timing::default()
        },
    };
    let cache: Arc<SourceCache> = Arc::default();
    let page = cache.gathering(&ask, |work| {
        tokio::spawn(work);
    });
    tokio::time::sleep(Duration::from_millis(900)).await;
    let started = Instant::now();
    assert_eq!(next_batch(&cache, ask, &[]).await, ["https://cdn/ok.mkv"]);
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
    // The page's gathering heard the slow one too, for whoever asks later.
    assert_eq!(page.wait_for_all().await.len(), 2);
    assert_eq!(next_batch(&cache, ask, &[]).await.len(), 2);
    assert_eq!(stream_requests(&fast_server).await, 1);
    cache.clear();
    assert_eq!(next_batch(&cache, ask, &[]).await, ["https://cdn/ok.mkv"]);
    assert_eq!(
        stream_requests(&fast_server).await,
        2,
        "forgotten: asked anew"
    );
}

/// An answer with nothing in it is no memory to keep: the next try asks again.
#[tokio::test]
async fn a_title_nobody_had_is_asked_for_again() {
    let client = AddonClient::default();
    let (server, empty) = addon(&client, "[]", Duration::ZERO).await;
    let addons = [empty];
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
    let cache: Arc<SourceCache> = Arc::default();
    assert!(next_batch(&cache, ask, &[]).await.is_empty());
    assert!(next_batch(&cache, ask, &[]).await.is_empty());
    assert_eq!(stream_requests(&server).await, 2);
}

/// The app closing (the requests dropped half way) leaves nobody waiting.
#[tokio::test]
async fn a_gathering_cut_short_lets_go_of_whoever_waits() {
    let client = AddonClient::default();
    let (_a, slow) = addon(&client, GOOD, Duration::from_secs(30)).await;
    let (gathering, work) = Gathering::start(&client, &[slow], "movie", "tt1");
    let task = tokio::spawn(work);
    let waiting = tokio::spawn(async move { gathering.wait_for_all().await.len() });
    tokio::time::sleep(Duration::from_millis(100)).await;
    task.abort();
    let heard = tokio::time::timeout(Duration::from_secs(2), waiting).await;
    assert_eq!(heard.expect("let go").unwrap(), 0);
}

/// An add-on that was down when the title's page opened is asked again by a later play, which
/// doesn't wait for it when it has something to play; the others aren't asked twice.
#[tokio::test]
async fn an_add_on_that_was_down_is_asked_again_later() {
    let client = AddonClient::default();
    let (good_server, good) = addon(&client, CAM, Duration::ZERO).await;
    // Down for its first try and its second.
    let (down_server, down) = flaky(&client, 2).await;
    let addons = [good, down];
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
    let cache: Arc<SourceCache> = Arc::new(SourceCache::asking_again_after(Duration::ZERO));
    let page = cache.gathering(&ask, |work| {
        tokio::spawn(work);
    });
    assert_eq!(page.wait_for_all().await.len(), 1);
    let started = Instant::now();
    assert_eq!(next_batch(&cache, ask, &[]).await, ["https://cdn/cam.mp4"]);
    assert!(started.elapsed() < Duration::from_millis(500));
    // It is back: the next choice has it.
    assert_eq!(page.wait_for_all().await.len(), 2);
    assert_eq!(next_batch(&cache, ask, &[]).await.len(), 2);
    assert_eq!(stream_requests(&down_server).await, 3);
    assert_eq!(stream_requests(&good_server).await, 1);
}

/// The page's gathering has only sources this device won't try, and the add-on with the good one
/// was down: Watch, seconds later, asks again instead of saying that there is nothing.
#[tokio::test]
async fn nothing_playable_is_no_memory_to_keep() {
    let client = AddonClient::default();
    let (_a, torrents) = addon(&client, TORRENT, Duration::ZERO).await;
    let (_b, down) = flaky(&client, 2).await;
    let addons = [torrents, down];
    let prefs = Prefs {
        torrents: tutio_core::autopick::TorrentPolicy::Never,
        ..Prefs::default()
    };
    let ask = Ask {
        client: &client,
        addons: &addons,
        kind: "movie",
        id: "tt1",
        prefs: &prefs,
        browser: None,
        timing: quick(),
    };
    let cache: Arc<SourceCache> = Arc::default();
    let page = cache.gathering(&ask, |work| {
        tokio::spawn(work);
    });
    assert_eq!(page.wait_for_all().await.len(), 1);
    assert_eq!(next_batch(&cache, ask, &[]).await, ["https://cdn/ok.mkv"]);
}

/// An add-on that is down: it answers nothing but errors.
async fn broken(client: &AddonClient) -> (MockServer, Addon) {
    let (s, a) = addon(client, GOOD, Duration::ZERO).await;
    s.reset().await;
    (s, a)
}

/// "No add-on has a source" is only true once they said so: when nothing came and some never
/// answered, the player says that instead, and offers to try again.
#[tokio::test]
async fn silence_is_not_an_answer() {
    let client = AddonClient::default();
    let (_a, empty) = addon(&client, "[]", Duration::ZERO).await;
    let (_b, down) = broken(&client).await;
    let prefs = Prefs::default();
    let asked = async |addons: &[Addon], exclude: &[String]| {
        let ask = Ask {
            client: &client,
            addons,
            kind: "movie",
            id: "tt1",
            prefs: &prefs,
            browser: None,
            timing: quick(),
        };
        let cache: Arc<SourceCache> = Arc::default();
        cache
            .auto_batch(ask, exclude, &History::default(), |work| {
                tokio::spawn(work);
            })
            .await
            .map(|c| c.len())
            .map_err(|e| e.to_string())
    };
    let unanswered = Err("sources_unanswered".to_owned());
    assert_eq!(asked(std::slice::from_ref(&down), &[]).await, unanswered);
    assert_eq!(asked(&[empty.clone(), down.clone()], &[]).await, unanswered);
    assert_eq!(asked(std::slice::from_ref(&empty), &[]).await, Ok(0));
    // Something was tried already: why it failed says more.
    assert_eq!(asked(&[down], &["x".into()]).await, Ok(0));
}

/// The list the person opens starts with what the page already gathered; an add-on that failed
/// or had nothing is asked again, and nothing is gathered just by looking.
#[tokio::test]
async fn the_list_reuses_what_was_gathered() {
    let client = AddonClient::default();
    let (_a, good) = addon(&client, GOOD, Duration::ZERO).await;
    let (_b, empty) = addon(&client, "[]", Duration::ZERO).await;
    let (_c, down) = broken(&client).await;
    let addons = [good.clone(), empty, down];
    let prefs = Prefs::default();
    let cache: Arc<SourceCache> = Arc::default();
    let (kept, left) = cache.gathered(&addons, "movie", "tt1");
    assert_eq!((kept.len(), left.len()), (0, 3));
    let ask = Ask {
        client: &client,
        addons: &addons,
        kind: "movie",
        id: "tt1",
        prefs: &prefs,
        browser: None,
        timing: quick(),
    };
    let page = cache.gathering(&ask, |work| {
        tokio::spawn(work);
    });
    page.wait_for_all().await;
    let (kept, left) = cache.gathered(&addons, "movie", "tt1");
    let urls: Vec<_> = kept.iter().map(|r| r.addon_url.clone()).collect();
    assert_eq!(urls, [good.transport_url]);
    assert_eq!(left, addons[1..]);
    let (kept, left) = cache.gathered(&addons, "movie", "tt2");
    assert_eq!((kept.len(), left.len()), (0, 3));
}

/// A Wi-Fi with no internet behind it: a hotel's login page answers everything with 200 and a
/// page of its own. Only an add-on's manifest counts as an answer.
#[tokio::test]
async fn a_login_page_is_not_the_internet() {
    let client = AddonClient::default();
    let (portal, behind_it) = addon(&client, GOOD, Duration::ZERO).await;
    portal.reset().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("<html>Log in</html>", "text/html"))
        .mount(&portal)
        .await;
    let (_b, down) = broken(&client).await;
    let (_c, fine) = addon(&client, GOOD, Duration::ZERO).await;
    assert!(!client.any_answers(&[behind_it.clone(), down.clone()]).await);
    assert!(client.any_answers(&[behind_it, down, fine]).await);
    // Nobody to ask: nothing says that the internet is gone.
    assert!(client.any_answers(&[]).await);
}
