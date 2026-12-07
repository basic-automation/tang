# Settings, backup and safe mode

Open settings from the long-press menu on home, or jump straight to a section
with `>settings ‹section›`. The settings screen has its own search.

| Section | Rows |
|---|---|
| Home screen | Grid columns · App labels on home · Add new apps to home screen · Allow home screen rotation |
| Dock | Icons per row · Rows |
| Gestures & feedback | Haptics · Swipe up to open the app drawer · Swipe down for notifications · Notification dots (needs notification access) |
| Drawer & search | App labels in drawer and folders · A–Z rail in drawer · Contacts in the command bar · Web suggestions in the command bar · Search-first |
| Look & theme | Theme · Dark mode · Wallpaper · Icon style · Icon shape |
| Workspaces | Edit workspaces · Feed pages |
| The Lowdown | Calendars · Weather in the Lowdown |
| Default home & backup | Set Tang as default home · Export settings · Import settings |
| Hidden apps | The unhide list |

Feed settings live on each Feed page. See [Feed](feed.md).

## Export

**Export settings** writes one TOML file, `tang-config.toml` (format version
1). It contains:

- your `config.toml`, as it is
- your feeds: sources, tags, lists and mutes
- which theme each workspace uses
- the colours of every theme you've imported

**It does not carry**:
- your home layout and pins
- downloaded articles
- each Feed page's settings
- per-workspace looks

## Import

**Import settings** checks the file first, then shows a preview titled "Hang
these on?" listing every change. For example:

```
Setting grid_columns: 5 → 6
Setting search.t9: (new)
Feeds: +4 −1 (37 total)
Workspace Work: theme stone → steel
Theme dunes: added
```

- **Nothing changes until you confirm.**
- **Skipped**: a workspace that doesn't exist on this phone.
- **Nothing to change**: "Same old thang, nothin' to change".
- **A broken file**: "That file's a dud, dang".
- **A file from a newer Tang**: refused.

## Safe mode

If Tang crashes three times within three minutes, it switches to safe mode: a
plain, high-contrast app list. A start counts as stable once it has run for 30
seconds.

Safe mode has three buttons:
- **Search apps**
- **Try again**
- **Report**: shares a plain-text crash report that you can read before
  sending it anywhere.
