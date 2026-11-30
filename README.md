# Tang

A loud, retro home screen for Android, built for GrapheneOS. Rust and GPUI
end to end, no Play Services, no trackers, no account. Dang, don't be a
Wang: slap an app on this thang.

| Wallpaper (auto) | Retro Stripe | Outrun | Nord | Gruvbox | Catppuccin Latte |
|---|---|---|---|---|---|
| ![](docs/screenshots/home-wallpaper.png) | ![](docs/screenshots/home-retro-stripe.png) | ![](docs/screenshots/home-outrun.png) | ![](docs/screenshots/home-nord.png) | ![](docs/screenshots/home-gruvbox.png) | ![](docs/screenshots/home-catppuccin-latte.png) |

## What it does

- **Pixel-style home.** A grid with a dock, folders, widgets, drag and drop
  that behaves like Launcher3, and pages per workspace.
- **Search that finds things.** Fuzzy and T9 matching over apps, shortcuts,
  Android and GrapheneOS settings pages, call recordings and, if you turn it
  on, contacts. Type `>` (or `#` on the keypad) for commands: `>theme`,
  `>ws`, `>settings dock`, `>cols`.
- **Themes from your wallpaper.** OKLCH palettes generated from the wallpaper
  (Display-P3 aware), plus bundled and imported Omarchy theme bundles. Every
  text colour is held to WCAG AA.
- **Workspaces.** Several home setups with their own pages, pins and look,
  one swipe of the chip bar apart.
- **The Lowdown.** Date, next event, alarm, charging and weather in one
  widget.
- **Feed.** An RSS and Atom reader on its own page, ranked on the phone,
  with a clean reader and offline read-aloud. Each Feed page keeps its own
  settings.
- **Call recordings** (GrapheneOS). Browse, play, note and clean up the
  Phone app's recordings.
- **One settings screen.** Search across everything Tang owns. Export it all
  to one file and import it back with a preview of what changes.

## GrapheneOS notes

- Make Tang the home app in **Settings › Apps › Default apps › Home app**, or
  from Tang's own settings ("Crown Tang…"). That asks Android for the
  `ROLE_HOME` role; Tang never takes it silently.
- An unprivileged launcher can't do everything the system one does. Tang
  can't freeze, pause or hide apps system-wide ("Hide" only hides them in
  Tang). It can't show recents or the system's own app suggestions. It can't
  grant or revoke permissions: the Permissions tab shows them and opens App
  info. Some Settings screens refuse third-party callers, so Tang opens their
  nearest parent page instead.
- Private Space and work profiles are supported: a locked Private Space is
  hidden from search and the drawer.
- Sandboxed Google Play isn't needed. Apps that do need Play are tagged in
  search when Play isn't installed.

## Privacy

Tang has no analytics, no crash reporting and no ads. It talks to the
network only for things you set up:

- **Feeds you subscribe to.** Their items, article pages and images.
  Discover lists come from GitHub (raw.githubusercontent.com,
  api.github.com), and only while you browse them.
- **Weather, opt-in.** Open-Meteo forecast and place lookup (no key, no
  account).
- **Calendar links you add.** ICS URLs, stored in the Android Keystore.
- **Web suggestions, opt-in, off by default.** If you turn on "Web
  suggestangs", Tang first shows a plain-language sheet. What you type in the
  home search (3+ letters, never keypad digits or commands) then goes to
  DuckDuckGo's autocomplete, along with your IP address. Turn it off and it
  stops at once.
- **Model downloads, opt-in.** The smart-topics model and read-aloud voices
  come from this project's GitHub releases. Everything they do runs on the
  phone.

Contacts, call recordings, calendars, app usage and reading habits never
leave the phone, and with web suggestions off neither does anything you type. "Search the web" opens your browser and doesn't send anything
itself.

## Permissions

| Permission | Why |
|---|---|
| `QUERY_ALL_PACKAGES` | A launcher has to list every app |
| `REQUEST_DELETE_PACKAGES` | "Uninstall" opens Android's own confirm dialog |
| `EXPAND_STATUS_BAR` | Swipe down on home opens the notification shade |
| `SET_WALLPAPER` | Set the system wallpaper when you pick a theme's background |
| `ACCESS_HIDDEN_PROFILES` | Show and lock Private Space apps |
| `READ_CALENDAR` | Next event in the Lowdown (asked once, on first use) |
| `INTERNET`, `ACCESS_NETWORK_STATE` | Feeds, weather, calendar links, model downloads; heavy refreshes wait for unmetered networks |
| `RECEIVE_BOOT_COMPLETED` | Re-schedule feed, weather and calendar refresh jobs after a reboot |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK` | Read-aloud keeps playing with the screen off |
| `READ_MEDIA_AUDIO` (`READ_EXTERNAL_STORAGE` ≤ Android 12) | Call recordings, only if you choose "Allow all audio" instead of a folder grant |
| `READ_CONTACTS` | Names on call recordings, and contacts in search. Asked only when you turn either on |
| `READ_CALL_LOG` | Incoming/outgoing arrows on call recordings, only if you turn it on |

Every runtime permission is asked from a button you press, never at start-up.

## Building

```sh
scripts/run.sh                 # build, sign (debug key), install, launch on a connected phone
scripts/run.sh --release-apk   # signed release APK, see docs/release.md
scripts/desktop.sh             # the real UI in a phone-sized desktop window
cargo test --workspace --exclude spike
```

No Gradle: `scripts/run.sh` drives `cargo ndk`, `aapt2`, `d8` and `apksigner`
directly. See `docs/dev/` for the toolchain and `ROADMAP.md` for what's next.

## License

Tang is dual-licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Unless you say otherwise, any contribution you submit is
dual-licensed the same way. Vendored GPUI (`vendor/`) is used under its
Apache-2.0 option; a few dependencies are MPL-2.0 (file-level copyleft).
