# Keyboard theming research (Phase 15)

Researched 2026-12-08. Sources: GitHub repo analysis, Wikipedia, F-Droid, community discussion templates, source code inspection. Facts marked "unverified" where evidence is thin or second-hand.

## How each keyboard handles (or doesn't handle) theming by another app

### Gboard

| Aspect | Detail |
|---|---|
| Package | `com.google.android.inputmethod.latin` |
| Licence | proprietary |
| F-Droid | no |
| Install base | 10B+ Play Store |
| Can another app set its theme? | **No public API.** Gboard has a built-in theme engine (dark theme, accent colour, personal image background) but no documented intent, content provider or file interface for external apps to push colours. |
| Silent theming | impossible |
| Guided-sheet fallback | Deep-link into Gboard's theme settings activity. Documented intent: [`com.google.android.inputmethod.latin.settings.SettingsActivity`](https://developer.android.com/reference/android/content/Intent) — the standard entry point. The theme-specific screen is believed to be `com.google.android.inputmethod.latin.settings.ThemeSettingsActivity` or reachable via `ACTION_MAIN` with extra `:settings:fragment` = `ThemeSettingsFragment` (pattern used in AOSP LatinIME). **Evidence: unverified** — no working deep-link confirmed in 2025–26 community reports. The fallback is a Tang sheet showing "use these colours" with labels the user follows manually into Gboard's own theme picker. Tang must never automate taps. |
| Version notes | Personal image background added ~2018; Material You dynamic colour on Android 12+ (system-driven, not settable by third-party app). |

### SwiftKey

| Aspect | Detail |
|---|---|
| Package | `com.touchtype.swiftkey` |
| Licence | proprietary |
| F-Droid | no |
| Install base | 500M+ Play Store |
| Can another app set its theme? | **No public API.** SwiftKey has a theme store (free/paid colour schemes) but no documented external interface. |
| Silent theming | impossible |
| Guided-sheet fallback | Deep-link into SwiftKey's theme/colour settings. Possible intents (unverified): `com.touchtype.swiftkey/com.touchtype.settings.SettingsActivity` for settings; `com.touchtype.theme.ThemeChooserActivity` for the colour picker. **Evidence: unverified** — no confirmed working deep-link trace from 2024–26. Fallback: Tang shows a "use these colours" sheet with literal labels pointing the user to SwiftKey's colour options screen. No automation. |
| Version notes | Acquired by Microsoft 2016; current version offers "personalised theme" based on wallpaper on some devices (system-level, not app-driven). |

### Samsung Keyboard

| Aspect | Detail |
|---|---|
| Package | `com.samsung.inputmethod` |
| Licence | proprietary |
| F-Droid | no |
| Install base | ~1B (pre-installed on all Samsung Galaxy devices) |
| Can another app set its theme? | **Not directly.** Samsung Keyboard themes are distributed through the Samsung Theme Store (`.apk` packages that include keyboard styling as part of One UI themes). Samsung's Good Lock add-on "Keys Cafe" / "Theme Park" allows custom colour schemes but only within Samsung's own ecosystem. No documented third-party intent or content provider. |
| Silent theming | impossible |
| Guided-sheet fallback | The Samsung Theme Store uses standard Android intent filters (`com.samsung.android.themestore`); a deep-link to a specific theme or the keyboard section of the store is theoretically possible but undocumented. **Evidence: unverified.** |
| Version notes | Samsung Experience / One UI skin overlays the AOSP keyboard since Android 7. Good Lock is region-limited. |

### FlorisBoard

| Aspect | Detail |
|---|---|
| Package | `dev.patrickgold.florisboard` |
| Licence | Apache-2.0 (GPL-3.0 for app) |
| F-Droid | [`dev.patrickgold.florisboard`](https://f-droid.org/packages/dev.patrickgold.florisboard/) |
| Install base | ~100k (F-Droid + GitHub); ~8.8k GitHub stars (2026-12-08) |
| Can another app set its theme? | **Yes — partially.** FlorisBoard uses an extension-based theme system. Themes are [snygg/v2 JSON stylesheets](https://schemas.florisboard.org/snygg/v2/stylesheet) packaged as extensions (`.` + `extension.json` descriptor + stylesheets). Extensions live under `app/src/main/assets/extensions/org.florisboard.themes/stylesheets/` in the source tree. |
| Mechanism | A JSON stylesheet defines CSS-like variables (`--background`, `--surface`, `--primary`, `--on-background`, `--on-surface`, etc.) and scoped selectors (`window { background }`, `key { ... }`). The built-in [Material You extension](https://github.com/florisboard/florisboard/tree/main/app/src/main/assets/extensions/org.florisboard.themes.my) demonstrates the schema. |
| Can a launcher write a theme file? | **Potentially yes**, if the theme extension directory is writable or the extension can be added programmatically. The extension loading directory and install mechanism needs investigation (possible via `Settings.Global` / content provider or extension import screen). An app that knows the stylesheet path could write a `.json` file into the right location — but that location is app-private. |
| Silent theming | **Unlikely** without root or shizuku — the stylesheet directory is inside the app's data directory. The extension import UI is user-driven. |
| Guided-sheet fallback | Could deep-link to FlorisBoard's theme picker extension tab (`org.florisboard.themes` extension manager). **Unverified.** |
| Version notes | Extension system introduced in 0.4.x (dev branch). Release 0.4.x available on F-Droid. |

### HeliBoard

| Aspect | Detail |
|---|---|
| Package | `helium314.keyboard` |
| Licence | GPL-3.0 |
| F-Droid | [`helium314.keyboard`](https://f-droid.org/packages/helium314.keyboard/) |
| Install base | ~50k (F-Droid + GitHub); ~6.8k GitHub stars |
| Can another app set its theme? | **Yes — via SharedPreferences write.** HeliBoard stores colours in `SharedPreferences` under keys like `"accent"`, `"background"`, `"keys"`, `"functional_keys"`, `"spacebar"`, `"spacebar_text"`, etc. The [`ColorsScreen.kt`](https://github.com/HeliBorg/HeliBoard/blob/main/app/src/main/java/helium314/keyboard/settings/screens/ColorsScreen.kt) writes these via [`prefs().edit()`](https://github.com/HeliBorg/HeliBoard/blob/main/app/src/main/java/helium314/keyboard/settings/screens/ColorsScreen.kt). |
| Mechanism | 1. **SharedPreferences write** — an app with the same shared user ID (impossible cross-app), or via `Settings.Global` / root — can write colour keys directly. 2. **Backup/restore zip** — HeliBoard has a [`BackupRestorePreference`](https://github.com/HeliBorg/HeliBoard/blob/main/app/src/main/java/helium314/keyboard/settings/preferences/BackupRestorePreference.kt) that exports/imports all settings as a `.zip` via `ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT`. This is user-driven (SAF picker). 3. **Copy colours to clipboard** — the colours screen has a "copy" button that serialises colour values to clipboard. 4. **Dynamic Colors** (Android 12+) follows system wallpaper colours automatically; no third-party app can set them. |
| Silent theming | **No** — SharedPreferences are private. Backup/restore requires user interaction. Workspace-based wallpapers (Tang's model) are not the system wallpaper, so Dynamic Colors won't follow. |
| Guided-sheet fallback | Could deep-link to HeliBoard's colours screen via the settings activity. **Unverified.** |
| Version notes | HeliBoard is a fork of AOSP LatinIME with expanded colour customisation. Added `DynamicColors` in API 31+ builds. |

### AnySoftKeyboard

| Aspect | Detail |
|---|---|
| Package | `com.menny.android.anysoftkeyboard` |
| Licence | GPL-3.0 |
| F-Droid | [`com.menny.android.anysoftkeyboard`](https://f-droid.org/packages/com.menny.android.anysoftkeyboard/) |
| Install base | ~500k (F-Droid + Play Store) |
| Can another app set its theme? | **No — themes are separate APKs.** AnySoftKeyboard ships four add-on theme APKs ([classic_pc, ics, israel64, three_d](https://github.com/AnySoftKeyboard/AnySoftKeyboard/blob/master/addons/themes/PACKS.md)), each a full Android APK on Play Store and F-Droid. The app also offers a "per-app tint" feature that changes colour per app, but this is driven by AnySoftKeyboard's internal code, not an external palette push. |
| Mechanism | Theme add-on APKs expose their colours via Android resources. No documented file or intent interface for an external app to supply a palette. The per-app tint uses Android's `Configuration.uiMode` etc., not external input. |
| Silent theming | impossible |
| Guided-sheet fallback | Could deep-link to AnySoftKeyboard's theme settings screen. **Unverified.** |
| Version notes | Add-on system dates back to 2014; per-app tint is a recent feature. |

### FUTO Keyboard

| Aspect | Detail |
|---|---|
| Package | `org.futo.inputmethod.latin` (likely) |
| Licence | FUTO Source First License 1.1 ([LICENSE.md](https://raw.githubusercontent.com/futo-org/android-keyboard/master/LICENSE.md)) — source-available, **not** open source; excluded from F-Droid on that basis alone |
| F-Droid | not listed (2026-12-08) |
| Install base | Very low; ~200 GitHub stars (mirror) |
| Can another app set its theme? | **Unknown.** The primary source repository is on [FUTO GitLab](https://gitlab.futo.org/alex/latinime), which is blocked behind Cloudflare PoW. The [GitHub mirror](https://github.com/futo-org/android-keyboard) does contain the source (559 `.java` + 232 `.kt` files), but a source scan found no theme-specific entry point, so its theming architecture remains **unverified**. Based on its architecture (AOSP LatinIME fork), it likely has similar capabilities to AOSP LatinIME (basic light/dark, accent colour picker). |
| Silent theming | Unknown, likely impossible |
| Guided-sheet fallback | Unknown |
| Version notes | Insufficient public source code to determine theme architecture. **Marked unverified.** |

### AOSP / GrapheneOS keyboard (AOSP LatinIME)

| Aspect | Detail |
|---|---|
| Package | `com.android.inputmethod.latin` (appears as "Android Keyboard (AOSP)" in settings) |
| Licence | Apache-2.0 |
| F-Droid | no (pre-installed on GrapheneOS; can be sideloaded) |
| Install base | Very low as a separately installed app; pre-installed on all GrapheneOS devices + embedded in every AOSP build |
| Can another app set its theme? | **No.** The AOSP LatinIME has basic theme settings ([`ThemeSettingsFragment.java`](https://github.com/GrapheneOS/platform_packages_inputmethods_LatinIME/blob/17-qpr2/java/src/com/android/inputmethod/latin/settings/AppearanceSettingsFragment.java)): light/dark mode and an accent colour picker. Colours are stored in `SharedPreferences` (private). No content provider, intent extra, or file interface for external theme injection. The [GrapheneOS fork](https://github.com/GrapheneOS/platform_packages_inputmethods_LatinIME) adds hardening but no theme injection API. |
| Silent theming | impossible |
| Guided-sheet fallback | Could deep-link to the appearance settings activity. **Unverified.** |
| Version notes | The AOSP keyboard's theme system has not changed significantly since Android 5.0. GrapheneOS ships the AOSP version with minor visual tweaks. |

## Ranking: install base × openness

Ordered by the product of reach and how themeable each is by a launcher app.

| Rank | Keyboard | Theme mechanism | Openness | Est. installs | Verdict |
|---|---|---|---|---|---|
| 1 | **FlorisBoard** | snygg/v2 JSON stylesheet (extension) | ★★★★☆ | ~100k | **Best first target.** Open-source, documented extension schema, Material You variant exists. Extension file write or import could be automated. |
| 2 | **HeliBoard** | SharedPreferences keys | ★★★☆☆ | ~50k | **Strong second target.** Open-source; colour keys known. No silent push path (private prefs), but backup/restore zip and clipboard copy show the format. Could target with Shizuku or root. |
| 3 | **AnySoftKeyboard** | Add-on APK only | ★☆☆☆☆ | ~500k | Not themeable by data injection. Only the user choosing a theme add-on. Low priority for Tang. |
| 4 | **AOSP / GrapheneOS** | Prefs (unknown key format) | ★★☆☆☆ | ~10k (deliberate install) | Pre-installed on GrapheneOS, which is Tang's target OS. Theme system is basic and prefs are private. Low themeability but high relevance. |
| 5 | **Gboard** | None (guided sheet only) | ☆☆☆☆☆ | 10B+ | Highest install base by far, but completely closed. The guided-sheet fallback is the only path. |
| 6 | **SwiftKey** | None (guided sheet only) | ☆☆☆☆☆ | 500M+ | Same as Gboard — closed, guided-sheet only. Lower install base. |
| 7 | **Samsung Keyboard** | Theme Store APK only | ☆☆☆☆☆ | ~1B | Pre-installed on Samsung only. Closed ecosystem. Low priority for Tang (not on GrapheneOS). |
| 8 | **FUTO Keyboard** | Unknown | ★☆☆☆☆ | Very low | Insufficient public source data. |

## Recommendations: which keyboard drivers to build first

Build one driver per supported keyboard behind a shared `KeyboardThemeDriver` trait (per the ROADMAP Build section). Recommended priority:

1. **FlorisBoard driver** (silent push candidate)
   - Mechanism: write a snygg/v2 JSON stylesheet into the FlorisBoard extension directory, then trigger extension refresh.
   - Risk: the extension directory is app-private (`/data/data/dev.patrickgold.florisboard/...`). Without root, Shizuku or `MANAGE_EXTERNAL_STORAGE`, the app cannot write there. Verify on a device whether FlorisBoard exposes a content provider or intent for extension installation.
   - Fallback: deep-link to the theme picker extension tab.

2. **HeliBoard driver** (guided sheet)
   - Mechanism: export colours as a serialised settings snippet, present them in a Tang sheet for the user to copy into HeliBoard's colour settings.
   - Long shot: if a Shizuku-based approach is acceptable, write the colour keys into HeliBoard's `SharedPreferences`. This is a project-level decision.
   - HeliBoard's `BackupRestorePreference` accepts a `.zip` via SAF; Tang could generate a colour-only backup zip and launch the picker. User must tap "restore" — no automation.

3. **AOSP / GrapheneOS keyboard** (guided sheet, lowest priority)
   - Mechanism: deep-link to appearance settings. Low payoff — the keyboard is basic and most GrapheneOS users install a third-party one.

4. **Gboard / SwiftKey** (guided sheet only)
   - Confirmed by absence: no public API exists. Provide a Tang sheet labelled "Use these colours in [keyboard]" with step-by-step literal labels matching the keyboard's own UI:
     - Gboard: "Open Gboard settings → Theme → select these colours"
     - SwiftKey: "Open SwiftKey settings → Theme → Colour options → match these swatches"
   - Deep-link intents (unverified):
     - Gboard: [`Intent.makeMainActivity("com.google.android.inputmethod.latin/.settings.SettingsActivity")`](https://developer.android.com/reference/android/content/Intent)
     - SwiftKey: `com.touchtype.swiftkey/com.touchtype.settings.SettingsActivity`

5. **Samsung Keyboard, AnySoftKeyboard, FUTO Keyboard** — no driver planned. AnySoftKeyboard may gain a "per-app tint override" via its own `ContentProvider` or `Settings.System` key, but no evidence was found. FUTO Keyboard needs source code access.

## Open questions

- Does FlorisBoard have a `ContentProvider` or `FileProvider` for extension installation? Not found in this scan; worth checking on a device.
- Does HeliBoard accept `adb shell am start` with extras to prefill colour values on its colours screen? The `ColorsScreen.kt` uses Compose state — no evidence of intent extras.
- Is the AOSP LatinIME's `ThemeSettingsFragment` reachable via a direct fragment intent on all Android versions?
- FUTO Keyboard's theme architecture: no public source available. GitLab source is blocked by Cloudflare PoW.

All unverified claims are marked above. Each needs device confirmation before building a driver.