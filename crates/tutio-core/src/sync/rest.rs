//! The synced tables over PostgREST: keyset-paged pulls since a cursor and batched upserts.

use std::ops::Range;
use std::time::Duration;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::{Cloud, Session};
use crate::clock::{http_date_secs, iso_from_secs, iso8601_secs};
use crate::error::{Error, Result};
use crate::rt::Limited;

/// Rows asked for in each page of a pull.
const PAGE: usize = 1000;

/// Ceiling on pages pulled for a single table in one cycle, so a misconfigured server that
/// ignores `offset` or repeats rows cannot spin forever or exhaust memory.
const MAX_PAGES: usize = 200;

/// Largest single PostgREST page response body accepted.
const MAX_SYNC_BODY: usize = 16 * 1024 * 1024;

/// Rows sent in each upsert of a push.
const PUSH_BATCH: usize = 500;

/// How long one of those may take: hundreds of KB on a slow uplink. Cut off at the other
/// requests' limit, the same batch would be tried again on every sync and never arrive.
const PUSH_LIMIT: Duration = Duration::from_secs(30);

/// Pulls re-read this many seconds before the saved cursor: a server transaction that began
/// earlier can commit after a later one was already pulled. Re-reads are recognised as repeats.
/// Until a row has had them ([`settled`]): what came in one burst would otherwise be read again
/// at every sync, for as long as nothing newer came.
const OVERLAP_SECS: i64 = 120;

/// The server's `Date` is when it answered; what it answered is a little older.
const ANSWER_SECS: i64 = 10;

/// The cursor once every row up to `newest` had its [`OVERLAP_SECS`] when the server answered
/// (`answered_at`, by its own clock): the next pull asks for what is after `newest`. Never
/// further than that, so a wrong clock there costs the overlap, not a newer row. `None`: too
/// early, or the server didn't say (a browser may not let the page read it).
fn settled(newest: &str, answered_at: Option<i64>) -> Option<String> {
    (answered_at? >= iso8601_secs(newest)? + 1 + OVERLAP_SECS + ANSWER_SECS)
        .then(|| moved(newest, OVERLAP_SECS))?
}

/// The server's timestamp `at`, `secs` later: its fraction of a second and its zone stay.
fn moved(at: &str, secs: i64) -> Option<String> {
    let to_the_second = iso_from_secs(iso8601_secs(at)? + secs);
    Some(format!("{}{}", &to_the_second[..19], at.get(19..)?))
}

impl Cloud {
    pub(super) async fn pull<T: DeserializeOwned>(
        &self,
        http: &reqwest::Client,
        s: &Session,
        table: &str,
        order_keys: &str,
        cursor: &str,
    ) -> Result<(Vec<T>, Option<String>)> {
        let mut all = Vec::new();
        let since = moved(cursor, -OVERLAP_SECS).unwrap_or_else(|| cursor.to_owned());
        let enc =
            |t: &str| -> String { url::form_urlencoded::byte_serialize(t.as_bytes()).collect() };
        // Keyset paging: each page starts at the newest `synced_at` read so far, skipping the
        // rows already read at exactly that instant. Offsets over the whole range would shift
        // (and skip a row) whenever another device writes while this one is paging.
        let mut lower = format!("gt.{}", enc(&since));
        let mut skip = 0usize;
        let mut last: Option<String> = None;
        let mut answered_at: Option<i64> = None;
        let mut read_to_the_end = false;
        let mut pages = 0usize;
        loop {
            pages += 1;
            if pages > MAX_PAGES {
                return Err(Error::Invalid(format!(
                    "bad_answer: sync pull exceeded {MAX_PAGES} pages for {table}"
                )));
            }
            let url = self.endpoint(&format!(
                "rest/v1/{table}?select=*&synced_at={lower}&order=synced_at.asc,{order_keys}\
                 &offset={skip}&limit={PAGE}"
            ));
            let res = http
                .get(&url)
                .header("apikey", &self.anon_key)
                .bearer_auth(&s.access_token)
                .limited()
                .send()
                .await
                .map_err(|e| Error::http(url.clone(), e))?;
            if !res.status().is_success() {
                return Err(Error::Status(url, res.status().as_u16()));
            }
            if pages == 1 {
                let date = res.headers().get(reqwest::header::DATE);
                answered_at = date.and_then(|d| http_date_secs(d.to_str().ok()?));
            }
            let bytes = crate::addon::read_capped(res, &url, MAX_SYNC_BODY).await?;
            let page: Vec<Value> =
                serde_json::from_slice(&bytes).map_err(|e| Error::Parse(url, e))?;
            let count = page.len();
            let prev_skip = skip;
            let prev_last = last.clone();
            for v in page {
                if let Some(at) = v.get("synced_at").and_then(Value::as_str) {
                    match last.as_deref() {
                        Some(l) if at == l => skip += 1,
                        Some(l) if at < l => {}
                        _ => {
                            last = Some(at.to_owned());
                            skip = 1;
                        }
                    }
                }
                match serde_json::from_value::<T>(v) {
                    Ok(row) => all.push(row),
                    Err(e) => tracing::warn!(table, error = %e, "skipping unreadable cloud row"),
                }
            }
            // Only an empty page ends the pull: a server whose `max_rows` is below PAGE answers
            // every page short, and stopping there left the rest unread for good (every later
            // pull got the same first rows back and the cursor never moved). The extra request
            // comes only after a page with rows, so a pull with nothing new is still one.
            if count == 0 {
                read_to_the_end = true;
                break;
            }
            // If no row advanced the cursor or offset, requesting again would repeat the same page.
            if last == prev_last && skip == prev_skip {
                tracing::warn!(table, "sync pull page did not advance cursor; stopping");
                break;
            }
            // A full page all at one instant keeps the same lower bound and moves on by the
            // offset alone.
            match &last {
                Some(l) => lower = format!("gte.{}", enc(l)),
                None => break,
            }
        }
        if let Some(newest) = last.as_deref().filter(|_| read_to_the_end)
            && let Some(cursor) = settled(newest, answered_at)
        {
            last = Some(cursor);
        }
        // Never move the cursor backwards (an overlap-only pull has nothing newer).
        let last = last.filter(|l| l.as_str() > cursor);
        Ok((all, last))
    }

    /// Sends `rows` in batches. A batch refused because of what is in it is sent again in halves,
    /// until the rows at fault are alone: one bad row holds back itself, not its table.
    pub(super) async fn push<T: Serialize>(
        &self,
        http: &reqwest::Client,
        s: &Session,
        table: &str,
        rows: &[T],
    ) -> Pushed {
        let mut out = Pushed {
            taken: vec![false; rows.len()],
            error: None,
            stopped: false,
        };
        let mut splits = MAX_SPLITS;
        // The next one last.
        let mut waiting: Vec<Range<usize>> = (0..rows.len())
            .step_by(PUSH_BATCH)
            .map(|at| at..rows.len().min(at + PUSH_BATCH))
            .rev()
            .collect();
        while let Some(batch) = waiting.pop() {
            match self.push_batch(http, s, table, &rows[batch.clone()]).await {
                Ok(()) => out.taken[batch].fill(true),
                Err(Refusal::Row(e)) => {
                    out.error.get_or_insert(e);
                    if batch.len() > 1 && splits > 0 {
                        splits -= 1;
                        let middle = batch.start + batch.len() / 2;
                        waiting.push(middle..batch.end);
                        waiting.push(batch.start..middle);
                    }
                }
                Err(Refusal::Push(e)) => {
                    out.error.get_or_insert(e);
                    out.stopped = true;
                    break;
                }
            }
        }
        out
    }

    async fn push_batch<T: Serialize>(
        &self,
        http: &reqwest::Client,
        s: &Session,
        table: &str,
        rows: &[T],
    ) -> std::result::Result<(), Refusal> {
        let url = self.endpoint(&format!("rest/v1/{table}"));
        let res = http
            .post(&url)
            .header("apikey", &self.anon_key)
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .bearer_auth(&s.access_token)
            .json(rows)
            .timeout(PUSH_LIMIT)
            .send()
            .await
            .map_err(|e| Refusal::Push(Error::http(url.clone(), e)))?;
        if res.status().is_success() {
            return Ok(());
        }
        let code = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        tracing::warn!(table, code, rows = rows.len(), %body, "sync push failed");
        // The account's row cap (supabase/migrations): a code the app can explain.
        if body.contains("row limit reached") {
            return Err(Refusal::Push(Error::Invalid("sync_full".into())));
        }
        // The whole server near its storage quota (20261219020000): new rows wait,
        // deletions still go up.
        if body.contains("server storage full") {
            return Err(Refusal::Push(Error::Invalid("sync_server_full".into())));
        }
        let error = Error::Status(url, code);
        Err(if is_about_a_row(code, &body) {
            Refusal::Row(error)
        } else {
            Refusal::Push(error)
        })
    }
}

/// How many times one push may cut a refused batch in two: finds a few bad rows among
/// thousands, and never asks for each of a table the server takes nothing of.
const MAX_SPLITS: usize = 64;

/// What became of a push.
pub(super) struct Pushed {
    /// For each row, in the order they were given, whether the server has it now.
    pub taken: Vec<bool>,
    /// The first refusal.
    pub error: Option<Error>,
    /// It ended there, whatever was left (no connection, a full account).
    pub stopped: bool,
}

/// Why the server didn't take a batch.
enum Refusal {
    /// Something in one of its rows.
    Row(Error),
    /// Nothing to do with which rows they are: any other would be refused too.
    Push(Error),
}

/// Whether a refusal is about what a row holds: Postgres' error classes for a value it can't
/// take (22), a constraint (23) and one key twice in a batch (21), or a batch too big.
fn is_about_a_row(status: u16, body: &str) -> bool {
    let sqlstate = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| Some(v.get("code")?.as_str()?.to_owned()));
    status == 413
        || sqlstate
            .is_some_and(|c| c.len() == 5 && ["21", "22", "23"].iter().any(|k| c.starts_with(k)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PostgREST that answers at most 500 rows a page (`max_rows`), whatever the app asks.
    struct Capped(Vec<String>);

    impl wiremock::Respond for Capped {
        fn respond(&self, req: &wiremock::Request) -> wiremock::ResponseTemplate {
            let q: Vec<(String, String)> = req.url.query_pairs().into_owned().collect();
            let get = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
            let bound = get("synced_at").unwrap();
            let (op, at) = bound.split_once('.').unwrap();
            let offset: usize = get("offset").unwrap().parse().unwrap();
            let page: Vec<Value> = self
                .0
                .iter()
                .filter(|s| {
                    if op == "gte" {
                        s.as_str() >= at
                    } else {
                        s.as_str() > at
                    }
                })
                .skip(offset)
                .take(500)
                .map(|s| serde_json::json!({ "synced_at": s }))
                .collect();
            wiremock::ResponseTemplate::new(200)
                .insert_header("date", "Thu, 17 Dec 2026 10:20:00 GMT")
                .set_body_json(page)
        }
    }

    #[test]
    fn a_cursor_settles_once_its_rows_had_their_two_minutes() {
        let newest = "2026-12-17T10:00:07.250000+00:00";
        let at = |date: &str| settled(newest, http_date_secs(date));
        assert_eq!(settled(newest, None), None);
        assert_eq!(at("Thu, 17 Dec 2026 10:02:17 GMT"), None);
        let cursor = "2026-12-17T10:02:07.250000+00:00";
        let settled_at = |date: &str| at(date).unwrap();
        assert_eq!(settled_at("Thu, 17 Dec 2026 10:02:18 GMT"), cursor);
        // Never further.
        assert_eq!(settled_at("Fri, 17 Dec 2027 10:02:18 GMT"), cursor);
        // The next pull starts right there: nothing between the two is skipped.
        let since = moved(cursor, -OVERLAP_SECS);
        assert_eq!(since.as_deref(), Some(newest));
    }

    #[tokio::test]
    async fn a_server_with_smaller_pages_is_read_to_the_end() {
        let stamps: Vec<String> = (0..1_200)
            .map(|i| {
                format!(
                    "2026-12-17T10:{:02}:{:02}.{i:06}+00:00",
                    i / 60 % 60,
                    i % 60
                )
            })
            .collect();
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::path("/rest/v1/library"))
            .respond_with(Capped(stamps.clone()))
            .mount(&server)
            .await;
        let cloud = Cloud {
            url: server.uri(),
            anon_key: "anon".into(),
        };
        let session = Session {
            access_token: "t".into(),
            refresh_token: "r".into(),
            expires_at: i64::MAX / 2,
            user_id: "u".into(),
            email: String::new(),
        };
        let (rows, cursor) = cloud
            .pull::<Value>(
                &reqwest::Client::new(),
                &session,
                "library",
                "meta_id",
                "1970-01-01T00:00:00+00:00",
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1_200);
        assert_eq!(cursor.as_ref(), stamps.last());
    }
}
