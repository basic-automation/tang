# Morning build — status (updated 2026-11-30 00:55)

Branch `morning-desktop` (= `morning` + desktop runner + desktop-found fixes), worktree `~/Projects/tang-worktrees/morning-desktop` (on the SSD).
APKs: `/mnt/deepmem/Development/launcher/tang-backups/morning-apk/launcher-<sha>.apk`. The newest file is the one to install.

## Install this: `launcher-2cc87ed.apk`
18df6f4 plus the drawer fix from fuzz seed 210: a feed fling's momentum no longer opens the drawer after HOME (1b92ca1). Fuzzed seeds 1–5, 100–160 (45 steps), 200–235 (80 steps).

1d4554e plus two crash fixes from desktop fuzzing (seeds 0–160): Add feed with a non-ASCII char in the scheme (0721c2d), and tapping outside the workspace-rename field (18df6f4).

Same as 54d25ca plus a read-aloud crash fix (sentence splitter panicked on `?.`-style runs; found by the desktop feed-reader script on 2026-11-30).

All checks pass on `54d25ca`:
- `cargo ndk check`: pass.
- `cargo test --workspace`: pass (35 suites).
- `check-pops --enforce`: 0 new.
- APK built.

It is `812905b` plus the desktop runner and the fixes it found: the widget edit bar running off screen, TalkBack on every feed sheet (Aa included) and the read-aloud player, and the host IME made opt-in.

Older APKs in the same folder: `812905b` (all branches, before desktop testing), `bcbb016` (baseline), `2dc6891` (+ bylines, open-fuzz fixes), `75b74d3` (+ four test-all fixes).

## What's in it
| Branch | What it adds |
|---|---|
| main `5ec9fb6` | Photo cards and Compact, feed discovery, the blocked-site message, the pull-right fix, and the fuzz copy pass. |
| fuzz `1209ab7` | Folder data-loss fix, edit-screen frame freeze, the home menu clearing the gesture bar, settings label wrap, widget picker labels, lift-to-launch fix, drag in dense grids. |
| test-all `e218693` | Reader fonts and themes, the new text editor, the widget-drift fix. Also from last night's phone test: OpenDyslexic spacing, long-press select, the Aa sheet over the reader, and the search pill clip. Plus the Tokyo Night dim-contrast fix. |
| feed-images `639fbac` | Preview images for HN and aggregator cards, inline images loaded automatically on unmetered networks. |
| fuzz-open `2ec01f6` | The feed header during Clear, the calendar picker hint, a drawer per-frame cost. |
| feed-author `801e8e4` | Author bylines. |
| read-aloud `ccfa36e` | "Read this thang": the phone's own voice, a mini player, the notification and headset, and follow-scroll. |

## Known gaps
- Read aloud highlights whole sentences, not each word as it is spoken. The neural "Tang voice" download is not built yet.
- Desktop results (`scripts/desktop.sh --headless --script scripts/desktop/<x>.toml`):
  - Text fields: pass. Placeholder, no clipped glyph, typing, long-press and double-tap select, copy and paste, backspace at the caret.
  - Feed: pass. Photo cards, HN images, bylines.
  - Reader: pass. Aa over the article, OpenDyslexic applied (asserted from the log), read-aloud player UI.
  - Tang widgets: pass. Placing, editing right after placing, the edit bar on screen.
  - Folder survives page removal: pass.
  - Drag in the dense 12-column grid: pass.
- Still a11y gaps: the Widget Gang picker has no TalkBack nodes; Wrangle pages mislabels a page's "home" toggle.
- Default seed layout puts icons under the wordmark on a FRESH install (not the user's layout). Check a clean install.

## Morning phone checklist (in order)
1. Back up the files, then install `launcher-2cc87ed.apk`. Desktop testing already covered the UI, so focus on what only the phone can show.
2. Search pill: the text isn't clipped and the placeholder shows. Long-press and double-tap select. Copy and paste.
3. Reader: Aa overlays the article. Try the fonts, including OpenDyslexic spacing. Check the byline and inline images.
4. Read this thang: play, pause, the notification, headphone unplug, and follow-scroll.
5. Widgets: no drift, editable right after placing. A folder survives removing a page. Drag in the dense 12-column grid.
6. Feed: HN cards get photos, Clear the gang header, the calendar picker hint.
7. Drawer smoothness before and after (`docs/perf/jank-notes.md`).
8. Restore the files.

## Still needs the phone
- Real widgets and the IME/keyboard.
- The calendar account types (Samsung LOCAL vs `com.osp.app.signin`).
- Drawer smoothness before and after (`docs/perf/jank-notes.md`).
- 120 Hz frame pacing.
- The Clear-the-gang header (its tests are Android-only).
- A final pass of everything above.
