# Home, pages and gestures

## The grid

| Setting | Range | Default |
|---|---|---|
| Grid columns | 4 to Fit | 5 |
| Dock icons per row | 3 to Fit | 5 |
| Dock rows | 1 to 3 | 1 |

"Fit" is `floor((width_dp − 24) / 30)`. Home rows come from your screen height;
there is no setting for them.

- Labels hide when a cell is under 40 dp wide.
- Lowering the dock's icons per row moves the rightmost dock apps onto home.
- Widgets share the icon grid. Tang's own widgets are 4 columns wide by
  default and can shrink to 2. Android widgets can be up to 4 rows tall.

## Workspaces and pages

A **workspace** is a complete home setup with its own pages, pins and look.

- **Switching**: tap a chip in the chip bar under the wordmark. The current
  chip is drawn inverted, and the bar hides when you have only one workspace.
  You can also place the bar anywhere as the **Workspaces** widget.
- **Order**: horizontal swipes move between the pages of the current
  workspace only. They never cross into the next workspace.
- **Where to manage them**: long-press empty home, then the edit icon beside
  **WORKSPACES** opens "Edit workspaces".
- **Workspace actions**: Rename, Theme, Move left or right, Set default and
  Delete…. The default workspace can't be deleted.
- **Page actions**: "Remove page N", "Move page N left/right" and "Make page N
  home". The ⌂ home page can't be removed.
- **New workspaces** start with a Feed page and an icon grid.

**Page types** ("Brang in a page"). Any type can go in any slot, as many
times as you like:

- **Icon grid**
- **Feed**: see [Feed](feed.md)
- **Recordings**: offered once there are calls to show. See
  [Call recordings](recordings.md).
- **Radar**: a live weather radar loop
  - Free sources: IEM NEXRAD/HRRR and RainViewer.
  - Rainbow and WeatherAPI need your own key.

The **HOME** button closes whatever is open and clears the query. Then it takes
you back to your default workspace's ⌂ page.

## Gestures

**On home**
- Swipe up: app drawer. Swipe down: notification shade. Each can be switched
  off under **Gestures & feedback**.
- Long-press empty space opens a menu with, in order:
  - Workspaces
  - "Edit pages"
  - "Add a Feed page" (only when Feed pages are off)
  - "Widgets"
  - "Look & theme"
  - "Settings"

**On an app (long-press)**
- **Buttons**: App info, Hide, Uninstall, Uninstall updates and Pause. Hide
  only hides the app inside Tang.
- **Shortcut rows**: each has a 6-dot handle. Drag it out to pin that
  shortcut to home.
- **Placement rows**: "Widgets", "Add to home screen", "Add to dock" and
  "Remove from home screen/dock/folder".
- **Two tabs**: **Actions** and **Permissions**. The Permissions tab only
  shows permissions; tap one to change it in Android's App info.
- **Newest notification**: the popup shows the app's latest notification.

**Dragging**
- **Remove** and **Uninstall** targets appear at the top of the screen.
- Hold at a screen edge to flip to the next page.
- Hover over a workspace chip to move the app to that workspace.
- **Folders**: drop an app squarely onto another to make a folder. The new
  folder is named after the apps' shared category, or "The Gang".
- On dense grids, press-and-hold shows a bigger preview bubble.

**Folders (long-press)**: "Open", "Rename", "Ungroup" (apps go to free home
cells) and "Remove folder…".

**Widgets (long-press)**: edit mode, to move it, drag its edges to resize, or
Remove it. Stacked widgets show a menu instead. The **Tang wordmark** widget
adds "Edit text". Clear the text to get "Tang" back.

**App drawer**
- Drag the A–Z rail to scrub through apps.
- To close it, swipe down at the top of the list or on the pill.
- Personal, Work and Private tabs appear when you have those profiles. A
  locked Private Space stays out of the drawer and out of search.

**Sheets**: swipe down to close.

## Defaults worth knowing

| On by default | Off by default |
|---|---|
| Haptics | Rotation |
| Swipe up for drawer | Labels on home |
| Swipe down for shade | |
| A–Z rail | |
| Add new apps to home | |
| The Lowdown | |
| Feed | |
| Drawer labels | |
