# Settings screen (Android Settings pattern)

Tang's unified settings screen, laid out like Android's Settings app: a
top level of categories, one subpage per category, and one search across
everything. Every setting keeps the single home given in
`docs/audits/settings-menus.md`; this only changes how the screen is laid out.

Catalog: `crates/core/src/tang_settings.rs`. View: `settings_view` in
`crates/app/src/ui.rs`.

## Structure

**Top level**

1. Large **Settings** title (H1). As the list scrolls it shrinks to H2 size
   and moves into the app bar beside ←, like Android's collapsing toolbar.
2. Search pill ("Search settings").
3. One row per category, 72 dp: a tinted circular icon (the theme accent glyph
   on a muted disc), the category title, and a one-line **summary** built from
   current values. Tapping a row opens that category's subpage.

**Categories** (`Section`, in display order)

| Category | Slug (aliases) | Rows | Summary example |
|---|---|---|---|
| Home screen | `home` (`grid`) | grid columns, labels on home, new apps to home, rotation | `5 columns · labels off · rotation off` |
| Dock | `dock` | icons per row, rows | `9 icons · 1 row` |
| Gestures & feedback | `gestures` | haptics, swipe up, swipe down, notification dots | `Haptics on · swipe up opens drawer` |
| Drawer & search | `drawer` (`search`, `app drawer`) | drawer labels, A–Z rail, contacts in search, web suggestions, search-first | `Labels on · A–Z rail on · search-first off` |
| Look & theme | `theme` (`look`, `themes`, `icons`, `wallpaper`) | theme, icon style, icon shape | `Tokyo Night · tinted icons` |
| Workspaces | `workspaces` (`ws`, `workspace`) | edit workspaces, feed pages | `3 workspaces · feed pages on` |
| The Lowdown | `lowdown` (`glance`, `weather`) | calendars, weather | `Weather on` |
| Default home & backup | `system` (`default`, `about`) | default home, export, import | `Tang is your default home` / `Tang isn't the default home` |
| Hidden apps | `hidden` (`hide`, `hidden apps`) | hidden list with Unhide | `2 hidden apps` / `No hidden apps` |

Summaries are pure functions in core (`tang_settings::summary`) over a
`Snapshot` of current values, with unit tests.

**Subpage**

- App bar: ← and the category title (H2). ← and Back return to the top level.
- Home screen shows the mini-home preview at the top, in its own block above
  the first row (it was drawn under the search pill before).
- Rows are two-line Material list items, at least 48 dp tall: title (literal:
  says exactly what the row does, no jokes) and a secondary description in
  `text_dim`, then a trailing control:
  - booleans: a switch (`tang_ui::menu::switch`, knob slides on change);
  - counts: the inline stepped slider with its value;
  - dock rows: the 1/2/3 segmented control;
  - rows that open another sheet: a trailing ›;
  - one-shot actions (default home, export, import): a dim value text.
- Groups inside a subpage get a small accent subheader where the page has more
  than one kind of row (Drawer & search: "App drawer" / "Search").

## Motion (nothing pops)

- Opening settings: the existing A1 push from the right (`fx.settings`).
- Top level ↔ subpage: Android shared-axis X. One spring level `p` (0 → 1)
  drives both pages: the top level moves left by `p · 30%` of the width and
  fades to 0; the subpage comes in from `(1 − p) · 30%` and fades in. Back
  runs it in reverse. The last subpage stays drawn while it leaves.
- The large title's shrink follows scroll offset directly (no mount).
- Search results fold in and out (height + alpha) as the query changes.
- Search jump: the target row takes an accent highlight that fades out over
  about 1.5 s and the subpage scrolls to it.
- Reduce motion: every level is at its end state (the toggles store already
  honours `tang_ui::pill::reduce_motion()`).

## Search

Typing in the top-level pill filters across all rows (same ranking as before:
word starts, initials, keywords, T9). While the query is non-empty the
category list is replaced by result rows: title plus a breadcrumb line
("Home screen › Grid columns"). Tapping one opens its subpage, scrolls the
row into view, and flashes it. No hits: one dim line "No settings match".

Back order: subpage → top level; non-empty query → clear it; top level →
close settings.

Deep links (`open_settings(Some(section))`, `>settings dock`) open straight
into that subpage; `>settings ‹row›` opens the top level with the query set.

## Accessibility

- Category rows: Button, label "‹title›, ‹summary›".
- Switch rows: Toggle role, CHECKABLE, CHECKED when on, label = title.
- Titles of both pages carry the HEADING flag.
- While a subpage is in (p > 0.5) only its nodes are exposed; the top level's
  nodes are not marked, and vice versa.
- Titles and descriptions wrap (no ellipsis) so font scale 2.0 never clips.

## Colours

All from the active theme (wallpaper-derived): `surface` background (solid),
`text` / `text_dim` for copy, `accent` for icons, switches, subheaders and
the search highlight.
