//! Trakt (trakt.tv). The device flow (C-2): the code comes from Trakt itself, but the token
//! exchange and its renewal go through tutio.online (`site/worker.js`), which adds the app's
//! secret; the app never holds it. Headers: `trakt-api-version: 2`, `trakt-api-key: <client id>`.

use serde_json::{Value, json};

use super::{
    Answer, DeviceCode, Id, Outcome, Poll, Remote, RemotePlayback, RemoteWatch, Scrobble, Target,
    Tokens, date, fraction, send, title,
};
use crate::AddonClient;
use crate::clock::now;
use crate::error::{Error, Result};

pub const TRAKT_API: &str = "https://api.trakt.tv";
/// tutio.online's endpoint that finishes the device flow and renews tokens (C-2).
pub const TRAKT_TOKEN_URL: &str = "https://tutio.online/api/trakt/token";
/// Items asked per page of a list (Trakt's usual maximum).
const PAGE_SIZE: u32 = 250;
/// Pages read at most from one list: 50,000 items.
const MAX_PAGES: u32 = 200;

/// Trakt's API for one app (its client id, public).
#[derive(Clone)]
pub struct Trakt {
    client: AddonClient,
    client_id: String,
    api: String,
    token_url: String,
}

impl Trakt {
    pub fn new(client: AddonClient, client_id: &str) -> Self {
        Self {
            client,
            client_id: client_id.trim().to_owned(),
            api: TRAKT_API.to_owned(),
            token_url: TRAKT_TOKEN_URL.to_owned(),
        }
    }

    /// Other servers (tests).
    pub fn with_bases(mut self, api: &str, token_url: &str) -> Self {
        self.api = api.trim_end_matches('/').to_owned();
        self.token_url = token_url.to_owned();
        self
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        token: Option<&str>,
    ) -> (reqwest::RequestBuilder, String) {
        let url = format!("{}{path}", self.api);
        let mut req = self
            .client
            .http()
            .request(method, &url)
            .header("trakt-api-version", "2")
            .header("trakt-api-key", &self.client_id);
        if let Some(token) = token {
            req = req.bearer_auth(token);
        }
        (req, url)
    }

    async fn get(&self, path: &str, token: &str) -> Result<Answer> {
        let (req, url) = self.request(reqwest::Method::GET, path, Some(token));
        let answer = send(req, &url).await?;
        if !answer.ok() {
            return Err(Error::Status(url, answer.status));
        }
        Ok(answer)
    }

    /// Every item of a list Trakt may split in pages, page by page (it applies a small default
    /// page size when none is asked).
    async fn get_all(&self, path: &str, token: &str) -> Result<Vec<Value>> {
        let join = if path.contains('?') { '&' } else { '?' };
        let mut items = Vec::new();
        for page in 1..=MAX_PAGES {
            let path = format!("{path}{join}page={page}&limit={PAGE_SIZE}");
            let url = format!("{}{path}", self.api);
            let answer = self.get(&path, token).await?;
            let mut list: Vec<Value> = answer.json(&url)?;
            let done = list.is_empty() || answer.pages.is_none_or(|n| page >= n);
            items.append(&mut list);
            if done {
                break;
            }
        }
        Ok(items)
    }

    async fn post(
        &self,
        path: &str,
        token: Option<&str>,
        body: &Value,
    ) -> Result<(Answer, String)> {
        let (req, url) = self.request(reqwest::Method::POST, path, token);
        Ok((send(req.json(body), &url).await?, url))
    }

    pub async fn device_code(&self) -> Result<DeviceCode> {
        let (answer, url) = self
            .post(
                "/oauth/device/code",
                None,
                &json!({ "client_id": self.client_id }),
            )
            .await?;
        if !answer.ok() {
            return Err(Error::Status(url, answer.status));
        }
        let v: Value = answer.json(&url)?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        Ok(DeviceCode {
            device_code: text("device_code").ok_or_else(|| bad(&url))?,
            user_code: text("user_code").ok_or_else(|| bad(&url))?,
            verification_url: text("verification_url")
                .unwrap_or_else(|| "https://trakt.tv/activate".into()),
            interval: v
                .get("interval")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .max(1),
            expires_in: v.get("expires_in").and_then(Value::as_u64).unwrap_or(600),
        })
    }

    /// One poll of the device flow, through tutio.online.
    pub async fn poll(&self, device_code: &str) -> Result<Poll> {
        let url = self.token_url.clone();
        let req = self
            .client
            .http()
            .post(&url)
            .json(&json!({ "code": device_code }));
        let answer = send(req, &url).await?;
        Ok(match answer.status {
            200 => Poll::Done(tokens(&answer, &url)?),
            400 => Poll::Pending,
            429 => Poll::SlowDown,
            404 | 409 | 410 => Poll::Expired,
            418 => Poll::Denied,
            // tutio.online without the app's secret (not deployed yet).
            503 => return Err(unavailable()),
            s => return Err(Error::Status(url, s)),
        })
    }

    /// New tokens for `refresh_token`, through tutio.online. `None`: Trakt refused it (used up
    /// or revoked), only connecting again helps.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Option<Tokens>> {
        let url = self.token_url.clone();
        let req = self
            .client
            .http()
            .post(&url)
            .json(&json!({ "refresh_token": refresh_token }));
        let answer = send(req, &url).await?;
        match answer.status {
            200 => Ok(Some(tokens(&answer, &url)?)),
            400 | 401 | 403 => Ok(None),
            503 => Err(unavailable()),
            s => Err(Error::Status(url, s)),
        }
    }

    /// The person's name on Trakt.
    pub async fn username(&self, token: &str) -> Result<Option<String>> {
        let url = format!("{}/users/settings", self.api);
        let v: Value = self.get("/users/settings", token).await?.json(&url)?;
        Ok(v.pointer("/user/username")
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    pub async fn scrobble(&self, token: &str, what: Scrobble, body: &Value) -> Result<Outcome> {
        let (answer, _) = self
            .post(&format!("/scrobble/{}", what.path()), Some(token), body)
            .await?;
        Ok(answer.outcome())
    }

    pub async fn add_history(&self, token: &str, body: &Value) -> Result<Outcome> {
        let (answer, _) = self.post("/sync/history", Some(token), body).await?;
        Ok(answer.outcome())
    }

    /// Trakt's "last change" marker: it moves whenever anything of the person's changes.
    pub async fn activity(&self, token: &str) -> Result<Option<String>> {
        let url = format!("{}/sync/last_activities", self.api);
        let v: Value = self.get("/sync/last_activities", token).await?.json(&url)?;
        Ok(v.get("all").and_then(Value::as_str).map(str::to_owned))
    }

    /// Everything watched (movies, then each series' episodes) and every paused video.
    pub async fn remote(&self, token: &str) -> Result<Remote> {
        let mut remote = Remote::default();
        let movies = self.get_all("/sync/watched/movies", token).await?;
        for m in &movies {
            let movie = &m["movie"];
            let (Some(id), Some(at)) =
                (Id::from_remote(&movie["ids"]), date(&m["last_watched_at"]))
            else {
                continue;
            };
            remote.watched.push(RemoteWatch {
                target: Target::Movie(id),
                name: title(movie),
                at,
            });
        }
        let shows = self.get_all("/sync/watched/shows", token).await?;
        for s in &shows {
            let show = &s["show"];
            let Some(id) = Id::from_remote(&show["ids"]) else {
                continue;
            };
            for season in s["seasons"].as_array().into_iter().flatten() {
                let Some(number) = season["number"].as_u64() else {
                    continue;
                };
                for e in season["episodes"].as_array().into_iter().flatten() {
                    let (Some(episode), Some(at)) =
                        (e["number"].as_u64(), date(&e["last_watched_at"]))
                    else {
                        continue;
                    };
                    remote.watched.push(RemoteWatch {
                        target: Target::Episode {
                            show: id.clone(),
                            season: number as u32,
                            number: episode as u32,
                        },
                        name: title(show),
                        at,
                    });
                }
            }
        }
        let paused = self.get_all("/sync/playback?extended=full", token).await?;
        for p in &paused {
            let (Some(fraction), Some(at)) = (fraction(&p["progress"]), date(&p["paused_at"]))
            else {
                continue;
            };
            let (target, name, runtime) = match p["type"].as_str() {
                Some("movie") => {
                    let movie = &p["movie"];
                    let Some(id) = Id::from_remote(&movie["ids"]) else {
                        continue;
                    };
                    (Target::Movie(id), title(movie), &movie["runtime"])
                }
                Some("episode") => {
                    let (show, episode) = (&p["show"], &p["episode"]);
                    let (Some(id), Some(season), Some(number)) = (
                        Id::from_remote(&show["ids"]),
                        episode["season"].as_u64(),
                        episode["number"].as_u64(),
                    ) else {
                        continue;
                    };
                    let target = Target::Episode {
                        show: id,
                        season: season as u32,
                        number: number as u32,
                    };
                    (target, title(show), &episode["runtime"])
                }
                _ => continue,
            };
            remote.playback.push(RemotePlayback {
                target,
                name,
                fraction,
                // Minutes.
                runtime_secs: runtime.as_f64().filter(|m| *m > 0.0).map(|m| m * 60.0),
                at,
            });
        }
        Ok(remote)
    }
}

/// Trakt's answer with the tokens. It dates them itself (`created_at`); the local clock stands
/// in when it doesn't.
fn tokens(answer: &Answer, url: &str) -> Result<Tokens> {
    let v: Value = answer.json(url)?;
    let access_token = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| bad(url))?
        .to_owned();
    let created = v["created_at"].as_i64().unwrap_or_else(now);
    Ok(Tokens {
        access_token,
        refresh_token: v["refresh_token"].as_str().map(str::to_owned),
        expires_at: v["expires_in"].as_i64().map(|s| created.saturating_add(s)),
    })
}

fn unavailable() -> Error {
    Error::Invalid("tracker_unavailable".into())
}

fn bad(url: &str) -> Error {
    Error::Invalid(format!(
        "{} answered without what was asked",
        crate::error::redact(url)
    ))
}
