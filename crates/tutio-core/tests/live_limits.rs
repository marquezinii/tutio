//! Project-wide limits against the local backend: the database ceiling and how long deleting a
//! big profile takes. A test binary of its own because it changes a limit every account shares:
//! cargo runs test binaries one after another, so `live_sync` never sees it.
//!
//! Local stack only: needs `TUTIO_LIVE_URL`, `TUTIO_LIVE_KEY` and `TUTIO_LIVE_SECRET_KEY`
//! (`pnpm supabase status -o env`), see `live_sync.rs`.
//!
//!   cargo test -p tutio-core --test live_limits -- --ignored --nocapture

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tutio_core::sync::{Cloud, Session};

/// These tests change what every account shares (the ceiling, the sign-up log): one at a time.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The database ceiling the server starts with (400 MiB), put back after a test lowers it.
const DEFAULT_DB_BYTES: i64 = 419_430_400;

struct Local {
    cloud: Cloud,
    secret: String,
    http: reqwest::Client,
}

fn local() -> Option<Local> {
    let (Ok(url), Ok(key), Ok(secret)) = (
        std::env::var("TUTIO_LIVE_URL"),
        std::env::var("TUTIO_LIVE_KEY"),
        std::env::var("TUTIO_LIVE_SECRET_KEY"),
    ) else {
        eprintln!("TUTIO_LIVE_URL / TUTIO_LIVE_KEY / TUTIO_LIVE_SECRET_KEY not set: skipping");
        return None;
    };
    assert!(
        ["http://127.0.0.1:", "http://localhost:"]
            .iter()
            .any(|p| url.starts_with(p)),
        "these tests change project-wide limits: local stack only"
    );
    Some(Local {
        cloud: Cloud { url, anon_key: key },
        secret,
        http: reqwest::Client::new(),
    })
}

fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

impl Local {
    /// An account made by the admin API (no email, no sign-up throttle), signed in.
    async fn account(&self) -> (String, Session) {
        let email = format!("tutio-limits-{:x}@example.com", nonce());
        let password = format!("pw-{:x}-Live", nonce());
        let made: Value = self
            .http
            .post(format!("{}/auth/v1/admin/users", self.cloud.url))
            .header("apikey", &self.secret)
            .bearer_auth(&self.secret)
            .json(&json!({ "email": email, "password": password, "email_confirm": true }))
            .send()
            .await
            .expect("admin create")
            .json()
            .await
            .expect("admin create json");
        let id = made["id"].as_str().expect("user id").to_owned();
        let session = self
            .cloud
            .sign_in(&self.http, &email, &password)
            .await
            .expect("sign in");
        (id, session)
    }

    async fn drop_account(&self, id: &str) {
        self.http
            .delete(format!("{}/auth/v1/admin/users/{id}", self.cloud.url))
            .header("apikey", &self.secret)
            .bearer_auth(&self.secret)
            .send()
            .await
            .expect("admin delete");
    }

    async fn set_db_ceiling(&self, bytes: i64) {
        let res = self
            .http
            .post(format!("{}/rest/v1/tutio_limits", self.cloud.url))
            .header("apikey", &self.secret)
            .bearer_auth(&self.secret)
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&json!([{ "key": "db_bytes", "value": bytes }]))
            .send()
            .await
            .expect("set the ceiling");
        assert!(
            res.status().is_success(),
            "set the ceiling: {}",
            res.status()
        );
    }

    /// Pushes `rows` to `table` as the account; the error text when refused.
    async fn push(&self, s: &Session, table: &str, rows: &Value) -> Result<(), String> {
        let res = self
            .http
            .post(format!("{}/rest/v1/{table}", self.cloud.url))
            .header("apikey", &self.cloud.anon_key)
            .bearer_auth(&s.access_token)
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(rows)
            .send()
            .await
            .expect("push");
        if res.status().is_success() {
            Ok(())
        } else {
            Err(format!(
                "{} {}",
                res.status(),
                res.text().await.unwrap_or_default()
            ))
        }
    }
}

fn library(meta: &str, deleted: bool) -> Value {
    json!({ "profile_uid": "p1", "meta_id": meta, "meta_type": "movie", "name": "Film",
            "poster": null, "added_at": 1, "updated_at": 2, "deleted": deleted })
}

/// Restores the default ceiling even when an assertion fails halfway.
struct Ceiling<'a>(&'a Local);
impl Drop for Ceiling<'_> {
    fn drop(&mut self) {
        let url = format!("{}/rest/v1/tutio_limits", self.0.cloud.url);
        let secret = self.0.secret.clone();
        // Blocking: Drop can't await, and this must happen before the next test binary.
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                reqwest::Client::new()
                    .post(url)
                    .header("apikey", &secret)
                    .bearer_auth(&secret)
                    .header("Prefer", "resolution=merge-duplicates,return=minimal")
                    .json(&json!([{ "key": "db_bytes", "value": DEFAULT_DB_BYTES }]))
                    .send()
                    .await
                    .ok();
            });
        })
        .join()
        .ok();
    }
}

/// Past the database ceiling nothing new grows the database, for any account; deletions and
/// edits that don't grow a row still land, so people can make room.
#[tokio::test]
#[ignore = "talks to the local backend"]
async fn a_full_database_takes_no_new_rows_but_takes_deletions() {
    let Some(local) = local() else { return };
    let _turn = ONE_AT_A_TIME.lock().await;
    let (id, s) = local.account().await;
    local
        .push(&s, "library", &json!([library("tt1", false)]))
        .await
        .expect("room left");
    let _restore = Ceiling(&local);
    local.set_db_ceiling(1).await;
    let refused = local
        .push(&s, "library", &json!([library("tt2", false)]))
        .await
        .expect_err("a full database refuses new rows");
    assert!(refused.contains("server storage full"), "{refused}");
    // Deleting what is there, and a marker for something never sent, still go through.
    local
        .push(
            &s,
            "library",
            &json!([library("tt1", true), library("tt3", true)]),
        )
        .await
        .expect("deletions make room");
    // The marker for a row the server never had is taken out again: it deletes nothing
    // anywhere, and kept it would grow a full database.
    let stored: Vec<Value> = local
        .http
        .get(format!(
            "{}/rest/v1/library?select=meta_id,deleted&order=meta_id",
            local.cloud.url
        ))
        .header("apikey", &local.cloud.anon_key)
        .bearer_auth(&s.access_token)
        .send()
        .await
        .expect("read back")
        .json()
        .await
        .expect("rows");
    assert_eq!(
        stored,
        vec![json!({ "meta_id": "tt1", "deleted": true })],
        "only the deletion of a stored row is kept"
    );
    local.set_db_ceiling(DEFAULT_DB_BYTES).await;
    local
        .push(&s, "library", &json!([library("tt2", false)]))
        .await
        .expect("room again");
    local.drop_account(&id).await;
}

/// Deleting a profile with as many rows as the caps allow finishes well inside the API's
/// statement timeout (8 s for `authenticated`); otherwise its push would fail on every sync
/// and the profile would never go up.
#[tokio::test]
#[ignore = "talks to the local backend"]
async fn deleting_a_full_profile_fits_the_statement_timeout() {
    let Some(local) = local() else { return };
    let _turn = ONE_AT_A_TIME.lock().await;
    let (id, s) = local.account().await;
    let profile = |deleted: bool| {
        json!([{ "uid": "p1", "name": "Ana", "color": "#8CA0C8", "avatar": null,
                 "position": 0, "updated_at": if deleted { 3 } else { 1 }, "deleted": deleted }])
    };
    local
        .push(&s, "profiles", &profile(false))
        .await
        .expect("profile");
    for chunk in 0..40 {
        let rows: Vec<Value> = (0..500)
            .map(|i| {
                json!({ "profile_uid": "p1", "video_id": format!("tt{:07}", chunk * 500 + i),
                        "meta_id": format!("tt{:07}", chunk * 500 + i), "meta_type": "movie",
                        "name": "A film with a name", "poster": "https://images.example/p.jpg",
                        "background": null, "position_secs": 10.0, "duration_secs": 100.0,
                        "updated_at": 1, "deleted": false })
            })
            .collect();
        local
            .push(&s, "progress", &Value::Array(rows))
            .await
            .expect("progress under the cap");
    }
    let started = Instant::now();
    local
        .push(&s, "profiles", &profile(true))
        .await
        .expect("deleting the profile");
    let took = started.elapsed();
    eprintln!("deleting a profile with 20000 progress rows took {took:?}");
    assert!(took < Duration::from_secs(4), "took {took:?}");
    local.drop_account(&id).await;
}

impl Local {
    async fn clear_signup_log(&self) {
        let res = self
            .http
            .delete(format!(
                "{}/rest/v1/tutio_signup_log?at=not.is.null",
                self.cloud.url
            ))
            .header("apikey", &self.secret)
            .bearer_auth(&self.secret)
            .send()
            .await
            .expect("clear the sign-up log");
        assert!(res.status().is_success(), "{}", res.status());
    }

    /// The throttle's answer for one sign-up request.
    async fn allowed(&self, ip: &str, net: &str, email: &str) -> bool {
        self.http
            .post(format!(
                "{}/rest/v1/rpc/tutio_signup_allowed",
                self.cloud.url
            ))
            .header("apikey", &self.secret)
            .bearer_auth(&self.secret)
            .json(&json!({ "p_ip": ip, "p_net": net, "p_email": email }))
            .send()
            .await
            .expect("throttle")
            .json::<bool>()
            .await
            .expect("a boolean")
    }
}

/// Everyone together stays under the email quota: at most 20 sign-up requests an hour (GoTrue
/// sends 60 an hour, Resend 100 a day), so GoTrue's own limit, whose 429 tells a new address
/// from a taken one, is no longer what stops sign-ups.
#[tokio::test]
#[ignore = "talks to the local backend"]
async fn sign_ups_stay_under_the_email_quota() {
    let Some(local) = local() else { return };
    let _turn = ONE_AT_A_TIME.lock().await;
    local.clear_signup_log().await;
    let n = nonce();
    let mut allowed = 0;
    for i in 0..25 {
        let ip = format!("198.51.{}.{}", i, 1 + i);
        let net = format!("198.51.{i}.0/24");
        if local
            .allowed(&ip, &net, &format!("quota-{i}-{n}@example.com"))
            .await
        {
            allowed += 1;
        }
    }
    local.clear_signup_log().await;
    assert_eq!(allowed, 20, "20 an hour for everyone together");
}

/// One network can't use up the hour for everyone: each gets at most 6 requests an hour,
/// whatever its connections.
#[tokio::test]
#[ignore = "talks to the local backend"]
async fn one_network_cannot_use_up_the_hour() {
    let Some(local) = local() else { return };
    let _turn = ONE_AT_A_TIME.lock().await;
    local.clear_signup_log().await;
    let n = nonce();
    let mut allowed = 0;
    for i in 0..20 {
        let ip = format!("198.51.100.{}", 1 + i);
        if local
            .allowed(&ip, "198.51.100.0/24", &format!("net-{i}-{n}@example.com"))
            .await
        {
            allowed += 1;
        }
    }
    local.clear_signup_log().await;
    assert_eq!(allowed, 6, "6 an hour per network");
}

/// One connection can no longer block a stranger's sign-up: an address's limits count per
/// network, so requests for it from elsewhere still go through.
#[tokio::test]
#[ignore = "talks to the local backend"]
async fn one_network_cannot_block_an_address_for_everyone() {
    let Some(local) = local() else { return };
    let _turn = ONE_AT_A_TIME.lock().await;
    local.clear_signup_log().await;
    let email = format!("victim-{}@example.com", nonce());
    let mut from_attacker = 0;
    for _ in 0..8 {
        if local.allowed("203.0.113.7", "203.0.113.0/24", &email).await {
            from_attacker += 1;
        }
    }
    let victim = local.allowed("192.0.2.10", "192.0.2.0/24", &email).await;
    local.clear_signup_log().await;
    assert_eq!(from_attacker, 5, "5 an hour per address from one network");
    assert!(victim, "the person's own network still gets a code");
}

/// The storage check sizes the database's files: it stays out of the API, where any signed-in
/// person could have the server do it on demand.
#[tokio::test]
#[ignore = "talks to the local backend"]
async fn the_storage_check_is_not_on_the_api() {
    let Some(local) = local() else { return };
    let (id, s) = local.account().await;
    for name in ["tutio_storage_full", "storage_full"] {
        let status = local
            .http
            .post(format!("{}/rest/v1/rpc/{name}", local.cloud.url))
            .header("apikey", &local.cloud.anon_key)
            .bearer_auth(&s.access_token)
            .json(&json!({}))
            .send()
            .await
            .expect("rpc")
            .status();
        assert_eq!(status.as_u16(), 404, "{name}");
    }
    local.drop_account(&id).await;
}
