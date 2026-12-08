# Command bar and search

The pill on the home screen is the **command bar** (placeholder "Do that
thang…"). In the app drawer, the same pill becomes a plain filter ("Filter
apps…") and never runs commands.

A key at the pill's right edge switches between the text keyboard and a phone
keypad. Tang remembers which one you used last.

## Commands

Start with `>` on the text keyboard, or a leading `#` on the keypad. A bare `>`
lists every command. Prefixes autocomplete: `>th` offers `>theme ‹name›`. Enter
runs the first row that can run.

| Command | Does |
|---|---|
| `>theme ‹name›` | Switch to a theme. The argument is a substring of the theme's id. `>theme next` moves to the current theme's next background. |
| `>settings ‹page›` | Jump to a Tang settings section, then show up to 3 matching Tang setting rows, then up to 8 matching Android Settings pages. |
| `>ws ‹n or name›` | Switch workspace by position (from 1) or by the start of its name. |
| `>dock ‹n›` | Set dock icons per row (3 up to Fit). |
| `>cols ‹n›` | Set home grid columns (4 up to Fit). Out of range shows "Columns: 4–N / Out of range". |

**Section names for `>settings`:** `home`, `dock`, `gestures`, `drawer`,
`theme`, `workspaces`, `lowdown`, `system`, `hidden`.

**Aliases also work:** `grid`, `home screen`, `search`, `app drawer`, `look`,
`themes`, `icons`, `wallpaper`, `ws`, `workspace`, `glance`, `weather`,
`default`, `about`, `backup`, `hide`, `hidden apps`.

Feed settings belong to each Feed page, so there is no `feed` section.

**Commands on the keypad** match by keypad digits: `#8` is `theme`.

**Unknown commands** show "No command" with a "Search for it instead" row.

**"Fit"** is the most columns that still leave each cell about 30 dp wide:
`floor((screen width in dp − 24) / 30)`. The minimum is 4 for the grid and 3
for the dock.

## What search covers

- **Apps**, plus their shortcuts, which match as keywords of their app.
- **Android Settings pages**: about 100 built in. Pages that refuse outside
  apps open their nearest parent page instead.
- **Profile actions**: "Lock private space", "Unlock private space", "End
  session".
- **Call recordings**:
  - From 2 characters, matched on name, number or note.
  - The "Call recordings" entry itself appears from 3 characters, for prefixes
    of *call recordings* or *recorder*.
- **Contacts** (opt-in: "Contacts in the command bar"): from 2 characters, at
  most 4 rows.
- **Web suggestions** (opt-in: "Web suggestions in the command bar
  (DuckDuckGo)"):
  - Up to 3 rows.
  - Sent only for 3 or more characters, never for keypad digits or commands.
  - Your IP address goes with the request. Tang shows a sheet that explains
    this before you can turn it on.
- **"Search the web ↗"** opens your browser. Tang sends nothing itself.

## How results are ranked

- **Labels** match by word-prefix chunks, so initials work ("orma" finds
  *Organic Maps*). Words typed out of order still match, with a small penalty.
- **Typos**: from 3 characters, a fuzzy fallback catches them. The match must
  start at a word start and allows at most one gap.
- **Keywords** come from these sources:
  - alias, activity label, shortcut, tag, role, package, URL host
  - category, profile, installer, MIME type, description
  - the permissions an app requests (off by default)

  They count only from 2 characters and always rank below label hits. One
  exception: an alias that exactly equals the query beats every label.
- **Generic keywords** count only as whole words, at half weight. A keyword
  is generic when it's shared by more than 30% of your apps (and you have at
  least 10).
- **Usage** adds a boost of `12 × ln(1 + uses)`.
- **Settings pages** are weighted ×0.85, so an equally good app wins. Exact
  title matches are promoted, apps first. A setting with the same title as a
  matching app is dropped.
- **At most 12 results** are shown.
- **T9**: a query made only of digits 2–9 is read as T9, without the fuzzy
  fallback.

## Tuning search in config.toml

Everything above can be tuned in the `[search]` table:

```toml
[search]
t9 = true                   # treat all-digit queries (2–9) as keypad input
show_reason = true          # show why a result matched, e.g. "Firefox · browser"
max_results = 12
settings = true             # Android Settings pages in results
settings_weight = 0.85      # 0 turns them off
hidden = ["com.example.bloat"]

[search.weights]            # per keyword source; a label match is 1.0, 0 turns a source off
permission = 0.3
description = 0

[search.min_chars]          # characters typed before a source is consulted
mime_type = 4

[search.roles]              # replace the words a role contributes
browser = ["browser", "web", "internet", "www"]

[search.aliases]            # by package, or package/activity
"org.mozilla.firefox" = ["ff"]

[search.tags]
"org.thoughtcrime.securesms" = ["family", "work"]
```

Search-first mode ("Search-first" under **Drawer & search**) makes home open
straight into the keyboard, with a Frequent row of your top five apps. The dock
is hidden in this mode.
