# Design tools

Scripts that generate `design/Tang-design-system.figcraft` in a running FigCraft window.

- `build.py` — screen/frame builders (every mockup), as FigCraft batch steps.
- `lib.py` — MCP client + Foundations page (Theme / Palette / Size variables, text and effect styles).
- `polish.py` — token-bound screens on organised pages, captions, status bars, and the Components library.
- `fc.py` — minimal stdio MCP client (`python3 fc.py calls.json`).

Requires FigCraft running with a control channel: `flatpak run ai.storyteller.figcraft --control 7979 [figcraft://join?...]`
and the fonts Shrikhand, Righteous, DM Mono installed.

    python3 lib.py foundations
    python3 polish.py components "Search & popup" "Home, dock & drawer" "Density" "Folders" "Workspaces & themes" "Lowdown & icons" "Feed" "GrapheneOS" "Cover"
