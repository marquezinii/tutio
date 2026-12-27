//! Characterization of the account flows against a fake sync backend (GoTrue and the
//! `tutio-signup` function): which request each step sends and which code each answer becomes.
//! The codes are the ones the UI has sentences for (`err.*` in packages/ui/src/lib/i18n/en.ts).

use serde_json::json;
use tutio_core::Error;
use tutio_core::sync::{Cloud, Session, SignUp};
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn cloud(s: &MockServer) -> Cloud {
    Cloud {
        url: format!("{}/", s.uri()),
        anon_key: "anon".into(),
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::new()
}

fn tokens(access: &str) -> serde_json::Value {
    json!({"access_token": access, "refresh_token": "r2", "expires_in": 3600,
           "user": {"id": "u1", "email": "a@b.c"}})
}

fn session() -> Session {
    Session {
        access_token: "old".into(),
        refresh_token: "r1".into(),
        expires_at: 0,
        user_id: "u1".into(),
        email: "a@b.c".into(),
    }
}

fn code(e: Error) -> String {
    match e {
        Error::Invalid(c) => c,
        other => panic!("expected a code, got {other:?}"),
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// The server's front door answers instead of it: the form says to try again, since nothing else
/// will, and the sync cycle that it goes on by itself. Neither ends the session.
#[tokio::test]
async fn a_page_instead_of_an_answer_is_no_verdict_on_the_sign_in() {
    let s = MockServer::start().await;
    Mock::given(path("/auth/v1/token"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>Bad gateway</html>"))
        .mount(&s)
        .await;
    let form = cloud(&s).sign_in(&http(), "a@b.c", "secret123").await;
    let cycle = cloud(&s).refresh(&http(), &session()).await;
    let (form, cycle) = (form.unwrap_err(), cycle.unwrap_err());
    assert!(!form.is_auth_failure() && !cycle.is_auth_failure());
    assert_eq!(code(form), "sync_auth_failed");
    assert_eq!(code(cycle), "sync_failed");
}

#[tokio::test]
async fn signing_in_trades_the_password_for_a_session() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/token"))
        .and(query_param("grant_type", "password"))
        .and(header("apikey", "anon"))
        .and(body_json(
            json!({"email": "a@b.c", "password": "secret123"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens("t1")))
        .expect(1)
        .mount(&s)
        .await;
    let got = cloud(&s)
        .sign_in(&http(), "a@b.c", "secret123")
        .await
        .unwrap();
    assert_eq!(
        (
            got.access_token.as_str(),
            got.refresh_token.as_str(),
            got.user_id.as_str(),
            got.email.as_str()
        ),
        ("t1", "r2", "u1", "a@b.c")
    );
    let left = got.expires_at - unix_now();
    assert!((3590..=3600).contains(&left), "{left}");
}

#[tokio::test]
async fn whatever_starts_or_renews_a_session_says_which_device_it_is() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens("t1")))
        .mount(&s)
        .await;
    // The app's own client, whose User-Agent the system replaces rather than joins.
    let app = tutio_core::addon::AddonClient::new(std::time::Duration::from_secs(5));
    let c = cloud(&s);
    c.sign_in(app.http(), "a@b.c", "secret123").await.unwrap();
    c.refresh(app.http(), &session()).await.unwrap();
    c.sign_in_with_code(app.http(), "a@b.c", "12345678")
        .await
        .unwrap();
    let sent = s.received_requests().await.unwrap();
    assert_eq!(sent.len(), 3);
    let version = env!("CARGO_PKG_VERSION");
    for r in sent {
        let said: Vec<_> = r.headers.get_all("user-agent").iter().collect();
        assert_eq!(said.len(), 1, "{}", r.url);
        let said = said[0].to_str().unwrap();
        assert!(
            said.starts_with(&format!("Tutio/{version} (")) && said.ends_with(')'),
            "{}: {said}",
            r.url
        );
    }
}

#[tokio::test]
async fn a_wrong_password_and_a_dead_refresh_are_told_apart() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/token"))
        .and(query_param("grant_type", "password"))
        .respond_with(ResponseTemplate::new(400).set_body_json(
            json!({"code": 400, "error_code": "invalid_credentials", "msg": "Invalid login credentials"}),
        ))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/token"))
        .and(query_param("grant_type", "refresh_token"))
        .and(body_json(json!({"refresh_token": "r1"})))
        .respond_with(ResponseTemplate::new(400).set_body_json(
            json!({"code": 400, "error_code": "refresh_token_not_found", "msg": "Invalid Refresh Token"}),
        ))
        .mount(&s)
        .await;
    let c = cloud(&s);
    let wrong = c.sign_in(&http(), "a@b.c", "nope1234").await.unwrap_err();
    assert!(!wrong.is_auth_failure());
    assert_eq!(code(wrong), "sync_invalid_credentials");
    // Only signing in again fixes a refresh the server no longer knows.
    let dead = c.refresh(&http(), &session()).await.unwrap_err();
    assert!(dead.is_auth_failure(), "{dead}");
}

#[tokio::test]
async fn a_weak_or_too_long_password_is_refused_before_anything_is_sent() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&s)
        .await;
    let c = cloud(&s);
    let short = c.sign_up(&http(), "a@b.c", "short", "en").await;
    assert_eq!(code(short.unwrap_err()), "sync_weak_password");
    let long = c
        .confirm_sign_up(&http(), "a@b.c", "123456", &"a".repeat(73))
        .await;
    assert_eq!(code(long.unwrap_err()), "sync_password_too_long");
    let reset = c
        .reset_password(&http(), "a@b.c", "123456", "1234567")
        .await;
    assert_eq!(code(reset.unwrap_err()), "sync_weak_password");
}

#[tokio::test]
async fn sign_up_asks_the_function_and_waits_for_the_emailed_code() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/functions/v1/tutio-signup"))
        .and(header("apikey", "anon"))
        .and(header("authorization", "Bearer anon"))
        .and(body_json(
            json!({"email": "a@b.c", "password": "secret123", "locale": "pt-BR"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"confirm": true})))
        .expect(1)
        .mount(&s)
        .await;
    let got = cloud(&s)
        .sign_up(&http(), "a@b.c", "secret123", "pt-BR")
        .await
        .unwrap();
    assert!(matches!(got, SignUp::CodeSent));
}

#[tokio::test]
async fn an_older_server_signs_up_and_in_at_once() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/functions/v1/tutio-signup"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/token"))
        .and(query_param("grant_type", "password"))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens("t1")))
        .expect(1)
        .mount(&s)
        .await;
    let got = cloud(&s)
        .sign_up(&http(), "a@b.c", "secret123", "en")
        .await
        .unwrap();
    assert!(matches!(got, SignUp::SignedIn(ref s) if s.access_token == "t1"));
}

#[tokio::test]
async fn sign_up_refusals_become_codes() {
    for (status, body, want) in [
        (409, json!({"code": "signup_done"}), "sync_email_taken"),
        (429, json!({"code": "too_many_signups"}), "too_many_signups"),
        (500, json!({"code": "signup_failed"}), "sync_auth_failed"),
    ] {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/functions/v1/tutio-signup"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&s)
            .await;
        let e = cloud(&s)
            .sign_up(&http(), "a@b.c", "secret123", "en")
            .await
            .unwrap_err();
        assert_eq!(code(e), want);
    }
}

async fn verify(s: &MockServer, kind: &str) {
    Mock::given(method("POST"))
        .and(path("/auth/v1/verify"))
        .and(body_json(
            json!({"type": kind, "email": "a@b.c", "token": "123456"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens("fresh")))
        .expect(1)
        .mount(s)
        .await;
}

#[tokio::test]
async fn confirming_spends_the_code_then_the_function_sets_the_first_password() {
    let s = MockServer::start().await;
    verify(&s, "invite").await;
    Mock::given(method("POST"))
        .and(path("/functions/v1/tutio-signup"))
        .and(body_json(
            json!({"action": "finish", "access_token": "fresh", "password": "secret123"}),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&s)
        .await;
    // The user endpoint (which emails "your password was changed") isn't used.
    Mock::given(method("PUT"))
        .and(path("/auth/v1/user"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&s)
        .await;
    // The code is trimmed: pasted codes often carry a space.
    let got = cloud(&s)
        .confirm_sign_up(&http(), "a@b.c", " 123456 ", "secret123")
        .await
        .unwrap();
    assert_eq!(got.access_token, "fresh");
}

#[tokio::test]
async fn a_failing_function_is_tried_twice_then_the_password_is_set_directly() {
    let s = MockServer::start().await;
    verify(&s, "invite").await;
    Mock::given(method("POST"))
        .and(path("/functions/v1/tutio-signup"))
        .respond_with(ResponseTemplate::new(503))
        .expect(2)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/auth/v1/user"))
        .and(header("authorization", "Bearer fresh"))
        .and(body_json(json!({"password": "secret123"})))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&s)
        .await;
    let got = cloud(&s)
        .confirm_sign_up(&http(), "a@b.c", "123456", "secret123")
        .await;
    assert!(got.is_ok(), "{got:?}");
}

#[tokio::test]
async fn a_code_the_function_refuses_is_not_retried_or_worked_around() {
    let s = MockServer::start().await;
    verify(&s, "invite").await;
    Mock::given(method("POST"))
        .and(path("/functions/v1/tutio-signup"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({"code": "sync_code_invalid"})),
        )
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/auth/v1/user"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&s)
        .await;
    let e = cloud(&s)
        .confirm_sign_up(&http(), "a@b.c", "123456", "secret123")
        .await
        .unwrap_err();
    assert_eq!(code(e), "sync_code_invalid");
}

#[tokio::test]
async fn an_expired_code_is_refused_before_any_password_is_set() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/verify"))
        .respond_with(ResponseTemplate::new(403).set_body_json(
            json!({"code": 403, "error_code": "otp_expired", "msg": "Token has expired or is invalid"}),
        ))
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&s)
        .await;
    let e = cloud(&s)
        .reset_password(&http(), "a@b.c", "123456", "secret123")
        .await
        .unwrap_err();
    assert_eq!(code(e), "sync_code_invalid");
}

#[tokio::test]
async fn resetting_to_the_same_password_still_succeeds() {
    let s = MockServer::start().await;
    verify(&s, "recovery").await;
    Mock::given(method("PUT"))
        .and(path("/auth/v1/user"))
        .respond_with(ResponseTemplate::new(422).set_body_json(
            json!({"code": 422, "error_code": "same_password", "msg": "New password should be different"}),
        ))
        .expect(1)
        .mount(&s)
        .await;
    let got = cloud(&s)
        .reset_password(&http(), "a@b.c", "123456", "secret123")
        .await
        .unwrap();
    assert_eq!(got.access_token, "fresh");
}

#[tokio::test]
async fn a_reset_request_that_is_rate_limited_says_so() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/recover"))
        .and(body_json(json!({"email": "a@b.c"})))
        .respond_with(ResponseTemplate::new(429).set_body_json(
            json!({"code": 429, "error_code": "over_email_send_rate_limit", "msg": "x"}),
        ))
        .mount(&s)
        .await;
    let e = cloud(&s)
        .request_password_reset(&http(), "a@b.c")
        .await
        .unwrap_err();
    assert_eq!(code(e), "sync_too_many_emails");
}

#[tokio::test]
async fn signing_out_ends_only_this_devices_session() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/v1/logout"))
        .and(query_param("scope", "local"))
        .and(header("authorization", "Bearer old"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    cloud(&s).sign_out(&http(), &session()).await;
}

#[tokio::test]
async fn deleting_the_account_reports_a_refusal_by_status() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/rest/v1/rpc/delete_my_account"))
        .and(header("authorization", "Bearer old"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&s)
        .await;
    let e = cloud(&s)
        .delete_account(&http(), &session())
        .await
        .unwrap_err();
    assert!(matches!(e, Error::Status(_, 401)), "{e}");
    assert!(e.is_auth_failure());
}

/// Signing out asks whether the account still exists: only the server saying so counts as gone,
/// since the device's data is then the last copy (R-SYNC-6).
#[tokio::test]
async fn only_a_clear_answer_means_the_account_is_gone() {
    let fresh = Session {
        expires_at: unix_now() + 3600,
        ..session()
    };
    for (status, body, gone) in [
        (
            403,
            json!({"code": 403, "error_code": "user_not_found"}),
            true,
        ),
        (200, json!({"id": "u1"}), false),
        (
            403,
            json!({"code": 403, "error_code": "session_not_found"}),
            false,
        ),
        (500, json!({}), false),
    ] {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/auth/v1/user"))
            .and(header("apikey", "anon"))
            .and(header("authorization", "Bearer old"))
            .respond_with(ResponseTemplate::new(status).set_body_json(&body))
            .expect(1)
            .mount(&s)
            .await;
        assert_eq!(
            cloud(&s).account_gone(&http(), &fresh).await,
            gone,
            "{body}"
        );
    }
    // A token past its time can't ask, and no answer is no proof.
    let s = MockServer::start().await;
    assert!(!cloud(&s).account_gone(&http(), &session()).await);
    assert!(s.received_requests().await.unwrap().is_empty());
}
