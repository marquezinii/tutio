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
}
