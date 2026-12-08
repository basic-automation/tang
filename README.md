<p align="center">
  <img src="docs/brand/tang-wordmark.svg" alt="Tang" width="360" height="127">
</p>

<p align="center"><strong>A loud, retro home screen for Android.</strong><br>
No ads, no trackers, no account. Dang, don't be a Wang: slap an app on this thang.</p>

---

Tang replaces the screen you see every time you unlock your phone. It keeps
your apps where your thumb expects them, finds anything you type in a couple
of letters, and dresses the whole thing in colours pulled from your wallpaper.
It's free, it's open source, and it never phones home.

<p align="center">
  <img src="docs/screenshots/framed/home-tang.webp" alt="Tang's home screen in its default theme: the Tang wordmark, the date and weather, a row of apps and the command bar over a lemon wallpaper" width="200" height="426">
  <img src="docs/screenshots/framed/search.webp" alt="Typing wifi into the command bar finds Android's Wi-Fi settings pages" width="200" height="426">
  <img src="docs/screenshots/framed/home-stone.webp" alt="The same home screen in the Stone theme, with marble wallpaper and bevelled icons" width="200" height="426">
  <img src="docs/screenshots/framed/command-theme.webp" alt="Typing >theme stone in the command bar to switch themes" width="200" height="426">
</p>

## Highlights

### 🔎 Type a few letters, get the thang
The command bar on your home screen finds apps, app shortcuts, call
recordings and over a hundred Android settings pages, and it shrugs off
typos. "orma" finds Organic Maps. Prefer a phone keypad? Flip it to T9 and dial
your way to an app.

### 🎨 Your wallpaper picks the colours
Tang builds a full colour scheme from your wallpaper, and every bit of text
stays easy to read. Or start from one of five hand-made looks (Stone, Wood,
Steel, Craft and Tang), each with its own backgrounds, icon style and icon
shape. Bring in your own themes too.

### 🗂️ Workspaces for every part of your day
Keep separate home setups for work, weekends or anything else, each with its
own pages, apps and look. One tap on the chip bar switches between them.

### 📰 A news feed that's actually yours
Add any website's RSS feed, or pick from curated lists, and read it on its own
page in a clean, distraction-free reader. Tang ranks articles on your phone,
not on someone's server. It can even read them aloud to you, offline.

### ☀️ The Lowdown
One small widget with the date, your next event, your next alarm, the
weather and your battery, so a glance tells you what's coming.

### 📞 Call recordings, tidied up
Browse, play, search and take notes on your call recordings, and clear out the
old ones in a couple of taps. Works best on GrapheneOS (see below).

### 🧰 Everything you'd expect from a home screen
A grid and a dock, folders, widgets, drag and drop, and as many pages as you
like. Hide apps, use an icon pack, and back up all your settings to one file.

## Privacy, plainly

Tang has no analytics, no crash reporting and no ads. It goes online only for
things you turn on yourself: the feeds you follow, the weather (off until you
ask for it), calendar links you add, and optional downloads like the
read-aloud voices. Web suggestions in search are **off** by default, and Tang
explains exactly what they send before you can switch them on.

Your contacts, recordings, calendars and reading habits stay on your phone.
Tang asks for a permission only when you press a button that needs it, never
on start-up.

## Getting started

1. Install Tang (Android 12 or newer).
2. Open it and choose **Set Tang as default home** in Tang's settings, or go
   to **Settings › Apps › Default apps › Home app** on your phone.
3. Long-press an empty spot on the home screen to add pages, widgets and
   workspaces, or to change the look.

Want to go further? The [Tang guide](docs/guide/README.md) covers every
command, gesture and setting.

## Extra features on GrapheneOS

Tang runs on any Android 12+ phone. If you use
[GrapheneOS](https://grapheneos.org), you get a little more:

- **Call recordings** are ready to go, built on GrapheneOS's own call
  recorder. (On other phones they show up once Tang finds recordings you've
  given it access to.)
- **GrapheneOS settings** like exploit protection, auto reboot, Sensors and
  Network permissions and Storage Scopes are all searchable from the command
  bar.
- Tang never needs Google Play services.

## For tinkerers

Tang is written in Rust from top to bottom. To build it yourself:

```sh
scripts/run.sh                 # build, sign with a debug key, install and launch on a connected phone
scripts/desktop.sh             # run the real interface in a phone-sized window on your computer
cargo test --workspace --exclude spike
```

No Gradle required. See [docs/dev/](docs/dev/) for the toolchain and
[docs/release.md](docs/release.md) for release builds.

## License

Tang is dual-licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Unless you say otherwise, any contribution you submit is
dual-licensed the same way. Vendored GPUI (`vendor/`) is used under its
Apache-2.0 option, bundled fonts are under the SIL Open Font License, and a
few dependencies are MPL-2.0 (file-level copyleft).
