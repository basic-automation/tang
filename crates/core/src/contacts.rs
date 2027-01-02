//! Contacts in search (Phase 8): matched by name with the app rules (word
//! starts, initials, T9, accents folded), behind their own minimum query
//! length ([`crate::SearchConfig::contacts_min_chars`]).

use crate::search::{search_in, Index};
use crate::{App, SearchConfig, Source, Usage};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    /// ContactsContract.Contacts._ID.
    pub id: i64,
    pub lookup: String,
    pub name: String,
}

/// Decode the bridge's `id \t lookup \t name` lines (bad lines skipped).
pub fn decode(flat: &str) -> Vec<Contact> {
    flat.lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let id = f.next()?.parse().ok()?;
            let lookup = f.next()?.to_string();
            let name = f.next()?.trim().to_string();
            (!name.is_empty()).then_some(Contact { id, lookup, name })
        })
        .collect()
}

/// Search index for `contacts` (build once per list, reuse per keystroke).
pub fn index(contacts: &[Contact]) -> Vec<App> {
    contacts
        .iter()
        .map(|c| {
            let mut a = App::new(format!("contact/{}", c.id).as_str(), c.name.clone());
            a.keywords.clear();
            a.add(Source::Tag, ["contact", "people", "person"]);
            a
        })
        .collect()
}

/// (index into the contacts behind `idx`, score), best first, at most `max`.
/// Scores are on the app scale, so callers can interleave with app hits.
pub fn search(idx: &[App], query: &str, cfg: &SearchConfig, max: usize) -> Vec<(usize, f64)> {
    search_prepared(&prepare(idx), idx, query, cfg, max)
}

/// `idx` ready for [`search_prepared`]: nobody hidden, no keyword generic.
pub fn prepare(idx: &[App]) -> Index {
    Index::new(idx, &SearchConfig { generic_fraction: 1.0, ..SearchConfig::default() })
}

/// [`search`] with the list prepared once by [`prepare`].
pub fn search_prepared(index: &Index, idx: &[App], query: &str, cfg: &SearchConfig, max: usize) -> Vec<(usize, f64)> {
    let q = query.trim();
    if !cfg.contacts || q.chars().count() < cfg.contacts_min_chars.max(1) {
        return vec![];
    }
    let mut c = SearchConfig::default();
    c.generic_fraction = 1.0;
    // Only the name: the shared "contact" tag must not match every row.
    c.weights.insert(Source::Tag, 0.0);
    search_in(index, idx, q, &Usage::default(), 0, &c).into_iter().filter(|h| h.score > 0.0).take(max).map(|h| (h.index, h.score)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people() -> Vec<Contact> {
        decode("1\tk1\tAda Lovelace\n2\tk2\tGrace Hopper\nbad line\n3\tk3\t  \n4\tk4\tÉmile Zola\n")
    }

    #[test]
    fn decodes_and_skips_bad_lines() {
        let p = people();
        assert_eq!(p.len(), 3);
        assert_eq!(p[1], Contact { id: 2, lookup: "k2".into(), name: "Grace Hopper".into() });
    }

    #[test]
    fn off_and_min_chars() {
        let p = people();
        let idx = index(&p);
        let mut cfg = SearchConfig::default();
        assert!(search(&idx, "grace", &cfg, 5).is_empty(), "off by default");
        cfg.contacts = true;
        assert!(search(&idx, "g", &cfg, 5).is_empty(), "below min chars");
        let ids = |q: &str| search(&idx, q, &cfg, 5).into_iter().map(|h| h.0).collect::<Vec<_>>();
        assert_eq!(ids("gr"), vec![1]);
        assert_eq!(ids("hopper"), vec![1]);
        assert_eq!(ids("emile"), vec![2], "accents fold");
        assert!(search(&idx, "contact", &cfg, 5).is_empty(), "tag alone never matches");
    }
}
