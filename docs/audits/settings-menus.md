# Settings & menus audit

Source: branch `feed-blocked`, `crates/app/src`. Read-only audit; nothing run on device.
Confidence tags: [Certain] read in code · [Likely] strong inference · [Guessing] unverified.

## Summary

Four audits were merged and checked against source. Their core claims hold, but they double-counted findings and proposed fixes that contradicted each other. The main problems:

- [Certain] Feed settings is only reachable from the **+** Add sheet (`feed_view.rs:1499`, `:1501`). The feed header has no ⋮, though Recordings has one (`rec_view.rs:854-860`).
- [Certain] The Lowdown has **two long-press menus**: the Lowdown menu `gm-*` (`ui.rs:4439-4454`) and the widget-menu branch `gl-*` (`ui.rs:5235-5247`). Both carry "Tweak that thang" and "Calendars…". "Yank that thang" (`ui.rs:4454`) removes the Lowdown on one tap.
- [Certain] **Icon shape is set in three places**: Home menu, Home settings (cycle), and `ui.rs:6857`.
- [Certain] **The feed can be switched off from three places**: Feed settings (`feed_view.rs:2065`), Home settings toggle (`ui.rs:6405`), Home menu "Add: Feed page" (`ui.rs:6261`).
- [Certain] Item menu "Shush that thang" mutes the **whole feed** (`feed_view.rs:1318`). "Remove feed" (`:1711`) and Weights "Reset to defaults" (`:1832`) act on one tap.
- [Certain] "Tweak that thang" means three different things (Home settings from Lowdown menus; weather at `ui.rs:4220`; calendar editor variant "Tweak this thang" at `calendars_view.rs:333`).
- [Certain] The doc comment at `ui.rs:561` is stale.

Not verified: undo path in widget-menu remove and wordmark remove (taken from the audits); reading-speed reset confirm (`feed_view.rs:2054`) [Likely no confirm]; 32px touch target at `edit_view.rs:536` [Guessing], kept as a note only.

Dropped as taste: "How big a bang · rows"; calendar "Benched" subtitle; "Kick it out" (already two-tap); "Storage & cleanup" / "Access" rewording beyond the copy pass.

### Conflicts settled

1. **Lowdown menu:** keep the widget menu (resize + undo); delete `lowdown_menu_view`. A merged new menu would add a third shape.
2. **"Tweak that thang" in the Lowdown menu:** remove, don't rename. Context menus hold item actions; Weather and Calendars are the Lowdown's own settings.
3. **Feed page on/off:** pages model. Remove the global toggle and "Add: Feed page" row. "Turn the feed page off" becomes "Yank this page" (removes the slot, with undo).
4. **Icons:** one Icons sheet inside Themes, not a new Home-menu row. Themes are presets that copy values; icons sit beside wallpaper and colours.
5. **Destructive actions:** undo toast when recreatable (Lowdown, wordmark, mute, weights); two-tap confirm when data is lost (Remove feed deletes stored articles; delete workspace).
6. **Home-menu "Wallpaper & theme":** remove. Themes › Wallpaper already sets the system wallpaper.

## Menu model

1. **Long-press an item** → context menu with that item's actions only (open, resize, remove, mute, tag). One "⚙ {item} settings ›" row allowed when the item owns a settings sheet (Launcher3 widget-configure pattern).
2. **Long-press empty home** → Home menu, Pixel-style doors: **Themes** (wallpaper, colours, icons) · **Widgets** · **Edit home** (workspaces, pages) · **Home settings**. Workspace switcher stays on top.
3. **Page header ⋮** → that page type's settings and admin (Feed, Recordings).
4. **+** only adds things.
5. **Sheets own their settings.** A row pointing at a sub-sheet opens it with "›"; it never duplicates the sheet's toggle.
6. **Destructive:** undo toast if rebuildable; two-tap / confirm sheet if data is lost.

All new/changed surfaces animate in and out (nothing pops).

## Placement table

Key: **M** moves · **X** duplicate, remove · **C** cluster · **=** stays

| Setting / action | Single home | Status |
|---|---|---|
| Switch workspace | Home menu › top switcher | = |
| Themes (presets) | Home menu › Themes | = |
| Wallpaper (sets system wallpaper) | Themes › Wallpaper | = |
| Home menu "Wallpaper & theme" | — | X |
| Icon pack / style | Themes › Icons sheet | M, C |
| Icon shape | Themes › Icons sheet (top) | M, C |
| Home menu "Icons", "Icon shape" | — | X |
| Home settings "Icons", "Icon shape" (cycle) | One row "Icons ›" → Themes › Icons | X (link, not a control) [Likely worth keeping as link] |
| Icon shape control `ui.rs:6857` | Same Icons sheet (reuse) | X if separate copy |
| Themes "Icons note" | — | X |
| Edit workspaces | Home menu › Edit home › Workspaces | = (merge rows into one door) |
| Edit pages (Feed/Recordings are page types) | Home menu › Edit home › Pages | = |
| Home menu "Add: Feed page" | Pages › Add page › Feed | X |
| Home settings "Feed page" toggle | — | X |
| Feed settings "Turn the feed page off" | Feed ⋮ › "Yank this page" (undo) | M |
| Widgets picker | Home menu › Widgets | = |
| Add Lowdown / Add wordmark | Widgets picker | = (fix comment `ui.rs:561`) |
| Grid, dock, gestures, Haptics, A–Z rail, Notification dots, Search-first | Home settings | = (copy only) |
| Home settings "Weather in the lowdown" | Home settings › Lowdown › "Weather ›" | M, C |
| Calendars | Home settings › Lowdown › "Calendars ›" | M, C |
| Weather details "Tweak that thang" | Weather details › "Weather settings ›" | = rename |
| Lowdown menu (`gm-*`, `ui.rs:4405`) | — | X (whole menu) |
| Lowdown long-press | Widget menu: resize, Weather ›, Calendars ›, Remove (undo) | = |
| "Tweak that thang" in Lowdown/widget menu | — | X |
| Wordmark: change text | Widget menu › "Change the Tang wordmark" | = rename |
| Wordmark: remove | Widget menu › Remove (undo) | = add undo |
| App: remove ("Go on, git!") | App popup | = rename to name the place |
| App: Hide | App popup; unhide in Home settings › Hidden apps | = rename; toast says where to unhide |
| Feed: add URL / lists / Git / OPML import | Feed + | = |
| Feed: Manage feeds | Feed ⋮ | M (out of +) |
| Feed: Feed settings | Feed ⋮ | M (out of +) |
| Feed: Export OPML | Feed ⋮ › Feed settings | = |
| Feed: Sort, Refresh | Feed header | = |
| Feed item: share, why, more like this, tags, less of this | Item menu | = |
| Feed item: mute whole feed | Item menu, reworded, with undo; unmute in Manage | = (copy + undo) |
| Feed: mute/unmute, remove, rename, re-tag | Manage › feed row | = |
| Remove feed | Manage › feed row, two-tap | = add confirm |
| Weights + Reset | Feed settings › Weights, undo | = add undo |
| Reading speed + Reset; Forget learning | Feed settings | = (verify reset undo) |
| Recordings: Storage & cleanup, Access | Recordings ⋮ | = (copy only) |
| Delete workspace / remove page confirm | Edit home confirm sheet, danger button | = (copy + colour) |

### Clusters

- **Icons:** pack, shape, Themes note → Themes › Icons.
- **Lowdown:** Weather, Calendars → Home settings › Lowdown (widget menu links to same sheets).
- **Feed admin:** Manage feeds, Feed settings, Export OPML, Yank page → Feed ⋮.
- **Structure:** Edit workspaces, Edit pages, Add Feed page → Edit home.

## Prioritised fix list

Land after `feed-photo-cards`, `feed-reading` and `text-fields` merge; line numbers are from `feed-blocked` and will drift — re-locate by the quoted strings.

### Batch 1 — Feed (`feed_view.rs`) · P1
Overlaps: `feed-photo-cards` and `feed-reading` both touch `feed_view.rs` (item cards, reading settings). Do this batch last of the feed work, in one branch.

| # | Where | Change | New copy |
|---|---|---|---|
| 1.1 | `feed_view.rs:1499`, `:1501` | Move "Manage feeds" and "Feed settings" out of the Add sheet into a new feed-header ⋮ (mirror `rec_view.rs:854-860`, animated) | ⋮ rows: "Manage the feed gang", "Feed settings — tune the twang" |
| 1.2 | `feed_view.rs:2065` | Replace "Turn the feed page off" with page removal + undo toast | "Yank this page" · toast "Feed page yanked — undo, mustang?" |
| 1.3 | `feed_view.rs:1318` | Reword mute to name its scope; add undo toast | "Shush the whole {feed} gang" · toast "{feed} shushed — undo?" |
| 1.4 | `feed_view.rs:1711` | Two-tap confirm (deletes stored articles) | "Remove feed" → "Sure? Its stash goes bang" |
| 1.5 | `feed_view.rs:1832` | Weights reset: undo toast | toast "Weights reset — undo the bang?" |
| 1.6 | `feed_view.rs:2054` | Verify handler; add undo if missing [Likely missing] | toast "Reading speed reset — undo?" |

### Batch 2 — Lowdown & Home settings (`ui.rs` 4200–5250, 6362–6436) · P1
Overlaps: `text-fields` may touch wordmark text entry in `ui.rs`. Batch 2 and 3 share `ui.rs`; do them in one branch.

| # | Where | Change | New copy |
|---|---|---|---|
| 2.1 | `ui.rs:4405-4454` (`lowdown_menu_view`, `gm-*`) | Delete the menu; route Lowdown long-press to widget menu `gl-*` | — |
| 2.2 | `ui.rs:5235-5247` | Remove "Tweak that thang"; keep resize; add "Weather settings ›", "Calendars ›"; Remove with undo | "Weather settings ›", "Calendars ›", "Yank the Lowdown" · toast "Lowdown yanked — undo?" |
| 2.3 | `ui.rs:4220` | Rename weather-details row | "Weather settings ›" |
| 2.4 | `ui.rs:6405` | Delete Home settings Feed page toggle | — |
| 2.5 | Home settings Weather toggle | Replace with Lowdown group linking to Weather and Calendars sheets | "The Lowdown gang: Weather ›, Calendars ›" |
| 2.6 | Wordmark widget menu | Rename edit row; remove gets undo [unverified current behaviour] | "Change the Tang wordmark" · toast "Wordmark yanked — undo?" |
| 2.7 | `calendars_view.rs:333` | Name the target | "Tweak this calendar thang" |

### Batch 3 — Home menu & Icons (`ui.rs` 6213–6288, 6362–6436, 6857) · P2

| # | Where | Change | New copy |
|---|---|---|---|
| 3.1 | `ui.rs:6213-6288` | Collapse to doors: Themes · Widgets · Edit home · Home settings | "Themes", "Widget gang", "Edit home", "Home settings" (keep -ang subtitles saying what each opens) |
| 3.2 | `ui.rs:6261` | Delete "Add: Feed page" (lives in Pages › Add page) | — |
| 3.3 | Home menu "Wallpaper & theme", "Icons", "Icon shape" | Delete rows | — |
| 3.4 | Themes | Add Icons sheet (pack + shape, shape on top); reuse `ui.rs:6857` control; drop "Icons note" | "Icons — the whole icon gang" |
| 3.5 | Home settings Icons / Icon shape cycle | Replace with one link row | "Icons ›" |
| 3.6 | `ui.rs:561` | Fix stale doc comment | — |

### Batch 4 — Edit home & copy pass (`edit_view.rs`, app popup, `rec_view.rs`) · P3
Low conflict risk; can land any time after Batch 3.

| # | Where | Change | New copy |
|---|---|---|---|
| 4.1 | Edit confirm sheet | Danger colour on destructive button | "Nah, hang on" / "Ditch that gang" or "Ditch that page" |
| 4.2 | Edit workspaces / pages rows | Merge into Edit home door | — |
| 4.3 | Home settings bare labels | Add -ang subtitles that say what they do | Haptics, Search-first, A–Z rail, Notification dots |
| 4.4 | `rec_view.rs` ⋮ | Voice pass | "Storage & cleanup", "Access" with -ang subtitles |
| 4.5 | App popup | Name where it's removed from; Hide toast names unhide spot | "Go on, git off this page" · "Hidden — find it in Home settings › Hidden apps" |
| 4.6 | `edit_view.rs:536` | Note only: check 32px target [Guessing] | — |

### Overlap map

- `feed_view.rs`: Batch 1 ↔ `feed-photo-cards`, `feed-reading`.
- `ui.rs`: Batches 2 + 3 (same file, adjacent menus) ↔ `text-fields` (wordmark entry).
- `edit_view.rs`, `rec_view.rs`, `calendars_view.rs`: Batch 4 / 2.7, low risk.
