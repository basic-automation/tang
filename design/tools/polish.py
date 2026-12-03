"""Polished build: token-bound screens on organised pages, annotations as captions, status bars, and the Components library."""
import sys, os, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build as K
import lib as L          # reuses lib's MCP client (rpc/tool/cmd/batch)
import comp_more as CM   # Snackbar, Sheet, Text field, Reading, Context menu extras

W, H = K.W, K.H
ROLE = {"bg": "bg", "surface": "surface", "text": "text", "dim": "text_dim", "accent": "accent", "accent2": "accent2", "muted": "muted", "hl": "highlight", "danger": "danger", "on_danger": "on_danger"}

# ---------- theme dicts become variable-aware ----------
VT, MODE_OF = {}, {}
for src in (K.THEMES, K.OMARCHY):
    for name, th in list(src.items()):
        vt = {}
        for k, v in th.items():
            if k in ROLE: vt[k] = K.Var(v, ROLE[k]); vt[k].theme = name
            else: vt[k] = v
        src[name] = vt; VT[name] = vt; MODE_OF[id(vt)] = name


class TangOnly(dict):
    """Mocks draw in the Tang theme only (user rule): while `on`, any theme+mode lookup returns Tang in the same
    light/dark mode, so wallpapers (Tang 1-2 light, 3-4 dark), icon style (Original) and shape (Leaf) follow.
    Theme lists and pickers read the real theme through build.real_theme / .real()."""
    on = True
    def __getitem__(s, k):
        v = dict.__getitem__(s, k)
        if s.on and isinstance(v, dict) and v.get("theme") not in (None, "Tang"): return dict.__getitem__(s, f"Tang {v['mode'].title()}")
        return v
    def real(s, k): return dict.__getitem__(s, k)


K.THEMES = TangOnly(K.THEMES)
REAL_SECTIONS = ("bundles",)   # theme bundles compare the five themes: drawn in their own themes

# ---------- annotations ----------
ANN = {}        # top frame ref -> list of notes
TITLE = {}      # top frame ref -> caption title
MODE = {}       # top frame ref -> theme mode name
CUR = {"b": None}
REAL_HINTS = ("Drop it in", "Drop that thang", "Dock's full", "lands here", "Home's packed", "Hang out over", "Lookin' bare", "scroll for more", "Drawer slides away", "THE REGULARS")
_orig_hint = K.hint


def _note(f, text_):
    b = CUR["b"]; ANN.setdefault(b.top(f), []).append(text_)


def hint(b, f, t, cx, y, text_):
    if any(k in text_ for k in REAL_HINTS): return _orig_hint(b, f, t, cx, y, text_)
    _note(f, text_)


def haptic(b, f, t, x, y, const):
    _note(f, "Haptic: " + const)


def note(b, f, t, x, y, w, text_, lines=None):
    _note(f, text_)


def status_bar(b, f, t):
    c = t["text"]
    b.text(f, "9:41", 26, 13, dict(K.BODY, fontStyle="Medium"), 14, c)
    x = W - 92
    for i in range(4): b.rect(f, x + i * 5, 26 - (i + 1) * 3, 3, (i + 1) * 3, c, 1)
    wx = W - 62
    b.path(f, [(wx, 18), (wx + 7, 13), (wx + 14, 18)], c, 1.6)
    b.path(f, [(wx + 3, 21), (wx + 7, 18), (wx + 11, 21)], c, 1.6)
    b.ell(f, wx + 7, 24, 1.4, c)
    bx = W - 40
    b.rect(f, bx, 14, 20, 11, "none", 3, stroke=c, sw=1.4); b.rect(f, bx + 2, 16, 14, 7, c, 1.5); b.rect(f, bx + 20, 17.5, 2, 4, c, 1)


OLD_NAMES = ("Chevron", "Topo", "Memphis", "Waves", "Ribbon", "Band", "Tokyo Night", "Catppuccin", "Gruvbox", "Everforest", "Nord", "Rosé Pine Dawn")
import re
THEME_NAME = re.compile(r"\b(Stone|Wood|Steel|Craft) (Light|Dark|[1-4])\b")
COVER_FILLS = {}


LIB = {}   # component name -> id on the Components page (filled before screens are built)


def lib_ids():
    """Component sets sit inside their doc artboards on the Components page: search nested, first hit per name."""
    pl = {q["name"]: q["id"] for q in L.cmd("page.list")}
    L.cmd("page.select", {"id": pl["Components"]})
    doc = L.tool("inspect_document", {"depth": 3, "fields": ["name", "type"]})
    pg = [q for q in doc["pages"] if "children" in q][0]
    stack = list(pg["children"])
    while stack:
        c = stack.pop(0)
        if c.get("type") in ("COMPONENT", "COMPONENT_SET"): LIB.setdefault(c["name"], c["id"]); continue
        stack += c.get("children", [])


def lib_instance(b, f, name, x, y):
    """Place an instance of a library component; it inherits the frame's Theme mode."""
    b.n += 1; ref = f"n{b.n}"; b.parent[ref] = f["$ref"] if isinstance(f, dict) else None
    b.steps.append({"as": ref, "command": "instance.create", "params": {"component": LIB[name], "parent": f, "x": x, "y": y}})
    return {"$ref": ref}


def theme_tag(b, f, t, name):
    top = b.top(f)
    # Android draws the status bar; mocks draw it directly (it is not a Tang component).
    status_bar(b, f, t)
    m = MODE_OF.get(id(t))
    for old in OLD_NAMES:
        if old in name: name = name.replace(old, m or old)
    if m and K.THEMES.on:   # Tang-only mocks: caption the theme+mode actually drawn
        name = THEME_NAME.sub(lambda g: m if g.group(2) in ("Light", "Dark") else f"Tang {g.group(2)}", name)
    if m and m not in name: name = f"{name} · {m}"
    TITLE[top] = name
    if m: MODE[top] = m
    elif hasattr(t, "get") and t.get("theme") == "Tang":   # fixed-hex Tang frames (Wallpaper (auto)): library instances follow Tang
        MODE[top] = f"Tang {t['mode'].title()}"


def gbar(b, f, t, h=H):
    """Android draws the gesture handle (like the status bar): mocks draw it, it is not a Tang component."""
    b.rect(f, W / 2 - 54, h - 14, 108, 4, t["text"], 2, opacity=0.7, name="Gesture bar")


for nm, fn in (("hint", hint), ("haptic", haptic), ("note", note), ("theme_tag", theme_tag), ("gbar", gbar), ("lib_instance", lib_instance), ("LIB", LIB)):
    setattr(K, nm, fn)


# ---------- page builds ----------
PAGES = {
    "Search & popup": ["tabs2", "resultsmotion", "roundbuttonmotion", "togglemotion", "menumotion", "chipmotion", "websearch"],
    "Home, dock & drawer": ["phase4v2", "setup", "homegaps"],
    "Density": ["density", "desktop"],
    "Folders": ["folders", "radialfolder"],
    "Workspaces & themes": ["phase5", "bundles", "pages", "wsedit", "tangwidgets"],
    "Settings": ["settings", "settings2", "settings3"],
    "Lowdown & icons": ["phase6", "calendars"],
    "Feed": ["phase7", "ranking", "feedgaps", "feedgaps2"],
    "GrapheneOS": ["recordings", "recgaps"],
}


def build_section(sec, page=None):
    """Run build.py's __main__ branch for `sec` into a fresh B and return it."""
    b = K.B(); CUR["b"] = b
    K.WP_FILLS.clear(); K.WP_USED.clear(); K._WP_N.clear(); K.WP_ONCE.clear()
    src = open(K.__file__).read()
    main = src[src.index('if __name__ == "__main__":'):]
    K.THEMES.on = sec not in REAL_SECTIONS
    body = main.replace('if __name__ == "__main__":', 'if True:').replace('sec = sys.argv[1]; b = B(); X0, GAP = 0, W + 80', f'sec = {sec!r}; X0, GAP = 0, W + 80')
    body = body.replace('    b.dump(f"{sec}.json", sec)\n    print(sec, len(b.steps), "steps")', '')
    g = dict(vars(K)); g["b"] = b
    try: exec(body, g)
    finally: K.THEMES.on = True
    return b


CAP_OF = {}     # caption / note ref -> the artboard ref it describes


def captions(b):
    for ref, (nm, x, y, w, h) in b.frames.items():
        if ref not in TITLE and ref not in ANN: continue
        yy = y + h + 18
        if ref in TITLE:
            cap_ = TITLE[ref]
            if ref in K.WP_USED:
                th_, k_ = K.WP_USED[ref]
                cap_ += f" · wallpaper {k_}" if th_ == "Tang" or th_ in cap_ else f" · wallpaper {th_} {k_}"
            # fixed width = artboard, height grows: a caption wraps, never runs into its neighbour
            CAP_OF[b._add({"type": "text", "x": x, "y": yy, "width": w, "text": cap_, "name": "caption",
                           "props": dict(K.SUBF, fontSize=16, fill="#13304A", textAutoResize="height")})["$ref"]] = ref
            yy += 22 * (1 + len(cap_) // max(1, int(w / 8.6))) + 4
        for n_ in ANN.get(ref, []):
            CAP_OF[b._add({"type": "text", "x": x, "y": yy, "width": w, "text": "• " + n_, "name": "note",
                           "props": dict(K.BODY, fontSize=11.5, fill="#2F6E99", textAutoResize="height")})["$ref"]] = ref
            yy += 16 * (1 + len(n_) // 52) + 6


def resolve_vars(b):
    """Keep a colour bound to its variable only when it belongs to its frame's own theme; otherwise write the hex."""
    keep = []
    for s_ in b.steps:
        if s_["command"] == "variable.bind":
            th = s_.pop("_th", None)
            top = b.top(s_["params"]["ids"][0])
            if th is not None and MODE.get(top) == th: keep.append(s_)
            continue
        if s_["command"] == "node.create":
            pr = s_["params"].get("props") or {}
            top = b.top(s_["as"]) if s_.get("as") else None
            for k in ("fill", "stroke"):
                v = pr.get(k)
                if isinstance(v, dict) and "$var" in v:
                    if v.get("_th") is not None and MODE.get(top) == v["_th"]: pr[k] = {"$var": v["$var"]}
                    else: pr[k] = v["_hex"]
        keep.append(s_)
    b.steps[:] = keep


ANY_THEME = re.compile(r"\b(Stone|Wood|Steel|Craft|Tang) (Light|Dark)\b")


def name_frames(b):
    """Artboard names carry the theme+mode actually applied (MODE, the same value as the Theme mode and the
    caption), never the theme the section originally picked."""
    for s_ in b.steps:
        ref = s_.get("as")
        if s_["command"] != "node.create" or "parent" in s_["params"] or ref not in MODE: continue
        nm = s_["params"].get("name", "")
        if nm.startswith("Wallpaper (auto)"): continue          # fixed-hex generated colours; name says so
        new = ANY_THEME.sub(MODE[ref], nm)
        s_["params"]["name"] = new
        if ref in b.frames: b.frames[ref] = (new,) + tuple(b.frames[ref][1:])


def finish(b):
    """Captions, mode binding, then shift the section so it starts at the page origin."""
    resolve_vars(b)
    name_frames(b)
    captions(b)
    for ref, fr in b.frames.items():   # boards with no theme_tag but a theme in their name get that mode
        mm = re.search(r"\b(Stone|Wood|Steel|Craft|Tang) (Light|Dark)\b", fr[0])
        if ref not in MODE and mm: MODE[ref] = mm.group(0)
    for ref, m in MODE.items():
        if ref in b.frames:
            b.steps.append({"command": "variable.setMode", "params": {"ids": [{"$ref": ref}], "collection": "Theme", "mode": m}})
    tops = [s_ for s_ in b.steps if s_["command"] == "node.create" and "parent" not in s_["params"]]
    if tops:   # cream board behind the whole section so captions read on any canvas
        xs = [s_["params"].get("x", 0) for s_ in tops]; ys = [s_["params"].get("y", 0) for s_ in tops]
        xe = [s_["params"].get("x", 0) + s_["params"].get("width", 400) for s_ in tops]
        ye = [s_["params"].get("y", 0) + s_["params"].get("height", 60) for s_ in tops]
        cap = max(ye) + 260
        b.steps.insert(0, {"as": "board", "command": "node.create", "params": {"type": "rectangle", "name": "board", "x": min(xs) - 60, "y": min(ys) - 60,
                           "width": max(xe) - min(xs) + 120, "height": cap - min(ys) + 60, "props": {"fill": "#F4EDE1", "cornerRadius": 40, "locked": True}}})
        tops = [s_ for s_ in b.steps if s_["command"] == "node.create" and "parent" not in s_["params"]]
    miny = min(s_["params"].get("y", 0) for s_ in tops) if tops else 0
    for s_ in tops: s_["params"]["y"] = s_["params"].get("y", 0) - miny + 40


def cover_fills():
    if COVER_FILLS: return COVER_FILLS
    doc = L.tool("inspect_document", {"depth": 1, "allPages": True, "fields": ["name", "fills"]})
    for p in doc["pages"]:
        if p["name"] != "Cover": continue
        for ch in p.get("children", []):
            im = [x for x in ch.get("fills", []) if x.get("type") == "image"]
            if im: COVER_FILLS[ch["name"]] = im
    return COVER_FILLS


def apply_wallpapers(b, out):
    """Image-fill every wallpaper frame from the Cover frame '<Theme> k' (shares the image)."""
    if not K.WP_FILLS: return
    res = out if isinstance(out, list) else out.get("results", out)
    ids = {st.get("as"): r.get("id") for st, r in zip(b.steps, res) if st.get("as") and isinstance(r, dict)}
    cf = cover_fills(); by = {}
    for ref, th, k in K.WP_FILLS:
        if ids.get(ref): by.setdefault(f"{th} {k}", []).append(ids[ref])
    for nm, ids_ in by.items():
        L.cmd("node.set", {"ids": ids_, "fills": cf[nm]})


def clear_page(pid):
    L.cmd("page.select", {"id": pid})
    doc = L.tool("inspect_document", {"depth": 1, "fields": ["name"]})
    pg = [p for p in doc["pages"] if p.get("id") == pid or "children" in p]
    kids = [c["id"] for p in pg if "children" in p for c in p["children"]]
    if kids: L.cmd("edit.delete", {"ids": kids})


SPEC_NAME = re.compile(r"spec|rules|notes", re.I)


def fit_specs(b, out, page):
    """Spec / notes cards size to their text: restack the wrapped text by its real height, grow the card to fit,
    and push everything that sits below the card (rows, their captions, the board) down by the growth."""
    res = out if isinstance(out, list) else out.get("results", out)
    ids = {st.get("as"): r.get("id") for st, r in zip(b.steps, res) if st.get("as") and isinstance(r, dict)}
    tops = [s_ for s_ in b.steps if s_["command"] == "node.create" and "parent" not in s_["params"]]
    specs = sorted((s_ for s_ in tops if s_["params"].get("type") == "frame" and SPEC_NAME.search(s_["params"].get("name", ""))
                    and str((s_["params"].get("props") or {}).get("fill")) == str(K.P["paper"])), key=lambda s_: s_["params"]["y"])
    sets = {}
    for sp in specs:
        p = sp["params"]; fid = ids.get(sp["as"])
        if not fid: continue
        kids = sorted(L.tool("get_node", {"id": fid}).get("children", []), key=lambda c: (c["y"], c["x"]))
        if not kids: continue
        if all(c["type"] == "TEXT" for c in kids):        # one column of text: restack by real heights
            prev = None
            for c in kids:
                if prev is not None:
                    hd = prev.get("characters", "")
                    gap = 2 if hd == hd.upper() and len(hd) < 40 else 12      # HEADING → body, body → next heading
                    ny = prev["_ny"] + max(c["y"] - prev["y"], prev["height"] + gap)
                    c["_ny"] = ny
                    if ny != c["y"]: sets[c["id"]] = {"y": ny}
                else: c["_ny"] = c["y"]
                prev = c
            bottom_in = max(c["_ny"] + c["height"] for c in kids)
        else: bottom_in = max(c["y"] + c["height"] for c in kids)
        need = max(bottom_in + 32, p["height"]); h = p["height"]
        # anything (not a caption) whose box starts inside the card's column below its top overlaps it: push from there
        under = [s_["params"].get("y", 0) for s_ in tops if s_ is not sp and s_["as"] not in CAP_OF and s_["params"].get("name") != "board"
                 and s_["params"].get("x", 0) < p["x"] + p["width"] and p["x"] < s_["params"].get("x", 0) + s_["params"].get("width", 0)
                 and p["y"] < s_["params"].get("y", 0) < p["y"] + need + 120]
        if need <= h and not under: continue
        old_bottom = min(under) if under else p["y"] + h
        delta = (p["y"] + need + 120 - old_bottom) if under else need - h
        if need != h: p["height"] = need; sets.setdefault(fid, {})["height"] = need
        moved = {s_["as"] for s_ in tops if s_ is not sp and s_["as"] not in CAP_OF and s_["params"].get("name") != "board"
                 and s_["params"].get("y", 0) >= old_bottom - 1}
        for s_ in tops:
            q = s_["params"]
            if q.get("name") == "board": q["height"] += delta; sets.setdefault(ids[s_["as"]], {})["height"] = q["height"]; continue
            own = CAP_OF.get(s_["as"])
            if s_["as"] in moved or own is not None and (own in moved or own == sp["as"]):
                q["y"] += delta; sets.setdefault(ids[s_["as"]], {})["y"] = q["y"]
        print(f"  fit {page} · {p.get('name')}: {h:.0f} → {need:.0f} (+{delta:.0f}), {len(moved)} nodes below moved")
    if sets: L.batch([{"command": "node.set", "params": dict(v, ids=[k])} for k, v in sets.items()], f"{page}: fit spec cards")


def run_page(page, secs, pl):
    clear_page(pl[page])
    off = 0
    for sec in secs:
        ANN.clear(); TITLE.clear(); MODE.clear(); CAP_OF.clear()
        b = build_section(sec, page)
        finish(b)
        for s_ in b.steps:
            if s_["command"] == "node.create" and "parent" not in s_["params"]: s_["params"]["y"] += off
        L.cmd("page.select", {"id": pl[page]})
        out = L.batch(b.steps, f"{page}: {sec}")
        apply_wallpapers(b, out)
        fit_specs(b, out, page)
        tops = [s_["params"] for s_ in b.steps if s_["command"] == "node.create" and "parent" not in s_["params"]]
        off = max(p.get("y", 0) + p.get("height", 60) for p in tops) + 260
        print(page, sec, len(b.steps), "steps")


# ---------- Components ----------

DOC_CPL = 30   # characters per line in the 256 dp doc column (DM Mono 12, word-wrapped)
INK, DIM, PAPER = "#052F4A", "#007595", "#FFF7ED"
DOCS = {
    "Command bar": ("The one search field, on Home and in the drawer. It sits below the dock and searches apps, contacts and settings as you type; when the drawer opens, the sheet catches it and carries it to the top, where it filters the drawer (the query carries over both ways). The key on the right switches input: in T9 it shows the keyboard icon (tap for letters); in ABC it shows T9.",
                    ["Mode (what you type): T9, ABC", "State: Empty, Focused, Filled, Loading, Error, Disabled, Read-only"], ["text (body)", "bg (query, key; 72 % for the hint)", "accent (shadow, focus ring)"], "Shipped: Empty, Focused, Filled and all motion · tang_ui::animated_search_pill + pill_label (crates/ui/src/pill.rs), used by crates/app and the preview (PREVIEW_DEMO=1 cargo run -p preview). Planned: Loading, Error, Disabled, Read-only"),
    "App icon": ("How an app is drawn, everywhere (home, dock, drawer, results, popup shortcuts). Its shape is driven by the system: real icons use the system adaptive-icon mask (GrapheneOS default: circle) and Letter tiles follow it; Home settings → Icon shape can override it. Letter: the fallback when the icon has not loaded or the app has none. Tinted: the icon redrawn in the theme's colours. On home, dock and drawer the name sits under it as plain text (no chip or backdrop), in rems so it follows the system font size: full name → first word → none.",
                 ["Style: Letter (fallback), Tinted (themed)", "Size: 48 (home, dock, drawer), 32 (results), 24 (popup shortcuts; Letter only)", "Label: none, or the name under it (font 1×, 1.5×, 2×)", "Shape: System · Squircle · Round · Bevel · Notch · Scoop · Leaf · Circle · Square · Teardrop (theme default: Stone Bevel, Wood Round, Steel Notch, Craft Scoop, Tang Leaf)"],
                 ["accent (letter tile, tinted strokes)", "bg (letter; label shadow 70 %)", "surface (tinted fill)", "text (tile shadow, label)"],
                 "Letter + shape: shipped · tang_ui::letter_tile / icon_shape (system corner from LauncherBridge.systemIconCorner). Label: shipped · tang_ui::label_text. Tinted: planned · Phase 5 (themed icons)"),
    "Results": ("Search results above the command bar: a card of rows. Results are not grouped by kind: apps and settings are ranked together by score (apps win ties) and listed best-last, so the best hit sits right above the command bar, where the thumb is. Each row says what it is: the app icon or a settings gear, the matched letters in the highlight colour, then why it matched (app · reason) or where it lives (Security › … and a GrapheneOS tag).",
                ["Part: Row, Card", "Kind (row): App, Setting (call recordings join from the Phase 3 branch)", "State (row): Default, Pressed, Offline, In a section", "List (card): Short (hugs the command bar), Long (capped, scrolls, top fade)"],
                ["surface (card, row)", "text (outline, names)", "accent (shadow, tag)", "accent2 / muted (icon tiles, pressed)", "hl (matched letters)", "dim (reason, parent)"],
                "Condensed (user decision 2026-11-24): row 2.5 rem (40 dp), icon 1.5 rem (24 dp, the name's text height), both in rem so they grow with the font · spec: docs/specs/phase-3.7.md items M (layout) and N (motion) · code: crates/app/src/ui.rs (row, setting_row, results card); ranking in tang_core::search_all"),
    "Round button": ("Icon-only action in the long-press menu: app info, hide, uninstall, open in window.",
                     ["Icon: info, hide, trash, open", "State: Default, Pressed, Focused, Disabled"], ["muted", "accent (pressed)", "text"], "Shipped · app popup.rs; moves to tang-ui with the context menu (spec A); motion: spec item O"),
    "Toggle": ("On/off switch for quick toggles in the long-press menu and in Settings.",
               ["Value: On, Off", "State: Default, Pressed, Focused, Disabled, Pending"], ["accent (on)", "muted (off)", "text (shadow)", "surface / dim (knob)"], "Shipped · app popup.rs switch + ui.rs settings toggle; motion: spec item P"),
    "Context menu": ("The long-press menu on an app (home, dock, drawer, results): header with the app name, icon tabs (bolt = Actions, shield = Permissions), a scrolling list (Open, up to 4 shortcuts with drag handles; or GrapheneOS permissions with toggles) and a pinned footer (App info, Hide, Uninstall round buttons; or a hint). Anchored to the pressed icon or row by a notch.",
                     ["Tab: Actions, Permissions", "Side: Above, Below (notch points at the anchor)", "Overflow: list scrolls with a bottom fade and thumb"],
                     ["surface (card)", "text (2 dp outline, labels)", "accent (4 dp shadow)", "muted (tabs, buttons)", "dim (header, hint)"],
                     "Shipped in app · crates/app/src/popup.rs; moves into tang-ui after the Phase 3 branch (Permissions tab) merges"),
    "Chip": ("A capsule of one line of text. Filter: a chip in a horizontal row (feed topics, recording filters), one selected. Hint: a short message that floats above the dock while you drag, then fades; drawn as a selected chip, not tappable. Sized in rem from the label's line: height = 1 rem line + 0.5 rem top and bottom = 2 rem (32 dp at 1×); side padding 1 rem; follows the system font scale (exempt from the power-of-two rule, like result rows).",
             ["Kind: Filter, Hint", "Selected: True, False (Hint is always True)", "State: Default, Pressed, Focused, Disabled (Filter only)"], ["text (selected fill)", "surface", "bg (selected label)"], "Planned · Filter: Phase 7 (feed) · Hint: Phase 4 (dock editing)"),
    "Workspace bar": ("Switches between workspaces. Workspaces are not swipeable; you change them here. Each workspace can carry its own theme.",
                      ["Current: Work, Home, Play"], ["text (current)", "surface", "dim"], "Planned · Phase 5 (workspaces)"),
    "Lowdown": ("The Lowdown line on Home: plain text and a few icons, no card or gradient. Shows the date and weather, or the next event when one is close.",
               ["Kind: Date, Event"], ["text", "dim", "accent (icons)"], "Planned · Phase 6 (lowdown)"),
    "Folder tile": ("A folder on Home or in the dock: a 2×2 preview of its apps. Large has a label; Small is the dock size.",
                    ["Size: Large, Small"], ["surface", "accent", "text"], "Planned · Phase 4 (folders)"),
    "Feed card": ("An article in the Feed. Hero leads the feed with a picture; Compact is every card after it; Text only is a compact card for a story with no picture. Read cards dim their title; Pressed is the long-press state that opens the card menu.",
                  ["Type: Hero, Compact, Text only", "State: Unread, Read, Pressed, Focused, Loading"], ["surface", "muted (pressed)", "text", "dim", "accent (unread dot, shadow)"], "Planned · Phase 7 (feed)"),
    "Recording row": ("A GrapheneOS call recording. Playing expands with a waveform, a scrub handle and actions; Selected is multi-select for share or delete.",
                      ["State: Default, Playing, Selecting, Selected"], ["surface", "accent", "accent2 (delete)", "muted", "dim"], "Planned · Phase 7.5 (call recordings)"),
}

MOTION = {   # mirrors crates/ui/src/pill.rs, icon.rs and crates/app/src/popup.rs constants
    "App icon": [
        "Shape is the system's: the outline never morphs; the icon moves over a static hard shadow in that shape",
        "Finger down: presses 2 dp onto its shadow (spring 600/22/1)",
        "Release / launch: springs back with a little overshoot; launch lands on the shadow (300/16/1)",
        "Long-press (menu, drag): lifts 4 dp up-left, shadow reads 6 dp (400/28/1)",
        "Drop refused: 192 ms beat, then the command bar's head shake at half travel",
        "Drop accepted: settles with a small bounce (500/18/1)",
        "Appear (home, drawer, results): rises 6 dp and fades in, 24 ms stagger",
        "One-shots are timed from when they happened, so they never replay when home comes back",
        "Reduce motion: end states only",
    ],
    "Chip": [
        "Filter: only the selected chip is a sticker (2 dp accent hard shadow); the others stay flat so a row never reads busy",
        "Press: the chip presses 2 dp (600/22/1); unselected chips darken to muted while held",
        "Selection slides: the dark fill travels from the old chip to the new one, stretching mid-trip and resizing to the new label (the toggle knob's motion, spec P); labels flip colour as the ink passes; the shadow rides with it",
        "Scroll: a tapped chip near an edge springs into view; overscroll stretches ≤ 8 dp and springs back",
        "Row pop-in: chips rise 6 dp and fade, 24 ms apart (cap 8)",
        "Tags: a new chip pops in with a small overshoot while neighbours slide over; a removed chip shrinks to nothing and the gap closes",
        "Hint: rises 6 dp and fades in, no bounce; text changes cross-fade while the capsule eases to the new width; accepted drop fades it out; refused drop shakes once, then fades; a toast holds 2 s, then sinks 6 dp and fades",
        "Disabled tap: head shake at half travel; reduce motion: state changes only",
    ],
    "Toggle": [
        "A sticker: 36×20 track over a 2 dp hard text shadow; finger down presses it 2 dp onto the shadow (600/22/1)",
        "Flip: the knob stretches toward its target (up to 1.4× wide, 16 → 22 dp) while it travels, then lands round with a small overshoot (500/18/1)",
        "Ink: accent spreads across the track from the knob's side as it moves (on), and drains back the same way (off); no crossfade",
        "On only: the knob's edge ripples once (the round button's wave, n 5, a 0.08, 280 ms); off stays quiet",
        "Drag: the knob follows the finger, rubber-bands 4 dp past either end, and lets go to the nearer side",
        "Waiting on the system (> 150 ms): the knob holds at 70 % of its travel and breathes (±1 dp, 1.2 s); confirm → finishes the flip; refused → slides back and shakes its head",
        "Disabled tap: head shake at half travel; reduce motion: state changes only",
    ],
    "Round button": [
        "A sticker: 36 dp circle over a 2 dp hard text shadow (was flat)",
        "Finger down: presses 2 dp onto its shadow, fill accent, glyph bg (spring 600/22/1); release springs back with overshoot",
        "Release: the edge ripples as a travelling sine wave, r(θ) = R(1 + 0.06·env·sin(6θ + φ)), φ = 3 turns/s, env = e^(−t/110 ms)(1 − t/360 ms); the shadow follows; a circle again by 360 ms",
        "Glyph moment with the ripple (240 ms): info dot hops 3 units; hide eye blinks shut as the slash draws in; uninstall lid tips open 18° and drops; open arrow nudges out 2 units; pause bars nod 2 units; widgets squares pop from the centre",
        "Menu opens: footer buttons pop in left to right (6 dp rise + fade, 24 ms apart), 120 ms after the card",
        "Focus: ring fades in on the focus spring (400/28/1); disabled tap: the head shake at half travel",
        "Reduce motion: state changes only (no ripple, glyph moment, pop-in or shake)",
    ],
    "Results": [
        "Card rises from behind the command bar when the first results appear: 8 dp up + fade in on the command bar's focus spring (400/28/1); sinks back the same way when the list empties",
        "New rows pop in: rise 6 dp + fade on the key spring (600/22/1), best hit first, 24 ms stagger upward (cap 8 rows); rows that stay don't replay",
        "Re-ranking: rows that stay slide from their old place to the new one (spring 500/28/1); skipped when keys arrive < 100 ms apart, or a row moves more than 6 rows",
        "New best hit: its icon settles with a 2 dp bounce (500/18/1)",
        "Press / long-press / launch: the row icon is an App icon sticker (press, lift, launch); after a launch the card sinks into the command bar",
        "No match: the card sinks; the command bar shakes its head",
        "Reduce motion: rows and card appear and disappear at once",
    ],
    "Context menu": [
        "Open: the card springs out of the notch (scale 0.3 → 1, 300/16/1 with a little overshoot) as the anchor icon lifts; the notch stays pinned to the icon",
        "Shadow drops in: the 4 dp accent shadow grows 0 → 4 dp in the 80 ms after the card lands (the sticker is set down)",
        "Contents pop in: header, tabs, rows rise 6 dp and fade 24 ms apart (cap 8), footer buttons last (spec O); everything is tappable from frame one",
        "Tab switch: the selected pill slides and stretches like the toggle knob (spec P); the list slides 16 dp toward the new tab while cross-fading; the tab glyph plays its moment (bolt zaps, shield nods)",
        "Drag a shortcut: the row lifts 4 dp onto an 8 dp shadow; neighbours slide out of the way on the slide spring (500/28/1)",
        "Overscroll: the list stretches up to 8 dp and springs back; permission switches use the toggle motion (spec P)",
        "Close by tapping a row: row presses, the card shrinks back into the notch (120 ms), then the icon plays its launch press",
        "Dismiss (back, scrim): 100 ms shrink + fade, the icon settles down; disabled action: head shake at half travel",
        "Reduce motion: appears and disappears at once",
    ],
    "Command bar": [
        "Focus: body lifts 4 dp up-left on a spring (400/28/1), ring fades in with it",
        "Key: body presses 2 dp into the shadow, bouncy spring (600/22/1)",
        "Type: new character rises 6 dp and fades in on the key spring",
        "Caret: noodle of 10 × 2 dp slices, bottom first, top 64 ms behind; solid while typing, blinks 1024 ms cycle when idle",
        "No match: 192 ms beat, then a head shake: ±16 dp, 1.5 swings, 768 ms",
        "Launch: 4 dp press, slower release (300/16/1)",
        "Mode key: slides up 4 dp and fades in, 160 ms",
        "Drawer: the sheet's pill slot (16 dp below its top) catches the command bar and carries it up on the sheet spring; hint becomes Filter apps…; swipe up on the command bar opens the drawer",
        "Reduce motion: end states only",
    ],
}

STATE_NOTES = {
    "Context menu": "Opens above its anchor when it fits, else below, else capped on the larger side with the list scrolling; header, tabs and footer stay pinned. Both tabs keep the same height, so switching never moves it.",
    "App icon": "A real icon image replaces Letter as soon as it loads; with a workspace theme that recolours icons, Tinted replaces both.",
    "Command bar": "Typing on either keyboard filters the drawer as you go; the first result launches on Enter. In T9 you type digits (744 finds Signal). Focus reads by shape, not colour alone: the body lifts so the shadow doubles, and a 2 dp accent ring wraps body + shadow (2 dp gap top-left, flush with the shadow bottom-right).",
    "Results": "Ranked, not grouped: one list by score, best hit last (next to the command bar). A short list hugs the command bar; a long one stops at the space available and scrolls inside the card with a top fade. A long press on an app row opens its context menu; the row stays pressed while the menu is open.",
    "Round button": "Disabled when the action does not apply, for example Uninstall on a system app.",
    "Toggle": "Flips on tap; Pending while the system confirms; Disabled when the setting is managed elsewhere (a permission not granted).",
    "Chip": "Filter: exactly one chip in a row is selected; a tap moves the selection. Hint: not tappable; fades in, holds, fades out.",
    "Feed card": "Loading shows a skeleton until the article loads; a read card keeps its place but dims its title.",
    "Recording row": "A tap plays in place; a long press starts selecting, and every row shows a check box.",
}
CAPTIONS = {
    "Default": "At rest.", "Command bar:Empty": "Placeholder until you type.", "Command bar:Focused": "Keyboard open: body lifts 4 dp (shadow reads 8 dp), ring wraps body + shadow; caret in the padding, hint stays.", "Command bar:Filled": "Still focused; each new character pops in and the caret slides after it like a noodle.",
    "Command bar:Loading": "Progress bar while the app index builds.", "Command bar:Error": "App index failed: ring, icon and a retry message.", "Command bar:Disabled": "Search turned off for this workspace.", "Command bar:Read-only": "Query shown in a preview or screenshot; cannot edit.", "Loading": "Skeleton until the content loads.", "Pressed": "While a finger is down.", "Focused": "Keyboard or switch focus: 2 dp accent ring, 2 dp gap.", "Disabled": "40 % opacity; does nothing.", "Toggle:Pending": "Waiting on the system: knob at 70 %, breathing.",
    "Offline": "App not installed on this profile.", "In a section": "Parent › name, GrapheneOS tag.", "Short": "Hugs the command bar.", "Long": "Capped; scrolls with a top fade.", "Letter": "Fallback: no icon image.", "Tinted": "Recoloured by the theme.", "Font 1×": "Name as plain text.", "Font 1.5×": "Grows with the font size.", "Font 2×": "Too long: first word, else none.", "Squircle": "Selectable; no theme's default.", "Round": "Wood default.", "Bevel": "Stone default.", "Notch": "Steel default.", "Scoop": "Craft default.", "Leaf": "Tang default.", "Circle": "Selectable.", "Square": "Selectable.", "Teardrop": "Selectable.", "System": "Device adaptive-icon mask.", "Unread": "Accent dot, full-strength title.", "Read": "Title dims to the dim token.",
    "Playing": "Waveform, scrub handle and actions.", "Selected": "Checked in select mode.", "Selecting": "Select mode, not checked yet.",
}


# comp_more: new groups; "Context menu+" extends the Context menu board.
for _k, _v in CM.DOCS.items():
    if _k == "Context menu+":
        d_, pr_, tk_, cd_ = DOCS["Context menu"]
        DOCS["Context menu"] = (d_ + " " + _v[0], pr_ + _v[1], tk_ + [x for x in _v[2] if x.startswith("danger")], cd_ + " · " + _v[3])
    else: DOCS[_k] = _v
for _k, _v in CM.MOTION.items():
    if _k == "Context menu+": MOTION["Context menu"] = MOTION["Context menu"] + [x for x in _v if not x.startswith("Drag") and not x.startswith("Reduce")]
    else: MOTION[_k] = _v
for _k, _v in CM.STATE_NOTES.items():
    if _k == "Context menu+": STATE_NOTES["Context menu"] += " " + _v
    else: STATE_NOTES[_k] = _v
for _k, _v in CM.CAPTIONS.items(): CAPTIONS[_k.replace("Context menu+:", "Context menu:")] = _v
COMP_ORDER_AFTER = {"Snackbar": "Toggle", "Sheet": "Snackbar", "Text field": "Command bar", "Reading": "Feed card"}


def load_fonts():
    """Reader faces (Literata, Inter, Atkinson Hyperlegible Next, OpenDyslexic) from the app's own assets,
    as bytes (the flatpak cannot read the repo path). Session-only: run before drawing Reading."""
    import base64, glob
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "ui", "assets", "fonts")
    for fp in sorted(glob.glob(os.path.join(root, "*-Regular.ttf"))):
        try: L.cmd("text.loadFont", {"data": base64.b64encode(open(fp, "rb").read()).decode()})
        except Exception as e: print("font", fp, e)


def partial_clear(pid, only):
    """Delete only the named top-level artboards, close the gaps, return the y to append at.
    Keeps every other main component (instances on other pages stay linked)."""
    L.cmd("page.select", {"id": pid})
    doc = L.tool("inspect_document", {"depth": 1, "fields": ["name", "y", "height"]})
    kids = [c for p in doc["pages"] if "children" in p for c in p["children"]]
    gone = [c["id"] for c in kids if c["name"] in only]
    if gone: L.cmd("edit.delete", {"ids": gone})
    y = 0
    for c in sorted((c for c in kids if c["name"] not in only), key=lambda c: c["y"]):
        if abs(c["y"] - y) > 0.5: L.cmd("node.set", {"ids": [c["id"]], "y": y})
        y += c["height"] + gap
    return y


def components(pid, only=None):
    load_fonts()
    Y0 = partial_clear(pid, only) if only else (clear_page(pid) or 0)
    L.cmd("page.select", {"id": pid})
    t = VT["Tang Light"]
    groups = []           # (set name, [(variant name, builder fn, w, h)])

    def comp(fn, w, h):
        return (fn, w, h)

    def dim(b, f, op=0.4):                       # disabled look: the whole variant at 40 %
        for st_ in b.steps:
            if st_.get("as") == f["$ref"]: st_["params"]["props"]["opacity"] = op
        return f
    def skel(b, f, w, h, r=16, lines=((16, 0.5), (40, 0.8), (64, 0.6))):   # loading skeleton
        b.rect(f, 4, 4, w, h, t["surface"], r, stroke=t["muted"], sw=1)
        for yy_, frac in lines: b.rect(f, 20, 4 + yy_ + (h - 96 if h > 120 else 0), (w - 40) * frac, 10, t["muted"], 4)
        if h > 120: b.rect(f, 6, 6, w - 4, h - 104, t["muted"], 20)
    def spill(mode, st):
        """Mirrors tang_ui::animated_search_pill. mode = the input mode you are typing in;
        the key names the other one. The body rests at y = 8 (8 dp reserved above it for
        the lift and ring, as in code: RESERVED_ABOVE)."""
        Y0 = 8
        def fn(b, f):
            focused = st in ("Focused", "Filled")
            q = {"Filled": ("744" if mode == "T9" else "sig")}.get(st)
            key = "ABC" if mode == "T9" else "T9"
            if st == "Disabled": dim(b, f)
            if st == "Read-only":        # query shown, no caret, no key, no shadow
                b.rect(f, 16, Y0, W - 32, K.PILL_H, t["surface"], K.PILL_R, stroke=t["text"], sw=1)
                b.text(f, "sig", 16 + K.PILL_INSET, Y0 + 14, K.BODY, K.PILL_TEXT, t["text"]); return
            if focused:
                # Focus (code: LIFT 4, RING 2, RING_GAP 2): the body lifts 4 dp up-left, so the
                # shadow left at rest reads 8 dp; a 2 dp accent ring sits 2 dp outside the lifted
                # body at the top-left and is flush with the shadow's outer edge at the bottom-right.
                K.pill_focus(b, f, t, Y0)                                            # shadow at rest + ring
                K.pill(b, f, t, Y0 - 4, x0=12, kb=key, q=q)
                if st == "Focused":      # placeholder stays; 20 dp caret in the padding (EMPTY_CARET_X = -6)
                    b.rect(f, 12 + K.PILL_INSET - 6, Y0 - 4 + 14, 2, 20, t["bg"], 1)
            else:
                K.pill(b, f, t, Y0, kb=key, q=q)
            if st == "Error":            # ring + icon + message: never colour alone
                b.rect(f, 12, Y0 - 4, W - 24, 60, "none", 28, stroke=t["accent2"], sw=2)
                b.ell(f, 24, Y0 + 72, 6, t["accent2"]); b.text(f, "!", 18, Y0 + 64, K.SUBF, 12, t["bg"], w=12, align="center")
                b.text(f, "Couldn't load your apps · tap to retry", 36, Y0 + 64, K.BODY, 12, t["text"])
            if st == "Loading":          # not colour-only: 4 dp progress bar inside the command bar, 24 dp inset
                b.rect(f, 40, Y0 + 36, W - 80, 4, t["dim"], 2, opacity=0.5)
                b.rect(f, 40, Y0 + 36, (W - 80) * 0.4, 4, t["accent"], 2)
        return fn
    groups.append(("Command bar", [(f"Mode={m}, State={st}", spill(m, st), W, 72)
                                   for m in ("T9", "ABC") for st in ("Empty", "Focused", "Filled")]
                                  + [("Mode=T9, State=Loading", spill("T9", "Loading"), W, 72), ("Mode=T9, State=Error", spill("T9", "Error"), W, 96),
                                     ("Mode=T9, State=Disabled", spill("T9", "Disabled"), W, 72), ("Mode=T9, State=Read-only", spill("T9", "Read-only"), W, 72)]))
    # One component for every way an app's icon is drawn: Letter is the fallback (no icon
    # image yet, or none), Tinted is the icon recoloured by the workspace theme.
    groups.append(("App icon", [(f"Style=Letter, Size={s}", (lambda s=s: lambda b, f: K.tile(b, f, 4, 4, s, "S", t, t["accent"]))(), s + 8, s + 8) for s in (48, 32, 24)]
                               + [(f"Style=Tinted, Size={s}", (lambda s=s: lambda b, f: K.tinted_icon(b, f, t, s / 2 + 4, 4, s, "S"))(), s + 8, s + 8) for s in (48, 32)]
                               # With its label: plain text, no chip or backdrop, in rems (font scale)
                               + [(f"Style=Letter, Size=48, Label=Font {fs_}×", (lambda fs_=fs_: lambda b, f: (K.tile(b, f, 24, 4, 48, "C", t, t["accent"]),
                                   K.label_chip(b, f, t, 48, 60, "Calendar", avail=96, scale=fs_)))(), 96, 64 + int(24 * fs_)) for fs_ in (1, 1.5, 2)]
                               # Shape: the system mask by default (circle); Home settings can override it
                               + [(f"Style=Letter, Size=48, Shape={nm}", (lambda nm=nm: lambda b, f: K.tile(b, f, 4, 4, 48, "S", t, t["accent"], shape="Circle" if nm == "System" else nm))(), 56, 56)
                                  for nm in ["System"] + K.SHAPE_ORDER]))
    # Results: the rows and the card that holds them (merged from Result row).
    RW_ = W - 24
    APP = dict(kind="app", name="Signal", match=1, reason="app · 42 opens")
    SET = dict(kind="setting", name="Screen timeout", match=1)
    SETP = dict(kind="setting", name="Scramble PIN layout", match=1, parent="Security", tag="GrapheneOS")
    MIX = [dict(kind="setting", name="Security", match=1), dict(kind="setting", name="Screen saver", match=1),
           dict(kind="app", name="Spotify", match=1), SETP, dict(kind="app", name="Amazon Shopping", match=8),
           dict(kind="app", name="Settings", match=1), dict(kind="setting", name="Sound", match=1),
           dict(kind="app", name="Signal", match=1, reason="app · 42 opens")]
    def rowv(item, pressed=False):
        return lambda b, f: (b.rect(f, 0, 0, RW_, ROWH + 8, t["surface"], 12), K.result_row(b, f, t, 0, 4, RW_, item, pressed))
    def cardv(items, max_h):
        def fn(b, f):
            K.results_card(b, f, t, items, 4, max_h + 4, RW_ - 8, max_h)
        return fn
    ROWH = K.ROWH
    groups.append(("Results", [
        ("Part=Row, Kind=App, State=Default", rowv(APP), RW_, ROWH + 8),
        ("Part=Row, Kind=App, State=Pressed", rowv(APP, True), RW_, ROWH + 8),
        ("Part=Row, Kind=App, State=Offline", rowv(dict(APP, offline=True)), RW_, ROWH + 8),
        ("Part=Row, Kind=Setting, State=Default", rowv(SET), RW_, ROWH + 8),
        ("Part=Row, Kind=Setting, State=In a section", rowv(SETP), RW_, ROWH + 8),
        ("Part=Card, List=Short", cardv(MIX[-3:], 3 * ROWH + 8), RW_, 3 * ROWH + 24),
        ("Part=Card, List=Long", cardv(MIX, 5 * ROWH + 8), RW_, 5 * ROWH + 24),
    ]))
    # Round button: a sticker (2 dp text shadow); Pressed lands on the shadow.
    def rbtn(ic, st):
        def fn(b, f):
            if st == "Disabled": dim(b, f)
            if st == "Focused": b.ell(f, 20, 20, 22, "none", stroke=t["accent"], sw=2)
            d = 2 if st == "Pressed" else 0
            b.ell(f, 22, 22, 16, t["text"])                                   # hard shadow, 2 dp
            b.ell(f, 20 + d, 20 + d, 16, t["accent"] if st == "Pressed" else t["muted"])
            K.ICONS[ic](b, f, 8 + d, 8 + d, t["bg"] if st == "Pressed" else t["text"])
        return fn
    groups.append(("Round button", [(f"Icon={ic}, State={st}", rbtn(ic, st), 48, 48)
                                    for st in ("Default", "Pressed", "Focused", "Disabled") for ic in ("info", "hide", "trash", "open")]))
    # Toggle: a sticker (2 dp text shadow under the track); Pressed lands on the shadow.
    def tgl(on, st):
        def fn(b, f):
            if st == "Disabled": dim(b, f)
            if st == "Focused": b.rect(f, 0, 0, 44, 28, "none", 14, stroke=t["accent"], sw=2)
            d = 2 if st == "Pressed" else 0
            b.rect(f, 6, 6, 36, 20, t["text"], 10)
            K.toggle(b, f, t, 4 + d, 4 + d, on)
        return fn
    groups.append(("Toggle", [(f"Value={'On' if on else 'Off'}, State={st}", tgl(on, st), 48, 32)
                              for st in ("Default", "Pressed", "Disabled") for on in (True, False)]
                             + [("Value=Off, State=Focused", tgl(False, "Focused"), 48, 32), ("Value=On, State=Pending", (lambda b, f: (b.rect(f, 6, 6, 36, 20, t["text"], 10), b.rect(f, 4, 4, 36, 20, t["accent"], 10), b.rect(f, 4 + 19 - 4, 4 + 2, 16, 16, t["surface"], 8, opacity=0.85))), 48, 32)]))
    def chip(sel, st):
        def fn(b, f):
            if st == "Disabled": dim(b, f)
            if st == "Focused": b.rect(f, -4, -4, 104, 40, "none", 20, stroke=t["accent"], sw=2)
            fill = t["text"] if sel else (t["muted"] if st == "Pressed" else t["surface"])
            d = 2 if st == "Pressed" else 0
            if sel: b.rect(f, 2, 2, 96, 32, t["accent"], 16)            # only the selected chip is a sticker
            b.rect(f, d, d, 96, 32, fill, 16, stroke=t["text"], sw=1)
            b.text(f, "Tech", d, 8 + d, K.BODY, 12, t["bg"] if sel else t["text"], w=96, align="center")
        return fn
    # Context menu: the long-press popup (popup_v2), on its own.
    def menu(tab, side, overflow=False):
        sc = ["History", "Scientific", "Converter"] + (["Unit prices", "Tip split", "Currency", "Dates"] if overflow else [])
        perms = K.PERMS_LONG if overflow else K.PERMS
        PW, PAD, HEAD, TABS = min(256, K.W - 32), 8, 24, 34
        nat = PAD + HEAD + TABS + PAD + max((1 + len(sc)) * K.LH + K.ACT_FOOT, len(perms) * K.LH + K.PERM_FOOT)
        ph = min(nat, 300) if overflow else nat
        anchor_h = K.ROWH
        def fn(b, f):
            if side == "Above":   # anchor below the menu: notch points down at it
                top = ph + 14
                K.popup_v2(b, f, t, top, tab.lower(), "Calculator", sc, perms, 4, top + anchor_h + 10, PX=4)
            else:                 # anchor above: notch points up
                K.popup_v2(b, f, t, 4, tab.lower(), "Calculator", sc, perms, 0, 4 + anchor_h + 10 + ph, PX=4)
        return fn, PW + 12, ph + anchor_h + 28
    variants = []
    for tab in ("Actions", "Permissions"):
        for side in ("Above", "Below"):
            fn, w_, h_ = menu(tab, side)
            variants.append((f"Tab={tab}, Side={side}", fn, w_, h_))
    fn, w_, h_ = menu("Actions", "Above", overflow=True)
    variants.append(("Tab=Actions, Side=Above, Overflow=Scrolls", fn, w_, h_))
    groups.append(("Context menu", variants))
    groups.append(("Chip", [(f"Kind=Filter, Selected={'True' if s_ else 'False'}, State={st}", chip(s_, st), 96, 32)
                            for s_, st in ((True, "Default"), (False, "Default"), (False, "Pressed"), (False, "Focused"), (False, "Disabled"))]
                           + [("Kind=Hint, Selected=True, State=Default", lambda b, f: (b.rect(f, 0, 0, 240, 32, t["text"], 16), b.text(f, "Dock's full · swap with the Camera thang", 0, 8, K.BODY, 12, t["bg"], w=240, align="center")), 240, 32)]))
    groups.append(("Workspace bar", [(f"Current={w}", (lambda i=i: lambda b, f: K.ws_chips(b, f, t, 8, i))(), W, 44) for i, w in enumerate(K.WS)]))
    groups.append(("Lowdown", [("Kind=Date", lambda b, f: K.lowdown(b, f, t, 10, K.GL_FULL, weather="14°"), W, 76),
                              ("Kind=Event", lambda b, f: K.lowdown(b, f, t, 10, [(K.g_cal, "13:00 – 13:30 · Room 3", None)], headline="Standup in 25 min", weather="14°"), W, 76)]))
    groups.append(("Folder tile", [("Size=Large", lambda b, f: K.folder_tile(b, f, t, 34, 6, 54, "Social", K.SOCIAL, label=True), 70, 96),
                                   ("Size=Small", lambda b, f: K.folder_tile(b, f, t, 20, 10, 26, "Social", K.SOCIAL, label=False), 44, 44)]))
    def art(i, unread=None, img=None):
        a = list(K.ARTICLES[i])
        if unread is not None: a[4] = unread
        if img is not None: a[5] = img
        return tuple(a)
    groups.append(("Feed card", [("Type=Hero, State=Unread", lambda b, f: K.hero_card(b, f, t, 4, 4, W - 32, art(0, True), 3), W - 24, 296),
                                 ("Type=Hero, State=Read", lambda b, f: K.hero_card(b, f, t, 4, 4, W - 32, art(0, False), 3), W - 24, 296),
                                 ("Type=Compact, State=Unread", lambda b, f: K.compact_card(b, f, t, 4, 4, W - 32, art(2, True, True), 8), W - 24, 136),
                                 ("Type=Compact, State=Read", lambda b, f: K.compact_card(b, f, t, 4, 4, W - 32, art(2, False, True), 8), W - 24, 136),
                                 ("Type=Compact, State=Pressed", lambda b, f: K.compact_card(b, f, t, 4, 4, W - 32, art(2, True, True), 8, pressed=True), W - 24, 136),
                                 ("Type=Compact, State=Focused", lambda b, f: (b.rect(f, 0, 0, W - 24, 136, "none", 22, stroke=t["accent"], sw=2),
                                                                               K.compact_card(b, f, t, 4, 4, W - 32, art(2, True, True), 8)), W - 24, 136),
                                 ("Type=Text only, State=Unread", lambda b, f: K.compact_card(b, f, t, 4, 4, W - 32, art(1, True, False), 8), W - 24, 136),
                                 ("Type=Hero, State=Loading", lambda b, f: skel(b, f, W - 32, 286, 22), W - 24, 296),
                                 ("Type=Compact, State=Loading", lambda b, f: skel(b, f, W - 32, 128, 18), W - 24, 136)]))
    groups.append(("Recording row", [(f"State={st}", (lambda st=st: lambda b, f: K.rec_row(b, f, t, 4, 4, W - 32, K.RECS[0][1][0], expanded=(st == "Playing"),
                                                                                        selected=(True if st == "Selected" else None)))(), W - 20, 216 if st == "Playing" else 80)
                                     for st in ("Default", "Playing", "Selected")]
                                    + [("State=Selecting", lambda b, f: K.rec_row(b, f, t, 4, 4, W - 32, K.RECS[0][1][0], selected=False), W - 20, 74)]))

    def moved_card(b, f):   # Text field now lives on the Form components page (forms.py text_field)
        b.rect(f, 0, 0, 480, 120, t["surface"], 16, stroke=t["accent"], sw=2)
        b.text(f, "Moved to Form components", 24, 24, K.SUBF, 18, t["text"])
        b.text(f, "Text field, Boxed sheet field, Command bar input, Inline fields, Code editor and Form submit bar are documented on the Form components page.", 24, 56, K.BODY, 12, t["dim"], w=432)
    for gname_, vs_ in CM.groups(t):
        if gname_ == "Text field": vs_ = [("Moved", moved_card, 480, 120)]
        if gname_ == "Context menu+":
            next(g for g in groups if g[0] == "Context menu")[1].extend(vs_); continue
        at = next(i for i, g in enumerate(groups) if g[0] == COMP_ORDER_AFTER.get(gname_, groups[-1][0]))
        groups.insert(at + 1, (gname_, vs_))
    at = next(i for i, g in enumerate(groups) if g[0] == COMP_ORDER_AFTER["Sheet"])
    groups.insert(at + 1, ("Sheet", None))   # forms.py board engine (motion strips); buttons are Form components instances
    order = [g[0] for g in groups]
    if only: groups = [g for g in groups if g[0] in only]
    sheet_board = None
    b = K.B(); CUR["b"] = b
    roots = []              # (group index, variant name, ref)
    AW, PADA, COL = 1536, 64, 256
    RX = PADA + COL + PADA                      # right column x
    RW = AW - RX - PADA                         # right column width
    plans = []                                   # per group: artboard ref, y offsets for instances/themes
    Y = Y0
    def txt(par, x, y, text, font, size, fill, w=None, **kw):
        p = {"type": "text", "parent": par, "x": x, "y": y, "text": text, "props": dict(font, fontSize=size, fill=fill, **kw)}
        if w: p["width"] = w; p["props"]["textAutoResize"] = "height"
        return b._add(p)
    for gi, (gname, variants) in enumerate(groups):
        if gname == "Sheet":
            import forms as FM
            spec = CM.sheet_spec(FM.t, form_ids())
            sb, splan = FM.build_board(spec, Y)
            sheet_board = (spec, sb, splan)
            plans.append(None); Y += splan["AH"] + 64
            continue
        desc, props, toks, code = DOCS[gname]
        # right column: variants, then states (label + instance), then themes
        ry = PADA
        vy = ry + 32
        x = 0; rowh = 0; vpos = []
        for vname, fn, w, h in variants:
            if x and x + w > RW: x = 0; vy += rowh + 32; rowh = 0
            vpos.append((x, vy)); x += w + 32; rowh = max(rowh, h)
        sy = vy + rowh + 64 + 32                 # combineVariants adds padding around the set
        x = 0; rowh = 0; spos = []
        cy = sy + 64 + (32 if gname in STATE_NOTES else 0) + 64   # heading, note, then label + caption
        for vname, fn, w, h in variants:
            lw = max(w, 160)
            if x and x + lw > RW: x = 0; cy += rowh + 32 + 64; rowh = 0
            spos.append((x, cy)); x += lw + 32; rowh = max(rowh, h)
        ty = cy + rowh + 64
        dw, dh = variants[0][2], variants[0][3]
        tw = max(dw + 32, 128)
        per = max(1, min(4, (RW + 32) // (tw + 32)))     # wide components wrap to 2 or 1 per row
        trows = (2 + per - 1) // per
        tend = ty + 48 + trows * (dh + 32 + 48)
        # left column height estimate
        # Doc column height: the same steps the placement below takes (one source of truth).
        def lines_of(text_): return len(text_) // DOC_CPL + 1     # DM Mono 12 in 256 dp wraps at ~30 chars
        heads = (("PROPERTIES", props), ("TOKENS", toks), ("CODE", [code])) + ((("MOTION", MOTION[gname]),) if gname in MOTION else ())
        lh = PADA + 48 * (2 if len(gname) > 11 else 1) + 24 + lines_of(desc) * 16 + 32
        for _, lines_ in heads:
            lh += 24 + sum(16 * lines_of(ln) + 8 for ln in lines_) + 16
        AH = max(tend, lh) + PADA
        ab = b.frame(gname, 0, Y, AW, AH, PAPER, clip=False)
        # doc column
        txt(ab, PADA, PADA, gname, K.DISP, 34, INK, w=COL)
        ly = PADA + 48 * (2 if len(gname) > 11 else 1) + 24          # Shrikhand 34 wraps past ~11 chars at 256
        txt(ab, PADA, ly, desc, K.BODY, 12, INK, w=COL); ly += lines_of(desc) * 16 + 32
        for head, lines in heads:
            txt(ab, PADA, ly, head, K.BODY, 9, DIM, letterSpacing="20%"); ly += 24
            for ln in lines:
                txt(ab, PADA, ly, ln, K.BODY, 12, INK, w=COL); ly += 16 * lines_of(ln) + 8
            ly += 16
        # right column headers
        txt(ab, RX, ry, "VARIANTS", K.BODY, 9, DIM, letterSpacing="20%")
        txt(ab, RX, sy, "States", K.SUBF, 24, INK)
        if gname in STATE_NOTES: txt(ab, RX, sy + 40, STATE_NOTES[gname], K.BODY, 12, INK, w=RW)
        txt(ab, RX, ty, "Light and dark", K.SUBF, 24, INK)
        for (vname, fn, w, h), (vx, vyy) in zip(variants, vpos):
            f = b.frame(vname, RX + vx, vyy, w, h, "#00000000", parent=ab, clip=False)
            fn(b, f)
            roots.append((gi, vname, f))
        for (vname, fn, w, h), (sx, cyy) in zip(variants, spos):
            label = ", ".join(p_.split("=")[1] for p_ in vname.split(", ")) if "=" in vname else vname
            txt(ab, RX + sx, cyy - 64, label, K.SUBF, 16, INK)
            cap = [CAPTIONS.get(f"{gname}:{k}", CAPTIONS.get(k)) for k in label.split(", ") if f"{gname}:{k}" in CAPTIONS or k in CAPTIONS]
            if cap: txt(ab, RX + sx, cyy - 40, cap[0], K.BODY, 10, DIM, w=max(w, 160))
        plans.append((ab, [(RX + sx, cyy) for sx, cyy in spos], (RX, ty + 48, tw, dh, per)))
        Y += AH + 64
    for s_ in b.steps:   # library components always bind; artboards show them in Tang Light
        s_.pop("_th", None)
        pr = s_.get("params", {}).get("props") or {}
        for k in ("fill", "stroke"):
            if isinstance(pr.get(k), dict) and "$var" in pr[k]: pr[k] = {"$var": pr[k]["$var"]}
    out = L.batch(b.steps, "Components") if b.steps else []
    idmap = {}
    for st, res in zip(b.steps, out):
        if st.get("as") and isinstance(res, dict) and "id" in res: idmap[st["as"]] = res["id"]
    sets = []
    if sheet_board:
        import forms as FM
        spec, sb, splan = sheet_board
        ab_sheet, sid = FM.realise(spec, sb, splan)
        hide_hits(sid)
        sets.append(("Sheet", sid)); SHEET["ab"] = ab_sheet
    for gi, (gname, variants) in enumerate(groups):
        if plans[gi] is None: continue
        ab_id = idmap[plans[gi][0]["$ref"]]
        L.cmd("variable.setMode", {"ids": [ab_id], "collection": "Theme", "mode": "Tang Light"})   # mocks: Tang only
        ids = [idmap[r["$ref"]] for g, vn, r in roots if g == gi]
        made = L.cmd("component.createMultiple", {"ids": ids})
        cids = [m["id"] if isinstance(m, dict) else m for m in (made if isinstance(made, list) else made.get("ids", made.get("components", [])))] or ids
        if len(variants) > 1:
            res = L.cmd("component.combineVariants", {"ids": cids})
            sid = res.get("id") if isinstance(res, dict) else None
            if sid: L.tool("set_properties", {"ids": [sid], "props": {"name": gname}})
            sets.append((gname, sid or cids[0]))
        else:
            L.tool("set_properties", {"ids": cids, "props": {"name": gname}})
            sets.append((gname, cids[0]))
        # states: one instance per variant, under its label
        for cid, (ix, iy) in zip(cids, plans[gi][1]):
            try: L.cmd("instance.create", {"component": cid, "parent": ab_id, "x": ix, "y": iy})
            except Exception as e: print("state inst fail", gname, e)
        # themes: default variant in four modes
        tx, tyy, tw, dh, per = plans[gi][2]
        for j, mode in enumerate(("Tang Light", "Tang Dark")):
            fr = L.tool("create_node", {"type": "frame", "name": f"{gname} · {mode}", "parent": ab_id, "x": tx + (j % per) * (tw + 32), "y": tyy + (j // per) * (dh + 80),
                                         "width": tw, "height": dh + 32, "props": {"fill": {"$var": "bg"}, "cornerRadius": 16, "clip": True}})
            L.cmd("variable.setMode", {"ids": [fr["id"]], "collection": "Theme", "mode": mode})
            try: L.cmd("instance.create", {"component": cids[0], "parent": fr["id"], "x": 16, "y": 16})
            except Exception as e: print("theme inst fail", gname, e)
            L.tool("create_node", {"type": "text", "parent": ab_id, "x": tx + (j % per) * (tw + 32), "y": tyy + (j // per) * (dh + 80) + dh + 40, "text": mode,
                                   "props": dict(K.BODY, fontSize=10, fill=DIM)})
    if only: restack(pid, order)
    print("components:", len(sets))
    return sets


SHEET = {}


def form_ids():
    """{set name: {variant name: component id}} for the Form components page button sets."""
    pl = {q["name"]: q["id"] for q in L.cmd("page.list")}
    L.cmd("page.select", {"id": pl["Form components"]})
    doc = L.tool("inspect_document", {"depth": 3, "fields": ["name", "type"]})
    out = {}
    stack = list([q for q in doc["pages"] if "children" in q][0]["children"])
    while stack:
        c = stack.pop(0)
        if c.get("type") == "COMPONENT_SET": out.setdefault(c["name"], {v["name"]: v["id"] for v in c.get("children", [])}); continue
        stack += c.get("children", [])
    L.cmd("page.select", {"id": pl["Components"]})
    return out


def hide_hits(nid):
    """Nested Form button instances carry their 'Hit areas' overlay: hide it inside the Sheet mains."""
    hide = []
    def walk(n):
        if n.get("name") == "Hit areas": hide.append(n["id"]); return
        for c in n.get("children", []) or []: walk(c)
    walk(L.tool("get_node", {"id": nid, "depth": 4}))
    if hide: L.tool("set_properties", {"ids": hide, "props": {"visible": False}})


def restack(pid, order, gap=64):
    """After a partial rebuild (appended at the end), put the top-level artboards back in group order."""
    L.cmd("page.select", {"id": pid})
    doc = L.tool("inspect_document", {"depth": 1, "fields": ["name", "y", "height"]})
    kids = sorted((c for p in doc["pages"] if "children" in p for c in p["children"]), key=lambda c: c["y"])
    rank = {n: i for i, n in enumerate(order)}
    known = sorted((c for c in kids if c["name"] in rank), key=lambda c: rank[c["name"]])
    it = iter(known)
    seq = [next(it) if c["name"] in rank else c for c in kids]   # unknown boards keep their slots
    y = 0
    for c in seq:
        if abs(c["y"] - y) > 0.5: L.cmd("node.set", {"ids": [c["id"]], "y": y})
        y += c["height"] + gap


def themed_previews(sets, pid):
    """Instances of a few components in other Theme modes, to show the tokens at work."""
    L.cmd("page.select", {"id": pid})
    show = [s for s in sets if s[0] in ("Command bar", "Results", "Lowdown", "Feed card", "Recording row", "Workspace bar", "Chip", "Toggle")]
    x0 = 2000
    for j, mode in enumerate(("Tang Light", "Tang Dark")):
        fx = x0 + j * 480
        f = L.tool("create_node", {"type": "frame", "name": f"Preview · {mode}", "x": fx, "y": 120, "width": 440, "height": 1500, "props": {"fill": {"$var": "bg"}}})
        fid = f["id"]
        L.cmd("variable.setMode", {"ids": [fid], "collection": "Theme", "mode": mode})
        L.tool("create_node", {"type": "text", "parent": fid, "x": 16, "y": 12, "text": mode, "props": dict(K.SUBF, fontSize=18, fill={"$var": "text"})})
        yy = 50
        for name, sid in show:
            try:
                inst = L.cmd("instance.create", {"component": sid, "parent": fid, "x": 10, "y": yy})
                hh = L.tool("get_node", {"id": inst["id"]}).get("height", 80) if isinstance(inst, dict) else 80
            except Exception as e:
                print("inst fail", name, e); hh = 0
            yy += (hh or 80) + 20


if __name__ == "__main__":
    pl = L.pages()
    what = sys.argv[1:]
    if "components" in what:
        sets = components(pl["Components"])
    if "components-only" in what:   # rebuild just these Components artboards: polish.py components-only "Snackbar" "Context menu"
        sets = components(pl["Components"], only=[a for a in what if a != "components-only" and a not in PAGES])
    if any(pg in what or "all" in what for pg in PAGES): lib_ids(); print("library:", sorted(LIB))
    for page, secs in PAGES.items():
        if (page in what or "all" in what) and page not in pl:   # pages added after lib.pages(): create in PAGES order
            L.cmd("page.add", {"name": page})
            pl = {q["name"]: q["id"] for q in L.cmd("page.list")}
            names = [q["name"] for q in L.cmd("page.list")]
            prev = list(PAGES)[list(PAGES).index(page) - 1]
            L.cmd("page.move", {"id": pl[page], "index": names.index(prev) + 1})
            L.cmd("page.setBackground", {"id": pl[page], "color": "#EFE8DC"})
    for page, secs in PAGES.items():
        if page in what or "all" in what:
            run_page(page, secs, pl)
    L.P_.stdin.close(); L.P_.wait(timeout=10)
