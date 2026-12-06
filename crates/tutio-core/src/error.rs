use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid addon URL: {0}")]
    InvalidUrl(String),
    #[error("request to {0} failed: {1}")]
    Http(String, #[source] reqwest::Error),
    #[error("{0} answered with HTTP {1}")]
    Status(String, u16),
    #[error("{0} returned invalid data: {1}")]
    Parse(String, #[source] serde_json::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
