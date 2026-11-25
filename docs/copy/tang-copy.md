<!-- Tick ☐ → ☑ (or write "ok") on lines you approve; write a note in the New column for rewrites. Nothing is applied until approved. -->
> **Note:** Strings Android or other apps show (manifest labels, GrapheneOS settings titles that search must match, permission names, weather conditions) keep their real noun so matching and system screens still work.

# Tang Copy Deck

## 1. Voice guide

**Who's talking:** A sticker slapped on your phone by a Southern friend who's loud, cheeky, loyal and never boring. She brags about privacy because she means it. She curses when something breaks, not to fill space.

**Rules**
1. **Say what it does first, then the swagger.** "Delete" still has to read as delete. "Trash that thang" works. "Make it go boomerang" does not.
2. **One -ang per string, max two.** If a string has three, it reads like a nursery rhyme.
3. **Buttons: 2–4 words.** Verb first. "Bang it in", "Yeet that thang".
4. **Swearing budget: about 1 in 6 strings.** Save it for errors, refusals, empty states, destructive confirms and the reveal. Never curse in privacy promises. They have to read as true and calm, even when they're cocky.
5. **Privacy lines brag; they don't hedge.** "Nothin' leaves this phone. Period." beats "We value your privacy."
6. **No slurs, no punching down, no jokes about the user's contacts or calls.** The bad guy is the bug, Android, or Google. Never the user.
7. **Placeholders `{}` stay put.** Rewrite around them and never inside them.
8. **Proper nouns don't drawl.** GrapheneOS, Open-Meteo, OPML, TLS, config.toml, Vanadium, WorkManager.

### Drawl rules (-ing → -ang)
Only drawl it when you'd actually hear it on a porch. If the reader has to stop and decode it, put the "g" back.

| Do | Why it works |
|---|---|
| thing → **thang** | The classic |
| something / nothing / anything / everything → **sumthang / nothang / anythang / everythang** | Natural, and instantly read |
| sing → **sang** (only as a pun) | Still readable |
| loading → **loadang** | Short and familiar |
| swiping → **swipang** | Reads fine in a hint |
| bring it → **brang it** | Classic Southern |
| ring → **rang** | Works as a pun on "rang" |

| Don't | Why it fails |
|---|---|
| charging → ~~chargang~~ | Turns to mush. Use "chargin'" or keep "charging" |
| recording → ~~recordang~~ | Unreadable. Use "recordin'" at most |
| setting → ~~settang~~ | Looks like a typo for a sea creature |
| missing → ~~missang~~ | Reads as "Miss Ang" |
| pausing / unhiding / ungrouping → ~~-ang~~ | Too long, and the meaning gets lost |
| Any string with 2+ drawled words | It just reads like a typo |

Fallback: an apostrophe drop ("chargin'", "lookin'") is always safer than -ang.

### Rhyme bank (48)
Tang · Thang · that thang · this thang · Dang · dang it · hang · hang tight · hang on · bang · bang it in · big bang · gang · whole gang · app gang · sprang · twang · clang · slang · fang · rang · sang · boomerang · shebang · whole shebang · kerplang · yin and yang · harangue · mustang · meringue · sumthang · nothang · anythang · everythang · brang · go-gang · ka-blang · mic'd and rang · sang its song · strang along · that's the thang · hang ten · gangway · bangin' · drang · overhang · chain gang · boomerang back

### 10 example lines
1. "Dang, don't be a Wang. This is Tang! Slap an app on this Thang!"
2. "Home's packed tighter than a church pew. Make some room, hon."
3. "Nothang leaves this phone unless you say so. That's the whole damn thang."
4. "No apps match. Check T9, or go ask the web."
5. "Well, hell. Couldn't write config.toml."
6. "Folder's gone. The app gang moves back to the drawer."
7. "Yeet that thang?" / "Yeet it"
8. "Weather from a typed city. No GPS, no account, no tracking. Not a dang thang."
9. "Tang crashed a few times, so here's the plain list. We'll fix our shit."
10. "Feed's offline. Showin' the stash from 2 h ago."

## 2. Copy deck

### App popup and long-press
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/popup.rs:42 | Tap a switch → its system page. | Tap a switch → straight to Android's page for that thang. | hint |
| ☐ | crates/core/src/app.rs:292-299 | Network / Sensors / Camera / Microphone / Location / Nearby devices / Notifications / Contacts | Network / Sensors / Camera / Microphone / Location / Nearby devices / Notifications / Contacts *(keep as-is: these must match Android's names)* | permission |
| ☐ | crates/core/src/app.rs:307-308 | GrapheneOS / while in use | GrapheneOS / only while it's in use | permission |
| ☐ | crates/app/src/ui.rs:6189 | No tracked permissions requested. | This app ain't askin' for a dang thang. | empty-state |
| ☐ | crates/app/src/ui.rs:6189 | Not readable for this profile. | Tang can't peek into this profile. | empty-state |
| ☐ | crates/app/src/ui.rs:6079 | App info | App info thang | button |
| ☐ | crates/app/src/ui.rs:6080 | Uninstall | Uninstall it | destructive |
| ☐ | crates/app/src/ui.rs:6081 | Pause app | Pause this thang | button |
| ☐ | crates/app/src/ui.rs:6082 | Hide | Hide it | button |
| ☐ | crates/app/src/ui.rs:5930 | Open | Open 'er up | button |
| ☐ | crates/app/src/ui.rs:5949 | Widgets | Widget gang | button |
| ☐ | crates/app/src/ui.rs:5955 | Add to home | Bang it on home | button |
| ☐ | crates/app/src/ui.rs:5956 | Add to dock | Bang it in the dock | button |
| ☐ | crates/app/src/ui.rs:5957 | Remove from home | Pull it off home | button |
| ☐ | crates/app/src/ui.rs:3521-3523 | Remove / App info / Uninstall | Pull it / App info thang / Uninstall it | button |

### Folders
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:1607 | Rename | Rename it | button |
| ☐ | crates/app/src/ui.rs:1659 | FOLDER · {} · {} APPS | FOLDER · {} · {} IN THE GANG | heading |
| ☐ | crates/app/src/ui.rs:1660 | Open | Open 'er up | button |
| ☐ | crates/app/src/ui.rs:1666 | Rename | Rename it | button |
| ☐ | crates/app/src/ui.rs:1675 | Ungroup | Break up the gang | button |
| ☐ | crates/app/src/ui.rs:1687 | Remove folder… | Ditch the folder… | destructive |
| ☐ | crates/app/src/ui.rs:1683 | Not enough room on this page to ungroup | No room on this page to bust up the gang. | toast |
| ☐ | crates/app/src/ui.rs:1706 | Remove “{}”? | Ditch “{}”? | heading |
| ☐ | crates/app/src/ui.rs:1707 | Its {n} apps stay in the drawer. | Its {n} apps hang back in the drawer, safe and sound. | hint |
| ☐ | crates/app/src/ui.rs:1710 | Cancel | Nah, hang on | button |
| ☐ | crates/app/src/ui.rs:1714 | Remove | Ditch it | destructive |
| ☐ | crates/core/src/layout.rs:270 | Folder | The Gang | label |
| ☐ | crates/core/src/layout.rs:434 | Home | Home | label |

### Drag and drop
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:5087 | Add to {target_name} | Bang it into {target_name} | hint |
| ☐ | crates/app/src/ui.rs:5091 | Make a folder with {target_name} | Start a gang with {target_name} | hint |
| ☐ | crates/app/src/ui.rs:5093 | Hold over {target_name} to make a folder | Hang over {target_name} to start a gang | hint |
| ☐ | crates/app/src/ui.rs:5120 | Home is full | Home's packed, dang it | error |
| ☐ | crates/app/src/ui.rs:5130 | Drop to add {name} to the dock | Drop it, and {name} joins the dock gang | hint |
| ☐ | crates/app/src/ui.rs:5136 | Dock full · swap with {} | Dock's full · trade places with {} | hint |
| ☐ | p4_drag | Drop to add to dock | Drop it in the dock gang | hint |
| ☐ | v2_drag_add | Drop to add Maps to the dock | Drop it, and Maps joins the dock gang | hint |
| ☐ | v2_drag_swap | Dock full · swap with Camera | Dock's full · trade places with Camera | hint |
| ☐ | v2_drag_swap | Camera lands here | Camera boomerangs over here | hint |
| ☐ | v2_home_full | Home is full · springs back | Home's packed · it boomerangs back | error |

### Unpin and pin requests
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:4311 | Unpin {n} app{s}? | Yank {n} app{s} off home? | heading |
| ☐ | crates/app/src/ui.rs:4312 | They stay in the drawer. {names} | They'll hang out in the drawer. {names} | hint |
| ☐ | crates/app/src/ui.rs:4322 | Unpin | Yank 'em | destructive |
| ☐ | crates/app/src/ui.rs:3126 | Add “{}” to Home? | Bang “{}” on Home? | heading |
| ☐ | crates/app/src/ui.rs:3135 | Add | Bang it in | button |
| ☐ | crates/app/src/ui.rs:3065 | That app isn't in the launcher's list | Tang don't know that app from Adam. | toast |
| ☐ | crates/app/src/ui.rs:3068 | The app withdrew the shortcut | The app snatched its shortcut back. Rude. | toast |
| ☐ | crates/app/src/ui.rs:3088 | The app withdrew the widget | The app snatched its widget back. Rude as hell. | toast |

### Widgets, glance and wordmark
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:2775 | Couldn't add that widget | Dang, that widget wouldn't hang. | toast |
| ☐ | crates/app/src/ui.rs:2782 | No widgets installed. | No widgets on this phone. Not a dang thang. | empty-state |
| ☐ | crates/app/src/ui.rs:2804 | Widgets | Widget Gang | heading |
| ☐ | crates/app/src/ui.rs:3007 | Done | That's the thang | button |
| ☐ | crates/app/src/ui.rs:2674 | AT A GLANCE | AT A GLANCE · THE LOWDOWN | heading |
| ☐ | crates/app/src/ui.rs:2675 | Glance settings | Tweak the glance | button |
| ☐ | crates/app/src/ui.rs:2680 | Weather… | Weather thang… | button |
| ☐ | crates/app/src/ui.rs:2685 | Remove glance | Yank the glance | destructive |
| ☐ | crates/core/src/glance.rs:136 | Charging · {} % | Chargin' · {} % | label |
| ☐ | crates/app/src/ui.rs:3192 | TANG WORDMARK | TANG · THE BIG BANG | heading |
| ☐ | crates/app/src/ui.rs:3227 | Size | How big a bang | label |
| ☐ | crates/app/src/ui.rs:3253 | Edit text | Change the slang | button |
| ☐ | crates/app/src/ui.rs:3257 | Tang | Tang | label |
| ☐ | tw_picker | Widgets | Widget Gang | heading |
| ☐ | tw_picker | drawn by Tang · live in this theme | drawn by Tang · wearin' your theme live | hint |
| ☐ | tw_picker | 4×1 · min 2×1 · resize both / resize ↔ / At a Glance · 4×1 · min 2×1 · max 4×2 | 4×1 · min 2×1 · stretch any which way / stretch ↔ / At a Glance · 4×1 · min 2×1 · max 4×2 | label |

### Weather
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:2311 | Weather in the glance | Weather in the glance thang | heading |
| ☐ | crates/app/src/ui.rs:2313 | Off by default. No GPS, no account, no tracking. | Off till you say so. No GPS, no account, no tracking. Nothang. | privacy |
| ☐ | crates/app/src/ui.rs:2314 | Typed city, stored on device. Only its coordinates are sent. | You type a city and it stays on this phone. Only its coordinates go out. | privacy |
| ☐ | crates/app/src/ui.rs:2294 | Type a city | Where ya hangin'? Type a city | hint |
| ☐ | crates/app/src/ui.rs:2257 | No match. Check the spelling, or try a nearby city. | Never heard of it. Check the spelling, or try a town next door. | error |
| ☐ | crates/app/src/ui.rs:2349 | Provider | Who's sendin' it | settings-row |
| ☐ | crates/app/src/ui.rs:2349 | Open-Meteo | Open-Meteo | label |
| ☐ | crates/app/src/ui.rs:2349 | Keyless open API. Request: lat, lon, units. No identifiers. | Keyless open API. We send lat, lon and units. Nothang that's you. | privacy |
| ☐ | crates/app/src/ui.rs:2350 | Refresh | Refresh | settings-row |
| ☐ | crates/app/src/ui.rs:2350 | Every {} h, unmetered | Every {} h, on unmetered only | label |
| ☐ | crates/app/src/ui.rs:2350 | Charging and unmetered only; never wakes the device. | Only while chargin' on unmetered. Never wakes your phone. | privacy |
| ☐ | crates/app/src/ui.rs:2357 | Units | Units (°F or them other ones) | settings-row |
| ☐ | crates/app/src/ui.rs:2368 | Not now / Turn off | Not now / Kill it | button |
| ☐ | crates/app/src/ui.rs:2383 | Turn on / Save | Bring it on / Lock it in | button |
| ☐ | crates/app/src/ui.rs:2462 | Feels {} · High {} · Low {} | Feels like {} · High {} · Low {} | label |
| ☐ | crates/app/src/ui.rs:2464 | Open weather app / Your weather app | Open weather app / Your weather thang | button |
| ☐ | crates/app/src/ui.rs:2469 | Weather settings | Weather knobs | button |
| ☐ | crates/core/src/weather.rs:117-127 | Clear / Mostly clear / Partly cloudy / Cloudy / Fog / Drizzle / Rain / Snow / Showers / Snow showers / Thunderstorm | Clear / Mostly clear / Partly cloudy / Cloudy / Fog / Drizzle / Rain / Snow / Showers / Snow showers / Thunderstorm, y'all *(keep the condition words plain so they read at a glance; only Thunderstorm gets a flourish)* | label |
| ☐ | crates/core/src/weather.rs:153 | Now | Right now | label |
| ☐ | crates/core/src/weather.rs:180 | Updated just now / Updated {m} min ago / Updated {} h ago / Updated {} d ago | Fresh as hell / Rang in {m} min ago / Rang in {} h ago / Rang in {} d ago | label |
| ☐ | p6_weather_optin | Weather in the glance | Weather in the glance thang | heading |
| ☐ | p6_weather_optin | Off by default. No GPS, no account, no tracking. | Off till you say so. No GPS, no account, no tracking. Nothang. | privacy |
| ☐ | p6_weather_optin | Typed city, stored on device. Only its coordinates are sent. | You type a city and it stays on this phone. Only its coordinates go out. | privacy |
| ☐ | p6_weather_optin | Keyless open API. Request: lat, lon, units. No identifiers. | Keyless open API. We send lat, lon and units. Nothang that's you. | privacy |
| ☐ | p6_weather_optin | WorkManager: charging or unmetered only; never wakes the device. | WorkManager: only while chargin' or on unmetered. Never wakes the phone. | hint |
| ☐ | p6_weather_optin | Location / Provider / Refresh / Units | Where ya at / Who's sendin' it / Refresh / Units | settings-row |
| ☐ | p6_weather_optin / alg_embed | Not now | Not now, hon | button |
| ☐ | p6_weather_optin | Turn on | Bring it on | button |
| ☐ | p6_weather_sheet | Open weather app / Weather settings | Open weather app / Weather knobs | button |
| ☐ | p6_weather_sheet | Updated 12 min ago · Open-Meteo | Rang in 12 min ago · Open-Meteo | label |

### Icons
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:2614 | Icons | Icon Gang | heading |
| ☐ | crates/app/src/ui.rs:2615 | Original | Original | label |
| ☐ | crates/app/src/ui.rs:2615 | App icons as shipped | Icons as they came, no slang | hint |
| ☐ | crates/app/src/ui.rs:2616 | Tinted | Tinted | label |
| ☐ | crates/app/src/ui.rs:2597 | Monochrome layer in the theme accent · {} % have one | One-color layer in your theme's twang · {} % have one | hint |
| ☐ | crates/app/src/ui.rs:2618 | Icon pack · covers {n} / {tot} apps | Icon pack · dresses {n} / {tot} apps | label |
| ☐ | crates/app/src/ui.rs:2624 | Packs = installed apps exposing an ADW/Nova appfilter. Missing icons fall back to Tinted. | Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted. | hint |
| ☐ | crates/app/src/ui.rs:4039 | System / Circle / Squircle / Rounded / Square / Teardrop | System / Circle / Squircle / Rounded / Square / Teardrop | label |
| ☐ | crates/app/src/ui.rs:4468 | Icon shape | Icon shape · pick a silhouette | heading |
| ☐ | p6_pack_picker | Icons | Icon Gang | heading |
| ☐ | p6_pack_picker | Original / App icons as shipped; Tinted / Monochrome layer in the theme accent · 92 % have one; Icon pack · covers 41 / 48 apps | Original / Icons as they came, no slang; Tinted / One-color layer in your theme's twang · 92 % have one; Icon pack · dresses 41 / 48 apps | settings-row |
| ☐ | p6_pack_picker | Packs = installed apps exposing an ADW/Nova appfilter. Missing icons fall back to Tinted. | Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted. | hint |

### Home long-press and Home settings
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:3864 | Add: At a Glance | Bang in: At a Glance | button |
| ☐ | crates/app/src/ui.rs:3875 | Add: Tang wordmark | Bang in: Tang wordmark | button |
| ☐ | crates/app/src/ui.rs:3882 | Widgets | Widget Gang | button |
| ☐ | crates/app/src/ui.rs:3887 | Wallpaper & theme | Wallpaper & twang | button |
| ☐ | crates/app/src/ui.rs:3902 | Home settings | Home Shebang | heading |
| ☐ | crates/app/src/ui.rs:3934 | On / Off | On / Off | label |
| ☐ | crates/app/src/ui.rs:3950 | Grid columns | Grid columns | settings-row |
| ☐ | crates/app/src/ui.rs:3950 | Home and drawer · labels hide below 40 dp cells | Home and drawer · labels hide when cells drop under 40 dp | hint |
| ☐ | crates/app/src/ui.rs:3952 | Icons per row | How many in a row | settings-row |
| ☐ | crates/app/src/ui.rs:3955 | Rows | Rows | settings-row |
| ☐ | crates/app/src/ui.rs:4274 | Fit ({max}) | Cram 'em ({max}) | label |
| ☐ | crates/app/src/ui.rs:3974 | GESTURES & FEEDBACK | SWIPES & TWANG | heading |
| ☐ | crates/app/src/ui.rs:3975 | Haptics | Haptic twang | settings-row |
| ☐ | crates/app/src/ui.rs:3980 | Swipe up for app drawer | Swipe up, the app gang sprangs out | settings-row |
| ☐ | crates/app/src/ui.rs:3985 | A–Z rail in drawer | A–Z rail in the drawer | settings-row |
| ☐ | crates/app/src/ui.rs:3990 | Swipe down for notifications | Swipe down for notifications | settings-row |
| ☐ | crates/app/src/ui.rs:3995 | Notification dots | Notification dots | settings-row |
| ☐ | crates/app/src/ui.rs:3995 | Allow… | Let 'em in… | button |
| ☐ | crates/app/src/ui.rs:3999 | Suggestions in the dock | Dock sugges' a thang | settings-row |
| ☐ | crates/app/src/ui.rs:4004 | At a Glance | At a Glance | settings-row |
| ☐ | crates/app/src/ui.rs:4022 | Icon pack | Icon pack | label |
| ☐ | crates/app/src/ui.rs:4028 | Allow Home screen rotation | Let Home spin sideways | settings-row |
| ☐ | crates/app/src/ui.rs:4034 | Add new apps to Home screen | Bang new apps onto Home | settings-row |
| ☐ | crates/app/src/ui.rs:4046 | Call recordings | Call recordings | settings-row |
| ☐ | crates/app/src/ui.rs:4053 | DEFAULT HOME | WHO RUNS THIS THANG | heading |
| ☐ | crates/app/src/ui.rs:4055 | Set Tang as default home | Make Tang your default home | settings-row |
| ☐ | crates/app/src/ui.rs:4055 | Set… | Crown Tang… | button |
| ☐ | crates/app/src/ui.rs:4061 | HIDDEN APPS | HIDIN' OUT | heading |
| ☐ | crates/app/src/ui.rs:4063 | No hidden apps. Long-press an app → Hide. | Nobody's hidin'. Long-press an app → Hide it. | empty-state |
| ☐ | crates/app/src/ui.rs:4071 | Unhide | Bring it back | button |
| ☐ | crates/app/src/ui.rs:3805 | Home is full: make room before shrinking the dock | Home's packed. Clear some room before you shrink the dock. | toast |
| ☐ | crates/app/src/ui.rs:3811 | Couldn't read config.toml | Well, hell. Couldn't read config.toml. | toast |
| ☐ | crates/app/src/ui.rs:3817 | Couldn't write config.toml | Well, hell. Couldn't write config.toml. | toast |
| ☐ | crates/app/src/ui.rs:3824 | Couldn't unhide: edit search.hidden in config.toml by hand | Couldn't bring it back. Edit search.hidden in config.toml by hand. | toast |
| ☐ | crates/app/src/ui.rs:5307 | Couldn't hide: config.toml can't be read | Couldn't hide it. config.toml won't open. | toast |
| ☐ | crates/app/src/ui.rs:5317 | Couldn't hide: config.toml can't be written | Couldn't hide it. config.toml won't save, dang it. | toast |
| ☐ | crates/app/src/ui.rs:5327 | Couldn't hide: add it to search.hidden in config.toml by hand | Couldn't hide it. Add it to search.hidden in config.toml by hand. | toast |
| ☐ | crates/core/src/menu.rs:95 | could not place the entry safely; add it to search.hidden by hand | couldn't slot that in without breakin' sumthang; add it to search.hidden by hand | error |
| ☐ | v2_settings | Home settings | Home Shebang | heading |
| ☐ | v2_settings | Dock icons per row / Dock rows / Haptics / Swipe up opens drawer / Default home app | Dock icons per row / Dock rows / Haptic twang / Swipe up for the app gang / Default home app | settings-row |
| ☐ | v2_settings | Set Tang | Crown Tang | button |
| ☐ | v2_settings | Follows the system touch-feedback setting too. | Follows Android's touch-feedback switch too. | hint |
| ☐ | p6_edit_menu | HOME / Add: At a Glance / Add: Tang wordmark / Wallpaper & theme / Edit workspaces / Home settings | HOME / Bang in: At a Glance / Bang in: Tang wordmark / Wallpaper & twang / Edit workspaces / Home Shebang | button |
| ☐ | p6_longpress | AT A GLANCE / Glance settings / Weather… / Remove glance | AT A GLANCE · THE LOWDOWN / Tweak the glance / Weather thang… / Yank the glance | button |

### Drawer and search
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/ui.rs:6591 | Search apps… / Filter apps… | Find a thang… / Thin the gang… | hint |
| ☐ | crates/app/src/ui.rs:4818 | No apps match | Nothang matches. Not a damn app. | empty-state |
| ☐ | crates/app/src/ui.rs:4819 | Check T9 mode, or search the web for it. | Check T9 mode, or go ask the web. | hint |
| ☐ | crates/app/src/ui.rs:4828 | Search the web ↗ | Ask the web ↗ | button |
| ☐ | crates/app/src/ui.rs:4918 | Filtering {match_count} apps by name · Enter opens the first | {match_count} apps left in the gang · Enter opens the first | hint |
| ☐ | crates/core/src/app.rs:402-419 | Role reason words (browser, email, calendar, contacts, maps, messages, music, files, weather, store, ...) shown as "Firefox · browser" | Keep the plain role words ("Firefox · browser"). People type them to search. | label |
| ☐ | crates/app/src/ui.rs:4531-4533 | Personal / Work / Private | Personal / Work / Private | label |
| ☐ | crates/app/src/ui.rs:4556 | Pause work apps / Turn on work apps | Clock out work apps / Clock back in | button |
| ☐ | crates/app/src/ui.rs:4562 | Couldn't change work apps (Tang must be the default home) | Work apps won't budge. Tang's gotta be your default home first. | toast |
| ☐ | crates/app/src/ui.rs:4574 | Unlock private space | Unlock the private stash | button |
| ☐ | crates/core/src/profiles.rs:27 | Lock private space | Lock the private stash | button |
| ☐ | crates/app/src/ui.rs:4577 | Couldn't change private space | Private stash wouldn't budge. Dang. | toast |
| ☐ | crates/core/src/profiles.rs:29 | End session | Hang it up (end session) | button |
| ☐ | crates/app/src/ui.rs:5782 | Users › | Users › | label |
| ☐ | crates/app/src/ui.rs:4375 | Tang hit a crash loop, so this is the plain app list. | Tang crashed a few times, so here's the plain list. We'll fix our shit. | error |
| ☐ | crates/app/src/ui.rs:4377 | Try the normal home | Give Tang another go | button |
| ☐ | drawer2 | No apps match “…” / Check T9 mode, or search the web for it. | Nothang matches “…” / Check T9 mode, or go ask the web. | empty-state |
| ☐ | drawer2 | Search the web ↗ | Ask the web ↗ | button |
| ☐ | pill_body | Search apps… | Find a thang… | hint |
| ☐ | p5_search_first | FREQUENT | THE REGULARS | label |
| ☐ | p5_palette (call sites 3918-3920) | >theme ‹name› / Switch theme instantly; >settings ‹page› / Open a Settings page (wifi, battery…) | >theme ‹name› / Swap the twang in a flash; >settings ‹page› / Jump to a Settings page (wifi, battery…) | hint |
| ☐ | p5_minimal | ❯ search or >command▏ | ❯ find a thang or >command▏ | hint |
| ☐ | crates/core/data/settings_catalog.toml:5-685 | ~85 settings shortcut titles (Exploit protection, Auto reboot, USB-C port, Duress password, Wi-Fi, Bluetooth, Display, Dark theme, Battery, Default home app, Permission manager, ...) | Keep all titles exactly as written: they must match GrapheneOS and search. Add a subtitle tag "Android setting ↗" | label |

### Call recordings
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | crates/app/src/rec_view.rs:917 | Search name, number or note… | Find a name, number or note… | hint |
| ☐ | crates/app/src/rec_view.rs:694 | Tang · {} | Tang · {} | heading |
| ☐ | crates/app/src/rec_view.rs:824 | Storage & cleanup | Storage & spring cleanin' | button |
| ☐ | crates/app/src/rec_view.rs:830 | Access | Who gets in | button |
| ☐ | crates/core/src/recordings.rs:340-342 | All / Contacts / Unknown | The whole gang / Contacts / Strangers | label |
| ☐ | crates/app/src/rec_view.rs:975 | Review | Give 'em a look | button |
| ☐ | crates/app/src/rec_view.rs:1009 | No call recordings yet. {source} | No calls on tape yet. Not a dang one. {source} | empty-state |
| ☐ | crates/app/src/rec_view.rs:1011 | Nothing matches. | Nothang matches. | empty-state |
| ☐ | crates/app/src/rec_view.rs:1034 | Retry | Give it another bang | button |
| ☐ | crates/app/src/rec_view.rs:112 | The Phone app saves recordings to {}. | The Phone app stashes recordings in {}. | hint |
| ☐ | crates/app/src/rec_view.rs:114 | Tang reads call recordings saved by Samsung, OnePlus / Oppo / Realme and Xiaomi phone apps (Recordings/Call, Recordings/Call Recordings, MIUI/sound_recorder/call_rec), or a folder you pick. Google Phone keeps its recordings private to itself: they can't be shown here. | Tang reads call recordings from the Samsung, OnePlus / Oppo / Realme and Xiaomi phone apps (Recordings/Call, Recordings/Call Recordings, MIUI/sound_recorder/call_rec), or any folder you pick. Google Phone hoards its recordings like a dragon, so Tang can't show 'em. | hint |
| ☐ | crates/core/src/recordings.rs:381-391 | Mon..Sun / Jan..Dec / Today / Yesterday | Mon..Sun / Jan..Dec / Today / Yesterday | label |
| ☐ | crates/core/src/recordings.rs:273 | Unknown | Mystery caller | label |
| ☐ | crates/core/src/recordings.rs:597 | withheld number | number's hidin' | label |
| ☐ | crates/core/src/recordings.rs:599 | not in contacts | not in the gang | label |
| ☐ | crates/core/src/recordings.rs:588 | call recording · {} · {} | call on tape · {} · {} | label |
| ☐ | crates/app/src/rec_view.rs:1090 | Share | Pass it on | button |
| ☐ | crates/app/src/rec_view.rs:1096 | Move to trash | Trash that thang | destructive |
| ☐ | crates/app/src/rec_view.rs:1327 | Note / Open in… / Delete | Jot it / Open in… / Trash it | button |
| ☐ | crates/app/src/rec_view.rs:1398 | Type a note, Enter to save | Jot sumthang, Enter saves it | hint |
| ☐ | crates/app/src/rec_view.rs:523 | Couldn't play this recording. | Dang, this one won't play. | error |
| ☐ | crates/app/src/rec_view.rs:570 | Moving to trash needs “Allow all audio” (⋮ → Access). | Tang can't trash it without “Allow all audio” (⋮ → Who gets in). | error |
| ☐ | crates/app/src/rec_view.rs:577 | Android refused the trash request. | Android said hell no to the trash. | error |
| ☐ | crates/app/src/rec_view.rs:1474 | Allow all audio… / Choose folder… / Choose another folder… / Done | Allow all audio… / Pick a folder… / Pick another folder… / That's the thang | button |
| ☐ | crates/app/src/rec_view.rs:1519 | Allow all audio | Allow all audio | permission |
| ☐ | crates/app/src/rec_view.rs:1520 | Recommended. Read-only access to audio files (music included); Tang only lists the call recordings folder and never uploads anything. | Recommended. Read-only access to audio files (your music too). Tang only looks in the call recordings folder and never uploads a thang. | privacy |
| ☐ | crates/app/src/rec_view.rs:1532 | Grant one folder only | Just one folder, thanks | permission |
| ☐ | crates/app/src/rec_view.rs:1542 | Optional | Extra twang (optional) | heading |
| ☐ | crates/app/src/rec_view.rs:1543 | Show contact names | Show contact names | settings-row |
| ☐ | crates/app/src/rec_view.rs:1543 | Contacts permission · names instead of numbers | Contacts permission · names instead of numbers | permission |
| ☐ | crates/app/src/rec_view.rs:1554 | Show call direction | Show who rang who | settings-row |
| ☐ | crates/app/src/rec_view.rs:1554 | Call log permission · matched by time and number | Call log permission · matched by time and number | permission |
| ☐ | crates/app/src/rec_view.rs:1574 | Recording laws differ by place. GrapheneOS leaves informing the other party to you. | Recording laws change from place to place. GrapheneOS leaves it to you to tell the other party. | privacy |
| ☐ | crates/app/src/rec_view.rs:1613 | Older than 90 days / Unknown numbers / Contacts | Older than 90 days / Strangers / Contacts | label |
| ☐ | crates/core/src/recordings.rs:489-491 | Older than 90 days / Unknown numbers, under 1 min / Duplicates (same call, two formats) | Older than 90 days / Strangers, under 1 min / Doubles (same call, two formats) | label |
| ☐ | crates/app/src/rec_view.rs:1637 | none found | nothang here | empty-state |
| ☐ | crates/app/src/rec_view.rs:1692 | Remind me to review old recordings | Holler at me about old recordings | settings-row |
| ☐ | crates/app/src/rec_view.rs:1706 | Tang never deletes on its own: every cleanup ends in Android's trash confirmation (recoverable for 30 days). | Tang never deletes a thang on its own. Every cleanup ends at Android's trash prompt, and you can get it back for 30 days. | privacy |
| ☐ | crates/app/src/rec_view.rs:1723 | Recording settings (Phone app) ↗ | Recording settings (Phone app) ↗ | button |
| ☐ | pages_recordings / rec_header | Recordings / Call recordings / 143 recordings · 412 MB | Recordings / Call recordings / 143 on tape · 412 MB | heading |
| ☐ | rec_list | All / Contacts / Unknown / Long > 10 min | The whole gang / Contacts / Strangers / Long hauls > 10 min | button |
| ☐ | rec_row | not in contacts | not in the gang | label |
| ☐ | rec_row | 1.5× / Share / Open in… / Note / Delete | 1.5× / Pass it on / Open in… / Jot it / Trash it | button |
| ☐ | cr_list | Search name, number or note… | Find a name, number or note… | hint |
| ☐ | cr_select | 3 selected / Share / Move to trash | 3 picked / Pass 'em on / Trash these thangs | destructive |
| ☐ | cr_access | The Phone app saves recordings to Recordings/CallRecordings. Tang can show, play and tidy them up. | The Phone app stashes recordings in Recordings/CallRecordings. Tang can show 'em, play 'em and tidy 'em up. | permission |
| ☐ | cr_access | Grant this folder only / Recommended. You pick Recordings/CallRecordings in the system picker; Tang sees nothing else. | Just this folder / Recommended. You pick Recordings/CallRecordings in Android's picker, and Tang sees nothang else. | permission |
| ☐ | cr_access | Allow all audio / Read all audio on the phone (music included). Simpler, broader. | Allow all audio / Reads all audio on the phone (your music too). Easier, but wider. | permission |
| ☐ | cr_access | OPTIONAL / Show contact names (Contacts permission · names instead of numbers) / Show call direction (Call log permission · matched by time and number) | EXTRA TWANG / Show contact names (Contacts permission · names instead of numbers) / Show who rang who (Call log permission · matched by time and number) | permission |
| ☐ | cr_access | Recording laws differ by place. GrapheneOS leaves informing the other party to you. | Recording laws change from place to place. GrapheneOS leaves it to you to tell the other party. | hint |
| ☐ | cr_access | Choose folder… | Pick a folder… | button |
| ☐ | cr_cleanup | Storage & cleanup / 412 MB in 143 recordings | Storage & spring cleanin' / 412 MB across 143 on tape | heading |
| ☐ | cr_cleanup | Older than 90 days / Unknown numbers, under 1 min / Duplicates (same call, two formats) · none found | Older than 90 days / Strangers, under 1 min / Doubles (same call, two formats) · nothang here | settings-row |
| ☐ | cr_cleanup | Review | Give 'em a look | button |
| ☐ | cr_cleanup | Remind me to review old recordings | Holler at me about old recordings | settings-row |
| ☐ | cr_cleanup | Tang never deletes on its own: every cleanup ends in Android's trash confirmation (recoverable for 30 days). | Tang never deletes a thang on its own. Every cleanup ends at Android's trash prompt, and you can get it back for 30 days. | destructive |
| ☐ | cr_cleanup | Recording settings (Phone app) ↗ | Recording settings (Phone app) ↗ | button |

### Android manifest
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | android/AndroidManifest.xml:49 | Launcher | Tang | label |
| ☐ | android/AndroidManifest.xml:82 | Notification dots | Tang notification dots | permission |

### Setup
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | su_welcome | A home screen with a sticker for a soul. | A home screen with a sticker for a soul and a hell of a twang. | heading |
| ☐ | su_welcome | Private by default: no account, no tracking, nothing leaves the phone unless you turn it on. | Private from the jump. No account, no tracking, and nothang leaves this phone unless you say so. | privacy |
| ☐ | su_welcome | Let's set up | Let's get it hangin' | button |
| ☐ | su_default | Make Tang your home | Make Tang your home, hon | heading |
| ☐ | su_default | Android asks once. You can switch back any time in Settings → Apps → Default apps. | Android asks once. Change your mind? Settings → Apps → Default apps. No hard feelings. | hint |
| ☐ | su_default | Set as home | Crown Tang | button |
| ☐ | su_theme | Pick a look | Pick your twang | heading |
| ☐ | su_theme | Colours come from the wallpaper. Change it later per workspace. | Colours come straight off the wallpaper. Change 'em per workspace whenever. | hint |
| ☐ | su_theme | Use Chevron | Rock Chevron | button |
| ☐ | su_extras | Extras (all optional) | Extra twang (all optional) | heading |
| ☐ | su_extras | Each asks its own permission when you turn it on. Skip them all if you like. | Each one asks permission when you flip it on. Skip the whole shebang if you want. | permission |
| ☐ | su_extras | Calendar in the glance / next event under the date | Calendar in the glance / your next thang under the date | settings-row |
| ☐ | su_extras | Weather / typed city, no GPS | Weather / a typed city, no GPS | settings-row |
| ☐ | su_extras | Notification dots / notification access | Notification dots / needs notification access | settings-row |
| ☐ | su_extras | Feed (−1 page) / RSS you choose | Feed (−1 page) / RSS you pick, nobody else | settings-row |
| ☐ | su_extras / su_spaces | Continue | Keep it rollin' | button |
| ☐ | su_spaces | Workspaces | Workspaces | heading |
| ☐ | su_spaces | Separate homes for parts of your day. Start with one; add more any time. | A home for every part of your day. Start with one and add more whenever. | hint |
| ☐ | su_spaces | + name your own | + name your own thang | button |
| ☐ | su_reveal | Dang, / don't be a Wang. / This is / Tang! / Slap an app / on this Thang! | Dang, / don't be a Wang. / This is / Tang! / Slap an app / on this Thang! *(keep, verbatim)* | heading |
| ☐ | su_reveal | Show me home | Show me the damn thang | button |
| ☐ | su_home | Drop to add · long-press an app in the drawer | Lookin' bare. Long-press an app in the drawer and slap it here. | empty-state |

### Pages and workspaces
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | pages_edit | Pages | Pages | heading |
| ☐ | pages_edit | Work · 4 pages · home is page 2 | Work · 4 pages · home hangs on page 2 | label |
| ☐ | pages_edit | Add page | Bang in a page | button |
| ☐ | pages_edit | Drag a page to reorder · ✕ removes it (its apps go to the drawer) · ⌂ makes it this workspace's home page | Drag a page to shuffle 'em · ✕ ditches it (its apps go back to the drawer) · ⌂ makes it this workspace's home page | hint |
| ☐ | pages_edit | Done | That's the thang | button |
| ☐ | pages_edit | Add a page | Bang in a page | heading |
| ☐ | pages_edit | Icon grid / An empty grid; drop apps, folders and widgets on it. | Icon grid / A blank grid. Drop apps, folders and widgets on it. | settings-row |
| ☐ | pages_edit | Feed / Your RSS and Atom feeds, Discover-style. | Feed / Your RSS and Atom feeds, Discover-style, minus the creep. | settings-row |
| ☐ | pages_edit | Unavailable: no call recordings found yet. Turn on call recording in Phone → Settings. | Can't yet: no calls on tape. Turn on call recording in Phone → Settings. | empty-state |
| ☐ | pages_remove_confirm | Remove this page? | Ditch this page? | heading |
| ☐ | pages_remove_confirm | 6 apps and 1 folder move to the drawer. The clock widget on it is removed. | 6 apps and 1 folder go back to the drawer. The clock widget gets the boot. | destructive |
| ☐ | pages_remove_confirm | Cancel | Nah, hang on | button |
| ☐ | pages_remove_confirm | Remove | Ditch it | destructive |
| ☐ | p5_workspace_edit | Edit workspaces | Wrangle workspaces | heading |
| ☐ | p5_workspace_edit | Drag to reorder · tap a name to rename | Drag to shuffle · tap a name to rename it | hint |
| ☐ | p5_workspace_edit | +  New workspace | +  New hangout | button |
| ☐ | p5_workspace_edit | Default / Rename | Default / Rename it | button |
| ☐ | tb_edit | Each workspace can use its own theme | Every workspace can have its own twang | hint |
| ☐ | tb_edit | Icons: tinted / Icons: original / default | Icons: tinted / Icons: original / default | label |
| ☐ | p5_theme_picker / tb_picker | Theme | Twang | heading |
| ☐ | p5_theme_picker | auto · from wallpaper | auto · straight off the wallpaper | label |
| ☐ | p5_theme_picker | Import desktop theme (colors.toml)… | Brang a desktop theme (colors.toml)… | button |
| ☐ | tb_picker | Colours, wallpaper and icons together | Colours, wallpaper and icons, the whole shebang | hint |
| ☐ | tb_picker | Import Omarchy theme folder… | Brang an Omarchy theme folder… | button |

### Feed
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | feed_header | Feed / updated 4 min ago | Feed / rang in 4 min ago | heading |
| ☐ | p7_longpress | Mark unread / Open in browser / Share / Mute feed | Mark unread / Open in browser / Pass it on / Shush this feed | button |
| ☐ | p7_reader | Open in Vanadium | Open in Vanadium | button |
| ☐ | p7_add_menu | Add to your feed | Feed the feed | heading |
| ☐ | p7_add_menu | Add a feed by URL / Paste a site or feed address; Tang finds the feed | Add a feed by URL / Paste a site or feed address, and Tang sniffs out the feed | settings-row |
| ☐ | p7_add_menu | Browse curated lists / Community lists on GitHub, opened only when you ask | Browse curated lists / Community lists on GitHub, fetched only when you ask | settings-row |
| ☐ | p7_add_menu | Add a list from Git / Any GitHub / GitLab / Codeberg repo or OPML URL | Add a list from Git / Any GitHub / GitLab / Codeberg repo or OPML URL | settings-row |
| ☐ | p7_add_menu | Import OPML file / From another reader | Import OPML file / Brang it from another reader | settings-row |
| ☐ | p7_add_url | Site or feed address. HTTPS only. | Site or feed address. HTTPS only. No sketchy shit. | hint |
| ☐ | p7_add_url | FOUND ON THIS SITE / PREVIEW / Tag | FOUND ON THIS SITE / SNEAK PEEK / Tag | label |
| ☐ | p7_add_url | Subscribe | Hang on to it | button |
| ☐ | p7_curated | Browse lists | Browse lists | heading |
| ☐ | p7_curated | Fetched from raw.githubusercontent.com / your Git host only while this sheet is open. Nothing else is sent. | Fetched from raw.githubusercontent.com / your Git host only while this sheet's open. Nothang else goes out. | privacy |
| ☐ | p7_curated | +  Add a list from Git… | +  Brang a list from Git… | button |
| ☐ | p7_list_detail | Select all / 3 selected / subscribed | Grab the whole gang / 3 picked / hangin' on | label |
| ☐ | p7_list_detail | Add 3 feeds · tag Tech | Bang in 3 · tag Tech | button |
| ☐ | p7_add_git | GitHub, GitLab, Codeberg or any HTTPS Git host. Tang reads the repo's .opml files (or a direct OPML URL). | GitHub, GitLab, Codeberg or any HTTPS Git host. Tang reads the repo's .opml files (or a direct OPML URL). | hint |
| ☐ | p7_add_git | FOUND IN THIS REPO / Keep in sync | FOUND IN THIS REPO / Keep it in sync | settings-row |
| ☐ | p7_add_git | Re-reads the list when you open Browse lists (never in the background). New feeds are offered, never auto-added. | Re-reads the list when you open Browse lists, never behind your back. New feeds get offered, never slipped in. | privacy |
| ☐ | p7_add_git | Add list | Bang it in | button |
| ☐ | p7_manage | Your feeds / 23 feeds · 3 lists / LISTS / muted / error: TLS · last ok 3 d | Your feed gang / 23 feeds · 3 lists / LISTS / shushed / busted: TLS · last ok 3 d | heading |
| ☐ | p7_states | No feeds yet / Add one by URL, pick from a curated list, or add your own list from Git. | Not a dang feed yet / Add one by URL, pick from a curated list, or brang your own list from Git. | empty-state |
| ☐ | p7_states | Add feeds | Feed the feed | button |
| ☐ | p7_states | Offline · showing cached / Last refreshed 2 h ago. Pull to retry when you're back online. | Offline · showin' the stash / Last rang in 2 h ago. Pull to retry when you're back online. | error |
| ☐ | p7_states | … can't be reached / TLS error · last success 3 days ago · retrying with backoff | … ain't answerin' / TLS error · last worked 3 days ago · tryin' again, slower each time | error |
| ☐ | p7_states | Open feed settings | Feed knobs | button |

### Feed sorting
| OK | Where | Current | New | Kind |
|---|---|---|---|---|
| ☐ | alg_picker | Sort your feed / Everything is scored on this phone. Nothing about your reading leaves it. | Sort your feed / Everythang gets scored on this phone. Nothang about your reading leaves it. | privacy |
| ☐ | alg_picker | Latest / Newest first; Unread first / Recency, read items sink; Balanced / Rotates feeds so busy sites can't bury quiet ones; For you / Read time + your tags, fading with age; Digest / Top 5 per tag, twice a day; My rules | Latest / Newest first; Unread first / Fresh stuff up, read stuff sinks; Balanced / Takes turns so loud sites can't bury the quiet ones; For you / Read time + your tags, fading with age; Digest / Top 5 per tag, twice a day; My rules | settings-row |
| ☐ | alg_picker | Edit / +  New rules file  ·  Import… | Edit / +  New rules file  ·  Brang one in… | button |
| ☐ | alg_weights | For you / Weights · changes apply live | For you / Weights · changes hit live | heading |
| ☐ | alg_weights | Recency (older ok … fresh only) / Read ratio (ignore … what I finish) / Tag affinity (… my tags rule) / Feed priority / Diversity (max 3 in a row) / Exploration (10 % random unread) | Recency (old's fine … fresh only) / Read ratio (ignore … what I finish) / Tag affinity (… my tags rule) / Feed priority / Mix it up (max 3 in a row) / Wildcard (10 % random unread) | settings-row |
| ☐ | alg_weights | PREVIEW · top of your feed | SNEAK PEEK · top of your feed | label |
| ☐ | alg_why | Why you're seeing this | Why this thang's here | heading |
| ☐ | alg_why | Score 1.28 · #2 of 312 | Score 1.28 · #2 of 312 | label |
| ☐ | alg_why | Show less like this / Edit tags | Less of this / Edit tags | button |
| ☐ | alg_tags | Tags / YOURS / FROM THE FEED / SUGGESTED · keyword extraction / + add a tag… | Tags / YOURS / FROM THE FEED / SUGGESTED · keyword extraction / + add a tag… | label |
| ☐ | alg_tags | Suggestions come from the article text (YAKE / TF-IDF over your library), never a server. ✓ keeps one as your tag. | Suggestions come from the article text (YAKE / TF-IDF over your library), never a server. ✓ makes one your tag. | privacy |
| ☐ | alg_tag_weights | Your tags / Weight used by For you, rules and scripts | Your tags / How hard each one hangs in For you, rules and scripts | heading |
| ☐ | alg_rules | My rules / custom.toml · applied top to bottom / ✓ valid · 4 rules | My rules / custom.toml · runs top to bottom / ✓ legit · 4 rules | heading |
| ☐ | alg_rules | Test on feed / Save | Take it for a spin / Lock it in | button |
| ☐ | alg_script | Script · Phase 7.5 · sandboxed, no network/files | Script · Phase 7.5 · sandboxed, no network or files | hint |
| ☐ | alg_script | Run on feed / Use script | Run it on the feed / Use this thang | button |
| ☐ | alg_embed | Smart topics (optional) / A small on-device model groups articles by meaning, so 'more like this' works even without shared words. | Smart topics (optional) / A small model on this phone groups articles by meaning, so 'more like this' works even with no words in common. | heading |
| ☐ | alg_embed | Download: once, from the release page you trust / Runs: only while charging / Privacy: vectors stay on the phone | Download: once, from the release page you trust / Runs: only while chargin' / Privacy: vectors stay on this phone, period | privacy |
| ☐ | alg_embed | Download 25 MB | Grab it (25 MB) | button |
