# Calendars: the whole gang (design)

Status: implemented on `claude/calendars-60a972` (2026-11-28). Supplies the calendar
source for ROADMAP Phase 9 "The Lowdown: your day, ranked".

## Goal

Tang reads events from several calendars at once (Proton, Google, Microsoft, iCloud,
Fastmail, Nextcloud and other CalDAV servers, Samsung, any ICS feed), merges them into
one de-duplicated day, and hands that day to the Lowdown. Nothing leaves the phone
except the ICS download itself.

## Provider matrix

| Provider | How Tang connects | Tang stores | Notes / copy |
|---|---|---|---|
| Google | **Device** (`CalendarContract`, Google account sync) | calendar id + toggle | Already on the phone. Add the account in Android Settings. |
| Outlook / Exchange / Microsoft 365 | **Device** (Outlook app or Exchange account sync adapter) | id + toggle | Outlook for Android syncs into the system calendar ("Sync calendars" in Outlook settings). |
| Samsung | **Device** (Samsung account sync) | id + toggle | Samsung Calendar writes to `CalendarContract`. |
| iCloud | **Device via DAVx⁵** (CalDAV, app password) or **ICS** (public calendar link) | id + toggle, or encrypted URL | Apple's "Public Calendar" link is read-only ICS. |
| Fastmail | **Device via DAVx⁵** or **ICS** (Settings → Calendars → Share → ICS link) | same | |
| Nextcloud / any CalDAV | **Device via DAVx⁵** or **ICS** (`?export` link) | same | |
| **Proton Calendar** | **ICS** "Share via link" URL | encrypted URL | No public API, no CalDAV, and the Proton app does not write to `CalendarContract`. The share link makes Proton decrypt the calendar for anyone with the link; the copy says so plainly. |
| Anything else (webcal://, school, sports, holidays) | **ICS** | encrypted URL | `webcal://` is rewritten to `https://`. Plain `http://` is refused. |
| **A .ics file** (a season schedule, an exported calendar, a mail attachment) | **Import** — "Import a file" in the sheet, or "Open with" / "Share to" Tang | a copy in the cache | One-time snapshot: never refreshed, no URL, nothing in the Keystore. Re-import to update. |

### Decision: no direct CalDAV in Tang

Direct CalDAV (PROPFIND/REPORT, sync tokens, ETags, Basic auth with app passwords,
per-server quirks) would be ~2k lines of HTTP/XML client plus credential storage, for
the same three providers DAVx⁵ (free, open source, on F-Droid and Play) already syncs
into `CalendarContract` with a battery-tuned sync adapter. Through DAVx⁵ those calendars
arrive on the Device path for free, alarms and the user's calendar app see them too, and
Tang never holds a password. Every one of those providers also offers a read-only ICS
link, which covers people who don't want DAVx⁵. So the only secret Tang ever stores is
an ICS URL. Revisit only if DAVx⁵ disappears.

## Sources and data model (`crates/core/src/calendar/`)

```
Source { id: String, name, colour: u32 (0xRRGGBB), enabled: bool, kind: SourceKind }
SourceKind::Device { calendar_id: i64, account: String }   // CalendarContract row
SourceKind::Ics    { provider: Provider }                  // URL lives in the Keystore box, keyed by Source.id
CalendarPrefs { sources: Vec<Source>, refresh_h: u8 }      // files/calendars.toml
```

- **Device** calendars are listed from `CalendarContract.Calendars` (id, display name,
  account, colour). New ones default to enabled; Tang keeps only the id + toggle +
  colour override, never event text. Disabled ids are passed to the existing
  `lowdownFacts` query (`CALENDAR_ID NOT IN (…)`).
- **ICS** sources: `CalendarJob` downloads to `files/calendars/<id>.ics`
  (app-private). Rust parses on a background thread into `Instance`s.

`ics::parse(text) -> Calendar { name, events: Vec<VEvent>, zones }` handles line
unfolding, escaped text, `DTSTART`/`DTEND`/`DURATION` as UTC (`Z`), floating, `TZID=`
and `VALUE=DATE`, `STATUS:CANCELLED`, `UID`, `RECURRENCE-ID` overrides, `EXDATE`, and
`RRULE` (`FREQ` DAILY/WEEKLY/MONTHLY/YEARLY, `INTERVAL`, `COUNT`, `UNTIL`, `BYDAY`
incl. `1MO`/`-1FR`, `BYMONTHDAY`, `BYMONTH`, `WKST` ignored). Anything unknown is
skipped, not failed: one bad event never hides a calendar.

**Time zones.** `TZID` resolves through `Zones`: first the feed's own `VTIMEZONE`
(STANDARD/DAYLIGHT with `TZOFFSETTO` and a yearly `RRULE`), then a host table (on
Android, `LauncherBridge.calZone(tzid, fromMs, toMs)` returns `java.time` transitions
for the window, so Windows names like "Eastern Standard Time" that Outlook feeds use
resolve via a small alias map, then `ZoneId`), then UTC with the event flagged. Floating
times use the phone's zone. All-day events stay dates, never shifted.

**Expansion.** `expand(&Calendar, window, &Zones) -> Vec<Instance>`; the window is
now − 1 day … now + 8 days; hard cap 500 instances per source and 1000 RRULE
iterations per event, so a bad `FREQ=DAILY` from 1970 can't stall.

```
Instance { source: String, uid: String, title, location: Option<String>,
           start_utc: i64, end_utc: i64, all_day: bool, colour: u32 }
```

**Merge + dedup.** `merge(per_source: Vec<(Source, Vec<Instance>)>) -> Vec<Merged>`:
1. drop disabled sources;
2. sort by start;
3. two instances are the same event when (a) same `UID` and same start, or (b) same
   normalised title (case/space/punctuation-folded) and start within ±5 min and
   duration within ±5 min. Covers "invited on Google, also in my Proton calendar";
4. the kept copy prefers a Device source (tap opens the real event), else the first
   enabled source in user order; `also_in` lists the others for the Day sheet.

Phase 9's planned cosine dedup (≥ 0.92) layers on top of (b) for smart-on phones.

### Imported files (`SourceKind::File`)

An imported `.ics` is a one-time copy. "Import a file" opens the system picker
(`ACTION_OPEN_DOCUMENT`, any type, since many file managers call `.ics` octet-stream);
"Open with" / "Share to" Tang from Files, mail or a browser goes to
`CalendarImportActivity` (no UI, `text/calendar` VIEW/SEND). Both copy the file (2 MB
cap) to `files/calendars/inbox.ics`, plus its display name in `inbox.name`, and nudge
Rust. On the next theme or resume pass, `CalendarPrefs::adopt_inbox` checks for
`BEGIN:VCALENDAR`, renames it to `file-N.ics`, and adds a File source. It is named after
`X-WR-CALNAME`, else the file name. The Calendars sheet then opens on it with "Imported.
N events in the gang now." A file byte-identical to one already imported is skipped
("Already in the gang — that exact file's imported."); an edited copy imports as new. From there it is read, merged and ranked exactly like a link
(`CalendarPrefs::cached()`); it is never fetched (`links()` excludes it). Remove deletes
Tang's copy only.

## Sync and refresh

- **Device**: no Tang sync. The account's sync adapter does it; Tang reads on home
  resume (existing `ContentObserver` + `TIME_TICK`).
- **ICS**: `CalendarJob` (JobScheduler id 6003), periodic every `refresh_h`
  (choices 3/6/12/24 h, default 6), **unmetered + battery not low**, persisted.
  No alarms, no wake locks, no exact timing: JobScheduler batches it with other work.
  Conditional GET (`ETag`/`If-None-Match`, `Last-Modified`) so unchanged feeds cost
  one tiny response. 2 MB cap per feed, 15 s timeouts.
- **Fetch-on-view**: home visible and the newest ICS file older than `refresh_h` →
  one background fetch on any network (same as weather), dropped if one is in flight.
  "Refresh now" in the sheet does the same.
- `reschedule_jobs` re-arms `CalendarJob` on every start when any ICS source exists,
  and `PackageReplaced` calls `CalendarJob.reschedule` (the existing weather pattern).
- Cost: a 6 h job on unmetered is ≤ 4 small HTTPS GETs a day per feed, mostly 304s.
  Parsing a 1 MB feed is ~10 ms on the 10a and runs only when the file changes
  (mtime check) or the day rolls over.

## UI

Entry: the lowdown's long-press menu (its ⋮) → **"Calendars…"**. All rows enter with
the sheet's stagger (`Fx::staggered(Pattern::Sheet)`) and leave the same way; sub-screens
cross-fade inside the sheet. Nothing pops.

**Calendars sheet** ("Calendars — the whole gang")
- Device section ("On this phone"): one row per calendar, colour dot, name, account;
  tap toggles in/out ("In the gang" / "Benched"). If READ_CALENDAR is missing, one row
  "Let Tang peek at your calendars" → system permission prompt.
- Linked section ("Linked by URL"): one row per ICS source with dot, name, provider
  and status ("Synced 2 h ago", "That link went bang: HTTP 404"); tap toggles; ⋮ on the
  row reveals "Refresh now" and "Kick it out" (confirm on second tap).
- "Add a calendar" row → provider picker.
- **Empty state** (no device calendars and no links): a calendar glyph bobbing
  gently on a loop (`with_animation`, eased, reduce motion → still), "No calendars in the
  gang yet. Add one and get this thang hangin'."
- Refresh choice row ("Refresh links: every 6 h on Wi-Fi").
- Privacy row: "Your calendars stay on this phone. Links are locked in the Keystore — no
  cloud thang."

**Provider sheet** (one per provider, same layout): steps in -ang copy.
- Device providers (Google, Microsoft, Samsung): "Already on your phone? Then it's
  already in the gang." + "Open account settings" + the Device list filtered to that
  account type.
- iCloud / Fastmail / Nextcloud: two paths, "Full sync with DAVx⁵ (recommended)" (opens
  its Play/F-Droid page) and "Paste a read-only link".
- Proton: "Proton keeps your calendar end-to-end encrypted, so there's no direct hookup.
  In Proton Calendar → Settings → Calendars → Share via link → Full view, copy the link
  and paste it here. Heads up: anyone with that link can read the calendar. Tang locks it
  in the Keystore and never shares it."
- URL field (paste/keyboard), Name field (defaults to the feed's `X-WR-CALNAME`),
  "Hook it up" validates by fetching once and parsing; on success the source appears
  with its event count ("12 thangs in the next week").

## Privacy and security

- Everything parses and merges on the phone. The only network calls are the ICS GETs to
  the URLs the user pasted. No analytics, no event text in any log (`LowdownLog` (lowdown log) gets
  `cal-fetch-ok`/`cal-fetch-fail` + HTTP code only).
- ICS URLs embed a secret (Proton's link is the decryption capability). They are stored
  AES-256-GCM encrypted in SharedPreferences `calendars`, under a non-exportable Android
  Keystore key (`tang-calendars`, `PURPOSE_ENCRYPT|DECRYPT`, GCM, no padding). Rust never
  persists them; `calendars.toml` holds only ids, names, colours, toggles.
- Removing a source deletes its ciphertext, its `.ics` file and its prefs row. Turning the
  last link off cancels the job.
- No new permissions beyond INTERNET and READ_CALENDAR (both already declared).
- Never auto-backup: `calendars/`, `calendars.toml` follow the app's existing
  `allowBackup` setting; the Keystore key is device-bound, so a restored backup simply
  asks for links again.

## One surface: the lowdown

The "The Lowdown" strip (Phase 6) and "The Lowdown" (Phase 9) are **one surface**; the
lowdown is the lowdown renamed. A separate branch renames the internals (`lowdown.rs` →
`lowdown.rs`, `TANG_LOWDOWN` → `TANG_LOWDOWN`, JNI `lowdownFacts`/`lowdownWatch`/`lowdownOpen`
→ `lowdown*`). This work calls it "lowdown" everywhere new and keeps its edits to the
existing lowdown files to a few lines so that rename merges cleanly:

- `tang_core::lowdown::Event` gains `colour: Option<u32>`; the Java facts query appends
  `CALENDAR_COLOR` as a 7th `event` field and the parser reads it.
- `lowdownFacts` excludes benched device calendars (`CALENDAR_ID NOT IN …`, set via
  `calSetHidden`); `lowdownOpen(1, id ≤ 0)` falls back to the day view for ICS events.
- `refresh_lowdown` (app) merges: device next event vs `calendar::next_event` over the
  background-merged ICS day, via `calendar::pick_next` (same event → device copy).

What the lowdown shows now: the **next upcoming event merged across every enabled
calendar** (device + links), its calendar glyph drawn in the **source calendar's colour**.
Event text already rolls on change (C19, sequenced); the colour rides a sibling roll (site
82), so the old colour fades out and the new one fades in: no pops.

Places that still treat them as separate (for the rename branch / Phase 9 owner):
- ROADMAP Phase 9 speaks of "lowdown" (`lowdown.rs` → `lowdown/` module, `lowdownFacts`,
  `lowdown-log.csv`, `lowdown.db`, "Lowdown settings → Lowdown smarts") as if the Lowdown were
  a layer on top of the lowdown; it should read as one surface named lowdown.
- Phase 9's "UI" item names `crates/app/src/tang_widgets.rs` + "lowdown render in ui.rs"
  separately; both draw the same lowdown.
- Code: `lowdown_menu`, `lowdown_view*`, `refresh_lowdown`, `LowdownLog.java`,
  `scripts/lowdown-battery.sh`, `tang_core::lowdown` — all one surface, left for the
  rename branch. The menu header already reads "The Lowdown".

## How it plugs into Phase 9

Phase 9 widens `Facts.event` to `Facts.day: Vec<Event>` and asks for per-calendar
include toggles. This work supplies:

- `calendar::merge` output as the day source; today `next_event(&merged, now)` feeds the
  single `Facts.event` (earlier of the device event and the ICS one), so linked calendars
  already show on the lowdown.
- The per-calendar toggles Phase 9 lists under "Data", for both Device and ICS sources.
- Dedup "same event in two calendars → counted once" at the title/time level, before the
  smart cosine dedup.
- `Instance.source` + `uid` + start become Phase 9's `DocKey::Event` (ICS events use the source
  id string and the UID).
- ICS events tap through to the calendar app's day view (no CalendarContract row to open).
