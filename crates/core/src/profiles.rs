//! Profile actions offered as search results: lock / unlock Private Space and
//! "End session" for a secondary user. Which ones exist depends on device
//! state the bridge reports ([`ProfileFacts`]); matching uses the same rules
//! as apps and settings.

use crate::{search, App, SearchConfig, Source, Usage};

/// What the device looks like right now (from the bridge).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfileFacts {
    /// Private Space: `None` when there is none, `Some(locked)` otherwise.
    pub private: Option<bool>,
    /// The launcher runs as a secondary (non-system) user.
    pub secondary_user: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileAction {
    LockPrivate,
    UnlockPrivate,
    EndSession,
}

impl ProfileAction {
    pub fn title(self) -> &'static str {
        match self {
            ProfileAction::LockPrivate => "Lock private space",
            ProfileAction::UnlockPrivate => "Unlock private space",
            ProfileAction::EndSession => "End session",
        }
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            ProfileAction::LockPrivate => &["private", "private space", "lock", "hide private"],
            ProfileAction::UnlockPrivate => &["private", "private space", "unlock", "show private"],
            ProfileAction::EndSession => &["end session", "logout", "log out", "sign out", "switch user", "users"],
        }
    }

    /// The actions that make sense for `facts`, in display order.
    pub fn available(facts: ProfileFacts) -> Vec<ProfileAction> {
        let mut v = vec![];
        match facts.private {
            Some(true) => v.push(ProfileAction::UnlockPrivate),
            Some(false) => v.push(ProfileAction::LockPrivate),
            None => {}
        }
        if facts.secondary_user {
            v.push(ProfileAction::EndSession);
        }
        v
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActionHit {
    pub action: ProfileAction,
    pub score: f64,
    /// Matched char positions in the title.
    pub indices: Vec<u32>,
}

/// Rank the available actions for `query` (empty query → nothing). Scores use
/// the settings weight, so they sit beside settings rather than above apps.
pub fn search_actions(facts: ProfileFacts, query: &str, cfg: &SearchConfig) -> Vec<ActionHit> {
    let actions = ProfileAction::available(facts);
    if actions.is_empty() || query.trim().is_empty() {
        return vec![];
    }
    let index: Vec<App> = actions
        .iter()
        .map(|a| {
            let mut app = App::new(format!("action/{a:?}").as_str(), a.title());
            app.keywords.clear();
            app.add(Source::Tag, a.keywords().iter().copied());
            app
        })
        .collect();
    let mut c = cfg.clone();
    c.hidden.clear();
    c.generic_fraction = 1.0;
    c.weights.entry(Source::Tag).or_insert_with(|| Source::Tag.default_weight());
    c.min_chars.entry(Source::Tag).or_insert_with(|| Source::Tag.default_min_chars());
    let w = if cfg.settings_weight > 0.0 { cfg.settings_weight } else { 1.0 };
    search(&index, query, &Usage::default(), 0, &c)
        .into_iter()
        .map(|h| ActionHit { action: actions[h.index], score: h.score * w, indices: h.indices })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(f: ProfileFacts, q: &str) -> Vec<ProfileAction> {
        search_actions(f, q, &SearchConfig::default()).into_iter().map(|h| h.action).collect()
    }

    const LOCKED: ProfileFacts = ProfileFacts { private: Some(true), secondary_user: false };
    const OPEN: ProfileFacts = ProfileFacts { private: Some(false), secondary_user: false };

    #[test]
    fn nothing_without_private_space_or_secondary_user() {
        assert!(ProfileAction::available(ProfileFacts::default()).is_empty());
        assert!(top(ProfileFacts::default(), "private").is_empty());
        assert!(top(ProfileFacts::default(), "end session").is_empty());
    }

    #[test]
    fn offers_the_opposite_of_the_current_state() {
        assert_eq!(top(LOCKED, "private"), [ProfileAction::UnlockPrivate]);
        assert_eq!(top(OPEN, "private"), [ProfileAction::LockPrivate]);
        assert_eq!(top(OPEN, "lock"), [ProfileAction::LockPrivate]);
        assert_eq!(top(LOCKED, "unlock"), [ProfileAction::UnlockPrivate]);
        assert!(top(LOCKED, "").is_empty());
    }

    #[test]
    fn end_session_only_for_secondary_users() {
        let sec = ProfileFacts { private: None, secondary_user: true };
        assert_eq!(top(sec, "end session"), [ProfileAction::EndSession]);
        assert_eq!(top(sec, "logout"), [ProfileAction::EndSession]);
        assert!(top(OPEN, "end session").is_empty());
    }
}
