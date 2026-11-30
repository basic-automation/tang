# Reading faces (feed reader)

All SIL Open Font License 1.1. Fetched 2026-11-29 from each family's official upstream repo.
The build gzips them into the library (`crates/ui/build.rs`); the app inflates and registers a
face only the first time the reader uses it (`tang_ui::reading::Face::font_data`).

| File | Family | Upstream | Bytes |
|---|---|---|---|
| Literata-Regular.ttf / -Bold.ttf | Literata | github.com/googlefonts/literata release 3.103 (`fonts/ttf/`) | 57 384 / 60 292 |
| Inter-Regular.ttf / -Bold.ttf | Inter | github.com/rsms/inter release v4.1 (`extras/ttf/`) | 73 484 / 74 492 |
| AtkinsonHyperlegibleNext-Regular.ttf / -Bold.ttf | Atkinson Hyperlegible Next | github.com/googlefonts/atkinson-hyperlegible-next `main` (`fonts/ttf/`) | 34 844 / 35 380 |
| OpenDyslexic-Regular.ttf / -Bold.ttf | OpenDyslexic v2.001 | github.com/antijingoist/open-dyslexic `master` @ 2a0133f (`ttf/`) | 138 312 / 142 508 |

Literata, Inter and Atkinson are subset (no hinting, Latin only):

    pyftsubset IN.ttf --unicodes="U+0000-024F,U+2000-206F,U+20AC,U+2122,U+2190-2193" \
      --layout-features="kern,liga,calt" --no-hinting --desubroutinize --name-IDs='*' --output-file=OUT.ttf

Trade-off: the subset keeps Latin, Latin-1/Extended-A/B and general punctuation only. Upstream
Inter and Literata also cover Greek and Cyrillic; those were cut to hold the reading faces under
the ~0.5 MB APK budget. A Greek or Cyrillic article in Serif or Sans therefore falls back to a
system face for those letters (mixed type inside a paragraph). CJK and emoji were never in these
families and fall back exactly as they do under DM Mono. To restore Greek/Cyrillic, add
`U+0370-03FF,U+0400-04FF` to `--unicodes` (roughly +25-35 KB per file before gzip).

OpenDyslexic is shipped **unmodified**: its licence declares the Reserved Font Name
"OpenDyslexic", and the OFL forbids a modified version (a subset) from using that name.
Why v2.001 TTF and not the newer 0.91.x OTF from github.com/antijingoist/opendyslexic: that CFF
build pads every letter with 0.153 em of side bearing each side and a 0.85 em space, so it set
as "R e a d   y o u r" in every renderer (FreeType too, not just ours). The v2.001 glyf build by
the same author has ~0.07 em bearings. `reading::tests::sample_advances_are_sane_per_em` guards it.

Licences: OFL-Literata.txt, OFL-Inter.txt (upstream LICENSE.txt), OFL-AtkinsonHyperlegibleNext.txt,
OFL-OpenDyslexic.txt.
