//! Web suggestions (Phase 8): off by default. When the user opts in (with an
//! explicit "what you type goes to DuckDuckGo" sheet), queries typed in the
//! home pill are sent to DuckDuckGo's autocomplete, and its phrases show as
//! rows that open a web search. Never for T9 digits, commands, the drawer
//! filter, or very short text.

use crate::SearchConfig;

pub const PROVIDER: &str = "DuckDuckGo";
pub const HOST: &str = "duckduckgo.com";
/// Shortest query sent.
pub const MIN_CHARS: usize = 3;
pub const MAX_ROWS: usize = 3;

/// Whether `q` may be sent: opted in, long enough, not keypad digits or a
/// `>`/`#` command.
pub fn should_query(q: &str, cfg: &SearchConfig) -> bool {
    let q = q.trim();
    cfg.web_suggestions
        && q.chars().count() >= MIN_CHARS
        && !q.starts_with(['>', '#'])
        && !q.chars().all(|c| c.is_ascii_digit() || c == '*' || c == '#')
}

fn encode(q: &str) -> String {
    let mut out = String::new();
    for b in q.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn url(q: &str) -> String {
    format!("https://{HOST}/ac/?q={}&type=list", encode(q))
}

/// Parse `["query", ["phrase", …]]`; drops the query itself and blanks.
pub fn parse(body: &str, q: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(v)) = serde_json::from_str::<serde_json::Value>(body) else { return vec![] };
    let q = q.trim().to_lowercase();
    v.get(1)
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.to_lowercase() != q)
        .take(MAX_ROWS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_rules() {
        let mut c = SearchConfig::default();
        assert!(!c.web_suggestions);
        assert!(!should_query("weather", &c));
        c.web_suggestions = true;
        assert!(should_query("weather", &c));
        assert!(!should_query("we", &c));
        assert!(!should_query("744", &c));
        assert!(!should_query(">theme", &c));
    }

    #[test]
    fn url_encodes() {
        assert_eq!(url(" rust & gpui "), "https://duckduckgo.com/ac/?q=rust+%26+gpui&type=list");
        assert_eq!(url("café"), "https://duckduckgo.com/ac/?q=caf%C3%A9&type=list");
    }

    #[test]
    fn parses_list() {
        let b = r#"["weath",["weather","weather tomorrow","weatherford",""," ","x","y"]]"#;
        assert_eq!(parse(b, "weath"), vec!["weather", "weather tomorrow", "weatherford"]);
        assert_eq!(parse(r#"["weather",["Weather","weather radar"]]"#, "weather"), vec!["weather radar"]);
        assert!(parse("garbage", "x").is_empty());
    }
}
