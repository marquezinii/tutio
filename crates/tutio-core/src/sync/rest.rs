//! The synced tables over PostgREST: keyset-paged pulls since a cursor and batched upserts.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::{Cloud, Session};
use crate::error::{Error, Result};
const PAGE: usize = 1000;

/// Pulls re-read this many seconds before the saved cursor: a server transaction that began
/// earlier can commit after a later one was already pulled. Re-reads are recognised as repeats.
const OVERLAP_SECS: i64 = 120;

/// UTC timestamp `secs` in the RFC 3339 form PostgREST accepts.
fn iso_from_secs(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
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
        let since = crate::import::iso8601_secs(cursor)
            .map(|t| iso_from_secs(t - OVERLAP_SECS))
            .unwrap_or_else(|| cursor.to_owned());
        let enc =
            |t: &str| -> String { url::form_urlencoded::byte_serialize(t.as_bytes()).collect() };
        // Keyset paging: each page starts at the newest `synced_at` read so far, skipping the
        // rows already read at exactly that instant. Offsets over the whole range would shift
        // (and skip a row) whenever another device writes while this one is paging.
        let mut lower = format!("gt.{}", enc(&since));
        let mut skip = 0usize;
        let mut last: Option<String> = None;
        loop {
            let url = self.endpoint(&format!(
                "rest/v1/{table}?select=*&synced_at={lower}&order=synced_at.asc,{order_keys}\
                 &offset={skip}&limit={PAGE}"
            ));
            let res = http
                .get(&url)
                .header("apikey", &self.anon_key)
                .bearer_auth(&s.access_token)
                .send()
                .await
                .map_err(|e| Error::http(url.clone(), e))?;
            if !res.status().is_success() {
                return Err(Error::Status(url, res.status().as_u16()));
            }
            let page: Vec<Value> = res.json().await.map_err(|e| Error::http(url.clone(), e))?;
            let count = page.len();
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
            if count < PAGE {
                break;
            }
            // A full page all at one instant keeps the same lower bound and moves on by the
            // offset alone.
            match &last {
                Some(l) => lower = format!("gte.{}", enc(l)),
                None => break,
            }
        }
        // Never move the cursor backwards (an overlap-only pull has nothing newer).
        let last = last.filter(|l| l.as_str() > cursor);
        Ok((all, last))
    }

    pub(super) async fn push<T: Serialize>(
        &self,
        http: &reqwest::Client,
        s: &Session,
        table: &str,
        rows: &[T],
    ) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let url = self.endpoint(&format!("rest/v1/{table}"));
        for chunk in rows.chunks(500) {
            let res = http
                .post(&url)
                .header("apikey", &self.anon_key)
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .bearer_auth(&s.access_token)
                .json(chunk)
                .send()
                .await
                .map_err(|e| Error::http(url.clone(), e))?;
            if !res.status().is_success() {
                let code = res.status().as_u16();
                let body = res.text().await.unwrap_or_default();
                tracing::warn!(table, code, %body, "sync push failed");
                // The account's row cap (supabase/migrations): a code the app can explain.
                if body.contains("row limit reached") {
                    return Err(Error::Invalid("sync_full".into()));
                }
                return Err(Error::Status(url.clone(), code));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps_round_trip() {
        let t = crate::import::iso8601_secs("2026-12-06T18:15:27.123+00:00").unwrap();
        assert_eq!(iso_from_secs(t), "2026-12-06T18:15:27+00:00");
        assert_eq!(iso_from_secs(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(
            crate::import::iso8601_secs(&iso_from_secs(951_782_400)),
            Some(951_782_400) // 2000-02-29
        );
    }
}
