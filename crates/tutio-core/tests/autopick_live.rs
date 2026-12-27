//! Automatic choice against the add-ons somebody really uses, tonight: who answers when, what
//! the wait would hear and what would be tried first. The simulator (`autopick_eval`) can't
//! show whether real labels are read right; this can.
//!
//! ```text
//! TUTIO_DB=<a copy of tutio.db> cargo test -p tutio-core --test autopick_live -- --ignored --nocapture
//! ```
//!
//! Always a copy, never the app's own file. Add-on and source addresses can carry personal
//! keys: nothing here prints one, and what it prints stays out of commits and issues.

use std::time::{Duration, Instant};

use tutio_core::autopick::{Gathering, Timing, rank, traits, worth};
use tutio_core::player_prefs::PlayerPrefs;
use tutio_core::{AddonClient, Store, sources};

/// A few of each: popular, old, new, a series' middle, an anime.
const TITLES: &str = "movie/tt1375666 movie/tt0068646 movie/tt15239678 movie/tt0317248 \
    series/tt0903747:5:14 series/tt0460649:4:21 series/tt4574334:4:1 series/tt2560140:1:5";

#[tokio::test]
#[ignore = "asks real add-ons: needs TUTIO_DB, a copy of the app's database"]
async fn tonight() {
    let path = std::env::var("TUTIO_DB").expect("TUTIO_DB: a copy of tutio.db");
    let titles = std::env::var("TUTIO_TITLES").unwrap_or_else(|_| TITLES.into());
    let store = Store::open(&path).unwrap();
    let addons: Vec<_> = store
        .addons()
        .unwrap()
        .into_iter()
        .filter(|a| a.enabled)
        .collect();
    let language = store.setting("language").unwrap().unwrap_or("en".into());
    let player = PlayerPrefs::read(&store, 1);
    let history = sources::history(&store);
    let client = AddonClient::default();
    for title in titles.split_whitespace() {
        let (kind, id) = title.split_once('/').expect("type/id");
        let prefs = player.source_prefs(&language, id, None, false);
        let started = Instant::now();
        let (gathering, work) = Gathering::start(&client, &addons, kind, id);
        tokio::spawn(work);
        let judge = |f: &_| worth(f, &history, &prefs, |_| true);
        let heard = gathering.wait(Timing::default(), judge).await;
        let waited = started.elapsed();
        let all = gathering.wait_for_all().await;
        println!(
            "\n{title}: {} of {} add-ons heard in {:.1} s (all in {:.1} s)",
            heard.len(),
            all.len(),
            waited.as_secs_f64(),
            started.elapsed().as_secs_f64()
        );
        for (when, found) in [("at once", &heard), ("page open", &all)] {
            for c in rank(found, &history, &prefs).iter().take(3) {
                let t = traits(&c.stream);
                let label: Vec<&str> = [&c.stream.name, &c.stream.title, &c.stream.description]
                    .into_iter()
                    .flatten()
                    .flat_map(|l| l.lines())
                    .collect();
                println!(
                    "  {when:9} {:5.1} {}p{} {:?} {} {:?} | {}",
                    c.score,
                    t.resolution,
                    if t.vague { "?" } else { "" },
                    t.episodes.episodes,
                    if t.torrent { "torrent" } else { "web" },
                    c.servers,
                    without_addresses(&label.join(" / "))
                );
            }
        }
        // One title at a time, with a pause: these are other people's servers.
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn without_addresses(label: &str) -> String {
    let words = label
        .split(' ')
        .map(|w| if w.contains("://") { "<address>" } else { w });
    words
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(150)
        .collect()
}
