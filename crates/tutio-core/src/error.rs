//! The core's one error type. A variant that carries an address shows only its scheme and host
//! (see [`redact`]): add-on addresses often hold personal keys.
//!
//! The text of an error the person may see starts with a code: the interface has a sentence for
//! it in every language (`err.<code>`, `errorText`), and the rest is for logs and reports.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid_addon_url: {0}")]
    InvalidUrl(String),
    #[error("request_failed: {}: {}", redact(.0), .1)]
    Http(String, #[source] reqwest::Error),
    #[error("bad_answer: HTTP {} from {}", .1, redact(.0))]
    Status(String, u16),
    #[error("bad_answer: invalid data from {}: {}", redact(.0), .1)]
    Parse(String, #[source] serde_json::Error),
    #[error("bad_answer: more than 16 MB from {}", redact(.0))]
    TooLarge(String),
    #[error("{}: {}", storage_code(.0), .0)]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Invalid(String),
    /// Something of Tutio's own that couldn't be written as JSON to be kept. An answer from
    /// outside that can't be read is [`Self::Parse`], which says whose it was.
    #[error("storage_failed: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// A failed request. reqwest puts the whole URL in its message; add-on URLs often carry
    /// personal keys (debrid tokens), so it is dropped there and shortened here.
    pub fn http(url: impl Into<String>, e: reqwest::Error) -> Self {
        Self::Http(url.into(), e.without_url())
    }

    /// Nobody asked has the details of title `id`.
    pub(crate) fn no_details(id: &str) -> Self {
        Self::Invalid(format!("no_details: {id}"))
    }

    pub(crate) fn is_no_details(&self) -> bool {
        matches!(self, Self::Invalid(code) if code.starts_with("no_details"))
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

/// `storage_damaged` when the database file itself can't be read any more. Anything else (a full
/// disk, a file in use) leaves what is in it whole, and nobody may be told to erase it.
fn storage_code(e: &rusqlite::Error) -> &'static str {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    match e.sqlite_error_code() {
        Some(DatabaseCorrupt | NotADatabase) => "storage_damaged",
        _ => "storage_failed",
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

    /// The interface looks for the first `word_word` in the text (`errorText`).
    #[test]
    fn errors_a_person_may_see_start_with_their_code() {
        let url = "https://my_host.example/my_key/manifest.json";
        let parse = || serde_json::from_str::<u8>("x").unwrap_err();
        let request = reqwest::Client::new().get("nowhere").build().unwrap_err();
        let sqlite = |code| rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
        for (error, code) in [
            (Error::InvalidUrl("my_host".into()), "invalid_addon_url: "),
            (Error::http(url, request), "request_failed: "),
            (rusqlite::Error::InvalidQuery.into(), "storage_failed: "),
            // SQLITE_FULL, SQLITE_CORRUPT and SQLITE_NOTADB.
            (sqlite(13).into(), "storage_failed: "),
            (sqlite(11).into(), "storage_damaged: "),
            (sqlite(26).into(), "storage_damaged: "),
            (Error::Status(url.into(), 500), "bad_answer: HTTP 500 from "),
            (Error::Parse(url.into(), parse()), "bad_answer: "),
            (parse().into(), "storage_failed: "),
            (Error::TooLarge(url.into()), "bad_answer: "),
        ] {
            assert!(error.to_string().starts_with(code), "{error}");
        }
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
            "invalid_addon_url: ftp://x"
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
