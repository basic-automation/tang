# Jank notes (120 Hz)

Device baseline (before this branch, 120 Hz, gfxinfo janky frames): app drawer 1.1 %,
sheets 2.7 %, page swipes 3.8 %. atrace is blocked on the 10a, so these notes come from
a static read of the per-frame paths in `crates/app/src`.

## Fixed here (host-verified only)

- **D1: drawer order recomputed every frame.** `drawer_entries()` ran
  `drw::entries` on every render: it filters every app, then `sort_by_cached_key`
  lowercases every label (one `String` per app) and sorts them. With ~300 apps that was
  ~300 allocations plus a sort, every frame the drawer is open. It is now memoized in
  `drawer_entries_memo`, keyed by a hash of the query, T9, and each app's id, label and
  hidden state (hidden state already includes the tab and profile). A quiet frame only
  re-hashes, with no allocation. Host bench of the old cost:
  `cargo test -p launcher-core --release drawer::tests::bench_entries -- --ignored --nocapture`.
- **D2: grid labels re-measured every frame.** `tile()` ran `lay::grid_label` with
  `measure_cx` for every app tile on every frame. That is one locked advance lookup per
  character, plus a `String` from `Type::text`, and done twice when the full name does
  not fit. On the drawer that is hundreds of tiles a frame. It is now memoized in
  `label_memo`, keyed by (label, cell width bits, font scale bits). The memo is cleared
  once it passes 4096 entries.
  Risk: a label measured before DM Mono is registered would keep its (wider) fallback
  width. Fonts are embedded and load before the first frame, so this should not happen.
  Check it on the device (labels look the same before and after).

## Needs device measurement

1. **Drawer builds every row, including the off-screen ones.** `drawer_view` builds a
   tile element (icon, canvases, long-press listener, label) for every entry, and
   GPUI lays them all out under `overflow_y_scroll`. Candidate fix: window the rows to
   the scroll viewport ± 1 screen with spacer divs (`uniform_list` is not enough, since
   rows hold section letters). Measure first.
2. **Page swipe neighbour grid.** While `page_x` is off rest, `neighbour_grid` builds
   the whole neighbouring page every frame. Measure whether swipe jank tracks the
   number of icons/widgets on the neighbour page.
3. **Sheets.** Feed thumbnails decode on the background executor (OK). The first
   paint of each `RenderImage` still uploads it to the GPU atlas on the render thread,
   so a sheet that opens over many new thumbnails can drop frames on its first frames
   only. Check whether jank sits on the first 2–3 frames after opening.
4. **`pager_state()`** allocates the page list (`Layout::pager_pages`) and is called
   about 6 times per frame through `page_kind`, `special_page_shown` and
   `page_neighbour`. The cost is small (a few `String` clones). Cache it per frame only
   if a profile shows it.

## Measurement steps (claim the phone per the phone-sharing protocol first)

```sh
PKG=<launcher package>
adb shell dumpsys gfxinfo $PKG reset
# exercise ONE path for ~30 s: e.g. open/close the drawer 20x and fling it 10x
adb shell dumpsys gfxinfo $PKG > gfx-drawer.txt
grep -E "Total frames|Janky frames|50th|90th|95th|99th" gfx-drawer.txt
```

Repeat for sheets (open/close a card sheet 20×) and page swipes (swipe across all
pages and back 10×). Use the same build for each path, and compare against the baseline
above. For frame timelines without atrace, run `adb shell dumpsys gfxinfo $PKG
framestats` and load the CSV columns. Do not force the refresh rate; read it from
`dumpsys display | grep mActiveRenderFrameRate`. For a CPU profile of the render
thread, run `simpleperf record -p $(pidof $PKG) --call-graph dwarf -f 4000 --duration 10`
while exercising the path, then `simpleperf report --sort symbol`. Look for
`drawer_view`, `tile`, `neighbour_grid` and `measure_cx`.
