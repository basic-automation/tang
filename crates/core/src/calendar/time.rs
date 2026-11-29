//! Civil-date math (proleptic Gregorian, no time-zone database).
//! "Naive" seconds = wall-clock seconds since 1970-01-01T00:00 in some zone.

pub const DAY: i64 = 86_400;

/// Days since 1970-01-01 for y-m-d (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = (yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as i32;
    (y, m, d)
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday(days: i64) -> u32 { (days + 3).rem_euclid(7) as u32 }

pub fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

/// Day-of-month of the `n`th (1-based; negative from the end) `wd` in y-m.
pub fn nth_weekday(y: i32, m: u32, wd: u32, n: i32) -> Option<u32> {
    let dim = days_in_month(y, m);
    if n > 0 {
        let first = weekday(days_from_civil(y, m, 1));
        let d = 1 + (wd + 7 - first) % 7 + 7 * (n as u32 - 1);
        (d <= dim).then_some(d)
    } else if n < 0 {
        let last = weekday(days_from_civil(y, m, dim));
        let back = (last + 7 - wd) % 7 + 7 * ((-n) as u32 - 1);
        (back < dim).then(|| dim - back)
    } else {
        None
    }
}

/// "HH:MM" of naive seconds.
pub fn hhmm(naive: i64) -> String {
    let s = naive.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}
