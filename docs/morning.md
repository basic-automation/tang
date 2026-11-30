# Morning build — status (updated 2026-11-29 23:31)

Branch `morning`, worktree `~/Projects/tang-worktrees/morning` (on the SSD).
APKs: `/mnt/deepmem/Development/launcher/tang-backups/morning-apk/launcher-<sha>.apk`. The newest file is the one to install.

## APKs built
| APK | Contents |
|---|---|
| `launcher-bcbb016.apk` (23:19) | Baseline. See the table below. |
| `launcher-2dc6891.apk` (23:28) | Baseline, plus author bylines and the open fuzz-bug fixes. |

## What's in `2dc6891`
| Branch | What it adds |
|---|---|
| main `5ec9fb6` | Photo cards and Compact, feed discovery, the blocked-site message, the pull-right fix, and the fuzz fixes up to `9ce1770` (copy pass, reader page dots, blank screen on Back from the reader). |
| fuzz `1209ab7` | Folder data-loss fix (removing a page no longer deletes unplaced folders), edit-screen frame freeze, home menu sitting under the gesture bar, settings label wrapping, widget picker labels, lift-to-launch fix, drag in dense grids. |
| test-all `b62a335` | Reader fonts and themes, the new text editor, the widget-drift fix (verified on the phone). |
| feed-images `639fbac` | HN and aggregator preview images, inline images loaded automatically on unmetered networks. |
| fuzz-open `2ec01f6` | Feed header during Clear, the calendar picker hint, a drawer per-frame cost. |
| feed-author `801e8e4` | Author bylines. |

## Not merged yet
- **test-all fixes** (`8c12e2a`, `4a10622`, `b8593c7`/`d503252`, `d2dea6f`): OpenDyslexic spacing, long-press select, the Aa sheet over the reader, and the search pill clip. They are waiting on 2 failing `tang-ui` tests: the Tokyo Night dim contrast, and a drag on an unfocused field. Fixes are in progress.
- **read-aloud** ("Read this thang"): in review.

## Checks on `2dc6891`
- `cargo ndk check --release`: pass.
- `scripts/run.sh --no-install`: APK built.
- `cargo test --workspace`: not run yet on this merge.
- `check-pops`: not run yet on this merge.

## Desktop testing
The desktop runner (session `desktop-dev`, branch `claude/desktop-dev-44e866`) is not ready yet. No desktop results yet.

## Still needs the phone
- Real widgets and the IME/keyboard.
- The calendar account types (Samsung LOCAL vs `com.osp.app.signin`).
- Drawer smoothness before and after (`docs/perf/jank-notes.md`).
- 120 Hz frame pacing.
- The Clear-the-gang header (its tests are Android-only).
- A final pass of everything above.
