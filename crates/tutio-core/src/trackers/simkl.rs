//! SIMKL (simkl.com), AUTH V2. The device flow (RFC 8628) needs only the public client id
//! (C-3): no secret, no redirect. Access tokens last 7 days and are renewed with a refresh
//! token that lasts 180 days from its last use. Every API request names the app: `client_id`,
//! `app-name` and `app-version` in the query.

use serde_json::Value;

use super::{
    Answer, DeviceCode, Id, Outcome, Poll, Remote, RemotePlayback, RemoteWatch, Scrobble, Target,
    Tokens, date, error_code, fraction, send, title, tokens,
};
use crate::AddonClient;
use crate::error::{Error, Result};

pub const SIMKL_API: &str = "https://api.simkl.com";
const APP_NAME: &str = "tutio";
/// Read and write: scrobbles and history need `media:write` (a missing scope means read-only).
const SCOPE: &str = "media:read media:write";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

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

    /// A form POST to SIMKL's AUTH V2 endpoints (`/oauth2/*` take no JSON).
    fn form(&self, path: &str, fields: &[(&str, &str)]) -> (reqwest::RequestBuilder, String) {
        let url = format!("{}{path}", self.api);
        let body = fields
            .iter()
            .map(|(k, v)| format!("{k}={}", encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        let req = self
            .client
            .http()
            .post(&url)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body);
        (req, url)
    }

    /// A new device code (RFC 8628), asking to read and write: without `media:write` the
    /// token could not scrobble.
    pub async fn device_code(&self) -> Result<DeviceCode> {
        let (req, url) = self.form(
            "/oauth2/device",
            &[("client_id", &self.client_id), ("scope", SCOPE)],
        );
        let answer = send(req, &url).await?;
        if !answer.ok() {
            return Err(Error::Status(url, answer.status));
        }
        let v: Value = answer.json(&url)?;
        let text = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
                .map(str::to_owned)
        };
        Ok(DeviceCode {
            device_code: text("device_code").ok_or_else(|| bad(&url))?,
            user_code: text("user_code").ok_or_else(|| bad(&url))?,
            verification_url: text("verification_uri")
                .unwrap_or_else(|| "https://simkl.com/pin".into()),
            interval: v["interval"].as_u64().unwrap_or(5).max(1),
            expires_in: v["expires_in"].as_u64().unwrap_or(900),
        })
    }

    /// One poll of the device flow. SIMKL never says no: a person who declines leaves the code
    /// pending until it runs out.
    pub async fn poll(&self, device_code: &str) -> Result<Poll> {
        let (req, url) = self.form(
            "/oauth2/token",
            &[
                ("grant_type", DEVICE_GRANT),
                ("client_id", &self.client_id),
                ("device_code", device_code),
            ],
        );
        let answer = send(req, &url).await?;
        if answer.ok() {
            return Ok(Poll::Done(tokens(&answer, &url)?));
        }
        Ok(
            match (answer.status, error_code(&answer, &url).as_deref()) {
                (_, Some("authorization_pending")) => Poll::Pending,
                (429, _) | (_, Some("slow_down")) => Poll::SlowDown,
                (_, Some("expired_token" | "invalid_grant")) => Poll::Expired,
                (_, Some("access_denied")) => Poll::Denied,
                (s, _) => return Err(Error::Status(url, s)),
            },
        )
    }

    /// A new access token for `refresh_token`. SIMKL's refresh token doesn't change: when the
    /// answer leaves it out, the one held is kept. `None`: refused (revoked, or unused for 180
    /// days), only connecting again helps.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Option<Tokens>> {
        let (req, url) = self.form(
            "/oauth2/token",
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &self.client_id),
                ("refresh_token", refresh_token),
            ],
        );
        let answer = send(req, &url).await?;
        match answer.status {
            200 => {
                let mut tokens = tokens(&answer, &url)?;
                tokens
                    .refresh_token
                    .get_or_insert_with(|| refresh_token.to_owned());
                Ok(Some(tokens))
            }
            400 | 401 | 403 => Ok(None),
            s => Err(Error::Status(url, s)),
        }
    }

    /// End the grant `token` belongs to (either half ends both). SIMKL answers 200 whatever
    /// happened, so there is nothing to check.
    pub async fn revoke(&self, token: &str) -> Result<()> {
        let (req, url) = self.form(
            "/oauth2/revoke",
            &[("client_id", &self.client_id), ("token", token)],
        );
        send(req, &url).await.map(|_| ())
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

fn encode(v: &str) -> percent_encoding::PercentEncode<'_> {
    percent_encoding::utf8_percent_encode(v, percent_encoding::NON_ALPHANUMERIC)
}

fn bad(url: &str) -> Error {
    Error::Invalid(format!(
        "{} answered without what was asked",
        crate::error::redact(url)
    ))
}
