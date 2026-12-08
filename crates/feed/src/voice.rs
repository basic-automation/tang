//! Tang voice front end (Kokoro-82M): text → phonemes → token ids, no GPL.
//! Phonemes come from misaki's US lexicon (Apache-2.0, the dictionary Kokoro was trained
//! against), flattened to `word\tphonemes` lines; unknown words fall back to suffix rules,
//! then letter names. Pure: no ONNX here (see `voice_ort`).
use std::collections::HashMap;

pub const SAMPLE_RATE: u32 = 24_000;
/// Kokoro's context: at most 510 tokens per call (plus the two pad tokens).
pub const MAX_TOKENS: usize = 510;
/// Style vectors per voice: one 256-float row per token count.
pub const STYLE_DIM: usize = 256;

pub struct Lexicon { words: HashMap<String, String>, g2p: Option<crate::g2p::G2p> }

impl Lexicon {
    pub fn from_tsv(s: &str) -> Self {
        let words = s.lines().filter_map(|l| l.split_once('\t')).map(|(w, p)| (w.to_string(), p.to_string())).collect();
        Self { words, g2p: None }
    }

    /// Unknown words are guessed by this model instead of spelled out.
    pub fn with_g2p(mut self, g: crate::g2p::G2p) -> Self { self.g2p = Some(g); self }

    fn get(&self, w: &str) -> Option<String> {
        if let Some(p) = self.words.get(w) { return Some(p.clone()) }
        let low = w.to_lowercase();
        if let Some(p) = self.words.get(&low) { return Some(p.clone()) }
        let mut cap = low.clone();
        if let Some(f) = cap.get_mut(0..1) { f.make_ascii_uppercase() }
        self.words.get(&cap).cloned()
    }

    /// One word (letters, digits, apostrophes) to phonemes.
    pub fn word(&self, w: &str) -> String {
        // misaki special-cases these instead of listing them.
        match w.to_lowercase().as_str() { "a" => return "ɐ".into(), "the" => return "ðə".into(), _ => {} }
        if let Some(p) = self.words.get(w) { return p.clone() }
        // Plural / possessive acronyms (URLs, LLMs, API's): spell the letters, then -s.
        if let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix('s')) {
            if (2..=5).contains(&stem.len()) && stem.chars().all(|c| c.is_ascii_uppercase()) {
                let p = self.word(stem);
                let add = suffix_sound(&p, "z");
                return p + add;
            }
        }
        if let Some(p) = self.get(w) { return p }
        if w.chars().all(|c| c.is_ascii_digit()) { return self.phrase(&year_words(w).unwrap_or_else(|| number_words(w))) }
        if let Some(d) = decade_words(w) { return self.phrase(&d) }
        if let Some(o) = ordinal_words(w) { return self.phrase(&o) }
        if let Some(m) = mixed_words(w) {
            // Lone capitals are letter names ("A 17" is "ay", not the article "uh").
            return m.split(' ').map(|p| if p.len() == 1 && p.chars().all(|c| c.is_ascii_uppercase()) { self.get(p).unwrap_or_default() } else { self.phrase(p) }).collect::<Vec<_>>().join(" ");
        }
        let low = w.to_lowercase();
        // -ies / -ied / -ier / -iest on a known -y word: capabilities ← capability.
        for (suf, add) in [("ies", "z"), ("ied", "d"), ("ier", "ɚ"), ("iest", "ɪst")] {
            if let Some(stem) = low.strip_suffix(suf) {
                if stem.len() >= 2 {
                    if let Some(p) = self.get(&format!("{stem}y")) { let a = suffix_sound(&p, add); return p + a }
                }
            }
        }
        // Possessive and common suffixes on a known stem.
        for (suf, add) in [("'s", "z"), ("s", "z"), ("es", "ɪz"), ("ed", "d"), ("ing", "ɪŋ"), ("ly", "li"), ("er", "ɚ")] {
            if let Some(stem) = low.strip_suffix(suf) {
                if stem.len() >= 3 {
                    if let Some(p) = self.get(stem).or_else(|| self.get(&format!("{stem}e"))) { return p.clone() + suffix_sound(&p, add) }
                }
            }
        }
        // Acronyms (XMR, NASA-style all-caps up to 5) and letter-digit mixes are spelled;
        // other unknown words are guessed by the g2p model when it's loaded.
        let acronym = w.chars().all(|c| c.is_ascii_uppercase()) && w.len() <= 5;
        let mixed = w.chars().any(|c| c.is_ascii_digit());
        if let (Some(g), false, false) = (&self.g2p, acronym, mixed) {
            let (stem, poss) = match low.strip_suffix("'s") { Some(st) => (st, true), None => (low.trim_end_matches('\''), false) };
            let p = g.word(stem);
            if !p.is_empty() { return if poss { let add = suffix_sound(&p, "z"); p + add } else { p } }
        }
        w.chars().filter(|c| c.is_alphanumeric()).map(|c| self.get(&c.to_uppercase().to_string()).unwrap_or_default()).collect::<Vec<_>>().join(" ")
    }

    /// A sentence to a phoneme string: words separated by spaces, punctuation kept.
    pub fn phrase(&self, text: &str) -> String {
        // Tokens first, so homographs can look at their neighbours.
        enum T { W(String), P(char), S }
        let mut toks: Vec<T> = vec![];
        let mut word = String::new();
        for c in text.chars() {
            let c = match c { '’' | '‘' => '\'', '–' => '—', _ => c };
            if c.is_alphanumeric() || (c == '\'' && !word.is_empty()) { word.push(c); continue }
            if !word.is_empty() { toks.push(T::W(std::mem::take(&mut word))) }
            if matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '—' | '…' | '(' | ')' | '"' | '“' | '”') { toks.push(T::P(c)) }
            else if c == '-' || c.is_whitespace() { toks.push(T::S) }
        }
        if !word.is_empty() { toks.push(T::W(word)) }
        let mut out = String::new();
        for (i, t) in toks.iter().enumerate() {
            match t {
                T::W(w) => {
                    // Neighbouring words in the same clause (punctuation breaks the link).
                    let prev = toks[..i].iter().rev().find(|t| !matches!(t, T::S)).and_then(|t| if let T::W(p) = t { Some(p.to_lowercase()) } else { None });
                    let next = toks[i + 1..].iter().find(|t| !matches!(t, T::S)).and_then(|t| if let T::W(n) = t { Some(n.to_lowercase()) } else { None });
                    if !out.is_empty() && !out.ends_with(' ') { out.push(' ') }
                    // "US" is the country ("you ess") unless the whole line is shouting ("TELL US").
                    if w == "US" {
                        let caps = |t: Option<&T>| matches!(t, Some(T::W(n)) if n.len() > 1 && n.chars().all(|c| c.is_ascii_uppercase()));
                        let shout = caps(toks[..i].iter().rev().find(|t| !matches!(t, T::S))) || caps(toks[i + 1..].iter().find(|t| !matches!(t, T::S)));
                        if !shout { out.push_str(&["U", "S"].iter().map(|c| self.get(c).unwrap_or_default()).collect::<Vec<_>>().join(" ")); continue }
                    }
                    out.push_str(&homograph(w, prev.as_deref(), next.as_deref()).map(str::to_string).unwrap_or_else(|| self.word(w)));
                }
                T::P(c) => { while out.ends_with(' ') { out.pop(); } out.push(*c); out.push(' ') }
                T::S => { if !out.is_empty() && !out.ends_with(' ') { out.push(' ') } }
            }
        }
        out.trim().to_string()
    }
}

/// Words that come before a past participle / past tense ("has read", "was read").
const PERFECT: &[&str] = &["have", "has", "had", "having", "'ve", "i've", "we've", "you've", "they've", "he's", "she's", "it's", "i'd", "we'd", "they'd",
    "was", "were", "been", "being", "is", "are", "am", "be", "already", "just", "widely", "well", "never", "once", "recently", "previously", "badly", "carefully"];
/// Words that come before a bare verb ("to read", "can read", "we live").
const BARE: &[&str] = &["to", "will", "would", "can", "could", "should", "must", "might", "may", "shall", "cannot", "can't", "won't", "don't", "doesn't",
    "didn't", "did", "do", "does", "please", "let's", "i", "we", "you", "they", "and", "or", "often", "always", "usually", "rarely"];

/// Spelling-alike words whose sound depends on use (misaki lists both; the lexicon keeps one).
fn homograph(w: &str, prev: Option<&str>, next: Option<&str>) -> Option<&'static str> {
    let l = w.to_lowercase();
    let after = |set: &[&str]| prev.is_some_and(|p| set.contains(&p));
    match l.as_str() {
        // Past "red" after have/was/…, or before "by" ("read by millions"); else present "reed".
        "read" | "reread" => {
            let past = after(PERFECT) || next == Some("by") || (prev.is_some_and(|p| ["he", "she", "it", "who", "that", "which"].contains(&p)) && next != Some("to"));
            let re = l == "reread";
            Some(match (past, re) { (true, false) => "ɹˈɛd", (false, false) => "ɹˈid", (true, true) => "ɹiɹˈɛd", (false, true) => "ɹˌiɹˈid" })
        }
        "misread" | "proofread" if after(PERFECT) => Some(if l == "misread" { "mˌɪsɹˈɛd" } else { "pɹˈufɹˌɛd" }),
        // Verb after to/can/we…; otherwise the adjective / noun.
        "live" => Some(if after(BARE) { "lˈɪv" } else { "lˈIv" }),
        "lives" => Some(if prev.is_some_and(|p| ["he", "she", "it", "who", "that", "which", "still"].contains(&p)) { "lˈɪvz" } else { "lˈIvz" }),
        "close" => Some(if after(BARE) { "klˈOz" } else { "klˈOs" }),
        "use" => Some(if after(BARE) { "jˈuz" } else if after(&["the", "a", "of", "no", "any", "its", "their", "in", "for"]) { "jˈus" } else { "jˈuz" }),
        "record" => Some(if after(BARE) { "ɹəkˈɔɹd" } else { "ɹˈɛkəɹd" }),
        "present" => Some(if after(BARE) { "pɹizˈɛnt" } else { "pɹˈɛzᵊnt" }),
        _ => None,
    }
}

/// English suffix voicing: -s is /s/ after a voiceless sound, /ɪz/ after a sibilant;
/// -ed is /t/ after a voiceless sound, /ᵻd/ after t or d.
fn suffix_sound(stem: &str, add: &'static str) -> &'static str {
    let last = stem.chars().rev().find(|c| !matches!(c, 'ˈ' | 'ˌ' | 'ː')).unwrap_or(' ');
    match add {
        "z" if matches!(last, 's' | 'z' | 'ʃ' | 'ʒ' | 'ʧ' | 'ʤ') => "ɪz",
        "z" if matches!(last, 'p' | 't' | 'k' | 'f' | 'θ') => "s",
        "d" if matches!(last, 't' | 'd') => "ᵻd",
        "d" if matches!(last, 'p' | 'k' | 'f' | 's' | 'ʃ' | 'ʧ' | 'θ') => "t",
        _ => add,
    }
}

/// A bare four-digit run from 1100 to 2099 read as a year: "1970" → "nineteen seventy",
/// "1905" → "nineteen oh five", "1900" → "nineteen hundred", "2005" → "two thousand five",
/// "2026" → "twenty twenty six". Quantities are usually written with a comma ("1,970").
pub fn year_words(d: &str) -> Option<String> {
    if d.len() != 4 || d.starts_with('0') { return None }
    let n: u64 = d.parse().ok()?;
    if !(1100..=2099).contains(&n) { return None }
    let (hi, lo) = (n / 100, n % 100);
    if (2000..2010).contains(&n) { return Some(number_words(d)) }
    let hi = number_words(&hi.to_string());
    Some(match lo { 0 => format!("{hi} hundred"), 1..=9 => format!("{hi} oh {}", number_words(&lo.to_string())), _ => format!("{hi} {}", number_words(&lo.to_string())) })
}

/// Units after a number ("64GB", "120Hz", "5km"), as spoken.
const UNITS: &[(&str, &str)] = &[
    ("KB", "kilobytes"), ("MB", "megabytes"), ("GB", "gigabytes"), ("TB", "terabytes"), ("PB", "petabytes"),
    ("Kb", "kilobits"), ("Mb", "megabits"), ("Gb", "gigabits"), ("kbps", "kilobits per second"), ("Mbps", "megabits per second"), ("Gbps", "gigabits per second"),
    ("Hz", "hertz"), ("kHz", "kilohertz"), ("MHz", "megahertz"), ("GHz", "gigahertz"),
    ("mm", "millimetres"), ("cm", "centimetres"), ("km", "kilometres"), ("m", "metres"), ("nm", "nanometres"),
    ("mg", "milligrams"), ("kg", "kilograms"), ("g", "grams"), ("lb", "pounds"), ("lbs", "pounds"), ("oz", "ounces"),
    ("ml", "millilitres"), ("mL", "millilitres"), ("L", "litres"),
    ("mph", "miles per hour"), ("kph", "kilometres per hour"), ("km/h", "kilometres per hour"), ("fps", "frames per second"),
    ("ms", "milliseconds"), ("ns", "nanoseconds"), ("s", "seconds"), ("sec", "seconds"), ("min", "minutes"), ("hr", "hours"), ("hrs", "hours"), ("h", "hours"),
    ("mAh", "milliamp hours"), ("Wh", "watt hours"), ("kWh", "kilowatt hours"), ("W", "watts"), ("kW", "kilowatts"), ("MW", "megawatts"), ("GW", "gigawatts"), ("V", "volts"), ("A", "amps"),
    ("px", "pixels"), ("MP", "megapixels"), ("dB", "decibels"), ("x", "times"), ("X", "times"), ("yo", "year old"),
    ("am", "A M"), ("pm", "P M"), ("AM", "A M"), ("PM", "P M"), ("k", "thousand"), ("K", "K"), ("bn", "billion"), ("tn", "trillion"),
];

/// Words that mix digits and letters, said the way people say them: "5G" → "5 G", "4K" → "4 K",
/// "M2" → "M 2", "64GB" → "64 gigabytes", "1080p" → "ten eighty p", "x86" → "X 86",
/// "mp3" → "M P 3", "B2B" → "B 2 B", "COVID19" → "COVID 19", "v2" → "version 2".
/// Returns text for `phrase` (digit runs become their own words), or None if there are no digits.
pub fn mixed_words(w: &str) -> Option<String> {
    let w = w.trim_end_matches('\'');
    if !w.chars().any(|c| c.is_ascii_digit()) || !w.chars().any(|c| c.is_alphabetic()) { return None }
    // Runs of digits and of letters.
    let mut runs: Vec<(bool, String)> = vec![];
    for c in w.chars() {
        let d = c.is_ascii_digit();
        match runs.last_mut() { Some((rd, r)) if *rd == d => r.push(c), _ => runs.push((d, c.to_string())) }
    }
    // One number then a unit.
    if runs.len() == 2 && runs[0].0 {
        let (n, u) = (&runs[0].1, runs[1].1.as_str());
        if matches!(u, "p" | "i") && ["240", "360", "480", "720", "1080", "1440", "2160", "4320"].contains(&n.as_str()) {
            let num = if n == "1080" { "ten eighty".to_string() } else if n == "1440" { "fourteen forty".into() } else if n == "2160" { "twenty one sixty".into() } else if n == "4320" { "forty three twenty".into() } else { n.clone() };
            return Some(format!("{num} {u}"));
        }
        if let Some((_, say)) = UNITS.iter().find(|(k, _)| *k == u) {
            let say = if n == "1" { say.strip_suffix('s').unwrap_or(say) } else { say };
            return Some(format!("{n} {say}"));
        }
    }
    let mut out = vec![];
    for (i, (d, r)) in runs.iter().enumerate() {
        if *d { out.push(r.clone()); continue }
        let lower = r.to_lowercase();
        if i == 0 && runs.len() == 2 && lower == "v" { out.push("version".into()); continue }
        // Short or all-caps letter runs are initials (5G, M2, mp3, B2B); longer ones are words (COVID19, iPhone15).
        let caps = r.chars().all(|c| c.is_uppercase());
        let words3 = ["ios", "max", "pro", "air", "one", "lte", "mini", "plus"];
        if r.chars().count() <= 3 && (caps || !words3.contains(&lower.as_str())) {
            out.push(r.chars().map(|c| c.to_uppercase().to_string()).collect::<Vec<_>>().join(" "));
            continue;
        }
        out.push(r.clone());
    }
    Some(out.join(" "))
}

/// Ordinals: "10th" → "tenth", "1st" → "first", "22nd" → "twenty second", "103rd" → "one
/// hundred third", "40th" → "fortieth", "12th" → "twelfth".
pub fn ordinal_words(w: &str) -> Option<String> {
    let low = w.to_ascii_lowercase();
    let d = ["st", "nd", "rd", "th"].iter().find_map(|s| low.strip_suffix(s))?;
    if d.is_empty() || d.len() > 9 || !d.chars().all(|c| c.is_ascii_digit()) { return None }
    let words = number_words(d);
    let (head, last) = words.rsplit_once(' ').map_or(("", words.as_str()), |(h, l)| (h, l));
    let ord = match last {
        "one" => "first".into(), "two" => "second".into(), "three" => "third".into(), "five" => "fifth".into(),
        "eight" => "eighth".into(), "nine" => "ninth".into(), "twelve" => "twelfth".into(),
        l if l.ends_with('y') => format!("{}ieth", &l[..l.len() - 1]),
        l => format!("{l}th"),
    };
    Some(if head.is_empty() { ord } else { format!("{head} {ord}") })
}

/// Decades: "70s" / "'70s" → "seventies", "1970s" → "nineteen seventies", "2000s" →
/// "two thousands", "1900s" → "nineteen hundreds". The tokenizer drops the leading apostrophe.
pub fn decade_words(w: &str) -> Option<String> {
    let d = w.strip_suffix("'s").or_else(|| w.strip_suffix('s'))?;
    if d.is_empty() || !d.chars().all(|c| c.is_ascii_digit()) { return None }
    let n: u64 = d.parse().ok()?;
    let words = match d.len() { 2 if n % 10 == 0 && n >= 10 => number_words(d), 4 => year_words(d).unwrap_or_else(|| number_words(d)), _ => return None };
    Some(match words.rsplit_once(' ').map_or(words.as_str(), |(_, l)| l) {
        l if l.ends_with('y') => format!("{}ies", &words[..words.len() - 1]),
        _ => format!("{words}s"),
    })
}

/// Plain English for a digit run (0 to 999 999 999 999); longer runs read digit by digit.
pub fn number_words(d: &str) -> String {
    const ONES: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    fn under_1000(n: u64) -> String {
        let mut p = vec![];
        if n >= 100 { p.push(format!("{} hundred", ONES[(n / 100) as usize])) }
        let r = n % 100;
        if r >= 20 { p.push(if r % 10 == 0 { TENS[(r / 10) as usize].to_string() } else { format!("{} {}", TENS[(r / 10) as usize], ONES[(r % 10) as usize]) }) } else if r > 0 || n == 0 { p.push(ONES[r as usize].to_string()) }
        p.join(" ")
    }
    let Ok(mut n) = d.parse::<u64>() else { return d.chars().map(|c| ONES[c as usize - '0' as usize]).collect::<Vec<_>>().join(" ") };
    if d.len() > 12 || (d.len() > 1 && d.starts_with('0')) { return d.chars().map(|c| ONES[c as usize - '0' as usize]).collect::<Vec<_>>().join(" ") }
    if n == 0 { return "zero".into() }
    let mut parts = vec![];
    for scale in ["", " thousand", " million", " billion"] {
        let g = n % 1000;
        if g > 0 { parts.push(format!("{}{scale}", under_1000(g))) }
        n /= 1000;
        if n == 0 { break }
    }
    parts.reverse();
    parts.join(" ")
}

/// Kokoro's phoneme → id table (`symbol\tid` lines).
pub struct Vocab { ids: HashMap<char, i64> }

impl Vocab {
    pub fn from_tsv(s: &str) -> Self {
        let ids = s.lines().filter_map(|l| { let (k, v) = l.rsplit_once('\t')?; Some((k.chars().next()?, v.parse().ok()?)) }).collect();
        Self { ids }
    }
    /// Unknown symbols are dropped.
    pub fn tokens(&self, phonemes: &str) -> Vec<i64> { phonemes.chars().filter_map(|c| self.ids.get(&c).copied()).collect() }
}

/// Split a token run into ≤ MAX_TOKENS windows, preferring to cut after a space.
pub fn windows(tokens: &[i64], space: i64) -> Vec<&[i64]> {
    let mut out = vec![];
    let mut rest = tokens;
    while rest.len() > MAX_TOKENS {
        let cut = rest[..MAX_TOKENS].iter().rposition(|&t| t == space).map_or(MAX_TOKENS, |i| i + 1);
        out.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    if !rest.is_empty() { out.push(rest) }
    out
}

/// 16-bit mono WAV bytes.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF"); b.extend_from_slice(&(36 + data).to_le_bytes()); b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes()); b.extend_from_slice(&1u16.to_le_bytes()); b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&SAMPLE_RATE.to_le_bytes()); b.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes()); b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data"); b.extend_from_slice(&data.to_le_bytes());
    for s in samples { b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()) }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex() -> Lexicon { Lexicon::from_tsv("capability\tkˌApəbˈɪləɾi\nhello\thəlˈO\nworld\twˈɜɹld\nwalk\twˈɔk\nX\tˈɛks\nM\tˈɛm\nR\tˈɑɹ\nMonero\tmənˈɛɹO\none\twˈʌn\ntwenty\ttwˈɛnti\nthree\tθɹˈi\nU\tjˈu\nS\tˈɛs\nus\tˈʌs\n") }

    #[test]
    fn phrases() {
        let l = lex();
        assert_eq!(l.phrase("Hello, world!"), "həlˈO, wˈɜɹld!");
        assert_eq!(l.phrase("walked"), "wˈɔkt");
        assert_eq!(l.phrase("a world"), "ɐ wˈɜɹld");
        assert_eq!(l.phrase("XMR"), "ˈɛks ˈɛm ˈɑɹ");
        assert_eq!(l.phrase("XMRs"), "ˈɛks ˈɛm ˈɑɹz");
        assert_eq!(l.phrase("Capabilities"), "kˌApəbˈɪləɾiz");
        assert!(l.phrase("I have read it").contains("ɹˈɛd"));
        assert!(l.phrase("Read aloud").starts_with("ɹˈid"));
        assert!(l.phrase("to read").ends_with("ɹˈid"));
        assert!(l.phrase("it was read by many").contains("ɹˈɛd"));
        assert!(l.phrase("we live here").contains("lˈɪv"));
        assert!(l.phrase("a live show").contains("lˈIv"));
        assert_eq!(l.phrase("monero’s"), "mənˈɛɹOz");
        assert_eq!(l.phrase("23"), "twˈɛnti θɹˈi");
        let us = format!("{} {}", l.get("U").unwrap(), l.get("S").unwrap());
        assert!(l.phrase("the US economy").contains(&us));
        assert!(!l.phrase("tell us now").contains(&us));
        assert!(!l.phrase("TELL US NOW").contains(&us));
    }

    #[test]
    fn numbers() {
        assert_eq!(number_words("0"), "zero");
        assert_eq!(number_words("115"), "one hundred fifteen");
        assert_eq!(number_words("2026"), "two thousand twenty six");
        assert_eq!(number_words("1000000"), "one million");
        assert_eq!(number_words("007"), "zero zero seven");
        for (y, w) in [("1970", "nineteen seventy"), ("1905", "nineteen oh five"), ("1900", "nineteen hundred"), ("2005", "two thousand five"), ("2000", "two thousand"), ("2026", "twenty twenty six"), ("1492", "fourteen ninety two")] {
            assert_eq!(year_words(y).as_deref(), Some(w));
        }
        for q in ["999", "3000", "0970", "12345"] { assert_eq!(year_words(q), None) }
        for (w, d) in [("70s", "seventies"), ("70's", "seventies"), ("1970s", "nineteen seventies"), ("1900s", "nineteen hundreds"), ("2000s", "two thousands"), ("2010s", "twenty tens"), ("10s", "tens")] {
            assert_eq!(decade_words(w).as_deref(), Some(d));
        }
        for q in ["5s", "75s", "s", "abcs"] { assert_eq!(decade_words(q), None) }
        for (w, o) in [("10th", "tenth"), ("1st", "first"), ("2nd", "second"), ("3rd", "third"), ("22nd", "twenty second"), ("40th", "fortieth"), ("12th", "twelfth"), ("103rd", "one hundred third"), ("100th", "one hundredth")] {
            assert_eq!(ordinal_words(w).as_deref(), Some(o));
        }
        for q in ["th", "5x", "1stx"] { assert_eq!(ordinal_words(q), None) }
        for (w, m) in [("5G", "5 G"), ("4K", "4 K"), ("M2", "M 2"), ("64GB", "64 gigabytes"), ("1GB", "1 gigabyte"), ("120Hz", "120 hertz"), ("1080p", "ten eighty p"),
            ("720p", "720 p"), ("x86", "X 86"), ("mp3", "M P 3"), ("B2B", "B 2 B"), ("COVID19", "COVID 19"), ("v2", "version 2"), ("3D", "3 D"), ("2FA", "2 F A"),
            ("10x", "10 times"), ("5km", "5 kilometres"), ("5000mAh", "5000 milliamp hours"), ("7pm", "7 P M"), ("Q3", "Q 3"), ("iPhone15", "iPhone 15"), ("A17", "A 17"), ("50k", "50 thousand")] {
            assert_eq!(mixed_words(w).as_deref(), Some(m), "{w}");
        }
        assert_eq!(mixed_words("hello"), None);
        assert_eq!(mixed_words("123"), None);
    }

    #[test]
    fn vocab_and_windows() {
        let v = Vocab::from_tsv(" \t16\na\t43\nˈ\t156\n");
        assert_eq!(v.tokens("ˈa a?"), vec![156, 43, 16, 43]);
        let t: Vec<i64> = (0..1200).map(|i| if i % 10 == 9 { 16 } else { 1 }).collect();
        let w = windows(&t, 16);
        assert!(w.iter().all(|x| x.len() <= MAX_TOKENS));
        assert_eq!(w.iter().map(|x| x.len()).sum::<usize>(), 1200);
        assert_eq!(*w[0].last().unwrap(), 16);
    }

    #[test]
    fn wav_header() {
        let b = wav(&[0.0, 1.0]);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(b.len(), 48);
    }
}
