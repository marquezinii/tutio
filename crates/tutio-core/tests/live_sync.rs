//! End-to-end check of accounts and sync against a real backend. Skipped unless
//! `TUTIO_LIVE_URL` and `TUTIO_LIVE_KEY` are set; creates a throwaway account, syncs it
//! between two "devices" and deletes it again.
//!
//!   TUTIO_LIVE_URL=https://<ref>.supabase.co TUTIO_LIVE_KEY=sb_publishable_... \
//!     cargo test -p tutio-core --test live_sync -- --ignored --nocapture
//!
//! Sign-up emails a code: against the local stack it is read from Mailpit
//! (`TUTIO_LIVE_MAIL`, default http://127.0.0.1:54324). The server allows 3 sign-ups an hour
//! per address; locally, empty `public.tutio_signup_log` between runs.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tutio_core::Store;
use tutio_core::sync::{Cloud, Session, SignUp, sync_once};

fn mail_url() -> String {
    std::env::var("TUTIO_LIVE_MAIL").unwrap_or_else(|_| "http://127.0.0.1:54324".into())
}

/// Messages Mailpit holds for an address, newest first.
async fn mails_to(http: &reqwest::Client, email: &str) -> Vec<Value> {
    let query: String =
        url::form_urlencoded::byte_serialize(format!("to:\"{email}\"").as_bytes()).collect();
    let url = format!("{}/api/v1/search?query={query}", mail_url());
    let found: Value = http
        .get(&url)
        .send()
        .await
        .expect("mailpit")
        .json()
        .await
        .expect("mailpit json");
    found["messages"].as_array().cloned().unwrap_or_default()
}

/// The code in the newest email to `email` (its subject ends with it).
async fn emailed_code(http: &reqwest::Client, email: &str) -> String {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(subject) = mails_to(http, email)
            .await
            .first()
            .and_then(|m| m["Subject"].as_str().map(str::to_owned))
        {
            let code: String = subject
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect();
            if code.len() >= 6 {
                return code.chars().rev().collect();
            }
        }
        assert!(Instant::now() < until, "no code emailed to {email}");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// A new account, whichever sign-up the server runs.
async fn new_account(
    cloud: &Cloud,
    http: &reqwest::Client,
    email: &str,
    password: &str,
) -> Session {
    match cloud
        .sign_up(http, email, password, "en")
        .await
        .expect("sign up")
    {
        SignUp::SignedIn(s) => s,
        SignUp::CodeSent => {
            let code = emailed_code(http, email).await;
            cloud
                .confirm_sign_up(http, email, &code, password)
                .await
                .expect("confirm sign-up")
        }
    }
}

#[tokio::test]
#[ignore = "talks to a live backend"]
async fn signing_up_never_tells_whether_an_address_is_taken() {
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
    let email = format!("tutio-taken-{nonce:x}@example.com");
    let password = format!("pw-{nonce:x}-Live");

    let t = Instant::now();
    let first = cloud
        .sign_up(&http, &email, &password, "en")
        .await
        .expect("sign up");
    let first_took = t.elapsed();
    let SignUp::CodeSent = first else {
        eprintln!("server creates accounts at once (old sign-up): skipping");
        return;
    };
    // Nothing exists until the code is typed: the password doesn't sign in yet.
    assert!(cloud.sign_in(&http, &email, &password).await.is_err());
    let code = emailed_code(&http, &email).await;
    let session = cloud
        .confirm_sign_up(&http, &email, &code, &password)
        .await
        .expect("confirm");
    assert_eq!(session.email, email);

    let result = async {
        // The address is taken now: same answer, about the same time, and no email.
        let t = Instant::now();
        let again = cloud
            .sign_up(&http, &email, "another-password", "en")
            .await
            .expect("second sign-up answers like the first");
        let again_took = t.elapsed();
        assert!(matches!(again, SignUp::CodeSent));
        assert!(
            first_took >= Duration::from_millis(2400) && again_took >= Duration::from_millis(2400)
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        // One email in all: the code. No second one for the taken address, and no "password
        // changed" for a brand-new account.
        let mails = mails_to(&http, &email).await;
        assert_eq!(mails.len(), 1, "only the code: {mails:?}");
        // Once finished, the sign-up function can't set the password again (that path sends
        // no "password changed" email, so it is only for the first one).
        let again = http
            .post(format!("{}/functions/v1/tutio-signup", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&cloud.anon_key)
            .json(&serde_json::json!({
                "action": "finish",
                "access_token": session.access_token,
                "password": "silently-changed",
            }))
            .send()
            .await
            .expect("finish again");
        assert!(!again.status().is_success());
        assert!(
            cloud
                .sign_in(&http, &email, "silently-changed")
                .await
                .is_err()
        );
        // The account and its password are untouched.
        assert!(
            cloud
                .sign_in(&http, &email, "another-password")
                .await
                .is_err()
        );
        cloud
            .sign_in(&http, &email, &password)
            .await
            .expect("sign in");
        // A wrong code doesn't finish anything.
        let other = format!("tutio-wrong-{nonce:x}@example.com");
        cloud
            .sign_up(&http, &other, &password, "en")
            .await
            .expect("sign up");
        assert!(
            cloud
                .confirm_sign_up(&http, &other, "000000", &password)
                .await
                .is_err()
        );
        // A pending account that sets its password through "forgot password" instead is done
        // with sign-up: the quiet path refuses it afterwards.
        cloud
            .request_password_reset(&http, &other)
            .await
            .expect("reset");
        let reset_code = emailed_code(&http, &other).await;
        let other_session = cloud
            .reset_password(&http, &other, &reset_code, "via-reset-password")
            .await
            .expect("reset password");
        let quiet = http
            .post(format!("{}/functions/v1/tutio-signup", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&cloud.anon_key)
            .json(&serde_json::json!({
                "action": "finish",
                "access_token": other_session.access_token,
                "password": "quietly-changed",
            }))
            .send()
            .await
            .expect("finish after reset");
        assert!(!quiet.status().is_success());
        assert!(
            cloud
                .sign_in(&http, &other, "quietly-changed")
                .await
                .is_err()
        );
        cloud
            .sign_in(&http, &other, "via-reset-password")
            .await
            .expect("reset password works");
        cloud
            .delete_account(&http, &other_session)
            .await
            .expect("delete other");
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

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
    let session_a = new_account(&cloud, &http, &email, &password).await;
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
    let session = new_account(&cloud, &http, &email, &password).await;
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
