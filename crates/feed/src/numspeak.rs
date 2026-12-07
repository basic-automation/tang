//! Numbers, money and short units as words before speech: "~$1.2B" → "about 1 point 2 billion
//! dollars", "5%" → "5 percent", "1.5×" → "1 point 5 times", "4 yrs 6 mos" → "4 years 6 months".
//! Plain integers stay digits (the voice's lexicon / the phone's TTS read those).

const UNITS: &[(&str, &str, &str)] = &[
    // (abbreviation, singular, plural)
    ("yrs", "years", "years"), ("yr", "year", "years"), ("mos", "months", "months"), ("mo", "month", "months"),
    ("wks", "weeks", "weeks"), ("wk", "week", "weeks"), ("hrs", "hours", "hours"), ("hr", "hour", "hours"),
    ("mins", "minutes", "minutes"), ("min", "minute", "minutes"), ("secs", "seconds", "seconds"), ("sec", "second", "seconds"),
    ("ms", "milliseconds", "milliseconds"), ("bps", "basis points", "basis points"), ("bp", "basis point", "basis points"),
    ("km", "kilometres", "kilometres"), ("kg", "kilograms", "kilograms"), ("GB", "gigabytes", "gigabytes"),
    ("MB", "megabytes", "megabytes"), ("TB", "terabytes", "terabytes"), ("KB", "kilobytes", "kilobytes"),
];

fn scale(s: &str) -> Option<&'static str> {
    Some(match s { "k" | "K" => "thousand", "m" | "M" | "mm" | "mn" => "million", "b" | "B" | "bn" | "Bn" => "billion", "t" | "T" | "tn" => "trillion", _ => return None })
}

fn currency(c: char) -> Option<(&'static str, &'static str)> {
    Some(match c { '$' => ("dollar", "dollars"), '€' => ("euro", "euros"), '£' => ("pound", "pounds"), '¥' => ("yen", "yen"), _ => return None })
}

/// Rewrite every number in `s` for speech.
pub fn speak_numbers(s: &str) -> String { months(&numbers(s)) }

const MONTHS: &[(&str, &str)] = &[("Jan", "January"), ("Feb", "February"), ("Mar", "March"), ("Apr", "April"), ("Jun", "June"), ("Jul", "July"),
    ("Aug", "August"), ("Sep", "September"), ("Sept", "September"), ("Oct", "October"), ("Nov", "November"), ("Dec", "December")];

/// "Apr 2022" / "Nov 23" → the month's name (only before a number, so "Mar" alone stays).
fn months(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find(|c: char| c.is_ascii_uppercase()) {
        out.push_str(&rest[..k]);
        let w = &rest[k..];
        let end = w.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(w.len());
        let after = &w[end..];
        let after = after.strip_prefix('.').unwrap_or(after);
        let boundary = out.chars().last().is_none_or(|c| !c.is_alphanumeric());
        match MONTHS.iter().find(|m| m.0 == &w[..end]) {
            Some(m) if boundary && after.starts_with(' ') && after[1..].starts_with(|c: char| c.is_ascii_digit()) => { out.push_str(m.1); rest = after }
            _ => { out.push_str(&w[..end]); rest = &w[end..] }
        }
    }
    out.push_str(rest);
    out
}

fn numbers(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    let word_before = |i: usize| i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_' || (c[i - 1] == '.' && i > 1 && c[i - 2].is_ascii_digit()));
    while i < c.len() {
        // A number starts at a digit (not inside a word like "B2B" / "mp3"), optionally after ~ and a currency sign.
        let mut j = i;
        let approx = c[j] == '~' || c[j] == '≈';
        if approx { j += 1 }
        let cur = c.get(j).and_then(|&ch| currency(ch));
        if cur.is_some() { j += 1 }
        let starts = c.get(j).is_some_and(|d| d.is_ascii_digit()) && !word_before(i) ;
        if !starts {
            // "×4" / "x4" as a multiplier before a number: "times 4".
            if (c[i] == '×') && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) { out.push_str("times "); i += 1; continue }
            match c[i] {
                '&' if c.get(i + 1) == Some(&' ') && i > 0 && c[i - 1] == ' ' => out.push_str("and"),
                ch => out.push(ch),
            }
            i += 1;
            continue;
        }
        // Integer part, dropping thousands commas (1,234,567).
        let mut int = String::new();
        while j < c.len() {
            if c[j].is_ascii_digit() { int.push(c[j]); j += 1 }
            else if c[j] == ',' && c.get(j + 1..j + 4).is_some_and(|g| g.iter().all(|d| d.is_ascii_digit())) && !c.get(j + 4).is_some_and(|d| d.is_ascii_digit()) && !int.is_empty() { j += 1 }
            else { break }
        }
        // Decimal part (not a sentence end: needs a digit after the point).
        let mut frac = String::new();
        if c.get(j) == Some(&'.') && c.get(j + 1).is_some_and(|d| d.is_ascii_digit()) {
            j += 1;
            while j < c.len() && c[j].is_ascii_digit() { frac.push(c[j]); j += 1 }
            // A version / IP / date like 1.2.3 stays as written.
            if c.get(j) == Some(&'.') && c.get(j + 1).is_some_and(|d| d.is_ascii_digit()) {
                while j < c.len() && (c[j].is_ascii_digit() || c[j] == '.') { j += 1 }
                out.extend(&c[i..j]);
                i = j;
                continue;
            }
        }
        // Magnitude suffix glued on ("4B", "611k", "1.2bn") when no letter follows it.
        let mut k = j;
        while k < c.len() && c[k].is_ascii_alphabetic() && k - j < 2 { k += 1 }
        let glued: String = c[j..k].iter().collect();
        let mut mag = None;
        if !glued.is_empty() && !c.get(k).is_some_and(|d| d.is_alphanumeric()) {
            if let Some(m) = scale(&glued) { mag = Some(m); j = k }
        }
        // "$4 billion" → "4 billion dollars".
        if cur.is_some() && mag.is_none() && c.get(j) == Some(&' ') {
            for w in ["thousand", "million", "billion", "trillion"] {
                let wc: Vec<char> = w.chars().collect();
                if c.get(j + 1..j + 1 + wc.len()) == Some(&wc[..]) && !c.get(j + 1 + wc.len()).is_some_and(|d| d.is_alphabetic()) {
                    mag = Some(w); j += 1 + wc.len(); break;
                }
            }
        }
        // Glued percent / multiplier.
        let mut tail = "";
        match c.get(j) {
            Some('%') => { tail = " percent"; j += 1 }
            Some('×') => { tail = " times"; j += 1 }
            Some('x') if !c.get(j + 1).is_some_and(|d| d.is_alphanumeric()) => { tail = " times"; j += 1 }
            _ => {}
        }
        // Spaced magnitude ("$4 billion" is fine as is) or unit abbreviation ("4 yrs").
        let mut unit = None;
        if mag.is_none() && tail.is_empty() && cur.is_none() {
            let mut k = j;
            if c.get(k) == Some(&' ') { k += 1 }
            let w_end = (k..c.len()).find(|&e| !c[e].is_ascii_alphabetic()).unwrap_or(c.len());
            let w: String = c[k..w_end].iter().collect();
            if let Some(&(_, one, many)) = UNITS.iter().find(|u| u.0 == w) {
                let dot = c.get(w_end) == Some(&'.') && c.get(w_end + 1).is_some_and(|d| *d == ' ') && w != "ms";
                unit = Some(if int == "1" && frac.is_empty() { one } else { many });
                j = if dot && c.get(w_end + 2).is_some_and(|d| d.is_lowercase()) { w_end + 1 } else { w_end };
            }
        }
        // "$1.20B" → "1 point 2 billion": trailing zeros say nothing with a scale or a sign.
        if mag.is_some() || cur.is_some() { while frac.ends_with('0') { frac.pop(); } }
        if approx { out.push_str("about ") }
        out.push_str(&int);
        if !frac.is_empty() {
            out.push_str(" point");
            for d in frac.chars() { out.push(' '); out.push(d) }
        }
        if let Some(m) = mag { out.push(' '); out.push_str(m) }
        out.push_str(tail);
        if let Some(u) = unit { out.push(' '); out.push_str(u) }
        if let Some((one, many)) = cur {
            out.push(' ');
            out.push_str(if int == "1" && frac.is_empty() && mag.is_none() { one } else { many });
        }
        // "/month", "/yr" after an amount: "per month".
        if c.get(j) == Some(&'/') {
            let e = (j + 1..c.len()).find(|&e| !c[e].is_ascii_alphabetic()).unwrap_or(c.len());
            let w: String = c[j + 1..e].iter().collect();
            let per = match w.as_str() { "mo" | "month" => Some("month"), "yr" | "year" => Some("year"), "wk" | "week" => Some("week"), "day" | "d" => Some("day"), "hr" | "hour" | "h" => Some("hour"), "user" => Some("user"), _ => None };
            if let Some(p) = per { out.push_str(" per "); out.push_str(p); j = e }
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::speak_numbers as n;

    #[test]
    fn money() {
        assert_eq!(n("About ~$1B swapped"), "About about 1 billion dollars swapped");
        assert_eq!(n("spent about $611k."), "spent about 611 thousand dollars.");
        assert_eq!(n("$1.20B, against $1.22B"), "1 point 2 billion dollars, against 1 point 2 2 billion dollars");
        assert_eq!(n("Apr 2022, Nov 23, Sept. 5; Mar alone"), "April 2022, November 23, September 5; Mar alone");
        assert_eq!(n("costs $1 now"), "costs 1 dollar now");
        assert_eq!(n("$4 billion"), "4 billion dollars");
        assert_eq!(n("about $4m in fees, $166k spent"), "about 4 million dollars in fees, 166 thousand dollars spent");
        assert_eq!(n("$4M and $2.5bn"), "4 million dollars and 2 point 5 billion dollars");
    }

    #[test]
    fn ratios_units() {
        assert_eq!(n("5% of fees"), "5 percent of fees");
        assert_eq!(n("682x more"), "682 times more");
        assert_eq!(n("1.5× more"), "1 point 5 times more");
        assert_eq!(n("from STO (×4)"), "from STO (times 4)");
        assert_eq!(n("4 yrs 6 mos"), "4 years 6 months");
        assert_eq!(n("1 yr 1 mo"), "1 year 1 month");
        assert_eq!(n("10 bps"), "10 basis points");
        assert_eq!(n("about $42k/month and 5%/yr"), "about 42 thousand dollars per month and 5 percent per year");
        assert_eq!(n("11,000 people"), "11000 people");
    }

    #[test]
    fn leaves_alone() {
        assert_eq!(n("v1.2.3 and mp3 and B2B"), "v1.2.3 and mp3 and B2B");
        assert_eq!(n("In 2025. Then"), "In 2025. Then");
        assert_eq!(n("a 4 moment"), "a 4 moment");
        assert_eq!(n("R&D & more"), "R&D and more");
    }
}
