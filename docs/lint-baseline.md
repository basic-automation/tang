# Lint baseline

Measured **2026-12-11** with `cargo 1.100.0-nightly (495c385d0 2026-09-16)`.

Per-crate warning counts under the default clippy lint set and with
`-W clippy::pedantic -W clippy::nursery` added. No source files or lint
configuration were changed — this is a pure measurement.

## Table

| Crate             | Default | Ped+Nur |
| ----------------- | ------: | ------: |
| tang-android-bridge |     13 |     434 |
| tang              |      0 |       0 |
| tang-core         |     52 |    1546 |
| tang-desktop      |     85 |    1913 |
| tang-mobile-shim  |      0 |      15 |
| tang-feed         |     39 |     673 |
| tang-motion       |      8 |     444 |
| tang-palette      |      0 |     153 |
| preview           |      3 |      23 |
| tang-radar        |     28 |     694 |
| tang-smart        |      3 |      58 |
| spike             |      2 |       2 |
| tang-theme        |      3 |     289 |
| tang-ui           |     16 |    1030 |
| **TOTAL**         | **252** | **7274** |

## Regenerating

Run `bash scripts/lint.sh` from the repository root. It runs
`cargo clippy --workspace --all-targets` twice (default and with pedantic+nursery)
and prints the table to stdout. The script requires only `cargo`, `grep`, `sed`,
`awk`, and common POSIX utilities.
