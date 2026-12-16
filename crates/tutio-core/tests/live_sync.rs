//! End-to-end check of accounts and sync against a real backend. Skipped unless
//! `TUTIO_LIVE_URL` and `TUTIO_LIVE_KEY` are set; creates a throwaway account, syncs it
//! between two "devices" and deletes it again.
//!
//!   TUTIO_LIVE_URL=https://<ref>.supabase.co TUTIO_LIVE_KEY=sb_publishable_... \
//!     cargo test -p tutio-core --test live_sync -- --ignored --nocapture

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tutio_core::Store;
use tutio_core::sync::{Cloud, sync_once};

#[tokio::test]
#[ignore = "talks to a live backend"]
async fn account_and_sync_round_trip() {
    let (Ok(url), Ok(key)) = (
        std::env::var("TUTIO_LIVE_URL"),
        std::env::var("TUTIO_LIVE_KEY"),
    ) else {
        eprintln!("TUTIO_LIVE_URL / TUTIO_LIVE_KEY not set: skipping");
        return;
    };
    let cloud = Cloud { url, anon_key: key };
    let http = reqwest::Client::new();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let email = format!("tutio-live-{nonce:x}@example.com");
    let password = format!("pw-{nonce:x}-Live");

    // Device A: a new account with one extra profile and a saved film.
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let session_a = cloud
        .sign_up(&http, &email, &password, "en")
        .await
        .expect("sign up");
    {
        let store = a.lock().unwrap();
        let ana = store.create_profile("Ana", "#8CA0C8", None).unwrap();
        store
            .add_to_library(ana.id, "tt1727587", "movie", "Sintel", None)
            .unwrap();
    }
    let result = async {
        let pushed = sync_once(&http, &cloud, &session_a, &a)
            .await
            .expect("sync A")
            .report;
        eprintln!("device A: {pushed:?}");

        // Device B: same account on a fresh install sees the profile and the film.
        let b = Mutex::new(Store::open_in_memory().unwrap());
        let session_b = cloud
            .sign_in(&http, &email, &password)
            .await
            .expect("sign in");
        let pulled = sync_once(&http, &cloud, &session_b, &b)
            .await
            .expect("sync B")
            .report;
        eprintln!("device B: {pulled:?}");
        let library = {
            let store = b.lock().unwrap();
            let profiles = store.profiles().unwrap();
            let ana = profiles
                .iter()
                .find(|p| p.name == "Ana")
                .expect("profile reached device B");
            store.library(ana.id).unwrap()
        };
        assert!(
            library.iter().any(|i| i.meta_id == "tt1727587"),
            "library item reached device B"
        );

        // A wrong password is refused.
        assert!(
            cloud
                .sign_in(&http, &email, "not-the-password")
                .await
                .is_err()
        );
        let refreshed = cloud.refresh(&http, &session_b).await.expect("refresh");
        assert_eq!(refreshed.user_id, session_a.user_id);
    }
    .await;

    // Always clean up, then report.
    cloud
        .delete_account(&http, &session_a)
        .await
        .expect("delete account");
    assert!(
        cloud.sign_in(&http, &email, &password).await.is_err(),
        "deleted account can no longer sign in"
    );
    result
}

/// A device reading a long history while another keeps rewriting its oldest rows gets every
/// row: those rewrites move rows to the end of the cloud's order, which made offset paging
/// skip the rows that slid into their place.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn paging_misses_nothing_while_another_device_writes() {
    let (Ok(url), Ok(key)) = (
        std::env::var("TUTIO_LIVE_URL"),
        std::env::var("TUTIO_LIVE_KEY"),
    ) else {
        eprintln!("TUTIO_LIVE_URL / TUTIO_LIVE_KEY not set: skipping");
        return;
    };
    let cloud = Cloud { url, anon_key: key };
    let http = reqwest::Client::new();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let email = format!("tutio-paging-{nonce:x}@example.com");
    let password = format!("pw-{nonce:x}-Live");
    const ROWS: usize = 3_000;

    let a = Mutex::new(Store::open_in_memory().unwrap());
    let session = cloud
        .sign_up(&http, &email, &password, "en")
        .await
        .expect("sign up");
    {
        let st = a.lock().unwrap();
        let me = st.profiles().unwrap()[0].id;
        for i in 0..ROWS {
            st.add_to_library(me, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
    }
    sync_once(&http, &cloud, &session, &a).await.expect("push");

    let result = async {
        // Device C holds the same rows and keeps rewriting the oldest ones.
        let c = Mutex::new(Store::open_in_memory().unwrap());
        sync_once(&http, &cloud, &session, &c)
            .await
            .expect("pull C");
        let stop = std::sync::atomic::AtomicBool::new(false);
        let writer = async {
            let mut round = 0;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                {
                    let st = c.lock().unwrap();
                    let me = st.profiles().unwrap()[0].id;
                    for i in 0..40 {
                        st.add_to_library(
                            me,
                            &format!("tt{i:07}"),
                            "movie",
                            &format!("Film {round}"),
                            None,
                        )
                        .unwrap();
                    }
                }
                sync_once(&http, &cloud, &session, &c)
                    .await
                    .expect("push C");
                round += 1;
            }
            round
        };
        let readers = async {
            let mut counts = Vec::new();
            for _ in 0..5 {
                let b = Mutex::new(Store::open_in_memory().unwrap());
                sync_once(&http, &cloud, &session, &b)
                    .await
                    .expect("pull B");
                let st = b.lock().unwrap();
                let me = st.profiles().unwrap()[0].id;
                counts.push(st.library(me).unwrap().len());
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            counts
        };
        let (rounds, counts) = tokio::join!(writer, readers);
        eprintln!("writer rounds: {rounds}, rows seen by each fresh device: {counts:?}");
        assert!(counts.iter().all(|&n| n == ROWS), "{counts:?}");
    }
    .await;

    cloud
        .delete_account(&http, &session)
        .await
        .expect("delete account");
    result
}
