//! Automatic choice against the add-ons somebody really uses, tonight: what would be tried first,
//! how long that took to know, and what the labels alone would have tried. The simulator
//! (`autopick_eval`) can't show whether real labels are read right; this can.
//!
//! ```text
//! TUTIO_DB=<a copy of tutio.db> cargo test -p tutio-core --test autopick_live -- --ignored --nocapture
//! ```
//!
//! Always a copy, never the app's own file. Add-on and source addresses can carry personal
//! keys: nothing here prints one, and what it prints stays out of commits and issues.
//!
//! A few titles, once: it asks what pressing play on each of them would, and these are other
//! people's servers. One took a few hundred requests in minutes for an attack and shut the
//! address out (2026-12-29): never loop over this, and stop at the first refusal.

use std::time::{Duration, Instant};

use tutio_core::autopick::{Timing, rank, traits};
use tutio_core::player_prefs::PlayerPrefs;
use tutio_core::rt::BoxFuture;
use tutio_core::sources::{self, Ask, SourceCache};
use tutio_core::{AddonClient, Store};

/// Popular, old, a series' middle.
const TITLES: &str = "movie/tt1375666 movie/tt0068646 series/tt0903747:5:14";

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
    let history = sources::history(&store, &sources::Here::default());
    let client = AddonClient::default();
    for title in titles.split_whitespace() {
        let (kind, id) = title.split_once('/').expect("type/id");
        let prefs = player.source_prefs(&language, id, None, false);
        let spawn = |work: BoxFuture<()>| {
            tokio::spawn(work);
        };
        let ask = Ask {
            client: &client,
            addons: &addons,
            kind,
            id,
            prefs: &prefs,
            browser: None,
            timing: Timing::default(),
            down: &[],
        };
        let cache = SourceCache::default();
        let started = Instant::now();
        let batch = cache
            .auto_batch(ask, &[], None, false, &history, spawn)
            .await;
        let chosen = started.elapsed();
        let all = cache.gathering(&ask, spawn).wait_for_all().await;
        println!(
            "\n{title}: chosen in {:.1} s, {} add-ons with sources in {:.1} s",
            chosen.as_secs_f64(),
            all.len(),
            started.elapsed().as_secs_f64()
        );
        let labels = rank(&all, &history, &prefs);
        for (when, order) in [("chosen", &batch.unwrap_or_default()), ("labels", &labels)] {
            for c in order.iter().take(3) {
                let t = traits(&c.stream);
                let label: Vec<&str> = [&c.stream.name, &c.stream.title, &c.stream.description]
                    .into_iter()
                    .flatten()
                    .flat_map(|l| l.lines())
                    .collect();
                println!(
                    "  {when} {:5.1} {}p (label {}p{}) {:?} {} {:?} | {}",
                    c.score,
                    c.resolution,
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
