# Design tools

Scripts that generate `design/Tang-design-system.figcraft` in a running FigCraft window.

- `build.py` — screen/frame builders (every mockup), as FigCraft batch steps.
- `lib.py` — MCP client + Foundations page (Theme / Size variables, text and effect styles).
- `polish.py` — token-bound screens on organised pages, captions, status bars, and the Components library.
- `fc.py` — minimal stdio MCP client (`python3 fc.py calls.json`).

Requires FigCraft running with a control channel: `flatpak run ai.storyteller.figcraft --control 7979 [figcraft://join?...]`
and the fonts Shrikhand, Righteous, DM Mono installed.

    python3 lib.py foundations
    python3 polish.py components "Search & popup" "Home, dock & drawer" "Density" "Folders" "Workspaces & themes" "Lowdown & icons" "Feed" "GrapheneOS" "Cover"

## Checks

    python3 check_names.py [path/to/file.figcraft]   # default: ../Tang-design-system.figcraft

Reads a saved file (no FigCraft needed). Fails (exit 1) when a top-level artboard (any page but Cover and
Archive) names a theme+mode ("Stone Light" … "Tang Dark", "Wallpaper (auto) Light/Dark") other than the Theme
variable mode it is drawn in, or when a retired theme name (Chevron, Topo, Memphis, …) appears in any layer name
or text outside Archive. Run it after every rebuild, before committing the .figcraft.

polish.py names artboards from the mode it applies (`name_frames`), sizes spec/notes cards to their text and
pushes rows below them down (`fit_specs`), and finds library components nested in the Components artboards
(`lib_ids`), so mocks place real instances (e.g. Gesture bar).
