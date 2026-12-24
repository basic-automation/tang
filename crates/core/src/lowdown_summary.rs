//! Lowdown summary (Phase 9, "Summarize with on-device AI"): the top ranked candidates go to
//! a small on-device model (Mummu, Phase 17 decision 2026-12-24) as typed slots; its 1–2
//! sentences show only when every number, time and name in them is found in the slots.
//! Any miss, overrun or error → the template line. Unchecked text never shows.

use crate::lowdown::{Candidate, CandidateKind};

/// Most candidates handed to the model.
pub const MAX_SLOTS: usize = 8;
/// Longest summary shown (characters).
pub const MAX_CHARS: usize = 140;
/// No run at or below this battery level unless charging.
pub const MIN_BATTERY: u8 = 20;

/// One ranked item as the model sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub kind: CandidateKind,
    pub text: String,
}

/// The top `MAX_SLOTS` candidates as slots (headline, then line 2 when there is one).
pub fn slots(ranked: &[Candidate]) -> Vec<Slot> {
    ranked
        .iter()
        .take(MAX_SLOTS)
        .map(|c| {
            let text = if c.line2.is_empty() { c.headline.clone() } else { format!("{} — {}", c.headline, c.line2) };
            Slot { kind: c.kind.clone(), text }
        })
        .collect()
}

/// The prompt: Tang's voice, the hour, the facts as plain lines (no internal kind labels:
/// small models echo them) and worked examples of the wanted shape.
pub fn prompt(slots: &[Slot], hour: u8) -> String {
    let mut p = format!(
        "Write the one-line Lowdown for a phone's home screen: one or two short sentences, under \
         {MAX_CHARS} characters, playful, with a word ending in -ang if it fits. Start with the \
         first fact. Copy every time, number and name exactly as written; add no facts.\n\n\
         Facts:\n3 thangs today, first at 9:30 AM\n2 h free between thangs\n\
         Lowdown: 3 thangs today, first at 9:30 AM, then 2 h free to hang.\n\n\
         Facts:\nStandup with Sam in 25 min — Room 4\n\
         Lowdown: Standup with Sam in 25 min in Room 4. Off you sprang!\n\n\
         It is {hour}:00.\nFacts:\n"
    );
    for s in slots {
        p.push_str(&s.text);
        p.push('\n');
    }
    p.push_str("Lowdown:");
    p
}

/// Generates text from a prompt (the Mummu runner in the app, a fake in tests).
pub trait Generator {
    fn generate(&mut self, prompt: &str, max_tokens: u32) -> Result<String, String>;
}

/// Tokens of output that must be backed by the slots: numbers (times, counts, temperatures)
/// and capitalised words that are not the first word of a sentence.
fn facts(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut sentence_start = true;
    for raw in text.split_whitespace() {
        let w: String = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != ':').to_string();
        if w.is_empty() {
            continue;
        }
        if w.chars().any(|c| c.is_ascii_digit()) {
            out.push(w.trim_end_matches(':').to_string());
        } else if !sentence_start && w.chars().next().is_some_and(char::is_uppercase) && w != "I" {
            out.push(w.clone());
        }
        sentence_start = raw.ends_with(['.', '!', '?']);
    }
    out
}

fn clean(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != ':').trim_end_matches(':').to_string()
}

/// Spelled-out counts and labels a model leaks from the prompt: never backed by the slots.
const BANNED: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve", "dozen", "couple", "several", "nextup", "daybrief", "allday", "leaveby",
    "weatherturn", "facts", "lowdown",
];

/// The text passes only when: non-empty, ≤ `MAX_CHARS`, ≤ 2 sentences; no spelled-out count
/// or leaked label; every number and name is a whole word of some slot; a number followed by
/// a word keeps that word ("3 free hours" is not backed by "3 thangs"); and every number and
/// name of the top headline is there, so a vague line never stands in for the main fact.
pub fn check(text: &str, slots: &[Slot]) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > MAX_CHARS || t.matches(['.', '!', '?']).count() > 2 {
        return false;
    }
    let raw: Vec<&str> = t.split_whitespace().collect();
    if raw.iter().any(|w| BANNED.contains(&clean(w).to_lowercase().as_str())) {
        return false;
    }
    let slot_raw: Vec<&str> = slots.iter().flat_map(|s| s.text.split_whitespace()).collect();
    let words: std::collections::HashSet<String> = slot_raw.iter().map(|w| clean(w)).collect();
    if !facts(t).iter().all(|f| words.contains(f)) {
        return false;
    }
    let pairs: std::collections::HashSet<(String, String)> =
        slot_raw.windows(2).map(|p| (clean(p[0]), clean(p[1]).to_lowercase())).collect();
    for p in raw.windows(2) {
        let n = clean(p[0]);
        let ends_clean = p[0].ends_with(|c: char| c.is_alphanumeric());
        if ends_clean && n.chars().any(|c| c.is_ascii_digit()) && p[1].starts_with(char::is_alphabetic) {
            if !pairs.contains(&(n, clean(p[1]).to_lowercase())) {
                return false;
            }
        }
    }
    let have: std::collections::HashSet<String> = raw.iter().map(|w| clean(w)).collect();
    let head = slots.first().map(|s| s.text.split(" — ").next().unwrap_or("")).unwrap_or("");
    head.split_whitespace()
        .map(clean)
        .filter(|w| w.chars().any(|c| c.is_ascii_digit()) || w.chars().next().is_some_and(char::is_uppercase))
        .all(|w| have.contains(&w))
}

/// Run the model and return its text only when it passes [`check`]; else `template`.
pub fn summarize(g: &mut dyn Generator, ranked: &[Candidate], hour: u8, template: &str) -> String {
    let s = slots(ranked);
    if s.is_empty() {
        return template.to_string();
    }
    match g.generate(&prompt(&s, hour), 64) {
        Ok(out) => {
            let out = out.trim().trim_matches('"').trim().to_string();
            if check(&out, &s) { out } else { template.to_string() }
        }
        Err(_) => template.to_string(),
    }
}

/// The cached summary: resume only reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cache {
    /// Hour (0–23) and day of the run.
    pub hour: Option<(u32, u8)>,
    /// The top candidate it was made for ("big change" = a new top item).
    pub top: String,
    pub text: String,
}

/// A stable key for the top candidate (kind + headline).
pub fn top_key(ranked: &[Candidate]) -> String {
    ranked.first().map(|c| format!("{:?}|{}", c.kind, c.headline)).unwrap_or_default()
}

/// Run now? Once per hour and on a new top item; never at ≤ 20 % battery unless charging.
pub fn should_run(c: &Cache, day: u32, hour: u8, top: &str, battery: u8, charging: bool) -> bool {
    if battery <= MIN_BATTERY && !charging {
        return false;
    }
    c.hour != Some((day, hour)) || c.top != top
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lowdown::{Feat, Tap};

    fn cand(kind: CandidateKind, h: &str, l2: &str) -> Candidate {
        Candidate { kind, score: 1.0, headline: h.into(), line2: l2.into(), tap: Tap::Calendar, feat: Feat::default() }
    }
    fn day() -> Vec<Candidate> {
        vec![
            cand(CandidateKind::DayBrief, "3 thangs today, first at 9:30 AM", "2 h free between thangs"),
            cand(CandidateKind::NextUp, "Standup with Sam in 25 min", "Room 4"),
        ]
    }
    struct Fake(Result<String, String>);
    impl Generator for Fake {
        fn generate(&mut self, p: &str, _: u32) -> Result<String, String> {
            assert!(p.contains("Standup with Sam") && p.ends_with("Lowdown:"));
            self.0.clone()
        }
    }

    #[test]
    fn checked_text_shows() {
        let out = "3 thangs today, first at 9:30 AM, then 2 h free to hang.";
        assert_eq!(summarize(&mut Fake(Ok(out.into())), &day(), 9, "T"), out);
    }

    #[test]
    fn invented_time_name_or_number_falls_back() {
        for bad in [
            "First thang at 10:30 AM, slang.",
            "Standup with Alex in 25 min.",
            "5 thangs today, bang.",
            "Standup in 5 min, Samuel.",
            // Seen from real models on 2026-12-24 (Mummu 0.7.1 eval): all wrong, all passed the old check.
            "Today's 3 free hours are the only thing that matters!",
            "Morning matters: three tasks, a break, a design review, and a productive day ahead!",
            "Meet the new kid at the library – newfangled and a bit spooky.",
            "Free hang design review",
            "NextUp: Standup with Sam in 25 min.",
        ] {
            assert_eq!(summarize(&mut Fake(Ok(bad.into())), &day(), 9, "T"), "T", "{bad}");
        }
    }

    #[test]
    fn overrun_error_and_three_sentences_fall_back() {
        let long = "Sam ".repeat(40);
        assert_eq!(summarize(&mut Fake(Ok(long)), &day(), 9, "T"), "T");
        assert_eq!(summarize(&mut Fake(Err("oom".into())), &day(), 9, "T"), "T");
        assert_eq!(summarize(&mut Fake(Ok("Hey. Ho. Bang.".into())), &day(), 9, "T"), "T");
        assert_eq!(summarize(&mut Fake(Ok("  ".into())), &day(), 9, "T"), "T");
    }

    #[test]
    fn at_most_eight_slots() {
        let many: Vec<_> = (0..12).map(|i| cand(CandidateKind::NextUp, &format!("E{i}"), "")).collect();
        assert_eq!(slots(&many).len(), MAX_SLOTS);
    }

    #[test]
    fn runs_hourly_on_a_new_top_and_never_on_low_battery() {
        let top = top_key(&day());
        let c = Cache { hour: Some((5, 9)), top: top.clone(), text: "x".into() };
        assert!(!should_run(&c, 5, 9, &top, 80, false));
        assert!(should_run(&c, 5, 10, &top, 80, false));
        assert!(should_run(&c, 5, 9, "NextUp|other", 80, false));
        assert!(!should_run(&c, 5, 10, &top, 20, false));
        assert!(should_run(&c, 5, 10, &top, 20, true));
    }
}
