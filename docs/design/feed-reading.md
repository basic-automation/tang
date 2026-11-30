# Feed reading — fonts and reading themes (design, 2026-11-29)

User ask: several fonts for the feed, an independent reading-optimised theme
selector for the reader, and a dyslexia-friendly font. (The image-over-rounded-
corners card bug from the same request is card layout, owned by the
`feed-photo-cards` branch; it is out of scope here.)

## How text works today

- `crates/app/src/ui.rs` `launch()` registers three bundled OFL faces with
  `cx.text_system().add_fonts(...)` via `include_bytes!`: Shrikhand (H1),
  Righteous (H2–H4), DM Mono Regular (P/Details/Label). Licences sit beside
  them in `crates/app/assets/fonts/OFL-*.txt`.
- `tang_ui::Type` (`crates/ui/src/text.rs`) maps each ramp style to a fixed
  size, family and weight (all 400). `tang_ui::font_scale()` follows the
  Android font scale; card heights (`hero_h_at`, `compact_h_at`) already grow
  with it.
- The reader (`feed_reader_view` in `crates/app/src/feed_view.rs`) draws the
  title with `rt(Type::H2, …)`, meta with `dm(Type::Details, …)`, paragraphs as
  `StyledText` with `.ty(Type::P)` and a hard-coded `line_height(px(21.0))`,
  and code in `dm(Type::Details)`. Every colour comes from the wallpaper
  `Theme` (`t.text()`, `t.text_dim()`, `t.accent()`, `popup::muted(t)`).
- Body text is DM Mono 12 dp: a monospace face at a small size. That suits
  launcher chrome, but it reads slowly in long-form text. This is the main
  thing to fix.

## Fonts

| Choice (pref value) | Face | Licence / upstream | Why |
|---|---|---|---|
| `tang` (default) | DM Mono (already bundled) | OFL, already bundled | Keeps today's look for people who like it. |
| `serif` | **Literata** Regular + Bold | OFL, github.com/googlefonts/literata | Built for e-reading (Google Play Books). Its sturdy serifs hold up at small sizes on OLED. Preferred over Source Serif 4, whose optical sizes only pay off as a variable font, and we ship static subsets. |
| `sans` | **Inter** Regular + Bold | OFL, github.com/rsms/inter | Neutral and highly legible screen sans with wide script coverage. |
| `hyperlegible` | **Atkinson Hyperlegible Next** Regular + Bold | OFL, github.com/googlefonts/atkinson-hyperlegible-next | Braille Institute design for low vision. Distinct letterforms (b/d/p/q, I/l/1, 0/O) help many dyslexic readers too, and it looks like a normal font. |
| `dyslexic` | **OpenDyslexic** Regular + Bold | OFL, github.com/antijingoist/opendyslexic | Weighted bottoms. Evidence that it beats ordinary fonts is weak, but it is the face dyslexic users ask for by name, so we offer it alongside Atkinson. |

We offer both dyslexia options. Atkinson is listed first because it has
better evidence and looks calmer, but the choice is the user's.

Packaging rules:
- Get static TTFs from each upstream release. Subset them with `pyftsubset`
  to Latin + Latin-Extended + General Punctuation + common symbols (`U+0000-024F,
  U+2000-206F, U+20AC, U+2122, U+2190-2193`). Keep `kern`, `liga` and `calt`.
  Ship no hinting and no WOFF.
- Ship Regular and Bold only: 8 new files, about 25–60 KB each after
  subsetting, so roughly 0.4 MB total. Record the sizes in
  `assets/fonts/README.md` with the upstream tag and the subset command.
  Commit `OFL-<Face>.txt` for each family.
- Register the faces lazily: call `add_fonts` the first time the feed page
  or reader renders with a non-`tang` font, not at launch. Cold start stays
  unchanged. GPUI shapes a new family once, and after that it is cached.
- If a non-Latin article falls back to the system face, that is fine (the
  same as today).

### Surfaces

| Surface | Uses reading font | Uses reading theme |
|---|---|---|
| Reader title, meta line, paragraphs, bullets, quotes | yes (title Bold) | yes |
| Reader code blocks | no, stays DM Mono | yes (bg = theme `code`) |
| Feed card title + snippet | yes | **no**, cards stay wallpaper-themed |
| Reader top bar (back, feed name, "Open in Vanadium") | no | yes (so the page reads as one surface) |
| Feed header, sheets, settings, launcher chrome | no (Tang ramp) | no |

Mechanism: add `tang_ui::ReadFont` (enum) with `family(bold) -> &str`, plus a
helper `read_text(font, size, weight)` used by the reader and by the
card title/snippet call sites. The card change is a one-line family swap
inside existing `dm`/`rt` calls, and it must not change card geometry. Measure
the cards with `measure` using the chosen face so virtualised heights stay
exact. Coordinate with `feed-photo-cards` and land after it, or rebase onto it.

## Reading themes

Default: **Follow wallpaper**, which is today's behaviour. The other themes
are an explicit override that applies only inside the reader. App chrome
always follows the wallpaper (house rule). A reading theme is a preset of
fixed values (`bg`, `text`, `dim`, `accent`/link, `code`, `rule`), so it does
not track the wallpaper.

Contrast is WCAG 2 relative luminance, computed 2026-11-29:

| Theme | bg | text | dim | body contrast | dim contrast |
|---|---|---|---|---|---|
| Follow wallpaper | `t.*` | `t.text()` | `t.text_dim()` | wallpaper-derived theme; text is held ≥ 7:1 on the reader bg by darkening/lightening the reader backdrop, see below | ≥ 4.5:1 |
| Paper | `#FBFAF7` | `#1F1E1C` | `#5C5850` | **15.96:1** | 6.78:1 |
| Sepia | `#F4ECD8` | `#3B2F20` | `#6B5A42` | **11.05:1** | 5.63:1 |
| Dusk | `#2B2A33` | `#E6E1D6` | `#B3ADA0` | **10.87:1** | 6.35:1 |
| Night (OLED) | `#000000` | `#C9C5BC` | `#8F8A80` | **12.20:1** | 6.12:1 |

Night uses off-white text, not pure white, to cut halation on OLED.
Link/accent colours per theme are chosen at implementation time, at ≥ 4.5:1
on bg and underlined (as today). A host unit test (`reading_themes_contrast`)
asserts body ≥ 7:1, dim ≥ 4.5:1 and link ≥ 4.5:1 for every preset. For
Follow wallpaper, the reader gets a solid backdrop (as the feed page already
does). The test checks a sample of wallpaper themes against it, and the
reader nudges the backdrop's lightness until text clears 7:1.

The theme change cross-fades (bg and text colours lerp over ~180 ms on the
motion clock). Nothing pops.

## Size, line height, width (cheap, in scope)

- **Size**: 5 steps, 14/16/18/20/22 dp. Default 16. This replaces the
  hard-coded 12 dp, because DM Mono's 12 is too small for prose. The step is
  multiplied by `font_scale()`.
- **Line height**: Compact 1.35 / Normal 1.5 (default) / Airy 1.7, as a
  multiplier on size. This replaces `px(21.0)`.
- **Width**: Narrow 32 dp side margin / Normal `SIDE+4` (default) / Wide
  `SIDE`. On a phone this is a margin choice, not a measure cap.
- Paragraph gap = 0.75 × line height.

All of these live in the reader paint path only. Changing a value
re-lays out the reader text. Scroll position is kept by anchoring to the
first visible block index, so the page does not jump.

## Prefs

Add the fields to `feed::prefs::Prefs` (`#[serde(default)]`, so old JSON
loads unchanged):

```rust
pub reading: Reading,   // #[serde(default)]

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Reading {
    pub font: ReadFont,         // Tang | Serif | Sans | Hyperlegible | Dyslexic; default Tang
    pub cards_use_font: bool,   // default true
    pub theme: ReadTheme,       // Wallpaper | Paper | Sepia | Dusk | Night; default Wallpaper
    pub size: u8,               // step 0..=4, default 1 (16 dp)
    pub leading: Leading,       // Compact | Normal | Airy; default Normal
    pub width: Width,           // Narrow | Normal | Wide; default Normal
}
```

Unknown enum strings deserialise to the default (`#[serde(other)]` on a
`Default`-variant), so a downgrade never drops the whole prefs blob.

These are config. `reset_learning` keeps them: add a `reading | config | kept`
row to the audit table and extend `reset_learning_keeps_config`. `start_over`
wipes the store, so they return to defaults; the existing
`start_over_matches_a_fresh_store` test covers that, so add an assertion for it.

## Settings UI

1. **Reader "Aa" sheet.** An `Aa` button in the reader top bar, between the
   feed name and "Open in Vanadium", with a 48 dp target and its own a11y id
   `feed-reader-aa`. It opens a bottom sheet over the reader using the
   existing feed sheet slide/fade. The reader stays visible above the sheet
   and updates live as values change: that is the preview.
   Contents:
   - Theme swatches: 5 round chips filled with the theme bg and an "Aa" in
     its text colour. The selected chip gets a ring.
   - Font list: each row is set in its own face.
   - Size: − / + stepper with the current step shown.
   - Line height and width: 3-way segmented controls.
   - "Card fonts too" toggle.
2. **Feed settings row.** "Reading" in `feed_sheet_settings` opens the same
   sheet content as a nested sheet (same component). The preview there is a
   short sample paragraph drawn with the live settings, because no article
   is open.

The sheets themselves stay in Tang chrome (wallpaper theme). Only the reader
and the sample preview take the reading theme.

### Copy (-ang voice)

| Where | Text |
|---|---|
| Settings row | "Reading — make the words go bang" |
| Sheet title | "Read your way, gang" |
| Theme header | "Page tang" |
| Themes | "Wallpaper twang" · "Paper hang" · "Sepia slang" · "Dusk gang" · "Night fang" |
| Font header | "Letter gang" |
| Fonts | "Tang mono" · "Serif swang" · "Sans sprang" · "Hyperlegible, clear as a clang" · "OpenDyslexic, no letter wrang" |
| Size | "Size — bigger bang" |
| Line height | "Breathing room: snug / sprang / airy-fang" |
| Width | "Margins: slim / mid / wide-swang" |
| Card toggle | "Cards get the font, same gang" |
| Sample text | "The quick feed went bang; the lazy reader sprang." |

## Performance (120 Hz)

- Faces load once and lazily. No `add_fonts` call runs per frame.
- Theme colours are a `match` on a `Copy` enum, with no allocation.
- A cross-fade only changes paint colours, never layout. A size, leading or
  width change does one re-layout, while the sheet is idle.
- Card measuring uses the chosen face once per item, cached the same way as
  today's heights.
- Trace the reader scroll with each font on the device (Phase 8 regression
  row: "reader scroll, each reading font, 0 dropped frames").

## Checks

- Host: `reading_themes_contrast`, prefs serde round-trip plus loading an
  old blob, `reset_learning_keeps_config` (reading kept), start_over → defaults,
  and every `ReadFont` family registers and measures non-zero.
- `bash scripts/check-pops.sh` stays clean (the Aa sheet and the theme swap
  both animate).
- `cargo ndk -t arm64-v8a -P 31 check -p launcher`.
- Record the APK size delta in the PR, budget ≤ 0.5 MB.
