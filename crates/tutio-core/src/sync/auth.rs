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

fn auth_error(body: &str) -> Error {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = v
        .get("error_code")
        .or_else(|| v.get("code"))
        .and_then(Value::as_str)
        .map(|c| match c {
            "invalid_credentials" => "sync_invalid_credentials".to_owned(),
            "user_already_exists" | "email_exists" => "sync_email_taken".to_owned(),
            "weak_password" => "sync_weak_password".to_owned(),
            "otp_expired" | "otp_disabled" | "invalid_otp" => "sync_code_invalid".to_owned(),
            "over_email_send_rate_limit" | "over_request_rate_limit" => {
                "sync_too_many_emails".to_owned()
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
        let session = self.verify_code(http, email, code.trim(), "invite").await?;
        // The sign-up function sets the first password (the user endpoint would email
        // "your password was changed" to a brand-new account).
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
        Ok(session)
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

    /// Email a one-time code for setting a new password. Succeeds whether or not the address
    /// has an account, so the answer can't be used to find out who uses Tutio.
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
