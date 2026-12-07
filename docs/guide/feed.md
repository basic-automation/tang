# Feed

A Feed page is an RSS and Atom reader. Tang ranks articles on the phone, and
nothing about what you read leaves it. Each Feed page keeps its own
settings, so you can have a quiet "Morning" page and a firehose "Tech" page side
by side.

## Adding sources ("Feed the feed")

- **"Add a feed by URL"**:
  - HTTPS only.
  - Give it a site's address and Tang finds the feed. It checks the page's
    `<link rel="alternate">` first, then 23 common feed paths.
- **"Browse curated lists"**:
  - Categories from the open *awesome-rss-feeds* collection.
  - Fetched from GitHub only while the sheet is open.
- **"Add a list from Git"**:
  - A GitHub, GitLab or Codeberg repo, or any `.opml` URL.
  - Turn on "Keep in sync" to follow changes to the list.
- **"Import OPML file"**. OPML groups become tags.
- **"Export OPML"** shares `Tang feeds.opml`.

**Per source** (in "Manage feeds"):
- Rename
- Re-tag
- Mute or Unmute
- "Refresh interval floor"
- "Open articles in" (Reader view or your browser)
- "Remove feed"

Heavy refreshes wait for an unmetered network.

## Sorting ("Sort the gang")

| Mode | What it does |
|---|---|
| Latest | Newest first (the default) |
| Unread first | Unread first, then newest |
| Balanced | Recency, mixed so one busy source can't flood the page |
| For you | Weighted scoring you control |
| Digest | Top 5 per tag, twice a day |
| Rules | A TOML rule file |
| Script | A Rhai function |

**For you** weights:
- Recency
- Read ratio
- Tag affinity
- Feed priority
- Mix it up
- Wildcard

Each tag also gets its own weight from −3 to +3.

**Rules** run top to bottom over a base sort order. Each rule matches on
`tag`, `source`, `age_lt` (`30m`, `6h`, `2d` or seconds) or
`read_ratio_feed_gt`, and then can `add` to the score, `mul` (multiply) it or
`hide` the article:

```toml
base = "for_you"

[[rule]]
if = { tag = "rust" }
add = 0.5

[[rule]]
if = { source = "example.com", age_lt = "6h" }
mul = 0.5

[[rule]]
if = { read_ratio_feed_gt = 0.8 }
hide = true
```

**Script** mode runs `fn score(a, me)` in Rhai for each article. A bigger
number ranks higher. Returning `()` hides the article.

- **`a`** (the article): `title`, `words`, `tags` (array), `feed` (title),
  `age` (hours), `read` and `link`.
- **`me`** (you):
  - `recency`: 0–1, the For you decay
  - `read_ratio`: your finish rate for this feed, 0.5 when unknown
  - `priority`: the feed's priority, −2 to +2
  - `weight("tag")`: −3 to +3
- **`hour()`**: the local hour, 0–23.

Scripts are sandboxed: there are no imports, files, sockets or clock, apart
from `hour()`. Each article gets a budget of 50,000 operations.

```rhai
fn score(a, me) {
    let s = me.recency;
    for t in a.tags { s += me.weight(t) * 0.25; }
    s += (me.read_ratio - 0.5) * 0.6;
    if a.words > 3000 && hour() < 18 { s -= 0.4; }   // save long reads for the evening
    s
}
```

**On each card** (long-press):
- Mark as read or unread
- Open in browser
- Share link
- "Why this is in your feed"
- "Show similar articles"
- Edit tags
- "Hide this and show fewer like it"
- "Manage source"

## Reading

**Reader settings**
- **"Page tang"**: Wallpaper, Paper, Sepia, Dusk or Night.
- **"Letter gang"** (font):
  - Tang mono
  - Serif swang
  - Sans sprang
  - Hyperlegible
  - OpenDyslexic
- **Size**.
- **"Breathing room"**: Compact, Normal or Airy.
- **Margins**: Narrow or Wide.

**Page options**
- "Mark read on scroll past"
- "Load images on mobile data"
- "Card size" (Large or Compact)
- "Reading speed", which drives the reading-time estimates (230 wpm until
  you change it)

## Read aloud

- **Default voice**: your phone's own offline text-to-speech.
- **The Tang voice** is an optional, higher-quality on-device voice:
  - About 110 MB, downloaded over Wi-Fi only and checked against pinned
    SHA-256 hashes.
  - 28 English voices (American and British, female and male), each with a
    "Hear it" preview.
- **Speed**: 0.1× to 4×.
- **Code blocks** are skipped unless you turn on "Read code blocks aloud".
- **Text clean-up**: maths, prices and acronyms are spoken as words.
- **Controls**: previous and next sentence, pause and play, and the text
  follows along.
- **Screen off**: playback keeps going through the media session.

## Smart topics

An opt-in model of about 23 MB (all-MiniLM-L6-v2, int8) that runs on the
phone.

- **When it runs**: it embeds new articles straight away while charging, and
  about hourly on battery (never when the battery is low).
- **What it adds**:
  - "More like this"
  - "Show similar articles"
  - "TOPICS FOUND IN YOUR LIBRARY"
- **Turning it off** deletes the model and every vector.

## Starting over

There are three levels:

- **"Clear articles"** removes downloaded articles.
- **"Reset what Tang learned"** clears the For you learning.
- **"Reset the Feed completely"** does both, plus everything else the Feed
  stored.

Feed page settings stay on the phone and are not part of the settings export.
