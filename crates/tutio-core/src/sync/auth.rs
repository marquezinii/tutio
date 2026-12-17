//! Accounts on the sync backend (GoTrue): sign-up with an emailed code, sign-in, password
//! reset, token refresh, sign-out and account deletion.

use serde::Deserialize;
use serde_json::Value;

use super::{Cloud, Session, now};
use crate::error::{Error, Result};
// ---- network side ----------------------------------------------------------------

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    user: TokenUser,
}

#[derive(Deserialize)]
struct TokenUser {
    id: String,
    #[serde(default)]
    email: Option<String>,
}

/// GoTrue's catch-all `validation_failed`, told apart by its message.
fn validation_error(message: &str) -> &'static str {
    let m = message.to_ascii_lowercase();
    if m.contains("password") {
        if m.contains("long") {
            "sync_password_too_long"
        } else {
            "sync_weak_password"
        }
    } else if m.contains("email") {
        "invalid_email"
    } else {
        "sync_auth_failed"
    }
}

/// A server error as a code the app has a sentence for: GoTrue's codes and the sign-up
/// function's (old and new versions of both are out there at once).
fn auth_error(body: &str) -> Error {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = v
        .get("msg")
        .or_else(|| v.get("message"))
        .or_else(|| v.get("error"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let msg = v
        .get("error_code")
        .or_else(|| v.get("code"))
        .and_then(Value::as_str)
        .map(|c| match c {
            "invalid_credentials" => "sync_invalid_credentials".to_owned(),
            // `signup_done`: the account is already set up, so signing in is the way.
            "user_already_exists" | "email_exists" | "signup_done" => "sync_email_taken".to_owned(),
            "weak_password" => "sync_weak_password".to_owned(),
            "otp_expired" | "otp_disabled" | "invalid_otp" => "sync_code_invalid".to_owned(),
            "over_email_send_rate_limit" | "over_request_rate_limit" => {
                "sync_too_many_emails".to_owned()
            }
            "email_address_invalid" => "invalid_email".to_owned(),
            "validation_failed" => validation_error(message).to_owned(),
            "signup_failed" | "bad_request" | "method_not_allowed" | "unexpected_failure" => {
                "sync_auth_failed".to_owned()
            }
            other => other.to_owned(),
        })
        .or_else(|| {
            v.get("msg")
                .or_else(|| v.get("error"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "sync_failed".into());
    Error::Invalid(msg)
}

/// GoTrue stores passwords with bcrypt, which takes at most 72 bytes, and refuses longer ones;
/// but only after an emailed code has been used up, which leaves a new account without a
/// password. Checked before anything is sent. (An accented letter takes two bytes.)
const MAX_PASSWORD_BYTES: usize = 72;

fn check_new_password(password: &str) -> Result<()> {
    if password.chars().count() < 8 {
        return Err(Error::Invalid("sync_weak_password".into()));
    }
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(Error::Invalid("sync_password_too_long".into()));
    }
    Ok(())
}

/// What a sign-up request led to.
#[derive(Debug)]
pub enum SignUp {
    /// A code was emailed (or, for an address that already has an account, nothing was, and
    /// the answer is the same): `confirm_sign_up` with it finishes the account.
    CodeSent,
    /// Older servers create the account at once: already signed in.
    SignedIn(Session),
}

fn session_from(url: &str, body: &str) -> Result<Session> {
    let t: TokenResponse =
        serde_json::from_str(body).map_err(|e| Error::Parse(url.to_owned(), e))?;
    Ok(Session {
        access_token: t.access_token,
        refresh_token: t.refresh_token,
        expires_at: now() + t.expires_in,
        user_id: t.user.id,
        email: t.user.email.unwrap_or_default(),
    })
}

impl Cloud {
    pub(super) fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    async fn token(&self, http: &reqwest::Client, grant: &str, body: Value) -> Result<Session> {
        let url = self.endpoint(&format!("auth/v1/token?grant_type={grant}"));
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        let text = res.text().await.map_err(|e| Error::http(url.clone(), e))?;
        if !status.is_success() {
            return Err(auth_error(&text));
        }
        session_from(&url, &text)
    }

    /// Start an account through the `tutio-signup` Edge Function. It emails a code (see
    /// `confirm_sign_up`) and answers the same whether or not the address already has an
    /// account. Servers from before the code step create the account at once; then this signs
    /// in and returns the session.
    pub async fn sign_up(
        &self,
        http: &reqwest::Client,
        email: &str,
        password: &str,
        locale: &str,
    ) -> Result<SignUp> {
        check_new_password(password)?;
        let url = self.endpoint("functions/v1/tutio-signup");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&self.anon_key)
            .json(&serde_json::json!({ "email": email, "password": password, "locale": locale }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(auth_error(&text));
        }
        let answer: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if answer.get("confirm").and_then(Value::as_bool) == Some(true) {
            return Ok(SignUp::CodeSent);
        }
        Ok(SignUp::SignedIn(self.sign_in(http, email, password).await?))
    }

    /// Finish a sign-up with the emailed code: signs in and sets the chosen password.
    pub async fn confirm_sign_up(
        &self,
        http: &reqwest::Client,
        email: &str,
        code: &str,
        password: &str,
    ) -> Result<Session> {
        check_new_password(password)?;
        // The code is spent and the address confirmed from here on: typing it again won't work,
        // and "resend" sends nothing to a confirmed address. So the password must be set now,
        // with this session, whatever it takes.
        let session = self.verify_code(http, email, code.trim(), "invite").await?;
        let code_refused = |e: &Error| matches!(e, Error::Invalid(c) if c == "sync_code_invalid");
        let mut finished = self.finish_sign_up(http, &session, password).await;
        if finished.as_ref().is_err_and(|e| !code_refused(e)) {
            finished = self.finish_sign_up(http, &session, password).await;
        }
        match finished {
            Ok(()) => Ok(session),
            Err(e) if code_refused(&e) => Err(e),
            // The user endpoint works for any account, at the cost of a "your password was
            // changed" email (and the function may be older, gone or failing).
            Err(e) => {
                tracing::warn!(error = %e, "sign-up function failed; setting the password directly");
                self.set_password(http, &session, password).await?;
                Ok(session)
            }
        }
    }

    /// The sign-up function sets the first password: the user endpoint would email "your
    /// password was changed" to a brand-new account.
    async fn finish_sign_up(
        &self,
        http: &reqwest::Client,
        session: &Session,
        password: &str,
    ) -> Result<()> {
        let url = self.endpoint("functions/v1/tutio-signup");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&self.anon_key)
            .json(&serde_json::json!({
                "action": "finish",
                "access_token": session.access_token,
                "password": password,
            }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(auth_error(&text));
        }
        Ok(())
    }

    pub async fn sign_in(
        &self,
        http: &reqwest::Client,
        email: &str,
        password: &str,
    ) -> Result<Session> {
        self.token(
            http,
            "password",
            serde_json::json!({ "email": email, "password": password }),
        )
        .await
    }

    /// Email a one-time code for setting a new password. GoTrue answers "sent" whether or not
    /// the address has an account, but not in the same time, and a second request within its
    /// resend interval is refused only for real accounts: this endpoint can tell who uses Tutio,
    /// and nothing in the app can change that while it is public.
    pub async fn request_password_reset(&self, http: &reqwest::Client, email: &str) -> Result<()> {
        let url = self.endpoint("auth/v1/recover");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .json(&serde_json::json!({ "email": email }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(auth_error(&text));
        }
        Ok(())
    }

    /// Trade the emailed code for a session, set the new password and return the session.
    pub async fn reset_password(
        &self,
        http: &reqwest::Client,
        email: &str,
        code: &str,
        new_password: &str,
    ) -> Result<Session> {
        check_new_password(new_password)?;
        let session = self
            .verify_code(http, email, code.trim(), "recovery")
            .await?;
        self.set_password(http, &session, new_password).await?;
        Ok(session)
    }

    async fn set_password(
        &self,
        http: &reqwest::Client,
        s: &Session,
        password: &str,
    ) -> Result<()> {
        let url = self.endpoint("auth/v1/user");
        let res = http
            .put(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .json(&serde_json::json!({ "password": password }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            // Typing the old password again is fine: the code already proved who this is.
            if !text.contains("same_password") {
                return Err(auth_error(&text));
            }
        }
        Ok(())
    }

    /// Remember the app language on the account, so emails arrive in it. Best effort.
    pub async fn set_locale(&self, http: &reqwest::Client, s: &Session, locale: &str) {
        let url = self.endpoint("auth/v1/user");
        let _ = http
            .put(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .json(&serde_json::json!({ "data": { "locale": locale } }))
            .send()
            .await;
    }

    async fn verify_code(
        &self,
        http: &reqwest::Client,
        email: &str,
        code: &str,
        kind: &str,
    ) -> Result<Session> {
        let url = self.endpoint("auth/v1/verify");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .json(&serde_json::json!({ "type": kind, "email": email, "token": code }))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        let status = res.status();
        let text = res.text().await.map_err(|e| Error::http(url.clone(), e))?;
        if !status.is_success() {
            return Err(auth_error(&text));
        }
        session_from(&url, &text)
    }

    pub async fn refresh(&self, http: &reqwest::Client, s: &Session) -> Result<Session> {
        self.token(
            http,
            "refresh_token",
            serde_json::json!({ "refresh_token": s.refresh_token }),
        )
        .await
    }

    /// Ends this device's session only. GoTrue's default (`global`) revokes every device's
    /// session, so signing out on the PC used to sign the phone out too.
    pub async fn sign_out(&self, http: &reqwest::Client, s: &Session) {
        let url = self.endpoint("auth/v1/logout?scope=local");
        let _ = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .send()
            .await;
    }

    /// Permanently delete the account and everything stored for it in the cloud.
    pub async fn delete_account(&self, http: &reqwest::Client, s: &Session) -> Result<()> {
        let url = self.endpoint("rest/v1/rpc/delete_my_account");
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .bearer_auth(&s.access_token)
            .json(&serde_json::json!({}))
            .send()
            .await
            .map_err(|e| Error::http(url.clone(), e))?;
        if !res.status().is_success() {
            return Err(Error::Status(url, res.status().as_u16()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(body: &str) -> String {
        auth_error(body).to_string()
    }

    #[test]
    fn server_errors_become_codes_the_app_can_explain() {
        // The sign-up function, old and new.
        assert_eq!(code(r#"{"code":"signup_failed"}"#), "sync_auth_failed");
        assert_eq!(code(r#"{"code":"bad_request"}"#), "sync_auth_failed");
        assert_eq!(code(r#"{"code":"signup_done"}"#), "sync_email_taken");
        assert_eq!(code(r#"{"code":"sync_code_invalid"}"#), "sync_code_invalid");
        assert_eq!(code(r#"{"code":"too_many_signups"}"#), "too_many_signups");
        // GoTrue.
        assert_eq!(
            code(
                r#"{"code":400,"error_code":"validation_failed","msg":"Password cannot be longer than 72 characters"}"#
            ),
            "sync_password_too_long"
        );
        assert_eq!(
            code(
                r#"{"code":400,"error_code":"validation_failed","msg":"Unable to validate email address: invalid format"}"#
            ),
            "invalid_email"
        );
        assert_eq!(
            code(r#"{"code":429,"error_code":"over_email_send_rate_limit","msg":"x"}"#),
            "sync_too_many_emails"
        );
        assert_eq!(code("not json"), "sync_failed");
    }

    #[test]
    fn passwords_too_long_for_the_server_are_refused_before_any_email() {
        assert!(check_new_password("12345678").is_ok());
        assert!(check_new_password(&"a".repeat(72)).is_ok());
        assert_eq!(
            check_new_password(&"a".repeat(73)).unwrap_err().to_string(),
            "sync_password_too_long"
        );
        // 40 characters, 80 bytes.
        assert_eq!(
            check_new_password(&"ã".repeat(40)).unwrap_err().to_string(),
            "sync_password_too_long"
        );
        assert_eq!(
            check_new_password("short").unwrap_err().to_string(),
            "sync_weak_password"
        );
    }
}
