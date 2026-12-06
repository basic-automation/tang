# Tang vs Pixel Launcher: icons, dock and widgets parity audit

Date: 2026-11-28. Branch `widgets-share-rows` @ 31d4b1b (base main b3a27b6). The dock is treated as having no suggestions, per `dock-no-suggestions` @ a1dd693.

The audit does not prove what it might seem to: most Launcher3 claims below are **[Likely]**. The verifiers worked from memory of the AOSP source and did not re-fetch it in this run. The Tang-side claims are mostly **[Certain]** because they were traced in the code. Re-check the AOSP side before you treat exact timings (ms, dp) as specs.

**The core finding [Certain]:** icons and the dock never use the reorder solver in `crates/core/src/reorder.rs`. Only widget drag and resize use it. Most of the high-severity gaps come from this one fact. Routing icon and dock drags through `calculate_reorder`, with a reorder alarm, would close about six of them at once.

"Intentional" means the behaviour is documented in ROADMAP, docs/specs, or an explicit code comment. Under the audit rule, an intentional difference still counts as a gap when it changes grid or drag behaviour.

Duplicate findings from different areas have been merged.

---

## High severity

### H1. Dropping an icon on an occupied cell never pushes neighbours
- **Tang [Certain]:** `drag_end` (ui.rs:5483) calls `drop_item` (layout.rs:1764-1790). For a home target this goes to `nearest_free` (layout.rs:1688, 1786), the closest empty cell by distance. Nothing is ever displaced.
- **Pixel [Likely]:** `Workspace.onDragOver` calls `CellLayout.performReorder` and `ReorderAlgorithm.calculateReorder` for every item, 1x1 icons included. Items under the drop are pushed aside, so the dragged icon gets the cell you chose. `findNearestVacantArea` is used only as a fallback.
- **Scenario:** The row reads A B C D. You drag E (or D) onto B. On Pixel, B, C and D shift and E lands where B was. On Tang nothing moves, and E lands in the nearest empty cell, which may be rows away.
- **Intentional:** No. ROADMAP.md:212 records "nearest free cell" only as a regression check.
- **Fix:** Route icon and folder drops on home through `reorder::calculate_reorder` with a 1x1 span, as `widget_drag.rs:445` already does for widgets. Keep `nearest_free` as the no-solution fallback.

### H2. No live reorder preview or dwell for icons
- **Tang [Certain]:** `drag_move` (ui.rs:5025-5098) tracks only `folder_hover` and `edge_hold`. Icon drags never arm `reorder_at` or `REORDER_TIMEOUT`. The `shake` hint (ui.rs:652) is for widgets only. `drop_hint` (ui.rs:7091-7180) only rings the nearest free cell.
- **Pixel [Likely]:** The reorder alarm (`REORDER_TIMEOUT` 650 ms) fires while you hover an occupied cell. `ReorderPreviewAnimation` first nudges the neighbours (hint), then moves them to temporary spots. `revertTempState` undoes this if the drag leaves.
- **Scenario:** You hold an icon over another icon. On Pixel the neighbour wiggles, then slides aside. On Tang nothing moves.
- **Intentional:** No.
- **Fix:** Reuse the widget path for icons: the `wdrag_retarget`, `wdrag_fire_reorder` and shake machinery with a 1x1 span.

### H3. You cannot rearrange a full page
- **Tang [Certain]:** With no free cell, `drop_item` returns Reject (layout.rs:1781-1786), which calls `back_to_drag_source` (ui.rs:5514-5520) and shows the "Home's packed" hint (ui.rs:7148-7155). Within the same page, the freed source cell is the only candidate, so the icon lands back where it started.
- **Pixel [Likely]:** The dragged item's own cells are marked unoccupied (`markCellsAsUnoccupiedForView`), so a push can shift the vacancy and you can rearrange a full page. Drops from elsewhere onto a full page show "No more room" (`showOutOfSpaceMessage`). Tang already matches that part.
- **Scenario:** On a full 4x5 page, you drag the top-left icon to the bottom-right. Pixel shifts the others. Tang shows no change.
- **Intentional:** No.
- **Fix:** This is solved by H1, as long as the source cell is excluded from occupancy before solving.

### H4. The dock is a packed list with no empty slots in the middle
- **Tang [Certain]:** `Dock.slots` is a `Vec` with no position field (layout.rs:204-225). Removals use `retain` or `remove` (layout.rs:1326, 1427, 1779), so later items shift left. Empty slots exist only at the end (ui.rs:3158-3175).
- **Pixel [Likely]:** `Hotseat` extends `CellLayout`. Each item keeps its own `cellX`, so gaps stay where they are.
- **Scenario:** The dock is [A,B,C,D,E] and you drag C to home. Tang gives [A,B,D,E,_]. Pixel gives [A,B,_,D,E].
- **Intentional:** No.
- **Fix:** Store dock items with explicit slot positions (`Vec<Option<Item>>` or a cell model). Better still, make the dock a one-row grid that shares the home cell and reorder code. That also fixes H5, H6 and L4.

### H5. Dropping on an empty dock slot snaps to the end of the list
- **Tang [Certain]:** `target_at` clamps the index to `slots.len()` (ui.rs:5013), and `drop_item` inserts at `i.min(len)` (layout.rs:1793-1795).
- **Pixel [Likely]:** The item goes into the exact empty cell under your finger (`mTargetCell`).
- **Scenario:** The dock has 2 apps and you drop onto slot 4. Tang puts the app in slot 2. Pixel puts it in slot 4.
- **Intentional:** No.
- **Fix:** Fixed by H4's positional dock.

### H6. A full dock swaps an app out instead of rejecting the drop
- **Tang [Certain]:** layout.rs:1792-1820 calls `std::mem::replace` on the slot under your finger. The displaced app goes to the drag source: its home cell, or `first_free` on home for drawer drags. The hint says "Dock's full · swap…" (ui.rs:7171).
- **Pixel [Likely]:** On a full hotseat the reorder finds no solution. Holding over an icon centre makes a folder. Otherwise the drop fails and the icon animates back. Pixel never moves a hotseat app out to the workspace.
- **Scenario:** You drag a drawer app onto a full dock. Tang quietly moves an existing dock app onto home.
- **Intentional:** **Yes.** ROADMAP.md:212 lists swap as an expected outcome. It still changes drag behaviour.
- **Fix:** Reject with the out-of-space feedback, keep folder-on-hold, and update ROADMAP.md:212.

### H7. The home grid fills upward from the dock and rewrites rows
- **Tang [Certain]:** `fill_shift` (layout.rs:1651) is applied at ui.rs:2984-2987 and in widget_drag.rs:405/581. It pushes the used rows down onto the dock. Every drop calls `normalize_top_all` (layout.rs:1669, ui.rs ~5490), which deletes the leading empty rows from the saved data.
- **Pixel [Likely]:** `cellX`/`cellY` are absolute from the top row. There is no gravity, and rows are never compacted.
- **Scenario:** You drop one app top-left on an empty page. Pixel keeps it at the top. Tang shows it directly above the dock, and you cannot leave empty rows below your icons.
- **Intentional:** **Yes,** but ROADMAP.md:44 and :203 wrongly call it "Pixel-style". It changes where items sit.
- **Fix:** Decide deliberately. For parity, drop `fill_shift` and `normalize_top_all` and store absolute rows. If you keep it, relabel it in ROADMAP as a Tang difference. Either way, this also removes L3.

### H8. Pages emptied by a move stay around
- **Tang [Certain]:** `prune_pages` (layout.rs:171-190) removes only pages listed in `drag_new_pages` (ui.rs:5529-5555).
- **Pixel [Likely]:** `Workspace.stripEmptyScreens()` runs after every drag and removes any empty screen except the first.
- **Scenario:** You move both icons off page 3. Pixel deletes page 3. Tang keeps a blank page you can still swipe to.
- **Intentional:** No. Only a code comment mentions it. The verifier suggests medium severity, since you can remove the page by hand.
- **Fix:** After each drag ends, prune every empty grid page except the first. Keep the exemption only for pages the user added on purpose (see L6), if that choice stays.

### H9. Changing the grid size can unpin icons, and switching back does not restore them
- **Tang [Certain]:** `regrid` (layout.rs:1049-1093) reflows widget-free pages (line 1076). Pins that fit nowhere go to `dropped` and are unpinned after a confirm sheet (`fit_into` layout.rs:1633). Only widgets get new pages (`seat_on_new_pages`). The old layout is not stored.
- **Pixel [Likely]:** `GridSizeMigrationUtil` never deletes items. Overflow goes onto new screens appended at the end, and a separate database per grid restores the old layout when you switch back.
- **Scenario:** You go from 5 to 4 columns on a full page. Tang asks "Unpin N apps?". Pixel moves the overflow to a new page.
- **Intentional:** **Yes** (ROADMAP.md:44, :208). The reflow-order part is **[Guessing]** and may not differ from Launcher3.
- **Fix:** Send overflow icons to new pages, as `seat_on_new_pages` already does for widgets. Keep a snapshot of the layout per grid size so you can restore it.

### H10. No Undo after Remove
- **Tang [Certain]:** Dropping on Remove (ui.rs:5399-5408) deletes the item and saves at once. Undo state exists only for looks (ui.rs:873) and for failed widget binds (ui.rs:1413).
- **Pixel [Likely]:** Remove shows an "Item removed" snackbar with Undo (`prepareToUndoDelete` / `abortDelete`). The delete, including `deleteAppWidgetId`, is committed only when the snackbar times out.
- **Scenario:** You drop a configured widget or a folder on Remove by mistake. On Tang it is gone for good, including the widget's binding.
- **Intentional:** No.
- **Fix:** Defer the delete and the `widget_removed`/`deleteAppWidgetId` call behind a toast with Undo, and commit on timeout. Apply this to every removal path (see M12).

### H11. A folder closes as soon as you lift an app, so you cannot reorder inside it
- **Tang [Certain]:** Past touch slop, ui.rs:5052-5058 calls `close_folder()` and sets `drag_from_folder`.
- **Pixel [Likely]:** The folder stays open during the drag, `Folder.onDragOver` reorders items inside it, and the folder closes only after the drag leaves it (about 400 ms).
- **Scenario:** You want to move Chrome to the first slot of a folder. On Tang you can't: dropping on the folder icon appends it at the end.
- **Intentional:** **Yes** (ROADMAP.md:54, :226; motion-polish.md:323). It changes drag behaviour.
- **Fix:** Keep the folder card open while the finger is inside it, reorder its slots on a dwell, and close it on exit after about 400 ms. Radial folder visuals can stay.

### H12. Widget drags have no Remove drop target
- **Tang [Certain]:** `drop_targets` is filled only by `targets_for` (ui.rs:5070, 5240) on the icon lift path. widget_drag.rs never sets it.
- **Pixel [Likely]:** `DeleteDropTarget` ("Remove") appears for every workspace drag, widgets included.
- **Scenario:** You drag a widget to the top of the screen to remove it. Nothing is there to drop on.
- **Intentional:** No.
- **Fix:** Fill `drop_targets` with `[Remove]` in `start_wdrag`, and hit-test with `bar_target_at` in `widget_drag_end`.

---

## Medium severity

### M1. Long-pressing an Android widget opens resize mode instead of lifting it
- **Tang [Certain]:** `WidgetLongPress` sets `widget_edit` (ui.rs:1434-1438, tang_widgets.rs:20-22). The Java Frame swallows the rest of the gesture, so a move needs a second pan (`lift_from_edit`, widget_drag.rs:270). Tang's own widgets already lift at once (tang_widgets.rs:182-186).
- **Pixel [Likely]:** Long-press lifts the widget at once (`Workspace.startDrag`). The resize frame appears only after you drop it back without moving it.
- **Intentional:** No. The verifier lowered this from high because only Android widgets are affected.
- **Fix:** Call `arm_widget_lift` on `WidgetLongPress` for Android widgets, and let the Frame keep delivering moves. Show the resize frame when the widget is dropped without moving.

### M2. The whole cell is the folder zone, not just the icon centre
- **Tang [Certain]:** `target_at` floors the point to a cell (ui.rs:5007-5023). Any hover over an app or folder cell sets `folder_hover` (ui.rs:5071-5086). There is no distance check.
- **Pixel [Likely]:** A folder forms only within `mMaxDistanceForFolderCreation` (about 0.55 × icon size) of the target's centre. Farther out, the drag reorders.
- **Intentional:** No.
- **Fix:** Arm `folder_hover` only within about 0.55 × icon size of the target's centre, and send other hovers to reorder (H1/H2).

### M3. Folder creation waits 300 ms
- **Tang [Certain]:** `folder_drop` (ui.rs:5202-5209) requires `since.elapsed() >= 300ms` for app-on-app.
- **Pixel [Likely]:** `FOLDER_CREATION_TIMEOUT = 0`, so a quick hover-and-release near the centre makes a folder.
- **Intentional:** **Yes** (ROADMAP.md:54, :222).
- **Fix:** Once M2's distance gate exists, drop the timer to about 0 ms.

### M4. Page switching at the edge: different timing, no spring-loaded shrink
- **Tang [Certain]:** The edge zone is 24 px (ui.rs:5089-5096). The page flips at 400 ms and repeats every 400 ms (ui.rs:9282-9287). The workspace is not scaled down **[Likely]**.
- **Pixel [Likely]:** In SpringLoadedState the workspace shrinks so the neighbouring pages peek in, and hovering a neighbour flips to it. The exact delays (500 ms first flip, 750 ms repeat, about 20 dp zone) are **[Guessing]**.
- **Scenario:** Fast auto-repeat makes it easy to overshoot several pages.
- **Intentional:** No.
- **Fix:** Lengthen the repeat delay (about 750 ms), express the zone in dp, and consider a scale-down state with the neighbouring pages peeking in.

### M5. Hovering a folder never opens it
- **Tang [Certain]:** Hovering only arms add-on-drop, and the app is appended at the end (ui.rs:5360-5364). Opening is blocked while dragging (motion-polish.md:270).
- **Pixel [Likely]:** `FolderIcon` opens the folder after `ON_OPEN_DELAY` (800 ms), so you can place the app at a chosen spot.
- **Intentional:** No.
- **Fix:** Add an 800 ms open alarm that hands the drag to the in-folder reorder from H11.

### M6. The push-direction rule departs from Launcher3
- **Tang [Certain]:** `drop_direction` (reorder.rs ~157-185) forces (1,0) when the hit items sit strictly inside the drop region, ignoring the finger.
- **Pixel [Likely]:** `getDirectionVectorForDrop` uses the pixel offset from the drag centre, and only full-width or full-height spans zero an axis.
- **Intentional:** **Yes,** per the code comment (wordmark/glance case, finger jitter). It is not in any spec.
- **Fix:** Remove the forced (1,0). If jitter matters, add a dead-zone on the offset instead.

### M7. The widget picker shows dp sizes, not cells
- **Tang [Certain]:** ui.rs:4259 shows `"{}×{} dp"`, even though `provider_spans` is computed at ui.rs:4241.
- **Pixel [Likely]:** The picker shows "2 × 2" in cells.
- **Intentional:** No.
- **Fix:** Render `sp.0 × sp.1` in place of the dp line.

### M8. The resize frame has only right and bottom handles
- **Tang [Certain]:** `EditOp` has only Width and Height (ui.rs:4428-4431). Two handles are drawn (ui.rs:4602-4603), and `col` never changes.
- **Pixel [Likely]:** `AppWidgetResizeFrame` has four handles, and the left and top handles move the origin.
- **Intentional:** No. The code cites AppWidgetResizeFrame as its model.
- **Fix:** Add Left and Top ops that change `col`/`row` along with the span, and run `area_for_resize` in that direction.

### M9. No Reconfigure button for reconfigurable widgets
- **Tang [Certain]:** `configure()` runs only when the widget is first added (WidgetHost.java:140-173). The edit chrome offers only Remove (ui.rs:4610-4640).
- **Pixel [Likely]:** Since Android 12 the resize frame shows a settings button when the widget sets `WIDGET_FEATURE_RECONFIGURABLE`.
- **Intentional:** No.
- **Fix:** Read `widgetFeatures` and show a reconfigure chip that calls `startAppWidgetConfigureActivityForResult` for the existing id.

### M10. No new page while dragging when the last page holds only widgets
- **Tang [Certain]:** `flip_page` (ui.rs:5218) checks `cells(ws).is_empty()`, which ignores widgets. It also counts the dragged item's own source cell.
- **Pixel [Likely]:** `addExtraEmptyScreenOnDrag` counts every item, and skips the new page only when the dragged item is the last page's sole occupant.
- **Intentional:** No.
- **Fix:** Test emptiness with `with_widget_blocks` minus the drag source.

### M11. Landscape crops the grid instead of fitting it
- **Tang [Certain]:** `cell_h` is fixed (ui.rs:2939). Rows that don't fit are hidden (ui.rs:3018-3025), and the dock stays at the bottom. The default is portrait-locked, which matches Pixel.
- **Pixel [Likely]:** With rotation allowed, a landscape DeviceProfile keeps every row visible by shrinking cells, and the hotseat moves to the side.
- **Intentional:** **Yes,** per code comments only. It applies only when you turn on rotation.
- **Fix:** In landscape, scale `cell_h` so that `total_rows` fit, and optionally move the dock to the side.

### M12. Removing a widget from its menu, or across pages, has no undo
- **Tang [Certain]:** The widget menu's Remove (ui.rs:4987) and the cross-page `remove_at_source` (ui.rs:5399) delete at once.
- **Pixel [Likely]:** Every removal goes through the undo snackbar. (Pixel's widget popup has no Remove entry; the menu entry is Tang's own.)
- **Intentional:** No.
- **Fix:** Use the same deferred delete as H10.

### M13. No accessibility actions for Move, Add to home or Resize
- **Tang [Certain]:** a11y.rs and A11yProvider.java:176-189 expose only focus, click, long-click and dismiss.
- **Pixel [Likely]:** Every workspace item gets MOVE, ADD_TO_WORKSPACE, RESIZE, REMOVE, UNINSTALL and DEEP_SHORTCUTS custom actions, and Move starts an accessible drag mode.
- **Intentional:** No.
- **Fix:** Add a custom-actions list to a11y nodes and bridge them in `A11yProvider`. Move then walks the cells with announcements.

---

## Low severity

| # | Gap | Tang [Certain] | Pixel [Likely] | Intentional | Fix |
|---|---|---|---|---|---|
| L1 | A shortcut dropped outside the grid is deleted | ui.rs:5428-5443 removes it | A failed drop springs back; removal needs the Remove target | No (contradicts ROADMAP.md:212) | Treat Outside as Reject for every item |
| L2 | The reorder timer applies a solution cached when the finger entered the cell | widget_drag.rs:360, 480 solve only on cell change | The alarm re-solves using the current visual centre | No (the comment at :423 wrongly claims it matches) | Re-solve in `wdrag_fire_reorder` |
| L3 | Bottom gravity shifts rows again after a drop | widget_drag.rs:566-600 and 759-777 normalise, then `fill_shift` re-adds | Absolute cells, nothing moves after a drop | No | Goes away with H7 |
| L4 | The dock is a separate model from the home grid | layout.rs:1713, 1766-1822; multi-row dock | Hotseat is a one-row CellLayout | Yes (ROADMAP.md:44, :209) | Matters only for multi-row docks; covered by H4 |
| L5 | Tapping a picker row adds the widget at once | ui.rs:4262-4270 | Tap selects and shows an Add button (A15+) | No | Add a selected state with an Add button |
| L6 | Empty pages you add yourself stay forever | edit_view.rs:188/749, layout.rs:173 | No manual add-page; empty pages are stripped | Yes | Decide; at most strip them on exiting edit mode |
| L7 | An extra "App info" drop target | ui.rs:5248, 5291-5293 | Remove and Uninstall only; App info lives in the popup | No (ROADMAP.md:44, :213 wrongly call it Pixel-style) | Drop `DropTarget::AppInfo` |
| L8 | Shortcuts can't form or join folders | ui.rs:5075-5080 require `Item::App` | Deep shortcuts can be in folders | No | Allow `Item::Shortcut` in folder hover and drop, which needs Folder support for shortcuts |

---

## Matches Pixel

**Icon drag and drop:** lift after touch slop with a haptic and the drop-target bar; cancel or reject springs back to the source; a cross-page item leaves its source only on a confirmed drop; unused drag pages are pruned; app-on-app makes a folder and app-on-folder adds to it; an outline springs between candidate cells; a cross-page drop on a full page is rejected with feedback; dragging from the drawer or search drops onto home.

**Reorder algorithm (widgets):** a faithful port of `calculateReorder`, `findReorderSolution`, `rearrangementExists` (push, then block move, then single moves), `attemptPushInDirection` order, and `findNearestVacantArea`; a 650 ms `REORDER_TIMEOUT` re-armed only when the cell changes; hint, preview and revert modes; drop before the dwell solves with `MODE_ON_DROP`; cancel FLIPs back; resize uses `createAreaForResize`; the reorder radius is ported.

**Widgets:** the `requestPinAppWidget` confirm sheet places at the default span; no-room placement tries other pages, then a new page; `targetCellWidth/Height` honoured; resize handles are gated by `resizeMode` and min/max; resize clamps with a 0.66-cell threshold and pushes items aside; `updateAppWidgetOptions` is sent after resize; the bind and configure placeholder is undone if you decline; removal frees the AppWidgetHost id.

**Dock:** shared across every page; drag both ways with home; folders in the dock; widgets refused in the dock; no labels; a dock app dropped on a full home is rejected; a search drop of an app already pinned moves it; no suggestions with `dock-no-suggestions`.

**Folders:** two-app folders created in grid and dock; add without duplicates; no nested folders; a folder left with one app turns into that app, and an empty one disappears; drag-out leaves the folder only on a confirmed drop; folders in the dock; a folder hover is cleared on page flip; default names come from app categories.

**Pages and grid:** extra page while dragging, pruned if unused; overflow widgets go to new pages; widget spans are clamped during migration; the first page is never pruned; orphan widgets are adopted, not lost.

**Menus and removal:** a popup with App info, Uninstall, Uninstall updates, Pause, Widgets and shortcuts, which you can drag out of; a top drop bar with Remove and Uninstall; Remove hidden for drawer and search sources; Uninstall gated on `can_uninstall`; haptics respect the setting; labelled a11y buttons; items whose app is gone can still be removed.

---

## Rejected claims

Verifiers refuted **10** of the auditors' claims: 2 icon drag, 1 reorder, 2 widgets, 2 dock, 1 folders, 1 pages, 1 removal.

## Suggested order

1. H1/H2/H3 together: icon reorder through `reorder.rs`, with the alarm and hint, and folder distance gating (M2, M3).
2. H4/H5/H6: a positional dock, ideally a one-row grid on the same code path.
3. H10/M12/H12: Remove for widgets, plus undo on every removal path.
4. Product decisions needed before coding: H7 (fill upward), H9 (unpin on regrid), H11 (folder closes on lift). Each is documented as intentional but diverges from Pixel. Two of them (H7, and L7's App info target) are labelled "Pixel-style" in ROADMAP when they aren't.
