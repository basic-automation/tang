# The Lowdown, weather and calendars

## The Lowdown

One widget that tells you what's next. How much it shows depends on its size:

- **1 row**: the headline, plus the weather when the widget is 4 or more
  columns wide.
- **2 rows**: adds the detail line.
- **2 columns wide**: the date is shortened.

**Headline**: the date. When an event starts within 60 minutes, it switches
to "‹event› in N min", then "now".

**Details**, each shown only when it applies:
- The event's time and place.
- An alarm in the next 12 hours.
- While charging: "Chargin' · N % · full by HH:MM".
- Battery at 20% or below.
- Weather, with its age when older than 3 hours.

Each part is tappable and opens the app or screen it came from.

## Weather

Weather is off until you turn on "Weather in the Lowdown".

- **Source**: Open-Meteo. There's no key and no account.
- **Location**: a city you type in. Tang never reads your GPS.
- **Units**: °C or °F.
- **Refresh**: every 2, 4 or 6 hours. It refreshes in the background only
  while charging on an unmetered network, and also when you look at stale
  weather.

The **Radar** page type is described in
[Home, pages and gestures](home-and-gestures.md).

## Calendars ("Calendars — the whole gang")

**Device calendars**: anything synced through an Android account, such as
Google, Exchange/Outlook, Samsung or a CalDAV app.

**ICS links**: Proton, iCloud, Fastmail, Nextcloud, or any calendar that
publishes an ICS feed.
- Links must be `https://`. `webcal://` and `webcals://` links are converted
  to https for you.
- Links are kept in the Android Keystore and refreshed every N hours on
  Wi-Fi.

**Per calendar**:
- "Show in the Lowdown"
- Name
- Colour

The first event reading asks for calendar permission, once.
