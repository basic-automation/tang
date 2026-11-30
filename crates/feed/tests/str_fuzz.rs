// Random-string fuzz of the pure text functions: none may panic on any input.
// Cheap LCG so it needs no extra dependency; fixed seeds keep it reproducible.
const PIECES: &[&str] = &[
    "a", "Z", " ", "  ", ".", "?", "!", "?.", "…", ",", ";", ":", "\n", "\r\n", "\t", "\"", "'", "(", ")",
    "<", ">", "&", "&amp;", "&#", "&#x1F980;", "&#99999999;", "<p>", "</p>", "<br>", "<a href=\"x\">", "<", "@",
    "/", "//", "http://", "https://", "x.com", ":", "#", "%", "%2", "=", "-", "_", "0", "9", "1.5", "-1",
    "é", "e\u{301}", "ß", "İ", "ﬁ", "🦀", "👍🏽", "\u{200d}", "\u{feff}", "日本", "ا", "\u{0}", "\\", "{", "}",
    "[", "]", "Mr.", "Dr.", "U.S.", "...", "?!", "!?", ".\"", "\".", "BEGIN:", "END:", "DTSTART:", "P1D",
    "PT", "T", "Z", "FREQ=", ";BYDAY=", "MO", "20261130", "com.", "app", ".m4a", "_", "+1", "rec-",
];
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); self.0 >> 33 }
}
fn inputs() -> Vec<String> {
    let mut out = vec![String::new()];
    for seed in 0..4000u64 {
        let mut r = Lcg(seed * 7919 + 1);
        let n = (r.next() % 24) as usize;
        let mut s = String::new();
        for _ in 0..n { s.push_str(PIECES[(r.next() as usize) % PIECES.len()]); }
        out.push(s);
    }
    out
}
fn check(name: &str, f: impl Fn(&str)) {
    for s in inputs() {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&s)));
        assert!(r.is_ok(), "{name} panicked on {s:?}");
    }
}
macro_rules! fuzz { ($($t:ident => $p:path),* $(,)?) => { $( #[test] fn $t() { std::panic::set_hook(Box::new(|_| {})); check(stringify!($p), |s| { let _ = $p(s); }); } )* } }
use tang_feed::*;
fuzz! {
    opml_import => opml::import, flog_host => flog::host, name_from_email => parse::name_from_email,
    parse_clean => parse::clean, classify => lists::classify, opml_paths => lists::opml_paths,
    acceptable => preview::acceptable, rules_status => rules::status_line, sibling_hosts => discover::sibling_hosts,
    root_of => discover::root_of, common_candidates => discover::common_candidates, normalise_input => discover::normalise_input,
    speak_clean => speak::clean, split_sentences => speak::split_sentences, check_url => fetch::check_url,
    retry_after => fetch::parse_retry_after, script_status => script::status_line, decode => reader::decode,
    byline => reader::byline, sanitize_author => reader::sanitize_author,
}

#[test]
fn check_url_survives_a_multibyte_char_at_byte_8() {
    assert!(fetch::check_url("httpé://x.com").is_err());
    assert!(fetch::check_url("https://é.com").is_ok());
}
