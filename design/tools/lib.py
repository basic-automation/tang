"""Tang design library in FigCraft: Foundations (variables, styles) + Components (variant sets bound to theme variables)."""
import json, subprocess, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build as K

CMD = ["flatpak", "run", "--command=figcraft-cli", "ai.storyteller.figcraft", "mcp", "--attach", "7979", "--timeout", "300"]
P_ = subprocess.Popen(CMD, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_n = 0


def rpc(method, params=None, notify=False):
    global _n
    msg = {"jsonrpc": "2.0", "method": method}
    if params is not None: msg["params"] = params
    if not notify: _n += 1; msg["id"] = _n
    P_.stdin.write(json.dumps(msg) + "\n"); P_.stdin.flush()
    if notify: return None
    while True:
        r = json.loads(P_.stdout.readline())
        if r.get("id") == _n: return r


rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "lib", "version": "0"}})
rpc("notifications/initialized", notify=True)


def tool(name, args):
    r = rpc("tools/call", {"name": name, "arguments": args})
    res = r.get("result", {})
    txt = res.get("content", [{}])[0].get("text", "")
    if res.get("isError"): raise RuntimeError(f"{name}: {txt[:400]}")
    try: return json.loads(txt)
    except Exception: return txt


def cmd(c, p=None): return tool("run_command", {"command": c, "params": p or {}})


def batch(steps, label):
    out = tool("batch", {"label": label, "commands": steps})
    return out


# Theme variable modes: the five curated themes x light / dark ("Stone Light" ... "Tang Dark").
# Palettes live in build.CURATED (hand-tuned from each wallpaper set, WCAG AA checked; dark
# palettes keep the light accent's OKLCH hue within a few degrees). Light/dark is its own
# setting: any wallpaper works in either mode; wallpapers 1-2 default to light, 3-4 to dark.
ROLE_KEYS = ("mode", "bg", "surface", "text", "dim", "accent", "accent2", "muted", "hl")
THEMES_ALL = {k: {r: v_[r] for r in ROLE_KEYS} for k, v_ in K.THEMES.items()}
# wallpapers are relative to design/themes/ (source AVIF, 3000 px).
WALLPAPERS = {
    'Stone': ['stone theme/Macaubas_Giotto_honed.avif', 'stone theme/Valcamonica waterjet.avif', 'stone theme/Tropical Storm leather.avif', 'stone theme/Nero Assoluto honed Tafel.avif'],
    'Wood': ['wood theme/R55006_R4558_Rapport.avif', 'wood theme/Lausanne 3549.avif', 'wood theme/NV 3517.avif', 'wood theme/NV 3525.avif'],
    'Steel': ['steel theme/Edelstahl.avif', 'steel theme/Nital Etched Steel - Epoxy View.avif', 'steel theme/Montank Black honed.avif', 'steel theme/golden_steel_by_physics515_de0odu5.avif'],
    'Craft': ['craft theme/image-from-rawpixel-id-585132-jpeg.avif', 'craft theme/image-from-rawpixel-id-577359-jpeg.avif', 'craft theme/image-from-rawpixel-id-377617-jpeg.avif', 'craft theme/image-from-rawpixel-id-377680-jpeg.avif'],
    'Tang': ['tang theme/image-from-rawpixel-id-2287215-original_upscayl_2x_remacri-4x.avif', 'tang theme/image-from-rawpixel-id-2255365-jpeg_upscayl_2x_remacri-4x.avif', 'tang theme/image-from-rawpixel-id-324198-jpeg_upscayl_2x_remacri-4x.avif', 'tang theme/image-from-rawpixel-id-562007-original_upscayl_2x_remacri-4x.avif'],
}
CURATED = {n: dict(K.THEME_SETS[n], wallpapers=WALLPAPERS[n]) for n in K.THEME_SETS}
# Theme modes before light/dark: each of these becomes "<Theme> <its mode>" in place.
MODE_RENAME = {"Stone": "Stone Light", "Wood": "Wood Dark", "Steel": "Steel Dark", "Craft": "Craft Light", "Tang": "Tang Light"}
THEMES_DIR = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "themes")
WEBP_DIR = os.path.expanduser("~/.var/app/ai.storyteller.figcraft/data/avif")


def wallpaper_webp(rel):
    """FigCraft can't read AVIF: use <WEBP_DIR>/<basename>.webp, converting the AVIF from
    design/themes with ImageMagick (`magick in.avif out.webp`) when it is missing."""
    base = os.path.splitext(os.path.basename(rel))[0]
    out = os.path.join(WEBP_DIR, base + ".webp")
    if not os.path.exists(out):
        os.makedirs(WEBP_DIR, exist_ok=True)
        subprocess.run(["magick", os.path.join(THEMES_DIR, rel), out], check=True)
    return out


def add_modes():
    """Rename the pre-light/dark theme modes, add missing THEMES_ALL modes to the Theme collection
    in place (keeps bindings; never recreate the collection), then set_vars()."""
    col = next(c for c in cmd("variable.list")["collections"] if c["name"] == "Theme")
    have = {m["name"] for m in col["modes"]}
    for old, new in MODE_RENAME.items():
        if old in have and new not in have: cmd("variable.renameMode", {"collection": "Theme", "mode": old, "name": new}); have.add(new)
    for m in THEMES_ALL:
        if m not in have: cmd("variable.addMode", {"collection": "Theme", "name": m})


def old_modes():
    col = next(c for c in cmd("variable.list")["collections"] if c["name"] == "Theme")
    return [m["name"] for m in col["modes"] if m["name"] not in THEMES_ALL]


def remove_old_modes():
    """Delete Theme modes that are not one of THEMES_ALL (run once nothing uses them)."""
    for m in old_modes(): cmd("variable.removeMode", {"collection": "Theme", "mode": m})


ROLES = [("bg", "bg"), ("surface", "surface"), ("text", "text"), ("text_dim", "dim"), ("accent", "accent"), ("accent2", "accent2"), ("muted", "muted"), ("highlight", "hl")]
SIZES = {"border": 2, "border-thin": 1, "shadow": 4, "shadow-sm": 2, "radius-card": 20, "radius-pill": 24, "radius-tile": 16, "radius-item": 12,
         "row-result": 48, "row-popup": 40, "hit-min": 48, "icon-grid": 48, "icon-result": 32, "button-round": 36, "popup-max-w": 256}


def pow2ish(n):
    """True when n is a power of two or the sum of two powers of two."""
    n = int(n)
    if n != int(n) or n <= 0: return False
    return bin(n).count("1") <= 2


def pages():
    have = {p["name"]: p["id"] for p in cmd("page.list")}
    want = ["Cover", "Foundations", "Components", "Search & popup", "Home, dock & drawer", "Density", "Folders",
            "Workspaces & themes", "Lowdown & icons", "Feed", "GrapheneOS"]
    for w in want:
        if w not in have: cmd("page.add", {"name": w})
    pl = {p["name"]: p["id"] for p in cmd("page.list")}
    for w in want: cmd("page.setBackground", {"id": pl[w], "color": "#EFE8DC"})
    return pl


def variables():
    cols = {c["name"] for c in cmd("variable.list").get("collections", [])}
    for c in list(cols):
        if c in ("ProbeTheme", "Theme", "Palette", "Size"): cmd("variable.deleteCollection", {"collection": c})
    names = list(THEMES_ALL)
    cmd("variable.createCollection", {"name": "Theme", "modes": names})
    for vn, key in ROLES:
        cmd("variable.create", {"collection": "Theme", "name": vn, "type": "color",
                                "values": {m: THEMES_ALL[m][key] for m in names},
                                "description": f"Tang theme role `{vn}`"})
    cmd("variable.createCollection", {"name": "Palette", "modes": ["Retro Stripe"]})
    for n, v in K.P.items(): cmd("variable.create", {"collection": "Palette", "name": n, "type": "color", "value": v})
    cmd("variable.createCollection", {"name": "Size", "modes": ["Default"]})
    for n, v in SIZES.items(): cmd("variable.create", {"collection": "Size", "name": n, "type": "number", "value": v})


TW = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "tailwind_theme.json")))


def set_vars():
    """Update Theme, Palette and Size variables in place (keeps every existing binding)."""
    for n, v_ in SIZES.items(): cmd("variable.set", {"variable": n, "value": v_})
    names = list(THEMES_ALL)
    for vn, key in ROLES:
        for m in names: cmd("variable.set", {"variable": vn, "mode": m, "value": THEMES_ALL[m][key]})
        tw = "hand-tuned per theme and mode"
    for n, hx in K.P.items():
        cmd("variable.set", {"variable": n, "value": hx})
        cmd("variable.update", {"variable": n, "description": f"Retro Stripe `{n}` = Tailwind {TW['palette'][n]}"})
        cmd("variable.update", {"variable": vn, "description": f"Tang theme role `{vn}` (Tailwind v4 OKLCH). {tw}"})


def v(role): return {"$var": role}


TYPE = [("H1", K.DISP, 34, None), ("H2", K.SUBF, 24, None), ("H3", K.SUBF, 18, None), ("H4", K.SUBF, 16, None),
        ("P", K.BODY, 12, None), ("Details", K.BODY, 10, None), ("Label", K.BODY, 9, 20)]
assert all(pow2ish(t_[2]) for t_ in TYPE) and all(pow2ish(v_) for v_ in SIZES.values())
OLD_TYPE = ["Display/Wordmark", "Display/Title", "Title/L", "Title/M", "Label/L", "Label/S", "Body/M", "Body/S", "Caption", "Overline"]


def section(b, par, title, x, y, w, h, sub=None):
    f = b.frame(title, x, y, w, h, "#FBF6EE", parent=par, clip=False)
    b._add({"type": "text", "parent": f, "x": 32, "y": 28, "text": title, "props": dict(K.SUBF, fontSize=26, fill="#13304A")})
    if sub: b._add({"type": "text", "parent": f, "x": 32, "y": 66, "text": sub, "width": w - 64, "props": dict(K.BODY, fontSize=13, fill="#2F6E99", textAutoResize="height")})
    return f

import math
INF = math.inf
# Icon shapes follow CSS corner-shape (shared with the app): each corner keeps an R x R box and its
# curve is a superellipse with exponent n = 2^K from the box's inner corner. K: bevel 0, round 1,
# squircle log2(3) (|x|^3+|y|^3=1), square inf (sharp), scoop -1 (concave), notch -inf (step).
K_SQ = math.log2(3)
# (R as a fraction of icon size, K) per corner: TL, TR, BR, BL.
SHAPES = {
    "Squircle": [(0.5, K_SQ)] * 4,
    "Round": [(0.30, 1)] * 4,
    "Bevel": [(0.22, 0)] * 4,
    "Notch": [(0.16, -INF)] * 4,
    "Scoop": [(0.24, -1)] * 4,
    "Leaf": [(0.5, 1), (0, INF), (0.5, 1), (0, INF)],
    "Circle": [(0.5, 1)] * 4,
    "Square": [(0, INF)] * 4,
    "Teardrop": [(0.5, 1), (0.5, 1), (0.125, 1), (0.5, 1)],   # existing definition (32,32,8,32 at 64 dp)
}
OLD_SQUIRCLE = [(0.36, 1)] * 4       # rejected rounded rect
SHAPE_CAPTION = {"Squircle": "R 50% · K 1.585 (n=3)", "Round": "R 30% · K 1 (n=2)", "Bevel": "R 22% · K 0 (n=1)",
                 "Notch": "R 16% · K -inf", "Scoop": "R 24% · K -1 (n=1/2)", "Leaf": "TL+BR R 50% K 1 · TR+BL square",
                 "Circle": "R 50% · K 1 (n=2)", "Square": "R 0", "Teardrop": "R 50% · BR R 12.5% · K 1"}
# Proposed theme defaults (pending review): shape + why it fits the material. build.THEME_SETS unchanged.
PROPOSED = {"Stone": ("Bevel", "cut-stone chamfer"), "Wood": ("Round", "routed roundover"), "Steel": ("Notch", "stamped plate"),
            "Craft": ("Scoop", "ticket stub"), "Tang": ("Leaf", "citrus leaf")}


def corner_pts(R, K_, steps=24):
    """Top-left corner curve in box [0,R]^2 from (0,R) to (R,0): CSS corner-shape superellipse(K), n = 2^K."""
    if R <= 0 or K_ == INF: return [(0, 0)]
    if K_ == -INF: return [(0, R), (R, R), (R, 0)]
    n = 2 ** K_; out = []
    for i in range(steps + 1):
        t = (math.pi / 2) * i / steps
        out.append((R - R * abs(math.cos(t)) ** (2 / n), R - R * abs(math.sin(t)) ** (2 / n)))
    return out


def shape_poly(w, h, corners):
    """corners: [(R, K)] for TL, TR, BR, BL in absolute units -> closed polygon points."""
    out = []
    for idx, (R, K_) in enumerate(corners):
        for (x, y) in corner_pts(R, K_):
            out.append([(x, y), (w - y, x), (w - x, h - y), (y, h - x)][idx])
    return out


def shape_path(b, par, x, y, s, name, fill, opacity=None, corners=None):
    """Draw icon shape `name` (or explicit fractional corners) as a closed filled vector at (x, y), size s."""
    cs = [(R * s, K_) for R, K_ in (corners or SHAPES[name])]
    pts = [(x + px, y + py) for px, py in shape_poly(s, s, cs)]
    return b.path(par, pts, None, 0, fill=fill, closed=True, opacity=opacity)


def glyph(b, par, x, y, s, k, g):
    """Sample glyph k (0..3) centred in an s-sized icon at (x, y)."""
    u = s / 64
    if k == 0: b.ell(par, x + 32 * u, y + 32 * u, 14 * u, g)
    elif k == 1: b.rect(par, x + 18 * u, y + 18 * u, 28 * u, 28 * u, g, 6 * u)
    elif k == 2: b.rect(par, x + 14 * u, y + 28 * u, 36 * u, 8 * u, g, 4 * u); b.rect(par, x + 28 * u, y + 14 * u, 8 * u, 36 * u, g, 4 * u)
    else: b.ell(par, x + 32 * u, y + 32 * u, 16 * u, "none", stroke=g, sw=max(1.5, 6 * u))


def icon(b, par, x, y, s, shape, tinted, k, surface, accent):
    shape_path(b, par, x, y, s, shape, surface if tinted else ICON_COLS[k % 4])
    glyph(b, par, x, y, s, k, accent if tinted else "#FFFFFF")


ICON_COLS = ["#E8553B", "#2F8F6B", "#3D6FB6", "#F2B33D"]   # sample brand colours for "Original" icons


def themes_section(b, y):
    """Themes · curated presets: one card per CURATED theme (wallpapers + default mode, icon style, icon shape, light and dark colours)."""
    n = len(CURATED); ch = 560
    f = section(b, None, "Themes · curated presets", 0, y, 1960, 170 + n * (ch + 24),
                "A theme is a preset: a wallpaper set from the Cover page + icon style + icon shape + a light and a dark palette. Applying one copies the values; each then edits on its own. Colours are hand-tuned from the theme's wallpaper set and checked for WCAG AA.")
    b._add({"type": "text", "parent": f, "x": 32, "y": 112, "text": "Light/dark is its own setting: any wallpaper works in either mode. Wallpapers 1-2 open in Light, 3-4 in Dark by default.",
            "props": dict(K.SUBF, fontSize=16, fill="#13304A")})
    for i, (name, d) in enumerate(CURATED.items()):
        lt, dk = d["light"], d["dark"]
        cy = 160 + i * (ch + 24)
        c = b.frame(f"Theme {name}", 32, cy, 1896, ch, lt["bg"], parent=f, radii=(20, 20, 20, 20))
        b._add({"type": "text", "parent": c, "x": 28, "y": 24, "text": name, "props": dict(K.DISP, fontSize=34, fill=lt["text"])})
        b._add({"type": "text", "parent": c, "x": 28, "y": 80, "text": f"icons {d['icon_style']} · {PROPOSED[name][0]} (proposed) · Light + Dark", "props": dict(K.BODY, fontSize=12, fill=lt["dim"])})
        b._add({"type": "text", "parent": c, "x": 28, "y": 120, "text": "WALLPAPERS · DEFAULT MODE", "props": dict(K.BODY, fontSize=9, fill=lt["dim"], letterSpacing="20%")})
        for k in range(4):
            b._add({"type": "frame", "parent": c, "name": f"wp:{name} {k + 1}", "x": 28 + k * 124, "y": 144, "width": 112, "height": 242,
                    "props": {"fill": lt["muted"], "clip": True, "topLeftRadius": 12, "topRightRadius": 12, "bottomRightRadius": 12, "bottomLeftRadius": 12}})
            md = K.DEFAULT_MODE[k + 1].title()
            b._add({"type": "text", "parent": c, "x": 28 + k * 124, "y": 392, "text": f"{name} {k + 1} · {md}", "props": dict(K.BODY, fontSize=9, fill=lt["text"] if md == "Light" else lt["dim"])})
        # icon shape + style
        x0 = 560
        b._add({"type": "text", "parent": c, "x": x0, "y": 120, "text": "ICON SHAPE · STYLE", "props": dict(K.BODY, fontSize=9, fill=lt["dim"], letterSpacing="20%")})
        shp, why = PROPOSED[name]
        shape_path(b, c, x0, 144, 96, shp, lt["text"])
        b._add({"type": "text", "parent": c, "x": x0, "y": 248, "text": f"Shape: {shp} (proposed)", "props": dict(K.SUBF, fontSize=14, fill=lt["text"])})
        b._add({"type": "text", "parent": c, "x": x0, "y": 268, "text": f"{why} · proposed — pending review", "props": dict(K.BODY, fontSize=10, fill=lt["dim"])})
        for k in range(4):
            icon(b, c, x0 + 128 + k * 80, 160, 64, shp, d["icon_style"] == "Tinted", k, lt["surface"], lt["accent"])
        b._add({"type": "text", "parent": c, "x": x0 + 128, "y": 232, "text": d["icon_style"] + (" · monochrome glyph in accent on surface" if d["icon_style"] == "Tinted" else " · the app's own colours"), "props": dict(K.BODY, fontSize=11, fill=lt["dim"])})
        # colours: light row on the card, dark row on a dark plate
        for row, (lab, pal) in enumerate((("LIGHT", lt), ("DARK", dk))):
            ry = 300 + row * 128
            plate = b.frame(f"{name} {lab.title()} palette", x0 - 16, ry - 8, 1896 - x0 - 12, 120, pal["bg"], parent=c, radii=(14, 14, 14, 14))
            b._add({"type": "text", "parent": plate, "x": 16, "y": 12, "text": f"{lab} · {name} {lab.title()}", "props": dict(K.BODY, fontSize=9, fill=pal["dim"], letterSpacing="20%")})
            for j, (vn, key) in enumerate(ROLES):
                sx = 16 + j * 164
                b.rect(plate, sx, 40, 40, 40, pal[key], 10, stroke=pal["text"], sw=1)
                b._add({"type": "text", "parent": plate, "x": sx + 48, "y": 42, "text": vn, "props": dict(K.SUBF, fontSize=12, fill=pal["text"])})
                b._add({"type": "text", "parent": plate, "x": sx + 48, "y": 62, "text": pal[key], "props": dict(K.BODY, fontSize=10, fill=pal["dim"])})
    return f


SHAPE_ORDER = ["Squircle", "Round", "Bevel", "Notch", "Scoop", "Leaf", "Circle", "Square", "Teardrop"]


def shapes_section(b, y):
    """Icon shapes · CSS corner-shape: one column per shape, 96 / 48 / 24 dp, tinted + original."""
    cw = 208
    f = section(b, None, "Icon shapes · CSS corner-shape", 0, y, 1960, 560,
                "Shapes follow CSS corner-shape: superellipse(K) per corner, exponent 2^K. Each corner keeps an R x R box (R as % of icon size); K 0 bevel, 1 round, log2(3) squircle, inf square, -1 scoop, -inf notch. Drawn as vector paths from the same formula the app uses.")
    surf, acc = "#E6DCCB", "#13304A"
    for i, nm in enumerate(SHAPE_ORDER):
        x0 = 32 + i * cw
        b._add({"type": "text", "parent": f, "x": x0, "y": 120, "text": nm, "props": dict(K.SUBF, fontSize=16, fill="#13304A")})
        b._add({"type": "text", "parent": f, "x": x0, "y": 142, "text": SHAPE_CAPTION[nm], "width": cw - 16, "props": dict(K.BODY, fontSize=9, fill="#2F6E99", textAutoResize="height")})
        if nm == "Squircle":
            shape_path(b, f, x0, 184, 96, nm, "#13304A")
            b.path(f, [(x0 + px, 184 + py) for px, py in shape_poly(96, 96, [(R * 96, K_) for R, K_ in OLD_SQUIRCLE])], "#E8553B", 1.5, closed=True, opacity=0.6)
            b._add({"type": "text", "parent": f, "x": x0 + 104, "y": 184, "text": "old (rejected)", "props": dict(K.BODY, fontSize=9, fill="#E8553B")})
        else:
            shape_path(b, f, x0, 184, 96, nm, "#13304A")
        b._add({"type": "text", "parent": f, "x": x0, "y": 290, "text": "96 dp", "props": dict(K.BODY, fontSize=9, fill="#2F6E99")})
        b.rect(f, x0 - 8, 316, cw - 16, 150, surf, 14)
        icon(b, f, x0 + 4, 328, 48, nm, True, 0, "#FBF6EE", acc)
        icon(b, f, x0 + 64, 328, 48, nm, False, 1, None, None)
        icon(b, f, x0 + 4, 392, 24, nm, True, 2, "#FBF6EE", acc)
        icon(b, f, x0 + 40, 392, 24, nm, False, 3, None, None)
        b._add({"type": "text", "parent": f, "x": x0 + 4, "y": 428, "text": "48 / 24 dp · Tinted, Original", "props": dict(K.BODY, fontSize=9, fill="#2F6E99")})
    b._add({"type": "text", "parent": f, "x": 32, "y": 496, "text": "Squircle replaces the old 36% rounded rect (faint outline on the sample, rejected). Theme defaults on the theme cards below are proposed — pending review.",
            "props": dict(K.BODY, fontSize=12, fill="#13304A")})
    return f


def fill_wallpapers(steps, out):
    """Give each wp:<Theme> n frame its wallpaper: reuse the Cover frame's image fill (same
    name) when present, else place the WebP by path (wallpaper_webp)."""
    cover = {}
    pg = next(p for p in cmd("page.list") if p["name"] == "Cover")
    doc = tool("inspect_document", {"depth": 1, "allPages": True, "fields": ["name", "fills"]})
    for p in doc["pages"]:
        if p["id"] == pg["id"]:
            for ch in p.get("children", []):
                im = [x for x in ch.get("fills", []) if x.get("type") == "image"]
                if im: cover[ch["name"]] = im
    for st, res in zip(steps, out):
        nm = st["params"].get("name", "")
        if not nm.startswith("wp:"): continue
        wn = nm[3:]; th, k = wn.rsplit(" ", 1)
        if wn in cover:
            cmd("node.set", {"ids": [res["id"]], "fills": cover[wn]})
        else:
            cmd("image.place", {"path": wallpaper_webp(WALLPAPERS[th][int(k) - 1]), "target": res["id"], "mode": "fill"})


def foundations(page_id):
    cmd("page.select", {"id": page_id})
    doc = tool("inspect_document", {"depth": 1, "fields": ["name"]})
    kids = [c["id"] for p in doc["pages"] if "children" in p for c in p["children"]]
    if kids: cmd("edit.delete", {"ids": kids})
    b = K.B()
    # colour tokens per theme
    names = list(THEMES_ALL)
    f = section(b, None, "Colour tokens · Theme collection", 0, 0, 1960, 140 + len(names) * 64,
                "Every screen binds its colours to these roles; a frame's Theme mode picks the theme and light/dark: ten modes, five themes x Light / Dark. Hand-tuned from each theme's wallpaper set and checked for WCAG AA. Light/dark is its own setting: any wallpaper works in either mode. Wallpaper (auto) themes are generated on device from Monet + tang-palette.")
    for j, (vn, _) in enumerate(ROLES):
        b._add({"type": "text", "parent": f, "x": 260 + j * 206, "y": 104, "text": vn, "props": dict(K.BODY, fontSize=12, fill="#13304A")})
    for i, m in enumerate(names):
        y0 = 132 + i * 64
        b._add({"type": "text", "parent": f, "x": 32, "y": y0 + 14, "text": m, "props": dict(K.SUBF, fontSize=16, fill="#13304A")})
        b._add({"type": "text", "parent": f, "x": 32, "y": y0 + 36, "text": THEMES_ALL[m]["mode"], "props": dict(K.BODY, fontSize=11, fill="#2F6E99")})
        for j, (vn, key) in enumerate(ROLES):
            b.rect(f, 260 + j * 206, y0, 56, 48, THEMES_ALL[m][key], 12, stroke="#13304A", sw=1)
            if m in TW["themes"]:
                twn = TW["themes"][m][key]; L_, C_, H_ = TW["oklch"][twn]; sub_ = f"oklch({L_*100:.1f}% {C_:.3f} {H_:.0f})"
            else:
                twn = THEMES_ALL[m][key]; sub_ = "hand-tuned"
            b._add({"type": "text", "parent": f, "x": 260 + j * 206 + 64, "y": y0 + 8, "text": twn, "props": dict(K.SUBF, fontSize=12, fill="#13304A")})
            b._add({"type": "text", "parent": f, "x": 260 + j * 206 + 64, "y": y0 + 26, "text": sub_, "props": dict(K.BODY, fontSize=9, fill="#2F6E99")})
    # palette
    p = section(b, None, "Retro Stripe palette · Palette collection", 0, 140 + len(names) * 64 + 60, 1960, 280, "The nine colours of the bundled Retro Stripe wallpapers, as Tailwind CSS v4 colours (OKLCH).")
    for i, (n, hx) in enumerate(K.P.items()):
        b.rect(p, 32 + i * 184, 110, 160, 90, hx, 16, stroke="#13304A", sw=1.5)
        twn = TW["palette"][n]; L_, C_, H_ = TW["oklch"][twn]
        b._add({"type": "text", "parent": p, "x": 32 + i * 184, "y": 208, "text": f"{n} · {twn}", "props": dict(K.SUBF, fontSize=13, fill="#13304A")})
        b._add({"type": "text", "parent": p, "x": 32 + i * 184, "y": 228, "text": f"oklch({L_*100:.1f}% {C_:.3f} {H_:.0f})", "props": dict(K.BODY, fontSize=10, fill="#2F6E99")})
    # type ramp
    ty = 140 + len(names) * 64 + 60 + 320
    tf = section(b, None, "Type", 0, ty, 1700, 820, "Seven styles. H1 Shrikhand · H2–H4 Righteous · P, Details, Label DM Mono. All OFL, bundled with the app. Sizes are rems: 1 rem = 16 dp × the system font size, so every style grows with Android's Font size setting (see Rem sizing).")
    yy = 110
    for name, font, size, track in TYPE:
        spec = f"{font['fontFamily']} {size:g} dp = {size / 16:g} rem" + (f" · caps · +{track}%" if track else "")
        b._add({"type": "text", "parent": tf, "x": 32, "y": yy + 4, "text": name, "props": dict(K.SUBF, fontSize=16, fill="#13304A")})
        b._add({"type": "text", "parent": tf, "x": 32, "y": yy + 26, "text": spec, "props": dict(K.BODY, fontSize=10.5, fill="#2F6E99")})
        sample = "THE QUIET RETURN OF THE RSS READER" if track else "The quiet return of the RSS reader"
        pr = dict(font, fontSize=size, fill="#13304A")
        if track: pr["letterSpacing"] = f"{track}%"
        b._add({"type": "text", "parent": tf, "x": 260, "y": yy, "text": sample, "name": f"type:{name}", "props": pr})
        yy += max(52, size * 1.4) + 16
    b._add({"type": "text", "parent": tf, "x": 32, "y": yy + 20, "text": "Wordmark", "props": dict(K.SUBF, fontSize=16, fill="#13304A")})
    b._add({"type": "text", "parent": tf, "x": 32, "y": yy + 42, "text": "widget asset, not a text style", "props": dict(K.BODY, fontSize=10.5, fill="#2F6E99")})
    b._add({"type": "text", "parent": tf, "x": 260, "y": yy, "text": "Tang", "props": dict(K.DISP, fontSize=80, fill="#13304A")})
    # rem sizing
    ry = ty + 880
    rf = section(b, None, "Rem sizing · text follows the system font size", 0, ry, 1700, 520,
                 "1 rem = 16 dp × Android's font scale (Settings → Display → Font size; Configuration.fontScale), set on the window every frame (tang_ui::rem_size). Every font size is a rem (tang_ui::rem(n) = n / 16 rem), glyph text included, and the boxes that hold a line of text grow with it (app label row, badge and scrub bubbles, the wordmark region; the wordmark is capped to fit the width). Icons, touch targets, radii, shadows, the pill and result row heights stay in dp, as on Android.")
    for j, fs in enumerate((1.0, 1.3, 1.5, 2.0)):
        x0 = 32 + j * 410
        b._add({"type": "text", "parent": rf, "x": x0, "y": 150, "text": f"Font scale {fs:g}× · 1 rem = {16 * fs:g} dp", "props": dict(K.SUBF, fontSize=14, fill="#13304A")})
        b.rect(rf, x0, 180, 380, 300, "#1E2A3A", 20)
        b.rect(rf, x0 + 24, 204, 48, 48, "#F28A2E", 14, shadow=("#13304A", 2, 2))
        lab = K.fit_label("Organic Maps", 96, 12 * fs) or ""
        b._add({"type": "text", "parent": rf, "x": x0 + 48 - 48 + 1, "y": 258 + 1, "width": 96, "text": lab, "props": dict(K.BODY, fontSize=12 * fs, fill="#0B1220", textAlign="center", textAutoResize="height")})
        b._add({"type": "text", "parent": rf, "x": x0 + 48 - 48, "y": 258, "width": 96, "text": lab, "props": dict(K.BODY, fontSize=12 * fs, fill="#F4EDE1", textAlign="center", textAutoResize="height")})
        b._add({"type": "text", "parent": rf, "x": x0 + 140, "y": 204, "text": "App label · P 12 dp", "props": dict(K.BODY, fontSize=10, fill="#9FB4C8")})
        b._add({"type": "text", "parent": rf, "x": x0 + 140, "y": 222, "text": f"→ {12 * fs:g} dp", "props": dict(K.BODY, fontSize=10, fill="#9FB4C8")})
        b._add({"type": "text", "parent": rf, "x": x0 + 24, "y": 330, "text": "Signal", "props": dict(K.SUBF, fontSize=16 * fs, fill="#F4EDE1")})
        b._add({"type": "text", "parent": rf, "x": x0 + 24, "y": 330 + 20 * fs + 6, "text": "Result name · H4 16 dp", "props": dict(K.BODY, fontSize=10, fill="#9FB4C8")})
        b._add({"type": "text", "parent": rf, "x": x0 + 24, "y": 420, "width": 332, "text": "Body text in P grows the same way.", "props": dict(K.BODY, fontSize=12 * fs, fill="#F4EDE1", textAutoResize="height")})
    # sizes
    sy = ry + 580
    sf = section(b, None, "Size tokens · Size collection", 0, sy, 1700, 300, "Every size is a power of two or the sum of two powers of two (2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 32, 34, 36, 40, 48, 64…). These are dp at font scale 1: layout sizes stay put; text sizes and text rows follow the font size (Rem sizing).")
    for i, (n, val) in enumerate(SIZES.items()):
        x0 = 32 + (i % 8) * 206; y0 = 110 + (i // 8) * 90
        b._add({"type": "text", "parent": sf, "x": x0, "y": y0, "text": n, "props": dict(K.BODY, fontSize=12, fill="#2F6E99")})
        b._add({"type": "text", "parent": sf, "x": x0, "y": y0 + 22, "text": f"{val} dp", "props": dict(K.SUBF, fontSize=20, fill="#13304A")})
    # effects
    ey = sy + 360
    ef = section(b, None, "Effects", 0, ey, 1700, 300, "Blur-free offset shadows: the retro 'sticker' edge. Accent for cards and pills, text colour for tiles.")
    for i, (n, col, off) in enumerate((("Shadow/Card", "#F28A2E", 4), ("Shadow/Tile", "#13304A", 2), ("Shadow/Lifted", "#F28A2E", 6))):
        r_ = b.rect(ef, 32 + i * 260, 110, 200, 120, "#FBF1E1", 20, stroke="#13304A", shadow=(col, off, off), name=f"effect:{n}")
        b._add({"type": "text", "parent": ef, "x": 32 + i * 260, "y": 244, "text": f"{n} · ({off},{off}) 0 blur", "props": dict(K.BODY, fontSize=12, fill="#13304A")})
    shapes_section(b, ey + 360)
    themes_section(b, ey + 360 + 620)
    out = batch(b.steps, "Foundations")
    fill_wallpapers(b.steps, out)
    # styles from the sample nodes (drop the old ten text styles first)
    st = cmd("style.list"); st = st if isinstance(st, list) else st.get("styles", st)
    for x in st:
        if x["name"] in OLD_TYPE or x["name"] in [t_[0] for t_ in TYPE]: cmd("style.delete", {"style": x["id"]})
    ids = {}
    for st, res in zip(b.steps, out):
        nm = st["params"].get("name", "")
        if nm.startswith("type:") or nm.startswith("effect:"): ids[nm] = res["id"]
    for nm, i in ids.items():
        kind = "text" if nm.startswith("type:") else "effect"
        sname = nm.split(":", 1)[1]
        try: cmd("style.create", {"type": kind, "name": sname, "from": i})
        except RuntimeError as e: print("style fail", sname, e)
    return len(b.steps)


if __name__ == "__main__":
    what = sys.argv[1]
    pl = pages()
    if what == "foundations":
        add_modes()
        set_vars()
        print("foundations steps", foundations(pl["Foundations"]))
    elif what == "remove-old-modes":
        print("removing", old_modes()); remove_old_modes()
    P_.stdin.close(); P_.wait(timeout=10)
