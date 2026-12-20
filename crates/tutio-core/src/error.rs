//! The core's one error type. A variant that carries an address shows only its scheme and host
//! (see [`redact`]): add-on addresses often hold personal keys.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid addon URL: {0}")]
    InvalidUrl(String),
    #[error("request to {} failed: {}", redact(.0), .1)]
    Http(String, #[source] reqwest::Error),
    #[error("{} answered with HTTP {}", redact(.0), .1)]
    Status(String, u16),
    #[error("{} returned invalid data: {}", redact(.0), .1)]
    Parse(String, #[source] serde_json::Error),
    #[error("{} answered with more than 16 MB", redact(.0))]
    TooLarge(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// A failed request. reqwest puts the whole URL in its message; add-on URLs often carry
    /// personal keys (debrid tokens), so it is dropped there and shortened here.
    pub fn http(url: impl Into<String>, e: reqwest::Error) -> Self {
        Self::Http(url.into(), e.without_url())
    }

    /// The sync server no longer accepts this device's sign-in (the refresh token was used up
    /// or revoked, the session ended): only signing in again fixes it. Retrying, or signing
    /// out (which would drop changes that never got sent), doesn't.
    pub fn is_auth_failure(&self) -> bool {
        match self {
            Self::Status(_, code) => *code == 401,
            // GoTrue's error codes (`auth_error`); older servers only send `invalid_grant`
            // with the reason in a description, or the message itself.
            Self::Invalid(code) => {
                matches!(
                    code.as_str(),
                    "refresh_token_not_found"
                        | "refresh_token_already_used"
                        | "session_not_found"
                        | "session_expired"
                        | "bad_jwt"
                        | "no_authorization"
                        | "user_not_found"
                        | "invalid_grant"
                ) || code.to_ascii_lowercase().contains("invalid refresh token")
            }
            _ => false,
        }
    }
}

/// The part of a URL that is safe to show and log: scheme and host. Add-on URLs keep
/// configuration (API keys, debrid tokens) in their path and query.
pub fn redact(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            let host = host.rsplit('@').next().unwrap_or(host);
            format!("{scheme}://{host}/…")
        }
        None => "an add-on".into(),
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_do_not_show_personal_keys() {
        let url = "https://user:pw@torrentio.example/realdebrid=SECRETKEY/manifest.json?k=SECRET";
        assert_eq!(redact(url), "https://torrentio.example/…");
        let e = Error::Status(url.into(), 401).to_string();
        assert!(!e.contains("SECRET") && !e.contains("pw"), "{e}");
        assert_eq!(redact("not a url"), "an add-on");
    }

    #[test]
    fn a_dead_sign_in_is_told_apart_from_other_failures() {
        for dead in [
            Error::Invalid("refresh_token_not_found".into()),
            Error::Invalid("refresh_token_already_used".into()),
            Error::Invalid("session_not_found".into()),
            Error::Invalid("invalid_grant".into()),
            Error::Invalid("Invalid Refresh Token: Refresh Token Not Found".into()),
            Error::Status("https://x.supabase.co/rest/v1/library".into(), 401),
        ] {
            assert!(dead.is_auth_failure(), "{dead}");
        }
        for other in [
            Error::Invalid("sync_failed".into()),
            Error::Invalid("sync_full".into()),
            Error::Invalid("sync_server_full".into()),
            Error::Status("https://x.supabase.co/rest/v1/library".into(), 500),
            Error::Status("https://x.supabase.co/rest/v1/library".into(), 403),
        ] {
            assert!(!other.is_auth_failure(), "{other}");
        }
    }

    /// Only scheme, host and port survive, whatever the address carries.
    #[test]
    fn redact_keeps_scheme_host_and_port_only() {
        assert_eq!(redact("https://host"), "https://host/…");
        assert_eq!(redact("http://h:8080/x/y?z=1#f"), "http://h:8080/…");
        assert_eq!(redact("https://u:p@ss@h/k"), "https://h/…");
        assert_eq!(redact("https://h?key=SECRET"), "https://h/…");
        assert_eq!(redact("https://h#SECRET"), "https://h/…");
        assert_eq!(
            redact("http://[::1]:7000/KEY/manifest.json"),
            "http://[::1]:7000/…"
        );
        assert_eq!(redact(""), "an add-on");
        // Every variant that carries a URL goes through it.
        let url = "https://h/SECRET/manifest.json";
        for e in [
            Error::Status(url.into(), 500),
            Error::TooLarge(url.into()),
            Error::Parse(url.into(), serde_json::from_str::<u8>("x").unwrap_err()),
        ] {
            let text = e.to_string();
            assert!(
                !text.contains("SECRET") && text.contains("https://h/…"),
                "{text}"
            );
        }
        // `InvalidUrl` shows what the person typed, as typed.
        assert_eq!(
            Error::InvalidUrl("ftp://x".into()).to_string(),
            "invalid addon URL: ftp://x"
        );
    }

    #[test]
    fn every_known_dead_session_code_is_an_auth_failure() {
        for code in [
            "session_expired",
            "bad_jwt",
            "no_authorization",
            "user_not_found",
        ] {
            assert!(Error::Invalid(code.into()).is_auth_failure(), "{code}");
        }
        assert!(!Error::TooLarge("https://x".into()).is_auth_failure());
    }
}
