//! Contacts in main search (Phase 8): condensed rows like Recordings', after
//! the app hits. Only with `search.contacts` on and READ_CONTACTS granted;
//! the list is read once off the UI thread and kept in memory.
use super::*;
use tang_android_bridge::contacts as bc;

/// At most this many contact rows per query.
const CONTACT_HITS: usize = 4;

#[derive(Default)]
pub(crate) struct ContactsState {
    pub list: Vec<bc::Contact>,
    pub idx: Vec<LApp>,
    pub prepared: tang_core::search::Index,
    pub loaded: bool,
    pub loading: bool,
}

impl LauncherView {
    fn contacts_load(&mut self, cx: &mut Context<Self>) {
        if self.contacts.loaded || self.contacts.loading || !bc::granted() {
            return;
        }
        self.contacts.loading = true;
        let task = cx.background_executor().spawn(async move { bc::list() });
        cx.spawn(async move |this, cx| {
            let list = task.await;
            let _ = this.update(cx, |v, cx| {
                v.contacts.idx = tang_core::contacts::index(&list);
                v.contacts.prepared = tang_core::contacts::prepare(&v.contacts.idx);
                log::info!("contacts: {} for search", list.len());
                v.contacts.list = list;
                v.contacts.loaded = true;
                v.contacts.loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Settings toggle: on asks for READ_CONTACTS (the user's tap is the ask).
    pub(super) fn set_contacts_search(&mut self, on: bool) {
        self.config.search.contacts = on;
        self.find_changed();
        if on && !bc::granted() {
            bc::request();
        }
        if !on {
            self.contacts = ContactsState::default();
        }
        if let Err(e) = self.config.save(&self.paths.config) {
            log::error!("config.toml: {e}");
        }
        self.config_mtime = persist::mtime(&self.paths.config);
    }

    /// Contact rows and the best contact's score (app scale).
    pub(super) fn contact_result_rows(&mut self, cx: &mut Context<Self>) -> (Vec<AnyElement>, f64) {
        let q = self.search.text().trim().to_string();
        if q.is_empty() || self.drawer_open() || !self.config.search.contacts {
            return (vec![], 0.0);
        }
        self.contacts_load(cx);
        let t = self.themes.active().clone();
        let found = tang_core::contacts::search_prepared(&self.contacts.prepared, &self.contacts.idx, &q, &self.config.search, CONTACT_HITS);
        let best = found.first().map_or(0.0, |h| h.1);
        // Drawn top to bottom; the best ends up nearest the pill.
        let rows = found
            .into_iter()
            .rev()
            .map(|(i, _)| {
                let ct = self.contacts.list[i].clone();
                let initial: String = ct.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                div()
                    .id(("contact-hit", i))
                    .relative()
                    .children(self.a11y.mark(format!("contact/{}", ct.id), tang_core::a11y::Role::Button, format!("{}, from your gang", ct.name), tang_core::a11y::flag::CLICKABLE))
                    // Condensed result row (3.7 M), like the recordings rows.
                    .flex_none()
                    .h(px(tang_ui::results::row_height()))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div().size(px(tang_ui::results::icon_size())).flex_none().rounded_full().bg(c(popup::muted(&t)))
                            .flex().items_center().justify_center().ty(Type::H4).text_color(c(t.text())).child(initial),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().flex_col()
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::H4).text_color(c(t.text())).child(ct.name.clone()))
                            .child(div().ty(Type::Details).text_color(c(t.text_dim())).child("Your gang")),
                    )
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        if bc::open(&ct) {
                            v.search.set_text("");
                            v.blur_field();
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        (rows, best)
    }
}
