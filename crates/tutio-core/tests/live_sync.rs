//! End-to-end check of accounts and sync against a real backend. Skipped unless
//! `TUTIO_LIVE_URL` and `TUTIO_LIVE_KEY` are set; creates a throwaway account, syncs it
//! between two "devices" and deletes it again.
//!
//!   TUTIO_LIVE_URL=https://<ref>.supabase.co TUTIO_LIVE_KEY=sb_publishable_... \
//!     cargo test -p tutio-core --test live_sync -- --ignored --nocapture
//!
//! Sign-up emails a code: against the local stack it is read from Mailpit
//! (`TUTIO_LIVE_MAIL`, default http://127.0.0.1:54324). The server allows 3 new addresses an
//! hour per connection, fewer than a full run creates. Against the local stack, also set
//! `TUTIO_LIVE_SECRET_KEY` (`SECRET_KEY` in `supabase status -o env`): sign-ups then go one at
//! a time, each from an empty `public.tutio_signup_log`. Against a real backend leave it unset.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tutio_core::Store;
use tutio_core::store::{Progress, SeenMark};
use tutio_core::sync::{Cloud, Session, SignUp, sync_once};

/// The backend under test, or `None` (after saying so) when the run isn't set up for one.
fn live() -> Option<Cloud> {
    match (
        std::env::var("TUTIO_LIVE_URL"),
        std::env::var("TUTIO_LIVE_KEY"),
    ) {
        (Ok(url), Ok(key)) => Some(Cloud { url, anon_key: key }),
        _ => {
            eprintln!("TUTIO_LIVE_URL / TUTIO_LIVE_KEY not set: skipping");
            None
        }
    }
}

/// Something no other run used, for throwaway addresses.
fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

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

static SIGN_UPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Local stack only (`TUTIO_LIVE_SECRET_KEY` set): a turn to sign up, held until the guard
/// drops, starting from an empty sign-up log so the per-connection limits don't end the run.
async fn sign_up_turn(
    cloud: &Cloud,
    http: &reqwest::Client,
) -> Option<tokio::sync::MutexGuard<'static, ()>> {
    let key = std::env::var("TUTIO_LIVE_SECRET_KEY").ok()?;
    assert!(
        ["http://127.0.0.1:", "http://localhost:"]
            .iter()
            .any(|p| cloud.url.starts_with(p)),
        "TUTIO_LIVE_SECRET_KEY is for the local stack only"
    );
    let turn = SIGN_UPS.lock().await;
    let cleared = http
        .delete(format!(
            "{}/rest/v1/tutio_signup_log?at=not.is.null",
            cloud.url
        ))
        .header("apikey", key)
        .send()
        .await
        .expect("clear the sign-up log");
    assert!(
        cleared.status().is_success(),
        "clear the sign-up log: {}",
        cleared.status()
    );
    Some(turn)
}

/// A new account, whichever sign-up the server runs.
async fn new_account(
    cloud: &Cloud,
    http: &reqwest::Client,
    email: &str,
    password: &str,
) -> Session {
    let _turn = sign_up_turn(cloud, http).await;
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
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let nonce = nonce();
    let email = format!("tutio-taken-{nonce:x}@example.com");
    let password = format!("pw-{nonce:x}-Live");
    // Two new addresses below: one turn for the whole test.
    let _turn = sign_up_turn(&cloud, &http).await;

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
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let nonce = nonce();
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
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let nonce = nonce();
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

/// One upsert of `rows` into `table`, the way the app pushes a batch.
async fn upsert(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    table: &str,
    rows: &[Value],
) -> reqwest::Response {
    http.post(format!("{}/rest/v1/{table}", cloud.url))
        .header("apikey", &cloud.anon_key)
        .bearer_auth(&session.access_token)
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(rows)
        .send()
        .await
        .expect("push")
}

/// `Ok` when the server took the rows, what it answered when it refused them.
async fn taken(res: reqwest::Response) -> Result<(), String> {
    if res.status().is_success() {
        Ok(())
    } else {
        Err(res.text().await.unwrap_or_default())
    }
}

/// Rows of `table` the server still holds as live for one profile of this account.
async fn live_rows(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    table: &str,
    profile_uid: &str,
) -> usize {
    let rows: Vec<Value> = http
        .get(format!(
            "{}/rest/v1/{table}?profile_uid=eq.{profile_uid}&deleted=eq.false&select=profile_uid",
            cloud.url
        ))
        .header("apikey", &cloud.anon_key)
        .bearer_auth(&session.access_token)
        .send()
        .await
        .expect("rest")
        .json()
        .await
        .expect("rest json");
    rows.len()
}

/// A profile deleted on one device takes its library, progress and watched rows with it on
/// the server: left alive, they counted against the account's limits for good and every new
/// device downloaded them only to throw them away.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn deleting_a_profile_deletes_its_rows_on_the_server() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-cascade-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let bia = {
        let st = a.lock().unwrap();
        let bia = st.create_profile("Bia", "#8CA0C8", None).unwrap();
        for id in ["tt0000001", "tt0000002", "tt0000003"] {
            st.add_to_library(bia.id, id, "movie", "Film", None)
                .unwrap();
        }
        st.mark_seen(
            bia.id,
            &SeenMark {
                item_id: "tt0000001".into(),
                meta_id: "tt0000001".into(),
                meta_type: "movie".into(),
                name: "Film".into(),
                marked_at: 0,
            },
        )
        .unwrap();
        st.save_progress(
            bia.id,
            &Progress {
                video_id: "tt0000002".into(),
                meta_id: "tt0000002".into(),
                meta_type: "movie".into(),
                name: "Film".into(),
                poster: None,
                background: None,
                position_secs: 60.0,
                duration_secs: 6000.0,
                updated_at: 0,
                stream: None,
            },
        )
        .unwrap();
        bia
    };
    let result = async {
        sync_once(&http, &cloud, &session, &a).await.expect("push");
        assert_eq!(
            live_rows(&http, &cloud, &session, "library", &bia.uid).await,
            3
        );
        assert_eq!(
            live_rows(&http, &cloud, &session, "watched", &bia.uid).await,
            1
        );
        assert_eq!(
            live_rows(&http, &cloud, &session, "progress", &bia.uid).await,
            1
        );
        a.lock().unwrap().delete_profile(bia.id).unwrap();
        let out = sync_once(&http, &cloud, &session, &a)
            .await
            .expect("push delete");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        for table in ["library", "watched", "progress"] {
            assert_eq!(
                live_rows(&http, &cloud, &session, table, &bia.uid).await,
                0,
                "{table} rows of the deleted profile are still live"
            );
        }
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// Sends library rows `from..to` of one profile the way the app pushes a batch (one upsert),
/// and returns how long the server took.
async fn push_library(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    profile_uid: &str,
    from: usize,
    to: usize,
) -> Result<Duration, String> {
    let rows: Vec<Value> = (from..to)
        .map(|i| {
            serde_json::json!({
                "profile_uid": profile_uid, "meta_id": format!("tt{i:07}"), "meta_type": "movie",
                "name": "Film", "added_at": 1, "updated_at": 1, "deleted": false,
            })
        })
        .collect();
    let t = Instant::now();
    let res = upsert(http, cloud, session, "library", &rows).await;
    let took = t.elapsed();
    taken(res).await.map(|()| took)
}

/// The row limit is checked once per pushed batch: checked per row, every row of a 500-row
/// batch counted the whole account, and near the limit one batch could outlast the server's
/// statement timeout and stop that table from ever syncing again.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn a_push_near_the_cap_lands_quickly() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-cap-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let me = "cap-test-profile";
    let result = async {
        let small = push_library(&http, &cloud, &session, me, 0, 500)
            .await
            .unwrap();
        for from in (500..19_000).step_by(500) {
            push_library(&http, &cloud, &session, me, from, from + 500)
                .await
                .unwrap();
        }
        let near = push_library(&http, &cloud, &session, me, 19_000, 19_500)
            .await
            .unwrap();
        eprintln!("500 rows on a new account: {small:?}; at 19,000 rows: {near:?}");
        assert!(
            near < small * 3 / 2 + Duration::from_millis(200),
            "near the cap {near:?}, new account {small:?}"
        );
        // Updating rows already there never trips the limit; adding past it does.
        push_library(&http, &cloud, &session, me, 0, 500)
            .await
            .unwrap();
        let err = push_library(&http, &cloud, &session, me, 19_500, 20_500)
            .await
            .unwrap_err();
        assert!(err.contains("row limit reached for library"), "{err}");
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// A profile deleted on a device that was offline still takes rows another device wrote for it
/// in the meantime (newer than the deletion), and rows that reach the server for a profile it
/// already deleted arrive deleted. The app drops all of a deleted profile's rows whatever their
/// dates; the server must not keep any of them live.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn rows_written_around_a_profile_deletion_go_too() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-orphan-{n:x}@example.com");
    let password = format!("pw-{n:x}-Live");
    let session = new_account(&cloud, &http, &email, &password).await;
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let bia = a
        .lock()
        .unwrap()
        .create_profile("Bia", "#8CA0C8", None)
        .unwrap();
    {
        let st = a.lock().unwrap();
        for i in 0..3_000 {
            st.add_to_library(bia.id, &format!("tt{i:07}"), "movie", "Film", None)
                .unwrap();
        }
    }
    let result = async {
        sync_once(&http, &cloud, &session, &a)
            .await
            .expect("push A");
        // Device B has the profile too.
        let b = Mutex::new(Store::open_in_memory().unwrap());
        sync_once(&http, &cloud, &session, &b)
            .await
            .expect("pull B");
        // A deletes the profile while offline; afterwards B saves one more film for it.
        a.lock().unwrap().delete_profile(bia.id).unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        {
            let st = b.lock().unwrap();
            let bid = st
                .profiles()
                .unwrap()
                .into_iter()
                .find(|p| p.uid == bia.uid)
                .unwrap()
                .id;
            st.add_to_library(bid, "tt9999999", "movie", "Later", None)
                .unwrap();
        }
        sync_once(&http, &cloud, &session, &b)
            .await
            .expect("push B");
        let t = Instant::now();
        let out = sync_once(&http, &cloud, &session, &a)
            .await
            .expect("push A's deletion");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        eprintln!("deleting a profile with 3,001 rows: {:?}", t.elapsed());
        assert_eq!(
            live_rows(&http, &cloud, &session, "library", &bia.uid).await,
            0
        );
        // A row that arrives after the deletion (a device between its pull and its push).
        push_library(&http, &cloud, &session, &bia.uid, 5_000, 5_001)
            .await
            .unwrap();
        assert_eq!(
            live_rows(&http, &cloud, &session, "library", &bia.uid).await,
            0
        );
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

async fn push_profiles(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    names: std::ops::Range<usize>,
    deleted: bool,
    updated_at: i64,
) -> Result<(), String> {
    let rows: Vec<Value> = names
        .map(|i| {
            serde_json::json!({
                "uid": format!("p{i}"), "name": format!("P{i}"), "position": i,
                "updated_at": updated_at, "deleted": deleted,
            })
        })
        .collect();
    taken(upsert(http, cloud, session, "profiles", &rows).await).await
}

async fn live_profiles(http: &reqwest::Client, cloud: &Cloud, session: &Session) -> usize {
    http.get(format!(
        "{}/rest/v1/profiles?select=uid&deleted=eq.false",
        cloud.url
    ))
    .header("apikey", &cloud.anon_key)
    .bearer_auth(&session.access_token)
    .send()
    .await
    .expect("read")
    .json::<Vec<Value>>()
    .await
    .expect("rows")
    .len()
}

/// Bringing deleted rows back to life counts against the limit like adding new ones: else an
/// account could keep a few live rows and many deleted ones, then revive them all.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn reviving_deleted_rows_counts_against_the_cap() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-revive-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let result = async {
        // At the limit of 8 live profiles, plus 4 deleted ones.
        push_profiles(&http, &cloud, &session, 0..8, false, 1)
            .await
            .unwrap();
        push_profiles(&http, &cloud, &session, 8..12, true, 1)
            .await
            .unwrap();
        // Newer than the deletion: a real revive (a tie keeps the deletion).
        let err = push_profiles(&http, &cloud, &session, 8..12, false, 2)
            .await
            .unwrap_err();
        assert!(err.contains("row limit reached for profiles"), "{err}");
        assert_eq!(live_profiles(&http, &cloud, &session).await, 8);
        // Editing live rows at the limit still works.
        push_profiles(&http, &cloud, &session, 0..8, false, 2)
            .await
            .unwrap();
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// Pushes that each fit but together go past the limit (two devices at once) don't both land.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn concurrent_pushes_stay_under_the_cap() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-race-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let result = async {
        for round in 0..5 {
            let base = round * 100;
            let pushes = (0..4).map(|k| {
                push_profiles(
                    &http,
                    &cloud,
                    &session,
                    base + k * 3..base + k * 3 + 3,
                    false,
                    1,
                )
            });
            futures::future::join_all(pushes).await;
            let live = live_profiles(&http, &cloud, &session).await;
            assert!(live <= 8, "round {round}: {live} live profiles");
            // Back to none for the next round.
            push_profiles(&http, &cloud, &session, base..base + 12, true, 1)
                .await
                .unwrap();
        }
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// Library rows `from..to` padded to the column limits, the way someone filling the database
/// would send them, dated `at`.
async fn push_padded_library(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    from: usize,
    to: usize,
    at: i64,
) -> Result<(), String> {
    let rows: Vec<Value> = (from..to)
        .map(|i| {
            serde_json::json!({
                "profile_uid": "budget", "meta_id": format!("tt{i:07}"), "meta_type": "movie",
                "name": format!("{i:0>300}"), "poster": format!("{i:0>1000}"),
                "added_at": 1, "updated_at": at, "deleted": false,
            })
        })
        .collect();
    taken(upsert(http, cloud, session, "library", &rows).await).await
}

/// One account can't take a big share of the database: rows count by size too (8 MB of
/// library), and deletion markers keep only their key (20261219000000).
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn an_account_has_a_byte_budget_and_deletions_keep_only_their_key() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-bytes-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let result = async {
        // ~1.4 KB a row: 5,000 rows fit, a few thousand more don't, far below the row cap.
        for from in (0..5_000).step_by(500) {
            push_padded_library(&http, &cloud, &session, from, from + 500, 1)
                .await
                .unwrap();
        }
        let mut refused = None;
        for from in (5_000..8_000).step_by(500) {
            if let Err(e) = push_padded_library(&http, &cloud, &session, from, from + 500, 1).await
            {
                refused = Some(e);
                break;
            }
        }
        let err = refused.expect("the byte budget was never reached");
        assert!(err.contains("row limit reached for library"), "{err}");

        // Deleting frees the space: markers come back with the key only.
        let deleted: Vec<Value> = (0..2_000)
            .map(|i| {
                serde_json::json!({
                    "profile_uid": "budget", "meta_id": format!("tt{i:07}"), "meta_type": "movie",
                    "name": "still here", "poster": "http://still.here", "added_at": 1,
                    "updated_at": 2, "deleted": true,
                })
            })
            .collect();
        for chunk in deleted.chunks(500) {
            let res = upsert(&http, &cloud, &session, "library", chunk).await;
            assert!(res.status().is_success(), "deleting at the limit");
        }
        let marker: Vec<Value> = http
            .get(format!(
                "{}/rest/v1/library?meta_id=eq.tt0000001&select=name,poster,deleted",
                cloud.url
            ))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .send()
            .await
            .expect("rest")
            .json()
            .await
            .expect("rest json");
        assert_eq!(
            marker,
            [serde_json::json!({"name": "", "poster": null, "deleted": true})]
        );
        // With that space freed, full-size rows fit again.
        push_padded_library(&http, &cloud, &session, 0, 500, 3)
            .await
            .unwrap();
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// The sign-up throttle takes requests one at a time: a burst of parallel calls from one
/// connection gets through only as many times as the limits allow (3 new addresses an hour).
/// Without a lock every call counted before any recorded, and the whole burst got through.
/// Local stack only: it needs the secret key to call the throttle directly.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn a_burst_of_sign_ups_cannot_outrun_the_throttle() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let Some(_turn) = sign_up_turn(&cloud, &http).await else {
        eprintln!("TUTIO_LIVE_SECRET_KEY not set: skipping");
        return;
    };
    let key = std::env::var("TUTIO_LIVE_SECRET_KEY").unwrap();
    let ip = format!("203.0.113.{}", nonce() % 200 + 1);
    let calls = (0..60).map(|i| {
        let (http, cloud, key, ip) = (&http, &cloud, &key, &ip);
        async move {
            let res = http
                .post(format!("{}/rest/v1/rpc/tutio_signup_allowed", cloud.url))
                .header("apikey", key)
                .bearer_auth(key)
                .json(&serde_json::json!({
                    "p_ip": ip,
                    "p_net": ip,
                    "p_email": format!("burst-{i}-{}@example.com", nonce()),
                }))
                .send()
                .await
                .expect("throttle call");
            assert!(res.status().is_success(), "{}", res.status());
            res.json::<bool>().await.expect("a boolean")
        }
    });
    let allowed = futures::future::join_all(calls)
        .await
        .into_iter()
        .filter(|ok| *ok)
        .count();
    assert_eq!(allowed, 3, "3 new addresses an hour per connection");
}

/// The account's add-on rows as the server holds them: (address, deleted), by address.
async fn addon_rows(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
) -> Vec<(String, bool)> {
    let rows: Vec<Value> = http
        .get(format!(
            "{}/rest/v1/addons?select=transport_url,deleted&order=transport_url",
            cloud.url
        ))
        .header("apikey", &cloud.anon_key)
        .bearer_auth(&session.access_token)
        .send()
        .await
        .expect("rest")
        .json()
        .await
        .expect("rest json");
    rows.iter()
        .map(|r| {
            (
                r["transport_url"].as_str().unwrap().to_owned(),
                r["deleted"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// One sync, then what the app does with the add-ons it leaves to install (the manifest is
/// made up here: no add-on server is asked).
async fn sync_and_install(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    store: &Mutex<Store>,
) {
    let outcome = sync_once(http, cloud, session, store).await.expect("sync");
    assert!(outcome.push_error.is_none(), "{:?}", outcome.push_error);
    let st = store.lock().unwrap();
    for row in &outcome.install {
        let addon: tutio_core::Addon = serde_json::from_value(serde_json::json!({
            "transportUrl": tutio_core::addon::normalize_transport_url(&row.transport_url).unwrap(),
            "manifest": { "id": "live.x", "version": "1.0.0", "name": "X", "resources": [], "types": [] }
        }))
        .unwrap();
        st.upsert_addon(&addon).unwrap();
        st.adopt_synced_addon(row).unwrap();
        st.drop_pending_addon(&session.user_id, &row.transport_url)
            .unwrap();
    }
}

fn installed(store: &Mutex<Store>, url: &str) -> bool {
    let addons = store.lock().unwrap().addons().unwrap();
    addons.iter().any(|a| a.transport_url == url)
}

/// Another app wrote an add-on under its own spelling of the address (`…/manifest.json/`).
/// A device installs it under this app's spelling, then retires the other row and sends its
/// own, dated after it. The retired row comes back in the next pulls (they overlap): it must
/// not take the add-on away, here or on a device that joins later.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn an_addon_under_another_spelling_ends_as_one_live_row_everywhere() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-spelling-{n:x}@example.com");
    let password = format!("pw-{n:x}-Live");
    let session = new_account(&cloud, &http, &email, &password).await;
    let spelt = format!("https://addon-{n:x}.example/manifest.json/");
    let normal = spelt.trim_end_matches('/').to_owned();

    let result = async {
        taken(
            upsert(
                &http,
                &cloud,
                &session,
                "addons",
                &[serde_json::json!({
                    "transport_url": spelt, "position": 0, "enabled": true,
                    "updated_at": 5, "deleted": false
                })],
            )
            .await,
        )
        .await
        .expect("the other app's row");

        // Device A installs it, and its next sync sends the add-on and retires the old row.
        let a = Mutex::new(Store::open_in_memory().unwrap());
        sync_and_install(&http, &cloud, &session, &a).await;
        assert!(installed(&a, &normal));
        assert_eq!(
            addon_rows(&http, &cloud, &session).await,
            [(spelt.clone(), false)],
            "nothing is retired before the add-on is installed"
        );
        sync_and_install(&http, &cloud, &session, &a).await;
        assert_eq!(
            addon_rows(&http, &cloud, &session).await,
            [(normal.clone(), false), (spelt.clone(), true)]
        );

        // The rows it sent come back in its next pulls: the add-on stays.
        for _ in 0..2 {
            sync_and_install(&http, &cloud, &session, &a).await;
            assert!(installed(&a, &normal));
        }

        // A device that joins now installs it once, and changes nothing on the server.
        let b = Mutex::new(Store::open_in_memory().unwrap());
        let session_b = cloud
            .sign_in(&http, &email, &password)
            .await
            .expect("sign in");
        sync_and_install(&http, &cloud, &session_b, &b).await;
        sync_and_install(&http, &cloud, &session_b, &b).await;
        assert!(installed(&b, &normal));
        assert_eq!(
            b.lock().unwrap().addons().unwrap().len(),
            a.lock().unwrap().addons().unwrap().len()
        );
        assert_eq!(
            addon_rows(&http, &cloud, &session).await,
            [(normal.clone(), false), (spelt.clone(), true)]
        );
    }
    .await;

    cloud
        .delete_account(&http, &session)
        .await
        .expect("delete account");
    result
}

/// What the account's web page does to a profile: changes only the columns given (`pin`,
/// `kids`), leaving `updated_at` alone. The answer's status and body.
async fn web_page_sets(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    uid: &str,
    change: Value,
) -> (u16, String) {
    let res = http
        .patch(format!("{}/rest/v1/profiles?uid=eq.{uid}", cloud.url))
        .header("apikey", &cloud.anon_key)
        .bearer_auth(&session.access_token)
        .header("Prefer", "return=minimal")
        .json(&change)
        .send()
        .await
        .expect("patch");
    (res.status().as_u16(), res.text().await.unwrap_or_default())
}

/// The server's copy of one profile row.
async fn server_profile(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    uid: &str,
) -> Value {
    let rows: Vec<Value> = http
        .get(format!(
            "{}/rest/v1/profiles?uid=eq.{uid}&select=*",
            cloud.url
        ))
        .header("apikey", &cloud.anon_key)
        .bearer_auth(&session.access_token)
        .send()
        .await
        .expect("read")
        .json()
        .await
        .expect("rows");
    rows.into_iter().next().expect("profile on the server")
}

/// The PIN (docs/domain-model.md's vector) and the kids mark set on the web page reach every
/// device and survive their edits, this version's and an older one's (which knows neither column).
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn a_pin_and_kids_mark_set_on_the_web_page_reach_devices_and_survive_their_edits() {
    const VECTOR: &str = "pbkdf2-sha256$100000$AAECAwQFBgcICQoLDA0ODw==$hp5sg1DFvrCsw5n7qsO2DSIEM4lrJqZHc00NjxWG4fo=";
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-pin-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let kid = a
        .lock()
        .unwrap()
        .create_profile("Kid", "#8CA0C8", None)
        .unwrap();
    let result = async {
        sync_once(&http, &cloud, &session, &a).await.expect("push");
        let (status, body) = web_page_sets(
            &http,
            &cloud,
            &session,
            &kid.uid,
            serde_json::json!({ "pin": "1234" }),
        )
        .await;
        assert_eq!(status, 400, "a PIN in clear is refused: {body}");
        let (status, body) = web_page_sets(
            &http,
            &cloud,
            &session,
            &kid.uid,
            serde_json::json!({ "pin": VECTOR, "kids": true }),
        )
        .await;
        assert!(status < 300, "{status} {body}");

        // Device A renames the profile meanwhile: its pull brings the PIN, its push the name.
        a.lock()
            .unwrap()
            .update_profile(kid.id, "Kiddo", "#8CA0C8", None)
            .unwrap();
        let out = sync_once(&http, &cloud, &session, &a).await.expect("sync");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        let row = server_profile(&http, &cloud, &session, &kid.uid).await;
        assert_eq!(row["name"], "Kiddo");
        assert_eq!(row["pin"], VECTOR, "the device's push left the PIN alone");
        assert_eq!(row["kids"], true, "and the kids mark");
        assert!(
            a.lock()
                .unwrap()
                .profiles()
                .unwrap()
                .iter()
                .any(|p| p.uid == kid.uid && p.locked && p.kids)
        );
        let pin = a.lock().unwrap().profile_pin(kid.id).unwrap().unwrap();
        assert!(tutio_core::store::verify_pin(&pin, "1234"));

        // An older app pushes the row as it knows it, newer, without the column.
        let old_shape = serde_json::json!([{
            "uid": kid.uid, "name": "Old app", "color": "#8CA0C8", "avatar": null,
            "position": 1, "updated_at": row["updated_at"].as_i64().unwrap() + 5, "deleted": false,
        }]);
        let res = http
            .post(format!("{}/rest/v1/profiles", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&old_shape)
            .send()
            .await
            .expect("old push");
        assert!(res.status().is_success());
        let row = server_profile(&http, &cloud, &session, &kid.uid).await;
        assert_eq!(
            (
                row["name"].as_str(),
                row["pin"].as_str(),
                row["kids"].as_bool()
            ),
            (Some("Old app"), Some(VECTOR), Some(true))
        );

        // A new device gets the profile locked.
        let b = Mutex::new(Store::open_in_memory().unwrap());
        sync_once(&http, &cloud, &session, &b)
            .await
            .expect("sync B");
        assert!(
            b.lock()
                .unwrap()
                .profiles()
                .unwrap()
                .iter()
                .any(|p| p.uid == kid.uid && p.locked && p.kids)
        );

        // Deleted on one device, then brought back by another that hadn't heard of it: its PIN
        // and kids mark come back with it.
        let old_shape = |deleted: bool, later: i64| {
            serde_json::json!([{
                "uid": kid.uid, "name": "Old app", "color": "#8CA0C8", "avatar": null,
                "position": 1, "updated_at": row["updated_at"].as_i64().unwrap() + later,
                "deleted": deleted,
            }])
        };
        for (deleted, later) in [(true, 5), (false, 10)] {
            let res = http
                .post(format!("{}/rest/v1/profiles", cloud.url))
                .header("apikey", &cloud.anon_key)
                .bearer_auth(&session.access_token)
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .json(&old_shape(deleted, later))
                .send()
                .await
                .expect("push");
            assert!(res.status().is_success());
        }
        let back = server_profile(&http, &cloud, &session, &kid.uid).await;
        assert_eq!(back["pin"], VECTOR, "still locked");
        assert_eq!(back["kids"], true, "still a kids profile");

        // Removed on the web page: unlocked everywhere.
        web_page_sets(
            &http,
            &cloud,
            &session,
            &kid.uid,
            serde_json::json!({ "pin": null, "kids": false }),
        )
        .await;
        sync_once(&http, &cloud, &session, &b)
            .await
            .expect("sync B again");
        assert!(
            b.lock()
                .unwrap()
                .profiles()
                .unwrap()
                .iter()
                .all(|p| !p.locked && !p.kids)
        );
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// A profile's lists and their titles reach another device; deleting a list on one device
/// takes its titles everywhere, including one another device added meanwhile.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn lists_reach_other_devices_and_a_deleted_list_takes_its_titles() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-lists-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let item = |id: &str| tutio_core::store::LibraryItem {
        meta_id: id.into(),
        meta_type: "movie".into(),
        name: id.into(),
        poster: None,
        added_at: 0,
    };
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let b = Mutex::new(Store::open_in_memory().unwrap());
    let result = async {
        let (p, weekend) = {
            let st = a.lock().unwrap();
            let p = st.profiles().unwrap()[0].id;
            let weekend = st.create_list(p, "Weekend").unwrap();
            st.add_to_list(p, &weekend.uid, &item("tt1")).unwrap();
            st.add_to_list(p, &weekend.uid, &item("tt2")).unwrap();
            (p, weekend)
        };
        let out = sync_once(&http, &cloud, &session, &a)
            .await
            .expect("push A");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        sync_once(&http, &cloud, &session, &b)
            .await
            .expect("sync B");
        let pb = {
            let st = b.lock().unwrap();
            let pb = st.profiles().unwrap()[0].id;
            let lists = st.lists(pb).unwrap();
            assert_eq!(lists.len(), 1);
            assert_eq!((lists[0].name.as_str(), lists[0].items), ("Weekend", 2));
            pb
        };

        // B adds a title while A deletes the list; both sync: the list and all its titles go.
        b.lock()
            .unwrap()
            .add_to_list(pb, &weekend.uid, &item("tt3"))
            .unwrap();
        a.lock().unwrap().delete_list(p, &weekend.uid).unwrap();
        let out = sync_once(&http, &cloud, &session, &a)
            .await
            .expect("delete on A");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        let out = sync_once(&http, &cloud, &session, &b)
            .await
            .expect("B after");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        assert!(b.lock().unwrap().lists(pb).unwrap().is_empty());
        let live: Vec<Value> = http
            .get(format!(
                "{}/rest/v1/list_items?deleted=eq.false&select=meta_id",
                cloud.url
            ))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(live.is_empty(), "titles left live: {live:?}");
        let hollow: Vec<Value> = http
            .get(format!("{}/rest/v1/lists?select=name,deleted", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(hollow, [serde_json::json!({"name": "", "deleted": true})]);
        // A uid that could break a title's key is refused by the server.
        let res = http
            .post(format!("{}/rest/v1/lists", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .json(&serde_json::json!([{
                "profile_uid": "x", "uid": "a|b", "name": "Bad", "position": 0,
                "updated_at": 1, "deleted": false,
            }]))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 400);
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// "Get a code by email instead": an address without an account is answered like one with an
/// account (and no account is made), and the account's emailed code signs a new device in.
/// The code is read with the admin API (no email sent), so the local stack's hourly email
/// allowance is left for the sign-up tests. Local stack only: it needs the secret key.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn a_family_device_signs_in_with_an_emailed_code() {
    let Some(cloud) = live() else { return };
    let Ok(key) = std::env::var("TUTIO_LIVE_SECRET_KEY") else {
        eprintln!("TUTIO_LIVE_SECRET_KEY not set: skipping");
        return;
    };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-otp-{n:x}@example.com");
    let session = new_account(&cloud, &http, &email, &format!("pw-{n:x}-Live")).await;
    let result = async {
        // Nobody by that address: "sent", and still nobody.
        let stranger = format!("tutio-nobody-{n:x}@example.com");
        cloud
            .request_sign_in_code(&http, &stranger)
            .await
            .expect("an unknown address is answered like a known one");
        let users: Value = http
            .get(format!("{}/auth/v1/admin/users?per_page=1000", cloud.url))
            .header("apikey", &key)
            .bearer_auth(&key)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(
            !users.to_string().contains(&stranger),
            "asking for a code never makes an account"
        );

        let link: Value = http
            .post(format!("{}/auth/v1/admin/generate_link", cloud.url))
            .header("apikey", &key)
            .bearer_auth(&key)
            .json(&serde_json::json!({ "type": "magiclink", "email": email }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let code = link["email_otp"].as_str().expect("email_otp").to_owned();
        assert_eq!(
            cloud
                .sign_in_with_code(&http, &email, "00000000")
                .await
                .unwrap_err()
                .to_string(),
            "sync_code_invalid"
        );
        let joined = cloud
            .sign_in_with_code(&http, &email, &format!(" {code} "))
            .await
            .expect("the code signs in");
        assert_eq!(joined.user_id, session.user_id);
        // The new device syncs as the account.
        let b = Mutex::new(Store::open_in_memory().unwrap());
        let out = sync_once(&http, &cloud, &joined, &b).await.expect("sync");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
        // Each code works once.
        assert!(cloud.sign_in_with_code(&http, &email, &code).await.is_err());
    }
    .await;
    cloud.delete_account(&http, &session).await.expect("delete");
    result
}

/// The account page's own module (site/app/src/account.mjs), run by Node with this account:
/// `scripts/account-page-live.mjs <args>`. Its JSON answer, and whether the page accepted.
fn account_page(cloud: &Cloud, email: &str, password: &str, args: &[&str]) -> (bool, Value) {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/account-page-live.mjs"
    );
    let out = std::process::Command::new("node")
        .arg(script)
        .args(args)
        .env("TUTIO_LIVE_URL", &cloud.url)
        .env("TUTIO_LIVE_KEY", &cloud.anon_key)
        .env("ACCOUNT_EMAIL", email)
        .env("ACCOUNT_PASSWORD", password)
        .output()
        .expect("node runs the account page's module");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let answer: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|_| {
        panic!(
            "account page {args:?}: {stdout} {}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.success(), answer)
}

/// A new account, signed in. On the local stack (`TUTIO_LIVE_SECRET_KEY`) it is made with the
/// admin API, already confirmed: what is under test is what comes after, and the sign-up
/// function has its own tests. Elsewhere, the app's own sign-up.
async fn confirmed_account(
    cloud: &Cloud,
    http: &reqwest::Client,
    email: &str,
    password: &str,
) -> Session {
    let Ok(key) = std::env::var("TUTIO_LIVE_SECRET_KEY") else {
        return new_account(cloud, http, email, password).await;
    };
    let res = http
        .post(format!("{}/auth/v1/admin/users", cloud.url))
        .header("apikey", &key)
        .bearer_auth(&key)
        .json(&serde_json::json!({ "email": email, "password": password, "email_confirm": true }))
        .send()
        .await
        .expect("admin: create user");
    assert!(
        res.status().is_success(),
        "admin: create user {}",
        res.status()
    );
    cloud.sign_in(http, email, password).await.expect("sign in")
}

/// The server's copy of one account setting: (value, updated_at).
async fn server_setting(
    http: &reqwest::Client,
    cloud: &Cloud,
    session: &Session,
    key: &str,
) -> Option<(String, i64)> {
    let rows: Vec<Value> = http
        .get(format!(
            "{}/rest/v1/settings?key=eq.{key}&select=value,updated_at",
            cloud.url
        ))
        .header("apikey", &cloud.anon_key)
        .bearer_auth(&session.access_token)
        .send()
        .await
        .expect("read")
        .json()
        .await
        .expect("rows");
    rows.first().map(|r| {
        (
            r["value"].as_str().unwrap_or_default().to_owned(),
            r["updated_at"].as_i64().unwrap_or_default(),
        )
    })
}

/// What the account page writes (a PIN, a kids mark, the family lock), written by the page's
/// own JavaScript, reaches every device on its next pull; neither this version's push (with
/// everything marked changed) nor an older app's (which knows none of it) undoes it; and the
/// page deletes the account.
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn the_account_page_writes_reach_devices_and_survive_old_pushes() {
    use tutio_core::keys;
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-page-{n:x}@example.com");
    let password = format!("pw-{n:x}-Live");
    let session = confirmed_account(&cloud, &http, &email, &password).await;
    let page = |args: &[&str]| account_page(&cloud, &email, &password, args);
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let kid = a
        .lock()
        .unwrap()
        .create_profile("Kid", "#8CA0C8", None)
        .unwrap();
    // `family_locked` counts only on a device signed in to an account (R-ADD-4); `sync_once`
    // doesn't save the session the way the app does.
    let signed_in = |s: &Store| s.set_setting(keys::SYNC_SESSION, "{}").unwrap();
    signed_in(&a.lock().unwrap());
    let mut deleted = false;
    let result = async {
        sync_once(&http, &cloud, &session, &a)
            .await
            .expect("push A");
        // Device B joins while the lock is off, and keeps that copy.
        let (ok, off) = page(&["lock", "off"]);
        assert!(ok, "{off}");
        let b = Mutex::new(Store::open_in_memory().unwrap());
        signed_in(&b.lock().unwrap());
        sync_once(&http, &cloud, &session, &b)
            .await
            .expect("sync B");
        let old_lock_at = off["updatedAt"].as_i64().unwrap();
        assert_eq!(
            b.lock()
                .unwrap()
                .setting(keys::FAMILY_LOCK)
                .unwrap()
                .as_deref(),
            Some("0")
        );

        // The page: the household as the app sees it, then its writes.
        let (_, house) = page(&["household"]);
        let main = house["mainUid"].as_str().unwrap().to_owned();
        assert_ne!(main, kid.uid);
        let (ok, refused) = page(&["kids", &main, "on"]);
        assert_eq!(
            (ok, &refused),
            (false, &serde_json::json!({"error": "main_profile"}))
        );
        let (ok, refused) = page(&["pin", &kid.uid, "12"]);
        assert_eq!(
            (ok, &refused),
            (false, &serde_json::json!({"error": "pin_invalid"}))
        );
        for args in [
            &["pin", kid.uid.as_str(), "1234"][..],
            &["kids", kid.uid.as_str(), "on"],
            &["lock", "on"],
        ] {
            let (ok, answer) = page(args);
            assert!(ok, "{args:?}: {answer}");
        }
        let row = server_profile(&http, &cloud, &session, &kid.uid).await;
        let pin = row["pin"].as_str().expect("a PIN on the server").to_owned();
        assert!(tutio_core::store::verify_pin(&pin, "1234"), "{pin}");
        assert_eq!(row["kids"], true);
        let (lock, lock_at) = server_setting(&http, &cloud, &session, keys::FAMILY_LOCK)
            .await
            .unwrap();
        assert_eq!(lock, "1");
        assert!(lock_at > old_lock_at, "dated after the copy devices hold");

        // Device A pulls all three.
        sync_once(&http, &cloud, &session, &a)
            .await
            .expect("pull A");
        {
            let st = a.lock().unwrap();
            let local = st
                .profiles()
                .unwrap()
                .into_iter()
                .find(|p| p.uid == kid.uid)
                .unwrap();
            assert!(local.locked && st.is_kids(local.id).unwrap());
            assert_eq!(
                st.profile_pin(local.id).unwrap().as_deref(),
                Some(pin.as_str())
            );
            assert!(st.family_locked().unwrap());
            assert!(!st.may_change_addons(local.id).unwrap());
        }

        // An older app pushes what it knows: the profile, newer, without the page's columns,
        // and the lock as it last saw it.
        let res = http
            .post(format!("{}/rest/v1/profiles", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&serde_json::json!([{
                "uid": kid.uid, "name": "Old app", "color": "#8CA0C8", "avatar": null,
                "position": 1, "updated_at": row["updated_at"].as_i64().unwrap() + 5,
                "deleted": false,
            }]))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success());
        let res = http
            .post(format!("{}/rest/v1/settings", cloud.url))
            .header("apikey", &cloud.anon_key)
            .bearer_auth(&session.access_token)
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&serde_json::json!([{
                "key": keys::FAMILY_LOCK, "value": "0", "updated_at": old_lock_at,
            }]))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success());
        // This version's device B sends everything it holds again (as on a first upload).
        b.lock().unwrap().mark_all_dirty().unwrap();
        let out = sync_once(&http, &cloud, &session, &b)
            .await
            .expect("sync B");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);

        let row = server_profile(&http, &cloud, &session, &kid.uid).await;
        assert_eq!(row["pin"].as_str(), Some(pin.as_str()), "the PIN stays");
        assert_eq!(row["kids"], true, "the kids mark stays");
        assert_eq!(
            server_setting(&http, &cloud, &session, keys::FAMILY_LOCK)
                .await
                .map(|(v, _)| v)
                .as_deref(),
            Some("1"),
            "the lock stays"
        );
        {
            let st = b.lock().unwrap();
            assert!(st.family_locked().unwrap(), "B took the page's lock");
            let local = st
                .profiles()
                .unwrap()
                .into_iter()
                .find(|p| p.uid == kid.uid)
                .unwrap();
            assert!(local.locked && local.kids);
        }

        // Taken off on the page: off everywhere.
        for args in [
            &["pin", kid.uid.as_str(), "-"][..],
            &["kids", kid.uid.as_str(), "off"],
            &["lock", "off"],
        ] {
            let (ok, answer) = page(args);
            assert!(ok, "{args:?}: {answer}");
        }
        sync_once(&http, &cloud, &session, &a)
            .await
            .expect("pull A again");
        {
            let st = a.lock().unwrap();
            assert!(st.profiles().unwrap().iter().all(|p| !p.locked && !p.kids));
            assert!(!st.family_locked().unwrap());
        }

        // Deleting the account on the page: it can no longer sign in.
        let (ok, answer) = page(&["delete"]);
        assert!(ok, "{answer}");
        deleted = true;
        assert!(cloud.sign_in(&http, &email, &password).await.is_err());
    }
    .await;
    if !deleted {
        cloud.delete_account(&http, &session).await.expect("delete");
    }
    result
}

/// The profiles, preferences and history of the account page reach the devices, and theirs
/// reach the page (R-SET-6, R-SYNC-13).
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn the_account_page_runs_the_household_the_devices_follow() {
    use tutio_core::keys;
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-house-{n:x}@example.com");
    let password = format!("pw-{n:x}-Live");
    let session = confirmed_account(&cloud, &http, &email, &password).await;
    let page = |args: &[&str]| {
        let (ok, answer) = account_page(&cloud, &email, &password, args);
        assert!(ok, "{args:?}: {answer}");
        answer
    };
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let sync = async |s: &Mutex<Store>| {
        let out = sync_once(&http, &cloud, &session, s).await.expect("sync");
        assert!(out.push_error.is_none(), "{:?}", out.push_error);
    };
    let film = |id: &str, title: &str| Progress {
        video_id: id.into(),
        meta_id: title.into(),
        meta_type: "series".into(),
        name: title.into(),
        poster: None,
        background: None,
        position_secs: 600.0,
        duration_secs: 3000.0,
        updated_at: 0,
        stream: None,
    };
    let (main, main_uid) = {
        let st = a.lock().unwrap();
        let p = st.profiles().unwrap().remove(0);
        st.save_progress(p.id, &film("tt1:1:1", "tt1")).unwrap();
        st.save_progress(p.id, &film("tt2:1:1", "tt2")).unwrap();
        (p.id, p.uid)
    };
    sync(&a).await;
    // Signing in may have given the main profile the account's uid.
    let main_uid = a
        .lock()
        .unwrap()
        .profiles()
        .unwrap()
        .into_iter()
        .find(|p| p.id == main)
        .map_or(main_uid, |p| p.uid);

    // A profile made on the page is on the device, in the language picked for it.
    let bia = page(&["create", "Bia", "es"])["uid"]
        .as_str()
        .unwrap()
        .to_owned();
    page(&["prefs", &bia, r##"{"autoSkip":true,"subColor":"#FFE14D"}"##]);
    sync(&a).await;
    let local = {
        let st = a.lock().unwrap();
        let p = st
            .profiles()
            .unwrap()
            .into_iter()
            .find(|p| p.uid == bia)
            .expect("Bia on the device");
        assert_eq!(p.name, "Bia");
        assert_eq!(st.language(p.id).unwrap().as_deref(), Some("es"));
        let prefs = st.player_prefs(p.id).unwrap();
        assert_eq!(prefs["autoSkip"], true);
        assert_eq!(prefs["subColor"], "#FFE14D");
        assert!(!st.player_prefs(main).unwrap().contains_key("autoSkip"));
        // And what is changed on the device goes over the page's, field by field.
        let change = serde_json::json!({ "autoNext": false, "volume": 40 });
        st.save_player_prefs(p.id, change.as_object().unwrap().clone())
            .unwrap();
        st.save_progress(p.id, &film("tt3:1:1", "tt3")).unwrap();
        p.id
    };
    sync(&a).await;
    let house = page(&["household"]);
    let seen = house["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["uid"] == bia.as_str())
        .unwrap();
    assert_eq!(
        seen["prefs"],
        serde_json::json!({"lang": "es", "autoSkip": true, "subColor": "#FFE14D", "autoNext": false}),
        "the volume stays on the device"
    );

    // A title taken out of the history leaves "continue watching", and a device that sends
    // everything it holds doesn't bring it back.
    let b = Mutex::new(Store::open_in_memory().unwrap());
    sync(&b).await;
    let titles = |h: &Value| -> Vec<String> {
        let list = h.as_array().unwrap().iter();
        let mut ids: Vec<_> = list
            .map(|t| t["metaId"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(titles(&page(&["history", &main_uid])), ["tt1", "tt2"]);
    page(&["forget", &main_uid, "tt1"]);
    sync(&a).await;
    {
        let st = a.lock().unwrap();
        assert!(st.progress(main, "tt1:1:1").unwrap().is_none());
        assert!(st.progress(main, "tt2:1:1").unwrap().is_some());
        assert!(st.progress(local, "tt3:1:1").unwrap().is_some());
    }
    b.lock().unwrap().mark_all_dirty().unwrap();
    sync(&b).await;
    assert_eq!(titles(&page(&["history", &main_uid])), ["tt2"]);
    page(&["forget", &main_uid]);
    assert_eq!(titles(&page(&["history", &main_uid])), [""; 0]);
    assert_eq!(titles(&page(&["history", &bia])), ["tt3"]);

    // Deleted on the page: gone from the device, with its preferences, there and on the server.
    page(&["delete-profile", &bia]);
    let prefs_key = keys::profile_prefs(&bia);
    assert_eq!(
        server_setting(&http, &cloud, &session, &prefs_key).await,
        None
    );
    sync(&a).await;
    {
        let st = a.lock().unwrap();
        assert!(st.profiles().unwrap().iter().all(|p| p.uid != bia));
        assert_eq!(st.setting(&prefs_key).unwrap(), None);
    }
    sync(&a).await;
    assert_eq!(
        server_setting(&http, &cloud, &session, &prefs_key).await,
        None,
        "nothing sends them back"
    );
    let (ok, refused) = account_page(&cloud, &email, &password, &["delete-profile", &main_uid]);
    assert_eq!(
        (ok, refused),
        (false, serde_json::json!({"error": "main_profile_delete"}))
    );
    cloud.delete_account(&http, &session).await.expect("delete");
}

/// The list of devices (`tutio_sessions`), signing one out, and the change of address with a
/// code to each one (R-SYNC-16, R-SYNC-17).
#[tokio::test]
#[ignore = "talks to a live backend"]
async fn the_account_page_ends_a_devices_session_and_moves_the_email() {
    let Some(cloud) = live() else { return };
    let http = reqwest::Client::new();
    let n = nonce();
    let email = format!("tutio-dev-{n:x}@example.com");
    let password = format!("pw-{n:x}-Live");
    let device = confirmed_account(&cloud, &http, &email, &password).await;
    let page = |email: &str, args: &[&str]| account_page(&cloud, email, &password, args);

    let (ok, list) = page(&email, &["devices"]);
    assert!(ok, "{list}");
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    let own: Vec<_> = list.iter().filter(|s| s["current"] == true).collect();
    assert_eq!(own.len(), 1, "{list:?}");
    let tutio = list.iter().find(|s| s["current"] == false).unwrap();
    let agent = tutio["user_agent"].as_str().unwrap();
    assert!(
        agent.starts_with("Tutio/") && agent.contains('('),
        "{agent}"
    );
    let mut fields: Vec<_> = tutio.as_object().unwrap().keys().cloned().collect();
    fields.sort();
    assert_eq!(fields, ["current", "id", "seen_at", "user_agent"]);
    let id = tutio["id"].as_str().unwrap();

    // Another account neither sees this one's sessions nor ends them.
    let other_mail = format!("tutio-other-{n:x}@example.com");
    let other = confirmed_account(&cloud, &http, &other_mail, &password).await;
    let (_, theirs) = page(&other_mail, &["devices"]);
    assert!(
        theirs.as_array().unwrap().iter().all(|s| s["id"] != id),
        "{theirs}"
    );
    assert!(page(&other_mail, &["end-device", id]).0);
    let device = cloud
        .refresh(&http, &device)
        .await
        .expect("still signed in");
    // Nor does anyone without an account.
    let res = http
        .post(format!("{}/rest/v1/rpc/tutio_sessions", cloud.url))
        .header("apikey", &cloud.anon_key)
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap();
    assert!(!res.status().is_success(), "{}", res.status());

    // Signed out from the page: the device can't renew its access.
    let (ok, answer) = page(&email, &["end-device", id]);
    assert!(ok, "{answer}");
    let end = cloud.refresh(&http, &device).await.unwrap_err();
    assert!(end.is_auth_failure(), "{end}");

    // The email: an address in use is refused; a new one moves only with both codes.
    let new = format!("tutio-moved-{n:x}@example.com");
    let (ok, refused) = page(&email, &["email", &other_mail]);
    assert_eq!(
        (ok, refused),
        (false, serde_json::json!({"error": "email_exists"}))
    );
    let (ok, answer) = page(&email, &["email", &new]);
    assert!(ok, "{answer}");
    let (to_old, to_new) = (
        emailed_code(&http, &email).await,
        emailed_code(&http, &new).await,
    );
    assert_ne!(to_old, to_new);
    let (ok, first) = page(&email, &["email-code", &new, &to_new]);
    assert_eq!((ok, first), (true, serde_json::json!({"moved": false})));
    assert!(cloud.sign_in(&http, &new, &password).await.is_err());
    let (ok, wrong) = page(&email, &["email-code", &email, "00000000"]);
    assert_eq!(
        (ok, wrong),
        (false, serde_json::json!({"error": "code_invalid"}))
    );
    let (ok, second) = page(&email, &["email-code", &email, &to_old]);
    assert_eq!((ok, second), (true, serde_json::json!({"moved": true})));
    assert!(cloud.sign_in(&http, &email, &password).await.is_err());
    let moved = cloud
        .sign_in(&http, &new, &password)
        .await
        .expect("the new address signs in");
    assert_eq!(moved.user_id, device.user_id);
    for s in [&moved, &other] {
        cloud.delete_account(&http, s).await.expect("delete");
    }
}
