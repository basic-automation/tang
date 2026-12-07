# Install, permissions and building

## Requirements

- Android 12 or newer.
- No Google Play services.
- If an app you're searching for needs Play and Play isn't installed, its
  search result says so.

## Making Tang your home screen

Use either:
- Tang's **Default home & backup › Set Tang as default home**
- **Settings › Apps › Default apps › Home app**

Either way, Android asks you to confirm. Tang never takes the home role
silently.

## What a home screen app can't do

Android keeps some powers for the built-in home screen. Tang can't:

- **Freeze, pause or hide apps system-wide**: Tang's "Hide" only hides them
  in Tang.
- **Show recent apps, or the system's own app suggestions.**
- **Grant or revoke permissions**: the Permissions tab shows them and opens
  App info.
- **Open some Settings screens directly**: a few refuse outside apps, so
  Tang opens their nearest parent page.

Private Space and work profiles are supported.

## Permissions

| Permission | Why |
|---|---|
| `QUERY_ALL_PACKAGES` | A home screen has to list every app |
| `REQUEST_DELETE_PACKAGES` | "Uninstall" opens Android's own confirm dialog |
| `EXPAND_STATUS_BAR` | Swipe down on home opens the notification shade |
| `SET_WALLPAPER` | Set the system wallpaper when you pick a theme's background |
| `ACCESS_HIDDEN_PROFILES` | Show and lock Private Space apps |
| `READ_CALENDAR` | Next event in the Lowdown (asked once, on first use) |
| `INTERNET`, `ACCESS_NETWORK_STATE` | Feeds, weather, calendar links and downloads; heavy refreshes wait for unmetered networks |
| `RECEIVE_BOOT_COMPLETED` | Re-schedule feed, weather and calendar refreshes after a reboot |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK` | Read aloud keeps playing with the screen off |
| `READ_MEDIA_AUDIO` (`READ_EXTERNAL_STORAGE` on Android 12) | Call recordings, only if you choose "Allow all audio" |
| `READ_CONTACTS` | Names on recordings and contacts in search, only when you turn either on |
| `READ_CALL_LOG` | Call direction on recordings, only when you turn it on |

Every runtime permission is requested from a button you press, never at
start-up.

## Network, in full

Tang goes online only for:

- **Feeds you add**: their items, article pages and images.
- **Curated lists**: from GitHub, and only while you browse them.
- **Weather**: Open-Meteo forecast and place lookup, only once turned on.
- **Calendar links you add.**
- **Web suggestions**: DuckDuckGo, off by default.
- **Optional downloads**: the read-aloud voice and the smart-topics model,
  from GitHub releases.

Nothing else. There's no analytics, crash reporting or ads.

## Building from source

```sh
scripts/run.sh                 # build, sign with a debug key, install and launch on a connected phone
scripts/run.sh --release-apk   # signed release APK (see docs/release.md)
scripts/desktop.sh             # the real interface in a phone-sized desktop window
cargo test --workspace --exclude spike
```

`scripts/run.sh` drives `cargo ndk`, `aapt2`, `d8` and `apksigner` directly.
There's no Gradle.

- **Toolchain**: see [docs/dev/](../dev/).
- **Release signing**: set `TANG_KEYSTORE`, `TANG_KEY_ALIAS` and
  `TANG_KS_PASS`, plus `TANG_KEY_PASS` if your key needs it.
- **Switching from a debug build**: a release-signed APK can't install over
  a debug build. Export your settings first, because uninstalling wipes them.
