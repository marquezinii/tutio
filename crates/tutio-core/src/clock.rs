//! The wall clock and the timestamp formats the app reads and writes. One place, so a target
//! without a system clock has one thing to replace.

// std's `SystemTime` on native; `Date.now()` in a browser, where std's traps.
use web_time::{SystemTime, UNIX_EPOCH};

/// Now, in Unix seconds (0 if the system clock is before 1970).
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Parse `YYYY-MM-DDTHH:MM:SS[.fff]Z` into Unix seconds (UTC only; enough for API timestamps).
pub fn iso8601_secs(s: &str) -> Option<i64> {
    if s.len() < 19 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

/// Days since 1970-01-01 of a calendar date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, mo: i64, d: i64) -> i64 {
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// An add-on's date in Unix seconds: a bare date (`2026-12-20`, midnight UTC) or a date and
/// time (`2026-12-20T02:00:00.000Z`, `2026-12-20T02:00+01:00`); `None` for anything else.
/// Add-ons write episode dates both ways.
pub fn date_secs(s: &str) -> Option<i64> {
    let s = s.trim();
    let digits = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(r)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, mo, d) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let day = days_from_civil(y, mo, d) * 86_400;
    if b.len() == 10 {
        return Some(day);
    }
    if !matches!(b[10], b'T' | b't' | b' ') || b.len() < 16 || b[13] != b':' {
        return None;
    }
    let (h, mi) = (digits(11..13)?, digits(14..16)?);
    let mut at = 16;
    let mut se = 0;
    if b.get(at) == Some(&b':') {
        se = digits(17..19)?;
        at = 19;
        if b.get(at) == Some(&b'.') {
            at += 1;
            while b.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
        }
    }
    if h > 23 || mi > 59 || se > 60 {
        return None;
    }
    // Local time with no zone is taken as UTC: a day off at most, never a wrong year.
    let offset = match &s[at..] {
        "" | "Z" | "z" => 0,
        zone => {
            let sign = match zone.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hm = zone[1..].replace(':', "");
            if hm.len() != 4 || !hm.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            sign * (hm[..2].parse::<i64>().ok()? * 3600 + hm[2..].parse::<i64>().ok()? * 60)
        }
    };
    Some(day + h * 3600 + mi * 60 + se - offset)
}

/// A `Date` header (`Thu, 17 Dec 2026 10:20:00 GMT`) in Unix seconds.
pub(crate) fn http_date_secs(s: &str) -> Option<i64> {
    let mut parts = s.split_once(", ")?.1.split(' ');
    let day = parts.next()?.parse().ok()?;
    let month = parts.next()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == month)?;
    let year = parts.next()?.parse().ok()?;
    let mut time = parts.next()?.split(':').map(|n| n.parse::<i64>().ok());
    let (h, mi, se) = (time.next()??, time.next()??, time.next()??);
    (parts.next()? == "GMT")
        .then(|| days_from_civil(year, month as i64 + 1, day) * 86_400 + h * 3600 + mi * 60 + se)
}

/// UTC timestamp `secs` in the RFC 3339 form PostgREST accepts.
pub(crate) fn iso_from_secs(secs: i64) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_timestamps() {
        assert_eq!(iso8601_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso8601_secs("2000-03-01T00:00:00.000Z"), Some(951_868_800));
        assert_eq!(iso8601_secs("nope"), None);
    }

    #[test]
    fn http_dates() {
        let at = |s| http_date_secs(s).map(iso_from_secs);
        assert_eq!(
            at("Thu, 17 Dec 2026 10:20:05 GMT").as_deref(),
            Some("2026-12-17T10:20:05+00:00")
        );
        assert_eq!(http_date_secs("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        for bad in [
            "",
            "2026-12-17T10:20:05Z",
            "Thu, 17 Dec 2026 10:20 GMT",
            "Thu, 17 Dez 2026 10:20:05 GMT",
        ] {
            assert_eq!(http_date_secs(bad), None, "{bad}");
        }
    }

    /// Episode dates come as bare dates or as timestamps, with or without a zone.
    #[test]
    fn add_on_dates() {
        assert_eq!(date_secs("1970-01-01"), Some(0));
        assert_eq!(date_secs("2000-03-01T00:00:00.000Z"), Some(951_868_800));
        assert_eq!(date_secs(" 2000-03-01 "), Some(951_868_800));
        assert_eq!(date_secs("2000-03-01T02:30Z"), Some(951_868_800 + 9000));
        assert_eq!(
            date_secs("2000-03-01T02:30:00+02:00"),
            Some(951_868_800 + 1800)
        );
        assert_eq!(
            date_secs("2000-03-01T02:30:00-0130"),
            Some(951_868_800 + 14_400)
        );
        assert_eq!(date_secs("2000-03-01T02:30:00"), Some(951_868_800 + 9000));
        for bad in [
            "",
            "2000",
            "2000-13-01",
            "2000-03-32",
            "2000-3-1",
            "2000-03-01T25:00Z",
            "2000-03-01Tnoon",
            "2000-03-01T02:30:00+2",
            "tomorrow",
        ] {
            assert_eq!(date_secs(bad), None, "{bad}");
        }
    }

    #[test]
    fn timestamps_round_trip() {
        let t = iso8601_secs("2026-12-06T18:15:27.123+00:00").unwrap();
        assert_eq!(iso_from_secs(t), "2026-12-06T18:15:27+00:00");
        assert_eq!(iso_from_secs(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(
            iso8601_secs(&iso_from_secs(951_782_400)),
            Some(951_782_400) // 2000-02-29
        );
    }
}
