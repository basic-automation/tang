# Tang copy deck — approved (plus proposed Lowdown-day strings)

All 327 strings approved by the user (324 on 2026-11-24, sheet revision 193; 3 wallpaper-picker strings added 2026-11-24) plus 38 proposed Lowdown-day strings 2026-12-09, pending approval. Voice guide: git history 2af011d.

**Button rule (2026-12-03):** every button says plainly what it does: confirm/cancel, snackbar actions, form submits, sheet buttons and the text-selection toolbar. Titles, empty states, toasts and body lines keep the -ang voice. Menus and settings rows are literal too.


### App popup and long-press
| New | Current | Kind | Where |
|---|---|---|---|
| Tap a switch → straight to that thang. | Tap a switch → its system page. | hint | crates/app/src/popup.rs:42 |
| Network / Sensors / Camera / Microphone / Location / Nearby devices / Notifications / Contacts *(keep as-is: these must match Android's names)* | Network / Sensors / Camera / Microphone / Location / Nearby devices / Notifications / Contacts | permission | crates/core/src/app.rs:292-299 |
| GrapheneOS / only while it's in use | GrapheneOS / while in use | permission | crates/core/src/app.rs:307-308 |
| This app ain't askin' for a dang thang. | No tracked permissions requested. | empty-state | crates/app/src/ui.rs:6189 |
| Tang can't peek into this profile. | Not readable for this profile. | empty-state | crates/app/src/ui.rs:6189 |
| App info | App info | button | crates/app/src/ui.rs:6079 |
| Uninstall | Uninstall | destructive | crates/app/src/ui.rs:6080 |
| Pause | Pause app | button | crates/app/src/ui.rs:6081 |
| Hide | Hide | button | crates/app/src/ui.rs:6082 |
| Open | Open | button | crates/app/src/ui.rs:5930 |
| Widgets | Widgets | button | crates/app/src/ui.rs:5949 |
| Add to home | Add to home | button | crates/app/src/ui.rs:5955 |
| Add to dock | Add to dock | button | crates/app/src/ui.rs:5956 |
| Go on, git! | Remove from home | button | crates/app/src/ui.rs:5957 |
| Remove / App info / Uninstall | Remove / App info / Uninstall | button | crates/app/src/ui.rs:3521-3523 |

### Folders
| New | Current | Kind | Where |
|---|---|---|---|
| Rename | Rename | button | crates/app/src/ui.rs:1607 |
| FOLDER · {} · {} THE GANG | FOLDER · {} · {} APPS | heading | crates/app/src/ui.rs:1659 |
| SWIPE FOR THE REST OF THE GANG | (new: radial folder with more than one page) | hint | crates/app/src/ui.rs RING_PAGES_HINT |
| Open | Open | button | crates/app/src/ui.rs:1660 |
| Rename | Rename | button | crates/app/src/ui.rs:1666 |
| Ungroup | Ungroup | button | crates/app/src/ui.rs:1675 |
| Remove folder… | Remove folder… | destructive | crates/app/src/ui.rs:1687 |
| No room on this thang to break that gang. | Not enough room on this page to ungroup | toast | crates/app/src/ui.rs:1683 |
| Ditch “{}”? | Remove “{}”? | heading | crates/app/src/ui.rs:1706 |
| Its {n} apps hang back. | Its {n} apps stay in the drawer. | hint | crates/app/src/ui.rs:1707 |
| Cancel | Cancel | button | crates/app/src/ui.rs:1710 |
| Remove folder | Remove | destructive | crates/app/src/ui.rs:1714 |
| The Gang | Folder | label | crates/core/src/layout.rs:270 |
| Home | Home | label | crates/core/src/layout.rs:434 |

### Drag and drop
| New | Current | Kind | Where |
|---|---|---|---|
| Pop that thang into {target_name} | Add to {target_name} | hint | crates/app/src/ui.rs:5087 |
| Gang up with {target_name}'s thang. | Make a folder with {target_name} | hint | crates/app/src/ui.rs:5091 |
| Hang out over {target_name}'s thang to start a gang | Hold over {target_name} to make a folder | hint | crates/app/src/ui.rs:5093 |
| Home's packed... Dang! | Home is full | error | crates/app/src/ui.rs:5120 |
| Drop that thang, and {name} joins the gang | Drop to add {name} to the dock | hint | crates/app/src/ui.rs:5130 |
| Dock's full · swap with the {} thang | Dock full · swap with {} | hint | crates/app/src/ui.rs:5136 |
| Drop it in the dock | Drop to add to dock | hint | p4_drag |
| Dock's full · swap with the {} thang | Drop to add Maps to the dock | hint | v2_drag_add |
| Dock's full · swap with the {} thang | Dock full · swap with Camera | hint | v2_drag_swap |
| Camera lands here | Camera lands here | hint | v2_drag_swap |
| Home's packed · sprang back | Home is full · springs back | error | v2_home_full |

### Unpin and pin requests
| New | Current | Kind | Where |
|---|---|---|---|
| Yank {n} app{s} off home? | Unpin {n} app{s}? | heading | crates/app/src/ui.rs:4311 |
| {names} be hangin | They stay in the drawer. {names} | hint | crates/app/src/ui.rs:4312 |
| Unpin | Unpin | destructive | crates/app/src/ui.rs:4322 |
| Put “{}”'s thang on Home? | Add “{}” to Home? | heading | crates/app/src/ui.rs:3126 |
| Add | Add | button | crates/app/src/ui.rs:3135 |
| Tang says who did? | That app isn't in the launcher's list | toast | crates/app/src/ui.rs:3065 |
| The app snatched its shortcut back. Rude. | The app withdrew the shortcut | toast | crates/app/src/ui.rs:3068 |
| The app snatched its widget back. Rude as hell. | The app withdrew the widget | toast | crates/app/src/ui.rs:3088 |

### Widgets, lowdown and wordmark
| New | Current | Kind | Where |
|---|---|---|---|
| Dang, that widget wouldn't. | Couldn't add that widget | toast | crates/app/src/ui.rs:2775 |
| Not a dang widget that dang would. | No widgets installed. | empty-state | crates/app/src/ui.rs:2782 |
| Widget Gang | Widgets | heading | crates/app/src/ui.rs:2804 |
| Done | Done | button | crates/app/src/ui.rs:3007 |
| The Lowdown | AT A GLANCE | heading | crates/app/src/ui.rs:2674 |
| Glance settings | Glance settings | button | crates/app/src/ui.rs:2675 |
| Weather… | Weather… | button | crates/app/src/ui.rs:2680 |
| Remove glance | Remove glance | destructive | crates/app/src/ui.rs:2685 |
| Chargin' · {} % | Charging · {} % | label | crates/core/src/lowdown.rs:136 |
| TANG BANG | TANG WORDMARK | heading | crates/app/src/ui.rs:3192 |
| How big a bang | Size | label | crates/app/src/ui.rs:3227 |
| Edit text | Edit text | button | crates/app/src/ui.rs:3253 |
| Tang | Tang | label | crates/app/src/ui.rs:3257 |
| Widget Gang | Widgets | heading | tw_picker |
| drawn by Tang · wearin' your theme | drawn by Tang · live in this theme | hint | tw_picker |
| 4×1 · min 2×1 · resize both / resize ↔ / The Lowdown · 4×1 · min 2×1 · max 4×2 | 4×1 · min 2×1 · resize both / resize ↔ / At a Glance · 4×1 · min 2×1 · max 4×2 | label | tw_picker |

### Weather
| New | Current | Kind | Where |
|---|---|---|---|
| Weather in the lowdown | Weather in the glance | heading | crates/app/src/ui.rs:2311 |
| Off till you say so. No GPS, no account, no tracking. | Off by default. No GPS, no account, no tracking. | privacy | crates/app/src/ui.rs:2313 |
| Your city stays on this phone. Only its coordinates go out. | Typed city, stored on device. Only its coordinates are sent. | privacy | crates/app/src/ui.rs:2314 |
| Where ya at? | Type a city | hint | crates/app/src/ui.rs:2294 |
| Who the what? Check the spelling, or try a town next door. | No match. Check the spelling, or try a nearby city. | error | crates/app/src/ui.rs:2257 |
| Provider | Provider | settings-row | crates/app/src/ui.rs:2349 |
| Open-Meteo | Open-Meteo | label | crates/app/src/ui.rs:2349 |
| Keyless open API. Sends lat, lon, units. Nothang that's you. | Keyless open API. Request: lat, lon, units. No identifiers. | privacy | crates/app/src/ui.rs:2349 |
| Refresh | Refresh | settings-row | crates/app/src/ui.rs:2350 |
| Every {} h, unmetered | Every {} h, unmetered | label | crates/app/src/ui.rs:2350 |
| Only while chargin' on unmetered. Never wakes your phone. | Charging and unmetered only; never wakes the device. | privacy | crates/app/src/ui.rs:2350 |
| Units | Units | settings-row | crates/app/src/ui.rs:2357 |
| Not now / Turn off | Not now / Turn off | button | crates/app/src/ui.rs:2368 |
| Turn on / Save | Turn on / Save | button | crates/app/src/ui.rs:2383 |
| Feels like {} · High {} · Low {} | Feels {} · High {} · Low {} | label | crates/app/src/ui.rs:2462 |
| Open weather app / Your weather app | Open weather app / Your weather app | button | crates/app/src/ui.rs:2464 |
| Weather settings | Weather settings | button | crates/app/src/ui.rs:2469 |
| Got Clear Skies / 'Bout Pretty / A few thangs up there / Obscured / Cain't See Shit / Drizzlin' / Pourin' / Duh Hell?!? / Showerin' / Who dis is? / Got damn | Clear / Mostly clear / Partly cloudy / Cloudy / Fog / Drizzle / Rain / Snow / Showers / Snow showers / Thunderstorm | label | crates/core/src/weather.rs:117-127 |
| Right now | Now | label | crates/core/src/weather.rs:153 |
| Fresh as hell / Rang in {m} min ago / Rang in {} h ago / Rang in {} d ago | Updated just now / Updated {m} min ago / Updated {} h ago / Updated {} d ago | label | crates/core/src/weather.rs:180 |
| The lowdown on weather | Weather in the glance | heading | p6_weather_optin |
| Off till you say so. No GPS, no account, no tracking. | Off by default. No GPS, no account, no tracking. | privacy | p6_weather_optin |
| Your city stays on this phone. Only its coordinates go out. | Typed city, stored on device. Only its coordinates are sent. | privacy | p6_weather_optin |
| Keyless open API. Sends lat, lon, units. Nothang that's you. | Keyless open API. Request: lat, lon, units. No identifiers. | privacy | p6_weather_optin |
| WorkManager: only while chargin' or unmetered. Never wakes the phone. | WorkManager: charging or unmetered only; never wakes the device. | hint | p6_weather_optin |
| Location / Provider / Refresh / Units | Location / Provider / Refresh / Units | settings-row | p6_weather_optin |
| Not now | Not now | button | p6_weather_optin / alg_embed |
| Turn on | Turn on | button | p6_weather_optin |
| Open weather app / Weather settings | Open weather app / Weather settings | button | p6_weather_sheet |
| Rang in 12 min ago · Open-Meteo | Updated 12 min ago · Open-Meteo | label | p6_weather_sheet |

### Icons
| New | Current | Kind | Where |
|---|---|---|---|
| Icon Gang | Icons | heading | crates/app/src/ui.rs:2614 |
| Original | Original | label | crates/app/src/ui.rs:2615 |
| Icons as they came | App icons as shipped | hint | crates/app/src/ui.rs:2615 |
| Tinted | Tinted | label | crates/app/src/ui.rs:2616 |
| One-color layer in your theme's twang · {} % have one | Monochrome layer in the theme accent · {} % have one | hint | crates/app/src/ui.rs:2597 |
| Icon pack · dresses {n} / {tot} apps | Icon pack · covers {n} / {tot} apps | label | crates/app/src/ui.rs:2618 |
| Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted. | Packs = installed apps exposing an ADW/Nova appfilter. Missing icons fall back to Tinted. | hint | crates/app/src/ui.rs:2624 |
| System / Circle / Squircle / Rounded / Square / Teardrop | System / Circle / Squircle / Rounded / Square / Teardrop | label | crates/app/src/ui.rs:4039 |
| Icon shape | Icon shape | heading | crates/app/src/ui.rs:4468 |
| Icon Gang | Icons | heading | p6_pack_picker |
| Original / Icons as they came; Tinted / One-color layer in your theme's twang · 92 % have one; Icon pack · dresses 41 / 48 apps | Original / App icons as shipped; Tinted / Monochrome layer in the theme accent · 92 % have one; Icon pack · covers 41 / 48 apps | settings-row | p6_pack_picker |
| Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted. | Packs = installed apps exposing an ADW/Nova appfilter. Missing icons fall back to Tinted. | hint | p6_pack_picker |

### Home long-press and Home settings
| New | Current | Kind | Where |
|---|---|---|---|
| Add: The Lowdown | Add: The Lowdown | button | crates/app/src/ui.rs:3864 |
| Add: Tang wordmark | Add: Tang wordmark | button | crates/app/src/ui.rs:3875 |
| Widgets | Widgets | button | crates/app/src/ui.rs:3882 |
| Wallpaper & theme | Wallpaper & theme | button | crates/app/src/ui.rs:3887 |
| Home Shebang | Home settings | heading | crates/app/src/ui.rs:3902 |
| On / Off | On / Off | label | crates/app/src/ui.rs:3934 |
| Grid columns | Grid columns | settings-row | crates/app/src/ui.rs:3950 |
| Home and drawer · labels hide under 40 dp cells | Home and drawer · labels hide below 40 dp cells | hint | crates/app/src/ui.rs:3950 |
| Icons per row | Icons per row | settings-row | crates/app/src/ui.rs:3952 |
| Rows | Rows | settings-row | crates/app/src/ui.rs:3955 |
| Cram 'em ({max}) | Fit ({max}) | label | crates/app/src/ui.rs:4274 |
| GESTURES & FEEDBACK | GESTURES & FEEDBACK | heading | crates/app/src/ui.rs:3974 |
| Haptics | Haptics | settings-row | crates/app/src/ui.rs:3975 |
| Swipe up, the app gang sprangs out | Swipe up for app drawer | settings-row | crates/app/src/ui.rs:3980 |
| Name tags on the home gang | Icon labels | settings-row | crates/app/src/ui.rs (set-labels) |
| Name tags in the drawer & folder gang | Labels in drawer & folders | settings-row | crates/app/src/ui.rs (set-drawer-labels) |
| A–Z rail in drawer | A–Z rail in drawer | settings-row | crates/app/src/ui.rs:3985 |
| Swipe down for notifications | Swipe down for notifications | settings-row | crates/app/src/ui.rs:3990 |
| Notification dots | Notification dots | settings-row | crates/app/src/ui.rs:3995 |
| Allow… | Allow… | button | crates/app/src/ui.rs:3995 |
| The Lowdown | At a Glance | settings-row | crates/app/src/ui.rs:4004 |
| Icon pack | Icon pack | label | crates/app/src/ui.rs:4022 |
| Let Home spin sideways | Allow Home screen rotation | settings-row | crates/app/src/ui.rs:4028 |
| Brang new apps home | Add new apps to Home screen | settings-row | crates/app/src/ui.rs:4034 |
| Call recordings | Call recordings | settings-row | crates/app/src/ui.rs:4046 |
| WHO RUNS THIS THANG | DEFAULT HOME | heading | crates/app/src/ui.rs:4053 |
| Set Tang as default home | Set Tang as default home | settings-row | crates/app/src/ui.rs:4055 |
| Set… | Set… | button | crates/app/src/ui.rs:4055 |
| HIDIN' OUT | HIDDEN APPS | heading | crates/app/src/ui.rs:4061 |
| Nobody's hidin'. Long-press an app → Hide. | No hidden apps. Long-press an app → Hide. | empty-state | crates/app/src/ui.rs:4063 |
| Unhide | Unhide | button | crates/app/src/ui.rs:4071 |
| Home's packed... Dang! Make room before you shrink the dock. | Home is full: make room before shrinking the dock | toast | crates/app/src/ui.rs:3805 |
| Well, hell. Couldn't read config.toml. | Couldn't read config.toml | toast | crates/app/src/ui.rs:3811 |
| Well, hell. Couldn't write config.toml. | Couldn't write config.toml | toast | crates/app/src/ui.rs:3817 |
| Couldn't unhide that thang. Edit search.hidden in config.toml by hand. | Couldn't unhide: edit search.hidden in config.toml by hand | toast | crates/app/src/ui.rs:3824 |
| Couldn't hide that thang. config.toml won't open. | Couldn't hide: config.toml can't be read | toast | crates/app/src/ui.rs:5307 |
| Couldn't hide that thang. config.toml won't save. Dang! | Couldn't hide: config.toml can't be written | toast | crates/app/src/ui.rs:5317 |
| Couldn't hide that thang. Add it to search.hidden in config.toml by hand. | Couldn't hide: add it to search.hidden in config.toml by hand | toast | crates/app/src/ui.rs:5327 |
| couldn't slot that thang in safe; add it to search.hidden by hand | could not place the entry safely; add it to search.hidden by hand | error | crates/core/src/menu.rs:95 |
| Home Shebang | Home settings | heading | v2_settings |
| Dock icons per row / Dock rows / Haptics / Swipe up for the app gang / Default home app | Dock icons per row / Dock rows / Haptics / Swipe up opens drawer / Default home app | settings-row | v2_settings |
| Set Tang | Set Tang | button | v2_settings |
| Follows Android's touch-feedback switch too. | Follows the system touch-feedback setting too. | hint | v2_settings |
| HOME / Add: The Lowdown / Add: Tang wordmark / Wallpaper & theme / Edit workspaces / Home settings | HOME / Add: The Lowdown / Add: Tang wordmark / Wallpaper & theme / Edit workspaces / Home settings | button | p6_edit_menu |
| The Lowdown / Glance settings / Weather… / Remove glance | AT A GLANCE / Glance settings / Weather… / Remove glance | button | p6_longpress |

### Drawer and search
| New | Current | Kind | Where |
|---|---|---|---|
| Do that thang… / Filter apps… | Search apps… / Filter apps… | hint | crates/app/src/ui.rs:6591 |
| Not a damn thang. | No apps match | empty-state | crates/app/src/ui.rs:4818 |
| Check T9 mode, or ask the web. | Check T9 mode, or search the web for it. | hint | crates/app/src/ui.rs:4819 |
| Search the web ↗ | Search the web ↗ | button | crates/app/src/ui.rs:4828 |
| {match_count} apps left in the gang · Enter opens the first | Filtering {match_count} apps by name · Enter opens the first | hint | crates/app/src/ui.rs:4918 |
| Role reason words (browser, email, calendar, contacts, maps, messages, music, files, weather, store, ...) shown as "Firefox · browser" *(keep as-is: people search by them)* | Role reason words (browser, email, calendar, contacts, maps, messages, music, files, weather, store, ...) shown as "Firefox · browser" | label | crates/core/src/app.rs:402-419 |
| Personal / Work / Private | Personal / Work / Private | label | crates/app/src/ui.rs:4531-4533 |
| Pause work apps / Turn on work apps | Pause work apps / Turn on work apps | button | crates/app/src/ui.rs:4556 |
| Work apps won't budge. Make Tang your home first. | Couldn't change work apps (Tang must be the default home) | toast | crates/app/src/ui.rs:4562 |
| Unlock private space | Unlock private space | button | crates/app/src/ui.rs:4574 |
| Lock private space | Lock private space | button | crates/core/src/profiles.rs:27 |
| Stash won't budge. Dang! | Couldn't change private space | toast | crates/app/src/ui.rs:4577 |
| End session | End session | button | crates/core/src/profiles.rs:29 |
| Users › | Users › | label | crates/app/src/ui.rs:5782 |
| Tang crashed a few times, so here's the plain list. We'll fix our shit. | Tang hit a crash loop, so this is the plain app list. | error | crates/app/src/ui.rs:4375 |
| Give Tang another go | Try the normal home | button | crates/app/src/ui.rs:4377 |
| Nothang matches “…” / Check T9 mode, or ask the web. | No apps match “…” / Check T9 mode, or search the web for it. | empty-state | drawer2 |
| Search the web ↗ | Search the web ↗ | button | drawer2 |
| Do that thang… | Search apps… | hint | pill_body |
| THE REGULARS | FREQUENT | label | p5_search_first |
| >theme ‹name› / Swap the twang quick; >settings ‹page› / Jump to a Settings page (wifi, battery…) | >theme ‹name› / Switch theme instantly; >settings ‹page› / Open a Settings page (wifi, battery…) | hint | p5_palette (call sites 3918-3920) |
| ❯ find a thang or >command▏ | ❯ search or >command▏ | hint | p5_minimal |
| ~85 settings shortcut titles (Exploit protection, Auto reboot, USB-C port, Duress password, Wi-Fi, Bluetooth, Display, Dark theme, Battery, Default home app, Permission manager, ...) *(keep as-is: must match GrapheneOS and search)* | ~85 settings shortcut titles (Exploit protection, Auto reboot, USB-C port, Duress password, Wi-Fi, Bluetooth, Display, Dark theme, Battery, Default home app, Permission manager, ...) | label | crates/core/data/settings_catalog.toml:5-685 |

### Call recordings
| New | Current | Kind | Where |
|---|---|---|---|
| Find a name, number or note… | Search name, number or note… | hint | crates/app/src/rec_view.rs:917 |
| Tang · {} | Tang · {} | heading | crates/app/src/rec_view.rs:694 |
| Storage & cleanup | Storage & cleanup | button | crates/app/src/rec_view.rs:824 |
| Access | Access | button | crates/app/src/rec_view.rs:830 |
| The whole gang / Contacts / Strangers | All / Contacts / Unknown | label | crates/core/src/recordings.rs:340-342 |
| Review | Review | button | crates/app/src/rec_view.rs:975 |
| Not a dang call on tape. {source} | No call recordings yet. {source} | empty-state | crates/app/src/rec_view.rs:1009 |
| Nothang matches. | Nothing matches. | empty-state | crates/app/src/rec_view.rs:1011 |
| Retry | Retry | button | crates/app/src/rec_view.rs:1034 |
| The Phone app stashes recordings in {}. | The Phone app saves recordings to {}. | hint | crates/app/src/rec_view.rs:112 |
| Tang reads call recordings from Samsung, OnePlus / Oppo / Realme and Xiaomi phone apps (Recordings/Call, Recordings/Call Recordings, MIUI/sound_recorder/call_rec), or a folder you pick. Google Phone hoards its recordings, so Tang can't show 'em. | Tang reads call recordings saved by Samsung, OnePlus / Oppo / Realme and Xiaomi phone apps (Recordings/Call, Recordings/Call Recordings, MIUI/sound_recorder/call_rec), or a folder you pick. Google Phone keeps its recordings private to itself: they can't be shown here. | hint | crates/app/src/rec_view.rs:114 |
| Mon..Sun / Jan..Dec / Today / Yesterday | Mon..Sun / Jan..Dec / Today / Yesterday | label | crates/core/src/recordings.rs:381-391 |
| Stranger | Unknown | label | crates/core/src/recordings.rs:273 |
| number's hidin' | withheld number | label | crates/core/src/recordings.rs:597 |
| not in the gang | not in contacts | label | crates/core/src/recordings.rs:599 |
| call on tape · {} · {} | call recording · {} · {} | label | crates/core/src/recordings.rs:588 |
| Share | Share | button | crates/app/src/rec_view.rs:1090 |
| Delete | Move to trash | destructive | crates/app/src/rec_view.rs:1096 |
| Note / Open in… / Delete | Note / Open in… / Delete | button | crates/app/src/rec_view.rs:1327 |
| Jot sumthang, Enter saves it | Type a note, Enter to save | hint | crates/app/src/rec_view.rs:1398 |
| Dang, that thang won't play. | Couldn't play this recording. | error | crates/app/src/rec_view.rs:523 |
| Trashin' needs “Allow all audio” (⋮ → Access). | Moving to trash needs “Allow all audio” (⋮ → Access). | error | crates/app/src/rec_view.rs:570 |
| Android said hell no to the trash. | Android refused the trash request. | error | crates/app/src/rec_view.rs:577 |
| Allow all audio… / Pick a folder… / Pick another folder… / Done | Allow all audio… / Choose folder… / Choose another folder… / Done | button | crates/app/src/rec_view.rs:1474 |
| Allow all audio | Allow all audio | permission | crates/app/src/rec_view.rs:1519 |
| Recommended. Read-only access to audio files (music too). Tang only looks in the call recordings folder and never uploads a thang. | Recommended. Read-only access to audio files (music included); Tang only lists the call recordings folder and never uploads anything. | privacy | crates/app/src/rec_view.rs:1520 |
| Grant one folder only | Grant one folder only | permission | crates/app/src/rec_view.rs:1532 |
| Extra twang | Optional | heading | crates/app/src/rec_view.rs:1542 |
| Show contact names | Show contact names | settings-row | crates/app/src/rec_view.rs:1543 |
| Contacts permission · names instead of numbers | Contacts permission · names instead of numbers | permission | crates/app/src/rec_view.rs:1543 |
| Show who rang who | Show call direction | settings-row | crates/app/src/rec_view.rs:1554 |
| Call log permission · matched by time and number | Call log permission · matched by time and number | permission | crates/app/src/rec_view.rs:1554 |
| Recording laws differ by place. GrapheneOS leaves tellin' the other party to you. | Recording laws differ by place. GrapheneOS leaves informing the other party to you. | privacy | crates/app/src/rec_view.rs:1574 |
| Older than 90 days / Strangers / Contacts | Older than 90 days / Unknown numbers / Contacts | label | crates/app/src/rec_view.rs:1613 |
| Older than 90 days / Strangers, under 1 min / Doubles (same call, two formats) | Older than 90 days / Unknown numbers, under 1 min / Duplicates (same call, two formats) | label | crates/core/src/recordings.rs:489-491 |
| nothang here | none found | empty-state | crates/app/src/rec_view.rs:1637 |
| Holler about old recordings | Remind me to review old recordings | settings-row | crates/app/src/rec_view.rs:1692 |
| Tang never deletes a thang on its own. Every cleanup ends at Android's trash prompt, and you got 30 days to get it back. | Tang never deletes on its own: every cleanup ends in Android's trash confirmation (recoverable for 30 days). | privacy | crates/app/src/rec_view.rs:1706 |
| Recording settings (Phone app) ↗ | Recording settings (Phone app) ↗ | button | crates/app/src/rec_view.rs:1723 |
| Recordings / Call recordings / 143 on tape · 412 MB | Recordings / Call recordings / 143 recordings · 412 MB | heading | pages_recordings / rec_header |
| All / Contacts / Unknown / Long hauls > 10 min | All / Contacts / Unknown / Long > 10 min | button | rec_list |
| not in the gang | not in contacts | label | rec_row |
| 1.5× / Share / Open in… / Note / Delete | 1.5× / Share / Open in… / Note / Delete | button | rec_row |
| Find a name, number or note… | Search name, number or note… | hint | cr_list |
| 3 picked / Share / Move to trash | 3 selected / Share / Move to trash | destructive | cr_select |
| The Phone app stashes recordings in Recordings/CallRecordings. Tang shows 'em, plays 'em and tidies 'em up. | The Phone app saves recordings to Recordings/CallRecordings. Tang can show, play and tidy them up. | permission | cr_access |
| Grant this folder only / Recommended. Pick Recordings/CallRecordings in Android's picker. Tang sees nothang else. | Grant this folder only / Recommended. You pick Recordings/CallRecordings in the system picker; Tang sees nothing else. | permission | cr_access |
| Allow all audio / Reads all audio on the phone (music too). Easier, but wider. | Allow all audio / Read all audio on the phone (music included). Simpler, broader. | permission | cr_access |
| EXTRA TWANG / Show contact names (Contacts permission · names instead of numbers) / Show who rang who (Call log permission · matched by time and number) | OPTIONAL / Show contact names (Contacts permission · names instead of numbers) / Show call direction (Call log permission · matched by time and number) | permission | cr_access |
| Recording laws differ by place. GrapheneOS leaves tellin' the other party to you. | Recording laws differ by place. GrapheneOS leaves informing the other party to you. | hint | cr_access |
| Pick a folder… | Choose folder… | button | cr_access |
| Storage & cleanup / 412 MB in 143 on tape | Storage & cleanup / 412 MB in 143 recordings | heading | cr_cleanup |
| Older than 90 days / Strangers, under 1 min / Doubles (same call, two formats) · nothang here | Older than 90 days / Unknown numbers, under 1 min / Duplicates (same call, two formats) · none found | settings-row | cr_cleanup |
| Review | Review | button | cr_cleanup |
| Holler about old recordings | Remind me to review old recordings | settings-row | cr_cleanup |
| Tang never deletes a thang on its own. Every cleanup ends at Android's trash prompt, and you got 30 days to get it back. | Tang never deletes on its own: every cleanup ends in Android's trash confirmation (recoverable for 30 days). | destructive | cr_cleanup |
| Recording settings (Phone app) ↗ | Recording settings (Phone app) ↗ | button | cr_cleanup |

### Android manifest
| New | Current | Kind | Where |
|---|---|---|---|
| Tang | Launcher | label | android/AndroidManifest.xml:49 |
| Notification dots | Notification dots | permission | android/AndroidManifest.xml:82 |

### Setup
| New | Current | Kind | Where |
|---|---|---|---|
| A home screen with a sticker for a soul. | A home screen with a sticker for a soul. | heading | su_welcome |
| Private from the jump. No account, no tracking, nothang leaves this phone unless you say so. | Private by default: no account, no tracking, nothing leaves the phone unless you turn it on. | privacy | su_welcome |
| Let's set up | Let's set up | button | su_welcome |
| Make Tang your home | Make Tang your home | heading | su_default |
| Android asks once. Changed your mind? Settings → Apps → Default apps. | Android asks once. You can switch back any time in Settings → Apps → Default apps. | hint | su_default |
| Set as home | Set as home | button | su_default |
| Pick your twang | Pick a look | heading | su_theme |
| Colours come off the wallpaper. Change 'em per workspace whenever. | Colours come from the wallpaper. Change it later per workspace. | hint | su_theme |
| Use Chevron | Use Chevron | button | su_theme |
| Extra twang (all optional) | Extras (all optional) | heading | su_extras |
| Each one asks permission when you flip it on. Skip 'em all if you want. | Each asks its own permission when you turn it on. Skip them all if you like. | permission | su_extras |
| Calendar in the lowdown / your next thang under the date | Calendar in the glance / next event under the date | settings-row | su_extras |
| Weather / a typed city, no GPS | Weather / typed city, no GPS | settings-row | su_extras |
| Notification dots / needs notification access | Notification dots / notification access | settings-row | su_extras |
| Feed (−1 page) / RSS you pick | Feed (−1 page) / RSS you choose | settings-row | su_extras |
| Continue | Continue | button | su_extras / su_spaces |
| Workspaces | Workspaces | heading | su_spaces |
| A home for every part of your day. Start with one, add more whenever. | Separate homes for parts of your day. Start with one; add more any time. | hint | su_spaces |
| + name your own | + name your own | button | su_spaces |
| Dang, / don't be a Wang. / This is / Tang! / Slap an app / on this Thang! | Dang, / don't be a Wang. / This is / Tang! / Slap an app / on this Thang! | heading | su_reveal |
| Show me home | Show me home | button | su_reveal |
| Lookin' bare. Long-press an app, slap it here. | Drop to add · long-press an app in the drawer | empty-state | su_home |

### Pages and workspaces
| New | Current | Kind | Where |
|---|---|---|---|
| Pages | Pages | heading | pages_edit |
| Work · 4 pages · home hangs on page 2 | Work · 4 pages · home is page 2 | label | pages_edit |
| Add page | Add page | button | pages_edit |
| Drag a page to shuffle · ✕ ditches it (its apps hang back in the drawer) · ⌂ makes it this workspace's home page | Drag a page to reorder · ✕ removes it (its apps go to the drawer) · ⌂ makes it this workspace's home page | hint | pages_edit |
| Done | Done | button | pages_edit |
| Brang in a page | Add a page | heading | pages_edit |
| Icon grid / A blank grid. Drop apps, folders and widgets on that thang. | Icon grid / An empty grid; drop apps, folders and widgets on it. | settings-row | pages_edit |
| Feed / Your RSS and Atom feeds, Discover-style, minus the creep. | Feed / Your RSS and Atom feeds, Discover-style. | settings-row | pages_edit |
| Can't yet: no calls on tape. Turn on call recording in Phone → Settings. | Unavailable: no call recordings found yet. Turn on call recording in Phone → Settings. | empty-state | pages_edit |
| Ditch this page? | Remove this page? | heading | pages_remove_confirm |
| 6 apps and 1 folder hang back in the drawer. The clock widget gets the boot. | 6 apps and 1 folder move to the drawer. The clock widget on it is removed. | destructive | pages_remove_confirm |
| Cancel | Cancel | button | pages_remove_confirm |
| Remove folder | Remove | destructive | pages_remove_confirm |
| Wrangle workspaces | Edit workspaces | heading | p5_workspace_edit |
| Drag to shuffle · tap a name to rename | Drag to reorder · tap a name to rename | hint | p5_workspace_edit |
| +  New workspace | +  New workspace | button | p5_workspace_edit |
| Default / Rename | Default / Rename | button | p5_workspace_edit |
| Every workspace can have its own twang | Each workspace can use its own theme | hint | tb_edit |
| Icons: tinted / Icons: original / default | Icons: tinted / Icons: original / default | label | tb_edit |
| Twang | Theme | heading | p5_theme_picker / tb_picker |
| auto · straight off the wallpaper | auto · from wallpaper | label | p5_theme_picker |
| Import desktop theme (colors.toml)… | Import desktop theme (colors.toml)… | button | p5_theme_picker |
| Colours, wallpaper and icons, the whole thang | Colours, wallpaper and icons together | hint | tb_picker |
| Import Omarchy theme folder… | Import Omarchy theme folder… | button | tb_picker |
| Set as lock screen wallpaper | Set as lock screen wallpaper | button | crates/app/src/edit_view.rs (pick-syswall-lock) |

### Feed
| New | Current | Kind | Where |
|---|---|---|---|
| Feed / rang in 4 min ago | Feed / updated 4 min ago | heading | feed_header |
| Mark unread / Open in browser / Share / Mute feed | Mark unread / Open in browser / Share / Mute feed | button | p7_longpress |
| Open in Vanadium | Open in Vanadium | button | p7_reader |
| Feed the feed | Add to your feed | heading | p7_add_menu |
| Add a feed by URL / Paste a site or feed address; Tang sniffs out the feed | Add a feed by URL / Paste a site or feed address; Tang finds the feed | settings-row | p7_add_menu |
| Browse curated lists / Community lists on GitHub, fetched only when you ask | Browse curated lists / Community lists on GitHub, opened only when you ask | settings-row | p7_add_menu |
| Add a list from Git / Any GitHub / GitLab / Codeberg repo or OPML URL | Add a list from Git / Any GitHub / GitLab / Codeberg repo or OPML URL | settings-row | p7_add_menu |
| Import OPML file / Brang it from another reader | Import OPML file / From another reader | settings-row | p7_add_menu |
| Site or feed address. HTTPS only. No sketchy shit. | Site or feed address. HTTPS only. | hint | p7_add_url |
| FOUND ON THIS SITE / SNEAK PEEK / Tag | FOUND ON THIS SITE / PREVIEW / Tag | label | p7_add_url |
| Subscribe | Subscribe | button | p7_add_url |
| Browse lists | Browse lists | heading | p7_curated |
| Fetched from raw.githubusercontent.com / your Git host only while this sheet's open. Nothang else goes out. | Fetched from raw.githubusercontent.com / your Git host only while this sheet is open. Nothing else is sent. | privacy | p7_curated |
| +  Add a list from Git… | +  Add a list from Git… | button | p7_curated |
| Grab the whole gang / 3 picked / hangin' on | Select all / 3 selected / subscribed | label | p7_list_detail |
| Add 3 feeds · tag Tech | Add 3 feeds · tag Tech | button | p7_list_detail |
| GitHub, GitLab, Codeberg or any HTTPS Git host. Tang reads the repo's .opml files (or a direct OPML URL). | GitHub, GitLab, Codeberg or any HTTPS Git host. Tang reads the repo's .opml files (or a direct OPML URL). | hint | p7_add_git |
| FOUND IN THIS REPO / Keep in sync | FOUND IN THIS REPO / Keep in sync | settings-row | p7_add_git |
| Re-reads the list when you open Browse lists, never behind your back. New feeds get offered, never slipped in. | Re-reads the list when you open Browse lists (never in the background). New feeds are offered, never auto-added. | privacy | p7_add_git |
| Add list | Add list | button | p7_add_git |
| Your feed gang / 23 feeds · 3 lists / LISTS / shushed / busted: TLS · last ok 3 d | Your feeds / 23 feeds · 3 lists / LISTS / muted / error: TLS · last ok 3 d | heading | p7_manage |
| Not a dang feed yet / Add one by URL, pick from a curated list, or brang your own list from Git. | No feeds yet / Add one by URL, pick from a curated list, or add your own list from Git. | empty-state | p7_states |
| Add feeds | Add feeds | button | p7_states |
| Offline · showin' the stash / Last rang in 2 h ago. Pull to retry when you're back online. | Offline · showing cached / Last refreshed 2 h ago. Pull to retry when you're back online. | error | p7_states |
| … ain't answerin'. Dang! / TLS error · last worked 3 days ago · tryin' again, slower each time | … can't be reached / TLS error · last success 3 days ago · retrying with backoff | error | p7_states |
| Open feed settings | Open feed settings | button | p7_states |

### Feed sorting
| New | Current | Kind | Where |
|---|---|---|---|
| Sort your feed / Everythang gets scored on this phone. Nothang about your reading leaves it. | Sort your feed / Everything is scored on this phone. Nothing about your reading leaves it. | privacy | alg_picker |
| Latest / Newest first; Unread first / Fresh stuff up, read stuff sinks; Balanced / Takes turns so loud sites can't bury quiet ones; For you / Read time + your tags, fading with age; Digest / Top 5 per tag, twice a day; My rules | Latest / Newest first; Unread first / Recency, read items sink; Balanced / Rotates feeds so busy sites can't bury quiet ones; For you / Read time + your tags, fading with age; Digest / Top 5 per tag, twice a day; My rules | settings-row | alg_picker |
| Edit / +  New rules file  ·  Import… | Edit / +  New rules file  ·  Import… | button | alg_picker |
| For you / Weights · changes hit live | For you / Weights · changes apply live | heading | alg_weights |
| Recency (old's fine … fresh only) / Read ratio (ignore … what I finish) / Tag affinity (… my tags rule) / Feed priority / Mix it up (max 3 in a row) / Wildcard (10 % random unread) | Recency (older ok … fresh only) / Read ratio (ignore … what I finish) / Tag affinity (… my tags rule) / Feed priority / Diversity (max 3 in a row) / Exploration (10 % random unread) | settings-row | alg_weights |
| SNEAK PEEK · top of your feed | PREVIEW · top of your feed | label | alg_weights |
| Why this thang's here | Why you're seeing this | heading | alg_why |
| Score 1.28 · #2 of 312 | Score 1.28 · #2 of 312 | label | alg_why |
| Show less like this / Edit tags | Show less like this / Edit tags | button | alg_why |
| Tags / YOURS / FROM THE FEED / SUGGESTED · keyword extraction / + add a tag… | Tags / YOURS / FROM THE FEED / SUGGESTED · keyword extraction / + add a tag… | label | alg_tags |
| Suggestions come from the article text (YAKE / TF-IDF over your library), never a server. ✓ makes one your tag. | Suggestions come from the article text (YAKE / TF-IDF over your library), never a server. ✓ keeps one as your tag. | privacy | alg_tags |
| Your tags / How hard each hangs in For you, rules and scripts | Your tags / Weight used by For you, rules and scripts | heading | alg_tag_weights |
| My rules / custom.toml · runs top to bottom / ✓ legit · 4 rules | My rules / custom.toml · applied top to bottom / ✓ valid · 4 rules | heading | alg_rules |
| Test on feed / Save | Test on feed / Save | button | alg_rules |
| Script · Phase 7.5 · sandboxed, no network or files | Script · Phase 7.5 · sandboxed, no network/files | hint | alg_script |
| Run it on the feed / Use script | Run on feed / Use script | button | alg_script |
| Smart topics (optional) / A small model on this phone groups articles by meaning, so 'more like this' works with no words in common. | Smart topics (optional) / A small on-device model groups articles by meaning, so 'more like this' works even without shared words. | heading | alg_embed |
| Download: once, from the release page you trust / Runs: only while chargin' / Privacy: vectors stay on this phone, period | Download: once, from the release page you trust / Runs: only while charging / Privacy: vectors stay on the phone | privacy | alg_embed |
| Download 25 MB | Download 25 MB | button | alg_embed |

## Folders · radial (motion-polish 3R)

| New | Current | Kind | Where |
|---|---|---|---|
| SWIPE FOR THE REST OF THE GANG | — (new) | hint | rf_pages |

### Text fields (docs/design/text-fields.md §6.7)
| New | Current | Kind | Where |
|---|---|---|---|
| Cut | Cut | button | crates/ui/src/text_field.rs toolbar_label |
| Copy | Copy | button | crates/ui/src/text_field.rs toolbar_label |
| Paste | Paste | button | crates/ui/src/text_field.rs toolbar_label |
| Select all | Select all | button | crates/ui/src/text_field.rs toolbar_label |
| Yanked it, bang! | (new: after Cut) | toast | crates/ui/src/text_field.rs toast::CUT |
| Snagged, the clipboard sang! | (new: after Copy; skipped on Android 13+) | toast | crates/ui/src/text_field.rs toast::COPY |
| Clipboard's empty, dang. | (new: Paste guard) | toast | crates/ui/src/text_field.rs toast::EMPTY_CLIP |
| Too long, it went clang. Trimmed it, mang. | (new: over the cap) | toast | crates/ui/src/text_field.rs toast::TRIMMED |
| Cut / Copy / Paste / Select all *(screen-reader labels stay plain)* | — | a11y | crates/core/src/a11y.rs TF_* |

### The Lowdown — day (proposed 2026-12-09, pending approval)

| New | Current | Kind | Where |
|---|---|---|---|
| The Lowdown — day | — | heading | pending · Phase 9 · tang_widgets.rs lowdown header |
| Your day in the lowdown | — | heading | pending · Phase 9 · lowdown settings sheet |
| Mornin' brief | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| Evenin' look-ahead | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| Leave-by buffer | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| Your day stays on this phone — no cloud thang | — | privacy | pending · Phase 9 · lowdown_settings.rs |
| Summarize with on-device AI | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| Calendars to show | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| Smart picks | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| Not this thang | — | button | pending · Phase 9 · long-press menu |
| Forget mutes | — | settings-row | pending · Phase 9 · lowdown_settings.rs |
| | | | |
| **Headline (2×1)** | | | |
| Standup in 24 min | — | headline | pending · Phase 9 · NextUp headline |
| Standup's on, go bang | — | headline | pending · Phase 9 · Now headline |
| Leave by 8:40 | — | headline | pending · Phase 9 · LeaveBy headline |
| 3 thangs today, first at 9 | — | headline | pending · Phase 9 · DayBrief headline |
| Free till 2 — catch that hang | — | headline | pending · Phase 9 · Between headline |
| Day's done — no more thangs | — | headline | pending · Phase 9 · Tomorrow headline |
| All day: Mom's birthday | — | chip | pending · Phase 9 · AllDay chip |
| 2 events clash | — | chip | pending · Phase 9 · Clash chip |
| 2 reads for your 3pm | — | chip | pending · Phase 9 · Related chip (smart) |
| 7:00 AM alarm | — | label | pending · Phase 9 · Alarm candidate |
| Chargin' · 45 % | — | label | pending · Phase 9 · Battery candidate |
| 12° · Rain at 5 | — | label | pending · Phase 9 · WeatherTurn candidate |
| Fri, Nov 28 | — | label | pending · Phase 9 · Date candidate (Phase 6 fallback) |
| | | | |
| **Line 2 (4×2)** | | | |
| 9:00 – 10:00 · Room 3 · Leave by 8:40 | — | hint | pending · Phase 9 · NextUp line 2 |
| then Design review at 11 | — | hint | pending · Phase 9 · Now line 2 |
| Today's biggest gap: weather turn | — | hint | pending · Phase 9 · DayBrief line 2 |
| Next: Standup at 11 · one Digest read | — | hint | pending · Phase 9 · Between line 2 |
| Tomorrow: 8:30 kickoff · alarm 7 AM | — | hint | pending · Phase 9 · Tomorrow line 2 |
| All day on Mom's birthday | — | chip | pending · Phase 9 · AllDay line 2 |
| | | | |
| **Weather turn (4×1)** | | | |
| 12° · feels like 9° | — | label | pending · Phase 9 · WeatherTurn 4×1 |
| A few thangs up there / Clear Skies / Drizzlin' | — | label | pending · Phase 9 · WeatherTurn sky (see weather.rs) |
| Rang in 12 min ago · Open-Meteo | — | label | pending · Phase 9 · WeatherTurn age (dup of approved p6_weather_sheet string; do not double-count at approval) |
| | | | |
| **Size fallbacks** | | | |
| 2×1: headline only · fits every candidate above | — | fit | pending · Phase 9 · fit(cols=2) |
| 4×1: headline + weather (WeatherTurn replaces headline weather) | — | fit | pending · Phase 9 · fit(cols=4) |
| 4×2: headline + line 2 (details, chips, next event) | — | fit | pending · Phase 9 · fit(rows=2) |
| Long date in headline: weather gives way before date shortens | — | fit | pending · Phase 9 · fit_weather_before_date |
