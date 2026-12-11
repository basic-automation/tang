//! Notification dot/count model: consumes a stream of post/update/remove
//! events and answers per-package dot and count, folder aggregation,
//! silent and conversation rules.
//!
//! Privacy constraint (Phase 12, ROADMAP): notification text is read only
//! in memory, never stored or logged; only counts, package names and
//! flags appear in debug output.

use std::collections::{BTreeMap, BTreeSet};
use std::cmp::max;

/// One notification event from the Android bridge.
///
/// Fields beyond what `AppNotifs` carries today:
///  - `silent`: the notification won't produce a dot (ROADMAP Phase 12 Dots).
///  - `conversation`: high-priority conversation notification, surfaced
///    distinctly.
///
/// The bridge does not yet deliver these flags (they need a future Java
/// listener change); defaults here produce sensible behaviour for existing
/// callers — `silent = false`, `conversation = false`.
///
/// Notification text is present on Post/Update but the model MUST NOT
/// retain or log it (privacy constraint).
#[derive(Debug, Clone, PartialEq)]
pub enum NotifEvent {
    /// A notification arrived (or was posted). Fields mirror the bridge's
    /// `AppNotifs` plus flags.
    Post {
        /// App package name, e.g. `"com.example.messenger"`.
        package: String,
        /// How many notifications this event represents.
        count: u32,
        /// The bridge does not yet report silence; default `false`.
        silent: bool,
        /// The bridge does not yet report conversation priority; default `false`.
        conversation: bool,
        /// Title line (for this Post only — the model does not retain it).
        title: String,
        /// Text body (for this Post only — the model does not retain it).
        text: String,
    },
    /// An existing notification was updated (e.g. count changed).
    Update {
        package: String,
        /// Updated count, or 0 if unknown.
        count: u32,
        /// The bridge does not yet report silence; `None` means no change.
        silent: Option<bool>,
        /// The bridge does not yet report conversation priority.
        conversation: Option<bool>,
        /// Updated title if provided (not retained by the model).
        title: Option<String>,
        /// Updated text if provided (not retained by the model).
        text: Option<String>,
    },
    /// A notification (or all for a package) was removed.
    Remove {
        /// App package name.
        package: String,
        /// How many notifications to remove. 0 or absent means remove all.
        count: u32,
    },
}

/// What a home tile draws over its icon's top-right corner for a count.
///
/// One notification keeps the plain dot the launcher has always drawn; two or
/// more show the number, capped as `"9+"` so the badge stays one or two glyphs
/// wide and legible on the smallest tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifBadge {
    /// No live notification: nothing is drawn.
    None,
    /// One notification: the plain dot.
    Dot,
    /// Two or more: the count, already capped (`"2"` … `"9"`, `"9+"`).
    Count(&'static str),
}

/// Counts at or above this show as `"9+"` (the label is static, so drawing a
/// tile allocates nothing).
pub const COUNT_CAP: u32 = 9;

/// Labels `"2"` … `"9"`, indexed by `count - 2`.
const COUNT_LABELS: [&str; 8] = ["2", "3", "4", "5", "6", "7", "8", "9"];

impl NotifBadge {
    /// Badge for `count` live notifications: 0 → none, 1 → dot, 2+ → count.
    pub fn for_count(count: u32) -> Self {
        match count {
            0 => NotifBadge::None,
            1 => NotifBadge::Dot,
            2..=COUNT_CAP => NotifBadge::Count(COUNT_LABELS[(count - 2) as usize]),
            _ => NotifBadge::Count("9+"),
        }
    }

    /// The chip label for a count badge (`"3"`, `"9+"`); none for the dot and
    /// for no badge.
    pub fn label(self) -> Option<&'static str> {
        match self {
            NotifBadge::Count(label) => Some(label),
            NotifBadge::None | NotifBadge::Dot => None,
        }
    }

    /// Folder aggregation: a folder shows the plain dot when any app inside has
    /// a notification. Folders never sum their children's counts.
    pub fn folder(has_notification: impl IntoIterator<Item = bool>) -> Self {
        if has_notification.into_iter().any(|on| on) { NotifBadge::Dot } else { NotifBadge::None }
    }
}

/// Per-package summary the model tracks.
///
/// Only the fields needed for dot/count decisions are stored.
#[derive(Debug, Clone, Default, PartialEq)]
struct PkgState {
    /// Running count of live notifications for this package.
    count: u32,
    /// Whether any live notification has the silent flag.
    has_silent: bool,
    /// Whether any live notification has the conversation flag.
    has_conversation: bool,
    /// Set of serials currently live (for dedup and out-of-order tolerance).
    serials: BTreeSet<u64>,
}

/// Notification dot / count model.
///
/// Consumes a stream of post/update/remove events and answers:
///  - `dot_for(pkg)` — whether the package should show a dot.
///  - `count_for(pkg)` — badge count for the package.
///  - `folder_dot(pkgs)` — whether any package in a folder group has a dot.
///
/// Rules (ROADMAP Phase 12):
///  - Silent notifications never produce a dot (but may still contribute
///    to the count — the roadmap is not explicit; we follow the safest
///    interpretation: silent notifications still count, but never dot).
///  - Conversation-priority notifications are surfaced distinctly.
///  - Removal of the last notification for a package clears its dot.
///  - Folder aggregation: a folder shows a dot when any package inside
///    would individually show a dot.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NotifModel {
    pkgs: BTreeMap<String, PkgState>,
    /// Monotonic counter for generated serials.
    next_serial: u64,
}

impl NotifModel {
    /// Process a single notification event.
    ///
    /// The method is the only mutating entry point; the model does not
    /// expose the internal map.
    pub fn handle(&mut self, ev: &NotifEvent) {
        match ev {
            NotifEvent::Post { package, count, silent, conversation, .. } => {
                let s = self.pkgs.entry(package.clone()).or_default();
                let ser = self.next_serial;
                self.next_serial += 1;
                s.serials.insert(ser);
                s.count += max(*count, 1u32);  // max from std::cmp::max
                if *silent { s.has_silent = true; }
                if *conversation { s.has_conversation = true; }
            }
            NotifEvent::Update { package, count, silent, conversation, .. } => {
                // Use entry to get a mutable reference; if the pkg doesn't
                // exist yet, a noop entry is fine (the bridge always posts first).
                let s = self.pkgs.entry(package.clone()).or_default();
                if *count > 0 { s.count = *count; }
                silent.iter().for_each(|sil| s.has_silent = *sil);
                conversation.iter().for_each(|con| s.has_conversation = *con);
            }
            NotifEvent::Remove { package, count, .. } => {
                // Read the previous state (immutable borrow) to decide.
                match self.pkgs.get(package) {
                    None => {}
                    Some(prev) => {
                        if *count == 0 || *count >= prev.count {
                            self.pkgs.remove(package);
                        } else {
                            // Re-borrow as mutable via entry().or_default().
                            let s = self.pkgs.entry(package.clone()).or_default();
                            s.count -= *count;
                            // Drop oldest serials.
                            let n = *count as usize;
                            let to_drop: Vec<u64> = s.serials.iter().take(n).copied().collect();
                            for ser in &to_drop {
                                s.serials.remove(ser);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Whether the package should show a notification dot.
    ///
    /// Returns `false` if all live notifications for the package are silent,
    /// or if there are no live notifications.
    pub fn dot_for(&self, package: &str) -> bool {
        self.pkgs.get(package).is_some_and(|s| s.count > 0 && !s.has_silent)
    }

    /// Badge count for the package. 0 means none.
    pub fn count_for(&self, package: &str) -> u32 {
        self.pkgs.get(package).map_or(0, |s| s.count)
    }

    /// Whether a notification has the conversation flag for this package.
    pub fn has_conversation(&self, package: &str) -> bool {
        self.pkgs.get(package).is_some_and(|s| s.has_conversation)
    }

    /// Whether any package in `folder_packages` should show a dot.
    ///
    /// A folder shows a dot when at least one app inside has a notification
    /// that is not exclusively silent. Empty `folder_packages` (no grouping)
    /// returns false.
    pub fn folder_dot<'a>(&self, folder_packages: impl IntoIterator<Item = &'a str>) -> bool {
        folder_packages.into_iter().any(|pkg| self.dot_for(pkg))
    }

    /// Whether any package in `folder_packages` has a non-zero count.
    pub fn folder_count<'a>(&self, folder_packages: impl IntoIterator<Item = &'a str>) -> u32 {
        folder_packages.into_iter().map(|pkg| self.count_for(pkg)).sum()
    }
}

// ---------------------------------------------------------------------------
// privacy: no serialiser, no logging of titles or text
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn post(pkg: &str, count: u32, silent: bool, conversation: bool) -> NotifEvent {
        NotifEvent::Post {
            package: pkg.to_string(),
            count,
            silent,
            conversation,
            title: "title".into(),
            text: "text".into(),
        }
    }

    fn post_simple(pkg: &str, count: u32) -> NotifEvent {
        post(pkg, count, false, false)
    }

    fn remove_all(pkg: &str) -> NotifEvent {
        NotifEvent::Remove { package: pkg.to_string(), count: 0 }
    }

    fn remove_n(pkg: &str, count: u32) -> NotifEvent {
        NotifEvent::Remove { package: pkg.to_string(), count }
    }

    fn update_count(pkg: &str, count: u32) -> NotifEvent {
        NotifEvent::Update {
            package: pkg.to_string(),
            count,
            silent: None,
            conversation: None,
            title: None,
            text: None,
        }
    }

    fn update_silent(pkg: &str, silent: bool) -> NotifEvent {
        NotifEvent::Update {
            package: pkg.to_string(),
            count: 0,
            silent: Some(silent),
            conversation: None,
            title: None,
            text: None,
        }
    }

    #[test]
    fn post_shows_dot_and_count() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.chat", 1));
        assert!(m.dot_for("com.example.chat"));
        assert_eq!(m.count_for("com.example.chat"), 1);
    }

    #[test]
    fn update_count_changes_badge() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.mail", 3));
        assert_eq!(m.count_for("com.example.mail"), 3);
        m.handle(&update_count("com.example.mail", 5));
        assert_eq!(m.count_for("com.example.mail"), 5);
        assert!(m.dot_for("com.example.mail"));
    }

    #[test]
    fn remove_last_clears_dot() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.foo", 2));
        assert!(m.dot_for("com.example.foo"));
        m.handle(&remove_n("com.example.foo", 2));
        assert!(!m.dot_for("com.example.foo"));
        assert_eq!(m.count_for("com.example.foo"), 0);
    }

    #[test]
    fn remove_all_clears_dot() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.foo", 1));
        m.handle(&remove_all("com.example.foo"));
        assert!(!m.dot_for("com.example.foo"));
        assert_eq!(m.count_for("com.example.foo"), 0);
    }

    #[test]
    fn partial_remove_decrements_count() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.foo", 5));
        m.handle(&remove_n("com.example.foo", 2));
        assert_eq!(m.count_for("com.example.foo"), 3);
        assert!(m.dot_for("com.example.foo"));
    }

    #[test]
    fn silent_notifications_never_dot() {
        let mut m = NotifModel::default();
        m.handle(&post("com.example.social", 3, true, false));
        assert!(!m.dot_for("com.example.social"));
        assert_eq!(m.count_for("com.example.social"), 3);
    }

    #[test]
    fn mixed_silent_and_normal_never_dots_if_any_silent() {
        let mut m = NotifModel::default();
        m.handle(&post("com.example.social", 1, true, false));
        m.handle(&post("com.example.social", 2, false, false));
        assert!(!m.dot_for("com.example.social"));
        assert_eq!(m.count_for("com.example.social"), 3);
    }

    #[test]
    fn silent_to_not_silent_update_restores_dot() {
        let mut m = NotifModel::default();
        m.handle(&post("com.example.social", 1, true, false));
        assert!(!m.dot_for("com.example.social"));
        m.handle(&update_silent("com.example.social", false));
        assert!(m.dot_for("com.example.social"));
    }

    #[test]
    fn conversation_flag_surfaced() {
        let mut m = NotifModel::default();
        m.handle(&post("com.example.im", 1, false, true));
        assert!(m.has_conversation("com.example.im"));
        assert!(m.dot_for("com.example.im"));
    }

    #[test]
    fn folder_aggregation_any_dot() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.a", 1));
        assert!(m.folder_dot(["com.example.a", "com.example.b"]));
        assert!(!m.folder_dot(["com.example.b"]));
    }

    #[test]
    fn folder_aggregation_all_silent_no_dot() {
        let mut m = NotifModel::default();
        m.handle(&post("com.example.a", 1, true, false));
        m.handle(&post("com.example.b", 2, true, false));
        assert!(!m.folder_dot(["com.example.a", "com.example.b"]));
    }

    #[test]
    fn folder_count_sums_child_counts() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.a", 3));
        m.handle(&post_simple("com.example.b", 2));
        assert_eq!(m.folder_count(["com.example.a", "com.example.b"]), 5);
    }

    #[test]
    fn out_of_order_remove_tolerated() {
        let mut m = NotifModel::default();
        m.handle(&remove_all("com.example.never"));
        assert!(!m.dot_for("com.example.never"));
        assert_eq!(m.count_for("com.example.never"), 0);
    }

    #[test]
    fn duplicate_remove_is_idempotent() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.foo", 1));
        m.handle(&remove_all("com.example.foo"));
        m.handle(&remove_all("com.example.foo"));
        assert!(!m.dot_for("com.example.foo"));
        assert_eq!(m.count_for("com.example.foo"), 0);
    }

    #[test]
    fn multiple_posts_for_same_package_accumulate() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.game", 1));
        m.handle(&post_simple("com.example.game", 2));
        assert_eq!(m.count_for("com.example.game"), 3);
        assert!(m.dot_for("com.example.game"));
    }

    #[test]
    fn update_to_existing_package_changes_count() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.store", 1));
        m.handle(&update_count("com.example.store", 7));
        assert_eq!(m.count_for("com.example.store"), 7);
    }

    #[test]
    fn no_dot_for_unknown_package() {
        let m = NotifModel::default();
        assert!(!m.dot_for("com.example.nonexistent"));
        assert_eq!(m.count_for("com.example.nonexistent"), 0);
    }

    #[test]
    fn empty_folder_returns_no_dot() {
        let m = NotifModel::default();
        assert!(!m.folder_dot(vec![]));
    }

    #[test]
    fn conversation_flag_defaults_to_false() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.app", 1));
        assert!(!m.has_conversation("com.example.app"));
    }

    #[test]
    fn remove_then_post_restores_dot() {
        let mut m = NotifModel::default();
        m.handle(&post_simple("com.example.foo", 3));
        m.handle(&remove_all("com.example.foo"));
        assert!(!m.dot_for("com.example.foo"));
        m.handle(&post_simple("com.example.foo", 1));
        assert!(m.dot_for("com.example.foo"));
        assert_eq!(m.count_for("com.example.foo"), 1);
    }

    #[test]
    fn badge_none_without_notifications() {
        assert_eq!(NotifBadge::for_count(0), NotifBadge::None);
        assert_eq!(NotifBadge::None.label(), None);
    }

    #[test]
    fn badge_dot_for_one_notification() {
        assert_eq!(NotifBadge::for_count(1), NotifBadge::Dot);
        assert_eq!(NotifBadge::Dot.label(), None);
    }

    #[test]
    fn badge_shows_count_for_several() {
        assert_eq!(NotifBadge::for_count(2), NotifBadge::Count("2"));
        assert_eq!(NotifBadge::for_count(7), NotifBadge::Count("7"));
        assert_eq!(NotifBadge::for_count(9), NotifBadge::Count("9"));
        assert_eq!(NotifBadge::for_count(9).label(), Some("9"));
    }

    #[test]
    fn badge_caps_past_nine() {
        assert_eq!(NotifBadge::for_count(10), NotifBadge::Count("9+"));
        assert_eq!(NotifBadge::for_count(1_000), NotifBadge::Count("9+"));
        assert_eq!(NotifBadge::for_count(10).label(), Some("9+"));
    }

    #[test]
    fn folder_badge_is_a_dot_not_a_sum() {
        assert_eq!(NotifBadge::folder([false, false]), NotifBadge::None);
        assert_eq!(NotifBadge::folder([false, true]), NotifBadge::Dot);
        assert_eq!(NotifBadge::folder([true, true]), NotifBadge::Dot);
        assert_eq!(NotifBadge::folder([] as [bool; 0]), NotifBadge::None);
    }

    #[test]
    fn folder_dot_uses_same_silent_logic_as_dot_for() {
        let mut m = NotifModel::default();
        m.handle(&post("com.example.sil", 2, true, false));
        m.handle(&post_simple("com.example.norm", 1));
        assert!(m.folder_dot(["com.example.sil", "com.example.norm"]));
        assert!(!m.folder_dot(["com.example.sil"]));
    }
}
