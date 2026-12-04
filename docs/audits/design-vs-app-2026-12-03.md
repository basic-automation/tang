# Design vs app audit — 2026-12-03

Every design page (exported artboards) checked against the app code by one auditor per page; each finding was then checked by a second agent trying to refute it. 61 findings survived, 10 were rejected. Code locations are as of main 0784f37.

Kinds: **missing-feature** (drawn, not built), **behaviour-differs**, **visual-differs**, **copy-differs**, **design-outdated** (the app made a newer decision; fix the design), **planned-not-built** (ROADMAP future).

Already handled after this audit ran: the three button boards are now one **Button** in the design (0784f37); the app still has no shared Button.

## Foundations (3)

- **[medium] visual-differs** — Size tokens · Size collection
  - Design: row-popup = 40 dp (build.py:692 LH=40)
  - App: Popup menu row is 48 dp (ROW_H = 48, ROW_HIT = 48)
  - Evidence: crates/ui/src/menu.rs:32-33; 003_Size_tokens_Size_collection.png
  - Check: lib.py:99 SIZES row-popup=40 (build.py:692 LH=40); menu.rs:31-33 ROW_H/ROW_HIT=48, raised 2026-11-30 by user decision. The design token is out of date.
- **[medium] design-outdated** — Size tokens · Size collection
  - Design: row-result 48 dp, icon-result 32 dp
  - App: Condensed results: row 2.5 rem (40 dp), icon 1.5 rem (24 dp), a user decision from 2026-11-24 that polish.py:357 also records
  - Evidence: design/tools/build.py:692-693, polish.py:357; 003_Size_tokens_Size_collection.png
  - Check: lib.py:99 row-result=48, icon-result=32. The app and the polish.py Results spec use the condensed 40/24 rem from the 2026-11-24 decision. The Size tokens board is out of date.
- **[low] visual-differs** — Size tokens · Size collection
  - Design: shadow-sm = 4 dp, radius-tile = 16 dp
  - App: SHADOW_SM = 3.0 and RADIUS_TILE = 12.0 (rec_row SHADOW is 3 too). 3 dp also breaks the power-of-two size rule
  - Evidence: crates/ui/src/lib.rs:47,50; crates/ui/src/rec_row.rs:29; 003_Size_tokens_Size_collection.png
  - Check: Mismatch confirmed, but the claim's numbers are wrong: the design has shadow-sm=2 (not 4) against the app's SHADOW_SM=3, and radius-tile 16 against RADIUS_TILE=12. Also, 3=2+1 passes pow2ish, so the 'breaks the power-of-two rule' part is false.

## Components (4)

- **[high] visual-differs** — Sheet
  - Design: Every sheet uses one button family: outlined Cancel pill on the left, a full-height filled (or danger-red) primary pill on the right, same size, radius and type across all sheets
  - App: No shared Button component. At least five hand-rolled variants: feed_view sheet_button (48 dp filled text-colour pill, full width), edit_view edit_item + .bg(danger) for Remove, calendars_view text-only Cancel + 16 px-radius danger div, backup_view button(..., bool), ui.rs plain-text Cancel divs (fr-cancel, pin-cancel). Cancel is never outlined; heights and radii differ
  - Evidence: crates/app/src/feed_view.rs:2109; crates/app/src/edit_view.rs:1153-1157; crates/app/src/calendars_view.rs:358-360; crates/app/src/backup_view.rs:178-182; crates/app/src/ui.rs:3283,5452; 006_Sheet.png
  - Check: Confirmed. In the design, every confirm sheet has the same pair: an outlined Cancel pill and a filled or danger pill. In the app, edit_view uses edit_item for both buttons, with .bg(danger) added for Remove. calendars_view has a text-only Cancel div next to a 16 px-radius danger div. No shared Button component exists in crates/ui/src.
- **[medium] visual-differs** — Sheet
  - Design: Destructive sheets show a tinted warning callout (icon + consequence text) above the buttons, then Cancel + red action
  - App: edit_view confirm_sheet and calendars Remove show dim body text only, no callout box/icon
  - Evidence: crates/app/src/edit_view.rs:1147-1149; crates/app/src/calendars_view.rs:355-356; 006_Sheet.png
  - Check: In 006_Sheet.png, destructive sheets show a tinted callout with an icon above the buttons. In the app, edit_view.rs ~1148 and calendars_view.rs ~356 show only dim body text.
- **[medium] missing-feature** — Components page (whole)
  - Design: User wants Danger/Outlined/Filled merged into one 'Button' with variants and any background; Components page has no Button board at all (they live on Forms as three boards, Outlined marked 'Design only, not in app')
  - App: Per above, no tang-ui Button exists in crates/ui/src (only menu.rs round_button)
  - Evidence: design/tools/forms.py:386,432,474; crates/ui/src/menu.rs:698
  - Check: crates/ui/src has no Button module, only round_button in menu.rs. The three button boards live on the Forms page, so the gap is real and matches the user's merge request.
- **[low] copy-differs** — Sheet
  - Design: [Likely, small text] Danger button names the object (e.g. 'Remove page', 'Remove folder')
  - App: Danger button labelled just 'Remove' for both workspace and page
  - Evidence: crates/app/src/edit_view.rs:1157; 006_Sheet.png
  - Check: The design's Ditch page sheet labels its danger button 'Remove page', and build.py:2939 creates it as 'Remove page'. edit_view.rs:1157 labels it only 'Remove' for both page and workspace. The calendars sheet already says 'Remove calendar'.

## Form components (5)

- **[high] missing-feature** — 000_Filled_button / 001_Danger_button / 002_Outlined_button
  - Design: Three separate component boards: Filled (fill text, ink bg), Danger (fill danger, ink on_danger) and Outlined (transparent, 2 dp text_dim border, design only). The user's request is one 'Button' with variants that takes any background colour.
  - App: No shared Button component exists in tang-ui (crates/ui/src has no button.rs). Every pill button is a hand-built div with h 48 and radius 24, each using its own fill: sheet_button bg t.text(), rec-cta/ws-lookup/cal-hook bg t.accent(), ws-cancel/unhide bg muted.
  - Evidence: crates/app/src/feed_view.rs:2109-2111; rec_view.rs:1690-1700; ui.rs:4321, 4370, 4385, 7378; calendars_view.rs:336; backup_view.rs:150; web_view.rs:117
  - Check: Confirmed. crates/ui/src has no button.rs and no shared pill-button function, only pill.rs progress/label helpers and round_button in menu.rs. sheet_button in feed_view.rs:2109 is a hand-built div with bg t.text(). cal-hook in calendars_view.rs:336 and ws-cancel in ui.rs:4370 each set their own fill inline.
- **[medium] behaviour-differs** — 000_Filled_button
  - Design: Fill uses the text token. States: Pressed (scale 0.98 plus an 8% black veil, 60 ms in / 120 ms out), Disabled (muted fill, text_dim ink), Busy (label crossfades to 3 dots in 120 ms, width unchanged).
  - App: sheet_button has no pressed, disabled or busy state. Other filled buttons use the accent fill instead of text. The disabled state is wired up only in ws-on and cal-hook (muted fill). cal-hook's busy state swaps the label to the copy "Hangin' on" where the design shows dots.
  - Evidence: feed_view.rs:2111; ui.rs:4385; calendars_view.rs:336; 000_Filled_button.png
  - Check: sheet_button (feed_view.rs:2109-2111) has no pressed, disabled or busy state. cal-hook busy state shows the text "Hangin' on…" on a muted fill, where the design shows 3 dots.
- **[medium] visual-differs** — 000_Filled_button
  - Design: fill: text (a dark pill in Tang Light)
  - App: Primary CTAs in Recordings, weather and calendars use the accent fill, and some use H4 type (ws-lookup). The design's 'Full, H4' variant names Recordings only.
  - Evidence: rec_view.rs:1697; ui.rs:4321-4322; calendars_view.rs:336
  - Check: cal-hook uses the t.accent() fill with H4 type (calendars_view.rs:336-337). The design's filled button uses the text token, so the fill does not match.
- **[medium] copy-differs** — 001_Danger_button
  - Design: Danger Pill with the literal label 'Delete' and a Pair (muted Cancel + danger Delete) for the trash confirm.
  - App: No danger-fill pill was found. The delete paths use icon_btn with Glyph::Uninstall in t.danger() (the Row kind). The board's own caption says the code label is 'Trash that thang' and has to be flagged.
  - Evidence: rec_view.rs:1214, 1471; 001_Danger_button.png CODE caption
  - Check: Partly right. No danger-fill Delete pill or Cancel+Delete pair exists in rec_view.rs, and delete runs straight from icon_btn Glyph::Uninstall t.danger() (lines 1214 and 1471). The string 'Trash that thang' is not in the code (the CODE caption is stale), so this is a missing confirm pill, not a copy mismatch.
- **[low] planned-not-built** — 002_Outlined_button
  - Design: Secondary Cancel with a transparent fill, a 2 dp text_dim border and an accent focus halo, so Cancel stops looking like a second primary.
  - App: Not built. The Cancel partners use a muted fill (ws-cancel). The board is tagged 'Design only, not in app'.
  - Evidence: ui.rs:4370; 002_Outlined_button.png
  - Check: The board is design-only. ws-cancel at ui.rs:4370 uses a muted fill rather than an outline, so this is planned but not built. Low severity.

## Search popup (2)

- **[medium] behaviour-differs** — 028-034 Command mode (>zap, #99)
  - Design: Unknown command lists 'Search for it instead' first, with the subtitle 'Enter searches "zap"', and 'No command' underneath it
  - App: unknown() puts 'No command' first and gives 'Search for it instead' an empty subtitle, so the row never says Enter searches it
  - Evidence: crates/core/src/command.rs:102-107; 030_Tang_Light.png, 034_Tang_Dark.png
  - Check: Partly wrong. The order claim does not hold: build.py:7666 lists 'No command' first and 'Search for it instead' second, which is the same order the app uses. The subtitle claim holds: the design gives the search row the subtitle 'Enter searches “zap”' (and '“99”' in the T9 artboard at :7670), while command.rs:105 gives it an empty subtitle (String::new()). The caption also says the search row takes the Enter highlight and ↵ hint, which I could not confirm in code. Real only for the missing subtitle.
- **[medium] visual-differs** — 023-025 Settings Drawer search, web consent sheet
  - Design: The sheet shows three icon rows: SENT (arrow), SEEN (eye), NEVER LEAVES (lock). Each has a small caps label and short text, followed by 'Flip it off any time.'
  - App: The sheet shows one long paragraph with no icon rows. Its wording is also different ('everythang you type…'), which uses the -ang voice even though the sheet promises 'no slang'
  - Evidence: crates/app/src/web_view.rs:131-137; 023_Settings_Drawer_search_Tang_Light.png
  - Check: Confirmed. 023 PNG shows a 'Straight talk, no slang:' line and three icon rows (SENT arrow, SEEN eye, NEVER LEAVES lock), then 'Flip it off any time.' web_view.rs:131-137 renders a single paragraph with no icon rows. That paragraph uses 'everythang', which goes against the 'no slang' promise.

## Home dock drawer (4)

- **[high] missing-feature** — 040_Safe_mode / 041_Safe_mode_retry_pressed
  - Design: Bordered card with a warning-triangle icon, two buttons ('Try again' filled + 'Report' outlined), a 'Search apps' field above the A-Z list with section letters and letter avatars, and system font (Noto Sans)
  - App: Plain message text and one accent-filled 'Try again' pill. No warning icon, no Report button, no search field, no section letters. Unfiltered list from drw::entries(&self.apps, "", ...)
  - Evidence: crates/app/src/ui.rs:7580, 7635-7645; 040_Safe_mode_default_theme_independent_system_font_Noto_Sans_hi.png, 041_Safe_mode_retry_pressed_fill_darkens_ripple_release_clears_t.png
  - Check: ui.rs safe-mode code shows a single accent 'Try again' pill and drw::entries(&self.apps, "", ...). Grep finds no 'Report' or 'Search apps' string anywhere in the app.
- **[medium] missing-feature** — 032_Tang_Light
  - Design: Toast 'No room for that thang, so it got its own page. Bang!' with a 'Show me' action that jumps to the new page
  - App: Toast sent with plain text only. No 'Show me' action found anywhere in the app
  - Evidence: crates/app/src/ui.rs:3518; 032_Tang_Light.png
  - Check: Grep finds no 'Show me' string in crates/app or crates/ui, so the toast action is missing.
- **[medium] missing-feature** — 005_Tang_Dark
  - Design: 'Nothang matches "zq"' followed by a dim hint and an 'Ask the web ↗' button
  - App: Only the hint text 'Check T9 mode, or ask the web.' was found. A grep turned up no 'Ask the web' button string (unconfirmed: the button may be built elsewhere under a different string)
  - Evidence: crates/app/src/ui.rs:11003-11004, 8209-8210; 005_Tang_Dark.png
  - Check: Grep finds no 'Ask the web' string anywhere. ui.rs:11003 renders only the 'Nothang matches' line and the hint.
- **[low] copy-differs** — 005_Tang_Dark
  - Design: 'Nothang matches "zq"'
  - App: The drawer path shows 'Nothang matches. Not a damn app.' (a different string from the home one)
  - Evidence: crates/app/src/ui.rs:8209; 005_Tang_Dark.png
  - Check: ui.rs:8209 renders 'Nothang matches. Not a damn app.' while the design and the home path (ui.rs:11003) use 'Nothang matches “q”'.

## Density (9)

- **[medium] design-outdated** — 012_Tang_Light (two_sliders 'Home Shebang')
  - Design: One 'Home Shebang' sheet holds Grid columns slider, Dock icons per row slider and a Dock rows 1/2/3 segmented control, with a Sneak peek mini home of coloured icons below
  - App: Split into two settings subpages: Home (mini home + 'Grid columns' + labels/new apps/rotation switches) and Dock (mini home + 'Icons per row' + 'Rows' segmented); mini home draws dots, not icons, and sits above the sliders
  - Evidence: crates/app/src/ui.rs:7124-7175, 7390-7440; design/tools/build.py:2294-2330; 012_Tang_Light.png
  - Check: ui.rs 7125-7175 splits the settings into a Home subpage and a Dock subpage, and mini_home sits above the sliders in each. The design shows one combined sheet (build.py ~2309).
- **[medium] design-outdated** — 013_Desktop_density_notes
  - Design: Changing columns reflows pinned apps in reading order; apps that no longer fit stay in the drawer and are unpinned only if the user confirms
  - App: Grid size change never unpins: overflow moves to the next page (or a new inserted page) in the same workspace, no confirm
  - Evidence: ROADMAP.md:44; build.py:2256
  - Check: build.py's Reflow rule says unpin on confirm. ROADMAP:44 says a size change never unpins and the overflow goes to the next page.
- **[medium] design-outdated** — 013_Desktop_density_notes, 007-011 desktop boards
  - Design: Grid grows up from the dock (Pixel-style), hugging the dock with the wallpaper clear above
  - App: Rows are absolute from the top like Launcher3 (items stay put, no gravity toward the dock; top_anchored migration)
  - Evidence: ROADMAP.md:44; build.py:2215-2219, 2254
  - Check: build.py's Grid rule says it grows up from the dock. ROADMAP:44 says rows are absolute from the top, with no gravity toward the dock (top_anchored).
- **[low] copy-differs** — 012_Tang_Light
  - Design: Labels 'Dock icons per row', 'Dock rows'; hints 'Desktop and app drawer. Labels per app: full name → first word → hidden.' / 'Independent of the grid. Fewer slots move extra dock apps to home.'
  - App: Labels 'Icons per row' and 'Rows'; hints 'Home and drawer · labels hide under 40 dp cells' / 'Lowering moves the rightmost dock apps to home'
  - Evidence: crates/app/src/ui.rs:7128, 7147-7153; build.py:2309-2310
  - Check: The labels and hints in ui.rs 7128 and 7148 match the claim word for word and differ from build.py 2309-2310.
- **[low] visual-differs** — 000-013 (all dense home/drawer/dock boards)
  - Design: Grid and dock icon = clamp(slot − gap/8, 24, 56) dp (notes board 'Two settings')
  - App: Icons clamp to 24–48 dp and snap to a size rule
  - Evidence: crates/core/src/layout.rs:1852-1866; build.py:2140, 2250, 2268
  - Check: In layout.rs, grid_icon and dock_icon clamp to 24-48 and snap. The design rule says clamp(…, 24, 56).
- **[low] design-outdated** — 013_Desktop_density_notes
  - Design: A drop snaps to the nearest free cell, same rules as Phase 4
  - App: Home/dock use the widget reorder solver: 650 ms hover slides neighbours aside, drop pushes them; full dock rejects
  - Evidence: ROADMAP.md:44; build.py:2259
  - Check: The design's Drag rule says a drop snaps to the nearest free cell. ROADMAP:44 says home and dock use the widget reorder solver.
- **[low] design-outdated** — 000-004 dense drawer boards
  - Design: Drawer is pill + plain A–Z grid only (no suggested-apps row, no A–Z scrub rail)
  - App: Drawer has suggested-apps rows + divider above the A–Z grid and a scrubbable letter rail
  - Evidence: crates/app/src/ui.rs:670; ROADMAP.md:44; build.py:2128-2170
  - Check: In ui.rs:670, suggest_rows puts suggestion rows above the A-Z grid, and line 553 defines the A-Z rail. ROADMAP:44 confirms both.
- **[low] design-outdated** — density_settings board (build.py:2172) / notes
  - Design: 'Applies to the drawer and home grid. The dock stays at 4–5.'
  - App: Dock has independent Icons per row 3…Fit and Rows 1–3
  - Evidence: build.py:2195 vs crates/app/src/ui.rs:7145-7175
  - Check: build.py:2195 still says the dock stays at 4-5. The app gives the dock its own icons-per-row and rows settings.
- **[low] missing-feature** — Home settings (app only)
  - Design: No labels on/off control; labels governed only by cell width (full → first word → hidden)
  - App: Home subpage has a Labels switch (set-labels) to hide labels entirely
  - Evidence: crates/app/src/ui.rs:7129-7133
  - Check: ui.rs 7129 has a set-labels switch. The design notes govern labels only by cell width, with no switch.

## Workspaces themes (5)

- **[high] behaviour-differs** — 039_Edit_workspaces_states.png
  - Design: Each card has a ⋮ overflow menu holding Rename, Set as default, Move up, Move down and Delete…. The card body is a 'Theme' row with a › chevron and the subtitle 'Stone · preset applied'.
  - App: Every action is inline on the card: a ✎ rename icon button, ◀ ▶ reorder buttons, plus 'Set default' and 'Delete…' pills. The theme sits in a 'Theme ›  <label>' pill with swatches and an 'Icons: …' line. There is no ⋮ menu. This also breaks the standing rule that settings actions live behind ⋮ / long-press.
  - Evidence: crates/app/src/edit_view.rs:514-590; 039_Edit_workspaces_states.png
  - Check: The design card has a ⋮ overflow menu holding Rename, Set as default, Move up, Move down and Delete…. edit_view.rs puts these actions inline instead: a ✎ rename button (~l.515), ◀ ▶ buttons (~l.566-573) and 'Set default' / 'Delete…' pills (~l.580-586).
- **[medium] copy-differs** — 039_Edit_workspaces_states.png
  - Design: Menu row reads 'Set as default'. Reordering uses 'Move up' / 'Move down'.
  - App: The button reads 'Set default'. Reordering uses ◀ ▶ glyph buttons, and cards can also be dragged via card_drag_style.
  - Evidence: crates/app/src/edit_view.rs:557-580; 039_Edit_workspaces_states.png
  - Check: The button text 'Set default' at edit_view.rs ~l.580 differs from the design's 'Set as default', and the app reorders with ◀ ▶ glyphs instead of 'Move up' / 'Move down' rows. Mostly a consequence of #0.
- **[medium] visual-differs** — 039_Edit_workspaces_states.png
  - Design: A badge under the name shows where the look came from: the preset name, '<preset>, remixed' with a dot, 'Your own thang', or 'Default thang'. It fades and rises 4 dp when it changes.
  - App: The header shows only a generic 'default' tag next to the name. The preset or remixed source appears inside the Theme pill label instead of as a header badge.
  - Evidence: crates/app/src/edit_view.rs:460,525; 039_Edit_workspaces_states.png
  - Check: The design header badge shows the look's source ('Default thang', '● Stone, remixed', 'Tang', 'Craft'). The app shows only tang_ui::tag("default") (~l.526). It does fade and rise 4 dp as specified, but the badge text is wrong.
- **[medium] missing-feature** — 039_Edit_workspaces_states.png
  - Design: Rename turns the name into a field with a NAME label and a visible ✓ submit button beside it.
  - App: The name becomes an inline editable text with an accent border, and the ✎ icon fades out. No visible ✓ submit button is rendered next to the field, which goes against the forms-must-submit rule.
  - Evidence: crates/app/src/edit_view.rs:480-522; 039_Edit_workspaces_states.png
  - Check: The design shows a NAME field with a visible ✓ disc. I found no ✓ or submit control in the rename block (edit_view.rs ~l.470-530), so this is probably missing, though I did not trace every helper.
- **[low] design-outdated** — 039_Edit_workspaces_states.png
  - Design: With one workspace, the menu shows 'Set as default', 'Move up/down' and 'Delete…' greyed out at 38% and only Rename works.
  - App: Buttons fade out entirely through tog animations; nothing is shown disabled.
  - Evidence: crates/app/src/edit_view.rs:557-588
  - Check: The design caption says Set as default, Move up/down and Delete… stay visible greyed at 38% and only Rename works. The app fades these buttons out through lv_* opacity instead of showing them disabled. This follows from #0.

## Settings (11)

- **[medium] missing-feature** — Settings · Workspaces (Tang Light)
  - Design: Preview strip above the rows: one card per workspace (wallpaper, name, theme chip with page count e.g. 'Tang · 3p'), current one accent-outlined; tapping a card opens the workspace editor via shared-axis X.
  - App: Only two rows (Edit workspaces ›, Feed pages switch); no workspace preview cards.
  - Evidence: crates/app/src/ui.rs:7266-7278; 030_Settings_Workspaces_Tang_Light.png; build.py st_workspaces note
  - Check: Workspaces section only pushes set-workspaces and set-feed rows; no preview strip.
- **[medium] missing-feature** — Settings · System (Tang Light)
  - Design: Three subheaders HOME / BACKUP / ABOUT, plus an 'About Tang — Version 1.0.0 · GPL-3.0' row; default shows '✓ Default' in text_dim (not a button).
  - App: No subheaders and no About row; just three rows (Set default with '✓ Default'/'Set…', Export, Import).
  - Evidence: crates/app/src/ui.rs:7292-7306; 019_Settings_System_Tang_Light.png; build.py:4838-4840
  - Check: System section has three rows with no subheaders and no About row (other sections do use settings_subheader).
- **[medium] missing-feature** — Settings · System not default / export failed (Tang Dark)
  - Design: Tonal accent banner at top: "Tang isn't your default home yet…" with a 48 dp 'Set as default' button; banner folds away once default.
  - App: No banner; row trailing value reads 'Set…'.
  - Evidence: crates/app/src/ui.rs:7294; 020_Settings_System_not_default_export_failed_Tang_Dark.png; build.py st_system
  - Check: No banner; trailing Value 'Set…' when not default.
- **[medium] behaviour-differs** — Settings · Gestures (Tang Light / no access Dark)
  - Design: Gesture illustration on top; subheaders GESTURES (swipe up, swipe down) and FEEDBACK (Haptics, Notification dots); without access, dots row shows accent 'Allow ›' instead of a switch, crossfading to a switch when granted.
  - App: No illustration, no subheaders, order is Haptics, Swipe, Notifications, Dots; dots row always shows a switch (off) with description 'Needs notification access · tap to allow'.
  - Evidence: crates/app/src/ui.rs:7179-7203; 012_Settings_Gestures_Tang_Light.png, 013_Settings_Gestures_no_access_Tang_Dark.png
  - Check: Order haptics/swipe/notif/dots, no subheaders or illustration; dots always uses a Switch.
- **[medium] missing-feature** — Settings · Lowdown (Tang Light/Dark)
  - Design: Preview card of today's Lowdown on top, WHAT SHOWS subheader, rows show live values ('3 calendars', 'Austin · °F').
  - App: No preview, no subheader; Calendars row has static description, Weather row only prefixes On/Off; no trailing live values.
  - Evidence: crates/app/src/ui.rs:7279-7291; 032_Settings_Lowdown_Tang_Light.png
  - Check: Lowdown has two chevron rows, weather desc prefixed On/Off; no preview or subheader.
- **[medium] missing-feature** — Settings · Hidden apps undo (Tang Light)
  - Design: After Unhide a Snackbar with Undo icon button (4 s) rises; Undo restores the row in place and re-hides the app.
  - App: unhide() writes config and rebuilds; no snackbar or undo.
  - Evidence: crates/app/src/ui.rs:6577-6593; 027_Settings_Hidden_apps_undo_Tang_Light.png
  - Check: unhide() saves and rebuilds; no snackbar/undo.
- **[low] missing-feature** — Settings · Workspaces · feed off (Tang Dark)
  - Design: When Feed is turned off while Feed pages exist, a tonal note explains pages are kept but skipped.
  - App: Switch only toggles feed_set_enabled; no explanatory note.
  - Evidence: crates/app/src/ui.rs:7272-7277; 031_Settings_Workspaces_feed_off_Tang_Dark.png
  - Check: set-feed switch only calls feed_set_enabled; no note.
- **[low] visual-differs** — Settings · Hidden apps list (Tang Light)
  - Design: Each row has a 40 dp app icon in theme shape, the name, and a trailing accent text button 'Unhide'.
  - App: Rows have no app icon; Unhide is a muted-filled pill in text colour.
  - Evidence: crates/app/src/ui.rs:7375-7380; 025_Settings_Hidden_apps_list_Tang_Light.png
  - Check: Hidden row is name plus a muted-bg pill in text colour; no icon.
- **[low] behaviour-differs** — Settings · Hidden apps error (Tang Dark)
  - Design: config.toml save failure shows an inline danger banner at the top of the list with a ⟳ 'Try again' icon button; banner folds in.
  - App: Failure only fires a toast ('Well, hell. Couldn't write config.toml.').
  - Evidence: crates/app/src/ui.rs:6579-6592; 028_Settings_Hidden_apps_error_Tang_Dark.png
  - Check: Write failure only calls actions::toast.
- **[low] visual-differs** — Settings · Hidden apps empty (Tang Dark)
  - Design: Centred Hide glyph on a muted disc, a Tang-voice title, then the literal how-to.
  - App: Single dim line 'No hidden apps. To hide one, long-press it and tap Hide.' — no glyph or -ang title.
  - Evidence: crates/app/src/ui.rs:7354-7356; 026_Settings_Hidden_apps_empty_Tang_Dark.png
  - Check: Empty state is one dim text line.
- **[low] visual-differs** — Settings · Top level (Tang Light/Dark)
  - Design: Category glyphs: house (Home), dock strip (Dock), up arrow (Gestures), dot grid (Drawer), palette (Look), stacked squares (Workspaces), sun (Lowdown), shield, eye-slash.
  - App: Glyphs are Widgets, Pin, Bolt, Keyboard, Sun, Open, Calendar, Shield, Hide — Home/Dock/Gestures/Drawer/Look/Workspaces/Lowdown icons differ (Look uses the sun the design gives Lowdown).
  - Evidence: crates/app/src/ui.rs:6869-6881; 000_Settings_Top_level_Tang_Light.png
  - Check: settings_glyph maps to Widgets/Pin/Bolt/Keyboard/Sun/Open/Calendar/Shield/Hide.

## Lowdown icons (7)

- **[high] missing-feature** — 037/038 Settings Calendars edit link
  - Design: Detail page has 'Show in the Lowdown' toggle with '4 thangs this week', Name row (rename), Colour row (pick colour), ACTIONS label, Refresh now ›, red 'Remove' row
  - App: Only status line, 'Refresh now' and 'Remove calendar' rows; no show toggle, no rename, no colour picker
  - Evidence: crates/app/src/calendars_view.rs:340-350; 037_Settings_Calendars_edit_link_Tang_Light.png
  - Check: Confirmed. The Link screen has only a status line, 'Refresh now' and 'Remove calendar'. There is no show toggle, no rename and no colour picker.
- **[medium] visual-differs** — 016/017 Settings Calendars list
  - Design: Device and link rows end in real toggle switches; link rows also have a separate ⋮ overflow; Add a calendar row has 'Add ›' trailing; Refresh row shows 'Every 6 h ›'; footer 'Synced 12 min ago, bang'; section label 'MORE' above Add/Refresh
  - App: Trailing cell is plain accent text 'On'/'Off' (no switch); Add row trails '+'; Refresh trails 'Change' and cycles values on tap; no MORE label; no global synced footer
  - Evidence: crates/app/src/calendars_view.rs:262,270-276,280-291; 016_Settings_Calendars_list_Tang_Light.png
  - Check: Confirmed in calendars_view.rs. The row trail is accent text 'On'/'Off' with no switch, the Add row trails '+', and Refresh trails 'Change' and cycles values on tap. There is no MORE label and no global synced footer.
- **[medium] behaviour-differs** — 039/040 edit link remove confirm
  - Design: Bottom sheet over the detail page: 'Kick Work out of the gang?', body, bordered warning box with trash icon 'Removes the link calendar … Can't be undone.', outlined Cancel + filled danger 'Remove calendar' side-by-side full-width
  - App: Separate pushed screen titled 'Remove X?' / 'Gone for good, no boomerang', plain-text Cancel and small danger pill right-aligned; no sheet, no warning box
  - Evidence: crates/app/src/calendars_view.rs:352-363; 039_Settings_Calendars_edit_link_remove_confirm_Tang_Light.png
  - Check: Confirmed. Remove is a pushed CalScreen titled 'Remove X?' / 'Gone for good, no boomerang', with a text Cancel and a right-aligned danger pill. There is no sheet and no warning box.
- **[medium] visual-differs** — 016-040 Settings Calendars *
  - Design: Full-screen settings page with ← back arrow and title
  - App: Floating card over a scrim; the back control renders a Calendar glyph, not a back arrow
  - Evidence: crates/app/src/calendars_view.rs:212-215,367-378
  - Check: Confirmed. The view is a card over a scrim, and the head's back control draws Glyph::Calendar instead of a back arrow.
- **[low] visual-differs** — 027-032 add link
  - Design: Labelled 'Link' and 'Name' fields, filled dark 'Add calendar' button, '✓ key submits' hint
  - App: Fields have placeholders only (no labels), no '✓ key submits' hint; button is accent-coloured; voice-y placeholder 'Name it (optional, no pang)'
  - Evidence: crates/app/src/calendars_view.rs:330-333; 027_Settings_Calendars_add_link_Tang_Light.png
  - Check: Confirmed in code. The fields have placeholders only and no labels, there is no '✓ key submits' hint, the button fill is t.accent(), and the placeholder reads 'Name it (optional, no pang)'.
- **[low] copy-differs** — 037 edit link
  - Design: Refresh now subtitle 'One fetch, any network'
  - App: 'One fetch, any network gang'
  - Evidence: crates/app/src/calendars_view.rs:347
  - Check: Line 347 reads 'One fetch, any network gang'.
- **[low] design-outdated** — 013 Icon style picker
  - Design: Sheet title 'Icon Gang'; pack rows read 'Icon pack · covers 41 / 48 apps'
  - App: Title 'Icon style' (literal, per settings-literal rule); pack rows say 'dresses N / M apps'
  - Evidence: crates/app/src/ui.rs:4634,4638; 013_Icon_style_picker.png
  - Check: The mismatch exists: ui.rs uses the title 'Icon style' and the copy 'dresses N / M apps'. The app follows the literal settings rule, so the design is the side that is outdated.

## Feed (7)

- **[medium] visual-differs** — 023_Feed_reader_playing_Tang_Light
  - Design: Header actions are three matching accent-filled round icon discs: Aa, speaker (read aloud), and ↗ open.
  - App: Aa is bare text with no disc. Read aloud is a 32 dp outlined pill with the text "Read aloud" instead of a speaker icon. ↗ is an outlined 40 dp circle, not accent-filled.
  - Evidence: crates/app/src/feed_view.rs:1730-1744; crates/app/src/feed_speak.rs:305-307; 023/022 PNGs
  - Check: [Certain] The 023 PNG shows three matching accent-filled discs (Aa, speaker, ↗). In feed_view.rs:1731-1743, Aa is bare H4 text and ↗ is a 40 dp outlined circle. feed_speak.rs:305-307 draws a 32 dp outlined "Read aloud" text pill.
- **[medium] visual-differs** — 030_Feed_Read_aloud_voice_list_Tang_Light
  - Design: Each voice row ends in a round ▶ icon button that previews the voice. Voices sit under one "VOICE OF THE GANG" section.
  - App: The preview is a text pill reading "Hear it" (against the icons-for-common-actions rule). Voices are grouped under per-language uppercase headers.
  - Evidence: crates/app/src/feed_speak.rs:416-425; 030_Feed_Read_aloud_voice_list_Tang_Light.png
  - Check: [Certain] The 030 PNG shows a round ▶ button on each row under one "VOICE OF THE GANG" header. feed_speak.rs:416-425 groups voices under per-language uppercase headers and uses a muted "Hear it" text pill.
- **[medium] design-outdated** — 011_Feed_states
  - Design: Empty card button reads "Feed the feed". The error card says "<feed> can't be reached" and has a "Tweak that thang" button.
  - App: The empty card button is literal "Add feeds" (all-buttons-literal rule). The error card title is "<name> ain't answerin'. Dang!" and it has no button: settings sit behind ⋮ / long-press (user decision).
  - Evidence: crates/app/src/feed_view.rs:1422-1423, 1446-1462; 011_Feed_states.png
  - Check: [Certain] feed_view.rs:1423 has the literal "Add feeds" button. The error title is "ain't answerin'. Dang!" and the card has no button, only ⋮ (lines 1446-1458). The design is outdated, but the two still differ.
- **[low] visual-differs** — 050_Feed_topic_filter_Tang_Light
  - Design: The "Topic: spaceflight" banner is dismissed with a round ✕ icon button.
  - App: It is dismissed with a filled "Show all" text button.
  - Evidence: crates/app/src/feed_smart.rs:129-132; 050/051 PNGs
  - Check: [Likely] feed_smart.rs:131-132 draws a filled "Show all" text pill. I did not open the 050 PNG to confirm the ✕ the reviewer describes.
- **[low] design-outdated** — 013_Feed_algorithm_picker
  - Design: Editable rows (For you, Rules 1, focus) have outlined "Edit" text pills.
  - App: Uses an Edit glyph icon button (48 dp, literal label "Edit"), following the newer icon-button rule.
  - Evidence: crates/app/src/feed_view.rs:2389; 013_Feed_algorithm_picker.png
  - Check: [Certain] feed_view.rs:2389 uses the Edit glyph icon_btn (48 dp, label "Edit"). The design is outdated, but the two still differ.
- **[low] design-outdated** — 005_Feed_add
  - Design: "Feed the feed" sheet has four rows: URL, curated lists, Git, OPML import.
  - App: Adds two more rows, "Manage feeds" and "Feed settings". The design doesn't show them.
  - Evidence: crates/app/src/feed_view.rs:2138-2141; 005_Feed_add.png
  - Check: [Certain] feed_view.rs:2138-2141 adds "Manage feeds" and "Feed settings" rows. The design is outdated, but the two still differ.
- **[low] planned-not-built** — 030_Feed_Read_aloud_voice_list_Tang_Light / 033_Feed_Tang_voice_states_Tang_Dark
  - Design: The Tang voice section offers "Get the Tang voice (64 MB, Wi-Fi only)" as a working download.
  - App: When the neural voice isn't available, the row reads "Neural voice download · not available yet". ROADMAP lists the Feed settings Read-aloud consolidation (voice, speed default, download/delete, storage) as still open.
  - Evidence: crates/app/src/feed_speak.rs:445; ROADMAP.md:531
  - Check: [Certain] The 030 PNG shows a "Get the Tang voice (64 MB, Wi-Fi only)" button. When the voice is not available, feed_speak.rs:444-445 returns the row "Neural voice download · not available yet". This is planned but not built.

## GrapheneOS (4)

- **[medium] copy-differs** — 001_Recordings_list / 002_Recordings_playing
  - Design: Filter chips read 'The whole gang', 'Contacts', 'Strangers', 'Long'
  - App: Chips read 'All', 'Contacts', 'Unknown', 'Long > 10 min'. The app is internally inconsistent too: its Storage bar legend says 'Strangers' while the filter chip says 'Unknown'
  - Evidence: crates/core/src/recordings.rs:340-343 (Filter::label); rec_view.rs:1725; 001_Recordings_list.png
  - Check: Filter::label returns All/Contacts/Unknown/Long > 10 min, but 001 shows 'The whole gang', 'Contacts', 'Strangers', 'Long'. rec_view.rs:1725 storage legend uses 'Strangers', so the app contradicts itself. Caveat: under the literal-buttons rule the design copy may be what needs changing.
- **[medium] missing-feature** — 027_Recordings_review_mode_Tang_Dark
  - Design: Header names the review set ('Older than 90 days · 12 selected') and has a select-all checkbox labelled 'All' at the top right
  - App: Header shows only '✕ N selected' and the size. It does not name the review set and has no select-all control
  - Evidence: crates/app/src/rec_view.rs:920-950; 027_Recordings_review_mode_Tang_Dark.png
  - Check: rec_view.rs:920-948 header is close + '{n} selected' + size only. There is no set name and no 'All' select-all checkbox, both of which 027 shows.
- **[low] copy-differs** — 001_Recordings_list
  - Design: Subline reads '143 on tape · 412 MB · Recordings/CallRecordings'
  - App: Subline reads '143 recordings · 412 MB · Recordings/CallRecordings' (count_label)
  - Evidence: crates/core/src/recordings.rs:567-575; rec_view.rs:952; 001_Recordings_list.png
  - Check: count_label/header_subline produce '143 recordings · ...', but 001 shows '143 on tape · 412 MB · ...'.
- **[low] visual-differs** — 027_Recordings_review_mode_Tang_Dark / 030_Recordings_select_Tang_Dark
  - Design: The Share and Delete icon buttons sit centred in the bottom bar
  - App: The bar uses justify_end, so the buttons sit on the right
  - Evidence: crates/app/src/rec_view.rs:1212 (.justify_end()); 027_Recordings_review_mode_Tang_Dark.png
  - Check: rec_view.rs:1203 uses .justify_end(), so Share and Delete sit on the right. 027 shows them centred.
