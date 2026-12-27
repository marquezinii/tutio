//! The core in a JavaScript engine (wasm32), where std's clocks trap and tokio has no reactor:
//! the wall clock, the timers, and the database with its migrations, a write that stamps the
//! time and SQLite's randomness. Runs in Node through wasm-bindgen-test-runner (CI's core-wasm
//! job; CONTRIBUTING.md says how to run it locally). Native builds skip this file.
#![cfg(target_arch = "wasm32")]

use std::time::Duration;

use tutio_core::Store;
use tutio_core::rt::{self, Elapsed, Instant};
use tutio_core::store::SEEDED_PROFILE as P;
use wasm_bindgen_test::wasm_bindgen_test;

/// 2026-01-01T00:00:00Z: any clock that works reads later than this.
const RECENT: i64 = 1_767_225_600;

#[wasm_bindgen_test]
fn the_database_opens_and_stamps_writes_with_the_time() {
    let store = Store::open_in_memory().unwrap();
    store
        .add_to_library(P, "tt0111161", "movie", "The Shawshank Redemption", None)
        .unwrap();
    let item = store.library(P).unwrap().pop().unwrap();
    assert_eq!(item.meta_id, "tt0111161");
    assert!(item.added_at > RECENT, "added at {}", item.added_at);
}

#[wasm_bindgen_test]
fn lists_get_random_distinct_ids() {
    let store = Store::open_in_memory().unwrap();
    let a = store.create_list(P, "Weekend").unwrap();
    let b = store.create_list(P, "Later").unwrap();
    assert_eq!(a.uid.len(), 32);
    assert_ne!(a.uid, b.uid);
}

#[wasm_bindgen_test]
async fn timers_wait_and_time_limits_cut() {
    let started = Instant::now();
    rt::sleep(Duration::from_millis(30)).await;
    assert!(started.elapsed() >= Duration::from_millis(25));

    let slow = rt::timeout(Duration::from_millis(20), rt::sleep(Duration::from_secs(5))).await;
    assert_eq!(slow, Err(Elapsed));
    assert!(started.elapsed() < Duration::from_secs(2));

    let quick = rt::timeout(Duration::from_secs(5), async { 7 }).await;
    assert_eq!(quick, Ok(7));
    let past = rt::timeout_at(Instant::now(), async { 8 }).await;
    assert_eq!(past, Ok(8), "a ready future wins even at the deadline");
}

#[wasm_bindgen_test]
fn tmdb_rests_after_failures_in_a_row() {
    use tutio_core::tmdb_service::{GIVE_UP_AFTER, TmdbService};
    let service = TmdbService::new(None);
    for _ in 0..GIVE_UP_AFTER {
        let failed: Option<u32> =
            service.tally(Err(tutio_core::Error::Status("https://x/".into(), 503)));
        assert_eq!(failed, None);
    }
    // The breaker reads the monotonic clock: std's would trap here.
    let store = std::sync::Mutex::new(Store::open_in_memory().unwrap());
    let kid = store
        .lock()
        .unwrap()
        .create_profile("Kid", "#fff", None)
        .unwrap()
        .id;
    store.lock().unwrap().set_account_kids(kid, true).unwrap();
    assert_eq!(
        service.kids_status(&store, kid).blocked,
        Some(tutio_core::tmdb_service::KidsBlock::NoTmdb)
    );
}

#[wasm_bindgen_test]
async fn a_kids_profile_without_tmdb_sees_nothing() {
    use tutio_core::tmdb_service::{TitleRef, TmdbService};
    let service = TmdbService::new(None);
    let store = std::sync::Mutex::new(Store::open_in_memory().unwrap());
    let kid = store
        .lock()
        .unwrap()
        .create_profile("Kid", "#fff", None)
        .unwrap()
        .id;
    store.lock().unwrap().set_account_kids(kid, true).unwrap();
    let kept = service
        .kids_keep(&store, kid, vec![1, 2], |_| {
            TitleRef::new("movie", "tt1", None)
        })
        .await;
    assert!(kept.is_empty());
}
