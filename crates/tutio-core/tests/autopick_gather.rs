//! Gathering links for automatic mode against real HTTP addons (local mock servers): how long
//! it waits for the slow ones.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tutio_core::autopick::check::check;
use tutio_core::autopick::{
    BrowserCaps, Found, Gathering, History, Prefs, Timing, TooHeavy, Verdict, Worth, good_enough,
};
use tutio_core::sources::{self, Ask, Here, Report, SourceCache, Went};
use tutio_core::types::Stream;
use tutio_core::{Addon, AddonClient, Store};
use wiremock::matchers::{self, method, path, path_regex};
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
    let (gathering, work) = Gathering::start(client, addons, kind, id, &[]);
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

/// An add-on that is down is asked all the same, and only waited for while nobody else has
/// anything; the others are waited for as ever.
#[tokio::test]
async fn nobody_waits_for_an_add_on_that_is_down() {
    let client = AddonClient::default();
    let (_a, weak) = addon(&client, CAM, Duration::ZERO).await;
    let (_b, slow) = addon(&client, CAM, Duration::from_millis(500)).await;
    let (_c, down) = addon(&client, GOOD, Duration::from_millis(1500)).await;
    let (_d, empty) = addon(&client, "[]", Duration::ZERO).await;
    let known = [down.transport_url.clone()];
    let wait = async |addons: &[Addon], known: &[String]| {
        let (gathering, work) = Gathering::start(&client, addons, "movie", "tt1", known);
        tokio::spawn(work);
        let found = gathering.wait(timing(), |_| Worth::Usable).await;
        Heard { found, gathering }
    };
    let addons = [down.clone(), weak, slow];
    let heard = wait(&addons, &known).await;
    let positions: Vec<_> = heard.found.iter().map(|f| f.position).collect();
    assert_eq!(positions, [1, 2]);
    assert_eq!(heard.late().await, 1, "it is back, and joins the others");
    assert_eq!(wait(&addons, &[]).await.found.len(), 3);
    // Its answer is the only one left to hope for.
    assert_eq!(wait(&[empty, down], &known).await.found.len(), 1);
}

/// The same, asked as the apps do: who is down goes from the question to the wait.
#[tokio::test]
async fn a_play_does_not_wait_for_an_add_on_that_is_down() {
    let client = AddonClient::default();
    let (_a, weak) = addon(&client, CAM, Duration::ZERO).await;
    let (_b, down) = addon(&client, GOOD, Duration::from_millis(900)).await;
    let known = [down.transport_url.clone()];
    let (addons, prefs) = ([weak, down], Prefs::default());
    let first = async |down: &[String]| {
        let ask = Ask {
            timing: timing(),
            down,
            ..film_of(&client, &addons, &prefs)
        };
        next_batch(&Arc::default(), ask, &[]).await.remove(0)
    };
    assert_eq!(first(&[]).await, "https://cdn/ok.mkv");
    assert_eq!(first(&known).await, "https://cdn/cam.mp4");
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
        .auto_batch(ask, exclude, None, false, &History::default(), |work| {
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
            down: &[],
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
        down: &[],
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
        down: &[],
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
        down: &[],
    };
    let cache: Arc<SourceCache> = Arc::default();
    assert!(next_batch(&cache, ask, &[]).await.is_empty());
    assert!(next_batch(&cache, ask, &[]).await.is_empty());
    assert_eq!(stream_requests(&server).await, 2);
}

/// A title with nothing lighter than what was too heavy still has sources: nobody asks for them again.
#[tokio::test]
async fn a_title_with_nothing_lighter_is_not_asked_for_again() {
    let client = AddonClient::default();
    let (server, good) = addon(&client, GOOD, Duration::ZERO).await;
    let addons = [good];
    let mut prefs = Prefs::default();
    let cache: Arc<SourceCache> = Arc::default();
    for (lines, left) in [(None, false), (Some(720), true), (Some(720), true)] {
        prefs.too_heavy = lines.map(|lines| TooHeavy {
            lines,
            codec: "h264".into(),
            stream: serde_json::from_str(r#"{"url":"https://cdn/heavy.mkv"}"#).unwrap(),
        });
        let ask = Ask {
            client: &client,
            addons: &addons,
            kind: "movie",
            id: "tt1",
            prefs: &prefs,
            browser: None,
            timing: quick(),
            down: &[],
        };
        assert_eq!(next_batch(&cache, ask, &[]).await.is_empty(), left);
    }
    assert_eq!(stream_requests(&server).await, 1);
}

/// The app closing (the requests dropped half way) leaves nobody waiting.
#[tokio::test]
async fn a_gathering_cut_short_lets_go_of_whoever_waits() {
    let client = AddonClient::default();
    let (_a, slow) = addon(&client, GOOD, Duration::from_secs(30)).await;
    let (gathering, work) = Gathering::start(&client, &[slow], "movie", "tt1", &[]);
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
        down: &[],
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
        down: &[],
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
            down: &[],
        };
        let cache: Arc<SourceCache> = Arc::default();
        cache
            .auto_batch(ask, exclude, None, false, &History::default(), |work| {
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
        down: &[],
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

// ---- looking at the files first ----------------------------------------------------------

/// The start of an MP4 of `secs` seconds with a picture of that size, its sound in Portuguese.
fn film(secs: u32, width: u32, height: u32) -> Vec<u8> {
    fn boxed(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut out = (content.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(content);
        out
    }
    let track = |handler: &[u8; 4], (w, h): (u32, u32), language: u16| {
        let mut tkhd = vec![0; 76];
        tkhd.extend((w << 16).to_be_bytes());
        tkhd.extend((h << 16).to_be_bytes());
        let mut mdhd = vec![0; 20];
        mdhd.extend(language.to_be_bytes());
        let mut hdlr = vec![0; 8];
        hdlr.extend(handler);
        let mdia = [boxed(b"mdhd", &mdhd), boxed(b"hdlr", &hdlr)].concat();
        boxed(
            b"trak",
            &[boxed(b"tkhd", &tkhd), boxed(b"mdia", &mdia)].concat(),
        )
    };
    let mut mvhd = vec![0; 12];
    mvhd.extend(1u32.to_be_bytes());
    mvhd.extend(secs.to_be_bytes());
    let por = 0x10 << 10 | 0x0F << 5 | 0x12;
    let moov = [
        boxed(b"mvhd", &mvhd),
        track(b"vide", (width, height), 0),
        track(b"soun", (0, 0), por),
    ]
    .concat();
    let mdat = boxed(b"mdat", &[7; 300_000]);
    [boxed(b"ftyp", b"isom"), boxed(b"moov", &moov), mdat].concat()
}

/// A site of its own (a server) with one file at `/film`.
async fn site(answer: ResponseTemplate) -> MockServer {
    let s = MockServer::start().await;
    Mock::given(path("/film"))
        .respond_with(answer)
        .mount(&s)
        .await;
    s
}

fn plays(secs: u32, width: u32, height: u32) -> ResponseTemplate {
    ResponseTemplate::new(206).set_body_raw(film(secs, width, height), "video/mp4")
}

async fn seen_by(site: &MockServer) -> usize {
    site.received_requests().await.unwrap().len()
}

/// An add-on with these sites' files, each under its label.
async fn listing(client: &AddonClient, files: &[(&MockServer, &str)]) -> (MockServer, Addon) {
    let streams: Vec<_> = files
        .iter()
        .map(|(site, label)| {
            serde_json::json!({ "name": label, "url": format!("{}/film", site.uri()) })
        })
        .collect();
    let streams = serde_json::to_string(&streams).unwrap();
    addon(client, &streams, Duration::ZERO).await
}

fn film_of<'a>(client: &'a AddonClient, addons: &'a [Addon], prefs: &'a Prefs) -> Ask<'a> {
    Ask {
        client,
        addons,
        kind: "movie",
        id: "tt1",
        prefs,
        browser: None,
        timing: quick(),
        down: &[],
    }
}

fn at(site: &MockServer) -> String {
    format!("{}/film", site.uri())
}

/// What real add-ons send: a dead link, a page and a notice of ten seconds, all with a better
/// label than the one film that plays.
#[tokio::test]
async fn a_look_finds_the_one_that_plays() {
    let client = AddonClient::default();
    let gone = site(ResponseTemplate::new(403)).await;
    let page = site(ResponseTemplate::new(200).set_body_raw("<html>login", "text/html")).await;
    let notice = site(plays(10, 1920, 1080)).await;
    let fine = site(plays(6000, 1280, 534)).await;
    let files = [
        (&gone, "Site 1080p WEB-DL"),
        (&page, "Site 1080p BluRay"),
        (&notice, "Site 1080p"),
        (&fine, "Site 720p"),
    ];
    let (_a, a) = listing(&client, &files).await;
    let (addons, prefs) = ([a], Prefs::default());
    let batch = next_batch(&Arc::default(), film_of(&client, &addons, &prefs), &[]).await;
    assert_eq!(batch[0], at(&fine));
    assert_eq!(batch.len(), 4, "the others are still there, last");
}

/// The label says 1080p and the file is 720p: the one that really is 1080p goes first.
#[tokio::test]
async fn the_file_beats_its_label() {
    let client = AddonClient::default();
    let (lies, honest) = (
        site(plays(6000, 1280, 720)).await,
        site(plays(6000, 1920, 804)).await,
    );
    let files = [(&lies, "Site 1080p WEB-DL"), (&honest, "Site 1080p WEBRip")];
    let (_a, a) = listing(&client, &files).await;
    let (addons, prefs) = ([a], Prefs::default());
    let batch = next_batch(&Arc::default(), film_of(&client, &addons, &prefs), &[]).await;
    assert_eq!(batch[0], at(&honest));
}

/// What was seen of an add-on's files goes on its record with the next play. Once whoever watched
/// signed out or cleared the history, none of it does: its address may carry their key.
#[tokio::test]
async fn what_was_seen_before_the_history_was_cleared_is_never_written() {
    let client = AddonClient::default();
    let (gone, fine) = (
        site(ResponseTemplate::new(403)).await,
        site(plays(6000, 1280, 534)).await,
    );
    let files = [(&gone, "Site 1080p WEB-DL"), (&fine, "Site 720p")];
    let (_a, a) = listing(&client, &files).await;
    let (addons, prefs) = ([a], Prefs::default());
    for cleared in [false, true] {
        let (cache, store) = (
            Arc::<SourceCache>::default(),
            Store::open_in_memory().unwrap(),
        );
        next_batch(&cache, film_of(&client, &addons, &prefs), &[]).await;
        if cleared {
            cache.clear();
        }
        let next = serde_json::json!({
            "stream": { "url": "https://next.example/film" }, "addonUrl": "https://next.example",
            "addonName": "Next", "score": 0.0, "resolution": 0
        });
        let report = Report {
            source: &serde_json::from_value(next).unwrap(),
            went: Went::Played,
            ms: 900,
        };
        cache.report(&store, &Here::default(), &report).unwrap();
        let known = sources::history(&store, &Here::default()).addons;
        let old = known.keys().any(|k| k.contains(&addons[0].transport_url));
        assert_eq!(old, !cleared, "{:?}", known.keys());
    }
}

/// A file seen to be all the person asked for ends the wait for an add-on that hangs.
#[tokio::test]
async fn a_sure_thing_ends_the_wait() {
    let client = AddonClient::default();
    let fine = site(plays(6000, 1920, 1080)).await;
    let (_a, a) = listing(&client, &[(&fine, "Site 1080p WEB-DL")]).await;
    let (_b, slow) = addon(&client, GOOD, Duration::from_secs(4)).await;
    let (addons, prefs) = ([a, slow], Prefs::default());
    let ask = Ask {
        timing: Timing::default(),
        ..film_of(&client, &addons, &prefs)
    };
    let started = Instant::now();
    assert_eq!(next_batch(&Arc::default(), ask, &[]).await, [at(&fine)]);
    // Before, the shortest wait was a whole second.
    assert!(started.elapsed() < Duration::from_millis(900));
}

/// The budget: one viewer at a time per server, four files a title, none for a page that was
/// only opened, none at the server the player is about to use, and none where one more request
/// was already too many.
#[tokio::test]
async fn looks_are_few_and_one_at_a_time() {
    let client = AddonClient::default();
    let crowded = MockServer::start().await;
    let slow = plays(6000, 1280, 720).set_delay(Duration::from_millis(400));
    Mock::given(path_regex("^/"))
        .respond_with(slow)
        .mount(&crowded)
        .await;
    let streams: Vec<_> = (0..20)
        .map(|i| serde_json::json!({ "name": "Site 1080p", "url": format!("{}/{i}", crowded.uri()) }))
        .collect();
    let streams = serde_json::to_string(&streams).unwrap();
    let (_a, a) = addon(&client, &streams, Duration::ZERO).await;
    let (addons, prefs) = ([a], Prefs::default());
    let ask = film_of(&client, &addons, &prefs);
    let cache: Arc<SourceCache> = Arc::default();
    let page = cache.gathering(&ask, |work| {
        tokio::spawn(work);
    });
    page.wait_for_all().await;
    assert_eq!(seen_by(&crowded).await, 0, "a page opened is no play");
    next_batch(&cache, ask, &[]).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let looks = seen_by(&crowded).await;
    assert!((1..=4).contains(&looks), "{looks} looks");

    let busy = MockServer::start().await;
    Mock::given(path_regex("^/"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&busy)
        .await;
    let streams = streams.replace(&crowded.uri(), &busy.uri());
    let (_b, b) = addon(&client, &streams, Duration::ZERO).await;
    let addons = [b];
    let ask = film_of(&client, &addons, &prefs);
    let batch = next_batch(&cache, ask, &[]).await;
    assert_eq!(batch.len(), 12, "it says nothing of the sources");
    next_batch(&cache, ask, &batch[..1]).await;
    assert_eq!(seen_by(&busy).await, 1, "asked once, then left alone");
}

/// A debrid source is never looked at: asking may start a download on the person's account.
#[tokio::test]
async fn debrid_sources_are_left_alone() {
    let client = AddonClient::default();
    let (one, two) = (
        site(plays(6000, 1920, 1080)).await,
        site(plays(6000, 1920, 1080)).await,
    );
    let files = [
        (&one, "[RD+] Site 1080p"),
        (&two, "[RD download] Site 1080p"),
    ];
    let (_a, a) = listing(&client, &files).await;
    let (addons, prefs) = ([a], Prefs::default());
    let batch = next_batch(&Arc::default(), film_of(&client, &addons, &prefs), &[]).await;
    assert_eq!(batch[0], at(&one));
    assert_eq!(seen_by(&one).await + seen_by(&two).await, 0);
}

/// A server that nearly always played is not waited for, and one the player is on is not asked
/// for a second film.
#[tokio::test]
async fn a_trusted_server_plays_at_once() {
    let client = AddonClient::default();
    // The second one later: of two that are all that was asked, the first seen to play is it.
    let slow = |ms| plays(6000, 1920, 1080).set_delay(Duration::from_millis(ms));
    let (one, two) = (site(slow(800)).await, site(slow(1600)).await);
    let files = [(&one, "Site 1080p WEB-DL"), (&two, "Site 1080p")];
    let (_a, a) = listing(&client, &files).await;
    let mut history = History::default();
    history.addons.insert(
        tutio_core::autopick::addon_key(&a.transport_url, false),
        tutio_core::autopick::AddonStat {
            ok: 6.0,
            fail: 0.0,
            avg_ms: 2000.0,
        },
    );
    let (addons, prefs) = ([a], Prefs::default());
    let ask = film_of(&client, &addons, &prefs);
    for (history, waits) in [(history, false), (History::default(), true)] {
        let cache: Arc<SourceCache> = Arc::default();
        let started = Instant::now();
        let spawn = |work| {
            tokio::spawn(work);
        };
        let chosen = cache.auto_batch(ask, &[], None, false, &history, spawn);
        let batch = chosen.await.unwrap();
        assert_eq!(batch[0].stream.url, Some(at(&one)));
        assert_eq!(started.elapsed() > Duration::from_millis(500), waits);
    }
}

/// The player has a source in trouble and wants to know who could take over: the film still plays,
/// so its server is not asked for a second one, and what is found is known when the change comes.
#[tokio::test]
async fn whoever_may_take_over_is_looked_at_away_from_the_film_playing() {
    let client = AddonClient::default();
    // The film playing, and another of the same server.
    let playing = MockServer::start().await;
    Mock::given(path_regex("^/"))
        .respond_with(plays(6000, 1920, 1080))
        .mount(&playing)
        .await;
    let gone = site(ResponseTemplate::new(403)).await;
    let fine = site(plays(6000, 1280, 720)).await;
    let film = format!("{}/film", playing.uri());
    let streams = serde_json::json!([
        { "name": "Site 1080p WEB-DL", "url": film },
        { "name": "Site 1080p", "url": at(&gone) },
        { "name": "Site 720p", "url": at(&fine) },
        { "name": "Site 480p", "url": format!("{}/other", playing.uri()) },
    ]);
    let (_a, a) = addon(&client, &streams.to_string(), Duration::ZERO).await;
    let (addons, prefs) = ([a], Prefs::default());
    let ask = film_of(&client, &addons, &prefs);
    let cache: Arc<SourceCache> = Arc::default();
    let tried = [film.clone()];
    let film: Stream = serde_json::from_value(serde_json::json!({ "url": film })).unwrap();
    let next = |ahead: bool| {
        let (cache, tried, playing) = (&cache, &tried, &film);
        async move {
            let spawn = |work| {
                tokio::spawn(work);
            };
            let history = History::default();
            let batch = cache.auto_batch(ask, tried, Some(playing), ahead, &history, spawn);
            batch.await.unwrap()
        }
    };
    let ready = next(true).await;
    assert_eq!(ready[0].stream.url, Some(at(&fine)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(seen_by(&playing).await, 0, "a second viewer there");
    let looked = seen_by(&gone).await + seen_by(&fine).await;

    // The film stopped: the choice is there already. Its picture stays on the screen until the next
    // one has its own, and the player at its server.
    let started = Instant::now();
    assert_eq!(next(false).await[0].stream.url, Some(at(&fine)));
    assert!(started.elapsed() < Duration::from_millis(400));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(seen_by(&gone).await + seen_by(&fine).await, looked);
    assert_eq!(seen_by(&playing).await, 0, "a second viewer there");
}

/// Who could take over was still being looked for when the film broke: the source the player opens
/// by then is not looked at beside it.
#[tokio::test]
async fn a_search_ahead_ends_as_something_opens() {
    let client = AddonClient::default();
    let opens = site(plays(6000, 1920, 1080).set_delay(Duration::from_secs(5))).await;
    let (_a, a) = listing(&client, &[(&opens, "Site 1080p")]).await;
    // The one everybody waits for, longer than the film can.
    let (_b, b) = addon(&client, "[]", Duration::from_secs(4)).await;
    let (addons, prefs) = ([a, b], Prefs::default());
    let within = |ms| {
        let wait = Duration::from_millis(ms);
        let timing = Timing {
            grace_best: wait,
            grace: wait,
            grace_weak: wait,
            limit: wait,
        };
        Ask {
            timing,
            ..film_of(&client, &addons, &prefs)
        }
    };
    let cache: Arc<SourceCache> = Arc::default();
    let history = History::default();
    let spawn = |work| {
        tokio::spawn(work);
    };
    let ahead = cache.auto_batch(within(1500), &[], None, true, &history, spawn);
    let opening = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let next = cache.auto_batch(within(400), &[], None, false, &history, spawn);
        assert_eq!(next.await.unwrap()[0].stream.url, Some(at(&opens)));
    };
    let (ready, ()) = tokio::join!(ahead, opening);
    assert_eq!(ready.unwrap().len(), 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(seen_by(&opens).await, 1, "a second viewer there");
}

/// Many files keep their header after the pictures: one more request, there, reads it. The
/// headers an add-on asks for go along with both.
#[tokio::test]
async fn a_header_at_the_end_is_read_too() {
    let whole = film(6000, 1920, 804);
    // The same film as its server keeps it: the pictures (1 MB of them), then the header.
    let start = [
        &whole[..12],
        &1_000_008u32.to_be_bytes(),
        b"mdat",
        &[7; 299_980],
    ]
    .concat();
    let header = whole[12..whole.len() - 300_008].to_vec();
    let at = 12 + 1_000_008;
    let size = at + header.len();
    let part = |from: usize, bytes: Vec<u8>| {
        let range = format!("bytes {from}-{}/{size}", size - 1);
        Mock::given(path("/film"))
            .and(matchers::header("range", format!("bytes={from}-").as_str()))
            .and(matchers::header("referer", "https://site.example/"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", range.as_str())
                    .set_body_raw(bytes, "video/mp4"),
            )
    };
    let server = MockServer::start().await;
    part(0, start).mount(&server).await;
    part(at, header).mount(&server).await;
    let s = serde_json::from_value(serde_json::json!({
        "url": format!("{}/film", server.uri()),
        "behaviorHints": {
            "proxyHeaders": { "request": { "Referer": "https://site.example/" } }
        }
    }))
    .unwrap();
    let seen = check(&AddonClient::default(), &s).await.unwrap();
    assert_eq!(seen.verdict, Verdict::Plays);
    assert_eq!((seen.facts.width, seen.facts.height), (1920, 804));
    assert_eq!((seen.facts.secs, seen.size), (6000.0, size as u64));
    assert_eq!(seen.facts.audio, ["por"]);
    assert_eq!(seen_by(&server).await, 2);
}

/// A playlist whose lengths are no numbers: read as nothing said, and the choice still ends.
#[tokio::test]
async fn a_playlist_of_no_numbers_ends_like_any_other() {
    let client = AddonClient::default();
    let list = "#EXTM3U\n#EXTINF:nan,\na.ts\n#EXTINF:nan,\nb.ts\n#EXT-X-ENDLIST\n";
    let answer = || ResponseTemplate::new(200).set_body_raw(list, "application/x-mpegurl");
    let (one, two) = (site(answer()).await, site(answer()).await);
    let (_a, a) = listing(&client, &[(&one, "Site 1080p"), (&two, "Site 1080p")]).await;
    let (addons, prefs) = ([a], Prefs::default());
    let ask = film_of(&client, &addons, &prefs);
    assert_eq!(next_batch(&Arc::default(), ask, &[]).await.len(), 2);
}

/// Every way a source has of not being a film.
#[tokio::test]
async fn a_look_tells_what_is_no_film() {
    let client = AddonClient::default();
    let html = "<html>expired</html>";
    let answers = [
        (ResponseTemplate::new(404), Verdict::Dead),
        (ResponseTemplate::new(429), Verdict::Busy),
        (ResponseTemplate::new(503), Verdict::Busy),
        (ResponseTemplate::new(200), Verdict::Dead),
        (
            ResponseTemplate::new(200).set_body_raw(html, "text/html"),
            Verdict::Dead,
        ),
        // As one server answers: words, called a video.
        (
            ResponseTemplate::new(200).set_body_raw("Security error", "video/mp4"),
            Verdict::Dead,
        ),
        (plays(10, 1920, 1080), Verdict::Dead),
        (plays(6000, 1920, 1080), Verdict::Plays),
    ];
    for (i, (answer, verdict)) in answers.into_iter().enumerate() {
        let server = site(answer).await;
        let s = serde_json::from_value(serde_json::json!({ "url": at(&server) })).unwrap();
        let seen = check(&client, &s).await.unwrap();
        assert_eq!(seen.verdict, verdict, "answer {i}");
    }
    let nobody = serde_json::json!({ "url": "http://127.0.0.1:1/film" });
    let seen = check(&client, &serde_json::from_value(nobody).unwrap()).await;
    assert_eq!(seen.unwrap().verdict, Verdict::Silent, "or no network here");
    let torrent = serde_json::json!({ "infoHash": "aa" });
    let seen = check(&client, &serde_json::from_value(torrent).unwrap()).await;
    assert!(seen.is_none());
}
