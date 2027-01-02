//! Web suggestions in main search (Phase 8). Off by default; opting in goes
//! through an explicit sheet that names the provider and what is sent. Typed
//! text (≥ 3 chars, not keypad digits or commands) goes to DuckDuckGo's
//! autocomplete 250 ms after typing stops; its phrases are rows that open a
//! web search in the browser.
use super::*;
use tang_core::web_suggest as ws;

#[derive(Default)]
pub(crate) struct WebState {
    /// Query the rows belong to.
    for_q: String,
    rows: Vec<String>,
    /// Query waiting on its debounce / request.
    pending: Option<String>,
    /// The opt-in sheet is open.
    pub consent: bool,
}

impl LauncherView {
    /// Settings row: on → the explicit sheet first; off → stop at once.
    pub(super) fn web_suggest_toggle(&mut self) {
        if self.config.search.web_suggestions {
            self.set_web_suggestions(false);
        } else {
            self.web.consent = true;
        }
    }

    pub(super) fn set_web_suggestions(&mut self, on: bool) {
        self.web = WebState::default();
        self.config.search.web_suggestions = on;
        self.find_changed();
        if let Err(e) = self.config.save(&self.paths.config) {
            log::error!("config.toml: {e}");
        }
        self.config_mtime = persist::mtime(&self.paths.config);
        log::info!("web suggestions {}", if on { "on" } else { "off" });
    }

    fn web_fetch(&mut self, q: String, cx: &mut Context<Self>) {
        self.web.pending = Some(q.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
            // Still the text in the pill after the pause?
            let still = this.update(cx, |v, _| v.search.text().trim() == q && v.config.search.web_suggestions).unwrap_or(false);
            if !still {
                let _ = this.update(cx, |v, _| if v.web.pending.as_deref() == Some(q.as_str()) { v.web.pending = None });
                return;
            }
            let url = ws::url(&q);
            let qq = q.clone();
            let rows = cx
                .background_executor()
                .spawn(async move {
                    let body = tang_feed::fetch::HttpTransport::with_timeout(3).get_prefix(&url, tang_feed::flog::Kind::Suggest, 16 * 1024).unwrap_or_default();
                    ws::parse(&String::from_utf8_lossy(&body), &qq)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.web.pending.as_deref() == Some(q.as_str()) {
                    v.web.pending = None;
                    v.web.for_q = q;
                    v.web.rows = rows;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn web_result_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let q = self.search.text().trim().to_string();
        if self.drawer_open() || !ws::should_query(&q, &self.config.search) {
            return vec![];
        }
        if q != self.web.for_q && self.web.pending.as_deref() != Some(q.as_str()) {
            self.web_fetch(q.clone(), cx);
        }
        // Old rows stay while the next answer is on its way (no flicker);
        // only rows that still start with what's typed.
        let t = self.themes.active().clone();
        let low = q.to_lowercase();
        self.web.rows.iter().filter(|s| s.to_lowercase().starts_with(&low)).enumerate().map(|(i, s)| {
            let s = s.clone();
            div()
                .id(("web-hit", i))
                .relative()
                .children(self.a11y.mark(format!("web/{s}"), tang_core::a11y::Role::Button, format!("Search the web for {s}"), tang_core::a11y::flag::CLICKABLE))
                .flex_none()
                .h(px(tang_ui::results::row_height()))
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .child(div().size(px(tang_ui::results::icon_size())).flex_none().rounded_full().bg(c(popup::muted(&t))).flex().items_center().justify_center()
                    .child(popup::glyph(popup::Glyph::Open, c(t.text()))))
                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::H4).text_color(c(t.text())).child(s.clone()))
                .child(div().flex_none().ty(Type::Details).text_color(c(t.text_dim())).child(ws::PROVIDER))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    actions::web_search(&s);
                    v.search.set_text("");
                    v.blur_field();
                    cx.notify();
                }))
                .into_any_element()
        }).collect()
    }

    /// The opt-in sheet, drawn over the settings screen (fades in and out).
    pub(super) fn web_consent_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lv = self.tog(68, 0, self.web.consent).clamp(0.0, 1.0);
        if lv <= 0.0 {
            return None;
        }
        let t = self.themes.active().clone();
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div().id(id).relative().children(self.a11y.mark(id, tang_core::a11y::Role::Button, label, tang_core::a11y::flag::CLICKABLE)).min_h(px(48.0)).px_4().flex().items_center().justify_center().rounded(px(24.0))
                .when(tang_ui::skin::on(), |d| d.child(tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Raised)))
                .when(primary, |d| if tang_ui::skin::on() { d.text_color(c(t.accent())) } else { d.bg(c(t.accent())).text_color(c(t.bg())) })
                .when(!primary, |d| d.text_color(c(t.text())))
                .child(label)
        };
        Some(
            div().absolute().inset_0().opacity(lv).occlude().child(tang_ui::skin::level(lv))
                .children(self.a11y.mark(format!("{}web-consent", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .child(div().id("web-consent-scrim").absolute().inset_0().bg(tang_ui::scrim(t.bg(), 0x8c)).on_click(cx.listener(|v, _, _w, cx| {
                    v.web.consent = false;
                    cx.notify();
                })))
                .child(
                    tang_ui::card(&t).id("web-consent").absolute().left(px(16.0)).right(px(16.0)).top(px(120.0 + 24.0 * (1.0 - lv))).py_4().flex().flex_col().gap_3()
                        .child(div().px_4().ty(Type::H2).text_color(c(t.text())).child("Spill your search to DuckDuckGo?"))
                        .child(div().px_4().ty(Type::P).text_color(c(t.text())).child(
                            "Straight talk, no slang: with this on, everythang you type in the home search (3+ letters, not keypad digits or commands) gets sent to DuckDuckGo as you type, so it can suggest searches. DuckDuckGo sees those words and your IP address. Apps, contacts, settings and recordings still never leave the phone. Flip it off any time.",
                        ))
                        .child(
                            div().px_4().flex().justify_end().gap_2()
                                .child(button("web-consent-no", "Keep it local", false).on_click(cx.listener(|v, _, _w, cx| {
                                    v.web.consent = false;
                                    cx.notify();
                                })))
                                .child(button("web-consent-yes", "Allow", true).on_click(cx.listener(|v, _, _w, cx| {
                                    v.set_web_suggestions(true);
                                    cx.notify();
                                }))),
                        ),
                )
                .into_any_element(),
        )
    }
}
