//! RRULE subset: FREQ DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT, UNTIL,
//! BYDAY (with ordinals), BYMONTHDAY, BYMONTH. Works on naive seconds.

use super::time::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq { Daily, Weekly, Monthly, Yearly }

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    /// UNTIL as UTC seconds (…Z form).
    pub until_utc: Option<i64>,
    /// UNTIL as naive seconds (date or floating form).
    pub until_naive: Option<i64>,
    /// (ordinal, weekday 0=Mon); ordinal 0 = every.
    pub by_day: Vec<(i32, u32)>,
    pub by_month_day: Vec<i32>,
    pub by_month: Vec<u32>,
}

/// Hard stop for runaway rules (a daily rule from 1970 is ~20k periods).
pub const MAX_PERIODS: u32 = 40_000;

pub fn weekday_code(s: &str) -> Option<u32> {
    Some(match s { "MO" => 0, "TU" => 1, "WE" => 2, "TH" => 3, "FR" => 4, "SA" => 5, "SU" => 6, _ => return None })
}

impl Rule {
    pub fn parse(v: &str) -> Option<Rule> {
        let mut r = Rule { freq: Freq::Daily, interval: 1, count: None, until_utc: None, until_naive: None, by_day: vec![], by_month_day: vec![], by_month: vec![] };
        let mut freq = None;
        for part in v.split(';') {
            let (k, val) = part.split_once('=')?;
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => freq = Some(match val.trim() { "DAILY" => Freq::Daily, "WEEKLY" => Freq::Weekly, "MONTHLY" => Freq::Monthly, "YEARLY" => Freq::Yearly, _ => return None }),
                "INTERVAL" => r.interval = val.trim().parse().ok().filter(|n| *n > 0)?,
                "COUNT" => r.count = val.trim().parse().ok(),
                "UNTIL" => match super::ics::parse_value(val.trim(), None) {
                    Some(super::ics::When::Utc(u)) => r.until_utc = Some(u),
                    Some(super::ics::When::Local { naive, .. }) => r.until_naive = Some(naive),
                    Some(super::ics::When::Date(d)) => r.until_naive = Some(d * DAY + DAY - 1),
                    None => {}
                },
                "BYDAY" => for d in val.split(',') {
                    let d = d.trim();
                    if d.len() < 2 { continue }
                    let (n, w) = d.split_at(d.len() - 2);
                    if let Some(w) = weekday_code(w) { r.by_day.push((n.parse().unwrap_or(0), w)) }
                },
                "BYMONTHDAY" => r.by_month_day = val.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
                "BYMONTH" => r.by_month = val.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
                _ => {}
            }
        }
        r.freq = freq?;
        Some(r)
    }

    /// Days-of-month in y-m that match BYDAY/BYMONTHDAY, or `default_day`.
    fn days_in(&self, y: i32, m: u32, default_day: u32) -> Vec<u32> {
        let dim = days_in_month(y, m);
        let mut out = vec![];
        if !self.by_day.is_empty() {
            for &(n, wd) in &self.by_day {
                if n == 0 {
                    let mut d = nth_weekday(y, m, wd, 1);
                    while let Some(x) = d { out.push(x); d = (x + 7 <= dim).then_some(x + 7) }
                } else if let Some(d) = nth_weekday(y, m, wd, n) { out.push(d) }
            }
            if !self.by_month_day.is_empty() {
                let md: Vec<u32> = self.month_days(dim);
                out.retain(|d| md.contains(d));
            }
        } else if !self.by_month_day.is_empty() {
            out = self.month_days(dim);
        } else if default_day <= dim {
            out.push(default_day);
        }
        out.sort();
        out.dedup();
        out
    }

    fn month_days(&self, dim: u32) -> Vec<u32> {
        self.by_month_day.iter().filter_map(|&d| {
            let x = if d > 0 { d } else { dim as i32 + 1 + d };
            (x >= 1 && x <= dim as i32).then_some(x as u32)
        }).collect()
    }

    /// Candidates (naive) for period `k` from `start`.
    fn period(&self, start: i64, k: i64) -> Vec<i64> {
        let sday = start.div_euclid(DAY);
        let tod = start.rem_euclid(DAY);
        let (sy, sm, sd) = civil_from_days(sday);
        let step = k * self.interval as i64;
        let mut days: Vec<i64> = match self.freq {
            Freq::Daily => vec![sday + step],
            Freq::Weekly => {
                let week0 = sday - weekday(sday) as i64 + 7 * step;
                if self.by_day.is_empty() { vec![week0 + weekday(sday) as i64] } else { self.by_day.iter().map(|&(_, w)| week0 + w as i64).collect() }
            }
            Freq::Monthly => {
                let mi = sm as i64 - 1 + step;
                let (y, m) = (sy + mi.div_euclid(12) as i32, mi.rem_euclid(12) as u32 + 1);
                if !self.by_month.is_empty() && !self.by_month.contains(&m) { vec![] } else { self.days_in(y, m, sd).into_iter().map(|d| days_from_civil(y, m, d)).collect() }
            }
            Freq::Yearly => {
                let y = sy + step as i32;
                let months = if self.by_month.is_empty() { vec![sm] } else { self.by_month.clone() };
                let mut v = vec![];
                for m in months {
                    // Plain yearly rule without BYxxx keeps the start's day.
                    for d in self.days_in(y, m, sd) { v.push(days_from_civil(y, m, d)) }
                }
                v
            }
        };
        days.sort();
        days.dedup();
        days.into_iter().map(|d| d * DAY + tod).collect()
    }

    /// Occurrences (naive) from `start` while `keep(naive)` is true for the
    /// UNTIL test and up to `stop_after` (naive). COUNT counts from the start.
    pub fn occurrences(&self, start: i64, stop_after: i64, utc_of: impl Fn(i64) -> i64, cap: usize) -> Vec<i64> {
        let mut out = vec![start];
        let mut n = 1u32;
        if self.count == Some(1) { return out }
        'outer: for k in 0..MAX_PERIODS as i64 {
            let c = self.period(start, k);
            if c.is_empty() && k > 0 && matches!(self.freq, Freq::Daily | Freq::Weekly) { break }
            for t in c {
                if t <= start { continue }
                if t > stop_after { break 'outer }
                if self.until_naive.is_some_and(|u| t > u) || self.until_utc.is_some_and(|u| utc_of(t) > u) { break 'outer }
                out.push(t);
                n += 1;
                if self.count.is_some_and(|c| n >= c) || out.len() >= cap { break 'outer }
            }
            // Past the window with nothing new (sparse monthly/yearly rules).
            if self.period_start(start, k) > stop_after { break }
        }
        out
    }

    fn period_start(&self, start: i64, k: i64) -> i64 {
        let step = k * self.interval as i64;
        match self.freq {
            Freq::Daily => start + step * DAY,
            Freq::Weekly => start + 7 * step * DAY,
            Freq::Monthly => start + step * 28 * DAY,
            Freq::Yearly => start + step * 365 * DAY,
        }
    }

    /// VTIMEZONE helper: this rule's onsets (naive) in year `y`.
    pub fn onsets_in_year(&self, start: i64, y: i32) -> Vec<i64> {
        let (sy, ..) = civil_from_days(start.div_euclid(DAY));
        if y < sy || self.freq != Freq::Yearly { return vec![] }
        let k = (y - sy) as i64;
        if k % self.interval as i64 != 0 { return vec![] }
        self.period(start, k / self.interval as i64)
    }
}
