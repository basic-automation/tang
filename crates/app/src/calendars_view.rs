//! Calendars sheet (docs/design/calendars.md): device calendars + ICS links,
//! a provider picker, one page per provider, a ⋮ page per link. Opened from
//! the Lowdown's long-press menu. The sheet enters/exits with its Fx; pages
//! push inside it (OnChange); the empty state bobs (still under reduce motion).
use super::*;
use gpui::AnimationExt;
use tang_android_bridge::calendar as bcal;
use tang_core::calendar::{self as cal, CalendarPrefs, Path as CPath, Provider, Source, SourceKind, LINK_COLOURS, LINK_COLOUR_NAMES, REFRESH_CHOICES};

#[derive(Clone, PartialEq, Debug)]
pub(super) enum CalScreen { List, Pick, Provider(Provider), Link(String), Remove(String) }

impl CalScreen {
    fn depth(&self) -> u8 { match self { CalScreen::List => 0, CalScreen::Pick | CalScreen::Link(_) => 1, CalScreen::Provider(_) | CalScreen::Remove(_) => 2 } }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CalField { Url, Name, Rename }

#[derive(Clone)]
pub(super) struct CalSheet {
    pub screen: CalScreen,
    pub prefs: CalendarPrefs,
    pub granted: bool,
    pub status: HashMap<String, (String, i64)>,
    pub counts: HashMap<String, (usize, Option<String>)>,
    pub url: TextFieldState,
    pub name: TextFieldState,
    /// The Link page's Name field (rename).
    pub rename: TextFieldState,
    /// The Link page's colour picker is open.
    pub picking: bool,
    pub focus: Option<CalField>,
    pub msg: String,
    pub busy: bool,
    /// The last add failed on the link itself (bad URL or nothing fetched).
    pub url_err: bool,
    pub confirm: bool,
    /// Providers with a visible device calendar (from ACCOUNT_TYPE); None
    /// until the first background read lands, so the picker never guesses.
    pub synced: Option<Vec<Provider>>,
}

fn files() -> std::path::PathBuf { actions::files_dir() }

fn ago(at: i64) -> String { ago_at(at, now() as i64) }

fn ago_at(at: i64, now: i64) -> String {
    if at <= 0 { return "Ain't synced yet, no bang".into() }
    let m = (now - at).max(0) / 60;
    match m { 0..=1 => "Synced just now, bang".into(), 2..=59 => format!("Synced {m} min ago, bang"), _ => format!("Synced {} h ago, bang", m / 60) }
}

impl LauncherView {
    pub(super) fn open_calendars(&mut self, cx: &mut Context<Self>) {
        let prefs = CalendarPrefs::load(&bcal::prefs_path(&files()));
        self.calendars = Some(CalSheet { screen: CalScreen::List, prefs, granted: true, status: HashMap::new(), counts: HashMap::new(), url: text_input::single("", text_input::cap::CALENDAR), name: text_input::single("", text_input::cap::CALENDAR), rename: text_input::single("", text_input::cap::CALENDAR), picking: false, focus: None, msg: String::new(), busy: false, url_err: false, confirm: false, synced: None });
        self.cal_reload(cx);
    }

    /// Device list, permission, link status and counts, off the UI thread.
    /// Adopt a calendar file copied in by the picker or "Open with Tang":
    /// add it, then open the sheet on it (or say why not).
    pub(super) fn finish_calendar_imports(&mut self, cx: &mut Context<Self>) {
        let Some((prefs, r)) = bcal::adopt_import(&files()) else { return };
        let msg = match &r {
            Ok((_, n)) => { log::info!("calendar import: {n} events"); format!("Imported. {} in the gang now.", match n { 1 => "1 event".to_string(), n => format!("{n} events") }) }
            Err(e) => { log::warn!("calendar import: {e}"); e.to_string() }
        };
        if self.calendars.is_none() { self.open_calendars(cx); }
        self.cal_go(CalScreen::List);
        if let Some(s) = self.calendars.as_mut() { s.prefs = prefs; s.msg = msg; }
        // Counts for the new row (the sheet may already have been open).
        self.cal_reload(cx);
        bcal::refresh_async(files());
        cx.notify();
    }

    fn cal_reload(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            let f = files();
            let mut prefs = CalendarPrefs::load(&bcal::prefs_path(&f));
            let granted = bcal::granted();
            let list = if granted { bcal::list() } else { vec![] };
            if granted { bcal::sync_device(&mut prefs, &list); let _ = prefs.save(&bcal::prefs_path(&f)); }
            let n = now() as i64;
            let (from, to) = bcal::window(n);
            let (_, counts) = bcal::ics_day(&f, &prefs, n, bcal::local(from - 86_400, to + 86_400), bcal::zone);
            let mut synced: Vec<Provider> = list.iter().filter_map(|d| Provider::from_account_type(&d.account_type)).collect();
            synced.sort_by_key(|p| *p as u8); synced.dedup();
            (prefs, granted, bcal::status(), counts, synced)
        });
        cx.spawn(async move |this, cx| {
            let (prefs, granted, status, counts, synced) = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(s) = v.calendars.as_mut() { s.prefs = prefs; s.granted = granted; s.status = status; s.counts = counts; s.synced = Some(synced); }
                cx.notify();
            });
        }).detach();
    }

    fn cal_save(&mut self) {
        let Some(s) = self.calendars.as_ref() else { return };
        let _ = s.prefs.save(&bcal::prefs_path(&files()));
        bcal::set_hidden(&bcal::hidden_csv(&s.prefs));
        bcal::configure(s.prefs.refresh_h);
        bcal::refresh_async(files());
        self.refresh_lowdown();
    }

    fn cal_go(&mut self, to: CalScreen) {
        if let Some(s) = self.calendars.as_mut() {
            s.screen = to;
            s.msg.clear();
            s.confirm = false;
            s.picking = false;
            s.focus = None;
        }
        self.blur_field();
    }

    /// Back inside the sheet: sub-page → list; list → close. True if handled.
    pub(super) fn cal_back(&mut self) -> bool {
        let Some(s) = self.calendars.as_ref() else { return false };
        match s.screen.clone() {
            CalScreen::List => { self.calendars = None; self.blur_field(); } // motion: exits via fx.calendars
            CalScreen::Provider(_) => self.cal_go(CalScreen::Pick),
            CalScreen::Remove(id) => self.cal_go(CalScreen::Link(id)),
            _ => self.cal_go(CalScreen::List),
        }
        true
    }

    pub(super) fn cal_focus(&mut self, f: CalField) {
        if let Some(s) = self.calendars.as_mut() {
            s.focus = Some(f);
            // Editing the link clears its error (the border fades back).
            if f == CalField::Url { s.url_err = false; }
        }
        self.focus_field(FocusedField::Calendar(f));
    }

    /// ✓ on the link or name field: same as "Add calendar" (forms must submit).
    pub(super) fn cal_submit(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.calendars.as_ref() else { return };
        if let (Some(CalField::Rename), CalScreen::Link(id)) = (s.focus, s.screen.clone()) {
            self.cal_rename(id);
            return;
        }
        if let (CalScreen::Provider(p), false, false) = (s.screen.clone(), s.busy, s.url.text().trim().is_empty()) {
            self.cal_add(p, cx);
        } else if let Some(s) = self.calendars.as_mut() {
            s.focus = None;
            self.blur_field();
        }
    }

    fn cal_add(&mut self, p: Provider, cx: &mut Context<Self>) {
        let Some(s) = self.calendars.as_mut() else { return };
        let url = match cal::normalize_url(s.url.text()) { Ok(u) => u, Err(e) => { s.msg = e.into(); s.url_err = true; return } };
        s.busy = true;
        s.url_err = false;
        s.msg = "Fetchin' that thang…".into();
        s.focus = None;
        let id = s.prefs.new_link_id();
        let colour = LINK_COLOURS[s.prefs.cached().count() % LINK_COLOURS.len()];
        let typed = s.name.text().trim().to_string();
        self.blur_field();
        let task = cx.background_executor().spawn(async move {
            if !bcal::put(&id, &url) { return Err((false, "Couldn't lock the link in the Keystore. Dang.".to_string())) }
            if bcal::fetch_now(&id) < 0 {
                let why = bcal::status().get(&id).map(|x| x.0.clone()).unwrap_or_default();
                bcal::remove(&id);
                return Err((true, format!("That link went bang: {why}")));
            }
            let text = std::fs::read_to_string(bcal::dir(&files()).join(format!("{id}.ics"))).unwrap_or_default();
            let n = now() as i64;
            let (from, to) = bcal::window(n);
            let (name, inst) = cal::ics_instances(&id, &text, &Default::default(), from, to);
            Ok((id, name, inst.len()))
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(s) = v.calendars.as_mut() {
                    s.busy = false;
                    match r {
                        Ok((id, feed_name, n)) => {
                            let name = if !typed.is_empty() { typed } else { feed_name.unwrap_or_else(|| p.label().to_string()) };
                            s.prefs.sources.push(Source { id, name, colour, enabled: true, kind: SourceKind::Ics { provider: p } });
                            s.url.set_text("");
                            s.name.set_text("");
                            s.msg = format!("Hooked up! {}", cal::count_line(n));
                            s.screen = CalScreen::List;
                            v.cal_save();
                            v.cal_reload(cx);
                        }
                        Err((link, e)) => { s.msg = e; s.url_err = link; }
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn cal_refresh(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(s) = self.calendars.as_mut() { s.busy = true; s.msg = "Refreshin'…".into(); }
        let task = cx.background_executor().spawn(async move { bcal::fetch_now(&id) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(s) = v.calendars.as_mut() { s.busy = false; s.msg = if r < 0 { "Refresh went bang. Check the status line.".into() } else { "Fresh as a meringue.".into() }; }
                bcal::refresh_async(files());
                v.cal_reload(cx);
                cx.notify();
            });
        }).detach();
    }

    fn cal_remove(&mut self, id: String) {
        bcal::remove(&id);
        if let Some(s) = self.calendars.as_mut() { s.prefs.sources.retain(|x| x.id != id); }
        self.cal_go(CalScreen::List);
        self.cal_save();
    }

    /// Save the Name field (Save button or ✓) and close it.
    fn cal_rename(&mut self, id: String) {
        let Some(s) = self.calendars.as_mut() else { return };
        let typed = s.rename.text().to_string();
        let changed = s.prefs.rename(&id, &typed);
        s.focus = None;
        s.msg = if changed { "Renamed.".into() } else if typed.trim().is_empty() { "A name can't be blank.".into() } else { String::new() };
        self.blur_field();
        if changed { self.cal_save(); }
    }

    fn cal_recolour(&mut self, id: String, colour: u32) {
        let Some(s) = self.calendars.as_mut() else { return };
        s.picking = false;
        s.msg.clear();
        if s.prefs.recolour(&id, colour) { self.cal_save(); }
    }

    fn cal_toggle(&mut self, id: String) {
        if let Some(s) = self.calendars.as_mut() {
            if let Some(x) = s.prefs.sources.iter_mut().find(|x| x.id == id) { x.enabled = !x.enabled }
        }
        self.cal_save();
    }

    pub(super) fn calendars_view(&mut self, vw: f32, vh: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(s) = self.calendars.clone() else { return vec![] };
        let t = self.themes.active().clone();
        let t = &t;
        let rm = self.fx.rm();
        let ds = self.fx.ds();
        let key = s.screen.clone();
        let dir = if key.depth() >= self.cal_depth { 1 } else { -1 };
        self.cal_depth = key.depth();
        let look = self.fx.cal_page.look(&mut self.fx.a, &key, Some(tang_ui::enter::Pattern::Push { dir }), rm, ds);
        let w = (vw - 32.0).min(480.0);
        let head = |title: String, sub: &'static str, back: bool| {
            div().px_5().pb_2().flex().items_center().gap_3()
                .child(div().id("cal-back").relative().children(back.then(|| self.a11y.mark("cal-back", tang_core::a11y::Role::Button, "Back", tang_core::a11y::flag::CLICKABLE)).flatten()).size(px(48.0)).m(px(-8.0)).flex_none().flex().items_center().justify_center()
                    .child(glyph_px(28.0, popup::Glyph::Calendar, c(t.accent())))
                    .on_click(cx.listener(move |v, _, _w, cx| { if back { v.cal_back(); } cx.notify(); })))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().ty(Type::H3).text_color(c(t.text())).child(title))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(sub)))
        };
        let row = |id: gpui::ElementId, dot: Option<u32>, title: String, sub: String, trail: String| {
            let ax = self.a11y.mark(format!("cal-row/{id:?}"), tang_core::a11y::Role::Button, format!("{title}, {sub}, {trail}"), tang_core::a11y::flag::CLICKABLE);
            div().id(id).relative().children(ax).px_5().min_h(px(48.0)).py_1().flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                .child(div().size(px(12.0)).flex_none().rounded(px(6.0)).bg(match dot { Some(col) => gpui::rgb(col), None => c(popup::muted(t)) }))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().ty(Type::H4).text_color(c(t.text())).overflow_hidden().whitespace_nowrap().text_ellipsis().child(title))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).overflow_hidden().whitespace_nowrap().text_ellipsis().child(sub)))
                .child(if trail == "Change" {
                    // Trailing row action (design: Button · Filled · Hug); the row is the hit.
                    tang_ui::button("cal-change", "Change").hug().render(t).into_any_element()
                } else {
                    div().flex_none().whitespace_nowrap().ty(Type::Details).text_color(c(t.accent())).child(trail).into_any_element()
                })
        };
        // Detail-page row (design 037): no lead dot; trailing value (+ optional swatch) and ›.
        let drow = |id: &'static str, title: &'static str, sub: &'static str, value: String, swatch: Option<u32>| {
            let ax = self.a11y.mark(id, tang_core::a11y::Role::Button, if value.is_empty() { title.to_string() } else { format!("{title}, {value}") }, tang_core::a11y::flag::CLICKABLE);
            div().id(id).relative().children(ax).px_5().min_h(px(48.0)).py_1().flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().ty(Type::H4).text_color(c(t.text())).child(title))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).overflow_hidden().whitespace_nowrap().text_ellipsis().child(sub)))
                .child(div().flex_none().max_w(px(136.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::Details).text_color(c(t.text_dim())).child(value))
                .children(swatch.map(|col| div().size(px(16.0)).flex_none().rounded(px(8.0)).bg(gpui::rgb(col))))
                .child(div().flex_none().ty(Type::H4).text_color(c(t.text_dim())).child("›"))
        };
        let label = |txt: &'static str| div().px_5().pt_3().pb_1().ty(Type::Label).text_color(c(t.text_dim())).child(txt);
        // Status line: always present (text only changes), so nothing mounts.
        let msg = div().px_5().min_h(px(20.0)).ty(Type::Details).text_color(c(t.accent())).child(s.msg.clone());
        let mut body = div().flex().flex_col().gap_1();
        match &s.screen {
            CalScreen::List => {
                body = body.child(head("Calendars — the whole gang".into(), "Every calendar, one lowdown.", true));
                let dev: Vec<&Source> = s.prefs.sources.iter().filter(|x| bcal::is_device(x)).collect();
                let links: Vec<&Source> = s.prefs.links().collect();
                let imported: Vec<&Source> = s.prefs.files().collect();
                if dev.is_empty() && links.is_empty() && imported.is_empty() {
                    let still = rm || tang_ui::pill::reduce_motion();
                    let bob = div().size(px(48.0)).flex().items_center().justify_center().child(glyph_px(48.0, popup::Glyph::Calendar, c(t.accent())));
                    let bob: AnyElement = if still { bob.into_any_element() } else {
                        bob.with_animation("cal-empty-bob", gpui::Animation::new(Duration::from_millis(1800)).repeat().with_easing(gpui::ease_in_out), |d, p| {
                            let y = (p * std::f32::consts::TAU).sin() * 5.0;
                            d.mt(px(6.0 - y)).mb(px(6.0 + y))
                        }).into_any_element()
                    };
                    body = body.child(div().id("cal-empty").py_4().flex().flex_col().items_center().gap_2()
                        .child(bob)
                        .child(div().px_5().ty(Type::P).text_color(c(t.text_dim())).child("No calendars in the gang yet. Add one and get this thang hangin'.")));
                }
                body = body.child(label("ON THIS PHONE"));
                if !s.granted {
                    body = body.child(row("cal-allow".into(), None, "Allow calendar access".into(), "Read-only. Google, Outlook, Samsung, DAVx⁵ — the whole shebang.".into(), "Allow".into())
                        .on_click(cx.listener(|v, _, _w, cx| { bcal::request_permission(); v.cal_reload(cx); cx.notify(); })));
                } else if dev.is_empty() {
                    body = body.child(row("cal-nodev".into(), None, "Nothin' synced on this phone".into(), "Add an account in Android Settings, or bring DAVx⁵ to the gang".into(), String::new()));
                }
                for (i, x) in dev.iter().enumerate() {
                    let id = x.id.clone();
                    let acct = match &x.kind { SourceKind::Device { account, .. } => account.clone(), _ => String::new() };
                    body = body.child(row(("cal-dev", i).into(), Some(x.colour), x.name.clone(), acct, if x.enabled { "On".into() } else { "Off".into() })
                        .on_click(cx.listener(move |v, _, _w, cx| { v.cal_toggle(id.clone()); cx.notify(); })));
                }
                if !links.is_empty() {
                    // motion: static (a section appears only after a link is added on another page)
                    body = body.child(label("LINKED BY URL"));
                }
                for (i, x) in links.iter().enumerate() {
                    let id = x.id.clone();
                    let id2 = x.id.clone();
                    let st = s.status.get(&x.id).cloned().unwrap_or_default();
                    let sub = if !st.0.is_empty() && st.0 != "ok" { format!("That link went bang: {}", st.0) } else {
                        let n = s.counts.get(&x.id).map(|c| cal::count_line(c.0)).unwrap_or_default();
                        format!("{} · {}", ago(st.1), n)
                    };
                    body = body.child(div().flex().items_center()
                        .child(row(("cal-link", i).into(), Some(x.colour), x.name.clone(), sub, if x.enabled { "On".into() } else { "Off".into() }).flex_1().min_w_0()
                            .on_click(cx.listener(move |v, _, _w, cx| { v.cal_toggle(id.clone()); cx.notify(); })))
                        .child(div().id(("cal-more", i)).relative().children(self.a11y.mark(format!("cal-more/{i}"), tang_core::a11y::Role::Button, format!("Options for {}", x.name), tang_core::a11y::flag::CLICKABLE)).flex_none().size(px(48.0)).flex().items_center().justify_center().flex_col().gap(px(4.0)).children((0..3).map(|_| div().size(px(5.0)).rounded(px(2.0)).bg(c(t.text()))))
                            .on_click(cx.listener(move |v, _, _w, cx| { v.cal_go(CalScreen::Link(id2.clone())); cx.notify(); }))));
                }
                if !imported.is_empty() {
                    // motion: static (a section appears only after an import, which reopens the sheet)
                    body = body.child(label("FROM FILES"));
                }
                for (i, x) in imported.iter().enumerate() {
                    let id = x.id.clone();
                    let id2 = x.id.clone();
                    let n = s.counts.get(&x.id).map(|c| cal::count_line(c.0)).unwrap_or_default();
                    body = body.child(div().flex().items_center()
                        .child(row(("cal-file", i).into(), Some(x.colour), x.name.clone(), if n.is_empty() { "Imported file".to_string() } else { format!("Imported file · {n}") }, if x.enabled { "On".into() } else { "Off".into() }).flex_1().min_w_0()
                            .on_click(cx.listener(move |v, _, _w, cx| { v.cal_toggle(id.clone()); cx.notify(); })))
                        .child(div().id(("cal-file-more", i)).relative().children(self.a11y.mark(format!("cal-file-more/{i}"), tang_core::a11y::Role::Button, format!("Options for {}", x.name), tang_core::a11y::flag::CLICKABLE)).flex_none().size(px(48.0)).flex().items_center().justify_center().flex_col().gap(px(4.0)).children((0..3).map(|_| div().size(px(5.0)).rounded(px(2.5)).bg(c(t.text()))))
                            .on_click(cx.listener(move |v, _, _w, cx| { v.cal_go(CalScreen::Link(id2.clone())); cx.notify(); }))));
                }
                body = body.child(row("cal-add".into(), None, "Add a calendar".into(), "Proton, Google, Outlook, iCloud, Fastmail, Nextcloud, any ICS".into(), "+".into())
                    .on_click(cx.listener(|v, _, _w, cx| { v.cal_go(CalScreen::Pick); v.cal_reload(cx); cx.notify(); })));
                body = body.child(row("cal-import".into(), None, "Import a file".into(), "A .ics file from this phone — a one-time copy, it won't refresh".into(), "+".into())
                    .on_click(cx.listener(|v, _, _w, cx| {
                        if let Some(s) = v.calendars.as_mut() { s.msg = if bcal::import_pick() { String::new() } else { "Couldn't open the file picker.".into() }; }
                        cx.notify();
                    })));
                // motion: static (shown only once a link exists; links are added on another page)
                if !links.is_empty() {
                body = body.child(row("cal-refresh".into(), None, "Refresh calendar links".into(), format!("Every {} h on Wi-Fi, never when the battery's hangin' low", s.prefs.refresh_h), "Change".into())
                    .on_click(cx.listener(|v, _, _w, cx| {
                        if let Some(s) = v.calendars.as_mut() {
                            let i = REFRESH_CHOICES.iter().position(|h| *h == s.prefs.refresh_h).map_or(1, |i| (i + 1) % REFRESH_CHOICES.len());
                            s.prefs.refresh_h = REFRESH_CHOICES[i];
                        }
                        v.cal_save();
                        cx.notify();
                    })));
                }
                body = body.child(div().px_5().pt_2().ty(Type::Details).text_color(c(t.text_dim())).child("Your calendars stay on this phone. Links are locked in the Keystore — no cloud thang."));
            }
            CalScreen::Pick => {
                body = body.child(head("Add a calendar".into(), "Pick your gang.", true));
                for (i, p) in Provider::ALL.iter().enumerate() {
                    let p = *p;
                    let how = p.pick_hint(s.granted, s.synced.as_deref());
                    body = body.child(row(("cal-pick", i).into(), None, p.label().into(), how.into(), "›".into())
                        .on_click(cx.listener(move |v, _, _w, cx| { v.cal_go(CalScreen::Provider(p)); cx.notify(); })));
                }
            }
            CalScreen::Provider(p) => {
                let p = *p;
                body = body.child(head(p.label().into(), "Here's how it hangs.", true))
                    .child(div().px_5().pb_2().ty(Type::P).text_color(c(t.text())).child(p.how()));
                if p.path() == CPath::DavOrLink {
                    body = body.child(row("cal-davx".into(), None, "Get DAVx⁵ (full two-way sync)".into(), "Free, open source. Your calendars then show up under On this phone.".into(), "Open".into())
                        .on_click(cx.listener(|_v, _, _w, cx| { tang_android_bridge::feed::open_url("https://www.davx5.com/download", true); cx.notify(); })));
                }
                if p.path() == CPath::Device {
                    body = body.child(row("cal-acct".into(), None, "Back to accounts".into(), "Your synced calendars hang out there".into(), "›".into())
                        .on_click(cx.listener(|v, _, _w, cx| { v.cal_go(CalScreen::List); cx.notify(); })));
                } else {
                    let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
                    let mut field = |id: &'static str, f: CalField, ph: &'static str, shown: Option<String>, err: bool| {
                        let on = s.focus == Some(f);
                        // The link is a secret: once blurred it collapses to its host
                        // + mask, crossfading (120 ms) with the text input both ways.
                        let m = self.fade(253, f as u64, !on && shown.is_some(), 120);
                        let mut input = || self.text_field_el(SharedString::from(format!("{id}-field")), FocusedField::Calendar(f), &style, ph, cx);
                        let inner: AnyElement = match shown {
                            Some(mask) if m >= 1.0 => mask.into_any_element(),
                            Some(mask) if m > 0.0 => div().relative()
                                .child(div().opacity(1.0 - m).child(input()))
                                .child(div().absolute().top_0().left_0().right_0().opacity(m).child(mask))
                                .into_any_element(),
                            _ => input(),
                        };
                        self.boxed_field(t, 0xCA10 + f as u64, on, err, if on { self.key_wave(FocusedField::Calendar(f)) } else { None }).id(id).children(self.a11y.mark(id, tang_core::a11y::Role::EditText, ph, tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if on { tang_core::a11y::flag::FOCUSED } else { 0 })).mx_5()
                            .ty(Type::P).text_color(c(t.text()))
                            .child(div().overflow_hidden().child(inner))
                            .on_click(cx.listener(move |v, _, _w, cx| { if v.calendars.as_ref().is_some_and(|s| s.focus != Some(f)) { v.cal_focus(f); } cx.notify(); }))
                    };
                    let url = s.url.text();
                    // motion: static (a string value, not a mounted child)
                    let masked = (!url.is_empty()).then(|| {
                        let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("");
                        format!("{host}/••••••")
                    });
                    // Error helper (literal, danger) fades in with the danger border.
                    let ea = self.fade(254, 0, s.url_err, 120);
                    body = body.child(field("cal-url", CalField::Url, "https:// or webcal:// link", masked, s.url_err));
                    if ea > 0.0 {
                        body = body.child(div().h(px(24.0 * ea)).overflow_hidden().px_5().pt_1().opacity(ea).ty(Type::Details).text_color(c(t.danger())).child("No calendar at that link."));
                    }
                    body = body.child(field("cal-name", CalField::Name, "Name it (optional, no pang)", None, false))
                        .child(tang_ui::button("cal-hook", "Add calendar").busy(s.busy).render(t).children(self.a11y.mark("cal-hook", tang_core::a11y::Role::Button, if s.busy { "Adding calendar" } else { "Add calendar" }, if s.busy { tang_core::a11y::flag::DISABLED } else { tang_core::a11y::flag::CLICKABLE })).mx_5().mt_2()
                            .on_click(cx.listener(move |v, _, _w, cx| { if !v.calendars.as_ref().is_some_and(|s| s.busy) { v.cal_add(p, cx); } cx.notify(); })));
                }
            }
            CalScreen::Link(id) => {
                let Some(x) = s.prefs.sources.iter().find(|x| &x.id == id).cloned() else { return vec![] };
                let st = s.status.get(id).cloned().unwrap_or_default();
                let file = matches!(x.kind, SourceKind::File);
                let state = if file { "Imported file · it won't refresh".to_string() } else { format!("{} · {}", ago(st.1), if st.0.is_empty() || st.0 == "ok" { "all good".into() } else { st.0.clone() }) };
                body = body.child(head(x.name.clone(), "Tweak this thang", true))
                    .child(div().px_5().pb_2().ty(Type::Details).text_color(c(t.text_dim())).child(state));
                let n = s.counts.get(id).map(|c| c.0).unwrap_or(0);
                // Show in the Lowdown: the source's `enabled` (merge skips disabled links).
                let tid = id.clone();
                let show_ax = self.a11y.mark("cal-show", tang_core::a11y::Role::Toggle, format!("Show in the Lowdown, {}", cal::count_line(n)), tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::CHECKABLE | if x.enabled { tang_core::a11y::flag::CHECKED } else { 0 });
                body = body.child(div().id("cal-show").relative().children(show_ax).px_5().min_h(px(48.0)).py_1().flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t))))
                    .child(div().size(px(12.0)).flex_none().rounded(px(6.0)).bg(gpui::rgb(x.colour)))
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(div().ty(Type::H4).text_color(c(t.text())).child("Show in the Lowdown"))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(cal::count_line(n))))
                    .child(div().flex_none().child(self.toggle_view(&format!("cal-show/{id}"), x.enabled)))
                    .on_click(cx.listener(move |v, _, _w, cx| { v.cal_toggle(tid.clone()); cx.notify(); })));
                // Name: tap folds the field open; Save or the ✓ key submits.
                let editing = s.focus == Some(CalField::Rename);
                let cur = x.name.clone();
                body = body.child(drow("cal-name-row", "Name", "What the Lowdown calls it", x.name.clone(), None)
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        if let Some(s) = v.calendars.as_mut() { if s.focus != Some(CalField::Rename) { s.rename.set_text(&cur); s.picking = false; } }
                        v.cal_focus(CalField::Rename);
                        cx.notify();
                    })));
                let lv = self.tog(260, 0, editing).clamp(0.0, 1.0);
                let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
                let rid = id.clone();
                body = body.child(div().id("cal-rename-wrap").max_h(px(124.0 * lv)).overflow_hidden().opacity(lv).flex().flex_col().gap_2()
                    .child(div().id("cal-rename").relative().children(self.a11y.mark("cal-rename", tang_core::a11y::Role::EditText, "Calendar name", tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if editing { tang_core::a11y::flag::FOCUSED } else { 0 })).mx_5().min_h(px(48.0)).px_3().py_2().rounded(px(12.0)).bg(c(popup::muted(t))).border_2()
                        .border_color(c(if editing { t.accent() } else { t.text_dim() }))
                        .ty(Type::P).text_color(c(t.text())).overflow_hidden()
                        .child(self.text_field_el(SharedString::from("cal-rename-field"), FocusedField::Calendar(CalField::Rename), &style, "Calendar name", cx)))
                    .child(tang_ui::button("cal-rename-save", "Save").render(t).children(self.a11y.mark("cal-rename-save", tang_core::a11y::Role::Button, "Save name", tang_core::a11y::flag::CLICKABLE)).mx_5()
                        .on_click(cx.listener(move |v, _, _w, cx| { v.cal_rename(rid.clone()); cx.notify(); }))));
                // Colour: dot + a fold-out row of swatches.
                let ci = LINK_COLOURS.iter().position(|k| *k == x.colour);
                let cname = ci.map_or("Custom", |i| LINK_COLOUR_NAMES[i]);
                body = body.child(drow("cal-colour-row", "Colour", "Dot on the Lowdown and the list", cname.into(), Some(x.colour))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        let typing = v.calendars.as_ref().is_some_and(|s| s.focus.is_some());
                        if let Some(s) = v.calendars.as_mut() { s.picking = !s.picking; s.focus = None; }
                        if typing { v.blur_field(); }
                        cx.notify();
                    })));
                let pv = self.tog(261, 0, s.picking).clamp(0.0, 1.0);
                let mut swatches = div().id("cal-colours").max_h(px(56.0 * pv)).overflow_hidden().opacity(pv).px_5().flex().items_center().gap_1();
                for (i, col) in LINK_COLOURS.iter().enumerate() {
                    let col = *col;
                    let on = x.colour == col;
                    let pid = id.clone();
                    swatches = swatches.child(div().id(("cal-colour", i)).relative()
                        .children(self.a11y.mark(format!("cal-colour/{i}"), tang_core::a11y::Role::Button, LINK_COLOUR_NAMES[i], tang_core::a11y::flag::CLICKABLE | if on { tang_core::a11y::flag::SELECTED } else { 0 }))
                        .size(px(48.0)).flex_none().flex().items_center().justify_center()
                        .child(div().size(px(36.0)).rounded(px(18.0)).border_2().border_color(c(if on { t.text() } else { t.surface() })).flex().items_center().justify_center()
                            .child(div().size(px(24.0)).rounded(px(12.0)).bg(gpui::rgb(col))))
                        .on_click(cx.listener(move |v, _, _w, cx| { v.cal_recolour(pid.clone(), col); cx.notify(); })));
                }
                body = body.child(swatches);
                body = body.child(label("ACTIONS"));
                let (a, b) = (id.clone(), id.clone());
                if !file {
                    // motion: static (fixed per page: files have nothing to fetch)
                    body = body.child(drow("cal-now", "Refresh now", "One fetch, any network", String::new(), None)
                        .on_click(cx.listener(move |v, _, _w, cx| { v.cal_refresh(a.clone(), cx); cx.notify(); })));
                }
                body = body.child(div().id("cal-kick").relative().children(self.a11y.mark("cal-kick", tang_core::a11y::Role::Button, "Remove", tang_core::a11y::flag::CLICKABLE)).px_5().min_h(px(48.0)).py_1().flex().flex_col().justify_center().active(|d| d.bg(c(popup::muted(t))))
                        .child(div().ty(Type::H4).text_color(c(t.danger())).child("Remove"))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(if file { "The copied file and its events go bang" } else { "Link, key and cached events all go bang" }))
                        .on_click(cx.listener(move |v, _, _w, cx| { v.cal_go(CalScreen::Remove(b.clone())); cx.notify(); })));
            }
            CalScreen::Remove(id) => {
                let Some(x) = s.prefs.sources.iter().find(|x| &x.id == id).cloned() else { return vec![] };
                let (a, b) = (id.clone(), id.clone());
                body = body.child(head(format!("Remove {}?", x.name), "Gone for good, no boomerang", true))
                    .child(div().px_5().pb_3().child(tang_ui::danger_callout(t, if matches!(x.kind, SourceKind::File) { "Tang's copy of the file and its events go bang. The original file stays put." } else { "Its link, key and cached events all go bang." })))
                    .child(tang_ui::button_pair().px_5()
                        .child(tang_ui::button("cal-rm-cancel", "Cancel").outlined().split().render(t).children(self.a11y.mark("cal-rm-cancel", tang_core::a11y::Role::Button, "Cancel", tang_core::a11y::flag::CLICKABLE))
                            .on_click(cx.listener(move |v, _, _w, cx| { v.cal_go(CalScreen::Link(a.clone())); cx.notify(); })))
                        .child(tang_ui::button("cal-rm-ok", "Remove calendar").danger().split().render(t).children(self.a11y.mark("cal-rm-ok", tang_core::a11y::Role::Button, "Remove calendar", tang_core::a11y::flag::CLICKABLE))
                            .on_click(cx.listener(move |v, _, _w, cx| { v.cal_remove(b.clone()); cx.notify(); }))));
            }
        }
        let page = tang_ui::enter::wrap(body.child(msg), &look);
        let card = tang_ui::card(t).id("calendars-sheet").absolute().left(px((vw - w) / 2.0)).top(px(72.0)).w(px(w)).max_h(px((vh - 144.0).max(240.0)))
            .occlude().flex().flex_col().child(div().id("calendars-list").flex_1().min_h_0().py_4().overflow_y_scroll().child(page));
        vec![
            div().id("calendars-scrim").absolute().inset_0().occlude().bg(tang_ui::scrim(t.bg(), 0x80))
                .children(self.a11y.mark(format!("{}calendars", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.calendars = None; // motion: exits via fx.calendars
                    v.blur_field();
                    cx.notify();
                }))
                .into_any_element(),
            card.into_any_element(),
        ]
    }
}

#[cfg(test)]
mod voice_tests {
    use super::ago_at;
    #[test]
    fn ago_lines_rhyme_ang() {
        for (at, now) in [(0, 100), (1000, 1030), (1000, 1600), (1000, 8200)] {
            let l = ago_at(at, now);
            assert!(l.contains("ang"), "{l}");
        }
        assert_eq!(ago_at(1000, 1600), "Synced 10 min ago, bang");
    }
}
