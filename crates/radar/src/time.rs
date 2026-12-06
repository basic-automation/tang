//! UTC helpers (no time crate): "YYYY-MM-DDTHH:MM:SSZ" and "YYYYMMDDHHMM" ↔ Unix seconds.

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Digits only, so both "2026-12-06T02:35:00Z" and "202612060235" parse.
pub fn parse_utc(s: &str) -> Option<i64> {
    let d: Vec<i64> = s.chars().filter(|c| c.is_ascii_digit()).map(|c| c as i64 - '0' as i64).collect();
    if d.len() < 12 { return None }
    let n = |a: usize, b: usize| d[a..b].iter().fold(0, |acc, v| acc * 10 + v);
    let sec = if d.len() >= 14 { n(12, 14) } else { 0 };
    Some(days_from_civil(n(0, 4), n(4, 6), n(6, 8)) * 86400 + n(8, 10) * 3600 + n(10, 12) * 60 + sec)
}

/// "YYYYMMDDHHMM" (IEM layer names).
pub fn compact(t: i64) -> String {
    let (y, m, d) = civil_from_days(t.div_euclid(86400));
    let s = t.rem_euclid(86400);
    format!("{y:04}{m:02}{d:02}{:02}{:02}", s / 3600, s % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let t = parse_utc("2026-12-06T02:35:00Z").unwrap();
        assert_eq!(t, 1796524500);
        assert_eq!(compact(t), "202612060235");
        assert_eq!(parse_utc("202612060235"), Some(t));
        assert_eq!(parse_utc("nope"), None);
    }
}
