//! SIMKL (simkl.com). The PIN flow needs only the public client id (C-3); its tokens don't
//! expire. Every request names the app: `client_id`, `app-name` and `app-version` in the query.

use serde_json::Value;

use super::{
    Answer, DeviceCode, Id, Outcome, Poll, Remote, RemotePlayback, RemoteWatch, Scrobble, Target,
    Tokens, date, fraction, send, title,
};
use crate::AddonClient;
use crate::error::{Error, Result};

pub const SIMKL_API: &str = "https://api.simkl.com";
const APP_NAME: &str = "tutio";

/// SIMKL's API for one app (its client id, public).
#[derive(Clone)]
pub struct Simkl {
    client: AddonClient,
    client_id: String,
    api: String,
}

impl Simkl {
    pub fn new(client: AddonClient, client_id: &str) -> Self {
        Self {
            client,
            client_id: client_id.trim().to_owned(),
            api: SIMKL_API.to_owned(),
        }
    }

    /// Another server (tests).
    pub fn with_base(mut self, api: &str) -> Self {
        self.api = api.trim_end_matches('/').to_owned();
        self
    }

    /// `path` with the app's name, version and client id.
    fn url(&self, path: &str) -> String {
        let join = if path.contains('?') { '&' } else { '?' };
        format!(
            "{}{path}{join}client_id={}&app-name={APP_NAME}&app-version={}",
            self.api,
            self.client_id,
            env!("CARGO_PKG_VERSION")
        )
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        token: Option<&str>,
    ) -> (reqwest::RequestBuilder, String) {
        let url = self.url(path);
        let mut req = self
            .client
            .http()
            .request(method, &url)
            .header("simkl-api-key", &self.client_id);
        if let Some(token) = token {
            req = req.bearer_auth(token);
        }
        (req, url)
    }

    async fn get(&self, path: &str, token: Option<&str>) -> Result<(Answer, String)> {
        let (req, url) = self.request(reqwest::Method::GET, path, token);
        Ok((send(req, &url).await?, url))
    }

    async fn get_ok(&self, path: &str, token: &str) -> Result<Value> {
        let (answer, url) = self.get(path, Some(token)).await?;
        if !answer.ok() {
            return Err(Error::Status(url, answer.status));
        }
        answer.json(&url)
    }

    async fn post(&self, path: &str, token: &str, body: &Value) -> Result<Answer> {
        let (req, url) = self.request(reqwest::Method::POST, path, Some(token));
        send(req.json(body), &url).await
    }

    pub async fn device_code(&self) -> Result<DeviceCode> {
        let (answer, url) = self.get("/oauth/pin", None).await?;
        if !answer.ok() {
            return Err(Error::Status(url, answer.status));
        }
        let v: Value = answer.json(&url)?;
        let user_code = v["user_code"]
            .as_str()
            .filter(|c| !c.is_empty())
            .ok_or_else(|| bad(&url))?
            .to_owned();
        let verification_url = v["verification_uri"]
            .as_str()
            .or(v["verification_url"].as_str())
            .unwrap_or("https://simkl.com/pin")
            .to_owned();
        Ok(DeviceCode {
            // SIMKL is polled with the code the person types.
            device_code: user_code.clone(),
            user_code,
            verification_url,
            interval: v["interval"].as_u64().unwrap_or(5).max(1),
            expires_in: v["expires_in"].as_u64().unwrap_or(900),
        })
    }

    /// One poll of the PIN flow. An answer carrying a new code means the one asked about is
    /// gone (used or expired): SIMKL starts a new one instead of saying so.
    pub async fn poll(&self, user_code: &str) -> Result<Poll> {
        let path = format!(
            "/oauth/pin/{}",
            percent_encoding::utf8_percent_encode(user_code, percent_encoding::NON_ALPHANUMERIC)
        );
        let (answer, url) = self.get(&path, None).await?;
        match answer.status {
            200 => {}
            429 => return Ok(Poll::SlowDown),
            404 | 410 => return Ok(Poll::Expired),
            s => return Err(Error::Status(url, s)),
        }
        let v: Value = answer.json(&url)?;
        if v.get("device_code").is_some() {
            return Ok(Poll::Expired);
        }
        match (v["result"].as_str(), v["access_token"].as_str()) {
            (Some("OK"), Some(token)) if !token.is_empty() => Ok(Poll::Done(Tokens {
                access_token: token.to_owned(),
                refresh_token: None,
                expires_at: None,
            })),
            _ => Ok(Poll::Pending),
        }
    }

    /// The person's name on SIMKL.
    pub async fn username(&self, token: &str) -> Result<Option<String>> {
        let (req, url) = self.request(reqwest::Method::POST, "/users/settings", Some(token));
        let answer = send(req, &url).await?;
        if !answer.ok() {
            return Err(Error::Status(url, answer.status));
        }
        let v: Value = answer.json(&url)?;
        Ok(v.pointer("/user/name")
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    pub async fn scrobble(&self, token: &str, what: Scrobble, body: &Value) -> Result<Outcome> {
        Ok(self
            .post(&format!("/scrobble/{}", what.path()), token, body)
            .await?
            .outcome())
    }

    pub async fn add_history(&self, token: &str, body: &Value) -> Result<Outcome> {
        Ok(self.post("/sync/history", token, body).await?.outcome())
    }

    /// SIMKL's "last change" marker.
    pub async fn activity(&self, token: &str) -> Result<Option<String>> {
        let v = self.get_ok("/sync/activities", token).await?;
        Ok(v.get("all").and_then(Value::as_str).map(str::to_owned))
    }

    /// Everything watched (movies completed, every series' and anime's episodes with their
    /// dates) and every paused video. SIMKL's paused videos come without a length.
    pub async fn remote(&self, token: &str) -> Result<Remote> {
        let mut remote = Remote::default();
        let all = self
            .get_ok(
                "/sync/all-items?extended=full&episode_watched_at=yes&include_all_episodes=yes",
                token,
            )
            .await?;
        for m in all["movies"].as_array().into_iter().flatten() {
            let movie = &m["movie"];
            if m["status"].as_str() != Some("completed") {
                continue;
            }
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
        let series = all["shows"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(all["anime"].as_array().into_iter().flatten());
        for s in series {
            let show = &s["show"];
            let Some(id) = Id::from_remote(&show["ids"]) else {
                continue;
            };
            let fallback = date(&s["last_watched_at"]);
            for season in s["seasons"].as_array().into_iter().flatten() {
                let Some(number) = season["number"].as_u64() else {
                    continue;
                };
                for e in season["episodes"].as_array().into_iter().flatten() {
                    let (Some(episode), Some(at)) =
                        (e["number"].as_u64(), date(&e["watched_at"]).or(fallback))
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
        let paused = self.get_ok("/sync/playback", token).await?;
        for p in paused.as_array().into_iter().flatten() {
            let (Some(fraction), Some(at)) = (fraction(&p["progress"]), date(&p["paused_at"]))
            else {
                continue;
            };
            let (target, name) = match p["type"].as_str() {
                Some("movie") => {
                    let movie = &p["movie"];
                    let Some(id) = Id::from_remote(&movie["ids"]) else {
                        continue;
                    };
                    (Target::Movie(id), title(movie))
                }
                Some("episode") => {
                    let show = if p["show"].is_object() {
                        &p["show"]
                    } else {
                        &p["anime"]
                    };
                    let episode = &p["episode"];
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
                    (target, title(show))
                }
                _ => continue,
            };
            remote.playback.push(RemotePlayback {
                target,
                name,
                fraction,
                runtime_secs: None,
                at,
            });
        }
        Ok(remote)
    }
}

fn bad(url: &str) -> Error {
    Error::Invalid(format!(
        "{} answered without what was asked",
        crate::error::redact(url)
    ))
}
