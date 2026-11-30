# Morning build — status (updated 2026-11-30 00:10)

Branch `morning`, worktree `~/Projects/tang-worktrees/morning` (on the SSD).
APKs: `/mnt/deepmem/Development/launcher/tang-backups/morning-apk/launcher-<sha>.apk`. The newest file is the one to install.

## Install this: `launcher-812905b.apk`
Everything is merged, and every check passes on the final commit:
- `cargo ndk check --release`: pass.
- `cargo test --workspace`: pass. The commit after the APK only fixes test initialisers, so the app code is identical.
- `check-pops`: 0 new.
- APK built.

Older APKs in the same folder: `bcbb016` (baseline), `2dc6891` (+ bylines, open-fuzz fixes), `75b74d3` (+ four test-all fixes).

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
- Desktop runner: not ready yet (session `desktop-dev`), so there are no desktop results yet.

## Morning phone checklist (in order)
1. Back up the files, then install `launcher-812905b.apk`.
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
