# Accessibility audit: hit areas and overlaps (Phase 8)

Automated on desktop with `scripts/desktop/a11y-audit.toml` (the
`a11y_audit` script step, `crates/desktop/src/script.rs`): every clickable
node in the TalkBack tree must be at least 48 × 48 dp, and no two clickable
nodes may partly overlap by more than 1 dp. A node fully inside another (the
search pill's keyboard key) is nesting, not an overlap: the inner one is
painted on top and explore-by-touch reaches it first.

```
scripts/desktop.sh --headless --script scripts/desktop/a11y-audit.toml
TANG_FONT_SCALE=2.0 scripts/desktop.sh --headless --script scripts/desktop/a11y-audit.toml
```

Unlabelled controls never reach the tree (`a11y::encode` drops empty
labels), so they are checked in code, not by this audit.

## Surfaces covered (2026-11-30, default 5-column layout)

| Surface | Font 1.0 | Font 2.0 |
|---|---|---|
| Home (grid, dock, pill, lowdown) | ok | ok |
| Home long-press menu | ok | ok |
| Unified settings | ok | ok |
| Drawer | ok except A–Z rail (exception 1) | same |
| Search results | ok | ok |
| App long-press popup | rows 40–44 dp, tab strip 2 dp (open item 2) | same |

## Fixed in this pass

- Home tiles stayed in the tree behind the open drawer (a hidden "Docs,
  work" node sat over Aegis). The settled drawer now paints a `COVER` mark
  and `a11y_tiles` keeps only the drawer's own tiles.
- Popup action rows: every row's node carried the end slop on both sides,
  so neighbours overlapped by 8 dp. Nodes now match the hit area (slop only
  on the first and last rows).

## Exceptions

1. **A–Z rail letters are ~28 dp tall.** 27 letters share the screen
   height; the rail is a scrubber over a list TalkBack already scrolls and
   reads. Each letter's node is widened to 48 dp toward the content.
2. **User-chosen dense grids.** At 12 columns ("Cram 'em") cells are ~34 dp
   wide, so icon nodes are 26 dp. Below 40 dp cells labels hide (label
   rule); hit areas follow the user's column choice.

## Open (needs a decision)

- **Condensed 40 dp rows (decision M):** popup action rows (40–44 dp) and
  search result rows (40 dp). Either raise them to 48 dp or record M as an
  exception here. The popup's 2 dp overlap with its tab strip goes away with
  either choice (first-row slop).
- Lowdown weather segment and folder tiles measured 32 dp / 32×24 dp on the
  12-column phone backup only; fine at default columns.
