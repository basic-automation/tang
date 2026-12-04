//! Phase 5 workspaces: named home grids sharing one dock, wordmark and search.
//! Edit-mode operations (add, rename, reorder, set default, delete) and `>ws`
//! target resolution. Pure data on [`Layout`]; the UI animates the result.

use crate::layout::{Cell, Item, Layout, Page, WorkspaceLayout};
use crate::pager::PageKind;

/// Why an edit-mode operation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsError {
    NotFound,
    /// The default workspace has no trash until another one is default.
    IsDefault,
    EmptyName,
    /// The home (⌂) page has no ✕.
    IsHomePage,
    ReadOnly,
}

impl Layout {
    /// Workspaces as shown in the bar, left to right.
    pub fn workspace_order(&self) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.workspaces.len()).collect();
        idx.sort_by_key(|&i| (self.workspaces[i].order, i));
        idx
    }

    pub fn workspace_index(&self, id: &str) -> Option<usize> {
        self.workspaces.iter().position(|w| w.id == id)
    }

    fn renumber(&mut self) {
        for (n, i) in self.workspace_order().into_iter().enumerate() {
            self.workspaces[i].order = n as u32;
        }
    }

    fn unique_id(&self, name: &str) -> String {
        let base: String = name
            .trim()
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let base = if base.is_empty() { "ws".to_string() } else { base };
        let mut id = base.clone();
        let mut n = 2;
        while self.workspace_index(&id).is_some() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }

    /// "+ New workspace": appended at the end, theme "Same as default".
    pub fn add_workspace(&mut self, name: &str) -> Result<String, WsError> {
        if self.read_only {
            return Err(WsError::ReadOnly);
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::EmptyName);
        }
        let id = self.unique_id(name);
        let order = self.workspaces.iter().map(|w| w.order + 1).max().unwrap_or(0);
        let mut w = WorkspaceLayout::new(&id, name, order);
        w.default = self.workspaces.is_empty();
        self.workspaces.push(w);
        Ok(id)
    }

    /// Empty names revert (the caller keeps the old one).
    pub fn rename_workspace(&mut self, id: &str, name: &str) -> Result<(), WsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(WsError::EmptyName);
        }
        let i = self.workspace_index(id).ok_or(WsError::NotFound)?;
        self.workspaces[i].name = name.into();
        Ok(())
    }

    /// Drag-reorder: move `id` to bar position `to` (clamped).
    pub fn move_workspace(&mut self, id: &str, to: usize) -> Result<(), WsError> {
        let i = self.workspace_index(id).ok_or(WsError::NotFound)?;
        let mut order = self.workspace_order();
        order.retain(|&j| j != i);
        order.insert(to.min(order.len()), i);
        for (n, j) in order.into_iter().enumerate() {
            self.workspaces[j].order = n as u32;
        }
        Ok(())
    }

    pub fn set_default_workspace(&mut self, id: &str) -> Result<(), WsError> {
        let i = self.workspace_index(id).ok_or(WsError::NotFound)?;
        // Untagged widgets belong to the *current* default: pin them to it
        // before the default moves.
        if let Some(old) = self.workspaces.get(self.default_workspace()).map(|w| w.id.clone()) {
            for w in self.widgets.iter_mut().filter(|w| w.ws.is_none()) {
                w.ws = Some(old.clone());
            }
        }
        for (j, w) in self.workspaces.iter_mut().enumerate() {
            w.default = j == i;
        }
        Ok(())
    }

    /// Delete (after the UI confirmed). Its apps simply leave home (they stay
    /// in the drawer); folders no other workspace or the dock uses go too.
    pub fn delete_workspace(&mut self, id: &str) -> Result<WorkspaceLayout, WsError> {
        let i = self.workspace_index(id).ok_or(WsError::NotFound)?;
        if i == self.default_workspace() {
            return Err(WsError::IsDefault);
        }
        let gone_id = self.workspaces[i].id.clone();
        self.widgets.retain(|w| w.ws.as_deref() != Some(gone_id.as_str()));
        let gone = self.workspaces.remove(i);
        let held = folders_in(gone.pages.iter().flat_map(|p| p.cells.iter()));
        self.drop_orphan_folders(&held);
        self.renumber();
        Ok(gone)
    }

    /// `>ws ‹n | name›`: 1-based bar position, else exact name / id, else
    /// a unique case-insensitive name prefix.
    pub fn resolve_workspace(&self, arg: &str) -> Option<usize> {
        let arg = arg.trim();
        let order = self.workspace_order();
        if let Ok(n) = arg.parse::<usize>() {
            return n.checked_sub(1).and_then(|k| order.get(k).copied());
        }
        let lower = arg.to_lowercase();
        if let Some(&i) = order.iter().find(|&&i| self.workspaces[i].name.to_lowercase() == lower || self.workspaces[i].id == lower) {
            return Some(i);
        }
        let hits: Vec<usize> = order.into_iter().filter(|&i| self.workspaces[i].name.to_lowercase().starts_with(&lower)).collect();
        (hits.len() == 1).then(|| hits[0])
    }

    /// Slide direction for switching `from` → `to` in bar order: +1 means the
    /// incoming page enters from the right.
    pub fn slide_dir(&self, from: usize, to: usize) -> i32 {
        let order = self.workspace_order();
        let p = |i| order.iter().position(|&j| j == i).unwrap_or(0) as i32;
        (p(to) - p(from)).signum()
    }

    /// "Add a page" sheet: append a page of `kind` to workspace `ws`.
    /// Returns the new page id.
    pub fn add_page(&mut self, ws: usize, kind: &PageKind) -> Result<String, WsError> {
        let w = self.workspaces.get_mut(ws).ok_or(WsError::NotFound)?;
        let id = w.new_page_id(kind.as_str());
        // A page the user adds stays even while empty, until it was used (`fresh`).
        w.pages.push(Page { id: id.clone(), kind: kind.as_str().into(), cells: vec![], fresh: true });
        Ok(id)
    }

    /// ✕ on a page card (after confirm when it has apps). Its apps go back to
    /// the drawer; orphaned folders go; returns the AppWidgetHost ids of its
    /// widgets so the app can delete them.
    pub fn remove_page(&mut self, ws: usize, page: &str) -> Result<Vec<i32>, WsError> {
        // Widgets live in any workspace (`HostedWidget.ws`, `None` = the
        // default one): match both workspace and page id.
        let ws_id = self.workspaces.get(ws).ok_or(WsError::NotFound)?.id.clone();
        let is_default = ws == self.default_workspace();
        let w = self.workspaces.get_mut(ws).ok_or(WsError::NotFound)?;
        let i = w.pages.iter().position(|p| p.id == page).ok_or(WsError::NotFound)?;
        if i == w.home_page as usize {
            return Err(WsError::IsHomePage);
        }
        let held = folders_in(w.pages.remove(i).cells.iter());
        if (w.home_page as usize) > i {
            w.home_page -= 1;
        }
        let mut gone = vec![];
        self.widgets.retain(|x| {
            let in_ws = match &x.ws {
                Some(id) => *id == ws_id,
                None => is_default,
            };
            let hit = in_ws && x.page == page;
            if hit {
                gone.push(x.id);
            }
            !hit
        });
        self.drop_orphan_folders(&held);
        Ok(gone)
    }

    /// ✕ needs the "Remove this page?" sheet only when the page has pins
    /// (apps, folders, shortcuts) or placed widgets. Returns the count of
    /// pins for the body copy, `None` = remove at once.
    pub fn remove_page_needs_confirm(&self, ws: usize, page: &str) -> Option<usize> {
        let p = self.workspaces.get(ws)?.pages.iter().find(|p| p.id == page)?;
        let widgets = self.widgets.iter().any(|w| self.widget_on(w, ws, page));
        (!p.cells.is_empty() || widgets).then_some(p.cells.len())
    }

    /// Drag-reorder a page card to slot `to` (clamped); ⌂ follows its page.
    pub fn move_page(&mut self, ws: usize, page: &str, to: usize) -> Result<(), WsError> {
        let w = self.workspaces.get_mut(ws).ok_or(WsError::NotFound)?;
        let i = w.pages.iter().position(|p| p.id == page).ok_or(WsError::NotFound)?;
        let home_id = w.pages.get(w.home_page as usize).map(|p| p.id.clone());
        let p = w.pages.remove(i);
        let to = to.min(w.pages.len());
        w.pages.insert(to, p);
        if let Some(h) = home_id {
            w.home_page = w.pages.iter().position(|p| p.id == h).unwrap_or(0) as u32;
        }
        Ok(())
    }

    /// ⌂ under a card.
    pub fn set_home_page(&mut self, ws: usize, page: &str) -> Result<(), WsError> {
        let w = self.workspaces.get_mut(ws).ok_or(WsError::NotFound)?;
        w.home_page = w.pages.iter().position(|p| p.id == page).ok_or(WsError::NotFound)? as u32;
        Ok(())
    }

    /// Drop the folders in `held` (what a removed page / workspace placed)
    /// that nothing else places any more. Folders the removal never held
    /// stay, even when unplaced: they aren't the removal's to delete.
    fn drop_orphan_folders(&mut self, held: &[String]) {
        let used = |f: &str, l: &Layout| {
            let it = Item::Folder(f.to_string());
            l.all_dock_items().any(|d| *d == it) || (0..l.workspaces.len()).any(|w| l.all_cells(w).any(|c| c.item == it))
        };
        let keep: Vec<bool> = self.folders.iter().map(|f| !held.contains(&f.id) || used(&f.id, self)).collect();
        let mut k = keep.into_iter();
        self.folders.retain(|_| k.next().unwrap_or(true));
    }

    /// Page list of workspace `i` for [`crate::pager`].
    pub fn pager_pages(&self, i: usize) -> Vec<(String, crate::pager::PageKind)> {
        self.workspaces.get(i).map_or(vec![], |w| w.pages.iter().map(|p| (p.id.clone(), crate::pager::PageKind::parse(&p.kind))).collect())
    }

    /// Theme bundle for a workspace: its own, or the config default.
    pub fn workspace_theme<'a>(&'a self, i: usize, default: &'a str) -> &'a str {
        match self.workspaces.get(i).map(|w| w.theme.as_str()) {
            Some("default") | None => default,
            Some(t) => t,
        }
    }
}

/// Folder ids placed in `cells`.
fn folders_in<'a>(cells: impl Iterator<Item = &'a Cell>) -> Vec<String> {
    cells.filter_map(|c| match &c.item { Item::Folder(f) => Some(f.clone()), _ => None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Folder;

    fn three() -> Layout {
        let mut l = Layout::default();
        l.add_workspace("Work").unwrap();
        l.add_workspace("Play").unwrap();
        l
    }

    #[test]
    fn new_workspace_gets_an_empty_dock() {
        let mut l = Layout::default();
        let home = l.default_workspace();
        l.dock_mut().slots = vec![Some(Item::App("a/A".into()))];
        let id = l.add_workspace("Work").unwrap();
        let w = l.workspace_index(&id).unwrap();
        assert!(l.ws_dock(w).is_empty());
        assert!(!l.ws_dock(home).is_empty());
    }

    #[test]
    fn add_rename_and_order() {
        let mut l = three();
        assert_eq!(l.workspaces.len(), 3);
        assert_eq!(l.add_workspace("work").unwrap(), "work-2");
        assert_eq!(l.add_workspace("  "), Err(WsError::EmptyName));
        l.rename_workspace("play", "Games").unwrap();
        assert_eq!(l.rename_workspace("play", ""), Err(WsError::EmptyName));
        let names: Vec<_> = l.workspace_order().iter().map(|&i| l.workspaces[i].name.clone()).collect();
        assert_eq!(names, ["Home", "Work", "Games", "work"]);
    }

    #[test]
    fn new_workspace_is_feed_then_grid() {
        let l = three();
        let w = &l.workspaces[l.workspace_index("work").unwrap()];
        let kinds: Vec<_> = w.pages.iter().map(|p| p.kind.as_str()).collect();
        assert_eq!(kinds, ["feed", "grid"]);
        assert_eq!(w.home_page, 1);
    }

    #[test]
    fn page_edit_ops() {
        let mut l = three();
        let w = l.workspace_index("work").unwrap();
        let r = l.add_page(w, &PageKind::Recordings).unwrap();
        let g = l.add_page(w, &PageKind::Grid).unwrap();
        assert_eq!(l.add_page(w, &PageKind::Feed).unwrap(), "feed-2");
        let ids = |l: &Layout| l.workspaces[w].pages.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&l), ["feed-1", "grid-1", "recordings-1", "grid-2", "feed-2"]);
        // Home (grid-1) has no ✕.
        assert_eq!(l.remove_page(w, "grid-1"), Err(WsError::IsHomePage));
        // Moving pages keeps ⌂ on its page.
        l.move_page(w, "grid-1", 4).unwrap();
        assert_eq!(l.workspaces[w].pages[l.workspaces[w].home_page as usize].id, "grid-1");
        l.remove_page(w, "feed-1").unwrap();
        assert_eq!(l.workspaces[w].pages[l.workspaces[w].home_page as usize].id, "grid-1");
        l.set_home_page(w, &g).unwrap();
        l.remove_page(w, "grid-1").unwrap();
        assert_eq!(ids(&l), [r.as_str(), g.as_str(), "feed-2"]);
        assert_eq!(l.workspaces[w].home_page, 1);
    }

    #[test]
    fn confirm_only_with_pins() {
        let mut l = three();
        let w = l.workspace_index("work").unwrap();
        let g = l.add_page(w, &PageKind::Grid).unwrap();
        assert_eq!(l.remove_page_needs_confirm(w, "feed-1"), None);
        assert_eq!(l.remove_page_needs_confirm(w, &g), None);
        let i = l.workspaces[w].pages.iter().position(|p| p.id == g).unwrap();
        l.workspaces[w].pages[i].cells.push(Cell { row: 0, col: 0, item: "a".into() });
        assert_eq!(l.remove_page_needs_confirm(w, &g), Some(1));
    }

    #[test]
    fn removing_page_drops_its_folders() {
        let mut l = three();
        let w = l.workspace_index("work").unwrap();
        let g = l.add_page(w, &PageKind::Grid).unwrap();
        l.folders.push(Folder { id: "f".into(), name: "F".into(), apps: vec![] });
        let i = l.workspaces[w].pages.iter().position(|p| p.id == g).unwrap();
        l.workspaces[w].pages[i].cells.push(Cell { row: 0, col: 0, item: Item::Folder("f".into()) });
        l.remove_page(w, &g).unwrap();
        assert!(l.folders.is_empty());
    }

    #[test]
    fn removing_page_drops_its_widgets_in_any_workspace_only() {
        use crate::layout::{HostedWidget, Pos};
        let mk = |id, page: &str, ws: Option<&str>| HostedWidget { id, provider: "a/.W".into(), rows: 1, min_rows: 1, at: Some(Pos { row: 0, col: 0 }), cols: 1, page: page.into(), ws: ws.map(Into::into), min_cols: 0, max_cols: 0, max_rows: 0 };
        let mut l = three();
        let w = l.workspace_index("work").unwrap();
        let g = l.add_page(w, &PageKind::Grid).unwrap();
        // Same page id in the default workspace and in Play: must survive.
        l.widgets = vec![mk(1, &g, Some("work")), mk(2, &g, None), mk(3, &g, Some("play"))];
        assert!(l.remove_page_needs_confirm(w, &g).is_some());
        assert_eq!(l.remove_page(w, &g).unwrap(), vec![1]);
        assert_eq!(l.widgets.iter().map(|x| x.id).collect::<Vec<_>>(), vec![2, 3]);
    }

    #[test]
    fn reorder_by_drag() {
        let mut l = three();
        l.move_workspace("play", 0).unwrap();
        let ids: Vec<_> = l.workspace_order().iter().map(|&i| l.workspaces[i].id.clone()).collect();
        assert_eq!(ids, ["play", "home", "work"]);
        l.move_workspace("play", 99).unwrap();
        assert_eq!(l.workspaces[l.workspace_order()[2]].id, "play");
    }

    #[test]
    fn default_cannot_be_deleted_until_moved() {
        let mut l = three();
        assert_eq!(l.delete_workspace("home"), Err(WsError::IsDefault));
        l.set_default_workspace("work").unwrap();
        assert!(l.delete_workspace("home").is_ok());
        assert_eq!(l.workspaces[l.default_workspace()].id, "work");
        assert_eq!(l.workspace_order().iter().map(|&i| l.workspaces[i].order).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn delete_drops_orphan_folders_only() {
        let mut l = three();
        l.folders = vec![
            Folder { id: "f1".into(), name: "A".into(), apps: vec!["a".into()] },
            Folder { id: "f2".into(), name: "B".into(), apps: vec!["b".into()] },
        ];
        let play = l.workspace_index("play").unwrap();
        l.cells_mut(play).push(Cell { row: 0, col: 0, item: Item::Folder("f1".into()) });
        l.cells_mut(play).push(Cell { row: 0, col: 1, item: Item::Folder("f2".into()) });
        l.dock_mut().slots.push(Some(Item::Folder("f2".into())));
        l.delete_workspace("play").unwrap();
        assert_eq!(l.folders.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["f2"]);
    }

    #[test]
    fn removing_an_empty_page_keeps_unplaced_folders() {
        // A folder nothing places (left over from an older layout) is not the
        // removed page's to drop: only folders that page held may go.
        let mut l = three();
        l.folders = vec![
            Folder { id: "f1".into(), name: "Loose".into(), apps: vec!["a".into()] },
            Folder { id: "f2".into(), name: "OnPage".into(), apps: vec!["b".into()] },
        ];
        let w = l.default_workspace();
        let g = l.add_page(w, &PageKind::Grid).unwrap();
        let pi = l.workspaces[w].pages.iter().position(|p| p.id == g).unwrap();
        l.workspaces[w].pages[pi].cells.push(Cell { row: 0, col: 0, item: Item::Folder("f2".into()) });
        l.remove_page(w, &g).unwrap();
        assert_eq!(l.folders.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["f1"]);
        let e = l.add_page(w, &PageKind::Grid).unwrap();
        l.remove_page(w, &e).unwrap();
        assert_eq!(l.folders.len(), 1, "an empty page's removal touches no folder");
    }

    #[test]
    fn same_app_in_several_workspaces() {
        let mut l = three();
        for w in 0..l.workspaces.len() {
            l.cells_mut(w).push(Cell { row: 0, col: 0, item: "mail".into() });
        }
        l.delete_workspace("work").unwrap();
        assert!(l.on_home(&"mail".into()));
    }

    #[test]
    fn resolve_ws_argument() {
        let l = three();
        assert_eq!(l.resolve_workspace("2"), l.workspace_index("work"));
        assert_eq!(l.resolve_workspace("0"), None);
        assert_eq!(l.resolve_workspace("PLAY"), l.workspace_index("play"));
        assert_eq!(l.resolve_workspace("wo"), l.workspace_index("work"));
        assert_eq!(l.resolve_workspace("zz"), None);
    }

    #[test]
    fn slide_direction_follows_bar() {
        let mut l = three();
        let (h, p) = (l.workspace_index("home").unwrap(), l.workspace_index("play").unwrap());
        assert_eq!(l.slide_dir(h, p), 1);
        assert_eq!(l.slide_dir(p, h), -1);
        l.move_workspace("play", 0).unwrap();
        assert_eq!(l.slide_dir(h, p), -1);
    }

    #[test]
    fn theme_falls_back_to_default() {
        let mut l = three();
        l.workspaces[1].theme = "steel".into();
        assert_eq!(l.workspace_theme(0, "wallpaper"), "wallpaper");
        assert_eq!(l.workspace_theme(1, "wallpaper"), "steel");
    }

    #[test]
    fn workspaces_round_trip_toml() {
        let mut l = three();
        l.workspaces[2].theme = "wood".into();
        l.move_workspace("play", 0).unwrap();
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
    }
}
