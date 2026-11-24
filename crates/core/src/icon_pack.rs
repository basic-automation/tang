//! Icon packs (Phase 6): ADW / Nova appfilter components and coverage of
//! the installed apps. Style strings match Phase 5 bundles'
//! `icons = "original" | "tinted" | "pack:‹id›"`.

use std::collections::HashSet;

/// `ComponentInfo{pkg/cls}` → (pkg, cls); `.cls` is expanded against pkg.
pub fn parse_component(s: &str) -> Option<(String, String)> {
    let inner = s.trim().strip_prefix("ComponentInfo{")?.strip_suffix('}')?;
    let (pkg, cls) = inner.split_once('/')?;
    if pkg.is_empty() || cls.is_empty() {
        return None;
    }
    let cls = if let Some(rest) = cls.strip_prefix('.') { format!("{pkg}.{rest}") } else { cls.to_string() };
    Some((pkg.to_string(), cls))
}

/// Components a pack draws, from `iconPackComponents` lines.
pub fn components(lines: &str) -> HashSet<(String, String)> {
    lines.lines().filter_map(parse_component).collect()
}

/// Which of `apps` (pkg, cls) the pack covers; (covered, total).
pub fn coverage<'a>(pack: &HashSet<(String, String)>, apps: impl IntoIterator<Item = (&'a str, &'a str)>) -> (usize, usize) {
    let mut n = 0;
    let mut t = 0;
    for (p, c) in apps {
        t += 1;
        if pack.contains(&(p.to_string(), c.to_string())) {
            n += 1;
        }
    }
    (n, t)
}

/// The pack id of a `pack:‹id›` style.
pub fn pack_id(style: &str) -> Option<&str> {
    style.strip_prefix("pack:").filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_components() {
        assert_eq!(parse_component("ComponentInfo{com.a/com.a.Main}"), Some(("com.a".into(), "com.a.Main".into())));
        assert_eq!(parse_component(" ComponentInfo{com.a/.Main} "), Some(("com.a".into(), "com.a.Main".into())));
        assert_eq!(parse_component("ComponentInfo{com.a}"), None);
        assert_eq!(parse_component(":CALENDAR"), None);
    }

    #[test]
    fn counts_coverage() {
        let pack = components("ComponentInfo{a/a.M}\nComponentInfo{b/.M}\njunk\n");
        assert_eq!(coverage(&pack, [("a", "a.M"), ("b", "b.M"), ("c", "c.M")]), (2, 3));
    }

    #[test]
    fn pack_ids() {
        assert_eq!(pack_id("pack:arcticons"), Some("arcticons"));
        assert_eq!(pack_id("pack:"), None);
        assert_eq!(pack_id("tinted"), None);
    }
}
