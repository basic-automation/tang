"""Generate FigCraft batch steps for the Tang mocks. Writes one calls file per section."""
import json, math, random, sys

W, H = 412, 892
# App icon shape is driven by the system: icons use the system adaptive-icon mask
# (GrapheneOS default: circle), and letter tiles follow it (tang_ui::icon_shape).
# Each theme sets a default shape (CSS corner-shape paths, see SHAPES); Look & theme → Icon shape overrides it.
ICON_CORNER = 0.5

DISP = {"fontFamily": "Shrikhand", "fontStyle": "Regular"}
SUBF = {"fontFamily": "Righteous", "fontStyle": "Regular"}
BODY = {"fontFamily": "DM Mono", "fontStyle": "Medium"}
# Fixed design-system inks for spec cards and annotations (not a theme; no variables).
P = dict(cream="#FFEDD4", paper="#FFF7ED", navy="#052F4A", steel="#007595", teal="#0092B8", peach="#FFB86A", orange="#FF8904", red="#F54900", crimson="#C10007")
STR = [P["navy"], P["steel"], P["teal"], P["peach"], P["orange"], P["red"], P["crimson"]]


class Var(str):
    """A theme colour: behaves as its hex (so string maths still works) but binds to the Theme variable `role`."""
    def __new__(cls, hexv, role):
        o = super().__new__(cls, hexv); o.role = role; return o


def _conv(v):
    if isinstance(v, Var):
        d = {"$var": v.role, "_hex": v[:]}
        if getattr(v, "theme", None): d["_th"] = v.theme
        return d
    return v


RAMP = (9, 10, 12, 16, 18, 24, 34)          # Label, Details, P, H4, H3, H2, H1


def pow2ish(n):
    return n >= 1 and n == int(n) and bin(int(n)).count("1") <= 2


def snap(v, lo_bias=True):
    """Nearest power of two or sum of two powers of two (ties go down)."""
    if not isinstance(v, (int, float)) or v < 1: return v
    best = None
    for c in range(1, int(v * 2) + 4):
        if pow2ish(c) and (best is None or abs(c - v) < abs(best - v) or (abs(c - v) == abs(best - v) and lo_bias and c < best)): best = c
    return best


def snap_font(v):
    if v <= 40: return min(RAMP, key=lambda r_: (abs(r_ - v), r_))
    return snap(v)


def snap_props(pr):
    if "fontSize" in pr: pr["fontSize"] = snap_font(pr["fontSize"])
    if isinstance(pr.get("cornerRadius"), (int, float)): pr["cornerRadius"] = snap(pr["cornerRadius"])
    if isinstance(pr.get("strokeWeight"), (int, float)): pr["strokeWeight"] = snap(pr["strokeWeight"]) if pr["strokeWeight"] >= 1 else pr["strokeWeight"]
    for e in pr.get("effects") or []:
        if "offset" in e: e["offset"] = [snap(abs(o)) * (1 if o >= 0 else -1) if o else 0 for o in e["offset"]]


class B:
    def __init__(s):
        s.steps, s.n = [], 0
        s.parent = {}          # ref name -> parent ref name (None for page level)
        s.frames = {}          # top-level frame ref name -> (name, x, y, w, h)
    def _add(s, params):
        s.n += 1; name = f"n{s.n}"
        pr = params.get("props")
        if pr:
            snap_props(pr)
            for k in ("fill", "stroke"):
                if k in pr: pr[k] = _conv(pr[k])
        par = params.get("parent")
        s.parent[name] = par["$ref"] if isinstance(par, dict) and "$ref" in par else None
        if params.get("type") == "frame" and s.parent[name] is None:
            s.frames[name] = (params.get("name", ""), params.get("x", 0), params.get("y", 0), params.get("width", 0), params.get("height", 0))
        s.steps.append({"as": name, "command": "node.create", "params": params})
        if pr and pr.get("effects"):
            for i, e in enumerate(pr["effects"]):
                if isinstance(e.get("_var"), str):
                    s.steps.append({"command": "variable.bind", "_th": e.pop("_th", None), "params": {"ids": [{"$ref": name}], "field": f"effects/{i}/color", "variable": e.pop("_var")}})
        return {"$ref": name}
    def top(s, ref):
        n = ref["$ref"] if isinstance(ref, dict) else ref
        while s.parent.get(n): n = s.parent[n]
        return n
    def frame(s, name, x, y, w, h, fill, parent=None, clip=True, radii=None):
        p = {"type": "frame", "name": name, "x": x, "y": y, "width": w, "height": h, "props": {"fill": fill, "clip": clip}}
        if radii:
            for k, v in zip(("topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"), radii):
                p["props"][k] = v
        if parent: p["parent"] = parent
        return s._add(p)
    def rect(s, par, x, y, w, h, fill, r=0, stroke=None, sw=2, shadow=None, opacity=None, name=None):
        if isinstance(r, IconShape): return s.shape(par, x, y, w, r.name, fill, stroke, sw, shadow, opacity, name)
        pr = {"fill": fill}
        if isinstance(r, tuple):
            for k_, v_ in zip(("topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"), r): pr[k_] = v_
        else: pr["cornerRadius"] = r
        if stroke: pr.update(stroke=stroke, strokeWeight=sw, strokeAlign="inside")
        if shadow:
            e = {"type": "dropShadow", "color": str(shadow[0]) + "FF", "offset": [shadow[1], shadow[2]], "radius": 0}
            if isinstance(shadow[0], Var): e["_var"] = shadow[0].role; e["_th"] = getattr(shadow[0], "theme", None)
            pr["effects"] = [e]
        if opacity is not None: pr["opacity"] = opacity
        p = {"type": "rectangle", "parent": par, "x": x, "y": y, "width": w, "height": h, "props": pr}
        if name: p["name"] = name
        return s._add(p)
    def shape(s, par, x, y, size, shape, fill, stroke=None, sw=2, shadow=None, opacity=None, name=None):
        """App icon `shape` (CSS corner-shape, see SHAPES) as a closed vector path at (x, y), size `size`."""
        cs = [(R * size, K_) for R, K_ in SHAPES[shape]]
        d = " ".join(("M" if i == 0 else "L") + f"{px:.2f} {py:.2f}" for i, (px, py) in enumerate(shape_poly(size, size, cs))) + " Z"
        pr = {"fill": fill, "stroke": stroke if stroke else "none", "strokeWeight": sw if stroke else 0, "strokeJoin": "round"}
        if shadow:
            e = {"type": "dropShadow", "color": str(shadow[0]) + "FF", "offset": [shadow[1], shadow[2]], "radius": 0}
            if isinstance(shadow[0], Var): e["_var"] = shadow[0].role; e["_th"] = getattr(shadow[0], "theme", None)
            pr["effects"] = [e]
        if opacity is not None: pr["opacity"] = opacity
        p = {"type": "vector", "parent": par, "x": x, "y": y, "path": d, "name": name or f"icon {shape}", "props": pr}
        return s._add(p)
    def ell(s, par, cx, cy, r, fill, stroke=None, sw=2, shadow=None, opacity=None):
        pr = {"fill": fill}
        if opacity is not None: pr["opacity"] = opacity
        if stroke: pr.update(stroke=stroke, strokeWeight=sw)
        if shadow:
            e = {"type": "dropShadow", "color": str(shadow[0]) + "FF", "offset": [shadow[1], shadow[2]], "radius": 0}
            if isinstance(shadow[0], Var): e["_var"] = shadow[0].role; e["_th"] = getattr(shadow[0], "theme", None)
            pr["effects"] = [e]
        return s._add({"type": "ellipse", "parent": par, "x": cx - r, "y": cy - r, "width": 2 * r, "height": 2 * r, "props": pr})
    def text(s, par, t, x, y, font, size, col, ls=None, w=None, align=None):
        pr = dict(font, fontSize=size, fill=col)
        if ls: pr["letterSpacing"] = ls
        if align: pr["textAlign"] = align
        p = {"type": "text", "parent": par, "x": x, "y": y, "text": t, "props": pr}
        if w: p["width"] = w; pr["textAutoResize"] = "height"
        return s._add(p)
    def path(s, par, pts_or_d, col, sw, fill="none", closed=False, opacity=None):
        """Absolute-coordinate polyline/path inside parent: offset by bbox so FigCraft keeps it in place."""
        if isinstance(pts_or_d, str):
            raise ValueError("use points")
        xs = [p[0] for p in pts_or_d]; ys = [p[1] for p in pts_or_d]
        x0, y0 = min(xs), min(ys)
        d = " ".join(("M" if i == 0 else "L") + f"{p[0]-x0:.1f} {p[1]-y0:.1f}" for i, p in enumerate(pts_or_d)) + (" Z" if closed else "")
        pr = {"stroke": col if col else "none", "strokeWeight": sw, "fill": fill, "strokeCap": "round", "strokeJoin": "round"}
        if opacity is not None: pr["opacity"] = opacity
        return s._add({"type": "vector", "parent": par, "x": x0, "y": y0, "path": d, "props": pr})
    def dump(s, fn, label):
        json.dump([["batch", {"label": label, "commands": s.steps}]], open(fn, "w"))


def sine_wave(x0, amp, length):
    return [(x0 + amp * math.sin(y / length * math.pi * 2), y) for y in range(-40, H + 48, 8)]


# ---------------- themes ----------------
# The five curated themes (user decision 2026-12-03). A theme is a preset: a wallpaper set
# (Cover page frames "<Theme> 1..4") + icon style + icon shape + a LIGHT and a DARK palette.
# Light/dark is its own setting: any wallpaper works in either mode. Defaults: wallpapers
# 1-2 open in light, 3-4 in dark. Each theme+mode is one Theme variable mode ("Stone Light").
# "Wallpaper (auto)" (colours from any system wallpaper) is drawn with one of these, captioned so.
THEME_SETS = {
    "Stone": dict(icon_style="Tinted", icon_shape="Bevel",
        light=dict(bg="#ECE6E4", surface="#D6CCC7", text="#241E1D", dim="#5A4D4A", accent="#6E4E4A", accent2="#8A7462", muted="#BFB1AB", hl="#7A3F38"),
        dark=dict(bg="#1A1817", surface="#2E2A28", text="#EEE8E5", dim="#B5A9A4", accent="#D29A92", accent2="#9A8574", muted="#48403D", hl="#EBB3A9")),
    "Wood": dict(icon_style="Original", icon_shape="Round",
        light=dict(bg="#F3EEE7", surface="#DDD2C4", text="#22170F", dim="#5A4636", accent="#8A4A1C", accent2="#8E7A62", muted="#C4B5A2", hl="#7A3E10"),
        dark=dict(bg="#1A120D", surface="#33241B", text="#EFE6DA", dim="#B8A68F", accent="#D98A4E", accent2="#9D8D7A", muted="#4A3A2E", hl="#F0A868")),
    "Steel": dict(icon_style="Tinted", icon_shape="Notch",
        light=dict(bg="#EEEEEF", surface="#D8D8DB", text="#1E1F21", dim="#4E5054", accent="#6A5218", accent2="#8A7558", muted="#BDBDC1", hl="#5E4A12"),
        dark=dict(bg="#232527", surface="#383A3E", text="#ECECEE", dim="#B0B0B4", accent="#D9B36A", accent2="#907B64", muted="#4C4E52", hl="#F2CF85")),
    "Craft": dict(icon_style="Original", icon_shape="Scoop",
        light=dict(bg="#F2F0EB", surface="#DCD3C7", text="#1A1F2B", dim="#4F5566", accent="#242B3C", accent2="#8C7559", muted="#C6BAAA", hl="#2F4A8A"),
        dark=dict(bg="#171B26", surface="#2A3040", text="#ECEAE4", dim="#ADB2C0", accent="#9FB2E0", accent2="#A08B6E", muted="#3E4558", hl="#B8C8F0")),
    "Tang": dict(icon_style="Original", icon_shape="Leaf",
        light=dict(bg="#F7F5E4", surface="#EADA69", text="#1E2A14", dim="#46582F", accent="#2C4829", accent2="#9B6A21", muted="#CFC57E", hl="#6B4A12"),
        dark=dict(bg="#141A11", surface="#26301E", text="#EEF0E0", dim="#B3BC9C", accent="#8CC58F", accent2="#B88A3E", muted="#3A4630", hl="#E3D06A")),
}
DEFAULT_MODE = {1: "light", 2: "light", 3: "dark", 4: "dark"}   # wallpaper k -> mode it opens in
THEMES = {}
for _n, _d in THEME_SETS.items():
    for _m in ("light", "dark"):
        THEMES[f"{_n} {_m.title()}"] = dict(mode=_m, **_d[_m], theme=_n, icon_style=_d["icon_style"], icon_shape=_d["icon_shape"])
def real_theme(name):
    """A theme+mode by its real name, even while polish draws every mock in Tang (theme lists, pickers)."""
    return THEMES.real(name) if hasattr(THEMES, "real") else THEMES[name]


OMARCHY = {}          # retired (the five curated themes replace every earlier theme)

WP_FILLS = []        # (frame ref, theme, k): polish gives these the Cover frame "<theme> <k>" image fill
WP_ONCE = []         # push k to force the next wallpaper() to use wallpaper k (e.g. a light wallpaper in dark mode)
WP_USED = {}         # top frame ref -> (theme, k)
_WP_N = {}


def wp_k(name):
    """Round-robin over the wallpapers that open in this mode by default (1-2 light, 3-4 dark)."""
    if WP_ONCE: return WP_ONCE.pop()
    ks = [k for k, m in DEFAULT_MODE.items() if m == THEMES[name]["mode"]]
    n_ = _WP_N.get(name, 0); _WP_N[name] = n_ + 1
    return ks[n_ % len(ks)]


def wp_fill(b, f, name, k=None, real=False):
    """Give frame f theme `name`'s wallpaper k as an image fill (placed after the batch). real: never Tang-aliased."""
    k = k or wp_k(name)
    th = (real_theme(name) if real else THEMES[name])["theme"]
    WP_FILLS.append((f["$ref"], th, k))
    if b.top(f) == f["$ref"]: WP_USED.setdefault(f["$ref"], (th, k))
    return k


def wallpaper(b, name, x, y, k=None):
    f = b.frame(f"{name}", x, y, W, H, THEMES[name]["bg"])
    wp_fill(b, f, name, k)
    return f


def wp_omarchy(b, f, th, w=W, h=H):
    """Back-compat: fill frame f with the wallpaper of theme dict th."""
    nm = next(k for k, v in THEMES.items() if v is th or (v.get("theme") == th.get("theme") and v["mode"] == th["mode"]))
    wp_fill(b, f, nm)


# Icon shapes follow CSS corner-shape (shared with the app): each corner keeps an R x R box and its
# curve is a superellipse with exponent n = 2^K from the box's inner corner. K: bevel 0, round 1,
# squircle log2(3) (|x|^3+|y|^3=1), square inf (sharp), scoop -1 (concave), notch -inf (step).
INF = math.inf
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
    "Teardrop": [(0.5, 1), (0.5, 1), (0.125, 1), (0.5, 1)],
}
SHAPE_ORDER = ["Squircle", "Round", "Bevel", "Notch", "Scoop", "Leaf", "Circle", "Square", "Teardrop"]
ORIGINAL = ["#C8553D", "#2F8F6B", "#3D6FB6", "#8A4FB0"]   # sample brand colours for "Original" icons


def corner_pts(R, K_, steps=16):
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


class IconShape:
    """Returned by icon_r: B.rect draws an icon-sized square with this as a corner-shape vector path."""
    def __init__(s, name): s.name = name


def icon_r(t, s):
    nm = t.get("icon_shape", "Circle") if hasattr(t, "get") else "Circle"
    return IconShape(nm if nm in SHAPES else "Circle")


THEME_CARDS = [("Wallpaper (auto)", "Stone", 2), ("Stone", "Stone", 1), ("Wood", "Wood", 1), ("Steel", "Steel", 2), ("Craft", "Craft", 1), ("Tang", "Tang", 2)]


def mode_switch(b, f, t, x, y, w, dark):
    """Light / Dark segmented control: its own setting, independent of the wallpaper."""
    b.rect(f, x, y, w, 36, t["muted"], 18)
    sx = x + 3 + (w / 2 - 3 if dark else 0)
    b.rect(f, sx, y + 3, w / 2 - 3, 30, t["text"], 15, shadow=(t["accent"], 2, 2))
    for i, lab in enumerate(("Light", "Dark")):
        b.text(f, lab, x + i * w / 2, y + 9, SUBF, 14, t["bg"] if (i == 1) == dark else t["text"], w=w / 2, align="center")


def theme_card(b, f, t_ui, x, y, w, h, label, theme, k, mode, sel=False):
    """A theme preset card: wallpaper k as image, palette dots in `mode`, icon shape sample."""
    th = real_theme(f"{theme} {mode.title()}")
    fr = b.frame(f"card {label}", x, y, w, h, th["bg"], parent=f, clip=True, radii=(16, 16, 16, 16))
    wp_fill(b, fr, f"{theme} {mode.title()}", k, real=True)
    if sel: b.rect(f, x - 4, y - 4, w + 8, h + 8, "none", 20, stroke=t_ui["accent"], sw=3)
    else: b.rect(f, x, y, w, h, "none", 16, stroke=t_ui["text"], sw=1)
    b.rect(fr, 8, h - 58, w - 16, 50, th["surface"], 12)
    tt(b, fr, label, 16, h - 54, w - 32, SUBF, 13, th["text"])
    for j, c in enumerate((th["accent"], th["accent2"], th["muted"], th["hl"])): b.ell(fr, 22 + j * 16, h - 22, 6, c)
    sz = 18; b.rect(fr, w - 16 - sz, h - 32, sz, sz, th["accent"] if th["icon_style"] == "Tinted" else ORIGINAL[1], icon_r(th, sz))
    return fr


# ---------------- UI pieces (tang-ui roles) ----------------
def wordmark(b, f, t, x, y, size=84):
    for col, o in ((t["accent"], 9), (t["accent2"], 6), (t["muted"], 3), (t["text"], 0)):
        b.text(f, "Tang", x + o, y + o, DISP, size, col)


def pill_focus(b, f, t, y):
    """Focused pill (keyboard up), as tang_ui::animated_search_pill: the shadow stays at
    rest, the body lifts 4 dp up-left (callers draw it at x 12, y - 4), and a 2 dp accent
    ring sits 2 dp outside the lifted body top-left, flush with the shadow bottom-right."""
    b.rect(f, 20, y + 4, W - 32, 48, t["accent"], 24)
    b.rect(f, 8, y - 8, W - 20, 60, "none", 28, stroke=t["accent"], sw=2)
    return -4      # body offset (x and y)


def search_pill(b, f, t, label, empty=True, y=None):
    y = y if y is not None else H - 92
    d = pill_focus(b, f, t, y) if not empty else 0     # typing = keyboard up = focused
    # These screens type letters, so the key offers T9 (word only).
    pill_body(b, f, t, 16 + d, y + d, W - 32, q=(None if empty else label.rstrip("▏")), hint=label)


def tile(b, f, x, y, s, letter, t, fill, shape=None):
    """Letter tile in the theme's icon shape, or `shape` (a SHAPES name) when given."""
    sh = 3 if s >= 32 else 2
    b.shape(f, x, y, s, shape or icon_r(t, s).name, fill, shadow=(t["text"], sh, sh))
    b.text(f, letter, x, y + s * 0.18, BODY, s * 0.45, t["bg"], w=s, align="center")


def theme_tag(b, f, t, name):
    label_ = f"{name} · {t['mode']}"
    w = 24 + len(label_) * 7.3
    b.rect(f, W - 16 - w, 10, w, 26, t["surface"], 13, stroke=t["text"], sw=1.5)
    b.text(f, label_, W - 16 - w, 15, BODY, 12, t["text"], w=w, align="center")


def results(b, f, t, rows, pressed=None, bottom=None):
    # Condensed: 44px rows, 30px tiles, 15px names (matches the popup density).
    ROW = 44; CH = ROW * len(rows) + 8; bottom = bottom if bottom is not None else H - 92 - 12
    RY = bottom - CH
    b.rect(f, 12, RY, W - 24, CH, t["surface"], 18, stroke=t["text"], shadow=(t["accent"], 4, 4))
    for k, (name, reason) in enumerate(rows):
        y = RY + 4 + k * ROW; on = k == pressed
        if on: b.rect(f, 18, y + 2, W - 36, ROW - 4, t["muted"], 14)
        tile(b, f, 26, y + 7, 30, name[0], t, t["accent"] if on else t["accent2"])
        b.text(f, name, 68, y + 12, SUBF, 15, t["text"])
        if reason: b.text(f, "· " + reason, 68 + len(name) * 8.6 + 6, y + 15, BODY, 12, t["dim"])
    return RY


def home(b, name, x, y):
    t = THEMES[name]
    f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    search_pill(b, f, t, "Do that thang…")
    theme_tag(b, f, t, name)
    return f


def typing(b, name, x, y):
    t = THEMES[name]
    f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    results(b, f, t, [("Calculator", "calc"), ("Camera", "selfie"), ("Calendar", ""), ("Claude", "new session"), ("Chrome", "")])
    search_pill(b, f, t, "c▏", empty=False)
    theme_tag(b, f, t, name)
    return f


ICONS = {
    "info": lambda b, f, x, y, c: (b.ell(f, x + 12, y + 12, 10, "none", stroke=c), b.path(f, [(x + 12, y + 11), (x + 12, y + 17)], c, 2.2), b.ell(f, x + 12, y + 7.5, 1.4, c)),
    "hide": lambda b, f, x, y, c: (b.path(f, [(x + 2, y + 12), (x + 7, y + 7), (x + 12, y + 5.5), (x + 17, y + 7), (x + 22, y + 12), (x + 17, y + 17), (x + 12, y + 18.5), (x + 7, y + 17)], c, 2, closed=True),
                                   b.ell(f, x + 12, y + 12, 3.5, "none", stroke=c), b.path(f, [(x + 4, y + 20), (x + 20, y + 4)], c, 2.2)),
    "trash": lambda b, f, x, y, c: (b.path(f, [(x + 4, y + 7), (x + 20, y + 7)], c, 2), b.path(f, [(x + 9, y + 7), (x + 10, y + 3), (x + 14, y + 3), (x + 15, y + 7)], c, 2),
                                    b.path(f, [(x + 6, y + 7), (x + 7, y + 21), (x + 17, y + 21), (x + 18, y + 7)], c, 2)),
    "open": lambda b, f, x, y, c: (b.path(f, [(x + 13, y + 4), (x + 20, y + 4), (x + 20, y + 11)], c, 2), b.path(f, [(x + 20, y + 4), (x + 11, y + 13)], c, 2),
                                   b.path(f, [(x + 17, y + 15), (x + 17, y + 20), (x + 4, y + 20), (x + 4, y + 7), (x + 9, y + 7)], c, 2)),
}


def longpress(b, name, x, y):
    t = THEMES[name]
    f = wallpaper(b, name, x, y)
    rows = [("Calculator", "calc"), ("Camera", "selfie"), ("Calendar", ""), ("Claude", "new session"), ("Chrome", "")]
    PRESSED = 3; ROW = 44
    RY = results(b, f, t, rows, pressed=PRESSED)
    search_pill(b, f, t, "c▏", empty=False)
    pY = RY + 4 + PRESSED * ROW
    # scrim: everything except the pressed row
    b.rect(f, 0, 0, W, pY + 2, t["bg"], opacity=0.55, name="scrim")
    b.rect(f, 0, pY + ROW - 2, W, H - (pY + ROW - 2), t["bg"], opacity=0.55, name="scrim")
    shortcuts = [("New session", "N"), ("Voice mode", "V"), ("Recent chat", "R")]
    # Condensed: 36px rows, 15px labels, 20px glyphs, 32px action buttons.
    PX, PW, SH, PAD = 20, 220, 36, 8
    PH = PAD + 22 + SH * (1 + len(shortcuts)) + 9 + 44
    PY = pY - 10 - PH
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4), name="popup")
    nx = PX + 28
    b.path(f, [(nx, PY + PH - 2), (nx + 8, PY + PH + 7), (nx + 16, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    b.text(f, "CLAUDE", PX + 14, PY + PAD + 2, BODY, 10, t["dim"], ls=2)
    yy = PY + PAD + 22
    def glyph_open(x, y):
        k = 20 / 24
        c = t["text"]
        b.path(f, [(x + 13*k, y + 4*k), (x + 20*k, y + 4*k), (x + 20*k, y + 11*k)], c, 1.8)
        b.path(f, [(x + 20*k, y + 4*k), (x + 11*k, y + 13*k)], c, 1.8)
        b.path(f, [(x + 17*k, y + 15*k), (x + 17*k, y + 20*k), (x + 4*k, y + 20*k), (x + 4*k, y + 7*k), (x + 9*k, y + 7*k)], c, 1.8)
    glyph_open(PX + 14, yy + 8); b.text(f, "Open", PX + 44, yy + 9, SUBF, 15, t["text"]); yy += SH
    for s_, l in shortcuts:
        tile(b, f, PX + 14, yy + 7, 22, l, t, t["accent2"]); b.text(f, s_, PX + 44, yy + 9, SUBF, 15, t["text"])
        for dx in (0, 5):
            for dy in (0, 5, 10): b.ell(f, PX + PW - 22 + dx, yy + 13 + dy, 1.3, t["dim"])
        yy += SH
    b.path(f, [(PX + 12, yy + 4), (PX + PW - 12, yy + 4)], t["text"], 1.2, opacity=0.25)
    for k, ic in enumerate(("info", "hide", "trash")):
        cx, cy = PX + 14 + 16 + k * 44, yy + 9 + 20
        b.ell(f, cx, cy, 16, t["muted"])
        ICONS[ic](b, f, cx - 12, cy - 12, t["text"])
    theme_tag(b, f, t, name)
    return f


def glyph_wifi_off(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.path(f, [P_(2, 9), P_(6, 6), P_(12, 4.5), P_(18, 6), P_(22, 9)], c, 1.8)
    b.path(f, [P_(5.5, 12.5), P_(12, 9.5), P_(18.5, 12.5)], c, 1.8)
    b.path(f, [P_(9, 16), P_(12, 14.5), P_(15, 16)], c, 1.8)
    b.ell(f, x + 12 * k, y + 19 * k, 1.4 * k, c)
    b.path(f, [P_(3, 3), P_(21, 21)], c, 1.8)


def glyph_sensors_off(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.ell(f, x + 12 * k, y + 12 * k, 2.5 * k, "none", stroke=c, sw=1.8)
    b.path(f, [P_(7, 7), P_(5, 9.5), P_(5, 14.5), P_(7, 17)], c, 1.8)
    b.path(f, [P_(17, 7), P_(19, 9.5), P_(19, 14.5), P_(17, 17)], c, 1.8)
    b.path(f, [P_(3, 3), P_(21, 21)], c, 1.8)


def glyph_shield(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.path(f, [P_(12, 2.5), P_(19.5, 5.5), P_(19.5, 11), P_(17, 17), P_(12, 21), P_(7, 17), P_(4.5, 11), P_(4.5, 5.5)], c, 1.8, closed=True)
    b.path(f, [P_(8.5, 12), P_(11, 14.5), P_(15.5, 9.5)], c, 1.8)


def chip(b, f, t, x, y, text, glyph):
    w = 30 + len(text) * 6.6
    b.rect(f, x, y, w, 20, t["muted"], 10)
    glyph(b, f, x + 6, y + 3, t["text"], k=14 / 24)
    b.text(f, text, x + 24, y + 4, BODY, 10, t["text"])
    return w


def longpress_perms(b, name, x, y):
    """GrapheneOS Network / Sensors state: row marker, header chips, Permissions button."""
    t = THEMES[name]
    f = wallpaper(b, name, x, y)
    rows = [("Calculator", "calc"), ("Camera", "selfie"), ("Calendar", ""), ("Claude", "new session"), ("Chrome", "")]
    PRESSED = 0; ROW = 44
    RY = results(b, f, t, rows, pressed=PRESSED)
    # "offline" marker on rows whose app has no INTERNET permission
    for k in (0, 2):
        ry = RY + 4 + k * ROW
        gx = W - 24 - 18
        glyph_wifi_off(b, f, gx, ry + 13, t["dim"], k=18 / 24)
    search_pill(b, f, t, "c▏", empty=False)
    pY = RY + 4 + PRESSED * ROW
    b.rect(f, 0, 0, W, pY + 2, t["bg"], opacity=0.55, name="scrim")
    b.rect(f, 0, pY + ROW - 2, W, H - (pY + ROW - 2), t["bg"], opacity=0.55, name="scrim")
    PX, PW, SH, PAD = 20, 236, 36, 8
    PH = PAD + 22 + 26 + SH + 9 + 44
    PY = pY - 10 - PH
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4), name="popup")
    nx = PX + 28
    b.path(f, [(nx, PY + PH - 2), (nx + 8, PY + PH + 7), (nx + 16, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    b.text(f, "CALCULATOR", PX + 14, PY + PAD + 2, BODY, 10, t["dim"], ls=2)
    cx_ = PX + 14
    cx_ += chip(b, f, t, cx_, PY + PAD + 20, "Offline", glyph_wifi_off) + 6
    chip(b, f, t, cx_, PY + PAD + 20, "No sensors", glyph_sensors_off)
    yy = PY + PAD + 22 + 26
    k = 20 / 24; c = t["text"]; gx, gy = PX + 14, yy + 8
    b.path(f, [(gx + 13*k, gy + 4*k), (gx + 20*k, gy + 4*k), (gx + 20*k, gy + 11*k)], c, 1.8)
    b.path(f, [(gx + 20*k, gy + 4*k), (gx + 11*k, gy + 13*k)], c, 1.8)
    b.path(f, [(gx + 17*k, gy + 15*k), (gx + 17*k, gy + 20*k), (gx + 4*k, gy + 20*k), (gx + 4*k, gy + 7*k), (gx + 9*k, gy + 7*k)], c, 1.8)
    b.text(f, "Open", PX + 44, yy + 9, SUBF, 15, t["text"]); yy += SH
    b.path(f, [(PX + 12, yy + 4), (PX + PW - 12, yy + 4)], t["text"], 1.2, opacity=0.25)
    acts = [("info", None), ("perm", None), ("hide", None), ("trash", None)]
    for i, (ic, _) in enumerate(acts):
        cx, cy = PX + 14 + 16 + i * 44, yy + 9 + 20
        b.ell(f, cx, cy, 16, t["accent2"] if ic == "perm" else t["muted"])
        if ic == "perm": glyph_shield(b, f, cx - 10, cy - 10, t["bg"], k=20 / 24)
        else: ICONS[ic](b, f, cx - 12, cy - 12, t["text"])
    # callouts
    note = t["text"]
    b.rect(f, 16, 70, W - 32, 128, t["surface"], 14, stroke=t["text"], sw=1.5, opacity=0.95)
    b.text(f, "GRAPHENEOS PERMISSION STATE", 30, 82, BODY, 10, t["dim"], ls=2)
    b.text(f, "• Wi-Fi-off glyph on result rows = no Network permission\n• Header chips show Network / Sensors state\n• Shield button opens the app's permission page\n  (Tang can't flip the toggle itself)\n• Search \"offline\" or \"no sensors\" lists those apps",
           30, 102, BODY, 11.5, note, w=W - 60)
    theme_tag(b, f, t, name)
    return f


def glyph_cam(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.path(f, [P_(3, 7), P_(8, 7), P_(9.5, 4.5), P_(14.5, 4.5), P_(16, 7), P_(21, 7), P_(21, 19), P_(3, 19)], c, 1.8, closed=True)
    b.ell(f, x + 12 * k, y + 12.5 * k, 3.6 * k, "none", stroke=c, sw=1.8)


def glyph_mic(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.rect(f, x + 9 * k, y + 3 * k, 6 * k, 11 * k, "none", 3 * k, stroke=c, sw=1.8)
    b.path(f, [P_(6, 11), P_(7, 15), P_(12, 17.5), P_(17, 15), P_(18, 11)], c, 1.8)
    b.path(f, [P_(12, 17.5), P_(12, 21)], c, 1.8)


def glyph_pin(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.path(f, [P_(12, 21), P_(6.5, 13.5), P_(6, 9), P_(8, 5), P_(12, 3), P_(16, 5), P_(18, 9), P_(17.5, 13.5)], c, 1.8, closed=True)
    b.ell(f, x + 12 * k, y + 9.5 * k, 2.4 * k, "none", stroke=c, sw=1.8)


def toggle(b, f, t, x, y, on):
    b.rect(f, x, y, 36, 20, t["accent"] if on else t["muted"], 10)
    b.ell(f, x + (26 if on else 10), y + 10, 7, t["surface"] if on else t["dim"])


def tabbed_popup(b, f, t, PX, pY, tab):
    """Long-press popup with Actions / Permissions tabs. Returns nothing."""
    PW, SH, PAD = 248, 36, 8
    perms = [("Network", glyph_wifi_off, False, "GrapheneOS"), ("Sensors", glyph_sensors_off, False, "GrapheneOS"),
             ("Camera", glyph_cam, True, ""), ("Microphone", glyph_mic, False, ""), ("Location", glyph_pin, True, "only while it's in use")]
    body = (SH * 4 + 9 + 44) if tab == "actions" else (SH * len(perms) + 22)
    PH = PAD + 22 + 34 + body + PAD
    PY = pY - 10 - PH
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4), name="popup")
    nx = PX + 28
    b.path(f, [(nx, PY + PH - 2), (nx + 8, PY + PH + 7), (nx + 16, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    b.text(f, "CALCULATOR", PX + 14, PY + PAD + 2, BODY, 10, t["dim"], ls=2)
    # segmented tabs
    ty = PY + PAD + 20; tw = (PW - 28) / 2
    b.rect(f, PX + 14, ty, PW - 28, 28, t["muted"], 14)
    sel = 0 if tab == "actions" else 1
    b.rect(f, PX + 16 + sel * tw, ty + 2, tw - 4, 24, t["text"], 12)
    for i, lab in enumerate(("Actions", "Permissions")):
        b.text(f, lab, PX + 14 + i * tw, ty + 6, SUBF, 13, t["bg"] if i == sel else t["text"], w=tw, align="center")
    yy = ty + 34
    if tab == "actions":
        k = 20 / 24; c = t["text"]; gx, gy = PX + 14, yy + 8
        b.path(f, [(gx + 13*k, gy + 4*k), (gx + 20*k, gy + 4*k), (gx + 20*k, gy + 11*k)], c, 1.8)
        b.path(f, [(gx + 20*k, gy + 4*k), (gx + 11*k, gy + 13*k)], c, 1.8)
        b.path(f, [(gx + 17*k, gy + 15*k), (gx + 17*k, gy + 20*k), (gx + 4*k, gy + 20*k), (gx + 4*k, gy + 7*k), (gx + 9*k, gy + 7*k)], c, 1.8)
        b.text(f, "Open", PX + 44, yy + 9, SUBF, 15, t["text"]); yy += SH
        for s_, l in (("History", "H"), ("Scientific", "S"), ("Converter", "U")):
            tile(b, f, PX + 14, yy + 7, 22, l, t, t["accent2"]); b.text(f, s_, PX + 44, yy + 9, SUBF, 15, t["text"])
            for dx in (0, 5):
                for dy in (0, 5, 10): b.ell(f, PX + PW - 22 + dx, yy + 13 + dy, 1.3, t["dim"])
            yy += SH
        b.path(f, [(PX + 12, yy + 4), (PX + PW - 12, yy + 4)], t["text"], 1.2, opacity=0.25)
        for i, ic in enumerate(("info", "hide", "trash")):
            cx, cy = PX + 14 + 16 + i * 44, yy + 9 + 20
            b.ell(f, cx, cy, 16, t["muted"]); ICONS[ic](b, f, cx - 12, cy - 12, t["text"])
    else:
        for lab, g, on, sub in perms:
            g(b, f, PX + 14, yy + 8, t["text"], k=20 / 24)
            b.text(f, lab, PX + 44, yy + (4 if sub else 9), SUBF, 15, t["text"])
            if sub: b.text(f, sub, PX + 44, yy + 22, BODY, 9.5, t["dim"])
            toggle(b, f, t, PX + PW - 14 - 36, yy + 8, on)
            yy += SH
        b.text(f, "Tap a switch → straight to that thang. Tang can't flip it.", PX + 14, yy + 4, BODY, 9.5, t["dim"], w=PW - 28)


def longpress_tabs(b, name, x, y, tab):
    t = THEMES[name]
    f = wallpaper(b, name, x, y)
    f_name = f"Long-press tabs — {tab} — {name}"
    rows = [("Calculator", "calc"), ("Camera", "selfie"), ("Calendar", ""), ("Claude", "new session"), ("Chrome", "")]
    RY = results(b, f, t, rows, pressed=0)
    for k in (0, 2): glyph_wifi_off(b, f, W - 42, RY + 4 + k * 44 + 13, t["dim"], k=18 / 24)
    search_pill(b, f, t, "c▏", empty=False)
    pY = RY + 4
    b.rect(f, 0, 0, W, pY + 2, t["bg"], opacity=0.55, name="scrim")
    b.rect(f, 0, pY + 42, W, H - (pY + 42), t["bg"], opacity=0.55, name="scrim")
    tabbed_popup(b, f, t, 20, pY, tab)
    theme_tag(b, f, t, name + " · " + tab)
    return f


def label(b, txt, x, y):
    b.text(None, txt, x, y, SUBF, 28, P["navy"]) if False else b._add({"type": "text", "x": x, "y": y, "text": txt, "props": dict(SUBF, fontSize=28, fill=P["navy"])})




# ================= Tabbed popup v2: icon tabs + overflow rules =================
# Condensed results: the icon matches the name's text height in rem (H4 16 × line 1.5 =
# 1.5 rem = 24 dp at font scale 1), the row is 2.5 rem (40 dp); both grow with the font.
TOP_SAFE, ROWH, LH = 44, 40, 40   # status bar, result row (2.5 rem), popup row (40)
RICON = 24                         # result icon: 1.5 rem


def tt(b, par, s, x, y, w, font, size, col, align=None):
    """Single-line text that ends in an ellipsis when it doesn't fit w."""
    pr = dict(font, fontSize=size, fill=col, textAutoResize="truncate", maxLines=1)
    if align: pr["textAlign"] = align
    return b._add({"type": "text", "parent": par, "x": x, "y": y, "text": s, "width": max(w, 8), "height": round(size * 1.35), "props": pr})


def glyph_bolt(b, f, x, y, c, k=1.0):
    P_ = lambda a, b_: (x + a * k, y + b_ * k)
    b.path(f, [P_(13, 2), P_(5, 13.5), P_(11.5, 13.5), P_(10.5, 22), P_(19, 10), P_(12.5, 10)], c, 1.8, closed=True)


ACT_FOOT, PERM_FOOT = 9 + 44, 24


def popup_v2(b, f, t, pressed_top, tab, app, shortcuts, perms, limit_top, limit_bottom, PX=20):
    PW, PAD, HEAD, TABS = min(256, W - 32), 8, 24, 34
    nat_list = max((1 + len(shortcuts)) * LH + ACT_FOOT, len(perms) * LH + PERM_FOOT)  # same height for both tabs
    fixed = PAD + HEAD + TABS + PAD
    natural = fixed + nat_list
    above = pressed_top - 10 - limit_top
    below = limit_bottom - (pressed_top + ROWH + 10)
    if natural <= above: side, PH = "above", natural
    elif natural <= below: side, PH = "below", natural
    else:
        side = "above" if above >= below else "below"
        PH = max(fixed + LH + ACT_FOOT, above if side == "above" else below)
    PY = pressed_top - 10 - PH if side == "above" else pressed_top + ROWH + 10
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4), name="popup")
    nx = PX + 28
    if side == "above": b.path(f, [(nx, PY + PH - 2), (nx + 8, PY + PH + 7), (nx + 16, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    else: b.path(f, [(nx, PY + 2), (nx + 8, PY - 7), (nx + 16, PY + 2)], t["text"], 2, fill=t["surface"])
    # header: app name, one line, ellipsis
    tt(b, f, app.upper(), PX + 14, PY + PAD + 2, PW - 28, BODY, 10, t["dim"])
    # icon tabs
    ty = PY + PAD + HEAD - 2; tw = (PW - 28) / 2
    b.rect(f, PX + 14, ty, PW - 28, 28, t["muted"], 14)
    sel = 0 if tab == "actions" else 1
    b.rect(f, PX + 16 + sel * tw, ty + 2, tw - 4, 24, t["text"], 12)
    for i, g in enumerate((glyph_bolt, glyph_shield)):
        g(b, f, PX + 14 + i * tw + tw / 2 - 9, ty + 5, t["bg"] if i == sel else t["text"], k=18 / 24)
    # body: scrolling list (clipped) + pinned footer
    foot = ACT_FOOT if tab == "actions" else PERM_FOOT
    LY = ty + TABS; LHGT = PY + PH - PAD - foot - LY
    clip = b.frame("list (scrolls)", PX + 2, LY, PW - 4, LHGT, "#00000000", parent=f, clip=True)
    items = ([("open", "Open")] + [("sc", s) for s in shortcuts]) if tab == "actions" else [("perm", p) for p in perms]
    content_h = len(items) * LH
    yy = 0
    for kind, it in items:
        x0 = 12
        if kind == "open":
            k = 20 / 24; c = t["text"]; gx, gy = x0, yy + 8
            b.path(clip, [(gx + 13*k, gy + 4*k), (gx + 20*k, gy + 4*k), (gx + 20*k, gy + 11*k)], c, 1.8)
            b.path(clip, [(gx + 20*k, gy + 4*k), (gx + 11*k, gy + 13*k)], c, 1.8)
            b.path(clip, [(gx + 17*k, gy + 15*k), (gx + 17*k, gy + 20*k), (gx + 4*k, gy + 20*k), (gx + 4*k, gy + 7*k), (gx + 9*k, gy + 7*k)], c, 1.8)
            tt(b, clip, it, x0 + 30, yy + 9, PW - 4 - x0 - 30 - 12, SUBF, 15, t["text"])
        elif kind == "sc":
            tile(b, clip, x0, yy + 7, 22, it[0], t, t["accent2"])
            tt(b, clip, it, x0 + 30, yy + 9, PW - 4 - x0 - 30 - 30, SUBF, 15, t["text"])   # leave room for drag handle
            for dx in (0, 5):
                for dy in (0, 5, 10): b.ell(clip, PW - 4 - 20 + dx, yy + 13 + dy, 1.3, t["dim"])
        else:
            lab, g, on, sub = it
            g(b, clip, x0, yy + 8, t["text"], k=20 / 24)
            tw_ = PW - 4 - x0 - 30 - 36 - 22
            tt(b, clip, lab, x0 + 30, yy + (3 if sub else 9), tw_, SUBF, 15, t["text"])
            if sub: tt(b, clip, sub, x0 + 30, yy + 21, tw_, BODY, 9.5, t["dim"])
            toggle(b, clip, t, PW - 4 - 12 - 36, yy + 8, on)
        yy += LH
    if content_h > LHGT:   # overflow: bottom fade + scroll thumb
        for i in range(4):
            b.rect(clip, 0, LHGT - 20 + i * 5, PW - 4, 5, t["surface"], opacity=0.25 + i * 0.22)
        thumb = max(18, LHGT * LHGT / content_h)
        b.rect(clip, PW - 4 - 5, 3, 3, thumb, t["dim"], 1.5, opacity=0.7)
    fy = LY + LHGT
    if tab == "actions":
        b.path(f, [(PX + 12, fy + 4), (PX + PW - 12, fy + 4)], t["text"], 1.2, opacity=0.25)
        for i, ic in enumerate(("info", "hide", "trash")):
            cx, cy = PX + 14 + 16 + i * 44, fy + 9 + 20
            b.ell(f, cx, cy, 16, t["muted"]); ICONS[ic](b, f, cx - 12, cy - 12, t["text"])
    else:
        tt(b, f, "Tap a switch → straight to that thang.", PX + 14, fy + 6, PW - 28, BODY, 9.5, t["dim"])
    return side, PH


def results_v2(b, f, t, rows, pressed, top, bottom, offline=()):
    """Bottom-anchored results card; clipped and scrolled when rows overflow."""
    n_fit = int((bottom - top - 8) // ROWH)
    shown = rows if len(rows) <= n_fit else rows[-n_fit:]
    CH = ROWH * len(shown) + 8; RY = bottom - CH
    b.rect(f, 12, RY, W - 24, CH, t["surface"], 18, stroke=t["text"], shadow=(t["accent"], 4, 4))
    clip = b.frame("results (scrolls)", 14, RY + 2, W - 28, CH - 4, "#00000000", parent=f, clip=True)
    for k, (name, reason) in enumerate(shown):
        y = 2 + k * ROWH; on = (rows.index((name, reason)) == pressed)
        if on: b.rect(clip, 4, y + 2, W - 36, ROWH - 4, t["muted"], 12)
        tile(b, clip, 12, y + (ROWH - RICON) / 2, RICON, name[0], t, t["accent"] if on else t["accent2"])
        right = (W - 28) - 12 - (26 if name in offline else 0)
        nw = min(len(name) * 9.6 + 4, right - 48)
        tt(b, clip, name, 48, y + 10, nw, SUBF, 16, t["text"])
        if reason and right - (48 + nw + 6) > 40:
            tt(b, clip, "· " + reason, 48 + nw + 6, y + 13, right - (48 + nw + 6), BODY, 12, t["dim"])
        if name in offline: glyph_wifi_off(b, clip, (W - 28) - 12 - 16, y + 12, t["dim"], k=16 / 24)
    if len(rows) > len(shown):   # more above: top fade
        for i in range(4): b.rect(clip, 0, i * 5, W - 28, 5, t["surface"], opacity=0.95 - i * 0.22)
    pressed_top = RY + 4 + shown.index(rows[pressed]) * ROWH if (pressed is not None and rows[pressed] in shown) else None
    return pressed_top


def result_row(b, par, t, x, y, w, item, pressed=False):
    """One result row (condensed): 2.5 rem row (40 dp), 1.5 rem icon (24 dp = the name's
    line height), 12 dp icon gap, name H4 16
    with matched letters in the highlight colour, then the reason or tag.
    item = dict(kind="app"|"setting", name, match (prefix length), reason, parent, tag, offline)."""
    if pressed: b.rect(par, x + 4, y + 2, w - 8, ROWH - 4, t["muted"], 12)
    iy = y + (ROWH - RICON) / 2
    if item["kind"] == "app":
        tile(b, par, x + 12, iy, RICON, item["name"][0], t, t["accent"] if pressed else t["accent2"])
    else:   # setting: gear on a muted tile, same shape
        b.rect(par, x + 12, iy, RICON, RICON, t["muted"], icon_r(t, RICON), shadow=(t["text"], 2, 2))
        b.text(par, "⚙", x + 12, iy + 3, BODY, 12, t["text"], w=RICON, align="center")
    tx = x + 12 + RICON + 12
    if item.get("parent"):
        ref = b.text(par, item["parent"] + " ›", tx, y + 13, BODY, 12, t["dim"])
        tx += len(item["parent"] + " ›") * 7.2 + 8
    m = item.get("match", 0); name = item["name"]
    # Whole name, then the matched letters drawn over it in the highlight colour
    # (same origin, so the two never drift apart).
    b.text(par, name, tx, y + 10, SUBF, 16, t["text"])
    if m: b.text(par, name[:m], tx, y + 10, SUBF, 16, t["hl"])
    rx = tx + len(name) * 9.6 + 8
    room = x + w - 16 - rx       # keep clear of the card's right edge and rounded corners
    if item.get("reason") and room > 48: b.text(par, "· " + item["reason"], rx, y + 13, BODY, 12, t["dim"])
    if item.get("tag"):
        tw = len(item["tag"]) * 6 + 16
        if tw <= room:           # the tag drops before anything is cut
            b.rect(par, rx, y + 12, tw, 16, "none", 8, stroke=t["accent"], sw=1)
            b.text(par, item["tag"], rx, y + 14, BODY, 10, t["accent"], w=tw, align="center")
    if item.get("offline"): glyph_wifi_off(b, par, x + w - 28, y + 12, t["dim"], k=16 / 24)


def results_card(b, f, t, items, x, bottom, w, max_h, pressed=None):
    """The results container, as crates/app: a card hugging the command bar (bottom-anchored),
    best hit last (right above the command bar); if the rows overflow max_h the card stops
    there, the rows scroll inside it, and a top fade shows there is more above."""
    n_fit = int((max_h - 8) // ROWH)
    shown = items if len(items) <= n_fit else items[-n_fit:]
    ch = ROWH * len(shown) + 8; ry = bottom - ch
    b.rect(f, x, ry, w, ch, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    # Rows clip to the card's inner rounded rect (radius 20 − 2 dp border), so nothing
    # (row highlight, scroll thumb) pokes past the corners.
    clip = b.frame("rows (scroll)", x + 2, ry + 2, w - 4, ch - 4, "#00000000", parent=f, clip=True, radii=(18, 18, 18, 18))
    for i, it in enumerate(shown):
        result_row(b, clip, t, 0, 2 + i * ROWH, w - 4, it, pressed=(pressed is not None and items.index(it) == pressed))
    if len(items) > len(shown):
        for i in range(4): b.rect(clip, 0, i * 5, w - 4, 5, t["surface"], opacity=0.95 - i * 0.22)
        # Scroll thumb inset from the right edge and clear of the 18 dp corner curves.
        b.rect(clip, w - 4 - 8, 18, 3, max(18, (ch - 40) * len(shown) / len(items)), t["dim"], 1.5, opacity=0.7)
    return ry


# ---------------- Results motion storyboard ----------------
RM_ITEMS = [dict(kind="setting", name="Screen saver", match=1), dict(kind="app", name="Spotify", match=1),
            dict(kind="setting", name="Sound", match=1), dict(kind="app", name="Settings", match=1),
            dict(kind="app", name="Signal", match=1, reason="app · 42 opens")]


def rm_frame(b, name, x, y, tag):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.25)
    return t, f


def rm_arrow(b, f, t, x0, y0, x1, y1):
    b.path(f, [(x0, y0), (x1, y1)], t["accent"], 2.5)
    import math as _m
    a_ = _m.atan2(y1 - y0, x1 - x0)
    for s_ in (-0.5, 0.5):
        b.path(f, [(x1, y1), (x1 - 9 * _m.cos(a_ + s_), y1 - 9 * _m.sin(a_ + s_))], t["accent"], 2.5)


def rm_rise(b, name, x, y):
    t, f = rm_frame(b, name, x, y, "rise")
    bottom = SEARCH_Y4 - 12
    b.rect(f, 12, bottom - (3 * ROWH + 8) + 8, W - 24, 3 * ROWH + 8, "none", 20, stroke=t["accent"], sw=1.5, opacity=0.6)  # start: 8 dp lower, transparent
    results_card(b, f, t, RM_ITEMS[-3:], 12, bottom, W - 24, 3 * ROWH + 8)
    rm_arrow(b, f, t, W - 40, bottom - 40, W - 40, bottom - 3 * ROWH - 16)
    d = pill_focus(b, f, t, SEARCH_Y4); pill(b, f, t, SEARCH_Y4 + d, x0=16 + d, q="s")
    note(b, f, t, 16, 180, W - 32, "First results: the card rises 8 dp out from behind the command bar and fades in, on the command bar's focus spring (400/28/1). It sinks back the same way when the list empties.", 3)
    theme_tag(b, f, t, f"{name} · results motion · card rises")


def rm_popin(b, name, x, y):
    t, f = rm_frame(b, name, x, y, "pop")
    bottom = SEARCH_Y4 - 12
    ry = results_card(b, f, t, RM_ITEMS[-4:], 12, bottom, W - 24, 4 * ROWH + 8)
    # rows above the best hit are still arriving: veil them, nudged down
    for i, op in ((0, 0.85), (1, 0.55), (2, 0.2)):
        b.rect(f, 14, ry + 2 + i * ROWH, W - 28, ROWH, t["surface"], 0, opacity=op)
    for i, dy in ((0, 6), (1, 4), (2, 1)):
        rm_arrow(b, f, t, W - 44, ry + 12 + i * ROWH + 14 + dy, W - 44, ry + 12 + i * ROWH + dy)
    d = pill_focus(b, f, t, SEARCH_Y4); pill(b, f, t, SEARCH_Y4 + d, x0=16 + d, q="s")
    note(b, f, t, 16, 180, W - 32, "New rows pop in: each rises 6 dp and fades in on the key spring (600/22/1). The best hit lands first, then each row above it 24 ms later (cap 8). Rows that stay never replay.", 3)
    theme_tag(b, f, t, f"{name} · results motion · rows pop in")


def rm_rerank(b, name, x, y):
    t, f = rm_frame(b, name, x, y, "rerank")
    bottom = SEARCH_Y4 - 12
    items = RM_ITEMS[-4:]
    new = [items[0], items[2], items[1], items[3]]     # "si": Sound and Spotify swap
    ry = results_card(b, f, t, new, 12, bottom, W - 24, 4 * ROWH + 8)
    # ghosts at the old places, arrows to the new ones
    for old_i, new_i in ((1, 2), (2, 1)):
        b.rect(f, 18, ry + 4 + old_i * ROWH, W - 36, ROWH - 6, "none", 12, stroke=t["accent"], sw=1.5, opacity=0.7)
        rm_arrow(b, f, t, W - 60 - old_i * 8, ry + ROWH / 2 + old_i * ROWH, W - 60 - old_i * 8, ry + ROWH / 2 + new_i * ROWH + (6 if new_i < old_i else -6))
    d = pill_focus(b, f, t, SEARCH_Y4); pill(b, f, t, SEARCH_Y4 + d, x0=16 + d, q="si")
    note(b, f, t, 16, 180, W - 32, "Re-ranking: rows that stay slide from their old place to the new one (spring 500/28/1) instead of jumping. Skipped when keys come < 100 ms apart or a row moves > 6 rows: then they just appear in place.", 3)
    theme_tag(b, f, t, f"{name} · results motion · re-rank slide")


def rm_settle(b, name, x, y):
    t, f = rm_frame(b, name, x, y, "settle")
    bottom = SEARCH_Y4 - 12
    ry = results_card(b, f, t, RM_ITEMS[-3:], 12, bottom, W - 24, 3 * ROWH + 8)
    by = ry + 2 + 2 * ROWH
    b.rect(f, 14 + 8, by + 4, ROWH - 10, ROWH - 8, "none", 16, stroke=t["accent"], sw=2)       # the best hit's icon settles
    rm_arrow(b, f, t, W / 2, ry - 40, W / 2, ry - 8)
    b.text(f, "launch → card sinks into the command bar", 24, ry - 64, BODY, 12, t["text"], w=W - 48, align="center")
    d = pill_focus(b, f, t, SEARCH_Y4); pill(b, f, t, SEARCH_Y4 + d, x0=16 + d, q="sig")
    note(b, f, t, 16, 180, W - 32, "New best hit: its icon settles with a 2 dp bounce (500/18/1). Launch: the icon's launch press, then the card sinks back behind the command bar (reverse of the rise). No match: the card sinks; the command bar shakes its head.", 3)
    theme_tag(b, f, t, f"{name} · results motion · settle & sink")



# ---- Round button motion (spec item O) ----
import math as _rb_m
def rb_env(ms):
    t = ms / 1000.0
    return _rb_m.exp(-t / 0.11) * max(0.0, 1 - t / 0.36)

def rb_wave(cx, cy, R, ms, n=6, a=0.06, seg=72):
    e = rb_env(ms); ph = 2 * _rb_m.pi * 3 * ms / 1000.0
    return [(cx + R * (1 + a * e * _rb_m.sin(n * th + ph)) * _rb_m.cos(th), cy + R * (1 + a * e * _rb_m.sin(n * th + ph)) * _rb_m.sin(th))
            for th in (2 * _rb_m.pi * i / seg for i in range(seg))]

def rb_ripple(b, name, x, y):
    t, f = rm_frame(b, name, x, y, "ripple")
    b.rect(f, 12, 64, W - 24, 680, t["bg"], 24, opacity=0.85)
    b.text(f, "Release: the edge ripples", 24, 80, SUBF, 18, t["text"])
    note(b, f, t, 24, 112, W - 48, "r(θ) = R(1 + 0.06·env·sin(6θ + φ)); φ = 3 turns/s; env = e^(−t/110ms)(1 − t/360ms). Drawn at 2× (R 36). The 2 dp shadow follows the same outline.", 3)
    for k, ms in enumerate((0, 30, 60, 120, 200, 360)):
        cx = 24 + 64 + (k % 2) * 180; cy = 260 + (k // 2) * 190
        s = 4 if ms == 0 else 0      # t = 0 is still pressed onto the shadow
        b.path(f, rb_wave(cx + 4, cy + 4, 36, ms), None, 0, fill=t["text"], closed=True)
        b.path(f, rb_wave(cx + s, cy + s, 36, ms), t["text"] if False else None, 0, fill=t["accent"] if ms == 0 else t["muted"], closed=True)
        ICONS["trash"](b, f, cx + s - 12, cy + s - 12, t["bg"] if ms == 0 else t["text"])
        b.text(f, f"{ms} ms" + (" · release" if ms == 0 else (" · circle" if ms == 360 else "")), cx - 70, cy + 50, BODY, 12, t["text"], w=140, align="center")
    theme_tag(b, f, t, f"{name} · round button · ripple")

def rb_glyphs(b, name, x, y):
    t, f = rm_frame(b, name, x, y, "glyphs")
    b.rect(f, 12, 64, W - 24, 680, t["bg"], 24, opacity=0.85)
    b.text(f, "Glyph moments (240 ms, with the ripple)", 24, 80, SUBF, 18, t["text"])
    c = t["text"]
    def btn(cx, cy):
        b.ell(f, cx + 2, cy + 2, 16, t["text"]); b.ell(f, cx, cy, 16, t["muted"])
    rows = []
    def info(x0, y0, k):   # dot hops 3 units at mid
        hop = [0, 3, 0][k]
        b.ell(f, x0 + 12, y0 + 12, 10, "none", stroke=c); b.path(f, [(x0 + 12, y0 + 11), (x0 + 12, y0 + 17)], c, 2.2); b.ell(f, x0 + 12, y0 + 7.5 - hop, 1.4, c)
    def hide(x0, y0, k):   # eye blinks shut while slash draws in
        o = [1.0, 0.1, 1.0][k]; L = [0.0, 0.5, 1.0][k]
        pts = [(2, 12), (7, 12 - 5 * o), (12, 12 - 6.5 * o), (17, 12 - 5 * o), (22, 12), (17, 12 + 5 * o), (12, 12 + 6.5 * o), (7, 12 + 5 * o)]
        b.path(f, [(x0 + px, y0 + py) for px, py in pts], c, 2, closed=True)
        if o > 0.5: b.ell(f, x0 + 12, y0 + 12, 3.5, "none", stroke=c)
        if L > 0: b.path(f, [(x0 + 4, y0 + 20), (x0 + 4 + 16 * L, y0 + 20 - 16 * L)], c, 2.2)
    def trash(x0, y0, k):  # lid tips 18° about its left end, then drops
        a = _rb_m.radians([0, -18, 0][k]); ox, oy = 4, 7
        rot = lambda px, py: (x0 + ox + (px - ox) * _rb_m.cos(a) - (py - oy) * _rb_m.sin(a), y0 + oy + (px - ox) * _rb_m.sin(a) + (py - oy) * _rb_m.cos(a))
        b.path(f, [rot(4, 7), rot(20, 7)], c, 2); b.path(f, [rot(9, 7), rot(10, 3), rot(14, 3), rot(15, 7)], c, 2)
        b.path(f, [(x0 + 6, y0 + 7), (x0 + 7, y0 + 21), (x0 + 17, y0 + 21), (x0 + 18, y0 + 7)], c, 2)
    def open_(x0, y0, k):  # arrow nudges out 2 units
        d = [0, 2, 0][k]
        b.path(f, [(x0 + 13 + d, y0 + 4 - d), (x0 + 20 + d, y0 + 4 - d), (x0 + 20 + d, y0 + 11 - d)], c, 2); b.path(f, [(x0 + 20 + d, y0 + 4 - d), (x0 + 11 + d, y0 + 13 - d)], c, 2)
        b.path(f, [(x0 + 17, y0 + 15), (x0 + 17, y0 + 20), (x0 + 4, y0 + 20), (x0 + 4, y0 + 7), (x0 + 9, y0 + 7)], c, 2)
    def pause(x0, y0, k):  # bars nod 2 units, alternating
        d = [0, 2, 0][k]
        b.ell(f, x0 + 12, y0 + 12, 10, "none", stroke=c)
        b.path(f, [(x0 + 10, y0 + 9 + d), (x0 + 10, y0 + 15 + d)], c, 2); b.path(f, [(x0 + 14, y0 + 9 - d), (x0 + 14, y0 + 15 - d)], c, 2)
    def widgets(x0, y0, k):  # squares pop from the centre
        sc = [1.0, 0.0, 1.0][k] if False else [1.0, 0.6, 1.0][k]
        for qx, qy in ((7.5, 7.5), (16.5, 7.5), (7.5, 16.5), (16.5, 16.5)):
            cxq = 12 + (qx - 12) * sc; cyq = 12 + (qy - 12) * sc; h = 3.5 * sc
            b.rect(f, x0 + cxq - h, y0 + cyq - h, 2 * h, 2 * h, "none", 1.5, stroke=c, sw=2)
    for r, (nm, fn, says) in enumerate((("info", info, "dot hops 3"), ("hide", hide, "blink + slash"), ("uninstall", trash, "lid tips 18°"),
                                        ("open", open_, "arrow out 2"), ("pause", pause, "bars nod 2"), ("widgets", widgets, "pop from centre"))):
        yy = 150 + r * 96
        b.text(f, nm, 24, yy - 6, BODY, 12, t["text"]); b.text(f, says, 24, yy + 10, BODY, 10, t["dim"])
        for k, ms in enumerate((0, 120, 240)):
            cx = 190 + k * 76
            btn(cx, yy); fn(cx - 12, yy - 12, k)
            if r == 0: b.text(f, f"{ms} ms", cx - 20, 112, BODY, 10, t["text"])
    note(b, f, t, 24, H - 140, W - 48, "Each moment eases on HOLD (600/22/1), out and back once; glyph points on the 24-unit grid. Reduce motion: none.", 2)
    theme_tag(b, f, t, f"{name} · round button · glyphs")


# ---- Tang widgets: wordmark, workspaces, The Lowdown as ordinary (Tang-drawn) widgets ----
TW_X, TW_Y, TW_CW, TW_CH = 16, 120, 95, 96      # 4-column home grid, 96 dp rows

def tw_slot(b, f, t, col, row, cw, ch, sel=False, name="widget"):
    x = TW_X + col * TW_CW; y = TW_Y + row * TW_CH; w = cw * TW_CW; h = ch * TW_CH
    s = b.frame(name, x, y, w, h, "#00000000", parent=f, clip=True)
    if sel:
        b.rect(f, x - 2, y - 2, w + 4, h + 4, "none", 16, stroke=t["accent"], sw=2)
        for hx, hy in ((x + w / 2, y - 2), (x + w / 2, y + h + 2), (x - 2, y + h / 2), (x + w + 2, y + h / 2)):
            b.ell(f, hx, hy, 6, t["accent"], stroke=t["text"], sw=1.5)
    return s, w, h

def tw_wordmark(b, s, t, w, h):
    size = min(84 * h / 96, (w - 24) / 3.0)        # scales with height, shrinks to fit width
    wordmark(b, s, t, 8, (h - size * 1.25) / 2, size=size)

def tw_chips(b, s, t, w, h, sel=0, ws=None):
    ws = ws or WS + ["Travel", "Study"]
    y = (h - 28) / 2
    b.rect(s, 4, y - 4, w - 8, 36, t["surface"], 18, opacity=0.9)
    x = 10
    for i, n in enumerate(ws):
        cw = len(n) * 9.5 + 28
        if i == sel: b.rect(s, x, y, cw, 28, t["text"], 14)
        b.text(s, n, x, y + 5, SUBF, 14, t["bg"] if i == sel else t["text"], w=cw, align="center")
        x += cw + 8
    if x > w - 8:   # more chips than fit: scrolls; a fade on the overflowing edge says so
        for k in range(4): b.rect(s, w - 8 - 6 * (k + 1), y - 4, 6, 36, t["surface"], opacity=0.25 * (k + 1))

def tw_lowdown(b, s, t, w, h):
    if w < 3 * TW_CW:     # narrow: weather drops first, date shortens
        stext(b, s, t, "Fri 23", 8, (h - 28) / 2, SUBF, 22); return
    weather = "14°" if w >= 3.5 * TW_CW else None
    yy = 20 if h <= TW_CH else 40
    lowdown(b, s, t, yy, [(g_cal, "Fri, Nov 23", None)] + ([(g_alarm, "Standup 09:30 · Room 4", None)] if h > TW_CH else []),
           x0=8, w=w - 16, weather=weather)

def tw_home(b, name, x, y, layout, tag, note_=None):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    for kind, col, row, cw, ch, sel in layout:
        s, w, h = tw_slot(b, f, t, col, row, cw, ch, sel, name=f"Tang widget · {kind} {cw}×{ch}")
        {"wordmark": tw_wordmark, "workspaces": tw_chips, "lowdown": tw_lowdown}[kind](b, s, t, w, h)
    if note_: note(b, f, t, 16, H - 300, W - 32, note_, 3)
    pill(b, f, t, SEARCH_Y4); gbar(b, f, t); theme_tag(b, f, t, f"{name} · Tang widgets · {tag}")

def tw_picker(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    sy = 96
    b.rect(f, 8, sy, W - 16, H - sy + 24, t["surface"], 24, stroke=t["text"], sw=1.5)
    b.rect(f, W / 2 - 16, sy + 10, 32, 4, t["dim"], 2)
    b.text(f, "Widget Gang", 24, sy + 28, SUBF, 24, t["text"])
    gy = sy + 76
    b.text(f, "Tang", 24, gy, SUBF, 18, t["text"]); b.text(f, "drawn by Tang · wearin' your theme", 24, gy + 24, BODY, 10, t["dim"])
    ty = gy + 52
    for kind, cw, info in (("wordmark", 4, "4×1 · min 2×1 · resize both"), ("workspaces", 4, "4×1 · min 2×1 · resize ↔"), ("lowdown", 4, "The Lowdown · 4×1 · min 2×1 · max 4×2")):
        tile = b.frame(f"preview · {kind}", 24, ty, W - 48, 84, t["muted"], parent=f, clip=True)
        s = b.frame("live", 0, 0, W - 48, 84, "#00000000", parent=tile, clip=True)
        {"wordmark": tw_wordmark, "workspaces": tw_chips, "lowdown": tw_lowdown}[kind](b, s, t, W - 48, 84)
        b.text(f, info, 24, ty + 90, BODY, 10, t["text"])
        ty += 124
    b.path(f, [(24, ty), (W - 24, ty)], t["dim"], 1)
    for i, app in enumerate(("Calendar", "Clock", "Weather")):
        b.text(f, app, 24, ty + 16 + i * 36, SUBF, 16, t["text"]); b.text(f, "›", W - 40, ty + 16 + i * 36, SUBF, 16, t["dim"])
    note(b, f, t, 24, H - 96, W - 48, "Tang group first, then other apps' widgets by app. Long-press a preview to drag it onto any page of any workspace.", 2)
    theme_tag(b, f, t, f"{name} · Tang widgets · picker")

def tw_spec(b, x, y):
    t = THEMES["Stone Light"]; f = b.frame("Tang widgets · spec", x, y, W, H, t["bg"])
    lines = ["TANG WIDGETS (Phase 5 defaults; the user may correct)",
             "Wordmark · default 4×1 · min 2×1 · resize both · layered accent/accent2/muted/text; size = min(84·h/96, (w−24)/3)",
             "Workspaces · default 4×1 · min 2×1 · resize horizontal only · one row of chips, current inverted; scrolls when they don't fit (edge fade), never truncates",
             "The Lowdown · default 4×1 · min 2×1 · max 4×2 · 1 row: date · weather; under 3 cells drop weather, date → 'Fri 23'; 2 rows: + next event/alarm (Details)",
             "All three: Widgets picker 'Tang' group (first), live previews; place/move/resize/remove like any widget, any page, any workspace; drawn by Tang so the theme cross-fade applies",
             "Long-press: the standard widget menu (Resize, Remove)"]
    yy = 40
    for i, l in enumerate(lines):
        b.text(f, l, 24, yy, SUBF if i == 0 else BODY, 16 if i == 0 else 12, t["text"], w=W - 48); yy += 56 if i == 0 else 100



# ---- Toggle motion (spec item P) ----
def tg_draw(b, f, t, x, y, s, prog, stretch=0.0, ink=None, pressed=0.0, ripple_ms=None, knob_dx=0.0):
    """Toggle at scale s; prog 0 (off) .. 1 (on) knob position; stretch 0..1 widens the knob toward travel."""
    TW_, TH_, K_ = 36 * s, 20 * s, 16 * s; ins = 2 * s; d = 2 * s * pressed
    b.rect(f, x + 2 * s, y + 2 * s, TW_, TH_, t["text"], TH_ / 2)                       # shadow
    x += d; y += d
    b.rect(f, x, y, TW_, TH_, t["muted"], TH_ / 2)
    ink = prog if ink is None else ink
    if ink > 0: b.rect(f, x, y, max(TH_, TW_ * ink), TH_, t["accent"], TH_ / 2)           # ink from the left
    kw = K_ * (1 + 0.4 * stretch)
    kx = x + ins + (TW_ - 2 * ins - K_) * prog + knob_dx - (kw - K_) * (1 - prog) * 0   # leading edge leads
    if ripple_ms is not None:
        b.path(f, rb_wave(kx + K_ / 2, y + TH_ / 2, K_ / 2, ripple_ms, n=5, a=0.08), None, 0, fill=t["surface"], closed=True)
    else:
        b.rect(f, kx - (kw - K_) * (0.5), y + ins, kw, K_, t["surface"] if prog > 0.5 else t["dim"], K_ / 2)

def tg_board(b, name, x, y, title, rows, foot):
    t, f = rm_frame(b, name, x, y, "toggle")
    b.rect(f, 12, 64, W - 24, 760, t["bg"], 24, opacity=0.88)
    b.text(f, title, 24, 80, SUBF, 18, t["text"], w=W - 48)
    yy = 132
    for lab, kw in rows:
        b.text(f, lab, 24, yy + 8, BODY, 11, t["text"], w=120)
        tg_draw(b, f, t, 160, yy, 3, **kw)
        yy += 92
    b.text(f, foot, 24, 760, BODY, 10, t["dim"], w=W - 48)
    theme_tag(b, f, t, f"{name} · toggle · {title.split(':')[0].lower()}")

def tg_flip(b, name, x, y):
    tg_board(b, name, x, y, "Flip on: stretch, ink, land, ripple", [
        ("0 ms · press", dict(prog=0, pressed=1)),
        ("60 ms · stretch", dict(prog=0.35, stretch=1, ink=0.4)),
        ("120 ms · travel", dict(prog=0.8, stretch=0.6, ink=0.85)),
        ("180 ms · overshoot", dict(prog=1.0, knob_dx=2, ink=1)),
        ("200 ms · ripple", dict(prog=1.0, ripple_ms=40)),
        ("360 ms · rest", dict(prog=1.0)),
        ("off: drain, no ripple", dict(prog=0.4, stretch=0.8, ink=0.45)),
    ], "Drawn at 3×. Knob 600/22/1 travel, lands on 500/18/1; ink follows the knob's trailing edge. Off mirrors it without the ripple.")

def tg_wait(b, name, x, y):
    tg_board(b, name, x, y, "Waiting, refused, drag, disabled", [
        ("tap → pending", dict(prog=0.7, ink=0.75)),
        ("breathes ±1 dp", dict(prog=0.7, ink=0.75, knob_dx=1)),
        ("confirmed", dict(prog=1.0)),
        ("refused: back + shake", dict(prog=0.0, knob_dx=-1)),
        ("drag past the end", dict(prog=1.0, knob_dx=4 / 3 * 3, stretch=0.4)),
        ("disabled tap: shake", dict(prog=0.0)),
    ], "Pending only after 150 ms with no answer (quick prefs never show it). Refused reuses the drop-refused head shake.")


# ---- Context menu motion (spec item Q) ----
def cm_mini(b, f, t, ax, ay, s=1.0, shadow=4, rows=4, tab=0.0, stretch=0.0, list_dx=0.0, lift=None, gap_at=None, over=0.0, pressed=None, opacity=None, dx=0.0):
    """Schematic context menu (190×212) above an anchor (ax, ay) = notch tip, scaled by s about it."""
    CW, CH = 190, 212
    P_ = lambda x, y: (ax + dx + (x - 28) * s, ay + (y - CH - 9) * s)
    x0, y0 = P_(0, 0)
    w, h = CW * s, CH * s
    if shadow > 0: b.rect(f, x0 + shadow, y0 + shadow, w, h, t["accent"], 18 * s, opacity=opacity)
    b.rect(f, x0, y0, w, h, t["surface"], 18 * s, stroke=t["text"], sw=1.5, opacity=opacity)
    nx, ny = P_(28, CH)
    b.path(f, [(nx - 8 * s, ny - 1), (nx, ny + 8 * s), (nx + 8 * s, ny - 1)], t["text"], 1.5, fill=t["surface"])
    if s < 0.6: return
    tx, ty = P_(12, 12)
    b.rect(f, tx, ty, 166 * s, 24 * s, t["muted"], 12 * s)
    pw = 83 * s * (1 + 0.4 * stretch)
    px_ = tx + 2 * s + (166 - 87) * s * tab - (pw - 83 * s) * 0.5 * stretch
    b.rect(f, px_, ty + 2 * s, pw - 4 * s, 20 * s, t["text"], 10 * s)
    clip = b.frame("list", *P_(8, 44), 174 * s, 120 * s, "#00000000", parent=f, clip=True)
    for i in range(min(rows, 4)):
        ry = 4 + i * 30 + over * (i / 3)
        if gap_at is not None and i >= gap_at: ry += 30
        if lift == i: continue
        b.rect(clip, 6 * s + list_dx, ry * s, 18 * s, 18 * s, t["accent2"], 6 * s)
        b.rect(clip, 32 * s + list_dx, (ry + 5) * s, 90 * s, 8 * s, t["dim"] if pressed != i else t["text"], 4 * s)
        if pressed == i: b.rect(clip, 2 * s, (ry - 4) * s, 170 * s, 26 * s, t["muted"], 10 * s, opacity=0.6)
    if lift is not None:
        lx, ly = P_(14, 44 + 4 + 30 * (gap_at if gap_at is not None else lift) - 4)
        b.rect(f, lx + 8, ly + 8, 160 * s, 26 * s, t["text"], 10 * s)
        b.rect(f, lx, ly, 160 * s, 26 * s, t["surface"], 10 * s, stroke=t["text"], sw=1.5)
        b.rect(f, lx + 6, ly + 4, 18 * s, 18 * s, t["accent2"], 6 * s)
        b.rect(f, lx + 32, ly + 9, 80 * s, 8 * s, t["text"], 4 * s)
    for k in range(3):
        cx, cy = P_(26 + k * 34, 186)
        b.ell(f, cx, cy, 12 * s, t["muted"])

def cm_icon(b, f, t, x, y, lift=4, press=0):
    b.rect(f, x + 2, y + 2, 40, 40, t["text"], 12)
    o = -lift + press
    b.rect(f, x + o, y + o, 40, 40, t["accent"], 12)

def cm_board(b, name, x, y, title, cells, foot):
    t, f = rm_frame(b, name, x, y, "menu")
    b.rect(f, 12, 64, W - 24, 780, t["bg"], 24, opacity=0.88)
    b.text(f, title, 24, 80, SUBF, 18, t["text"], w=W - 48)
    for k, (lab, draw) in enumerate(cells):
        cx = 24 + (k % 2) * 186; cy = 120 + (k // 2) * 236
        b.text(f, lab, cx, cy, BODY, 10, t["text"], w=176)
        draw(b, f, t, cx + 10, cy + 228)
    b.text(f, foot, 24, 810, BODY, 10, t["dim"], w=W - 48)
    theme_tag(b, f, t, f"{name} · context menu · {title.split(':')[0].lower()}")

def cm_cell(icon_lift=4, icon_press=0, **kw):
    def d(b, f, t, ax, ay):
        s = kw.get("s", 1.0); kw2 = dict(kw); kw2["s"] = s * 0.72
        if s > 0: cm_mini(b, f, t, ax + 20, ay - 40, **kw2)
        cm_icon(b, f, t, ax, ay - 36, icon_lift, icon_press)
    return d

def cm_open(b, name, x, y):
    cm_board(b, name, x, y, "Open: spring out, shadow drops, pop in", [
        ("0 ms · icon lifts, card at the notch", cm_cell(s=0.3, shadow=0, rows=0)),
        ("90 ms · overshoot 1.04", cm_cell(s=1.04, shadow=0, rows=0)),
        ("150 ms · shadow 2 dp, rows 1–2", cm_cell(shadow=2, rows=2)),
        ("240 ms · at rest", cm_cell(shadow=4, rows=4)),
    ], "Card 300/16/1 from scale 0.3 about the notch tip; shadow 0 → 4 dp over the 80 ms after landing; rows rise 6 dp, 24 ms apart, tappable at once.")

def cm_inside(b, name, x, y):
    cm_board(b, name, x, y, "Tabs, drag, overscroll", [
        ("tab switch · pill stretches, list slides", cm_cell(tab=0.5, stretch=1, list_dx=10)),
        ("tab landed · Permissions", cm_cell(tab=1.0)),
        ("drag shortcut · lifts 4, neighbours part", cm_cell(lift=1, gap_at=2)),
        ("overscroll · stretches ≤ 8 dp", cm_cell(over=8)),
    ], "Pill = toggle knob motion (spec P). List slides 16 dp toward the new tab with a cross-fade. Drag lift = icon lift; neighbours on 500/28/1.")

def cm_close(b, name, x, y):
    cm_board(b, name, x, y, "Close: into the icon", [
        ("tap 'History' · row presses", cm_cell(pressed=1)),
        ("60 ms · card shrinks to the notch", cm_cell(s=0.55, shadow=2)),
        ("120 ms · icon launch press", cm_cell(s=0, icon_lift=0, icon_press=2)),
        ("disabled action · head shake", cm_cell(dx=-4)),
    ], "Row press, card shrinks (120 ms, accelerate) into the notch, then the icon's launch press. Dismiss: 100 ms shrink + fade, icon settles.")


# ---- First-open setup flow (sketch) ----
def su_frame(b, name, x, y, step, total=6):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.78)
    for i in range(total):   # progress dots
        w = 16 if i == step else 6
        b.rect(f, W / 2 - (total * 6 + (total - 1) * 8 + 10) / 2 + sum(16 if k == step else 6 for k in range(i)) + 8 * i, H - 140, w, 6, t["text"] if i <= step else t["dim"], 3)
    gbar(b, f, t)
    return t, f

def su_card(b, f, t, y, h):
    b.rect(f, 16, y, W - 32, h, t["surface"], 24, stroke=t["text"], shadow=(t["accent"], 4, 4))

def su_welcome(b, x, y):
    t, f = su_frame(b, "Stone Light", x, y, 0)
    wordmark(b, f, t, 24, 200, size=96)
    b.text(f, "A home screen with a sticker for a soul.", 28, 360, SUBF, 20, t["text"], w=W - 56)
    b.text(f, "Private from the jump. No account, no tracking, nothang leaves this phone unless you say so.", 28, 430, BODY, 12, t["dim"], w=W - 56)
    btn(b, f, t, 24, H - 104, W - 48, "Let's get it hangin'")
    theme_tag(b, f, t, "setup · 1 welcome")

def su_default(b, x, y):
    t, f = su_frame(b, "Stone Light", x, y, 1)
    b.text(f, "Make Tang your home", 28, 120, SUBF, 24, t["text"], w=W - 56)
    b.text(f, "Android asks once. Changed your mind? Settings → Apps → Default apps.", 28, 166, BODY, 12, t["dim"], w=W - 56)
    su_card(b, f, t, 250, 220)
    b.text(f, "Default home app", 40, 270, SUBF, 16, t["text"])
    for i, (n, sel) in enumerate((("Tang", True), ("Pixel Launcher", False))):
        yy = 316 + i * 56
        b.ell(f, 52, yy + 10, 9, "none", stroke=t["text"], sw=2)
        if sel: b.ell(f, 52, yy + 10, 5, t["accent"])
        b.text(f, n, 76, yy, SUBF, 16, t["text"])
    b.text(f, "system dialog", 40, 438, BODY, 10, t["dim"])
    btn(b, f, t, 24, H - 104, W - 48, "Set as home")
    theme_tag(b, f, t, "setup · 2 default home")

def su_theme(b, x, y):
    t, f = su_frame(b, "Stone Light", x, y, 2)
    b.text(f, "Pick your twang", 28, 120, SUBF, 24, t["text"])
    b.text(f, "A theme sets wallpaper, colours and icons. Light or dark is up to you.", 28, 160, BODY, 12, t["dim"], w=W - 56)
    mode = t["mode"]
    for i, (lab, th_, k) in enumerate(THEME_CARDS):
        tx = 24 + (i % 2) * 186; ty = 200 + (i // 2) * 168
        theme_card(b, f, t, tx, ty, 176, 156, lab, th_, k, mode, sel=(th_ == t["theme"] and lab != "Wallpaper (auto)"))
    mode_switch(b, f, t, 24, H - 160, W - 48, mode == "dark")
    btn(b, f, t, 24, H - 104, W - 48, f"Rock {t['theme']}")
    theme_tag(b, f, t, "setup · 3 look")

def su_extras(b, x, y):
    t, f = su_frame(b, "Stone Light", x, y, 3)
    b.text(f, "Extra twang (all optional)", 28, 120, SUBF, 24, t["text"], w=W - 56)
    b.text(f, "Each one asks permission when you flip it on. Skip 'em all if you want.", 28, 160, BODY, 12, t["dim"], w=W - 56)
    su_card(b, f, t, 220, 330)
    rows = [("Calendar in the lowdown", "your next thang under the date", False), ("Weather", "a typed city, no GPS", False),
            ("Notification dots", "needs notification access", True), ("Feed (−1 page)", "RSS you pick", False)]
    for i, (a, s_, on) in enumerate(rows):
        yy = 244 + i * 76
        b.text(f, a, 40, yy, SUBF, 16, t["text"]); b.text(f, s_, 40, yy + 24, BODY, 10.5, t["dim"])
        b.rect(f, W - 86 + 2, yy + 6, 36, 20, t["text"], 10); toggle(b, f, t, W - 86, yy + 4, on)
    btn(b, f, t, 24, H - 104, W - 48, "Keep it rollin'")
    theme_tag(b, f, t, "setup · 4 extras")

def su_spaces(b, x, y):
    t, f = su_frame(b, "Stone Light", x, y, 4)
    b.text(f, "Workspaces", 28, 120, SUBF, 24, t["text"])
    b.text(f, "A home for every part of your day. Start with one, add more whenever.", 28, 160, BODY, 12, t["dim"], w=W - 56)
    su_card(b, f, t, 220, 250)
    for i, (n, sel) in enumerate((("Home", True), ("Work", False), ("Play", False))):
        yy = 244 + i * 70
        b.rect(f, 36, yy, W - 72, 52, t["text"] if sel else t["muted"], 26)
        b.text(f, n, 36, yy + 14, SUBF, 17, t["bg"] if sel else t["text"], w=W - 72, align="center")
    b.text(f, "+ name your own thang", 40, 450, BODY, 11, t["dim"])
    btn(b, f, t, 24, H - 104, W - 48, "Keep it rollin'")
    theme_tag(b, f, t, "setup · 5 workspaces")

def su_reveal(b, x, y):
    t, f = su_frame(b, "Stone Light", x, y, 5)
    lines = [("Dang,", DISP, 44), ("don't be a Wang.", SUBF, 28), ("This is", SUBF, 28), ("Tang!", DISP, 72), ("Slap an app", SUBF, 28), ("on this Thang!", SUBF, 28)]
    yy = 150
    for s_, font, sz in lines:
        if s_ == "Tang!":
            wordmark(b, f, t, 24, yy - 6, size=sz); b.text(f, "!", 24 + sz * 3.05, yy - 6, DISP, sz, t["text"]); yy += sz * 1.35
        else:
            stext(b, f, t, s_, 28, yy, font, sz); yy += sz * 1.4
    btn(b, f, t, 24, H - 104, W - 48, "Show me that damn thang")
    theme_tag(b, f, t, "setup · 6 reveal")

def su_home(b, x, y):
    t = THEMES["Stone Light"]; f = wallpaper(b, "Stone Light", x, y)
    wordmark(b, f, t, 24, 70)
    for i in range(4):
        b.rect(f, 40 + i * 88, DOCK_Y, 56, 56, "none", 16, stroke=t["text"], sw=1.5, opacity=0.5)
    hint(b, f, t, W / 2, DOCK_Y - 56, "Lookin' bare. Long-press an app, slap it here.")
    pill(b, f, t, SEARCH_Y4); gbar(b, f, t)
    theme_tag(b, f, t, "setup · revealed home (empty)")


# ---- Chip motion (spec item R) ----
def ch_row(b, f, t, x, y, labels, sel_x=None, sel_w=None, sel_i=None, ink=None, d=0, op=None, gap_at=None, shrink=None, pop=None):
    """A row of filter chips at 1x. sel_x/sel_w draw the travelling fill; ink = (x0, x1) range where labels read inverted."""
    cx = x; boxes = []
    for i, lab in enumerate(labels):
        w = len(lab) * 7.2 + 28
        if gap_at is not None and i == gap_at: cx += 12
        sc = 1.0
        if shrink is not None and i == shrink: sc = 0.4
        if pop is not None and i == pop: sc = 1.12
        ww = w * sc; hh = 32 * sc; oy = (32 - hh) / 2
        o = op if op is not None and i >= 0 else None
        b.rect(f, cx + (w - ww) / 2, y + oy, ww, hh, t["surface"], hh / 2, stroke=t["text"], sw=1, opacity=(o[i] if o else None))
        boxes.append((cx, w, lab, sc, (o[i] if o else None), oy))
        cx += w + 8
    if sel_i is not None and sel_x is None:
        sel_x, sel_w = boxes[sel_i][0], boxes[sel_i][1]
    if sel_x is not None:
        b.rect(f, sel_x + 2, y + 2, sel_w, 32, t["accent"], 16)
        b.rect(f, sel_x, y, sel_w, 32, t["text"], 16)
    for bx, w, lab, sc, o, oy in boxes:
        inv = sel_x is not None and sel_x <= bx + w / 2 <= sel_x + sel_w
        if sc > 0.6: b.text(f, lab, bx, y + 8, BODY, 12, t["bg"] if inv else t["text"], w=w, align="center")
    return boxes

def ch_board(b, name, x, y, title, cells, foot):
    t, f = rm_frame(b, name, x, y, "chip")
    b.rect(f, 12, 64, W - 24, 760, t["bg"], 24, opacity=0.88)
    b.text(f, title, 24, 80, SUBF, 18, t["text"], w=W - 48)
    yy = 132
    for lab, fn in cells:
        b.text(f, lab, 24, yy, BODY, 10, t["text"], w=W - 48)
        fn(b, f, t, 24, yy + 18)
        yy += 86
    b.text(f, foot, 24, 780, BODY, 10, t["dim"], w=W - 48)
    theme_tag(b, f, t, f"{name} · chip · {title.split(':')[0].lower()}")

TAGS = ["All", "Tech", "News", "Design"]
def ch_filter(b, name, x, y):
    bx = lambda i: 24 + sum(len(l) * 7.2 + 36 for l in TAGS[:i])
    wid = lambda i: len(TAGS[i]) * 7.2 + 28
    a, c = bx(1), bx(2)
    ch_board(b, name, x, y, "Filter: selection slides", [
        ("0 ms · Tech selected, finger on News (press 2 dp)", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS, sel_i=1)),
        ("80 ms · fill stretches toward News, ink flips labels", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS, sel_x=a + 20, sel_w=(c + wid(2)) - (a + 20) - 10)),
        ("160 ms · lands with a small overshoot (+1 dp)", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS, sel_x=c + 1, sel_w=wid(2))),
        ("280 ms · at rest on News, shadow under it", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS, sel_i=2)),
        ("row pop-in · rise 6 dp + fade, 24 ms apart", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS, sel_i=0, op=[1, 0.8, 0.45, 0.15])),
        ("new tag pops in (1.12×), neighbours slide", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS[:2] + ["Rust"] + TAGS[2:3], sel_i=0, pop=2)),
        ("removed tag shrinks, gap closes", lambda b, f, t, X, Y: ch_row(b, f, t, X, Y, TAGS, sel_i=0, shrink=2)),
    ], "Fill = toggle knob motion (spec P): one LIFT spring, stretch × (1 + 0.4·sin πp), width eases to the new label. Only the selected chip carries the 2 dp accent shadow.")

def ch_hint_draw(b, f, t, cx, y, text, op=1.0, dx=0, dy=0, w=None):
    w = w or len(text) * 7.2 + 32
    b.rect(f, cx - w / 2 + dx, y + dy, w, 32, t["text"], 16, opacity=op)
    tw = len(text) * 7.2 + 32
    if tw <= w + 1: b.text(f, text, cx - w / 2 + dx, y + 8 + dy, BODY, 12, t["bg"], w=w, align="center")

def ch_hint(b, name, x, y):
    s1, s2 = "Pop that thang into Files", "Dock's full · swap with the Camera thang"
    w1, w2 = len(s1) * 7.2 + 32, len(s2) * 7.2 + 32
    C = W / 2 - 24
    ch_board(b, name, x, y, "Hint: appear, morph, refuse, fade", [
        ("appear · rises 6 dp and fades in, no bounce", lambda b, f, t, X, Y: ch_hint_draw(b, f, t, C + X, Y, s1, op=0.5, dy=4)),
        ("at rest over the drop target", lambda b, f, t, X, Y: ch_hint_draw(b, f, t, C + X, Y, s1)),
        ("text changes · capsule eases wider, text cross-fades", lambda b, f, t, X, Y: ch_hint_draw(b, f, t, C + X, Y, s2, w=(w1 + w2) / 2)),
        ("new text at rest", lambda b, f, t, X, Y: ch_hint_draw(b, f, t, C + X, Y, s2)),
        ("refused drop · one head shake, then fades", lambda b, f, t, X, Y: ch_hint_draw(b, f, t, C + X, Y, "Home's packed... Dang!", dx=-5)),
        ("toast · holds 2 s, sinks 6 dp and fades", lambda b, f, t, X, Y: ch_hint_draw(b, f, t, C + X, Y, "Tang says who did?", op=0.4, dy=6)),
    ], "Hints sit near the finger mid-drag, so no overshoot. Width eases on LIFT (400/28/1); text cross-fades over 120 ms; accepted drop fades 100 ms.")

def search_v2(b, f, t, q, y=None):
    y = y if y is not None else H - 92
    d = pill_focus(b, f, t, y)       # typing = keyboard up = focused
    y += d
    pill_body(b, f, t, 16 + d, y, W - 32, hint="", kb="T9")   # body + key; the query is drawn clipped below
    avail = W - 32 - PILL_INSET - 82
    clip = b.frame("query (clips at start)", 16 + d + PILL_INSET, y + 10, avail, 28, "#00000000", parent=f, clip=True)
    est = (len(q) + 1) * 10.25 + 2   # DM Mono advance ≈ 0.6em
    b.text(clip, q + "▏", min(0, avail - est), 4, BODY, PILL_TEXT, t["bg"])


PERMS = [("Network", glyph_wifi_off, False, "GrapheneOS"), ("Sensors", glyph_sensors_off, False, "GrapheneOS"),
         ("Camera", glyph_cam, True, ""), ("Microphone", glyph_mic, False, ""), ("Location", glyph_pin, True, "only while it's in use")]
PERMS_LONG = PERMS + [("Nearby devices", glyph_wifi_off, False, "Bluetooth, UWB, Wi-Fi scanning and other short-range radios"),
                      ("Notifications", glyph_mic, True, ""), ("Contacts", glyph_pin, False, "Contact Scopes: 2 selected")]


def frame_v2(b, name, x, y, tab, stress=False):
    t = THEMES[name]
    f = wallpaper(b, name, x, y)
    SEARCH_Y = H - 92
    if not stress:
        rows = [("Calculator", "calc"), ("Camera", "selfie"), ("Calendar", ""), ("Claude", "new session"), ("Chrome", "")]
        pt = results_v2(b, f, t, rows, 0, TOP_SAFE, SEARCH_Y - 12, offline=("Calculator", "Calendar"))
        search_v2(b, f, t, "c")
        app, sc, perms = "Calculator", ["History", "Scientific", "Converter"], PERMS
    else:
        rows = [("Google Play Services for AR", "augmented reality toolkit"), ("Gmail", "compose"), ("Google Maps", "navigation home"),
                ("Google Authenticator", "two-step verification codes"), ("Google Keep — Notes and Lists", "new checklist"),
                ("Google Calendar", ""), ("Google Drive", "scan document"), ("Google Photos", ""), ("Google Wallet", "pay"),
                ("Google Translate", "conversation mode"), ("Google Lens", ""), ("Google Fit: Activity Tracking", "start workout"),
                ("Google Fi Wireless", "")]
        pt = results_v2(b, f, t, rows, 4, TOP_SAFE, SEARCH_Y - 12, offline=("Google Play Services for AR", "Google Keep — Notes and Lists", "Google Lens"))
        search_v2(b, f, t, "google notes and lists that sync offline")
        app = "Google Keep — Notes and Lists (Work profile)"
        sc = ["New checklist with reminders for tomorrow morning", "New voice note", "Open the most recently edited shared list", "New drawing"]
        perms = PERMS_LONG
    # scrim (all but pressed row)
    b.rect(f, 0, 0, W, pt + 2, t["bg"], opacity=0.55, name="scrim")
    b.rect(f, 0, pt + ROWH - 2, W, H - (pt + ROWH - 2), t["bg"], opacity=0.55, name="scrim")
    b.rect(f, 0, pt + 2, 16, ROWH - 4, t["bg"], opacity=0.55, name="scrim")            # edges of the pressed band
    b.rect(f, W - 16, pt + 2, 16, ROWH - 4, t["bg"], opacity=0.55, name="scrim")
    side, PH = popup_v2(b, f, t, pt, tab, app, sc, perms, TOP_SAFE, SEARCH_Y - 10)
    theme_tag(b, f, t, f"{name} · {tab}{' · stress' if stress else ''}")
    return f


def spec_card(b, x, y):
    f = b.frame("Overflow rules", x, y, 412, 892, P["paper"])
    b.text(f, "Long-press popup: overflow rules", 24, 28, SUBF, 20, P["navy"], w=364)
    rules = [
        ("Labels", "App name, shortcut and permission labels are one line, ending in an ellipsis. Shortcut labels leave room for the drag handle; permission labels leave room for the switch."),
        ("Tabs", "Icon-only segments: bolt = Actions, shield = Permissions. They fill the card width; the selected segment is filled with the text colour."),
        ("Height", "The card height is the larger of the two tabs' natural heights, so switching tabs never changes the size or moves the card."),
        ("Pinned", "The header, tab bar and footer (action buttons, or the permissions hint) never scroll. Only the list between them scrolls."),
        ("Scroll cue", "When the list overflows, a bottom fade plus a thin scroll thumb sized to the visible fraction."),
        ("Placement", "Above the pressed row if it fits, else below. If neither fits, use the taller side, cap the height (never less than one row plus the footer) and scroll the list."),
        ("Shortcuts", "At most 4, matching Android's launcher cap. More are never listed."),
        ("Results", "Name first, then the reason; the reason is dropped before the name is cut. Space for the offline marker is kept on the right."),
        ("Search", "A long query clips at its start, so the caret and newest characters stay visible."),
        ("Size", "Width min(240, screen − 32); rows 40 dp (48 dp hit area); buttons 36 dp — matching crates/app/src/popup.rs."),
    ]
    yy = 76
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 12, P["navy"], w=364)
        yy += 15 + 17 * (1 + len(d) // 50) + 14
    return f



# ================= Phase 4: Pixel shell =================
APPS = ["Authenticator", "Bitwarden", "Calculator", "Calendar", "Camera", "Chrome", "Claude", "Clock", "Contacts",
        "Discord", "Drive", "Files", "Firefox", "Gallery", "Gmail", "Google Play Services for AR", "Keep Notes",
        "Maps", "Messages", "Molly", "Music", "Notes", "Phone", "Photos", "Reddit", "Settings", "Signal",
        "Spotify", "Tasks", "Vanadium", "Weather", "YouTube Music"]
DOCK5 = ["Phone", "Signal", "Vanadium", "Camera", "Music"]
ICON, CELL_W, CELL_H = 48, (W - 24) / 4, 80


def app_fill(t, name):
    """Tinted: the theme's muted tile (glyph in text); Original: the app's own colour."""
    if hasattr(t, "get") and t.get("icon_style") == "Tinted": return t["muted"]
    return ORIGINAL[sum(map(ord, name)) % 4]


def app_icon(b, f, t, cx, top, name, size=ICON, label=True, lab_col=None, opacity=None, shadow=True):
    fill = app_fill(t, name)
    r = b.rect(f, cx - size / 2, top, size, size, fill, icon_r(t, size), shadow=(t["text"], 2, 2) if shadow else None, opacity=opacity)
    letter_col = t["text"] if fill == t["muted"] else "#FFFFFF"
    b.text(f, name[0], cx - size / 2, top + size * 0.22, SUBF, size * 0.42, letter_col, w=size, align="center")
    if label:
        tt(b, f, name, cx - CELL_W / 2 + 4, top + size + 6, CELL_W - 8, BODY, 11.5, lab_col or t["text"], align="center")


def gesture_bar(b, f, t):
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.7)


def dock(b, f, t, apps, y=H - 104, dragging_gap=None):
    n = len(apps)
    b.rect(f, 12, y, W - 24, 80, t["surface"], 28, stroke=t["text"], shadow=(t["accent"], 4, 4), opacity=0.96, name="dock")
    slots = n + (1 if dragging_gap is not None else 0)
    step = (W - 24 - 24) / slots
    k = 0
    for i in range(slots):
        cx = 24 + step * (i + 0.5)
        if dragging_gap is not None and i == dragging_gap:
            b.rect(f, cx - ICON / 2, y + 13, ICON, ICON, "none", icon_r(t, ICON), stroke=t["accent"], sw=2)
            continue
        app_icon(b, f, t, cx, y + 13, apps[k], label=False); k += 1


def home_search(b, f, t, y):
    # These screens type letters, so the key offers T9 (word only).
    pill_body(b, f, t, 16, y, W - 32)


def home_grid(b, f, t, apps, top, rows=2, dim=None):
    for i, a in enumerate(apps[: rows * 4]):
        cx = 12 + CELL_W * (i % 4 + 0.5); y0 = top + (i // 4) * CELL_H
        app_icon(b, f, t, cx, y0, a, opacity=dim)


def note(b, f, t, x, y, w, text, lines=None):
    h = 14 + 16 * (lines or (1 + len(text) // int(w / 7)))
    b.rect(f, x, y, w, h, t["surface"], 12, stroke=t["text"], sw=1.5, opacity=0.95)
    b.text(f, text, x + 12, y + 8, BODY, 11, t["text"], w=w - 24)


def p4_home(b, name, x, y, dock_apps=DOCK5, tag="home"):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_grid(b, f, t, ["Calendar", "Gmail", "Maps", "Keep Notes", "Weather", "Bitwarden", "Google Play Services for AR", "Files"], 470)
    for i in range(3): b.ell(f, W / 2 - 12 + i * 12, 660, 3.5 if i == 0 else 3, t["text"] if i == 0 else t["muted"])
    home_search(b, f, t, 688)
    dock(b, f, t, dock_apps)
    gesture_bar(b, f, t)
    b.path(f, [(W / 2 - 10, 682), (W / 2, 676), (W / 2 + 10, 682)], t["text"], 2, opacity=0.5)   # swipe-up affordance
    theme_tag(b, f, t, f"{name} · {tag}")
    return f


def drawer_sheet(b, f, t, top, query=None, scrolled_letter=None, alpha=0.97):
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2, opacity=alpha, name="drawer sheet")
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    # inline search (inverted pill, same as home)
    sy = top + 22
    b.rect(f, 16, sy, W - 32, 48, t["text"], 24, shadow=(t["accent"], 3, 3))
    if query:
        b.text(f, query + "▏", 36, sy + 13, BODY, 16, t["bg"])
    else:
        b.text(f, "Do that thang…", 36, sy + 13, BODY, 16, t["dim"] if t["mode"] == "dark" else t["muted"])
    return sy + 48 + 14


def p4_drawer(b, name, x, y, query=None, tag="drawer", scrolled_letter=None):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.4, name="dim home")
    gy = drawer_sheet(b, f, t, 52, query)
    apps = [a for a in APPS if not query or query.lower() in a.lower()]
    clip = b.frame("grid (scrolls)", 0, gy, W - 24, H - 24 - gy, "#00000000", parent=f, clip=True)
    if query:
        for i, a in enumerate(apps):
            cx = 12 + CELL_W * (i % 4 + 0.5); app_icon(b, clip, t, cx, 8 + (i // 4) * (CELL_H + 6), a)
        tt(b, f, f"{len(apps)} apps · Enter opens the first", 20, gy + ((len(apps) - 1) // 4 + 1) * (CELL_H + 6) + 16, W - 40, BODY, 11, t["dim"])
    else:
        yy = 4; cur = None
        for a in APPS:
            if a[0] != cur:
                cur = a[0]
                if yy > 4 and (yy - 4) % (CELL_H + 22) != 0: pass
        # simple alphabetical grid, section letter at each first-of-letter cell
        for i, a in enumerate(APPS):
            col, row = i % 4, i // 4
            cx = 12 + CELL_W * (col + 0.5); top_ = 10 + row * (CELL_H + 8)
            if i == 0 or APPS[i - 1][0] != a[0]:
                b.text(clip, a[0], cx - CELL_W / 2 + 6, top_ - 8, SUBF, 11, t["accent"])
            app_icon(b, clip, t, cx, top_, a)
        content = 10 + ((len(APPS) - 1) // 4 + 1) * (CELL_H + 8)
        vis = H - 24 - gy
        if content > vis:
            for i in range(4): b.rect(clip, 0, vis - 24 + i * 6, W - 24, 6, t["surface"], opacity=0.3 + i * 0.2)
        # fast-scroll A–Z rail
        letters = sorted(set(a[0] for a in APPS))
        ry = gy + 4; step = min(22, (H - 40 - ry) / len(letters))
        b.rect(f, W - 24, ry - 4, 18, step * len(letters) + 8, t["muted"], 9, opacity=0.8)
        for i, L in enumerate(letters):
            on = L == (scrolled_letter or "")
            b.text(f, L, W - 24, ry + i * step, BODY, 10, t["accent"] if on else t["text"], w=18, align="center")
            if on:
                bx, by = W - 92, ry + i * step - 22
                b.rect(f, bx, by, 56, 56, t["text"], 28, shadow=(t["accent"], 3, 3))
                b.text(f, L, bx, by + 12, SUBF, 26, t["bg"], w=56, align="center")
    gesture_bar(b, f, t)
    theme_tag(b, f, t, f"{name} · {tag}")
    return f


def p4_swipe(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_grid(b, f, t, ["Calendar", "Gmail", "Maps", "Keep Notes", "Weather", "Bitwarden", "Google Play Services for AR", "Files"], 470, dim=0.35)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.25)
    top = 430
    # spring overshoot ghost + rest line
    b.rect(f, 6, top - 26, W - 12, 30, "none", 28, stroke=t["accent"], sw=1.5, opacity=0.8, name="overshoot ghost")
    drawer_sheet(b, f, t, top)
    for i, a in enumerate(APPS[:8]):
        app_icon(b, f, t, 12 + CELL_W * (i % 4 + 0.5), top + 86 + (i // 4) * (CELL_H + 8), a)
    # finger + velocity
    b.ell(f, W / 2 + 60, top + 210, 22, t["text"], opacity=0.25)
    b.path(f, [(W / 2 + 60, top + 360), (W / 2 + 60, top + 236)], t["accent"], 3)
    b.path(f, [(W / 2 + 52, top + 246), (W / 2 + 60, top + 234), (W / 2 + 68, top + 246)], t["accent"], 3)
    note(b, f, t, 16, 70, W - 32, "SWIPE UP · sheet follows the finger 1:1, then a spring settles it. Fling up (> 1000 dp/s) or past 40 % opens; otherwise it springs back. Settling overshoots ~12 px (orange ghost) and haptics tick on snap.", 5)
    gesture_bar(b, f, t)
    theme_tag(b, f, t, f"{name} · swipe")
    return f


def p4_drag(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_grid(b, f, t, ["Calendar", "Gmail", "Maps", "Keep Notes", "Weather", "Bitwarden", "Google Play Services for AR", "Files"], 470)
    for i in range(3): b.ell(f, W / 2 - 12 + i * 12, 660, 3, t["muted"])
    home_search(b, f, t, 688)
    dock(b, f, t, ["Phone", "Signal", "Camera", "Music"], dragging_gap=2)
    # lifted icon under finger
    lx, ly = 248, 700
    b.rect(f, lx - 33, ly - 33, 66, 66, app_fill(t, "Vanadium"), 20, shadow=(t["accent"], 6, 6))
    b.text(f, "V", lx - 33, ly - 19, SUBF, 28, t["bg"], w=66, align="center")
    b.ell(f, lx + 24, ly + 30, 18, t["text"], opacity=0.22)
    # drop hint
    b.rect(f, 136, 636, 140, 26, t["text"], 13)
    b.text(f, "Drop it in the dock", 136, 641, BODY, 11, t["bg"], w=140, align="center")
    note(b, f, t, 16, 300, W - 32, "DRAG · long-press any icon (home, dock or drawer) lifts it after 450 ms with a haptic tick; the popup menu closes once the finger moves 8 dp. Dock opens a gap where it would land; a full dock (5) swaps with the icon under the finger. Drop on home snaps to the nearest free cell.", 6)
    gesture_bar(b, f, t)
    theme_tag(b, f, t, f"{name} · drag to dock")
    return f


def p4_home_longpress(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_grid(b, f, t, ["Calendar", "Gmail", "Maps", "Keep Notes", "Weather", "Bitwarden", "Google Play Services for AR", "Files"], 470)
    home_search(b, f, t, 688); dock(b, f, t, DOCK5)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    # pressed icon re-drawn above scrim
    cx = 12 + CELL_W * 1.5; app_icon(b, f, t, cx, 470, "Gmail")
    # popup above the icon (actions tab), reusing v2 rules via a fake row anchor
    side, PH = popup_v2(b, f, t, 470 - 4, "actions", "Gmail", ["Compose", "Search mail", "Inbox"], PERMS, 44, H - 20, PX=60)
    gesture_bar(b, f, t)
    theme_tag(b, f, t, f"{name} · long-press home")
    return f


def p4_spec(b, x, y):
    f = b.frame("Phase 4 spec", x, y, 412, 892, P["paper"])
    b.text(f, "Phase 4 — Pixel shell", 24, 26, SUBF, 22, P["navy"], w=364)
    rules = [
        ("Home", "Wordmark widget, up to 2 rows of pinned apps, page dots, command bar, dock. Swipe up anywhere (or tap the chevron) opens the drawer."),
        ("Dock", "4 or 5 apps (a setting), no labels, evenly spaced on a Tang card. Icons stay 54 dp; spacing absorbs the count."),
        ("Drawer", "Sheet with spring physics; inline command bar at top (same component as home); alphabetical 4-column grid with a section letter at the first app of each letter; A–Z rail with a bubble while scrubbing; grid scrolls with a bottom fade."),
("Labels", "Full name if it fits the cell; else its first word ('Google'); else no label. Never an ellipsis."),
        ("Search in drawer", "Filters the grid live; same matcher as the main search (T9 too). Enter opens the first result."),
        ("Long-press", "The same popup (icon tabs, overflow rules) on any icon, anchored above the icon; the drag starts when the finger moves."),
        ("Drag", "Lift after 450 ms; dock shows a gap; a full dock swaps; home snaps to the nearest free cell; dropping outside cancels with a spring back."),
        ("Haptics", "CLOCK_TICK: A–Z rail letter change, drawer snap. LONG_PRESS: menu / lift. CONFIRM: drop accepted. REJECT: drop cancelled. Respect the system haptics setting."),
        ("Motion", "Drawer spring: stiffness ≈ 400, damping ratio ≈ 0.8 (tune on device). Fling threshold 1000 dp/s; open past 40 %."),
        ("Exit", "Use Tang as the only launcher for a week without reverting."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 52) + 12
    return f


# ---------- Phase 4 v2 (review fixes) ----------
SEARCH_Y4 = H - 96        # command bar at the bottom, above the gesture-nav inset
DOCK_Y = SEARCH_Y4 - 16 - ICON - 13   # as the app: dock icons end 16 dp above the command bar body (DOCK_PAD_BOTTOM 8 + pill lift reserve 8); 16 dp room above the dock
GRID_Y4 = 470
HOME8 = ["Calendar", "Gmail", "Maps", "Keep Notes", "Weather", "Bitwarden", "Google Play Services for AR", "Files"]


CH_W = 7.2    # DM Mono 12px advance (P)


def fit_label(name, avail, size=None):
    """Option 3: full name if it fits, else its first word, else nothing (no ellipses).
    `size` = text size (≈ 0.6 em per character), default the P advance CH_W."""
    adv = CH_W if size is None else 0.6 * size
    if len(name) * adv <= avail: return name
    first = name.split()[0]
    if len(first) * adv <= avail: return first
    return None


def label_chip(b, f, t, cx, y, text, opacity=None, avail=None, scale=1.0):
    """App label, as crates/app (tang_ui::label_text): plain text, no chip, P size (12)
    in rems so it follows the system font size, with a soft bg-coloured copy 1 dp
    below-right for legibility on the wallpaper (as the GrapheneOS launcher does)."""
    size = 12 * scale * FS
    text = fit_label(text, (avail or CELL_W - 6), size)
    if not text: return
    w = (avail or CELL_W - 6)
    b.text(f, text, cx - w / 2 + 1, y + 1, BODY, size, t["bg"], w=w, align="center")
    b.text(f, text, cx - w / 2, y, BODY, size, t["text"], w=w, align="center")


def app_icon2(b, f, t, cx, top, name, size=ICON, label="chip", opacity=None):
    fill = app_fill(t, name)
    b.rect(f, cx - size / 2, top, size, size, fill, icon_r(t, size), shadow=(t["text"], 2, 2), opacity=opacity)
    b.text(f, name[0], cx - size / 2, top + size * 0.22, SUBF, size * 0.42, t["text"] if fill == t["muted"] else "#FFFFFF", w=size, align="center")
    if label == "chip": label_chip(b, f, t, cx, top + size + 6, name, opacity=opacity)
    elif label == "plain":
        lab = fit_label(name, CELL_W - 8)
        if lab: b.text(f, lab, cx - CELL_W / 2 + 4, top + size + 6, BODY, 11.5, t["text"], w=CELL_W - 8, align="center")


def cell_cx(i): return 12 + CELL_W * (i % 4 + 0.5)
def cell_top(i, top=GRID_Y4):
    # The label row grows with the font size, as the app's cell_h (icon + label_h() + 12),
    # label_h() = 20 dp × font scale.
    return top + (i // 4) * (CELL_H + 20 * (sys.modules[__name__].FS - 1))


def home_grid2(b, f, t, apps, skip=(), top=GRID_Y4):
    for i, a in enumerate(apps[:8]):
        if a and i not in skip: app_icon2(b, f, t, cell_cx(i), cell_top(i, top), a)


# Command bar geometry, as crates/ui/src/pill.rs + crates/app/src/ui.rs:
# body 48 tall (SEARCH_H), radius 24 (RADIUS_PILL), text 16 (pill::TEXT) starting
# 16 dp in, placeholder = bg at 72 % (0xb8), mode key ending 20 dp from the right.
PILL_H, PILL_R, PILL_TEXT, PILL_INSET, KEY_INSET = 48, 24, 16, 16, 20
# System font scale for the frame being drawn (rem sizing): text × FS, layout stays dp.
FS = 1.0


def pill_body(b, f, t, x0, y, w, q=None, kb="T9", hint="Do that thang…"):
    """The pill body + its 4 dp hard shadow. q None = placeholder; kb names the key shown."""
    b.rect(f, x0, y, w, PILL_H, t["text"], PILL_R, shadow=(t["accent"], 4, 4))
    ty = y + (PILL_H - 20 * FS) / 2
    if q is None:
        ref = b.text(f, hint, x0 + PILL_INSET, ty, BODY, PILL_TEXT * FS, t["bg"])
        for st_ in b.steps:
            if st_.get("as") == ref["$ref"]: st_["params"]["props"]["opacity"] = 0.72
    else:
        b.text(f, q + "▏", x0 + PILL_INSET, ty, BODY, PILL_TEXT * FS, t["bg"])
    c = t["bg"]
    if kb == "T9":                       # key switches to T9: the word only
        b.text(f, "T9", x0 + w - KEY_INSET - 40 * FS, ty, SUBF, PILL_TEXT * FS, c, w=40 * FS, align="right")
    elif kb:                             # key switches to letters: keyboard icon only
        kx, ky = x0 + w - KEY_INSET - 24, y + (PILL_H - 16) / 2
        b.rect(f, kx, ky, 24, 16, "none", 3, stroke=c, sw=1.6)
        for row in (0, 1):
            for k_ in range(4): b.rect(f, kx + 4 + k_ * 4, ky + 4 + row * 4, 2, 2, c, 0.5)
        b.rect(f, kx + 6, ky + 12, 12, 1.6, c, 0.8)


def pill(b, f, t, y, q=None, x0=16, w=None, kb="T9", hint="Do that thang…"):
    pill_body(b, f, t, x0, y, w or W - 32, q=q, kb=kb, hint=hint)


# The drawer has no pill of its own: the sheet's pill slot (16 dp below its top
# edge, as SEARCH_MT under the inset in code) catches the one command bar and
# carries it up; while the drawer is open it filters, and the query carries over.
SHEET_PILL = 16


def caught_pill(b, f, t, sheet_top, q=None, focused=False):
    y = sheet_top + SHEET_PILL
    if focused:
        d = pill_focus(b, f, t, y)
        pill(b, f, t, y + d, q=q, x0=16 + d, hint="Filter apps…")
    else:
        pill(b, f, t, y, q=q, hint="Filter apps…")
    return y + PILL_H


def dock2(b, f, t, apps, gap=None, target=None):
    slots = len(apps) + (1 if gap is not None else 0)
    step = (W - 48) / max(slots, 1); k = 0; pos = {}
    for i in range(slots):
        cx = 24 + step * (i + 0.5); pos[i] = cx
        if gap is not None and i == gap:
            b.rect(f, cx - ICON / 2, DOCK_Y + 13, ICON, ICON, "none", icon_r(t, ICON), stroke=t["accent"], sw=2); continue
        a = apps[k]; k += 1
        if target is not None and i == target:
            b.rect(f, cx - ICON / 2 - 5, DOCK_Y + 8, ICON + 10, ICON + 10, "none", 20, stroke=t["accent"], sw=2.5)
        app_icon2(b, f, t, cx, DOCK_Y + 13, a, label=None)
    return pos


def gbar(b, f, t):
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.7)
    b.rect(f, 0, H - 32, W, 32, "none", name="system gesture inset (no app gestures)")


def haptic(b, f, t, x, y, const):
    w = 30 + len(const) * 6.8
    b.rect(f, x, y, w, 22, t["accent"], 11, shadow=(t["text"], 2, 2))
    for i, dx in enumerate((7, 11, 15)):
        b.path(f, [(x + dx, y + 6 + (i % 2) * 2), (x + dx, y + 16 - (i % 2) * 2)], t["bg"], 1.6)
    b.text(f, const, x + 22, y + 5, BODY, 10.5, t["bg"])


def lifted(b, f, t, cx, cy, name):
    b.rect(f, cx - 33, cy - 33, 66, 66, app_fill(t, name), 20, shadow=(t["accent"], 6, 6))
    b.text(f, name[0], cx - 33, cy - 19, SUBF, 28, t["text"] if app_fill(t, name) == t["muted"] else t["bg"], w=66, align="center")
    b.ell(f, cx + 22, cy + 28, 18, t["text"], opacity=0.22)


def hint(b, f, t, cx, y, text):
    # Chip, Kind=Hint: 2 rem tall (1 rem line + 0.5 rem top/bottom), 1 rem side padding, P label.
    w = len(text) * 7.2 + 32
    b.rect(f, cx - w / 2, y, w, 32, t["text"], 16)
    b.text(f, text, cx - w / 2, y + 8, BODY, 12, t["bg"], w=w, align="center")


def base_home(b, name, x, y, tag, dock_apps=DOCK5, grid=HOME8, skip=(), wordmark_on=True):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    if wordmark_on: wordmark(b, f, t, 24, 70)
    home_grid2(b, f, t, grid, skip)
    return t, f


def v2_home(b, name, x, y, dock_apps=DOCK5, tag="home"):
    t, f = base_home(b, name, x, y, tag)
    b.path(f, [(W / 2 - 10, DOCK_Y - 12), (W / 2, DOCK_Y - 18), (W / 2 + 10, DOCK_Y - 12)], t["text"], 2, opacity=0.55)
    pill(b, f, t, SEARCH_Y4); dock2(b, f, t, dock_apps); gbar(b, f, t)
    theme_tag(b, f, t, f"{name} · {tag}")


def v2_swipe(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.3)
    top = 430
    hint(b, f, t, W - 92, top - 50, "Spring overshoot ≤ 24 dp before settling")
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2, opacity=0.97)
    gy = caught_pill(b, f, t, top) + 8      # the sheet caught the command bar on its way up
    for i, a in enumerate(APPS[:8]): app_icon2(b, f, t, cell_cx(i), gy + 16 + (i // 4) * (CELL_H + 8), a, label="plain")
    fx, fy = W / 2, top + 330
    b.ell(f, fx, fy, 22, t["text"], opacity=0.25)
    b.path(f, [(fx, fy + 110), (fx, fy + 26)], t["accent"], 3); b.path(f, [(fx - 8, fy + 36), (fx, fy + 24), (fx + 8, fy + 36)], t["accent"], 3)
    note(b, f, t, 16, 196, W - 32, "SWIPE UP on home or on the command bar. The sheet tracks the finger 1:1 and catches the command bar as its top edge passes it, carrying it up; the command bar becomes the filter (query carries over). Fling or > 40 % opens, else springs back. Swipe down / Back / HOME closes and brings the command bar home.", 6)
    haptic(b, f, t, 16, top - 50, "CLOCK_TICK on snap")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · swipe")


def drawer2(b, name, x, y, query=None, scrub=None, tag="drawer", longpress=None):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.4)
    top = 52
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2, opacity=0.97, name="drawer sheet")
    gy = caught_pill(b, f, t, top, q=query, focused=bool(query)) + 8
    GW = W - 44                    # grid width leaves a gutter for the A–Z rail
    cw = (GW - 12) / 4
    clip = b.frame("grid (scrolls)", 0, gy, GW, H - 32 - gy, "#00000000", parent=f, clip=True)
    apps = [a for a in APPS if not query or query.lower() in a.lower()]
    pos = {}
    for i, a in enumerate(apps):
        cx = 12 + cw * (i % 4 + 0.5); tp = 16 + (i // 4) * (CELL_H + 10); pos[a] = (cx, tp)
        if not query and (i == 0 or apps[i - 1][0] != a[0]):
            b.text(clip, a[0], cx - cw / 2 + 4, tp - 15, SUBF, 11, t["accent"])
        fill = app_fill(t, a)
        b.rect(clip, cx - ICON / 2, tp, ICON, ICON, fill, icon_r(t, ICON), shadow=(t["text"], 2, 2))
        b.text(clip, a[0], cx - ICON / 2, tp + ICON * 0.22, SUBF, ICON * 0.42, t["text"] if fill == t["muted"] else "#FFFFFF", w=ICON, align="center")
        lab = fit_label(a, cw - 4)
        if lab: b.text(clip, lab, cx - cw / 2 + 2, tp + ICON + 6, BODY, 11.5, t["text"], w=cw - 4, align="center")
    vis = H - 32 - gy; content = 16 + ((len(apps) - 1) // 4 + 1) * (CELL_H + 10)
    if content > vis:
        b._add({"type": "rectangle", "parent": clip, "x": 0, "y": vis - 40, "width": GW, "height": 40,
                "props": {"fills": [{"type": "linearGradient", "stops": [t["surface"] + "00", t["surface"] + "FF"], "from": [0.5, 0], "to": [0.5, 1]}]}})
    if query and not apps:
        b.text(f, "Nothang matches “" + query + "”", 24, gy + 20, SUBF, 16, t["text"], w=W - 48)
        b.text(f, "Check T9 mode, or ask the web.", 24, gy + 46, BODY, 12, t["dim"], w=W - 48)
        b.rect(f, 24, gy + 76, 172, 36, t["muted"], 18); b.text(f, "Ask the web ↗", 24, gy + 86, BODY, 12.5, t["text"], w=172, align="center")
    elif query:
        tt(b, f, f"Filtering {len(apps)} apps by name · Enter opens the first", 20, H - 52, W - 40, BODY, 11, t["dim"])
    if not query:
        letters = sorted(set(a[0] for a in APPS)); ry = gy + 2; step = min(22, (H - 60 - ry) / len(letters))
        RX = W - 36
        b.rect(f, RX, ry - 6, 28, step * len(letters) + 12, t["muted"], 14, opacity=0.9, name="A–Z rail (gesture-exclusion rect)")
        for i, L in enumerate(letters):
            on = L == scrub
            b.text(f, L, RX, ry + i * step, BODY, 10.5, t["accent"] if on else t["text"], w=28, align="center")
            if on:
                b.rect(f, RX - 52, ry + i * step - 14, 44, 44, t["text"], 22, shadow=(t["accent"], 3, 3))
                b.text(f, L, RX - 52, ry + i * step - 5, SUBF, 22, t["bg"], w=44, align="center")
                haptic(b, f, t, RX - 150, ry + i * step + 44, "CLOCK_TICK")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")
    return t, f, pos, gy


def v2_drag_add(b, name, x, y):
    t, f = base_home(b, name, x, y, "drag", skip=(2,))
    i = 2; b.rect(f, cell_cx(i) - ICON / 2, cell_top(i), ICON, ICON, "none", icon_r(t, ICON), stroke=t["dim"], sw=1.5, opacity=0.7, name="source cell")
    pill(b, f, t, SEARCH_Y4)
    pos = dock2(b, f, t, ["Phone", "Signal", "Camera", "Music"], gap=2)
    lifted(b, f, t, pos[2], DOCK_Y + 40, "Maps")
    hint(b, f, t, W / 2, DOCK_Y - 32, "Drop that thang, and Maps joins the gang")
    haptic(b, f, t, 16, 330, "LONG_PRESS on lift")
    haptic(b, f, t, 16, 360, "CONFIRM on drop (API 30+)")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · drag · add (4 → 5)")


def v2_drag_swap(b, name, x, y):
    t, f = base_home(b, name, x, y, "swap", skip=(2,))
    i = 2; b.rect(f, cell_cx(i) - ICON / 2, cell_top(i), ICON, ICON, "none", icon_r(t, ICON), stroke=t["accent"], sw=2, name="source cell")
    hint(b, f, t, cell_cx(i), cell_top(i) - 30, "Camera lands here")
    pill(b, f, t, SEARCH_Y4)
    pos = dock2(b, f, t, DOCK5, target=3)
    lifted(b, f, t, pos[3] - 6, DOCK_Y + 30, "Maps")
    hint(b, f, t, W / 2, DOCK_Y - 32, "Dock's full · swap with the Camera thang")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · drag · swap (full)")


def v2_drawer_to_home(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    grid = HOME8[:5] + [None, "Google Play Services for AR", "Files"]
    home_grid2(b, f, t, grid)
    i = 5; b.rect(f, cell_cx(i) - ICON / 2 - 4, cell_top(i) - 4, ICON + 8, ICON + 8, "none", 20, stroke=t["accent"], sw=2.5, name="target cell")
    pill(b, f, t, SEARCH_Y4); dock2(b, f, t, DOCK5)
    b.rect(f, 0, H - 120, W, 140, t["surface"], 28, stroke=t["text"], sw=2, opacity=0.6, name="drawer sliding away")
    lifted(b, f, t, cell_cx(i) + 10, cell_top(i) + 22, "Signal")
    hint(b, f, t, W / 2, 400, "Drawer slides away · snaps to nearest free cell")
    haptic(b, f, t, 16, 330, "CONFIRM on drop")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · drawer → home")


def v2_home_full(b, name, x, y):
    t, f = base_home(b, name, x, y, "full")
    pill(b, f, t, SEARCH_Y4); dock2(b, f, t, DOCK5)
    lifted(b, f, t, cell_cx(5) + 8, cell_top(5) + 20, "Signal")
    hint(b, f, t, W / 2, 400, "Home's packed · sprang back")
    haptic(b, f, t, 16, 330, "REJECT (API 30+, else LONG_PRESS)")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · drop rejected")


def v2_dock_longpress(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    pos = dock2(b, f, t, DOCK5)
    b.rect(f, 0, DOCK_Y - 6, pos[1] - 34, 92, t["bg"], opacity=0.55); b.rect(f, pos[1] + 34, DOCK_Y - 6, W - pos[1] - 34, 92, t["bg"], opacity=0.55)
    popup_v2(b, f, t, DOCK_Y + 13 - 4, "actions", "Signal", ["New message", "Note to self", "Calls"], PERMS, 44, DOCK_Y, PX=max(16, pos[1] - 40))
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · long-press dock")


def v2_home_longpress(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8, skip=(1,)); pill(b, f, t, SEARCH_Y4); dock2(b, f, t, DOCK5)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    app_icon2(b, f, t, cell_cx(1), cell_top(1), "Gmail")
    PX = cell_cx(1) - 36
    popup_v2(b, f, t, cell_top(1) - 4, "actions", "Gmail", ["Compose", "Search mail", "Inbox"], PERMS, 44, H - 20, PX=PX)
    haptic(b, f, t, 16, cell_top(1) + 96, "LONG_PRESS")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · long-press home")


def v2_settings(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.rect(f, 12, 120, W - 24, 560, t["surface"], 24, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.text(f, "Home Shebang", 32, 140, SUBF, 20, t["text"])
    rows = [("Dock icons per row", "v5"), ("Dock rows", "v1"), ("Haptics", "on"), ("Swipe up for the app gang", "on"), ("Default home app", "btn")]
    yy = 186
    for lab, kind in rows:
        tt(b, f, lab, 32, yy + 12, 200, SUBF, 15, t["text"])
        if kind == "seg":
            b.rect(f, W - 32 - 120, yy + 6, 120, 32, t["muted"], 16)
            b.rect(f, W - 32 - 58, yy + 8, 56, 28, t["text"], 14)
            b.text(f, "4", W - 32 - 120, yy + 13, SUBF, 15, t["text"], w=60, align="center")
            b.text(f, "5", W - 32 - 58, yy + 13, SUBF, 15, t["bg"], w=56, align="center")
        elif kind == "on": toggle(b, f, t, W - 32 - 36, yy + 12, True)
        elif kind.startswith("v"):
            b.rect(f, W - 32 - 64, yy + 6, 64, 32, t["muted"], 16)
            b.text(f, kind[1:] + "  ›", W - 32 - 64, yy + 13, SUBF, 15, t["text"], w=64, align="center")
        else:
            b.rect(f, W - 32 - 110, yy + 6, 110, 32, t["accent"], 16)
            b.text(f, "Crown Tang", W - 32 - 110, yy + 13, BODY, 12.5, t["bg"], w=110, align="center")
        if lab == "Default home app": b.text(f, "Opens the system Home role dialog (RoleManager, API 29+). App shortcuts appear once Tang is the default home.", 32, yy + 44, BODY, 10.5, t["dim"], w=W - 64)
        if lab == "Haptics": b.text(f, "Follows Android's touch-feedback switch too.", 32, yy + 36, BODY, 10.5, t["dim"], w=W - 64)
        yy += 64 if lab not in ("Default home app",) else 100
    b.text(f, "Reach it from long-press on empty home space.", 32, 640, BODY, 11, t["dim"], w=W - 64)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · settings")


def v2_home_search(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_grid2(b, f, t, HOME8)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.35, name="dim home")
    rows = [("Signal", "app · 42 opens"), ("Signal › New message", "shortcut"), ("Sigrid Okafor", "contact"), ("Settings", "signal strength"), ("“sig” on the web", "search")]
    results_v2(b, f, t, rows, None if False else 0, 44, SEARCH_Y4 - 12)
    pill(b, f, t, SEARCH_Y4, q="sig")
    hint(b, f, t, W / 2, 180, "Home search = today's ranked results")
    hint(b, f, t, W / 2, 210, "Dock slides away while typing")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · home search")


def v2_home_search_t9(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.35, name="dim home")
    rows = [("Signal", "T9 7446"), ("Shazam", "T9 742"), ("Philips Hue", "T9 744"), ("Phone", "T9 7466")]
    kb_top = H - 270
    results_v2(b, f, t, rows, 0, 44, kb_top - 64 - 12)
    b.rect(f, 0, kb_top - 76, W, 76, t["bg"], 0, name="search strip")
    pill(b, f, t, kb_top - 64, q="744", kb="ABC")
    b.rect(f, 0, kb_top, W, H - kb_top, t["muted"], 0, name="IME (phone keypad)")
    keys = ["1", "2 ABC", "3 DEF", "4 GHI", "5 JKL", "6 MNO", "7 PQRS", "8 TUV", "9 WXYZ", "*", "0 +", "⌫"]
    kw, kh = (W - 32) / 3, 58
    for i, k_ in enumerate(keys):
        kx, ky = 16 + (i % 3) * kw, kb_top + 12 + (i // 3) * (kh + 6)
        b.rect(f, kx + 3, ky, kw - 6, kh, t["surface"], 12)
        b.text(f, k_, kx + 3, ky + 18, SUBF, 17, t["text"], w=kw - 6, align="center")
    theme_tag(b, f, t, f"{name} · T9 keypad (toggle shows ABC)")


def v2_spec(b, x, y):
    f = b.frame("Phase 4 spec", x, y, 412, 892 * 2 + 88, P["paper"])
    b.text(f, "Phase 4 — Pixel shell (reviewed)", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("Labels", "Grid labels (home, drawer, folder card): full app name if it fits the cell; otherwise its first word; otherwise no label — never an ellipsis. Popup rows and titles may ellipsize."),
        ("Columns", "Home settings → Grid columns: 4 … Fit. Fit = floor((width − 24) / (24 dp icon + 6 dp gap)), ≈ 12 on a 412 dp phone, more in landscape / tablets. Applies to the drawer and home grid; the dock has its own controls (3 … Fit per row, 1–3 rows). Icon size = cell − gap, clamped 24–60 dp."),
        ("Dense grids", "Labels are decided per app (full → first word → none) while cells are ≥ 40 dp; below that (≈ 10+ columns) all labels hide. The whole cell is the hit target, and press-and-hold shows a preview bubble (icon + full name) above the finger; sliding moves between apps, lifting opens."),
        ("Home", "Wordmark area (static until the widget host), one page (no dots) whose rows = floor((dock top − wordmark bottom) / cell); home is full when those rows are, dock, and the command bar at the very bottom (below the dock). Labels sit on a small surface chip so they read on any wallpaper."),
        ("Dock", "Own density settings, independent of grid columns: icons per row 3 … Fit (default 5) and rows 1–3 (default 1). No labels and no background: icons sit on the wallpaper with their hard shadow. Icon size = clamp(slot − 8, 24, 56) dp. Sits directly above the command bar; slides away while typing so results grow straight up from the command bar."),
        ("Search: home vs drawer", "Home command bar works exactly as today: ranked results card growing up from the command bar (reasons, shortcuts, web, T9, usage). Drawer command bar only filters the grid by app name (T9 too); Enter opens the first match."),
        ("Drawer", "Sheet with spring physics. Same command bar component as home (T9 toggle too), but filter-only. Alphabetical grid following Grid columns with a section letter at each first app. A–Z rail in its own 28 dp gutter, gesture-exclusion rect so Back doesn't steal it. Smooth bottom fade."),
        ("Gestures", "Drawer swipe starts only above WindowInsets mandatory/system gesture insets. Swipe down, Back or a new HOME intent closes the drawer and any popup."),
        ("Long-press → drag", "One state machine: after ViewConfiguration.getLongPressTimeout() the popup opens (LONG_PRESS haptic). Moving past the scaled touch slop closes it and lifts the icon into a drag."),
        ("Drop rules", "Dock with room: a gap opens, CONFIRM on drop. Full dock: the slot under the finger highlights and swaps; the displaced app goes to the drag source cell (or nearest free home cell). Home: snap to the nearest free cell. Home full or dropped outside: REJECT, spring back."),
        ("Popup", "Same popup (icon tabs, overflow rules) on home, dock and drawer icons; above the anchor, else below. Visual rows are 40 dp, hit areas 48 dp. Icon buttons carry contentDescription. Uninstall is hidden for system apps and goes through ACTION_DELETE's own confirm. Hide = hide from Tang search."),
        ("Shortcuts", "LauncherApps.getShortcuts only when hasShortcutHostPermission() (Tang is default home); otherwise the list shows only Open. Drag a shortcut to pin it to home."),
        ("Haptics", "performHapticFeedback on the GPUI view. CLOCK_TICK: rail letter, drawer snap. LONG_PRESS: popup / lift. CONFIRM / REJECT on API 30+, falling back to VIRTUAL_KEY / LONG_PRESS. Respects the system setting."),
        ("Motion", "Spring stiffness ≈ 400, damping ratio ≈ 0.8, seeded with the release velocity. Fling threshold from ViewConfiguration scaled fling velocity. Animator duration scale 0 → no animation."),
        ("Default home", "RoleManager.ROLE_HOME request in settings. Crash-loop guard falls back to a plain app list."),
        ("Exit", "Use Tang as the only launcher for a week without reverting."),
    ]
    yy = 74
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14
    return f


# ---------- density row ----------
EXTRA_APPS = ["Aegis", "AntennaPod", "Aurora Store", "Barcode Scanner", "Bluesky", "Breezy Weather", "Bus Times", "Catima", "Collabora", "DAVx⁵",
              "Delta Chat", "Element", "Etar", "F-Droid", "Feeder", "FairEmail", "Fennec", "Fossify Gallery", "Geometric Weather", "Grocy", "Home Assistant",
              "ICSx⁵", "Immich", "Jitsi", "K-9 Mail", "KDE Connect", "Kiwix", "LibreTube", "Librera", "Markor", "Material Files", "Mull", "Mumla", "NewPipe",
              "Nextcloud", "Notesnook", "Obtainium", "OctoDroid", "Organic Maps", "OsmAnd", "Proton Mail", "Proton VPN", "Quotes", "Rethink DNS", "Runner Up",
              "Seal", "Simple Calendar", "Simplex", "Syncthing", "Tasks.org", "Termux", "Thunderbird", "Tusky", "Unit Converter", "Untracker", "VLC", "Wikipedia",
              "WireGuard", "Xodo", "Zoho Mail"]
ALL_APPS = sorted(set(APPS + EXTRA_APPS), key=str.lower)


def dense_drawer(b, name, x, y, cols, preview=None, tag=None):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.4)
    top = 52
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2, opacity=0.97)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    pill(b, f, t, top + 22)
    gy = top + 22 + 52 + 16
    GAPX = 6 if cols > 6 else 10
    cw = (W - 24) / cols
    icon = max(24, min(56, cw - GAPX))
    show_labels = cw >= 40
    ch = icon + (24 if show_labels else 0) + (GAPX + 4)
    rows = int((H - 40 - gy) // ch)
    apps = ALL_APPS[: rows * cols]
    clip = b.frame("grid", 0, gy, W, H - 32 - gy, "#00000000", parent=f, clip=True)
    pv = None
    for i, a in enumerate(apps):
        cx = 12 + cw * (i % cols + 0.5); tp = (i // cols) * ch
        fill = app_fill(t, a)
        b.rect(clip, cx - icon / 2, tp, icon, icon, fill, icon * 0.3, shadow=(t["text"], 1.5 if icon < 36 else 2, 1.5 if icon < 36 else 2))
        b.text(clip, a[0], cx - icon / 2, tp + icon * 0.2, SUBF, icon * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=icon, align="center")
        if show_labels:
            lab = fit_label(a, cw - 4)
            if lab: b.text(clip, lab, cx - cw / 2 + 2, tp + icon + 5, BODY, 11.5, t["text"], w=cw - 4, align="center")
        if preview is not None and i == preview: pv = (cx, gy + tp, a, icon)
    if pv:
        cx, ty, a, icon = pv
        b.rect(f, cx - icon / 2 - 3, ty - 3, icon + 6, icon + 6, "none", icon * 0.35, stroke=t["accent"], sw=2.5)
        bw = max(120, len(a) * 8.6 + 76); bx = min(max(12, cx - bw / 2), W - 12 - bw); by = ty - 76
        b.rect(f, bx, by, bw, 62, t["text"], 31, shadow=(t["accent"], 4, 4), name="preview bubble")
        b.rect(f, bx + 10, by + 10, 42, 42, app_fill(t, a), 13)
        b.text(f, a[0], bx + 10, by + 18, SUBF, 20, t["bg"], w=42, align="center")
        b.text(f, a, bx + 62, by + 21, SUBF, 15, t["bg"], w=bw - 72)
        b.path(f, [(cx - 8, by + 61), (cx, by + 70), (cx + 8, by + 61)], None, 0, fill=t["text"], closed=True)
        b.ell(f, cx + 6, ty + icon + 8, 16, t["text"], opacity=0.25)
        haptic(b, f, t, 16, H - 66, "CLOCK_TICK as the finger crosses each app")
    if show_labels and cols > 4: hint(b, f, t, W / 2, 60, "Labels per app: full name → first word → none (no ellipsis), so some cells show none")
    if not show_labels: hint(b, f, t, W / 2, 60, "Cells under 40 dp: all labels hidden; press and hold to preview")
    gbar(b, f, t)
    theme_tag(b, f, t, f"{name} · {tag or str(cols) + ' columns'}")


def density_settings(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.rect(f, 12, 150, W - 24, 430, t["surface"], 24, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.text(f, "Home Shebang", 32, 170, SUBF, 20, t["text"])
    b.text(f, "Columns", 32, 220, SUBF, 15, t["text"]); b.text(f, "7", W - 60, 220, SUBF, 15, t["accent"], w=28, align="center")
    tx0, tx1, ty = 40, W - 40, 262
    b.rect(f, tx0, ty - 3, tx1 - tx0, 6, t["muted"], 3)
    stops = list(range(4, 13)); pos = lambda c: tx0 + (c - 4) / 8 * (tx1 - tx0)
    b.rect(f, tx0, ty - 3, pos(7) - tx0, 6, t["accent"], 3)
    for c in stops: b.ell(f, pos(c), ty, 2.5, t["text"] if c <= 7 else t["dim"])
    b.ell(f, pos(7), ty, 11, t["text"], shadow=(t["accent"], 2, 2))
    b.text(f, "4", tx0 - 6, ty + 14, BODY, 11, t["dim"], w=12, align="center")
    b.text(f, "Fit (12)", tx1 - 40, ty + 14, BODY, 11, t["dim"], w=60, align="center")
    b.rect(f, 40, ty + 30, 6, 0.1, "none")
    b.text(f, "Labels, per app: full name → first word → hidden.\nBelow 40 dp cells (about 10+ columns) all labels\nhide. Press and hold any icon to preview its name.", 32, ty + 44, BODY, 11, t["dim"], w=W - 64)
    # live preview strip
    b.text(f, "SNEAK PEEK", 32, 372, BODY, 10, t["dim"], ls=2)
    cw = (W - 64) / 7; icon = cw - 6
    for i, a in enumerate(APPS[:14]):
        cx = 32 + cw * (i % 7 + 0.5); tp = 392 + (i // 7) * (icon + 10)
        b.rect(f, cx - icon / 2, tp, icon, icon, app_fill(t, a), icon * 0.3, shadow=(t["text"], 2, 2))
        b.text(f, a[0], cx - icon / 2, tp + icon * 0.2, SUBF, icon * 0.46, "#FFFFFF" if app_fill(t, a) != t["muted"] else t["text"], w=icon, align="center")
    b.text(f, "Applies to the drawer and home grid. The dock stays at 4–5.", 32, 530, BODY, 11, t["dim"], w=W - 64)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · columns setting")

# ---------- desktop (home) density ----------
HOME_PINNED = ["Calendar", "Gmail", "Maps", "Keep Notes", "Weather", "Bitwarden", "Google Play Services for AR", "Files",
               "Signal", "Molly", "Spotify", "Reddit", "Discord", "Drive", "Photos", "Clock", "Contacts", "Notes",
               "Tasks", "YouTube Music", "Firefox", "Authenticator", "Messages", "Settings", "Calculator", "Gallery",
               "Chrome", "Claude", "Music", "Phone", "Vanadium", "Camera"]


def desktop_dense(b, name, x, y, cols, preview=None, tag=None, dock_count=5, dock_rows=1):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    top, bottom = 214, dock_geom(dock_count, dock_rows)[3] - 14
    GAPX = 6 if cols > 6 else 10
    cw = (W - 24) / cols
    icon = max(24, min(56, cw - GAPX))
    labels = cw >= 40
    ch = icon + (26 if labels else 0) + GAPX + 4
    rows = int((bottom - top) // ch)
    rows_used = max(2, rows - (1 if cols <= 5 else 0))  # leave wallpaper showing at low density
    n = min(len(HOME_PINNED), rows_used * cols)       # distinct pinned apps only
    apps = HOME_PINNED[:n]
    used = (n - 1) // cols + 1
    y0 = bottom - used * ch   # grid hugs the dock, like Pixel
    pv = None
    for i, a in enumerate(apps):
        cx = 12 + cw * (i % cols + 0.5); tp = y0 + (i // cols) * ch
        fill = app_fill(t, a)
        sh = 1.5 if icon < 36 else 2
        b.rect(f, cx - icon / 2, tp, icon, icon, fill, icon * 0.3, shadow=(t["text"], sh, sh))
        b.text(f, a[0], cx - icon / 2, tp + icon * 0.2, SUBF, icon * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=icon, align="center")
        if labels: label_chip(b, f, t, cx, tp + icon + 6, a, avail=cw - 4)
        if preview is not None and i == preview: pv = (cx, tp, a, icon)
    dock_n(b, f, t, dock_count, dock_rows)
    pill(b, f, t, SEARCH_Y4)
    if pv:
        cx, ty, a, icon = pv
        b.rect(f, 0, 0, W, H, t["bg"], opacity=0.25, name="soft dim")
        b.rect(f, cx - icon / 2 - 3, ty - 3, icon + 6, icon + 6, "none", icon * 0.35, stroke=t["accent"], sw=2.5)
        bw = max(120, len(a) * 8.6 + 76); bx = min(max(12, cx - bw / 2), W - 12 - bw); by = ty - 76
        b.rect(f, bx, by, bw, 62, t["text"], 31, shadow=(t["accent"], 4, 4), name="preview bubble")
        b.rect(f, bx + 10, by + 10, 42, 42, app_fill(t, a), 13)
        b.text(f, a[0], bx + 10, by + 18, SUBF, 20, "#FFFFFF" if app_fill(t, a) != t["muted"] else t["text"], w=42, align="center")
        b.text(f, a, bx + 62, by + 21, SUBF, 15, t["bg"], w=bw - 72)
        b.path(f, [(cx - 8, by + 61), (cx, by + 70), (cx + 8, by + 61)], None, 0, fill=t["text"], closed=True)
        b.ell(f, cx + 6, ty + icon + 8, 16, t["text"], opacity=0.25)
    gbar(b, f, t)
    dk = f"dock {dock_count}" + (f"×{dock_rows}" if dock_rows > 1 else "")
    theme_tag(b, f, t, f"{name} · {tag or str(cols) + ' cols · ' + dk}")


def desktop_full_note(b, x, y):
    f = b.frame("Desktop density notes", x, y, 412, 892, P["paper"])
    b.text(f, "Desktop at higher density", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("Two settings", "Grid columns (4 … Fit) drives the desktop and the drawer. Dock icons (3 … Fit) is independent: the dock's icon size comes from its own count, clamp(slot − 8, 24, 56) dp, never labelled."),
        ("Dock rows", "1–3 rows (segmented control). Rows stack upward from the command bar; the home grid ends above the top dock row. Each row holds 'Dock icons' apps. A thin divider marks the dock, since it has no background and can match the grid's density."),
        ("Dock count down", "Lowering the dock count moves the rightmost dock apps to the first free home cells, never deletes them. Raising it adds empty slots to drop into."),
        ("Grid", "Grows up from the dock (Pixel-style), leaving the wallpaper and wordmark clear above. Higher density fits more apps in less height; 32 pinned apps take 3 rows at 12 columns. Rows are capped by the space between the wordmark and the dock."),
        ("Labels", "Per app on a surface chip: full name → first word → none. All hidden below 40 dp cells (≈ 10+ columns)."),
        ("Reflow", "Changing columns reflows pinned apps in reading order; nothing is dropped. Apps that no longer fit stay in the drawer and are unpinned only if the user confirms."),
        ("Dense taps", "Whole cell is the hit target. Press and hold shows the preview bubble; sliding moves between apps with CLOCK_TICK; lift opens. Long-press past the timeout still opens the popup menu."),
        ("Drag", "Drop targets shrink with the cells; a drop snaps to the nearest free cell, same rules as Phase 4."),
    ]
    yy = 74
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

DOCK_ALL = ["Phone", "Signal", "Vanadium", "Camera", "Music", "Messages", "Maps", "Spotify", "Files", "Clock", "Notes", "Photos"]


DOCK_ALL = DOCK_ALL + ["Gmail", "Drive", "Weather", "Reddit", "Discord", "Molly", "Tasks", "Calendar", "Contacts", "Gallery", "Firefox", "Claude",
                       "Chrome", "Settings", "Calculator", "Bitwarden", "YouTube Music", "Authenticator", "Keep Notes", "Google Play Services for AR"]


def dock_geom(count, rows=1):
    step = (W - 24) / count
    icon = max(24, min(56, step - 8))
    row_h = icon + 12
    top = SEARCH_Y4 - 12 - rows * row_h
    return step, icon, row_h, top


def dock_n(b, f, t, count, rows=1, style="letter"):
    """Dock with its own density: N icons per row × R rows, icon = clamp(slot − 8, 24, 56). Rows stack up from the command bar."""
    step, icon, row_h, top = dock_geom(count, rows)
    b.rect(f, 40, top - 8, W - 80, 2, t["text"], 1, opacity=0.35, name="dock divider")
    for i, a in enumerate(DOCK_ALL[:count * rows]):
        cx = 12 + step * (i % count + 0.5); yc = top + (i // count) * row_h + row_h / 2
        if style == "tinted":
            tinted_icon(b, f, t, cx, yc - icon / 2, icon, a); continue
        fill = app_fill(t, a); sh = 1.5 if icon < 36 else 2
        b.rect(f, cx - icon / 2, yc - icon / 2, icon, icon, fill, icon * 0.3, shadow=(t["text"], sh, sh))
        b.text(f, a[0], cx - icon / 2, yc - icon / 2 + icon * 0.2, SUBF, icon * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=icon, align="center")


def two_sliders(b, name, x, y, grid_c, dock_c, dock_r=1):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.rect(f, 12, 120, W - 24, 600, t["surface"], 24, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.text(f, "Home Shebang", 32, 140, SUBF, 20, t["text"])
    def slider(y0, label, lo, val, hint_):
        b.text(f, label, 32, y0, SUBF, 15, t["text"]); b.text(f, str(val), W - 64, y0, SUBF, 15, t["accent"], w=32, align="center")
        tx0, tx1, ty = 40, W - 40, y0 + 40
        pos = lambda c: tx0 + (c - lo) / (12 - lo) * (tx1 - tx0)
        b.rect(f, tx0, ty - 3, tx1 - tx0, 6, t["muted"], 3); b.rect(f, tx0, ty - 3, pos(val) - tx0, 6, t["accent"], 3)
        for c in range(lo, 13): b.ell(f, pos(c), ty, 2.5, t["text"] if c <= val else t["dim"])
        b.ell(f, pos(val), ty, 11, t["text"], shadow=(t["accent"], 2, 2))
        b.text(f, str(lo), tx0 - 6, ty + 14, BODY, 11, t["dim"], w=12, align="center")
        b.text(f, "Fit (12)", tx1 - 40, ty + 14, BODY, 11, t["dim"], w=60, align="center")
        b.text(f, hint_, 32, ty + 34, BODY, 10.5, t["dim"], w=W - 64)
    slider(190, "Grid columns", 4, grid_c, "Desktop and app drawer. Labels per app: full name → first word → hidden.")
    slider(300, "Dock icons per row", 3, dock_c, "Independent of the grid. Fewer slots move extra dock apps to home.")
    yr = 412
    b.text(f, "Dock rows", 32, yr + 6, SUBF, 15, t["text"])
    b.rect(f, W - 32 - 150, yr, 150, 32, t["muted"], 16)
    for k in range(3):
        if k + 1 == dock_r: b.rect(f, W - 32 - 150 + 2 + k * 49.3, yr + 2, 48, 28, t["text"], 14)
        b.text(f, str(k + 1), W - 32 - 150 + k * 49.3, yr + 7, SUBF, 15, t["bg"] if k + 1 == dock_r else t["text"], w=50, align="center")
    # live preview: mini home
    b.text(f, "SNEAK PEEK", 32, 458, BODY, 10, t["dim"], ls=2)
    px0, pw = 32, W - 64
    cw = pw / grid_c; ic = max(10, cw - 4)
    ic = min(ic, 26)
    for i in range(grid_c * 2):
        cx = px0 + cw * (i % grid_c + 0.5); tp = 478 + (i // grid_c) * (ic + 6)
        a = HOME_PINNED[i % len(HOME_PINNED)]
        b.rect(f, cx - ic / 2, tp, ic, ic, app_fill(t, a), icon_r(t, ic))
    step = pw / dock_c; di = max(10, min(30, step - 6))
    for i in range(dock_c * dock_r):
        cx = px0 + step * (i % dock_c + 0.5); a = DOCK_ALL[i]
        b.rect(f, cx - di / 2, 646 - (dock_r - i // dock_c) * (di + 6), di, di, app_fill(t, a), di * 0.3, shadow=(t["text"], 1.5, 1.5))
    b.rect(f, px0, 652, pw, 26, t["text"], 13)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · grid {grid_c} · dock {dock_c}×{dock_r}")

# ================= Folders =================
SOCIAL = ["Signal", "Molly", "Discord", "Reddit", "Messages", "Gmail"]
GOOGLE = ["Google Play Services for AR", "Drive", "Photos", "Keep Notes", "Calendar", "Maps", "YouTube Music", "Gmail",
          "Chrome", "Clock", "Contacts", "Files", "Gallery", "Calculator", "Weather", "Tasks", "Notes", "Phone", "Music", "Camera"]


def folder_tile(b, f, t, cx, top, size, name, apps, label=True, avail=None, ring=False):
    b.rect(f, cx - size / 2, top, size, size, t["surface"], icon_r(t, size), stroke=t["text"], sw=1.5 if size >= 36 else 1,
           shadow=(t["text"], 2 if size >= 36 else 1.5, 2 if size >= 36 else 1.5), name=f"folder {name}")
    if size >= 40:   # 2×2 preview of the first four apps
        m = size * 0.12; g = size * 0.06; mini = (size - 2 * m - g) / 2
        for i, a in enumerate(apps[:4]):
            x0 = cx - size / 2 + m + (i % 2) * (mini + g); y0 = top + m + (i // 2) * (mini + g)
            b.rect(f, x0, y0, mini, mini, app_fill(t, a), icon_r(t, mini))
            b.text(f, a[0], x0, y0 + mini * 0.12, SUBF, mini * 0.6, t["text"] if app_fill(t, a) == t["muted"] else t["bg"], w=mini, align="center")
    else:            # too small for a preview: initial + count badge
        b.text(f, name[0], cx - size / 2, top + size * 0.2, SUBF, size * 0.46, t["text"], w=size, align="center")
        bd = max(12, size * 0.45)
        b.rect(f, cx + size / 2 - bd * 0.7, top - bd * 0.3, bd, bd, t["accent"], bd / 2)
        b.text(f, str(len(apps)), cx + size / 2 - bd * 0.7, top - bd * 0.3 + bd * 0.12, BODY, bd * 0.6, t["bg"], w=bd, align="center")
    if ring: b.rect(f, cx - size / 2 - 6, top - 6, size + 12, size + 12, "none", size * 0.35, stroke=t["accent"], sw=2.5)
    if label: label_chip(b, f, t, cx, top + size + 6, name, avail=avail)


def home_with_folders(b, f, t, cols=4, items=None, skip=(), ring_at=None):
    items = items or ["Calendar", ("Social", SOCIAL), "Maps", "Keep Notes", "Weather", ("Google", GOOGLE), "Bitwarden", "Files"]
    cw = (W - 24) / cols; icon = max(24, min(54, cw - (6 if cols > 6 else 10)))
    labels = cw >= 40; ch = icon + (26 if labels else 0) + 12
    rows = (len(items) - 1) // cols + 1
    y0 = DOCK_Y - 14 - rows * ch
    pos = {}
    for i, it in enumerate(items):
        cx = 12 + cw * (i % cols + 0.5); tp = y0 + (i // cols) * ch; pos[i] = (cx, tp, icon)
        if i in skip or it is None: continue
        if isinstance(it, tuple): folder_tile(b, f, t, cx, tp, icon, it[0], it[1], label=labels, avail=cw - 4, ring=(ring_at == i))
        else:
            fill = app_fill(t, it); sh = 1.5 if icon < 36 else 2
            b.rect(f, cx - icon / 2, tp, icon, icon, fill, icon * 0.3, shadow=(t["text"], sh, sh))
            b.text(f, it[0], cx - icon / 2, tp + icon * 0.2, SUBF, icon * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=icon, align="center")
            if ring_at == i: b.rect(f, cx - icon / 2 - 6, tp - 6, icon + 12, icon + 12, "none", icon * 0.35, stroke=t["accent"], sw=2.5)
            if labels: label_chip(b, f, t, cx, tp + icon + 6, it, avail=cw - 4)
    return pos


def dock_with_folder(b, f, t):
    step, icon, row_h, top = dock_geom(5, 1)
    b.rect(f, 40, top - 8, W - 80, 2, t["text"], 1, opacity=0.35)
    items = ["Phone", ("Media", ["Spotify", "YouTube Music", "Music", "Photos"]), "Vanadium", "Camera", "Signal"]
    for i, it in enumerate(items):
        cx = 12 + step * (i + 0.5); tp = top + 6
        if isinstance(it, tuple): folder_tile(b, f, t, cx, tp, icon, it[0], it[1], label=False)
        else:
            fill = app_fill(t, it)
            b.rect(f, cx - icon / 2, tp, icon, icon, fill, icon * 0.3, shadow=(t["text"], 2, 2))
            b.text(f, it[0], cx - icon / 2, tp + icon * 0.2, SUBF, icon * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=icon, align="center")


def folders_home(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_with_folders(b, f, t); dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · folders on home + dock")


def folders_create(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    items = ["Calendar", ("Social", SOCIAL), "Maps", "Keep Notes", "Weather", "Drive", "Bitwarden", "Files"]
    pos = home_with_folders(b, f, t, items=items, skip=(2,), ring_at=5)
    cx, tp, ic = pos[2]; b.rect(f, cx - ic / 2, tp, ic, ic, "none", ic * 0.3, stroke=t["dim"], sw=1.5, opacity=0.7)
    dcx, dtp, _ = pos[5]
    lifted(b, f, t, dcx + 14, dtp + 18, "Maps")
    hint(b, f, t, W / 2, pos[0][1] - 44, "Hold over Drive to make a folder")
    haptic(b, f, t, 16, 300, "CLOCK_TICK when the ring appears")
    dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · create folder")


def folder_open(b, name, x, y, fname, apps, cols=4, tag="open folder", renaming=False):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_with_folders(b, f, t); dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.6, name="scrim")
    CW = W - 40; cx0 = 20
    cw = (CW - 24) / cols; icon = max(24, min(54, cw - 10)); labels = cw >= 40; ch = icon + (26 if labels else 0) + 12
    rows_total = (len(apps) - 1) // cols + 1
    max_rows = 4
    rows_vis = min(rows_total, max_rows)
    head = 58
    CH = head + rows_vis * ch + 16 + (0 if rows_total <= max_rows else 0)
    cy0 = (H - CH) / 2 - 40
    b.rect(f, cx0, cy0, CW, CH, t["surface"], 26, stroke=t["text"], shadow=(t["accent"], 5, 5), name="folder card")
    # title (one line, ellipsis) + rename affordance
    if renaming:
        b.rect(f, cx0 + 16, cy0 + 12, CW - 32, 36, t["muted"], 12, stroke=t["accent"], sw=2)
        b.text(f, fname + "▏", cx0 + 28, cy0 + 19, SUBF, 18, t["text"])
    else:
        tt(b, f, fname, cx0 + 20, cy0 + 18, CW - 40 - 28, SUBF, 19, t["text"])
        px, py = cx0 + CW - 36, cy0 + 20
        b.path(f, [(px + 3, py + 15), (px + 13, py + 5), (px + 16, py + 8), (px + 6, py + 18), (px + 2, py + 19)], t["dim"], 1.6, closed=True)
    clip = b.frame("folder grid (scrolls)", cx0 + 2, cy0 + head, CW - 4, rows_vis * ch + 8, "#00000000", parent=f, clip=True)
    for i, a in enumerate(apps):
        cx = 10 + cw * (i % cols + 0.5); tp = 4 + (i // cols) * ch
        fill = app_fill(t, a)
        b.rect(clip, cx - icon / 2, tp, icon, icon, fill, icon * 0.3, shadow=(t["text"], 2, 2))
        b.text(clip, a[0], cx - icon / 2, tp + icon * 0.2, SUBF, icon * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=icon, align="center")
        if labels:
            lab = fit_label(a, cw - 4)
            if lab: b.text(clip, lab, cx - cw / 2 + 2, tp + icon + 6, BODY, 11.5, t["text"], w=cw - 4, align="center")
    if rows_total > max_rows:
        vis = rows_vis * ch + 8
        b._add({"type": "rectangle", "parent": clip, "x": 0, "y": vis - 36, "width": CW - 4, "height": 36,
                "props": {"fills": [{"type": "linearGradient", "stops": [t["surface"] + "00", t["surface"] + "FF"], "from": [0.5, 0], "to": [0.5, 1]}]}})
        thumb = vis * vis / (rows_total * ch)
        b.rect(clip, CW - 4 - 6, 4, 3, thumb, t["dim"], 1.5, opacity=0.7)
        hint(b, f, t, W / 2, cy0 + CH + 14, f"{len(apps)} apps · scroll for more")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")


def folder_longpress(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    pos = home_with_folders(b, f, t); dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    cx, tp, ic = pos[1]
    folder_tile(b, f, t, cx, tp, ic, "Social", SOCIAL)
    PW, PX = 220, max(16, cx - 40)
    rows = [("open", "Open"), ("pen", "Rename"), ("ungroup", "Ungroup (apps stay)"), ("trash", "Ditch that thang…")]
    PH = 8 + 22 + len(rows) * 36 + 8; PY = tp - 10 - PH
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    nx = cx - 8; b.path(f, [(nx, PY + PH - 2), (nx + 8, PY + PH + 7), (nx + 16, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    tt(b, f, "FOLDER · SOCIAL · 6 APPS", PX + 14, PY + 10, PW - 28, BODY, 10, t["dim"])
    yy = PY + 30
    for kind, lab in rows:
        gx, gy = PX + 14, yy + 8; c = t["text"]
        if kind == "open": ICONS["open"](b, f, gx - 2, gy - 2, c)
        elif kind == "pen": b.path(f, [(gx + 3, gy + 15), (gx + 13, gy + 5), (gx + 16, gy + 8), (gx + 6, gy + 18), (gx + 2, gy + 19)], c, 1.6, closed=True)
        elif kind == "ungroup":
            b.rect(f, gx, gy + 2, 8, 8, "none", 2, stroke=c, sw=1.5); b.rect(f, gx + 11, gy + 2, 8, 8, "none", 2, stroke=c, sw=1.5)
            b.rect(f, gx, gy + 12, 8, 8, "none", 2, stroke=c, sw=1.5); b.rect(f, gx + 11, gy + 12, 8, 8, "none", 2, stroke=c, sw=1.5)
        else: ICONS["trash"](b, f, gx - 2, gy - 2, c)
        tt(b, f, lab, PX + 44, yy + 9, PW - 58, SUBF, 15, t["accent"] if kind == "trash" else t["text"])
        yy += 36
    haptic(b, f, t, 16, tp + ic + 40, "LONG_PRESS")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · long-press folder")


def folder_dense(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    items = HOME_PINNED[:3] + [("Social", SOCIAL)] + HOME_PINNED[3:14] + [("Google", GOOGLE)] + HOME_PINNED[14:30]
    home_with_folders(b, f, t, cols=12, items=items)
    dock_n(b, f, t, 6); pill(b, f, t, SEARCH_Y4)
    hint(b, f, t, W / 2, 400, "Small folders: initial + app count")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · folders at 12 cols")


def folder_search(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    rows = [("Molly", "in Social"), ("Messages", "in Social"), ("Maps", ""), ("Mail · Gmail", "in Social")]
    results_v2(b, f, t, rows, 0, 44, SEARCH_Y4 - 12)
    pill(b, f, t, SEARCH_Y4, q="m")
    hint(b, f, t, W / 2, 200, "Home search finds apps inside folders")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · search into folders")


def folder_spec(b, x, y):
    f = b.frame("Folders spec", x, y, 412, 892, P["paper"])
    b.text(f, "Folders", 24, 26, SUBF, 22, P["navy"], w=364)
    rules = [
        ("Where", "Home grid and dock. Not in the drawer: it stays a flat alphabetical list (searchable, filterable)."),
        ("Create", "Drag an app and hold it over another app for ~300 ms: an accent ring appears (CLOCK_TICK); drop to make a folder named from the apps' shared category, else 'Folder'. Dropping on a folder adds to it."),
        ("Tile", "Surface tile with an outline. ≥ 40 dp: 2×2 preview of the first four apps. Smaller: folder initial + app-count badge. Label uses the app label rule (full → first word → none)."),
        ("Open", "Centred card over a scrim, above the dock. Title on one line (ellipsis allowed for titles) with a rename pencil. 4 columns (follows grid columns, max 6), up to 4 rows visible, then the grid scrolls with a fade and thumb."),
        ("Inside", "Same icon rules as home. Drag an app out of the card to place it on home or the dock; the card closes when the finger leaves it."),
        ("Long-press", "Popup: Open, Rename, Ungroup (apps return to free home cells), Remove folder… (asks first; apps go to the drawer only)."),
        ("Auto-cleanup", "A folder with one app left dissolves into that app."),
        ("Search", "Home search finds apps inside folders, with the reason 'in <folder>'. Drawer filter ignores folders."),
        ("Density", "Grid columns and dock settings apply; folder tiles follow the same icon size."),
    ]
    yy = 74
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= Radial folder (motion-polish 3R) =================
import math as _rf_m
RF_STATUS, RF_SIDE, RF_GAP = 32, 16, 16
RF_SHIFT, RF_SHIFT_DOCK, RF_GRID = 64, 96, 8
_RF_TAU = 2 * _rf_m.pi
def _rf_snap(x):
    s = {1 << a for a in range(12)}; s = sorted(s | {a + c for a in s for c in s if a != c})
    return next(v for v in s if v >= x)
class RFSpec:
    def __init__(s, icon=48):
        s.icon = icon; s.half = icon / 2; s.chord = icon + RF_GAP; s.excl = icon / 2 + 24
        r1 = _rf_snap(s.chord / (2 * _rf_m.sin(_rf_m.pi / 8)))
        r2 = _rf_snap(max(s.chord / (2 * _rf_m.sin(_rf_m.pi / 14)), r1 + s.chord))
        s.rings = [(r, s.cap(r)) for r in (r1, r2)]
    def dmin(s, r): return 2 * _rf_m.asin(min(1, s.chord / (2 * r)))
    def cap(s, r): return int(_RF_TAU // s.dmin(r)) - 1
def _rf_pos(c, r, t): return (c[0] + r * _rf_m.sin(t), c[1] - r * _rf_m.cos(t))
def _rf_ok(p, S, sp, press):
    return S[0] + sp.half <= p[0] <= S[2] - sp.half and S[1] + sp.half <= p[1] <= S[3] - sp.half and _rf_m.dist(p, press) >= sp.excl
def _rf_free(c, r, S, sp, press, step=_rf_m.radians(1)):
    n = int(round(_RF_TAU / step)); ok = [_rf_ok(_rf_pos(c, r, i * step), S, sp, press) for i in range(n)]
    if all(ok): return (0.0, _RF_TAU)
    if not any(ok): return None
    k = ok.index(False); best = (0, 0); run = 0; st = 0
    for j in range(1, n + 1):
        i = (k + j) % n
        if ok[i]:
            if run == 0: st = i
            run += 1
            if run > best[1]: best = (st, run)
        else: run = 0
    return (best[0] * step, (best[1] - 1) * step)
def _rf_full(k, ring):
    if ring == 0 and k == 2: return [1.5 * _rf_m.pi, 0.5 * _rf_m.pi]
    if ring == 0 and k == 3: return [1.5 * _rf_m.pi, 0.0, 0.5 * _rf_m.pi]
    d = _RF_TAU / k; off = -_rf_m.pi / 4 if ring == 0 else d / 2
    return [(off + i * d) % _RF_TAU for i in range(k)]
def _rf_ring(c, ri, n, S, sp, press, arc):
    r, cap = sp.rings[ri]; a = _rf_free(c, r, S, sp, press)
    if a is None: return [], None
    st, span = a; k = min(n, cap)
    if span >= _RF_TAU - 1e-9: return _rf_full(k, ri), "full"
    if not arc: return [], None
    k = min(k, int(span // sp.dmin(r)) + 1)
    used = min(span, (k - 1) * _RF_TAU / cap) if k > 1 else 0
    s0 = st + (span - used) / 2; d = used / (k - 1) if k > 1 else 0
    return [(s0 + i * d) % _RF_TAU for i in range(k)], "arc"
def _rf_place(c, n, S, sp, press, arc):
    slots = []; modes = []; left = n
    for ri in range(len(sp.rings)):
        if left == 0: break
        ang, m = _rf_ring(c, ri, left, S, sp, press, arc)
        if m is None and not arc: return None
        modes.append(m); r = sp.rings[ri][0]
        slots += [(ri, t, _rf_pos(c, r, t)) for t in ang]; left -= len(ang)
    return (slots, modes) if left == 0 else None
def rf_layout(press, n, over_dock=False, icon=48, page=0):
    sp = RFSpec(icon); S = (RF_SIDE, RF_STATUS, W - RF_SIDE, (H - 48) if over_dock else (DOCK_Y - 8))
    cap = RF_SHIFT_DOCK if over_dock else RF_SHIFT
    c0 = (min(max(press[0], S[0] + sp.half), S[2] - sp.half), min(max(press[1], S[1] + sp.half), S[3] - sp.half))
    R = int(cap // RF_GRID); cands = []
    for i in range(-R, R + 1):
        for j in range(-R, R + 1):
            p = (c0[0] + i * RF_GRID, c0[1] + j * RF_GRID)
            if _rf_m.dist(p, c0) <= cap and S[0] + sp.half <= p[0] <= S[2] - sp.half and S[1] + sp.half <= p[1] <= S[3] - sp.half: cands.append(p)
    cands.sort(key=lambda p: _rf_m.dist(p, c0))
    full = sum(c for _, c in sp.rings)
    for k in range(min(n, full), 0, -1):
        for arc in (False, True):
            for c in cands:
                res = _rf_place(c, k, S, sp, press, arc)
                if res:
                    m = min(k, n - page * k)
                    slots, modes = _rf_place(c, m, S, sp, press, arc) if m != k else res
                    return dict(c=c, shift=_rf_m.dist(c, c0), slots=slots, modes=modes, cap=k, pages=-(-n // k), sp=sp)
    raise RuntimeError("radial: nothing fits")

RF_APPS = SOCIAL + ["Maps", "Photos", "Camera", "Clock", "Weather", "Files", "Drive", "Keep Notes", "Calendar", "Spotify", "Firefox",
                    "Claude", "Contacts", "Phone", "Gallery", "Music"]

def rf_icon(b, f, t, cx, cy, name, size=48, alpha=None, label=True):
    fill = app_fill(t, name)
    b.rect(f, cx - size / 2, cy - size / 2, size, size, fill, size * 0.3, shadow=(t["text"], 2, 2), opacity=alpha)
    b.text(f, name[0], cx - size / 2, cy - size / 2 + size * 0.2, SUBF, size * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=size, align="center")
    if label and (alpha is None or alpha > 0.6):
        lab = fit_label(name, 60)
        if lab: b.text(f, lab, cx - 32, cy + size / 2 + 4, BODY, 10, t["text"], w=64, align="center")

def rf_scene(b, name, x, y, press, apps, fname, tag, over_dock=False, p=1.0, page=0, tether=True, note_=None):
    """Home + scrim + radial folder at open progress p (1 = settled)."""
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    home_with_folders(b, f, t); dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    L = rf_layout(press, len(apps), over_dock=over_dock, page=page)
    c = L["c"]
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55 * min(1, p * 1.6), name="scrim")
    if tether and L["shift"] >= 32 and p > 0.3:
        b.path(f, [press, c], t["accent"], 2, opacity=0.7)
    b.rect(f, press[0] - 5, press[1] - 5, 10, 10, t["accent"], 5, name="press point")
    # centre: the folder face puffs and the name chip sits on it
    face = 56
    b.path(f, rb_wave(c[0] + 3, c[1] + 3, face / 2 + 4, 360 * p), None, 0, fill=t["text"], closed=True)
    b.path(f, rb_wave(c[0], c[1], face / 2 + 4, 360 * p), None, 0, fill=t["surface"], closed=True)
    tt(b, f, fname.upper(), c[0] - 48, c[1] - 7, 96, SUBF, 11, t["text"])
    base = page * L["cap"]
    for i, (ri, th, pt) in enumerate(L["slots"]):
        # stagger by angular order within each ring (24 ms, cap 8); LAUNCH overshoot ~14%
        delay = min(i if ri == 0 else i - sum(1 for s in L["slots"] if s[0] == 0), 8) * 0.07 + 0.08 * ri
        q = max(0.0, min(1.0, (p - delay) / max(0.01, 1 - delay)))
        ov = 1 + 0.14 * _rf_m.sin(_rf_m.pi * q) if 0 < q < 1 else 1
        px_ = c[0] + (pt[0] - c[0]) * q * ov; py_ = c[1] + (pt[1] - c[1]) * q * ov
        if q <= 0: continue
        rf_icon(b, f, t, px_, py_, apps[base + i], size=48 * (0.5 + 0.5 * q), alpha=None if q >= 1 else 0.3 + 0.7 * q, label=q >= 1)
    if L["pages"] > 1 and p >= 1:
        for k in range(L["pages"]):
            b.rect(f, W / 2 - L["pages"] * 8 + k * 16 + 4, DOCK_Y - 2, 8, 8, t["text"] if k == page else t["dim"], 4)
        hint(b, f, t, W / 2, DOCK_Y - 36, "Swipe for the rest of the gang")
    if note_: note(b, f, t, 16, 120, W - 32, note_, 2)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")
    return L

def rf_spec(b, x, y):
    f = b.frame("Radial folder spec", x, y, 412, 892, P["paper"])
    b.text(f, "Radial folder (3R)", 24, 26, SUBF, 22, P["navy"], w=364)
    rules = [
        ("Centre", "The press point, not the icon centre. The folder face puffs there and wears the folder name chip."),
        ("Rings", "Inner ring r 96 (≤ 8 apps), outer r 160 (≤ 13) for 48 dp icons; 128/256 at 64 dp. Slots ≥ 64 dp apart (icon + 16). Reading order: inner ring clockwise from 10:30, then outer."),
        ("1–3 apps", "2 = side by side, 3 = left / top / right. Never a slot under the finger: nothing within icon/2 + 24 dp of the press."),
        ("Edges", "Safe area = side insets 16, status bar, and the dock band (unless the folder is in the dock). First slide the centre up to 64 dp (96 from the dock) to keep full circles; if that isn't enough, rings become arcs facing away from the edge. A tether shows when the centre moved ≥ 32 dp."),
        ("Pages", "Page capacity = what fits here. More apps → pages with dots and a swipe; the hint says 'Swipe for the rest of the gang'."),
        ("Open", "Scrim FADE. Apps bloom from the face along their radius on LAUNCH (≈14% overshoot), staggered 24 ms by angle within each ring (cap 8), outer ring after inner. The face ripples (wavy edge)."),
        ("Close", "Reverse on CLOSE back into the folder icon; icons fade + shrink over the last 30%; the folder icon catches them with one SETTLE bounce + CLOCK_TICK. Back, scrim tap, HOME, launch, drag-out and Paused all use the same path."),
        ("Inside", "Tap launches. Drag an app out past the ring to place it on home/dock. Rename from the name chip; the layout re-runs above the keyboard."),
        ("A11y", "TalkBack order = reading order. Reduce motion: rings fade in place (FADE), no flight — shortened, never cut. RTL mirrors the angles."),
    ]
    yy = 74
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= Phase 5: workspaces & themes =================
WS = ["Work", "Home", "Play"]
WS_APPS = {
    "Work": ["Gmail", "Calendar", "Drive", "Tasks", "Keep Notes", "Files", "Bitwarden", "Authenticator"],
    "Home": ["Signal", "Molly", "Maps", "Weather", "Photos", "Camera", "Clock", "Contacts"],
    "Play": ["Spotify", "YouTube Music", "Reddit", "Discord", "Gallery", "Music", "Firefox", "Claude"],
}


def ws_chips(b, f, t, y, sel, offset=0):
    widths = [len(w) * 9.5 + 28 for w in WS]; total = sum(widths) + 8 * (len(WS) - 1)
    x = (W - total) / 2 + offset
    b.rect(f, x - 6, y - 4, total + 12, 36, t["surface"], 18, opacity=0.9)
    for i, w in enumerate(WS):
        if i == sel: b.rect(f, x, y, widths[i], 28, t["text"], 14)
        b.text(f, w, x, y + 5, SUBF, 14, t["bg"] if i == sel else t["text"], w=widths[i], align="center")
        x += widths[i] + 8


# ---------------- Home pages: each workspace is a page set ----------------
# Pixel-style pages swiped sideways inside the current workspace (workspaces switch only
# through the workspace bar). Kinds: grid (any number), Feed and Recordings (special,
# pre-made, any slot, repeatable). Dots sit above the dock; special pages show a glyph dot.
DOTS_Y = DOCK_Y - 20


def page_dot(b, f, t, x, y, kind, cur):
    """One dot. Grid: 6 dp dot, current = 16 dp pill. Feed: feed glyph. Recordings: waveform.
    Current special page: glyph in `text` with a 2 dp underline; others in `dim`."""
    col = t["text"] if cur else t["dim"]
    if kind == "grid":
        w = 16 if cur else 6
        b.rect(f, x, y - 3, w, 6, col, 3)
        return w
    if kind == "feed":     # feed glyph: dot + two arcs
        b.ell(f, x + 2, y + 3, 1.6, col)
        b.path(f, [(x, y - 1), (x + 2.6, y - 0.6), (x + 4.4, y + 1.2), (x + 4.8, y + 4)], col, 1.4)
        b.path(f, [(x, y - 4), (x + 4.2, y - 3.4), (x + 7.2, y - 0.4), (x + 8, y + 4)], col, 1.4)
    else:                  # recordings: three waveform bars
        for i, hh in enumerate((4, 9, 6)): b.rect(f, x + i * 3, y - hh / 2, 2, hh, col, 1)
    if cur: b.rect(f, x - 1, y + 7, 10, 2, col, 1)
    return 8


def page_dots(b, f, t, kinds, cur, y=None, backdrop=False):
    y = DOTS_Y if y is None else y
    gap = 10
    widths = [16 if (k == "grid" and i == cur) else (6 if k == "grid" else 8) for i, k in enumerate(kinds)]
    total = sum(widths) + gap * (len(kinds) - 1)
    x = W / 2 - total / 2
    if backdrop: b.rect(f, x - 12, y - 12, total + 24, 26, t["surface"], 13, opacity=0.92)
    for i, k in enumerate(kinds):
        page_dot(b, f, t, x, y, k, i == cur); x += widths[i] + gap


PAGESET = ["feed", "grid", "grid", "rec"]      # the example Work workspace: Feed | Grid ⌂ | Grid | Recordings


def pages_home(b, name, x, y):
    t, f = base_home(b, name, x, y, "home · page dots")
    ws_chips(b, f, t, 200, 0)
    page_dots(b, f, t, PAGESET, 1)
    pill(b, f, t, SEARCH_Y4); dock2(b, f, t, DOCK5); gbar(b, f, t)
    note(b, f, t, 16, 380, W - 32, "Dots above the dock: one per page of this workspace. Feed and Recordings pages show a glyph dot; the current page is a pill (grid) or an underline (special).", 3)
    theme_tag(b, f, t, f"{name} · pages · home")


def pages_feed(b, name, x, y):
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = b.frame(f"Feed page · {name}", x, y, W, H, t["bg"], clip=True)
    feed_page(b, f, t)
    page_dots(b, f, t, PAGESET, 0, y=H - 40, backdrop=True)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · pages · Feed in slot 1")


def pages_recordings(b, name, x, y):
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = b.frame(f"Recordings page · {name}", x, y, W, H, t["bg"], clip=True)
    # Hosted as a page: page title (H1, like the Feed), no back chevron; ⋮ menu stays.
    stext(b, f, t, "Recordings", 24, 48, DISP, 34)
    tt(b, f, "143 on tape · 412 MB", 26, 98, W - 100, BODY, 11, t["dim"])
    b.ell(f, W - 34, 70, 16, t["surface"], stroke=t["text"], sw=1.5)
    for k_ in range(3): b.ell(f, W - 34, 63 + k_ * 7, 1.6, t["text"])
    rec_list(b, f, t, 124)
    page_dots(b, f, t, PAGESET, 3, y=H - 40, backdrop=True)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · pages · Recordings in slot 4")


def mini_page(b, f, t, x, y, w, h, kind, home=False, removable=True, lifted=False, dim=False):
    """A page card in the edit strip: a zoomed-out page (≈ 0.4) with its controls."""
    lift = -6 if lifted else 0
    sh = 8 if lifted else 4
    b.rect(f, x + lift, y + lift, w, h, t["bg"], 16, stroke=t["text"], sw=2, shadow=(t["accent"], sh, sh), opacity=0.45 if dim else None)
    px_, py_ = x + lift, y + lift
    if kind == "grid":
        for i in range(8 if home else 4):
            cx = px_ + 14 + (i % 4) * ((w - 28) / 3); cy = py_ + h - 56 + (i // 4) * 22
            b.ell(f, cx, cy, 7, t["accent2"] if i % 2 else t["accent"])
        if home: b.text(f, "Tang", px_ + 10, py_ + 18, DISP, 18, t["text"])
    elif kind == "feed":
        b.text(f, "Feed", px_ + 10, py_ + 12, DISP, 16, t["text"])
        b.rect(f, px_ + 8, py_ + 40, w - 16, 48, t["accent"], 8)
        for i in range(4): b.rect(f, px_ + 8, py_ + 96 + i * 20, (w - 16) * (0.9 - 0.15 * (i % 2)), 12, t["muted"], 6)
    else:
        b.text(f, "Recordings", px_ + 10, py_ + 14, DISP, 11, t["text"])
        for i in range(5):
            b.ell(f, px_ + 18, py_ + 48 + i * 28, 7, t["accent"]); b.rect(f, px_ + 30, py_ + 43 + i * 28, w - 42, 10, t["muted"], 5)
    # controls: remove (top-right), home mark (bottom-centre)
    if removable:
        b.ell(f, px_ + w - 6, py_ + 6, 13, t["surface"], stroke=t["text"], sw=1.5)
        b.path(f, [(px_ + w - 11, py_ + 1), (px_ + w - 1, py_ + 11)], t["text"], 2); b.path(f, [(px_ + w - 1, py_ + 1), (px_ + w - 11, py_ + 11)], t["text"], 2)
    hx, hy = px_ + w / 2, py_ + h + 22
    b.ell(f, hx, hy, 16, t["text"] if home else t["surface"], stroke=t["text"], sw=1.5)
    c_ = t["bg"] if home else t["text"]
    b.path(f, [(hx - 7, hy), (hx, hy - 7), (hx + 7, hy)], c_, 2); b.rect(f, hx - 5, hy, 10, 7, "none", 1, stroke=c_, sw=1.8)


def pages_edit(b, name, x, y, drag=False, picker=False):
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.82)
    ws_chips(b, f, t, 64, 0)                       # switch workspace while editing
    b.text(f, "Pages", 24, 112, SUBF, 24, t["text"])
    tt(b, f, "Work · 4 pages · home hangs on page 2", 24, 146, W - 48, BODY, 12, t["dim"])
    # Overview grid: 3 columns × 2 rows, so a workspace's pages and the + card all fit.
    cols_, gap = 3, 16
    cw = (W - 48 - gap * (cols_ - 1)) / cols_; ch = 196
    kinds = [("feed", False), ("grid", True), ("grid", False), ("rec", False)]
    if drag: kinds = [kinds[0], kinds[2], kinds[1], kinds[3]]   # page 3 dragged in front of page 2
    def slot(i): return 24 + (i % cols_) * (cw + gap), 176 + (i // cols_) * (ch + 56)
    for i, (kd, home) in enumerate(kinds):
        cx, cy = slot(i)
        if drag and i == 1: b.rect(f, cx - 4, cy - 4, cw + 8, ch + 8, "none", 18, stroke=t["accent"], sw=2)   # drop slot
        mini_page(b, f, t, cx, cy, cw, ch, kd, home=home, removable=not (kd == "grid" and home), lifted=(drag and i == 1), dim=picker)
    ax, ay = slot(len(kinds))
    b.rect(f, ax, ay, cw, ch, "none", 16, stroke=t["dim"], sw=2)
    b.text(f, "+", ax, ay + ch / 2 - 26, SUBF, 40, t["dim"], w=cw, align="center")
    b.text(f, "Add page", ax, ay + ch / 2 + 22, BODY, 11, t["dim"], w=cw, align="center")
    b.text(f, "Drag a page to shuffle · ✕ ditches it (its apps hang back in the drawer) · ⌂ makes it this workspace's home page", 24, 176 + 2 * (196 + 56) - 8, BODY, 11, t["dim"], w=W - 48)
    b.rect(f, W / 2 - 56, H - 84, 112, 40, t["text"], 20, shadow=(t["accent"], 3, 3)); b.text(f, "That's that thang", W / 2 - 56, H - 74, SUBF, 16, t["bg"], w=112, align="center")
    if picker:
        sy = H - 380
        b.rect(f, 0, sy, W, 380 + 30, t["surface"], 28, stroke=t["text"], sw=2)
        b.rect(f, W / 2 - 18, sy + 8, 36, 4, t["dim"], 2)
        b.text(f, "Brang in a page", 24, sy + 28, SUBF, 24, t["text"])
        rows = [("grid", "Icon grid", "A blank grid. Drop apps, folders and widgets on that thang.", True),
                ("feed", "Feed", "Your RSS and Atom feeds, Discover-style, minus the creep.", True),
                ("rec", "Recordings", "Can't yet: no calls on tape. Turn on call recording in Phone → Settings.", False)]
        for i, (kd, ttl, sub, ok) in enumerate(rows):
            ry = sy + 76 + i * 92
            b.rect(f, 16, ry, W - 32, 80, t["bg"], 16, stroke=t["text"] if ok else t["dim"], sw=1.5, opacity=None if ok else 0.55)
            mini_page(b, f, t, 28, ry + 10, 36, 60, kd, removable=False, dim=not ok) if False else None
            page_dot(b, f, t, 40, ry + 40, kd if kd != "grid" else "grid", True)
            b.text(f, ttl, 76, ry + 14, SUBF, 18, t["text"] if ok else t["dim"])
            tt(b, f, sub, 76, ry + 40, W - 32 - 76 - 12, BODY, 11, t["dim"])
    theme_tag(b, f, t, f"{name} · pages · edit" + (" · drag" if drag else "") + (" · add" if picker else ""))
    return f


def pages_remove_confirm(b, name, x, y):
    """✕ on a page that holds pins → confirm first (empty grid pages and Feed / Recordings
    pages go at once). Bottom sheet in the Context menu card style; the page being
    removed stays highlighted above the scrim. Destructive button = Theme::danger
    (design accent2) with a bg label; Cancel = muted."""
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = pages_edit(b, name, x, y)
    # page 3 (a grid page with apps) is the one being removed: keep it bright, ringed
    cols_, gap = 3, 16
    cw = (W - 48 - gap * (cols_ - 1)) / cols_; ch = 196
    cx, cy = 24 + 2 * (cw + gap), 176
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55)                                    # scrim (tap = Cancel)
    mini_page(b, f, t, cx, cy, cw, ch, "grid", home=False, removable=False)
    b.rect(f, cx - 4, cy - 4, cw + 8, ch + 8, "none", 18, stroke="#C10007", sw=2)
    sh_h = 272; sy = H - sh_h
    b.rect(f, 0, sy, W, sh_h + 32, t["surface"], 24, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    b.rect(f, W / 2 - 16, sy + 8, 32, 4, t["dim"], 2)                              # grab handle
    b.text(f, "Ditch this page?", 24, sy + 32, SUBF, 24, t["text"])
    b.text(f, "6 apps and 1 folder hang back in the drawer. The clock widget gets the boot.", 24, sy + 72, BODY, 12, t["text"], w=W - 48)
    b.text(f, "Work · page 3 of 4", 24, sy + 120, BODY, 10, t["dim"])
    bw = (W - 48 - 16) / 2
    b.rect(f, 24, sy + 160, bw, 48, t["muted"], 24)
    b.text(f, "Nah, hang on", 24, sy + 173, SUBF, 16, t["text"], w=bw, align="center")
    # Theme::danger: the palette red, darkened until its bg label reaches WCAG AA (4.5:1);
    # in Chevron that lands on red-700. (The raw accent2 orange would be ~2:1.)
    danger = "#C10007"
    b.rect(f, 24 + bw + 16, sy + 160, bw, 48, danger, 24, shadow=(t["text"], 2, 2))
    b.text(f, "Ditch that thang", 24 + bw + 16, sy + 173, SUBF, 16, t["bg"], w=bw, align="center")
    theme_tag(b, f, t, f"{name} · pages · remove (confirm)")


def pages_spec(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Home pages · spec", x, y, W, H, "#FBF6EE", clip=True)
    lines = [
        ("PAGE SETS", "Each workspace is an ordered set of pages, swiped sideways like Pixel. Workspaces never swipe: they switch through the workspace bar. A new workspace starts as Feed | Grid and lands on the grid; migrated layouts keep one grid page."),
        ("KINDS", "Icon grid (any number, own cells and widgets). Feed and Recordings: special pre-made pages, any slot, any number of times, any workspace. Unavailable ones (Recordings before any are found, Feed before Phase 7) are skipped, not removed."),
        ("DOTS", "Above the dock, one per page. Grid: 6 dp dot, current = 16 dp pill. Feed / Recordings: glyph dot, current = 2 dp underline. On special pages the dots float at the bottom on a surface capsule (no dock or pill there)."),
        ("SPECIAL PAGES", "Full height to the dots; no dock or command bar. Recordings hosted as a page has an H1 title, no back chevron; its ⋮ menu and select bar stay. Opened from search it is still full screen with a chevron."),
        ("EDIT", "Home edit mode only (long-press empty home → Edit pages). Workspace bar on top switches workspace. Cards: drag to reorder (lifts 6 dp, accent drop slot), ✕ removes (apps go to the drawer; the home grid page can't be removed), ⌂ sets the home page. Trailing + opens Add a page."),
        ("REMOVE", "✕ on a page with pins (apps, folders, shortcuts, placed widgets) asks first: bottom sheet 'Remove this page?', what moves to the drawer and what is removed, Cancel (muted) / Remove (Theme::danger: palette red stepped darker until its bg label passes AA 4.5:1), 48 dp buttons; the page stays ringed above a 55 % scrim (tap = Cancel). Empty grid pages and Feed / Recordings pages are removed at once. Same sheet for deleting a workspace."),
        ("HOME", "HOME goes to the default workspace's home page (⌂)."),
    ]
    yy = 32
    for head, body in lines:
        b.text(f, head, 24, yy, BODY, 10, t["dim"]); yy += 18
        b.text(f, body, 24, yy, BODY, 12, t["text"], w=W - 48); yy += 16 * (len(body) // 48 + 1) + 22
    return f


def ws_grid(b, f, t, apps, dx=0, opacity=None):
    for i, a in enumerate(apps):
        cx = 12 + CELL_W * (i % 4 + 0.5) + dx; tp = DOCK_Y - 14 - 2 * CELL_H + (i // 4) * CELL_H
        fill = app_fill(t, a)
        b.rect(f, cx - ICON / 2, tp, ICON, ICON, fill, icon_r(t, ICON), shadow=(t["text"], 2, 2), opacity=opacity)
        b.text(f, a[0], cx - ICON / 2, tp + ICON * 0.2, SUBF, ICON * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=ICON, align="center")
        label_chip(b, f, t, cx, tp + ICON + 6, a, opacity=opacity)


def p5_workspace(b, name, x, y, sel=1):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    ws_chips(b, f, t, 200, sel)
    ws_grid(b, f, t, WS_APPS[WS[sel]])
    dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    hint(b, f, t, W / 2, 246, "Tap a workspace to switch · dock is shared")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · workspace {WS[sel]}")


def p5_workspace_swipe(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    ws_chips(b, f, t, 200, 1)
    clip = b.frame("pages", 0, 300, W, DOCK_Y - 310, "#00000000", parent=f, clip=True)
    # page Home sliding out left, Play sliding in from right
    def pg(apps, dx, op):
        for i, a in enumerate(apps):
            cx = 12 + CELL_W * (i % 4 + 0.5) + dx; tp = (DOCK_Y - 310) - 14 - 2 * CELL_H + (i // 4) * CELL_H
            b.rect(clip, cx - ICON / 2, tp, ICON, ICON, app_fill(t, a), icon_r(t, ICON), shadow=(t["text"], 2, 2), opacity=op)
            b.text(clip, a[0], cx - ICON / 2, tp + ICON * 0.2, SUBF, ICON * 0.46, "#FFFFFF" if app_fill(t, a) != t["muted"] else t["text"], w=ICON, align="center")
    pg(WS_APPS["Home"], -170, 0.6); pg(WS_APPS["Play"], W - 170, 1)
    b.ell(f, 282, 214, 20, t["text"], opacity=0.25)
    b.ell(f, 282, 214, 30, "none", stroke=t["accent"], sw=2)
    hint(b, f, t, W / 2, 246, "Tap Play: pages slide (no swipe gesture)")
    haptic(b, f, t, 16, 280, "CLOCK_TICK on switch")
    dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · workspace switch")


def p5_workspace_edit(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55)
    b.text(f, "Wrangle workspaces", 24, 64, SUBF, 20, t["text"])
    b.text(f, "Drag to shuffle · tap a name to rename", 24, 94, BODY, 11.5, t["dim"])
    cw, chh = 112, 230
    for i, w in enumerate(WS + ["+"]):
        cx0 = 16 + i * (cw + 10) - (0 if i < 3 else 0); cy0 = 140
        if i == 3:
            b.rect(f, 16 + 3 * (cw + 10) - 3 * (cw + 10) + 16, cy0 + chh + 30, W - 64, 48, "none", 18, stroke=t["text"], sw=1.5)
            b.text(f, "+  New workspace", 16, cy0 + chh + 44, SUBF, 15, t["text"], w=W - 32, align="center")
            continue
        b.rect(f, cx0, cy0, cw, chh, t["surface"], 16, stroke=t["accent"] if i == 1 else t["text"], sw=2.5 if i == 1 else 1.5, shadow=(t["accent"], 3, 3))
        for k, a in enumerate(WS_APPS[w]):
            mx = cx0 + 12 + (k % 4) * 23; my = cy0 + 60 + (k // 4) * 26
            b.rect(f, mx, my, 18, 18, app_fill(t, a), 5)
        b.text(f, w, cx0, cy0 + 16, SUBF, 15, t["text"], w=cw, align="center")
        b.rect(f, cx0 + 12, cy0 + chh - 40, cw - 24, 28, t["muted"], 14)
        b.text(f, "Default" if i == 1 else "Rename", cx0 + 12, cy0 + chh - 34, BODY, 11, t["text"], w=cw - 24, align="center")
        if i != 1:
            ICONS["trash"](b, f, cx0 + cw - 30, cy0 + 10, t["dim"])
    note(b, f, t, 16, 470, W - 32, "Each workspace is its own home grid (name + apps + folders). Dock, wordmark and search are shared. Home press returns to the default workspace. Persisted in layout.toml; `>ws 2` switches from search.", 5)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · edit workspaces")


def swatch_card(b, f, t_ui, x, y, w, h, nm, th, sel=False, sub=None):
    b.rect(f, x, y, w, h, th["bg"], 16, stroke=t_ui["accent"] if sel else t_ui["text"], sw=3 if sel else 1.5, shadow=(t_ui["accent"], 3, 3) if sel else None)
    b.rect(f, x + 10, y + 10, w - 20, 30, th["text"], 15)
    b.text(f, "Search…", x + 22, y + 17, BODY, 11, th["bg"])
    for k, c in enumerate((th["accent"], th["accent2"], th["muted"], th["hl"])):
        b.rect(f, x + 12 + k * 26, y + 52, 20, 20, c, 6)
    b.text(f, nm, x + 12, y + h - 34, SUBF, 13, th["text"], w=w - 24)
    if sub: b.text(f, sub, x + 12, y + h - 17, BODY, 9.5, th["dim"], w=w - 24)


def p5_theme_picker(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.45)
    top = 120
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    b.text(f, "Twang", 24, top + 24, SUBF, 20, t["text"])
    cw, ch = (W - 48 - 12) / 2, 124
    cards = [("Wallpaper (auto)", real_theme("Stone Light"), "auto · straight off the wallpaper", False)] + [(n_, real_theme(f"{n_} {t['mode'].title()}"), t["mode"], n_ == t["theme"]) for n_ in THEME_SETS]
    _unused = [
    ]
    for i, (nm, th, sub, sel) in enumerate(cards):
        cx0 = 24 + (i % 2) * (cw + 12); cy0 = top + 64 + (i // 2) * (ch + 12)
        swatch_card(b, f, t, cx0, cy0, cw, ch, nm, th, sel, sub)
    b.rect(f, 24, H - 104, W - 48, 44, t["muted"], 22)
    b.text(f, "Brang a desktop theme (colors.toml)…", 24, H - 92, BODY, 12.5, t["text"], w=W - 48, align="center")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · theme picker")


def keyboard(b, f, t, top):
    kb_bg = t["muted"]
    b.rect(f, 0, top, W, H - top, kb_bg, 0, name="IME")
    rows = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    for r_, row in enumerate(rows):
        kw = (W - 12) / 10; ox = (W - kw * len(row)) / 2
        for k, ch in enumerate(row):
            b.rect(f, ox + k * kw + 2, top + 12 + r_ * 52, kw - 4, 44, t["surface"], 8)
            b.text(f, ch, ox + k * kw + 2, top + 22 + r_ * 52, BODY, 17, t["text"], w=kw - 4, align="center")
    b.rect(f, W / 2 - 110, top + 12 + 3 * 52, 220, 44, t["surface"], 8)


def p5_search_first(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    kb_top = H - 270
    py = kb_top - 64
    # recent / frequent row above the command bar
    b.rect(f, 12, py - 82, W - 24, 70, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    for i, a in enumerate(["Signal", "Vanadium", "Maps", "Spotify", "Camera"]):
        cx = 12 + (W - 24) / 5 * (i + 0.5)
        b.rect(f, cx - 21, py - 69, 42, 42, app_fill(t, a), 12, shadow=(t["text"], 2, 2))
        b.text(f, a[0], cx - 21, py - 60, SUBF, 19, "#FFFFFF" if app_fill(t, a) != t["muted"] else t["text"], w=42, align="center")
    hint(b, f, t, 70, py - 112, "THE REGULARS")
    pill(b, f, t, py, q="")
    keyboard(b, f, t, kb_top)
    hint(b, f, t, W / 2, 210, "Search-first: keyboard is up whenever home opens")
    theme_tag(b, f, t, f"{name} · search-first")


def palette_rows(b, f, t, rows, bottom):
    ROW = 48; CH = ROW * len(rows) + 8; RY = bottom - CH
    b.rect(f, 12, RY, W - 24, CH, t["surface"], 18, stroke=t["text"], shadow=(t["accent"], 4, 4))
    for k, (cmd, desc, sw) in enumerate(rows):
        y_ = RY + 4 + k * ROW
        if k == 0: b.rect(f, 18, y_ + 2, W - 36, ROW - 4, t["muted"], 14)
        b.rect(f, 28, y_ + 11, 26, 26, t["text"], 8)
        b.text(f, ">", 28, y_ + 14, BODY, 15, t["bg"], w=26, align="center")
        tt(b, f, cmd, 66, y_ + 8, 200, BODY, 15, t["text"])
        tt(b, f, desc, 66, y_ + 27, W - 66 - 24 - (90 if sw else 0), BODY, 10.5, t["dim"])
        if sw:
            for i, c in enumerate(sw): b.rect(f, W - 112 + i * 20, y_ + 15, 16, 16, c, 5)


def p5_palette(b, name, x, y, q, rows, tag):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.35)
    kb_top = H - 270; py = kb_top - 64
    palette_rows(b, f, t, rows, py - 12)
    pill(b, f, t, py, q=q)
    keyboard(b, f, t, kb_top)
    theme_tag(b, f, t, f"{name} · {tag}")


def p5_minimal(b, x, y, theme="Craft Dark"):
    t = THEMES[theme]
    f = b.frame(f"Minimal tiling · {theme}", x, y, W, H, t["bg"])
    MONO = BODY; g = 8; bw = 1.5
    # status line
    b.text(f, "12:84  fri 23 nov", 16, 14, MONO, 13, t["dim"])
    b.text(f, "ws 2/3 · home", W - 150, 14, MONO, 13, t["accent"], w=134, align="right")
    # tiled panes (Hyprland-like gaps, 1.5px borders, active pane in accent)
    bar_y = H - 96 - g - 44
    body_top = 44 + 150 + g; body_h = bar_y - g - body_top; half = (body_h - g) / 2
    panes = [(g, 44, W - 2 * g, 150, "clock", True), (g, body_top, (W - 3 * g) / 2, body_h, "work", False),
             (g * 2 + (W - 3 * g) / 2, body_top, (W - 3 * g) / 2, half, "pinned", False),
             (g * 2 + (W - 3 * g) / 2, body_top + half + g, (W - 3 * g) / 2, half, "media", False)]
    for px, py, pw, ph, kind, act in panes:
        b.rect(f, px, py, pw, ph, t["bg"], 6, stroke=t["accent"] if act else t["muted"], sw=bw)
        if kind == "clock":
            b.text(f, "12:84", px + 16, py + 22, MONO, 54, t["text"])
            b.text(f, "next: standup 13:00 · bat 98%", px + 18, py + 110, MONO, 12, t["dim"])
        else:
            b.text(f, f"[{kind}]", px + 12, py + 10, MONO, 11, t["accent"])
            apps = {"work": WS_APPS["Work"] + ["Contacts", "Weather"], "pinned": ["Signal", "Vanadium", "Maps", "Camera", "Molly", "Clock"], "media": ["Spotify", "Photos", "Music", "Gallery", "YouTube Music", "Reddit"]}[kind]
            for k, a in enumerate(apps):
                yy = py + 34 + k * 30
                if yy + 20 > py + ph: break
                b.text(f, f"{k + 1}", px + 12, yy, MONO, 13, t["dim"])
                tt(b, f, a.lower(), px + 34, yy, pw - 46, MONO, 14, t["text"])
    # dock as a single text bar
    by = H - 96 - g - 44
    b.rect(f, g, by, W - 2 * g, 44, t["bg"], 6, stroke=t["muted"], sw=bw)
    for i, a in enumerate(["phone", "signal", "vanadium", "camera", "music"]):
        tt(b, f, a, g + 12 + i * ((W - 2 * g - 24) / 5), by + 13, (W - 2 * g - 24) / 5 - 6, MONO, 13, t["text"])
    # prompt-style search
    sy = H - 96
    b.rect(f, g, sy, W - 2 * g, 52, t["bg"], 6, stroke=t["accent"], sw=bw)
    b.text(f, "❯ do a thang or >command▏", 24, sy + 16, MONO, 15, t["text"])
    b.text(f, "T9", W - 52, sy + 16, MONO, 15, t["dim"])
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    b.rect(f, W - 170, 34 - 30, 0.1, 0.1, "none")
    b.text(f, f"{theme} · minimal", 16, H - 34, MONO, 10, t["dim"])
    return f


def p5_live_recolor(b, x, y):
    f = b.frame("Live recolour", x, y, W, H, P["paper"])
    t1 = THEMES["Stone Light"]; t2 = THEMES["Stone Dark"]
    for side, t_, nm in ((0, t1, "before · Stone Light"), (1, t2, "after · Stone Dark")):
        x0 = 12 + side * (W / 2 - 6); w_ = W / 2 - 18
        b.rect(f, x0, 60, w_, 560, t_["bg"], 18, stroke=P["navy"], sw=1.5)
        b.text(f, "Tang", x0 + 12, 80, DISP, 34, t_["text"])
        for k, a in enumerate(["Signal", "Maps", "Spotify", "Files"]):
            b.rect(f, x0 + 12 + (k % 2) * 80, 200 + (k // 2) * 84, 52, 52, [t_["accent"], t_["accent2"], t_["dim"], t_["muted"]][k], 15)
        b.rect(f, x0 + 10, 420, w_ - 20, 120, t_["surface"], 14, stroke=t_["text"], sw=1.5)
        for k in range(3): b.rect(f, x0 + 22, 434 + k * 34, w_ - 44, 22, t_["muted"], 8)
        b.rect(f, x0 + 10, 556, w_ - 20, 44, t_["text"], 22)
        b.text(f, nm, x0, 632, BODY, 11, P["navy"], w=w_, align="center")
    b.text(f, "Switching theme recolours every surface in the same frame: no restart, no reload of icons or layout. Exit check for Phase 5.", 24, 680, BODY, 12, P["navy"], w=W - 48)


def p5_spec(b, x, y):
    f = b.frame("Phase 5 spec", x, y, 412, 892, P["paper"])
    b.text(f, "Phase 5 — workspaces & themes", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("Workspaces", "Named home grids (Work / Home / Play…), switched only through the workspace bar (name chips under the wordmark); tapping a chip plays a ~250 ms slide. No sideways swipe between workspaces, so a right swipe stays free for the −1 feed (Phase 7). Dock, wordmark and search are shared; home cells and folders are per workspace; an app may be pinned in several. Holding a dragged icon over a chip for ~400 ms switches to that workspace. HOME returns to the default workspace."),
        ("Edit", "Long-press empty home → Edit workspaces: reorder by drag, rename, set default, delete (apps return to the drawer), add."),
        ("Theme picker", "Bottom sheet of live preview cards: Wallpaper (auto, default) and the five themes (Stone, Wood, Steel, Craft, Tang), plus a Light / Dark switch that works with any of them. Selection applies instantly."),
        ("Search-first", "Toggle: keyboard is up whenever home opens; a Frequent row sits above the command bar. Back hides the keyboard for the rest of the visit."),
        ("Command palette", "'>' (ABC) or a leading '#' (T9 pad) in the home pill switches to commands: >theme ‹name›, >settings ‹page›, >ws ‹n|name›, >dock ‹n›, >cols ‹n›. Rows show the command, a description and (for themes) swatches. >settings reuses the Phase 3.6 Settings catalog. Unknown command → 'No command' row + 'Search for it instead'. Drawer command bar never runs commands."),
        ("Exit", "Switching theme recolours everything live; workspaces persist across reboots."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= Theme bundles: colours + wallpaper + icons, per workspace =================
def wp_omarchy(b, f, th, w=W, h=H):
    """Simple bundled wallpaper for an Omarchy theme: layered ridges in the theme's palette."""
    cols = [th["surface"], th["muted"], th["accent2"], th["accent"], th["bg"]]
    for i, c in enumerate(cols):
        base = h * (0.35 + i * 0.13)
        pts = [(-10, h + 10)] + [(x_, base + 40 * math.sin(x_ / w * math.pi * (2 + i) + i)) for x_ in range(-10, int(w) + 20, 20)] + [(w + 10, h + 10)]
        b.path(f, pts, None, 0, fill=c, closed=True, opacity=0.9 if i < 4 else 1)
    b.ell(f, w * 0.80, h * 0.36, w * 0.09, th["hl"], opacity=0.9)


BUNDLES = [   # (label, theme+mode, wallpaper k, sub)
    ("Wallpaper (auto)", "Stone Light", 2, "colours from the system wallpaper"),
    ("Stone", "Stone Light", 1, "tinted · bevel"),
    ("Wood", "Wood Dark", 3, "original · round"),
    ("Steel", "Steel Dark", 4, "tinted · notch"),
    ("Craft", "Craft Light", 2, "original · scoop"),
    ("Tang", "Tang Light", 1, "original · leaf"),
]


# Wallpaper (auto): colours GENERATED by tang-palette from the system wallpaper (here Tang 1 light, Tang 3 dark).
# Not Theme modes: fixed hex. Regenerate with
#   cd /mnt/deepmem/Development/launcher && RUSTC_WRAPPER= CARGO_TARGET_DIR=$HOME/Projects/tang-target/launcher-host \
#     cargo build -p tang-palette --features desktop --bin tang-palette
#   tang-palette "<figcraft data>/avif/image-from-rawpixel-id-2287215-original_upscayl_2x_remacri-4x.webp" --light   # Tang 1
#   tang-palette "<figcraft data>/avif/image-from-rawpixel-id-324198-jpeg_upscayl_2x_remacri-4x.webp" --dark          # Tang 3
# Roles as crates/theme maps them: bg=background, surface=lighter_background, text=bright_foreground,
# dim=dark_foreground, accent=accent, hl=yellow (AA on surface), muted=muted, accent2=orange.
AUTO = {
    "light": (1, dict(bg="#DBF5F5", surface="#E8F3DA", text="#1D1C13", dim="#6E6D5E", accent="#756B22", accent2="#8C6640", muted="#A5B098", hl="#786C3E")),
    "dark": (3, dict(bg="#161D17", surface="#2A3329", text="#EFF2EB", dim="#969A93", accent="#A2DB9F", accent2="#D6B596", muted="#404A3F", hl="#D5C99B")),
}


def tb_auto(b, mode, x, y):
    """Home on a Tang wallpaper in Wallpaper (auto) colours, generated by tang-palette (no Theme mode)."""
    k, pal = AUTO[mode]
    nm = f"Wallpaper (auto) {mode.title()}"
    THEMES[nm] = dict(mode=mode, **pal, theme="Tang", icon_style="Original", icon_shape="Leaf")
    WP_ONCE.append(k)
    v2_home(b, nm, x, y, tag=f"Tang {k}")
    f = [r for r, v_ in b.frames.items() if v_[1] == x and v_[2] == y and b.top(r) == r][-1]
    note(b, {"$ref": f}, None, 0, 0, W, "Wallpaper (auto): colours generated from the system wallpaper in both modes; the Light/Dark setting picks one")
    note(b, {"$ref": f}, None, 0, 0, W, "tang-palette " + ("--light" if mode == "light" else "--dark") + f" on Tang {k}: " + " ".join(f"{r_} {v_}" for r_, v_ in pal.items()))


def bundle_theme(bun):
    return THEMES[bun[1]]


def bundle_thumb(b, par, x, y, w, h, bun):
    nm, tm, k, _ = bun; th = bundle_theme(bun)
    fr = b.frame(f"thumb {nm}", x, y, w, h, th["bg"], parent=par, clip=True)
    wp_fill(b, fr, tm, k)
    return fr


def tinted_icon(b, f, th, cx, top, size, name):
    b.rect(f, cx - size / 2, top, size, size, th["surface"], icon_r(th, size), stroke=th["accent"], sw=1.5)
    b.text(f, name[0], cx - size / 2, top + size * 0.2, SUBF, size * 0.46, th["accent"], w=size, align="center")


def bundle_home(b, f, th, apps, icon_style="letter", dx=0):
    for i, a in enumerate(apps):
        cx = 12 + CELL_W * (i % 4 + 0.5) + dx; tp = DOCK_Y - 14 - 2 * CELL_H + (i // 4) * CELL_H
        if icon_style == "tinted": tinted_icon(b, f, th, cx, tp, ICON, a)
        else:
            fill = app_fill(th, a)
            b.rect(f, cx - ICON / 2, tp, ICON, ICON, fill, icon_r(th, ICON), shadow=(th["text"], 2, 2))
            b.text(f, a[0], cx - ICON / 2, tp + ICON * 0.2, SUBF, ICON * 0.46, th["text"] if fill == th["muted"] else "#FFFFFF", w=ICON, align="center")
        label_chip(b, f, th, cx, tp + ICON + 6, a)


def tb_picker(b, x, y, name="Steel Dark"):
    t = THEMES[name]
    f = b.frame("Theme bundles picker", x, y, W, H, t["bg"], clip=True)
    wp_omarchy(b, f, t)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.45)
    top = 90
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    b.text(f, "Twang", 24, top + 22, SUBF, 20, t["text"])
    b.text(f, "Wallpaper, colours and icons, the whole thang", 24, top + 50, BODY, 11.5, t["dim"])
    mode_switch(b, f, t, W - 24 - 132, top + 18, 132, t["mode"] == "dark")
    cw, ch = (W - 48 - 12) / 2, 168
    for i, bun in enumerate(BUNDLES):
        cx0 = 24 + (i % 2) * (cw + 12); cy0 = top + 80 + (i // 2) * (ch + 12)
        th = THEMES[f"{bundle_theme(bun)['theme']} {t['mode'].title()}"]; sel = bun[0] == t["theme"]
        b.rect(f, cx0 - 2, cy0 - 2, cw + 4, ch + 4, "none", 18, stroke=t["accent"] if sel else t["muted"], sw=3 if sel else 1.5)
        bundle_thumb(b, f, cx0, cy0, cw, 104, bun)
        b.rect(f, cx0, cy0 + 104, cw, ch - 104, th["surface"], 0)
        for k, c in enumerate((th["accent"], th["accent2"], th["muted"], th["hl"])):
            b.rect(f, cx0 + 10 + k * 20, cy0 + 114, 16, 16, c, 5)
        icon_tint = th["icon_style"] == "Tinted"
        if icon_tint: tinted_icon(b, f, th, cx0 + cw - 22, cy0 + 112, 20, "A")
        else:
            b.rect(f, cx0 + cw - 32, cy0 + 112, 20, 20, ORIGINAL[0], icon_r(th, 20)); b.text(f, "A", cx0 + cw - 32, cy0 + 115, SUBF, 11, "#FFFFFF", w=20, align="center")
        tt(b, f, bun[0], cx0 + 10, cy0 + 136, cw - 20, SUBF, 13, th["text"])
        tt(b, f, bun[3], cx0 + 10, cy0 + 155, cw - 20, BODY, 9.5, th["dim"])
    b.rect(f, 24, H - 76, W - 48, 40, t["muted"], 20)
    b.text(f, "Light or dark works with any wallpaper", 24, H - 65, BODY, 12.5, t["text"], w=W - 48, align="center")
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "picker · bundles")


def tb_workspace(b, x, y, bun, ws, icon_style):
    th = bundle_theme(bun)
    f = wallpaper(b, bun[1], x, y, bun[2])
    wordmark(b, f, th, 24, 70)
    ws_chips(b, f, th, 200, WS.index(ws))
    bundle_home(b, f, th, WS_APPS[ws], icon_style)
    dock_n(b, f, th, 5, style=icon_style); pill(b, f, th, SEARCH_Y4)
    gbar(b, f, th); theme_tag(b, f, th, f"ws {ws} · {bun[0]}" + (f" · {bun[1]}" if bun[0] == "Wallpaper (auto)" else ""))


def tb_swipe(b, x, y):
    tA = THEMES["Stone Light"]; tB = THEMES["Steel Dark"]
    f = b.frame("Switch between themed workspaces", x, y, W, H, tB["bg"], clip=True)
    split = 230
    left = b.frame("ws Home (Stone Light)", 0, 0, split, H, tA["bg"], parent=f, clip=True)
    sub = b.frame("wp", -(W - split) * 0.6, 0, W, H, tA["bg"], parent=left, clip=True); wp_fill(b, sub, "Stone Light", 1)
    right = b.frame("ws Work (Steel Dark)", split, 0, W - split, H, tB["bg"], parent=f, clip=True)
    wp_fill(b, right, "Steel Dark", 4)
    for i, a in enumerate(WS_APPS["Home"][:8]):
        cx = 12 + CELL_W * (i % 4 + 0.5) - (W - split); tp = DOCK_Y - 14 - 2 * CELL_H + (i // 4) * CELL_H
        if cx + ICON / 2 < split:
            b.rect(f, cx - ICON / 2, tp, ICON, ICON, app_fill(tA, a), icon_r(tA, ICON), shadow=(tA["text"], 2, 2))
            b.text(f, a[0], cx - ICON / 2, tp + ICON * 0.2, SUBF, ICON * 0.46, tA["text"] if app_fill(tA, a) == tA["muted"] else "#FFFFFF", w=ICON, align="center")
    for i, a in enumerate(WS_APPS["Work"][:8]):
        cx = 12 + CELL_W * (i % 4 + 0.5) + split; tp = DOCK_Y - 14 - 2 * CELL_H + (i // 4) * CELL_H
        if cx - ICON / 2 < W: tinted_icon(b, f, tB, cx, tp, ICON, a)
    b.rect(f, split - 1, 0, 2, H, tB["text"], opacity=0.25)
    # shared chrome cross-fades: draw it in the incoming theme at ~60 %
    ws_chips(b, f, tB, 200, 0, offset=40)
    dock_n(b, f, tB, 5, style="tinted"); pill(b, f, tB, SEARCH_Y4)
    hint(b, f, tB, W / 2, 250, "Switch animation: wallpaper slides with its page · chrome cross-fades")
    b.ell(f, 108, 214, 30, "none", stroke=tB["accent"], sw=2)
    gbar(b, f, tB); theme_tag(b, f, tB, "switch Home → Work")


def tb_edit(b, x, y):
    t = THEMES["Stone Light"]; f = wallpaper(b, "Stone Light", x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.6)
    b.text(f, "Wrangle workspaces", 24, 64, SUBF, 20, t["text"])
    b.text(f, "Every workspace can have its own twang", 24, 94, BODY, 11.5, t["dim"])
    rows = [("Work", BUNDLES[3]), ("Home", BUNDLES[0]), ("Play", BUNDLES[2])]
    for i, (w, bun) in enumerate(rows):
        y0 = 130 + i * 150
        b.rect(f, 16, y0, W - 32, 136, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 3, 3))
        bundle_thumb(b, f, 28, y0 + 12, 80, 112, bun)
        b.text(f, w, 124, y0 + 16, SUBF, 18, t["text"])
        if w == "Home": b.text(f, "default", 124 + len(w) * 11 + 10, y0 + 21, BODY, 11, t["accent"])
        b.rect(f, 124, y0 + 50, W - 32 - 124, 34, t["muted"], 17)
        th = bundle_theme(bun)
        for k, c in enumerate((th["bg"], th["accent"], th["accent2"])): b.rect(f, 134 + k * 16, y0 + 59, 12, 16, c, 4)
        tt(b, f, bun[0] + "  ▾", 190, y0 + 58, W - 32 - 190 - 10, SUBF, 14, t["text"])
        b.text(f, f"Icons: {th['icon_style'].lower()} · {th['icon_shape'].lower()} · {th['mode']}", 124, y0 + 100, BODY, 11, t["dim"])
    note(b, f, t, 16, 600, W - 32, "Theme ▾ offers 'Same as default', Wallpaper (auto) and the five themes; Light / Dark is a separate setting. The default workspace's wallpaper is set as the system wallpaper.", 3)
    gbar(b, f, t); theme_tag(b, f, t, "edit · per-workspace theme")


def tb_spec(b, x, y):
    f = b.frame("Theme bundles spec", x, y, 412, 892, P["paper"])
    b.text(f, "Themes = wallpaper set + icons + light & dark colours", 24, 26, SUBF, 20, P["navy"], w=364)
    rules = [
        ("Theme", "A preset: a curated set of 4 wallpapers + icon style + icon shape + a light and a dark palette. Five ship: Stone (tinted, bevel), Wood (original, round), Steel (tinted, notch), Craft (original, scoop), Tang (original, leaf). Applying one copies the values; each then edits on its own."),
        ("Light / dark", "Its own setting, not tied to the wallpaper: any wallpaper works in either mode. Defaults: wallpapers 1-2 open in light, 3-4 in dark."),
        ("Wallpaper (auto)", "Colours derived from whatever system wallpaper is set (Monet → tang-palette), in light or dark."),
        ("System wallpaper", "Tang draws no backdrop: applying a theme, a wallpaper or switching workspace sets the system wallpaper."),
        ("Per workspace", "Each workspace picks a theme or 'Same as default'. Switching (via the workspace bar): the wallpaper slides with its page; shared chrome (chips, dock, search) cross-fades between the two themes."),
        ("Icons", "Tinted = monochrome adaptive layer on a theme tile; Original = the app icon; icon shape masks both."),
    ]
    yy = 74
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= Phase 6: The Lowdown + icon theming =================
def g_cal(b, f, x, y, c, k=1.0):
    b.rect(f, x + 3 * k, y + 5 * k, 18 * k, 16 * k, "none", 3 * k, stroke=c, sw=1.6)
    b.path(f, [(x + 3 * k, y + 10 * k), (x + 21 * k, y + 10 * k)], c, 1.6)
    b.path(f, [(x + 8 * k, y + 3 * k), (x + 8 * k, y + 7 * k)], c, 1.6); b.path(f, [(x + 16 * k, y + 3 * k), (x + 16 * k, y + 7 * k)], c, 1.6)


def g_bat(b, f, x, y, c, k=1.0, lvl=0.98):
    b.rect(f, x + 2 * k, y + 7 * k, 18 * k, 10 * k, "none", 2.5 * k, stroke=c, sw=1.6)
    b.rect(f, x + 20 * k, y + 10 * k, 2.5 * k, 4 * k, c, 1)
    b.rect(f, x + 4 * k, y + 9 * k, 14 * k * lvl, 6 * k, c, 1.5)


def g_alarm(b, f, x, y, c, k=1.0):
    b.ell(f, x + 12 * k, y + 13 * k, 7.5 * k, "none", stroke=c, sw=1.6)
    b.path(f, [(x + 12 * k, y + 9 * k), (x + 12 * k, y + 13 * k), (x + 15 * k, y + 15 * k)], c, 1.6)
    b.path(f, [(x + 4 * k, y + 6 * k), (x + 7 * k, y + 3.5 * k)], c, 1.6); b.path(f, [(x + 20 * k, y + 6 * k), (x + 17 * k, y + 3.5 * k)], c, 1.6)


def g_cloud(b, f, x, y, c, k=1.0):
    b.path(f, [(x + 6 * k, y + 18 * k), (x + 3 * k, y + 15 * k), (x + 4 * k, y + 11 * k), (x + 8 * k, y + 10 * k), (x + 10 * k, y + 6 * k),
               (x + 15 * k, y + 5.5 * k), (x + 18 * k, y + 9 * k), (x + 21 * k, y + 12 * k), (x + 20 * k, y + 17 * k), (x + 17 * k, y + 18 * k)], c, 1.6, closed=True)
    for dx in (8, 12, 16): b.path(f, [(x + dx * k, y + 20 * k), (x + (dx - 1) * k, y + 23 * k)], c, 1.4)


def stext(b, f, t, s_, x, y, font, size, col=None, w=None):
    """Text with a blur-free offset shadow so it reads on any wallpaper (Tang's take on Pixel's lowdown shadow)."""
    col = col or t["text"]; sh = t["bg"]
    if w: tt(b, f, s_, x + 2, y + 2, w, font, size, sh); return tt(b, f, s_, x, y, w, font, size, col)
    b.text(f, s_, x + 2, y + 2, font, size, sh); return b.text(f, s_, x, y, font, size, col)


def lowdown(b, f, t, y, items, x0=24, w=None, sel=None, headline=None, weather=None):
    """Pixel-style The Lowdown: plain text on the wallpaper, no chips.
    Line 1 (headline): date, or a contextual item (upcoming event); weather inline after it.
    Line 2: one quieter line of the remaining items (glyph + text), ellipsized."""
    w = w or W - 48
    head = headline or items[0][1]
    hw = min(len(head) * 12.6, w - (96 if weather else 0))
    if sel == 0: b.rect(f, x0 - 8, y - 6, hw + 16 + (96 if weather else 0), 40, "none", 12, stroke=t["accent"], sw=2)
    stext(b, f, t, head, x0, y, SUBF, 22, w=hw + 4)
    if weather:
        wx = x0 + hw + 14
        b.path(f, [(wx - 8, y + 6), (wx - 8, y + 24)], t["text"], 1.5, opacity=0.5)
        g_cloud(b, f, wx, y + 2, t["text"], k=0.95)
        stext(b, f, t, weather, wx + 28, y, SUBF, 22)
    rest = items if headline else items[1:]
    cx, cy = x0, y + 40
    for g, text_, maxw in rest:
        tw = min(len(text_) * 7.9, maxw or 999)
        if cx + tw + 24 > x0 + w and cx > x0: break     # one line only, like Pixel
        g(b, f, cx, cy - 3, t["text"], k=0.75)
        stext(b, f, t, text_, cx + 22, cy, BODY, 13.5, w=tw + 2)
        cx += tw + 22 + 18
    return cy + 22


GL_FULL = [(g_cal, "Fri, Nov 23", None), (g_alarm, "07:00", None), (g_bat, "98 %", None)]


def p6_home(b, name, x, y, items=GL_FULL, tag="lowdown", weather=False, headline=None):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    lowdown(b, f, t, 196, items, weather=("14°" if weather else None), headline=headline)
    bundle_home(b, f, t, HOME8, "letter")
    dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")
    return t, f


def p6_overflow(b, x, y):
    t, f = p6_home(b, "Steel Dark", x, y, items=[(g_cal, "13:00 – 14:30 · Room 4B, platform floor", 300)],
                   headline="Quarterly planning review with the design and platform teams", tag="lowdown · overflow", weather=True)
    hint(b, f, t, W / 2, 290, "Headline and line 2: one line each, ellipsis")


def p6_event(b, x, y):
    t, f = p6_home(b, "Stone Light", x, y, items=[(g_cal, "13:00 – 13:30 · Room 3", None)], headline="Standup in 25 min", tag="lowdown · upcoming event", weather=True)
    hint(b, f, t, W / 2, 290, "Event within 1 h becomes the headline")


def p6_charging(b, x, y):
    t, f = p6_home(b, "Steel Dark", x, y, items=[(g_cal, "Fri, Nov 23", None), (g_bat, "Chargin' · 64 % · full by 15:10", None)], tag="lowdown · charging")
    hint(b, f, t, W / 2, 290, "Battery shows only when low or charging")


def p6_empty(b, x, y):
    t, f = p6_home(b, "Stone Light", x, y, items=[(g_cal, "Fri, Nov 23", None)], tag="lowdown · quiet")
    hint(b, f, t, W / 2, 290, "Nothing to say → just the date (+ weather if on)")


def p6_taps(b, x, y):
    t, f = p6_home(b, "Stone Light", x, y, tag="lowdown · taps", weather=True)
    rows = [("date", "Calendar app (today)"), ("event", "Opens the event"), ("battery", "Battery settings"), ("alarm", "Clock app (alarms)"), ("weather", "Weather details sheet")]
    b.rect(f, 24, 300, W - 48, 22 + len(rows) * 26, t["surface"], 16, stroke=t["text"], shadow=(t["accent"], 3, 3))
    for i, (a, d) in enumerate(rows):
        b.text(f, a, 40, 312 + i * 26, SUBF, 13, t["accent"]); b.text(f, "→ " + d, 120, 313 + i * 26, BODY, 12, t["text"])


def p6_longpress(b, x, y):
    t = THEMES["Steel Dark"]; f = wallpaper(b, "Steel Dark", x, y)
    wordmark(b, f, t, 24, 70)
    bottom = lowdown(b, f, t, 196, GL_FULL, weather="14°")
    bundle_home(b, f, t, HOME8, "letter"); dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    lowdown(b, f, t, 196, GL_FULL, weather="14°")
    b.rect(f, 14, 186, W - 28, bottom - 186 + 10, "none", 16, stroke=t["accent"], sw=2)
    PX, PW = 24, 230; PY = bottom + 18
    rows = [("Tweak that thang", g_cal), ("Weather…", g_cloud), ("Yank that thang", None)]
    PH = 8 + 22 + len(rows) * 36 + 8
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.path(f, [(PX + 28, PY + 2), (PX + 36, PY - 7), (PX + 44, PY + 2)], t["text"], 2, fill=t["surface"])
    tt(b, f, "The Lowdown", PX + 14, PY + 10, PW - 28, BODY, 10, t["dim"])
    for i, (lab, g) in enumerate(rows):
        yy = PY + 30 + i * 36
        if g: g(b, f, PX + 14, yy + 7, t["text"], k=0.85)
        else: ICONS["trash"](b, f, PX + 12, yy + 6, t["text"])
        tt(b, f, lab, PX + 44, yy + 9, PW - 58, SUBF, 15, t["accent"] if lab.startswith("Yank") else t["text"])
    haptic(b, f, t, 16, PY + PH + 16, "LONG_PRESS")
    gbar(b, f, t); theme_tag(b, f, t, "Topo · long-press lowdown")


def p6_edit_menu(b, x, y):
    t = THEMES["Stone Light"]; f = wallpaper(b, "Stone Light", x, y)
    wordmark(b, f, t, 24, 70)
    bundle_home(b, f, t, HOME8, "letter"); dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.ell(f, 300, 300, 20, t["text"], opacity=0.25)
    PX, PW, PY = 120, 260, 330
    rows = ["Brang home: The Lowdown", "Brang home: Tang wordmark", "Wallpaper & theme", "Wrangle workspaces", "Home Shebang"]
    PH = 8 + 22 + len(rows) * 36 + 8
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    tt(b, f, "HOME", PX + 14, PY + 10, PW - 28, BODY, 10, t["dim"])
    for i, lab in enumerate(rows):
        yy = PY + 30 + i * 36
        if lab.startswith("Add"): b.text(f, "+", PX + 16, yy + 6, SUBF, 18, t["accent"])
        tt(b, f, lab, PX + 44, yy + 9, PW - 58, SUBF, 15, t["text"])
    hint(b, f, t, W / 2, 250, "Long-press empty home space")
    gbar(b, f, t); theme_tag(b, f, t, "Chevron · home edit menu")


def p6_weather_optin(b, x, y):
    t = THEMES["Steel Dark"]; f = wallpaper(b, "Steel Dark", x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.rect(f, 16, 150, W - 32, 520, t["surface"], 24, stroke=t["text"], shadow=(t["accent"], 4, 4))
    g_cloud(b, f, 36, 172, t["accent"], k=1.3)
    b.text(f, "The lowdown on weather", 76, 176, SUBF, 19, t["text"])
    b.text(f, "Off till you say so. No GPS, no account, no tracking.", 36, 222, BODY, 11.5, t["dim"], w=W - 72)
    rows = [("Location", "Berlin  ▾", "Your city stays on this phone. Only its coordinates go out."),
            ("Provider", "Open-Meteo  ▾", "Keyless open API. Sends lat, lon, units. Nothang that's you."),
            ("Refresh", "Every 2 h, unmetered  ▾", "WorkManager: only while chargin' or unmetered. Never wakes the phone."),
            ("Units", "°C  ▾", "")]
    yy = 262
    for lab, val, sub in rows:
        b.text(f, lab, 36, yy, SUBF, 15, t["text"])
        b.rect(f, W - 36 - 170, yy - 6, 170, 32, t["muted"], 16); tt(b, f, val, W - 36 - 160, yy + 1, 150, BODY, 12.5, t["text"])
        if sub: b.text(f, sub, 36, yy + 32, BODY, 10.5, t["dim"], w=W - 72)
        yy += 76 if sub else 52
    b.rect(f, 36, 610, (W - 84) / 2, 40, t["muted"], 20); b.text(f, "Not now", 36, 621, SUBF, 14, t["text"], w=(W - 84) / 2, align="center")
    b.rect(f, 48 + (W - 84) / 2, 610, (W - 84) / 2, 40, t["accent"], 20); b.text(f, "Turn on", 48 + (W - 84) / 2, 621, SUBF, 14, t["bg"], w=(W - 84) / 2, align="center")
    gbar(b, f, t); theme_tag(b, f, t, "Topo · weather opt-in")


def p6_weather_sheet(b, x, y):
    """Tap the lowdown weather → this sheet (Context menu card style, bottom sheet).
    Sizes on the size rule; text on the ramp (H1 / H4 / P / Details)."""
    t, f = p6_home(b, "Stone Light", x, y, tag="weather sheet", weather=True)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55)                                  # scrim, tap closes
    sy = H - 456
    b.rect(f, 0, sy, W, 456 + 32, t["surface"], 24, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    b.rect(f, W / 2 - 16, sy + 8, 32, 4, t["dim"], 2)                             # grab handle
    # now: icon + temperature (H1) + condition (H4)
    g_cloud(b, f, 24, sy + 36, t["accent"], k=1.6)
    b.text(f, "14°", 72, sy + 28, DISP, 34, t["text"])
    b.text(f, "A few thangs up there", 160, sy + 40, SUBF, 16, t["text"])
    b.text(f, "Feels like 12° · High 16° · Low 8°", 24, sy + 88, BODY, 12, t["dim"])
    # hourly strip: 6 × 48 dp cells (time, glyph, temp)
    hy = sy + 120; cw = (W - 48) / 6
    b.rect(f, 16, hy - 8, W - 32, 112, t["bg"], 16)
    for i, (hr, tp) in enumerate((("Right now", "14°"), ("15", "15°"), ("16", "16°"), ("17", "15°"), ("18", "13°"), ("19", "11°"))):
        cx = 24 + i * cw
        if i == 0: b.rect(f, cx + 2, hy - 2, cw - 4, 100, t["muted"], 12)
        b.text(f, hr, cx, hy + 6, BODY, 10, t["dim"], w=cw, align="center")
        g_cloud(b, f, cx + cw / 2 - 12, hy + 30, t["text"], k=0.9)
        b.text(f, tp, cx, hy + 66, SUBF, 16, t["text"], w=cw, align="center")
    # rows: open the weather app; settings
    ry = hy + 128
    for lab, sub in (("Open weather app", "Breezy Weather"), ("Tweak that thang", "Berlin · Open-Meteo · every 2 h")):
        b.text(f, lab, 24, ry, SUBF, 16, t["text"]); b.text(f, sub, 24, ry + 22, BODY, 10, t["dim"])
        b.path(f, [(W - 36, ry + 4), (W - 28, ry + 12), (W - 36, ry + 20)], t["text"], 2)
        ry += 56
    b.text(f, "Rang in 12 min ago · Open-Meteo", 24, ry + 4, BODY, 10, t["dim"])
    gbar(b, f, t); theme_tag(b, f, t, "Chevron · weather details sheet")


def p6_icon_style(b, x, y, style, name="Steel Dark"):
    t = THEMES[name] if name in THEMES else THEMES[name]
    if name in THEMES: f = wallpaper(b, name, x, y)
    else:
        f = b.frame(f"icons {style}", x, y, W, H, t["bg"], clip=True); wp_omarchy(b, f, t)
    wordmark(b, f, t, 24, 70); lowdown(b, f, t, 196, GL_FULL, weather="14°")
    if style == "pack":
        for i, a in enumerate(HOME8):
            cx = 12 + CELL_W * (i % 4 + 0.5); tp = DOCK_Y - 14 - 2 * CELL_H + (i // 4) * CELL_H
            if i in (6,):  # not covered by the pack → tinted fallback
                tinted_icon(b, f, t, cx, tp, ICON, a); b.rect(f, cx + ICON / 2 - 10, tp - 4, 14, 14, t["hl"], 7)
            else:
                b.ell(f, cx, tp + ICON / 2, ICON / 2, t["text"], shadow=(t["accent"], 2, 2))
                b.path(f, [(cx - 12, tp + ICON / 2 + 6), (cx, tp + ICON / 2 - 10), (cx + 12, tp + ICON / 2 + 6)], t["bg"], 2.2)
            label_chip(b, f, t, cx, tp + ICON + 6, a)
        dock_n(b, f, t, 5, style="tinted")
        hint(b, f, t, W / 2, 300, "Pack: Arcticons · dot = not covered, tinted")
    else:
        bundle_home(b, f, t, HOME8, "tinted" if style == "tinted" else "letter")
        dock_n(b, f, t, 5, style="tinted" if style == "tinted" else "letter")
        hint(b, f, t, W / 2, 300, {"tinted": "Tinted: monochrome adaptive layer, theme accent", "original": "Original app icons"}[style])
    pill(b, f, t, SEARCH_Y4)
    gbar(b, f, t); theme_tag(b, f, t, f"icons · {style}")


def p6_pack_picker(b, x, y):
    t = THEMES["Craft Dark"]
    f = b.frame("Icon style picker", x, y, W, H, t["bg"], clip=True); wp_omarchy(b, f, t)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.45)
    top = 240
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    b.text(f, "Icon Gang", 24, top + 22, SUBF, 20, t["text"])
    rows = [("Original", "Icons as they came", None, False), ("Tinted", "Monochrome layer in the theme accent · 92 % have one", None, True),
            ("Arcticons", "Icon pack · covers 41 / 48 apps", 85, False), ("Lawnicons", "Icon pack · covers 37 / 48 apps", 77, False)]
    yy = top + 66
    for nm, d, cov, sel in rows:
        b.rect(f, 16, yy, W - 32, 74, t["bg"] if not sel else t["muted"], 18, stroke=t["accent"] if sel else t["muted"], sw=2 if sel else 1)
        for k in range(3):
            cx = 44 + k * 34
            if nm == "Tinted": tinted_icon(b, f, t, cx, yy + 22, 28, "SMV"[k])
            elif nm == "Original": b.rect(f, cx - 14, yy + 22, 28, 28, [t["accent"], t["accent2"], t["hl"]][k], 8)
            else: b.ell(f, cx, yy + 36, 14, t["text"])
        b.text(f, nm, 150, yy + 14, SUBF, 15, t["text"])
        tt(b, f, d, 150, yy + 36, W - 32 - 150 - 16, BODY, 10.5, t["dim"])
        if cov: b.rect(f, 150, yy + 56, (W - 200) * cov / 100, 4, t["accent"], 2); b.rect(f, 150 + (W - 200) * cov / 100, yy + 56, (W - 200) * (100 - cov) / 100, 4, t["muted"], 2)
        yy += 84
    b.text(f, "Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted.", 24, yy + 6, BODY, 10.5, t["dim"], w=W - 48)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "icon style picker")


def p6_spec(b, x, y):
    f = b.frame("Phase 6 spec", x, y, 412, 892, P["paper"])
    b.text(f, "Phase 6 — The Lowdown + icons", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("Lowdown", "Modelled on Google's The Lowdown: plain text on the wallpaper (no chips, no card), left-aligned under the wordmark. Just text and a few icons; only a thin text shadow in bg for legibility, no background or gradient. Line 1 = headline: the date, or an upcoming event (within 1 h: 'Standup in 25 min'); weather inline after a divider. Line 2 = one quiet line: event time/place, next alarm (within 12 h), battery only when low or charging. Each line ellipsizes; nothing wraps."),
        ("Taps", "Date → calendar app (today); event → that event (CalendarContract URI); battery → battery settings; alarm → clock app; weather → details sheet."),
        ("Remove / add", "Long-press the lowdown → Lowdown settings · Weather… · Remove lowdown. Re-add from the home edit menu (long-press empty home). `lowdown = false` in config hides it."),
        ("Updates (no wake-ups)", "Only while home is visible: ACTION_TIME_TICK for the clock; CalendarProvider ContentObserver (READ_CALENDAR, asked on first enable); AlarmManager.getNextAlarmClock() + NEXT_ALARM_CLOCK_CHANGED; battery from the sticky ACTION_BATTERY_CHANGED on resume and its broadcast while visible. Nothing runs when the screen is off."),
        ("Weather", "Opt-in sheet: typed city (no GPS), Open-Meteo (keyless), WorkManager every 2 h on charging/unmetered only, cached; the lowdown shows the cached value and its age when stale."),
        ("Icons", "Icon style per theme bundle: Original; Tinted = adaptive icon's monochrome layer (API 33) on a surface tile in accent, letter glyph fallback; Icon pack = ADW/Nova appfilter, uncovered apps fall back to Tinted (marked)."),
        ("Exit", "Battery stats show no Tang wake-ups or background work from the lowdown over a day; weather work only on charging/unmetered."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= Phase 7: Feed (−1 page, Pixel Discover-style) =================
ARTICLES = [
    ("Ars Technica", "2 h", "The quiet return of the RSS reader", "Tech", True, True),
    ("LWN.net", "4 h", "A deep look at the new Rust-based Android graphics stack", "Tech", True, False),
    ("The Verge", "5 h", "Why every phone maker is rethinking the home screen this year", "Tech", False, True),
    ("Kottke", "6 h", "Seventy years of supermarket typography", "Design", False, False),
    ("NASA Breaking News", "8 h", "Europa Clipper completes its second gravity assist", "Science", True, True),
    ("Low-tech Magazine", "1 d", "How to build a solar-powered website", "Design", False, False),
]


def thumb(b, f, t, x, y, w, h, seed, radii=None):
    """Placeholder article image: geometric blocks in the theme palette."""
    rnd = random.Random(seed)
    cols = [t["accent"], t["accent2"], t["muted"], t["hl"], t["dim"]]
    fr = b.frame("image", x, y, w, h, cols[seed % 5], parent=f, clip=True, radii=radii)
    for k in range(5):
        cx, cy, r = rnd.random() * w, rnd.random() * h, (0.25 + rnd.random() * 0.5) * h
        b.ell(fr, cx, cy, r, cols[(seed + k + 1) % 5])
    b.rect(fr, 0, h * 0.62, w, h * 0.12, t["bg"], opacity=0.25)
    return fr


def feed_header(b, f, t, y=48, sel=0, tags=("All", "Tech", "News", "Design", "Science")):
    stext(b, f, t, "Feed", 24, y, DISP, 34)
    b.text(f, "rang in 4 min ago", 26, y + 50, BODY, 11, t["dim"])
    # refresh + manage glyphs (top right)
    sx_ = W - 100   # sort / algorithm button
    b.ell(f, sx_, y + 22, 16, t["surface"], stroke=t["text"], sw=1.5)
    for k_, wl in enumerate((14, 10, 6)): b.path(f, [(sx_ - 7, y + 16 + k_ * 6), (sx_ - 7 + wl, y + 16 + k_ * 6)], t["text"], 1.8)
    rx = W - 64
    b.ell(f, rx, y + 22, 16, t["surface"], stroke=t["text"], sw=1.5)
    b.path(f, [(rx + 7, y + 16), (rx + 6, y + 27), (rx - 4, y + 30), (rx - 8, y + 22), (rx - 4, y + 14), (rx + 4, y + 13)], t["text"], 1.8)
    b.path(f, [(rx + 2, y + 10), (rx + 5, y + 13), (rx + 1, y + 16)], t["text"], 1.8)
    mx = W - 28
    b.ell(f, mx, y + 22, 16, t["surface"], stroke=t["text"], sw=1.5)
    b.path(f, [(mx, y + 14), (mx, y + 30)], t["text"], 2); b.path(f, [(mx - 8, y + 22), (mx + 8, y + 22)], t["text"], 2)
    cx = 24
    for i, tg in enumerate(tags):
        w = len(tg) * 8.2 + 26
        b.rect(f, cx, y + 74, w, 30, t["text"] if i == sel else t["surface"], 15, stroke=t["text"], sw=1.5)
        b.text(f, tg, cx, y + 81, BODY, 12.5, t["bg"] if i == sel else t["text"], w=w, align="center")
        cx += w + 8
    return y + 118


def hero_card(b, f, t, x, y, w, art, seed):
    src, age, title, tag, unread, img = art
    h = 286
    b.rect(f, x, y, w, h, t["surface"], 22, stroke=t["text"], shadow=(t["accent"], 4, 4))
    thumb(b, f, t, x + 2, y + 2, w - 4, 166, seed, radii=(20, 20, 0, 0))   # card radius 22 − 2 inset
    b.rect(f, x + 2, y + 168, w - 4, 2, t["text"], opacity=0.3)
    if unread: b.ell(f, x + 20, y + 192, 4.5, t["accent"])
    b.text(f, src + " · " + age, x + 32, y + 184, BODY, 11.5, t["dim"])
    b.text(f, title, x + 18, y + 206, SUBF, 19, t["text"] if unread else t["dim"], w=w - 36)
    for k in range(3): b.ell(f, x + w - 24, y + 186 + k * 5, 1.5, t["dim"])
    return y + h


def compact_card(b, f, t, x, y, w, art, seed, pressed=False):
    src, age, title, tag, unread, img = art
    h = 128   # 36 top + 3 H4 lines × 24 + 16 bottom padding
    b.rect(f, x, y, w, h, t["muted"] if pressed else t["surface"], 18, stroke=t["text"], shadow=(t["accent"], 3, 3))
    tw = w - 36 - (88 if img else 0)
    if unread: b.ell(f, x + 20, y + 22, 4, t["accent"])
    tt(b, f, src + " · " + age, x + 32, y + 15, tw - 14, BODY, 11, t["dim"])
    col = t["text"] if unread else t["dim"]
    b.text(f, title, x + 18, y + 36, SUBF, 15, col, w=tw)
    if img: thumb(b, f, t, x + w - 90, y + 12, 76, 72, seed)
    for k in range(3): b.ell(f, x + w - (100 if img else 22), y + 18 + k * 5, 1.4, t["dim"])
    return y + h


def feed_page(b, f, t, sel=0, pressed=None, dim_from=None):
    y = feed_header(b, f, t, sel=sel)
    clip = b.frame("feed (scrolls)", 0, y, W, H - 24 - y, "#00000000", parent=f, clip=True)
    yy = 8
    yy = hero_card(b, clip, t, 16, yy, W - 32, ARTICLES[0], 3) + 14
    for i, a in enumerate(ARTICLES[1:]):
        yy = compact_card(b, clip, t, 16, yy, W - 32, a, i + 7, pressed=(pressed == i + 1)) + 12
    return y


def feed_frame(b, name, x, y, tag, draw_tag=False, **kw):
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = b.frame(f"Feed · {tag}", x, y, W, H, t["bg"], clip=True)
    feed_page(b, f, t, **kw)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    if draw_tag: theme_tag(b, f, t, f"feed · {tag}")
    return t, f


def p7_swipe(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Feed · swipe in", x, y, W, H, t["bg"], clip=True)
    split = 250
    home = b.frame("home sliding right", split, 0, W, H, t["bg"], parent=f, clip=True)
    sub = b.frame("wp", 0, 0, W, H, t["bg"], parent=home, clip=True); wp_fill(b, sub, "Stone Light")
    wordmark(b, home, t, 24, 70); lowdown(b, home, t, 196, GL_FULL)
    feedf = b.frame("feed sliding in", split - W, 0, W, H, t["bg"], parent=f, clip=True)
    feed_page(b, feedf, t)
    b.rect(f, split - 2, 0, 3, H, t["text"], opacity=0.35)
    b.ell(f, split + 60, 470, 22, t["text"], opacity=0.25)
    b.path(f, [(split + 30, 470), (split + 120, 470)], t["accent"], 3)
    b.path(f, [(split + 108, 462), (split + 120, 470), (split + 108, 478)], t["accent"], 3)
    hint(b, f, t, W / 2, 620, "Right swipe on empty home or the lowdown")
    theme_tag(b, f, t, "swipe to −1 feed")


def p7_longpress(b, x, y):
    t, f = feed_frame(b, "Steel Dark", x, y, "long-press item", draw_tag=True, pressed=2)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5, name="scrim")
    # re-draw the pressed card above the scrim
    ay = 48 + 118 + 8 + 286 + 14 + 128 + 12
    compact_card(b, f, t, 16, ay, W - 32, ARTICLES[2], 8, pressed=True)
    PX, PW = 40, 232; rows = [("open", "Mark unread"), ("open", "Open in browser"), ("open", "Share"), ("hide", "Shush that thang")]
    PH = 8 + 22 + len(rows) * 36 + 8; PY = ay - 10 - PH
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.path(f, [(PX + 28, PY + PH - 2), (PX + 36, PY + PH + 7), (PX + 44, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    tt(b, f, "THE VERGE", PX + 14, PY + 10, PW - 28, BODY, 10, t["dim"])
    for i, (ic, lab) in enumerate(rows):
        yy = PY + 30 + i * 36
        ICONS[ic](b, f, PX + 12, yy + 6, t["text"])
        tt(b, f, lab, PX + 44, yy + 9, PW - 58, SUBF, 15, t["text"])
    haptic(b, f, t, 16, ay + 110, "LONG_PRESS")


def p7_reader(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Feed · reader", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "Ars Technica", 46, 62, BODY, 12.5, t["dim"])
    b.rect(f, W - 136, 56, 116, 30, t["surface"], 15, stroke=t["text"], sw=1.5)
    b.text(f, "Open in Vanadium", W - 136, 63, BODY, 10.5, t["text"], w=116, align="center")
    thumb(b, f, t, 20, 104, W - 40, 190, 3)
    b.text(f, "The quiet return of the RSS reader", 22, 312, SUBF, 26, t["text"], w=W - 44)
    b.text(f, "Ars Technica · 2 h · 6 min read", 22, 386, BODY, 11.5, t["dim"])
    para = "Readability-extracted text in DM Mono, themed with the workspace's colours. No remote scripts run; images load lazily and can be turned off per feed. Links open in Vanadium. Nothing is prefetched."
    for k in range(3):
        b.text(f, para, 22, 420 + k * 120, BODY, 13.5, t["text"], w=W - 44)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · reader view")


def sheet(b, f, t, top, title, sub=None):
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    b.text(f, title, 24, top + 24, SUBF, 20, t["text"])
    if sub: b.text(f, sub, 24, top + 54, BODY, 11, t["dim"], w=W - 48)


def field(b, f, t, x, y, w, text_, placeholder=False):
    b.rect(f, x, y, w, 48, t["text"], 24, shadow=(t["accent"], 3, 3))
    tt(b, f, text_ + ("" if placeholder else "▏"), x + 18, y + 14, w - 36, BODY, 14, t["dim"] if placeholder else t["bg"])


def btn(b, f, t, x, y, w, label, primary=True):
    b.rect(f, x, y, w, 42, t["accent"] if primary else t["muted"], 21)
    b.text(f, label, x, y + 11, SUBF, 14, t["bg"] if primary else t["text"], w=w, align="center")


def p7_add_menu(b, x, y):
    t, f = feed_frame(b, "Stone Light", x, y, "add")
    sheet(b, f, t, 430, "Feed the feed")
    rows = [("Add a feed by URL", "Paste a site or feed address; Tang sniffs out the feed"),
            ("Browse curated lists", "Community lists on GitHub, fetched only when you ask"),
            ("Add a list from Git", "Any GitHub / GitLab / Codeberg repo or OPML URL"),
            ("Import OPML file", "Brang it from another reader")]
    yy = 486
    for i, (a, d) in enumerate(rows):
        b.rect(f, 16, yy, W - 32, 72, t["bg"], 18, stroke=t["text"], sw=1.5)
        b.text(f, "+" if i == 0 else ("↗" if i == 1 else ("⑂" if i == 2 else "↥")), 30, yy + 18, SUBF, 22, t["accent"])
        b.text(f, a, 66, yy + 14, SUBF, 15, t["text"]); tt(b, f, d, 66, yy + 38, W - 32 - 66 - 12, BODY, 11, t["dim"])
        yy += 82
    theme_tag(b, f, t, "feed · add menu")


def p7_add_url(b, x, y):
    t, f = feed_frame(b, "Steel Dark", x, y, "add by URL")
    sheet(b, f, t, 200, "Add a feed by URL", "Site or feed address. HTTPS only. No sketchy shit.")
    field(b, f, t, 16, 276, W - 32, "lwn.net")
    b.text(f, "FOUND ON THIS SITE", 24, 346, BODY, 10, t["dim"], ls=2)
    found = [("LWN.net headlines", "lwn.net/headlines/rss · Atom", True), ("LWN.net features only", "lwn.net/headlines/Features · RSS", False)]
    yy = 366
    for nm, url, on in found:
        b.rect(f, 16, yy, W - 32, 64, t["bg"], 16, stroke=t["accent"] if on else t["text"], sw=2 if on else 1.5)
        b.ell(f, 40, yy + 32, 9, t["accent"] if on else "none", stroke=t["text"], sw=1.5)
        b.text(f, nm, 60, yy + 12, SUBF, 15, t["text"]); tt(b, f, url, 60, yy + 36, W - 32 - 60 - 12, BODY, 11, t["dim"])
        yy += 74
    b.text(f, "SNEAK PEEK", 24, yy + 6, BODY, 10, t["dim"], ls=2)
    for k, a in enumerate(ARTICLES[1:4]):
        tt(b, f, "· " + a[2], 24, yy + 26 + k * 24, W - 48, BODY, 12, t["text"])
    b.text(f, "Tag", 24, yy + 112, SUBF, 15, t["text"])
    b.rect(f, W - 24 - 140, yy + 104, 140, 32, t["muted"], 16); b.text(f, "Tech  ▾", W - 24 - 140, yy + 111, BODY, 12.5, t["text"], w=140, align="center")
    btn(b, f, t, 16, H - 84, W - 32, "Subscribe")
    theme_tag(b, f, t, "feed · add by URL")


CURATED = [
    ("plenaryapp/awesome-rss-feeds", "Country and category OPMLs", ["Tech · 34", "News · 41", "Science · 18", "Design · 12", "Gaming · 20"]),
    ("kilimchoi/engineering-blogs", "Engineering blogs OPML", ["Companies · 400+", "Individuals · 200+"]),
    ("yours: codeberg.org/me/feeds", "my-feeds.opml · added from Git", ["Friends · 9", "Local · 6"]),
]


def p7_curated(b, x, y):
    t, f = feed_frame(b, "Stone Light", x, y, "curated lists")
    sheet(b, f, t, 120, "Browse lists", "Fetched from raw.githubusercontent.com / your Git host only while this sheet's open. Nothang else goes out.")
    yy = 214
    for repo, desc, cats in CURATED:
        mine = repo.startswith("yours")
        h = 70 + ((len(cats) + 2) // 3) * 36
        b.rect(f, 16, yy, W - 32, h, t["bg"], 18, stroke=t["accent"] if mine else t["text"], sw=2 if mine else 1.5, shadow=(t["accent"], 3, 3))
        tt(b, f, repo, 30, yy + 14, W - 32 - 28, SUBF, 15, t["text"]); tt(b, f, desc, 30, yy + 38, W - 32 - 28, BODY, 11, t["dim"])
        cx, cy = 30, yy + 62
        for c in cats:
            w = len(c) * 7.4 + 24
            if cx + w > W - 30: cx = 30; cy += 36
            b.rect(f, cx, cy, w, 28, t["surface"], 14, stroke=t["text"], sw=1.2)
            b.text(f, c, cx, cy + 6, BODY, 11.5, t["text"], w=w, align="center")
            cx += w + 8
        yy += h + 14
    b.rect(f, 16, yy, W - 32, 52, "none", 18, stroke=t["text"], sw=1.5)
    b.text(f, "+  Brang a list from Git…", 16, yy + 16, SUBF, 15, t["text"], w=W - 32, align="center")
    theme_tag(b, f, t, "feed · curated lists")


def p7_list_detail(b, x, y):
    t, f = feed_frame(b, "Steel Dark", x, y, "list detail")
    sheet(b, f, t, 120, "Tech · 34 feeds", "plenaryapp/awesome-rss-feeds · tech.opml")
    rows = [("Ars Technica", "arstechnica.com", False, True), ("The Verge", "theverge.com", False, True), ("Hacker News: Front Page", "hnrss.org", True, False),
            ("LWN.net", "lwn.net", False, True), ("TechCrunch", "techcrunch.com", False, False), ("Engadget", "engadget.com", False, False),
            ("Wired", "wired.com", True, False), ("MIT Technology Review", "technologyreview.com", True, False)]
    yy = 196
    b.rect(f, 16, yy, W - 32, 40, t["muted"], 20); b.text(f, "Grab the whole gang", 32, yy + 11, SUBF, 14, t["text"]); b.text(f, "3 picked", W - 130, yy + 12, BODY, 11.5, t["dim"])
    yy += 52
    clip = b.frame("list (scrolls)", 16, yy, W - 32, H - 100 - yy, "#00000000", parent=f, clip=True)
    for i, (nm, host, sel, sub) in enumerate(rows):
        ry = i * 56
        b.rect(clip, 0, ry, W - 32, 48, t["bg"], 14, stroke=t["accent"] if sel else t["muted"], sw=1.5)
        b.rect(clip, 14, ry + 14, 20, 20, t["accent"] if sel else (t["muted"] if sub else "none"), 6, stroke=t["dim"] if sub else t["text"], sw=1.5)
        if sel or sub: b.path(clip, [(18, ry + 24), (23, ry + 29), (30, ry + 19)], t["bg"] if sel else t["dim"], 2)
        tt(b, clip, nm, 46, ry + 8, W - 32 - 46 - 110, SUBF, 14, t["text"]); tt(b, clip, host, 46, ry + 28, W - 32 - 46 - 110, BODY, 10.5, t["dim"])
        if sub: b.text(clip, "hangin' on", W - 32 - 100, ry + 16, BODY, 10.5, t["accent"])
    btn(b, f, t, 16, H - 84, W - 32, "Brang in 3 · tag Tech")
    theme_tag(b, f, t, "feed · list detail")


def p7_add_git(b, x, y):
    t, f = feed_frame(b, "Stone Light", x, y, "add list from Git")
    sheet(b, f, t, 200, "Add a list from Git", "GitHub, GitLab, Codeberg or any HTTPS Git host. Tang reads the repo's .opml files (or a direct OPML URL).")
    field(b, f, t, 16, 290, W - 32, "codeberg.org/me/feeds")
    b.text(f, "FOUND IN THIS REPO", 24, 360, BODY, 10, t["dim"], ls=2)
    files = [("my-feeds.opml", "2 groups · 15 feeds", True), ("archive/old.opml", "1 group · 40 feeds", False)]
    yy = 380
    for nm, d, on in files:
        b.rect(f, 16, yy, W - 32, 60, t["bg"], 16, stroke=t["accent"] if on else t["text"], sw=2 if on else 1.5)
        b.rect(f, 30, yy + 20, 20, 20, t["accent"] if on else "none", 6, stroke=t["text"], sw=1.5)
        b.text(f, nm, 62, yy + 10, SUBF, 15, t["text"]); b.text(f, d, 62, yy + 34, BODY, 11, t["dim"])
        yy += 70
    b.text(f, "Keep in sync", 24, yy + 12, SUBF, 15, t["text"]); toggle(b, f, t, W - 24 - 36, yy + 12, True)
    b.text(f, "Re-reads the list when you open Browse lists, never behind your back. New feeds get offered, never slipped in.", 24, yy + 42, BODY, 10.5, t["dim"], w=W - 48)
    btn(b, f, t, 16, H - 84, W - 32, "Add list")
    theme_tag(b, f, t, "feed · add list from Git")


def p7_manage(b, x, y):
    t = THEMES["Steel Dark"]
    f = b.frame("Feed · manage", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "Your feed gang", 46, 58, SUBF, 22, t["text"])
    b.text(f, "23 feeds · 3 lists", 46, 90, BODY, 11.5, t["dim"])
    groups = [("Tech", [("Ars Technica", "2 h ago", None), ("LWN.net", "4 h ago", None), ("The Verge", "shushed", "mute")]),
              ("Design", [("Kottke", "6 h ago", None), ("Low-tech Magazine", "busted: TLS · last ok 3 d", "err")]),
              ("Science", [("NASA Breaking News", "8 h ago", None)])]
    yy = 126
    for g, feeds in groups:
        b.text(f, g.upper(), 24, yy, BODY, 10, t["accent"], ls=2); yy += 18
        for nm, st, kind in feeds:
            b.rect(f, 16, yy, W - 32, 52, t["surface"], 14, stroke=t["accent2"] if kind == "err" else t["text"], sw=1.5)
            tt(b, f, nm, 30, yy + 8, W - 32 - 30 - 60, SUBF, 14, t["dim"] if kind == "mute" else t["text"])
            tt(b, f, st, 30, yy + 28, W - 32 - 30 - 60, BODY, 10.5, t["accent2"] if kind == "err" else t["dim"])
            for k in range(3): b.ell(f, W - 40, yy + 18 + k * 5, 1.4, t["dim"])
            yy += 60
        yy += 8
    b.text(f, "LISTS", 24, yy, BODY, 10, t["accent"], ls=2); yy += 18
    for nm, d in (("plenaryapp/awesome-rss-feeds", "3 feeds from this list"), ("codeberg.org/me/feeds", "in sync · 15 feeds")):
        b.rect(f, 16, yy, W - 32, 52, t["surface"], 14, stroke=t["text"], sw=1.5)
        tt(b, f, nm, 30, yy + 8, W - 80, SUBF, 14, t["text"]); tt(b, f, d, 30, yy + 28, W - 80, BODY, 10.5, t["dim"])
        yy += 60
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · manage")


def p7_states(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Feed · states", x, y, W, H, t["bg"], clip=True)
    yy = feed_header(b, f, t)
    for title_, sub, cta in (("Not a dang feed yet", "Add one by URL, pick from a curated list, or brang your own list from Git.", "Feed the feed"),
                             ("Offline · showin' the stash", "Last rang in 2 h ago. Pull to retry when you're back online.", None),
                             ("Low-tech Magazine can't be reached", "TLS error · last worked 3 days ago · tryin' again, slower each time", "Tweak that thang")):
        h = 112 if cta else 82
        b.rect(f, 16, yy + 8, W - 32, h, t["surface"], 18, stroke=t["text"], shadow=(t["accent"], 3, 3))
        b.text(f, title_, 32, yy + 22, SUBF, 16, t["text"], w=W - 64)
        b.text(f, sub, 32, yy + 46, BODY, 11.5, t["dim"], w=W - 64)
        if cta: b.rect(f, 32, yy + h - 34, len(cta) * 8 + 30, 30, t["accent"], 15); b.text(f, cta, 32, yy + h - 27, BODY, 12, t["bg"], w=len(cta) * 8 + 30, align="center")
        yy += h + 16
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · empty / offline / error")


def p7_spec(b, x, y):
    f = b.frame("Phase 7 spec", x, y, 412, 892, P["paper"])
    b.text(f, "Phase 7 — Feed (−1 page)", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("Layout", "Modelled on Pixel's Discover page: pinned header (title, last updated, refresh, add) + tag chips; a large hero card with image, then compact cards (title left, thumbnail right). tang-ui cards; colours from the current workspace's theme."),
        ("Open / close", "Right swipe on empty home or the lowdown slides the feed in from the left; left swipe / Back returns; HOME follows the HOME contract. Swipes starting on icons never open it."),
        ("Items", "Unread = accent dot + text colour; read = text_dim. Titles wrap to 3 lines in cards, one line elsewhere; source · age in DM Mono. Long-press: Mark unread · Open in browser · Share · Mute feed."),
        ("Add", "+ opens: Add a feed by URL (auto-discovers feeds on a site, preview, tag) · Browse curated lists · Add a list from Git · Import OPML."),
        ("Curated lists", "Built-in sources are GitHub repos of OPML (e.g. plenaryapp/awesome-rss-feeds, kilimchoi/engineering-blogs). Categories → select feeds → add with a tag. Fetched from raw.githubusercontent.com only while the sheet is open."),
        ("Your lists", "Add any HTTPS Git repo (GitHub/GitLab/Codeberg…) or OPML URL; Tang reads its .opml files. 'Keep in sync' re-reads it only when you browse lists; new feeds are offered, never auto-added."),
        ("Manage", "Feeds by tag with status (age, muted, error + last success); lists with sync state."),
        ("States", "Empty, offline and per-feed errors are cards, never toasts."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= Feed algorithms =================
def slider_row(b, f, t, x, y, w, label, val, lo_lab="", hi_lab="", sub=None):
    b.text(f, label, x, y, SUBF, 14, t["text"])
    b.text(f, f"{val:.1f}" if isinstance(val, float) else str(val), x + w - 40, y, BODY, 12.5, t["accent"], w=40, align="right")
    ty = y + 30; frac = val if isinstance(val, float) else 0.5
    b.rect(f, x, ty - 3, w, 6, t["muted"], 3); b.rect(f, x, ty - 3, w * frac, 6, t["accent"], 3)
    b.ell(f, x + w * frac, ty, 10, t["text"], shadow=(t["accent"], 2, 2))
    if lo_lab: b.text(f, lo_lab, x, ty + 12, BODY, 10, t["dim"])
    if hi_lab: b.text(f, hi_lab, x + w - 120, ty + 12, BODY, 10, t["dim"], w=120, align="right")
    if sub: b.text(f, sub, x, ty + 12, BODY, 10, t["dim"], w=w)
    return ty + 34


def alg_picker(b, x, y):
    t, f = feed_frame(b, "Stone Light", x, y, "algorithm picker")
    sheet(b, f, t, 130, "Sort your feed", "Everythang gets scored on this phone. Nothang about your reading leaves it.")
    algs = [("Latest", "Newest first", False), ("Unread first", "Recency, read items sink", False),
            ("Balanced", "Rotates feeds so busy sites can't bury quiet ones", False), ("For you", "Read time + your tags, fading with age", True),
            ("Digest", "Top 5 per tag, twice a day", False), ("My rules", "custom.toml · 6 rules", False), ("focus.rhai", "Script · Phase 7.5", False)]
    yy = 222
    for nm, d, sel in algs:
        custom = nm in ("My rules", "focus.rhai")
        b.rect(f, 16, yy, W - 32, 64, t["muted"] if sel else t["bg"], 16, stroke=t["accent"] if sel else t["text"], sw=2 if sel else 1.2)
        b.ell(f, 40, yy + 32, 9, t["accent"] if sel else "none", stroke=t["text"], sw=1.5)
        b.text(f, nm, 62, yy + 12, SUBF, 15, t["text"]); tt(b, f, d, 62, yy + 36, W - 32 - 62 - 60, BODY, 10.5, t["dim"])
        if custom or sel: b.text(f, "Edit", W - 70, yy + 22, BODY, 12, t["accent"])
        yy += 72
    b.rect(f, 16, yy + 4, W - 32, 46, "none", 16, stroke=t["text"], sw=1.2)
    b.text(f, "+  New rules file  ·  Brang one in…", 16, yy + 18, SUBF, 14, t["text"], w=W - 32, align="center")
    theme_tag(b, f, t, "feed · algorithm picker")


def alg_weights(b, x, y):
    t = THEMES["Steel Dark"]; f = b.frame("Feed · For you weights", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "For you", 46, 58, SUBF, 22, t["text"]); b.text(f, "Weights · changes hit live", 46, 90, BODY, 11.5, t["dim"])
    x0, w0 = 28, W - 56; yy = 136
    yy = slider_row(b, f, t, x0, yy, w0, "Recency", 0.7, "older ok", "fresh only")
    yy = slider_row(b, f, t, x0, yy, w0, "Read ratio", 0.8, "ignore", "what I finish")
    yy = slider_row(b, f, t, x0, yy, w0, "Tag affinity", 0.6, "ignore", "my tags rule")
    yy = slider_row(b, f, t, x0, yy, w0, "Feed priority", 0.4, "", "")
    yy = slider_row(b, f, t, x0, yy, w0, "Diversity", 0.5, "", "max 3 in a row")
    yy = slider_row(b, f, t, x0, yy, w0, "Exploration", 0.1, "", "10 % random unread")
    b.rect(f, 16, yy + 4, W - 32, 92, t["surface"], 16, stroke=t["text"], sw=1.5)
    b.text(f, "SNEAK PEEK · top of your feed", 30, yy + 16, BODY, 10, t["dim"], ls=2)
    for k, a in enumerate(ARTICLES[:3]): tt(b, f, f"{k + 1}  {a[2]}", 30, yy + 36 + k * 18, W - 32 - 28, BODY, 11.5, t["text"])
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · weights")


def alg_why(b, x, y):
    t, f = feed_frame(b, "Stone Light", x, y, "why this")
    sheet(b, f, t, 330, "Why this thang's here", "LWN.net · A deep look at the new Rust-based Android graphics stack")
    parts = [("Tag affinity", "rust +2 · android +1", 0.62, True), ("Read ratio", "you finish 84 % of LWN", 0.48, True),
             ("Recency", "4 h old", 0.30, True), ("Diversity", "2nd LWN item today", 0.12, False), ("Exploration", "not picked", 0.0, None)]
    yy = 432
    for nm, d, v, pos in parts:
        b.text(f, nm, 24, yy, SUBF, 14, t["text"]); b.text(f, d, 24, yy + 20, BODY, 10.5, t["dim"])
        bx = 220; bw = W - 24 - bx
        b.rect(f, bx, yy + 8, bw, 10, t["muted"], 5)
        if pos is not None and v > 0: b.rect(f, bx, yy + 8, bw * v, 10, t["accent"] if pos else t["accent2"], 5)
        b.text(f, ("+" if pos else "−") + f"{v:.2f}" if pos is not None and v else "0", bx + bw - 44, yy + 22, BODY, 10.5, t["text"], w=44, align="right")
        yy += 52
    b.rect(f, 16, yy + 4, W - 32, 2, t["text"], opacity=0.25)
    b.text(f, "Score 1.28 · #2 of 312", 24, yy + 16, SUBF, 15, t["text"])
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Less of that thang", primary=False)
    btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Edit tags")
    theme_tag(b, f, t, "feed · why this")


def tag_chip(b, f, t, x, y, text_, kind):
    w = len(text_) * 7.6 + (44 if kind == "auto" else 28)
    if kind == "mine": b.rect(f, x, y, w, 30, t["accent"], 15); col = t["bg"]
    elif kind == "feed": b.rect(f, x, y, w, 30, t["surface"], 15, stroke=t["text"], sw=1.2); col = t["text"]
    else:
        b.rect(f, x, y, w, 30, "none", 15, stroke=t["accent"], sw=1.5); col = t["text"]
    b.text(f, text_, x + 14, y + 7, BODY, 12, col)
    if kind == "auto":
        b.text(f, "✓", x + w - 32, y + 6, BODY, 12, t["accent"]); b.text(f, "✕", x + w - 18, y + 6, BODY, 12, t["dim"])
    return w


def alg_tags(b, x, y):
    t = THEMES["Stone Light"]; f = b.frame("Feed · article tags", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2); b.text(f, "NASA Breaking News", 46, 62, BODY, 12.5, t["dim"])
    thumb(b, f, t, 20, 100, W - 40, 150, 5)
    b.text(f, "Europa Clipper completes its second gravity assist", 22, 266, SUBF, 21, t["text"], w=W - 44)
    b.text(f, "read 3:40 of ~4:10 · read ratio 0.88", 22, 332, BODY, 11.5, t["accent"])
    sheet_top = 380
    b.rect(f, 0, sheet_top, W, H - sheet_top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, sheet_top + 8, 36, 4, t["dim"], 2)
    b.text(f, "Tags", 24, sheet_top + 24, SUBF, 20, t["text"])
    groups = [("YOURS", "mine", ["space", "science-long-reads"]), ("FROM THE FEED", "feed", ["Missions", "Europa"]),
              ("SUGGESTED · keyword extraction", "auto", ["Europa Clipper", "gravity assist", "Mars flyby", "Jupiter"])]
    yy = sheet_top + 64
    for g, kind, tags in groups:
        b.text(f, g, 24, yy, BODY, 10, t["dim"], ls=2); yy += 20
        cx = 24
        for tg in tags:
            wv = len(tg) * 7.6 + (44 if kind == "auto" else 28)
            if cx + wv > W - 24: cx = 24; yy += 38
            cx += tag_chip(b, f, t, cx, yy, tg, kind) + 8
        yy += 50
    b.rect(f, 24, yy - 6, W - 48, 44, t["text"], 22, shadow=(t["accent"], 3, 3))
    b.text(f, "+ add a tag…", 44, yy + 7, BODY, 13, t["dim"])
    b.text(f, "Suggestions come from the article text (YAKE / TF-IDF over your library), never a server. ✓ keeps one as your tag.", 24, yy + 50, BODY, 10.5, t["dim"], w=W - 48)
    theme_tag(b, f, t, "feed · article tags")


def alg_tag_weights(b, x, y):
    t = THEMES["Steel Dark"]; f = b.frame("Feed · tag weights", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "Your tags", 46, 58, SUBF, 22, t["text"]); b.text(f, "How hard each hangs in For you, rules and scripts", 46, 90, BODY, 11.5, t["dim"])
    rows = [("rust", 2, 41), ("android", 1, 63), ("space", 2, 18), ("science-long-reads", 1, 9), ("release-notes", 0, 27),
            ("crypto", -3, 12), ("rumours", -2, 30), ("sports", -1, 5)]
    yy = 130
    for nm, wv, n in rows:
        b.rect(f, 16, yy, W - 32, 58, t["surface"], 16, stroke=t["text"], sw=1.2)
        tt(b, f, nm, 30, yy + 10, 180, SUBF, 15, t["text"]); b.text(f, f"{n} articles", 30, yy + 32, BODY, 10.5, t["dim"])
        sx = W - 32 - 130
        b.rect(f, sx, yy + 13, 120, 32, t["muted"], 16)
        b.text(f, "−", sx + 8, yy + 17, SUBF, 18, t["text"]); b.text(f, "+", sx + 96, yy + 17, SUBF, 18, t["text"])
        b.text(f, f"{wv:+d}" if wv else "0", sx + 30, yy + 19, SUBF, 15, t["accent"] if wv > 0 else (t["accent2"] if wv < 0 else t["dim"]), w=60, align="center")
        yy += 66
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · tag weights")


def code_card(b, f, t, x, y, w, lines, h=None):
    h = h or 26 + len(lines) * 20
    b.rect(f, x, y, w, h, t["bg"], 14, stroke=t["text"], sw=1.5)
    for i, (txt_, kind) in enumerate(lines):
        col = {"c": t["dim"], "k": t["accent"], "s": t["accent2"], "": t["text"]}[kind]
        b.text(f, f"{i + 1:>2}", x + 10, y + 13 + i * 20, BODY, 11, t["dim"])
        tt(b, f, txt_, x + 36, y + 13 + i * 20, w - 48, BODY, 12, col)
    return y + h


def alg_rules(b, x, y):
    t = THEMES["Stone Light"]; f = b.frame("Feed · rules editor", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "My rules", 46, 58, SUBF, 22, t["text"]); b.text(f, "custom.toml · runs top to bottom", 46, 90, BODY, 11.5, t["dim"])
    lines = [('# base: start from "For you"', "c"), ('base = "for_you"', ""), ("", ""), ("[[rule]]", "k"), ('if = { tag = "release-notes", age_lt = "2d" }', ""),
             ("add = 5", ""), ("", ""), ("[[rule]]", "k"), ('if = { source = "The Verge" }', ""), ("mul = 0.5", ""), ("", ""),
             ("[[rule]]", "k"), ('if = { tag = "crypto" }', ""), ("hide = true", ""), ("", ""), ("[[rule]]", "k"),
             ('if = { read_ratio_feed_gt = 0.7 }', ""), ("add = 1", "")]
    yy = code_card(b, f, t, 16, 124, W - 32, lines)
    b.rect(f, 16, yy + 12, W - 32, 74, t["surface"], 16, stroke=t["accent"], sw=1.5)
    b.text(f, "✓ legit · 4 rules", 30, yy + 24, SUBF, 14, t["accent"])
    b.text(f, "Changes 41 of 312 items: 12 hidden, 9 boosted, 20 halved", 30, yy + 48, BODY, 11, t["text"], w=W - 60)
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Take that thang for a spin", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Lock in")
    theme_tag(b, f, t, "feed · rules (TOML)")


def alg_script(b, x, y):
    t = THEMES["Craft Dark"]; f = b.frame("Feed · script editor", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "focus.rhai", 46, 58, SUBF, 22, t["text"]); b.text(f, "Script · Phase 7.5 · sandboxed, no network or files", 46, 90, BODY, 11.5, t["dim"])
    lines = [("// called once per article; return a score", "c"), ("fn score(a, me) {", "k"), ("  let s = me.recency(a, 12.0);", ""),
             ("  s += 2.0 * me.read_ratio(a.feed);", ""), ("  for t in a.tags { s += me.weight(t); }", ""),
             ("  if a.words > 1500 && hour() < 9 {", "k"), ('    s += 1.5;  // long reads in the morning', ""), ("  }", "k"),
             ('  if a.title.contains("rumor") { s -= 3.0; }', ""), ("  s", ""), ("}", "k")]
    yy = code_card(b, f, t, 16, 124, W - 32, lines)
    b.rect(f, 16, yy + 12, W - 32, 112, t["surface"], 16, stroke=t["accent"], sw=1.5)
    b.text(f, "Test on: Europa Clipper completes…", 30, yy + 24, BODY, 11.5, t["dim"])
    b.text(f, "score = 4.62", 30, yy + 46, SUBF, 16, t["accent"])
    b.text(f, "0.8 ms · 1,940 ops (limit 50,000) · whole feed 0.3 s", 30, yy + 74, BODY, 11, t["text"], w=W - 60)
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Run it on the feed", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Use that thang")
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · script (Rhai)")


def alg_embed(b, x, y):
    t, f = feed_frame(b, "Steel Dark", x, y, "smart topics opt-in")
    sheet(b, f, t, 180, "Smart topics (optional)", "A small model on this phone groups articles by meaning, so 'more like this' works with no words in common.")
    rows = [("Model", "all-MiniLM-L6-v2 · ~25 MB quantized"), ("Download", "once, from the release page you trust"),
            ("Runs", "only while charging"), ("Privacy", "vectors stay on the phone")]
    yy = 298
    for k, v in rows:
        b.text(f, k, 24, yy, SUBF, 14, t["text"]); tt(b, f, v, 130, yy + 1, W - 154, BODY, 11.5, t["dim"]); yy += 40
    b.text(f, "TOPICS FOUND IN YOUR LIBRARY", 24, yy + 10, BODY, 10, t["dim"], ls=2)
    cx, cy = 24, yy + 32
    for tg in ("spaceflight", "android internals", "type & print", "energy", "rust tooling", "climate"):
        wv = len(tg) * 7.6 + 28
        if cx + wv > W - 24: cx = 24; cy += 38
        b.rect(f, cx, cy, wv, 30, "none", 15, stroke=t["accent"], sw=1.5, ); b.text(f, tg, cx + 14, cy + 7, BODY, 12, t["text"]); cx += wv + 8
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Not now", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Grab that thang (25 MB)")
    theme_tag(b, f, t, "feed · smart topics (7.5)")


def alg_spec(b, x, y):
    f = b.frame("Feed ranking spec", x, y, 412, 892, P["paper"])
    b.text(f, "Feed ranking", 24, 26, SUBF, 22, P["navy"], w=364)
    rules = [
        ("Built-ins", "Latest · Unread first · Balanced (max 3 in a row per feed) · For you · Digest (top 5 per tag, twice a day). Picker in the feed header."),
        ("Signals", "read ratio = visible reader time ÷ (words / 230 wpm), capped at 1; opened vs scrolled past; scroll depth; share; mute; 'show less'. All stored locally."),
        ("Tags", "Yours (weighted −3…+3) · from the feed (<category>) · suggested by keyword extraction (YAKE / TF-IDF over your library). Suggestions become yours only when you keep them."),
        ("For you", "score = w_r·recency + w_t·Σ tag weights + w_f·feed read ratio + w_p·feed priority, then diversity and an exploration slice (default 10 %)."),
        ("BYO 1 · weights", "Sliders for every term, live preview of the top items."),
        ("BYO 2 · rules", "TOML file: base algorithm + rules (if tag / source / age / read ratio → add / mul / hide). Validated, 'Test on feed' shows how many items change. Importable / shareable."),
        ("BYO 3 · scripts (7.5)", "Rhai fn score(a, me) with a read-only API; no network, files or clock beyond hour(); 50 k-op limit per article; falls back to For you on error."),
        ("Why this", "Every item can show its score breakdown; 'Show less like this' lowers the matching tags."),
        ("Smart topics (7.5)", "Opt-in ~25 MB embedding model, runs only while charging; enables 'more like this' and topic grouping."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14

# ================= GrapheneOS call recordings =================
RECS = [("Today", [("Alice Moreau", "+33 6 12 34 56 78", "in", "14:25", "4:12", "1.0 MB", True),
                   ("+1 555 010 4477", "unknown number", None, "11:02", "0:48", "190 KB", False)]),
        ("Yesterday", [("Dr. Okafor's office", "+1 555 010 2290", "out", "16:40", "12:37", "3.0 MB", True),
                       ("Bank support", "+1 800 555 0199", "out", "09:15", "23:05", "5.4 MB", True)]),
        ("Mon 20 Nov", [("Sam", "+1 555 010 7781", "in", "19:58", "1:03", "250 KB", True)])]


def g_play(b, f, cx, cy, r, c):
    b.path(f, [(cx - r * 0.35, cy - r * 0.55), (cx + r * 0.6, cy), (cx - r * 0.35, cy + r * 0.55)], None, 0, fill=c, closed=True)


def g_dir(b, f, x, y, c, d):
    if d == "in": b.path(f, [(x + 12, y + 2), (x + 3, y + 11)], c, 1.8); b.path(f, [(x + 3, y + 4), (x + 3, y + 11), (x + 10, y + 11)], c, 1.8)
    elif d == "out": b.path(f, [(x + 3, y + 11), (x + 12, y + 2)], c, 1.8); b.path(f, [(x + 5, y + 2), (x + 12, y + 2), (x + 12, y + 9)], c, 1.8)


def rec_header(b, f, t, title_="Call recordings", sub="143 on tape · 412 MB · Recordings/CallRecordings"):
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, title_, 46, 56, SUBF, 22, t["text"])
    tt(b, f, sub, 46, 88, W - 46 - 70, BODY, 11, t["dim"])
    b.ell(f, W - 34, 72, 16, t["surface"], stroke=t["text"], sw=1.5)
    for k in range(3): b.ell(f, W - 34, 65 + k * 7, 1.6, t["text"])


def rec_row(b, f, t, x, y, w, rec, expanded=False, selected=None):
    name, num, d, tm, dur, size, contact = rec
    h = 200 if expanded else 64
    b.rect(f, x, y, w, h, t["surface"], 16, stroke=t["accent"] if (expanded or selected) else t["text"], sw=2 if (expanded or selected) else 1.2,
           shadow=(t["accent"], 3, 3) if expanded else None)
    if selected is not None:
        b.rect(f, x + 14, y + 22, 20, 20, t["accent"] if selected else "none", 6, stroke=t["text"], sw=1.5)
        if selected: b.path(f, [(x + 18, y + 32), (x + 23, y + 37), (x + 30, y + 27)], t["bg"], 2)
        px = x + 46
    else:
        b.ell(f, x + 30, y + 32, 18, t["accent"] if expanded else t["muted"])
        g_play(b, f, x + 31, y + 32, 13, t["bg"] if expanded else t["text"])
        px = x + 60
    tt(b, f, name, px, y + 12, w - (px - x) - 92, SUBF, 15, t["text"] if contact or name[0] != "+" else t["dim"])
    if d: g_dir(b, f, px, y + 36, t["dim"], d)
    tt(b, f, (num if contact else "not in the gang") + " · " + tm, px + (18 if d else 0), y + 36, w - (px - x) - 110, BODY, 10.5, t["dim"])
    b.text(f, dur, x + w - 80, y + 14, BODY, 12.5, t["text"], w=66, align="right")
    b.text(f, size, x + w - 80, y + 36, BODY, 10.5, t["dim"], w=66, align="right")
    if expanded:
        # waveform-ish progress
        bx, by, bw = x + 18, y + 80, w - 36
        for k in range(54):
            hh = 6 + 18 * abs(math.sin(k * 0.7) * math.cos(k * 0.23))
            b.rect(f, bx + k * (bw / 54), by + 14 - hh / 2, bw / 54 - 2, hh, t["accent"] if k < 21 else t["muted"], 1.5)
        b.ell(f, bx + 21 * bw / 54, by + 14, 8, t["text"], shadow=(t["accent"], 2, 2))
        b.text(f, "1:38", bx, by + 34, BODY, 11, t["dim"]); b.text(f, dur, bx + bw - 40, by + 34, BODY, 11, t["dim"], w=40, align="right")
        acts = ["1.5×", "Share", "Open in…", "Note", "Delete"]
        ax, gap = x + 14, 4
        nat = [len(a) * CH_W + 16 for a in acts]          # text + 8 px padding each side
        k_ = (w - 28 - gap * (len(acts) - 1)) / sum(nat)  # share the row width; never overflow
        for a, n in zip(acts, nat):
            aw = n * k_
            b.rect(f, ax, y + h - 46, aw, 32, t["accent2"] if a == "Delete" else t["bg"], 16, stroke=t["text"], sw=1.2)
            b.text(f, a, ax, y + h - 39, BODY, 12, t["bg"] if a == "Delete" else t["text"], w=aw, align="center")
            ax += aw + gap
    return y + h


def rec_list(b, f, t, top, expanded_idx=None, select=None, chips_sel=0):
    cx = 16
    for i, c in enumerate(("The whole gang", "Contacts", "Strangers", "Long hauls > 10 min")):
        w = len(c) * 7.8 + 26
        b.rect(f, cx, top, w, 30, t["text"] if i == chips_sel else t["surface"], 15, stroke=t["text"], sw=1.2)
        b.text(f, c, cx, top + 7, BODY, 12, t["bg"] if i == chips_sel else t["text"], w=w, align="center"); cx += w + 8
    clip = b.frame("recordings (scrolls)", 0, top + 44, W, H - 40 - top - 44, "#00000000", parent=f, clip=True)
    yy = 0; k = 0
    for day, recs in RECS:
        b.text(clip, day.upper(), 24, yy + 4, BODY, 10, t["dim"], ls=2); yy += 24
        for rec in recs:
            yy = rec_row(b, clip, t, 16, yy, W - 32, rec, expanded=(k == expanded_idx), selected=(None if select is None else k in select)) + 10
            k += 1
        yy += 6


def rec_frame(b, name, x, y, tag):
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = b.frame(f"Recordings · {tag}", x, y, W, H, t["bg"], clip=True)
    return t, f


def cr_list(b, x, y):
    t, f = rec_frame(b, "Stone Light", x, y, "list")
    rec_header(b, f, t)
    b.rect(f, 16, 112, W - 32, 46, t["text"], 23, shadow=(t["accent"], 3, 3))
    b.text(f, "Find a name, number or note…", 36, 126, BODY, 13, t["muted"])
    rec_list(b, f, t, 172)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "recordings · list")


def cr_playing(b, x, y):
    t, f = rec_frame(b, "Steel Dark", x, y, "playing")
    rec_header(b, f, t)
    b.rect(f, 16, 112, W - 32, 46, t["text"], 23, shadow=(t["accent"], 3, 3)); b.text(f, "Find a name, number or note…", 36, 126, BODY, 13, t["dim"])
    rec_list(b, f, t, 172, expanded_idx=0)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "recordings · playing")


def cr_select(b, x, y):
    t, f = rec_frame(b, "Stone Light", x, y, "select")
    b.text(f, "✕", 22, 60, SUBF, 20, t["text"]); b.text(f, "3 picked", 54, 58, SUBF, 20, t["text"])
    b.text(f, "8.9 MB", 56, 90, BODY, 11, t["dim"])
    rec_list(b, f, t, 120, select={1, 3, 4})
    b.rect(f, 0, H - 96, W, 96, t["surface"], 0, stroke=t["text"], sw=1.2)
    for i, a in enumerate(("Share", "Trash them thangs")):
        bw = (W - 44) / 2
        b.rect(f, 16 + i * (bw + 12), H - 76, bw, 44, t["accent2"] if i else t["muted"], 22)
        b.text(f, a, 16 + i * (bw + 12), H - 63, SUBF, 14, t["bg"] if i else t["text"], w=bw, align="center")
    theme_tag(b, f, t, "recordings · multi-select")


def cr_system_dialog(b, x, y):
    t, f = rec_frame(b, "Stone Light", x, y, "system consent")
    b.text(f, "✕", 22, 60, SUBF, 20, t["text"]); b.text(f, "3 picked", 54, 58, SUBF, 20, t["text"])
    rec_list(b, f, t, 120, select={1, 3, 4})
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.5)
    # Android system dialog (not Tang-styled on purpose)
    dx, dy, dw, dh = 28, 300, W - 56, 230
    b.rect(f, dx, dy, dw, dh, "#ECE6F0", 28)
    b.text(f, "Allow Tang to move these 3 audio files to trash?", dx + 24, dy + 28, dict(BODY, fontStyle="Medium"), 17, "#1D1B20", w=dw - 48)
    b.text(f, "They'll be permanently deleted after 30 days.", dx + 24, dy + 100, BODY, 12.5, "#49454F", w=dw - 48)
    b.text(f, "Deny", dx + dw - 190, dy + dh - 52, SUBF, 15, "#6750A4"); b.text(f, "Allow", dx + dw - 90, dy + dh - 52, SUBF, 15, "#6750A4")
    hint(b, f, t, W / 2, dy + dh + 24, "Android's own confirmation (MediaStore trash request)")
    theme_tag(b, f, t, "recordings · system consent")


def cr_access(b, x, y):
    t, f = rec_frame(b, "Steel Dark", x, y, "access")
    b.text(f, "Call recordings", 24, 70, SUBF, 24, t["text"])
    b.text(f, "The Phone app stashes recordings in Recordings/CallRecordings. Tang shows 'em, plays 'em and tidies 'em up.", 24, 108, BODY, 12, t["dim"], w=W - 48)
    opts = [("Grant this folder only", "Recommended. Pick Recordings/CallRecordings in Android's picker. Tang sees nothang else.", True),
            ("Allow all audio", "Reads all audio on the phone (music too). Easier, but wider.", False)]
    yy = 186
    for nm, d, rec in opts:
        b.rect(f, 16, yy, W - 32, 104, t["surface"], 18, stroke=t["accent"] if rec else t["text"], sw=2 if rec else 1.2, shadow=(t["accent"], 3, 3) if rec else None)
        b.ell(f, 40, yy + 30, 9, t["accent"] if rec else "none", stroke=t["text"], sw=1.5)
        b.text(f, nm, 62, yy + 18, SUBF, 16, t["text"]); b.text(f, d, 62, yy + 44, BODY, 11, t["dim"], w=W - 32 - 62 - 16)
        yy += 116
    b.text(f, "EXTRA TWANG", 24, yy + 6, BODY, 10, t["dim"], ls=2); yy += 26
    for nm, d, on in (("Show contact names", "Contacts permission · names instead of numbers", True), ("Show who rang who", "Call log permission · matched by time and number", False)):
        b.text(f, nm, 24, yy, SUBF, 15, t["text"]); b.text(f, d, 24, yy + 22, BODY, 10.5, t["dim"], w=W - 110)
        toggle(b, f, t, W - 24 - 36, yy + 4, on); yy += 58
    b.rect(f, 16, yy + 6, W - 32, 66, t["muted"], 16)
    b.text(f, "Recording laws differ by place. GrapheneOS leaves tellin' the other party to you.", 30, yy + 18, BODY, 11, t["text"], w=W - 60)
    btn(b, f, t, 16, H - 84, W - 32, "Pick a folder…")
    theme_tag(b, f, t, "recordings · access")


def cr_cleanup(b, x, y):
    t, f = rec_frame(b, "Stone Light", x, y, "storage")
    rec_header(b, f, t, "Storage & cleanup", "412 MB in 143 on tape")
    segs = [("Contacts", 0.46, t["accent"]), ("Strangers", 0.31, t["accent2"]), ("Older than 90 days", 0.23, t["dim"])]
    bx, bw = 16, W - 32; cx = bx
    for nm, v, c in segs: b.rect(f, cx, 124, bw * v - 3, 22, c, 6); cx += bw * v
    yy = 160
    for nm, v, c in segs:
        b.rect(f, 24, yy + 3, 12, 12, c, 3); b.text(f, f"{nm} · {int(v * 412)} MB", 44, yy, BODY, 12, t["text"]); yy += 24
    yy += 16
    rows = [("Older than 90 days", "33 recordings · 95 MB", "Review"), ("Strangers, under 1 min", "21 recordings · 9 MB", "Review"),
            ("Doubles (same call, two formats)", "nothang here", None)]
    for nm, d, cta in rows:
        b.rect(f, 16, yy, W - 32, 70, t["surface"], 16, stroke=t["text"], sw=1.2)
        b.text(f, nm, 30, yy + 12, SUBF, 14, t["text"]); b.text(f, d, 30, yy + 38, BODY, 11, t["dim"])
        if cta: b.rect(f, W - 16 - 90, yy + 19, 76, 32, t["muted"], 16); b.text(f, cta, W - 16 - 90, yy + 26, BODY, 12, t["text"], w=76, align="center")
        yy += 80
    b.text(f, "Holler about old recordings", 24, yy + 10, SUBF, 14, t["text"]); toggle(b, f, t, W - 60, yy + 10, True)
    b.text(f, "Tang never deletes a thang on its own. Every cleanup ends at Android's trash prompt, and you got 30 days to get it back.", 24, yy + 40, BODY, 10.5, t["dim"], w=W - 48)
    b.rect(f, 16, yy + 92, W - 32, 48, "none", 16, stroke=t["text"], sw=1.2)
    b.text(f, "Recording settings (Phone app) ↗", 16, yy + 106, SUBF, 14, t["text"], w=W - 32, align="center")
    theme_tag(b, f, t, "recordings · storage")


def cr_search(b, x, y):
    t = THEMES["Steel Dark"]; f = wallpaper(b, "Steel Dark", x, y)
    wordmark(b, f, t, 24, 70)
    rows = [("Alice Moreau", "call recording · 4:12 · today"), ("Alice Moreau", "contact"), ("Call recordings", "Tang · 143 recordings"), ("“alice” on the web", "search")]
    results_v2(b, f, t, rows, 0, 44, SEARCH_Y4 - 12)
    pill(b, f, t, SEARCH_Y4, q="alice")
    hint(b, f, t, W / 2, 200, "Recordings are searchable by name, number or note")
    gbar(b, f, t); theme_tag(b, f, t, "recordings · in search")


def cr_spec(b, x, y):
    f = b.frame("Call recordings spec", x, y, 412, 892, P["paper"])
    b.text(f, "GrapheneOS call recordings", 24, 26, SUBF, 20, P["navy"], w=364)
    rules = [
        ("Source", "GrapheneOS Phone app records to MediaStore audio, Recordings/CallRecordings/, named CallRecord_yyyyMMdd-HHmmss_‹number›.m4a|.amr (|.wav). It has no recordings browser or API, so Tang reads the files."),
        ("Access", "Recommended: a folder grant (ACTION_OPEN_DOCUMENT_TREE on Recordings/CallRecordings). Alternative: READ_MEDIA_AUDIO (sees all audio). Ignore rows still IS_PENDING (call in progress)."),
        ("Metadata", "Time and number from the file name; duration and size from MediaStore. Contact name via PhoneLookup (READ_CONTACTS, optional). Direction only by matching CallLog (READ_CALL_LOG, optional); otherwise not shown."),
        ("List", "Grouped by day; filters All · Contacts · Unknown · Long; search by name, number or Tang note. Row: play, name/number, direction, time, duration, size."),
        ("Player", "Inline: waveform scrub, 1× / 1.5× / 2×, Share (ACTION_SEND), Open in…, Note (Tang-side, stored locally), Delete."),
        ("Delete", "Always via MediaStore trash/delete requests: Android shows its own confirmation, trash is recoverable for 30 days. Tang never deletes silently or on a schedule."),
        ("Cleanup", "Storage breakdown; review sets (older than 90 days, short unknown calls) that end in the system confirmation; optional review reminder."),
        ("Search", "Main search shows recordings ('call recording · 4:12 · today') and a 'Call recordings' entry."),
        ("Legal", "One-line reminder that laws differ; GrapheneOS leaves informing the other party to the user."),
    ]
    yy = 70
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 46) + 16
# ---------- Settings (Android Settings pattern) · docs/design/settings.md, crates/core/src/tang_settings.rs ----------
ST_CATS = ["Home screen", "Dock", "Gestures & feedback", "Drawer & search", "Look & theme", "Workspaces", "The Lowdown", "Default home & backup", "Hidden apps"]


def st_summaries(theme_name, icons):
    """tang_settings::summary over a sample Snapshot."""
    return ["5 columns · labels off · rotation off", "5 icons · 1 row", "Haptics on · swipe up opens drawer",
            "Labels on · A–Z rail on · search-first off", f"{theme_name} · {icons} icons", "3 workspaces · feed pages on",
            "Weather on · calendars", "Tang is your default home", "2 hidden apps"]


def st_theme(name):
    return THEMES[name] if name in THEMES else THEMES[name]


def st_frame(b, label_, name, x, y):
    t = st_theme(name)
    f = b.frame(f"Settings · {label_} · {name}", x, y, W, H, t["surface"], clip=True)
    return t, f


def st_glyph(b, f, t, i, cx, cy, op=None):
    """Category glyph, 20 dp, accent strokes (one per Section)."""
    c = t["accent"]; s = 1.8
    if i == 0:   # home
        b.path(f, [(cx - 8, cy), (cx, cy - 8), (cx + 8, cy), (cx + 6, cy), (cx + 6, cy + 8), (cx - 6, cy + 8), (cx - 6, cy), (cx - 8, cy)], c, s, opacity=op)
    elif i == 1:  # dock
        b.rect(f, cx - 9, cy + 2, 18, 7, "none", 3, stroke=c, sw=s, opacity=op)
        for k in (-5, 0, 5): b.ell(f, cx + k, cy - 4, 2, c, opacity=op)
    elif i == 2:  # gestures: swipe up
        b.path(f, [(cx, cy + 8), (cx, cy - 7)], c, s, opacity=op); b.path(f, [(cx - 5, cy - 2), (cx, cy - 7), (cx + 5, cy - 2)], c, s, opacity=op)
        b.ell(f, cx, cy + 8, 2.4, c, opacity=op)
    elif i == 3:  # drawer: 3x3 grid
        for r_ in range(3):
            for q in range(3): b.ell(f, cx - 6 + q * 6, cy - 6 + r_ * 6, 1.8, c, opacity=op)
    elif i == 4:  # look: palette
        b.ell(f, cx, cy, 8.5, "none", stroke=c, sw=s, opacity=op)
        for dx, dy in ((-3, -3), (3, -3), (-4, 3)): b.ell(f, cx + dx, cy + dy, 1.6, c, opacity=op)
    elif i == 5:  # workspaces: stacked cards
        b.rect(f, cx - 8, cy - 4, 13, 12, "none", 3, stroke=c, sw=s, opacity=op); b.path(f, [(cx - 4, cy - 8), (cx + 9, cy - 8), (cx + 9, cy + 4)], c, s, opacity=op)
    elif i == 6:  # lowdown: sun
        b.ell(f, cx, cy, 4, "none", stroke=c, sw=s, opacity=op)
        for a in range(8):
            ang = a * math.pi / 4
            b.path(f, [(cx + 6.5 * math.cos(ang), cy + 6.5 * math.sin(ang)), (cx + 9 * math.cos(ang), cy + 9 * math.sin(ang))], c, s, opacity=op)
    elif i == 7:  # default home & backup: shield with check
        b.path(f, [(cx, cy - 9), (cx + 8, cy - 6), (cx + 7, cy + 3), (cx, cy + 9), (cx - 7, cy + 3), (cx - 8, cy - 6), (cx, cy - 9)], c, s, opacity=op)
        b.path(f, [(cx - 3.5, cy), (cx - 1, cy + 3), (cx + 4, cy - 3)], c, s, opacity=op)
    else:        # hidden: eye with slash
        b.path(f, [(cx - 9, cy), (cx - 4, cy - 5), (cx + 4, cy - 5), (cx + 9, cy), (cx + 4, cy + 5), (cx - 4, cy + 5), (cx - 9, cy)], c, s, opacity=op)
        b.ell(f, cx, cy, 2.4, c, opacity=op); b.path(f, [(cx - 8, cy + 8), (cx + 8, cy - 8)], c, s, opacity=op)


def st_disc(b, f, t, i, cx, cy, op=None):
    b.ell(f, cx, cy, 20, t["muted"], opacity=op); st_glyph(b, f, t, i, cx, cy, op)


def st_back(b, f, t, y=56):
    b.path(f, [(24, y), (40, y)], t["text"], 2.2); b.path(f, [(31, y - 7), (24, y), (31, y + 7)], t["text"], 2.2)


def st_cat_row(b, f, t, i, y, summary, op=None):
    """72 dp category row: tinted disc, title, one-line summary."""
    st_disc(b, f, t, i, 44, y + 36, op)
    tt(b, f, ST_CATS[i], 80, y + 14, W - 104, SUBF, 16, t["text"])
    tt(b, f, summary, 80, y + 40, W - 104, BODY, 12, t["dim"])


def st_title(b, f, t, s_, y=96):
    """Large title, Tang style: Shrikhand H1 over a hard accent shadow."""
    b.text(f, s_, 26, y + 3, DISP, 34, t["accent"]); b.text(f, s_, 24, y, DISP, 34, t["text"])


def st_top(b, name, x, y, icons="original"):
    t, f = st_frame(b, "Top level", name, x, y)
    st_back(b, f, t)
    st_title(b, f, t, "Settings")
    pill_body(b, f, t, 16, 160, W - 32, kb=None, hint="Search settings")
    for i, s_ in enumerate(st_summaries(f"{t['theme']} {t['mode'].title()}", "original" if t["theme"] == "Tang" else icons)): st_cat_row(b, f, t, i, 224 + i * 72, s_)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · top level · {name}")
    note(b, f, t, 0, 0, W, "One row per category (tang_settings::Section::ALL order), 72 dp: accent glyph on a muted disc, title, one-line summary from tang_settings::summary over current values. Tap opens the subpage.")
    note(b, f, t, 0, 0, W, "Solid surface background (no wallpaper); all colours from the active theme.")
    return f


def st_top_scrolled(b, name, x, y):
    t, f = st_frame(b, "Top level scrolled", name, x, y)
    sums = st_summaries(f"{t['theme']} {t['mode'].title()}", "original")
    for k, i in enumerate(range(1, 9)): st_cat_row(b, f, t, i, 76 + k * 72, sums[i])
    b.text(f, "Tang 1.0.0", 24, 76 + 8 * 72 + 20, BODY, 12, t["dim"])
    b.rect(f, 0, 0, W, 88, t["surface"]); b.rect(f, 0, 88, W, 1, t["muted"])
    st_back(b, f, t); b.text(f, "Settings", 64, 42, SUBF, 24, t["text"])
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · top level scrolled · {name}")
    note(b, f, t, 0, 0, W, "As the list scrolls, the large title shrinks to H2 and moves into the app bar beside ← (Android collapsing toolbar); the shrink follows scroll offset directly. A 1 dp muted line marks the bar once content is under it.")
    return f


def st_subbar(b, f, t, title):
    st_back(b, f, t); b.text(f, title, 64, 42, SUBF, 24, t["text"])


def st_switch_row(b, f, t, y, title, desc, on, hl=False):
    """Two-line list item (≥ 48 dp): literal title, text_dim description, trailing switch."""
    lines = 1 + len(desc) // 36
    h = 44 + 16 * lines
    if hl: b.rect(f, 8, y, W - 16, h, t["accent"], 16, opacity=0.18, name="jump highlight")
    tt(b, f, title, 24, y + 12, W - 108, SUBF, 16, t["text"])
    b.text(f, desc, 24, y + 36, BODY, 12, t["dim"], w=W - 108)
    if on is not None: toggle(b, f, t, W - 24 - 36, y + h / 2 - 10, on)
    return y + h


def st_nav_row(b, f, t, y, title, desc, value=None):
    tt(b, f, title, 24, y + 12, W - 140, SUBF, 16, t["text"])
    b.text(f, desc, 24, y + 36, BODY, 12, t["dim"], w=W - 120)
    if value: b.text(f, value, W - 160, y + 22, BODY, 12, t["dim"], w=112, align="right")
    b.path(f, [(W - 34, y + 22), (W - 27, y + 30), (W - 34, y + 38)], t["text"], 2)
    return y + 60 + 16 * (len(desc) // 40)


def st_subhead(b, f, t, y, s_):
    b.text(f, s_, 24, y + 12, BODY, 12, t["accent"]); return y + 36


def st_preview(b, f, t, name, y):
    """Mini-home preview, fully visible in its own block above the first row."""
    w, h = 176, 304; x0 = (W - w) / 2
    b.rect(f, x0, y, w, h, t["bg"], 20, shadow=(t["accent"], 4, 4))
    pv = b.frame("preview", x0, y, w, h, t["bg"], parent=f, clip=True, radii=(20, 20, 20, 20)); wp_fill(b, pv, name)
    b.rect(f, x0, y, w, h, "none", 20, stroke=t["text"], sw=2)
    b.text(f, "Tang", x0 + 14, y + 22, DISP, 18, t["text"])
    cw = (w - 20) / 5
    for i in range(10):
        cx = x0 + 10 + cw * (i % 5 + 0.5); cy = y + 150 + (i // 5) * 34
        b.ell(f, cx, cy, 10, [t["accent"], t["accent2"], t["dim"], t["muted"]][i % 4], stroke=t["text"], sw=1)
    b.rect(f, x0 + 10, y + h - 74, w - 20, 30, t["surface"], 12, stroke=t["text"], sw=1)
    for k in range(5): b.ell(f, x0 + 10 + (w - 20) / 5 * (k + 0.5), y + h - 59, 8, [t["accent"], t["accent2"], t["dim"], t["muted"]][k % 4])
    b.rect(f, x0 + 10, y + h - 34, w - 20, 20, t["text"], 10)
    return y + h + 24


def st_slider(b, f, t, y, title, desc, stops, val):
    tt(b, f, title, 24, y + 12, W - 120, SUBF, 16, t["text"])
    b.text(f, str(val), W - 72, y + 12, SUBF, 16, t["accent"], w=48, align="right")
    b.text(f, desc, 24, y + 36, BODY, 12, t["dim"], w=W - 48)
    ty = y + 76; x0, x1 = 32, W - 32
    i_ = stops.index(val); kx = x0 + (x1 - x0) * i_ / (len(stops) - 1)
    b.rect(f, x0, ty - 2, x1 - x0, 4, t["muted"], 2); b.rect(f, x0, ty - 2, kx - x0, 4, t["accent"], 2)
    for k, s_ in enumerate(stops):
        sx = x0 + (x1 - x0) * k / (len(stops) - 1)
        b.ell(f, sx, ty, 3, t["bg"] if k <= i_ else t["dim"])
        b.text(f, str(s_), sx - 12, ty + 14, BODY, 10, t["dim"], w=24, align="center")
    b.ell(f, kx, ty, 10, t["accent"], shadow=(t["text"], 2, 2))
    return y + 120


def st_home(b, name, x, y, hl=False):
    t, f = st_frame(b, "Home screen" + (" · jump" if hl else ""), name, x, y)
    st_subbar(b, f, t, "Home screen")
    yy = st_preview(b, f, t, name, 96)
    yy = st_slider(b, f, t, yy, "Grid columns", "Icons per row on home and in the drawer", list(range(4, 13)), 5)
    yy = st_switch_row(b, f, t, yy, "App labels on home", "Show app names under home screen icons", False, hl=hl)
    yy = st_switch_row(b, f, t, yy, "Add new apps to home screen", "Put newly installed apps on the home screen", True)
    yy = st_switch_row(b, f, t, yy, "Allow home screen rotation", "Turn the home screen when the phone turns", False)
    gbar(b, f, t)
    if hl:
        theme_tag(b, f, t, f"Settings · jump from search · {name}")
        note(b, f, t, 0, 0, W, "Opened from the search result \"App labels on home\": the subpage scrolls the row into view and it takes an accent highlight (18 %) that fades out over about 1.5 s.")
        note(b, f, t, 0, 0, W, "Reduce motion: no scroll animation; the highlight shows, then goes without a fade.")
    else:
        theme_tag(b, f, t, f"Settings · Home screen · {name}")
        note(b, f, t, 0, 0, W, "App bar: ← and the category title (H2); ← and Back return to the top level. The mini-home preview sits in its own block above the first row, fully visible, and updates live as rows change.")
        note(b, f, t, 0, 0, W, "Grid columns: inline stepped slider (3–6) with its value. Booleans: the Toggle switch; the knob slides on change. Titles say exactly what the row does.")
    return f


def st_drawer(b, name, x, y):
    t, f = st_frame(b, "Drawer & search", name, x, y)
    st_subbar(b, f, t, "Drawer & search")
    yy = st_subhead(b, f, t, 88, "App drawer")
    yy = st_switch_row(b, f, t, yy, "App labels in drawer and folders", "Show app names in the drawer and in folders", True)
    yy = st_switch_row(b, f, t, yy, "A–Z rail in drawer", "Letter scrubber along the drawer's edge", True)
    yy = st_subhead(b, f, t, yy + 8, "Command bar")
    yy = st_switch_row(b, f, t, yy, "Contacts in search", "Search results include your contacts", True)
    yy = st_switch_row(b, f, t, yy, "Web search suggestions (DuckDuckGo)", "Sends what you type to DuckDuckGo", False)
    yy = st_switch_row(b, f, t, yy, "Search-first", "Home opens the keyboard and frequent apps; dock hides", False)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · Drawer & search · {name}")
    note(b, f, t, 0, 0, W, "Two kinds of rows, so the page gets small accent subheaders: App drawer / Command bar. Every row is a switch with a one-line description in text_dim; long titles and descriptions wrap (no ellipsis) so font scale 2.0 never clips.")
    return f


def st_look(b, name, x, y, shape=None):
    """Look & theme. shape: an Icon shape picked on top of the theme (the theme stays selected)."""
    t, f = st_frame(b, "Look & theme", name, x, y)
    st_subbar(b, f, t, "Look & theme")
    yy = 96
    th_ = t.get("theme", "Stone")
    tt(b, f, "Theme", 24, yy + 8, W - 48, SUBF, 16, t["text"])
    b.text(f, "Wallpaper (auto) or a preset: wallpaper set + icons + colours", 24, yy + 30, BODY, 12, t["dim"], w=W - 48)
    cw_ = (W - 48 - 5 * 8) / 6
    for i, (lab, tn, k) in enumerate(THEME_CARDS):
        cx_ = 24 + i * (cw_ + 8)
        fr_ = b.frame(f"chip {lab}", cx_, yy + 66, cw_, 84, t["muted"], parent=f, clip=True, radii=(12, 12, 12, 12))
        wp_fill(b, fr_, f"{tn} {t['mode'].title()}", k, real=True)
        if lab == th_: b.rect(f, cx_ - 3, yy + 63, cw_ + 6, 90, "none", 14, stroke=t["accent"], sw=3)
        b.text(f, "Auto" if lab.startswith("Wallpaper") else lab, cx_ - 4, yy + 156, BODY, 10, t["text"] if lab == th_ else t["dim"], w=cw_ + 8, align="center")
    yy += 184
    tt(b, f, "Light or dark", 24, yy + 8, W - 48, SUBF, 16, t["text"])
    b.text(f, "Any wallpaper works in either mode", 24, yy + 30, BODY, 12, t["dim"], w=W - 48)
    mode_switch(b, f, t, 24, yy + 56, W - 48, t["mode"] == "dark")
    yy += 108
    yy = st_nav_row(b, f, t, yy, "Wallpaper", "Pick from the theme's set, or the system picker")
    yy = st_nav_row(b, f, t, yy, "Icon style", "Original, tinted, or an icon pack", t.get("icon_style", "Original"))
    tt(b, f, "Icon shape", 24, yy + 12, W - 48, SUBF, 16, t["text"])
    b.text(f, "Mask applied to app icons", 24, yy + 36, BODY, 12, t["dim"], w=W - 48)
    # System + the nine shapes, two rows of five; the theme's own shape is selected (muted plate).
    shapes = ["System"] + SHAPE_ORDER
    sw_ = (W - 48) / 5
    for k, lab in enumerate(shapes):
        cx = 24 + sw_ * (k % 5 + 0.5); ty = yy + 68 + (k // 5) * 84
        on = lab == (shape or t.get("icon_shape"))
        if on: b.rect(f, cx - 32, ty - 8, 64, 80, t["muted"], 16)
        tile(b, f, cx - 18, ty, 36, "A", t, t["accent"], shape="Circle" if lab == "System" else lab)
        b.text(f, lab, cx - 32, ty + 46, BODY, 10, t["text"] if on else t["dim"], w=64, align="center")
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · Look & theme · {name}" + (f" with {shape}" if shape else ""))
    if shape:
        note(b, f, t, 0, 0, W, f"{t['theme']} with {shape}: the theme stays selected. Icon shape is its own setting; the theme only set the default ({t.get('icon_shape')}), and picking another shape does not change or deselect the theme.")
    note(b, f, t, 0, 0, W, "Theme: Wallpaper (auto) plus the five presets (applying copies values). Light or dark is its own setting: any wallpaper works in either mode. Wallpaper › sets the system wallpaper; Tang draws no backdrop of its own.")
    note(b, f, t, 0, 0, W, "Icon shape: inline choice of System (the device's adaptive-icon mask) or nine CSS corner-shape masks; the theme sets the default (selected = muted plate).")
    return f


def st_search(b, name, x, y):
    t, f = st_frame(b, "Search labels", name, x, y)
    st_back(b, f, t); st_title(b, f, t, "Settings")
    d = pill_focus(b, f, t, 160)
    pill_body(b, f, t, 16 + d, 160 + d, W - 32, q="labels", kb=None, hint="Search settings")
    hits = [(0, "App labels on home", "Home screen › App labels on home"),
            (3, "App labels in drawer and folders", "Drawer & search › App labels in drawer and folders")]
    yy = 232
    for i, ti, bc in hits:
        st_disc(b, f, t, i, 44, yy + 36)
        tt(b, f, ti, 80, yy + 14, W - 104, SUBF, 16, t["text"])
        b.text(f, bc, 80, yy + 40, BODY, 12, t["dim"], w=W - 104)
        yy += 72 + 16 * (len(bc) // 44)
    kb_y = H - 300
    b.rect(f, 0, kb_y, W, 300, t["muted"])
    for r_, n in enumerate((10, 9, 7)):
        kw = (W - 16) / 10
        x0 = 8 + (10 - n) * kw / 2
        for k in range(n): b.rect(f, x0 + k * kw + 3, kb_y + 16 + r_ * 56, kw - 6, 44, t["surface"], 8)
    b.rect(f, 8 + (W - 16) * 0.25, kb_y + 184, (W - 16) * 0.5, 44, t["surface"], 8)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · search \"labels\" · {name}")
    note(b, f, t, 0, 0, W, "While the query is non-empty the category list is replaced by result rows: title plus a breadcrumb line (Section › row). Same ranking as before: word starts, initials, keywords, T9; exact keyword hits first.")
    note(b, f, t, 0, 0, W, "Tap opens the subpage, scrolls to the row and flashes it. No hits: one dim line \"No settings match\". Results fold in and out (height + alpha). Back: clears the query first.")
    return f


def st_mini_top(b, c, t, dx, op):
    b.rect(c, 10 + dx, 20, 64, 10, t["text"], 3, opacity=op)
    b.rect(c, 8 + dx, 40, 96, 14, t["text"], 7, opacity=op)
    for k in range(6):
        yy = 66 + k * 24
        b.ell(c, 16 + dx, yy + 8, 6, t["muted"], opacity=op)
        b.rect(c, 28 + dx, yy + 3, 56, 5, t["text"], 2, opacity=op); b.rect(c, 28 + dx, yy + 11, 40, 3, t["dim"], 1.5, opacity=op)


def st_mini_sub(b, c, t, dx, op):
    b.path(c, [(10 + dx, 24), (18 + dx, 24)], t["text"], 1.6, opacity=op)
    b.rect(c, 24 + dx, 20, 48, 8, t["text"], 3, opacity=op)
    b.rect(c, 34 + dx, 38, 44, 72, t["accent2"], 6, stroke=t["text"], sw=1, opacity=op)
    for k in range(4):
        yy = 122 + k * 22
        b.rect(c, 8 + dx, yy, 56, 5, t["text"], 2, opacity=op); b.rect(c, 8 + dx, yy + 8, 44, 3, t["dim"], 1.5, opacity=op)
        b.rect(c, 88 + dx, yy, 14, 8, t["accent"] if k % 2 == 0 else t["muted"], 4, opacity=op)


def st_motion(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Settings · motion · shared axis X", x, y, W, H, "#FBF6EE", clip=True)
    b.text(f, "TOP LEVEL ↔ SUBPAGE", 24, 32, BODY, 10, t["dim"])
    b.text(f, "Shared axis X", 24, 48, SUBF, 24, t["text"])
    cw, ch = 112, 220
    for row, (lab, back) in enumerate((("Open: tap a category", False), ("Back: ← or system back", True))):
        oy = 104 + row * (ch + 64)
        b.text(f, lab, 24, oy, BODY, 12, t["text"])
        for k, p in enumerate((0.0, 0.5, 1.0)):
            q = 1 - p if back else p
            cx = 24 + k * (cw + 12); cy = oy + 24
            c = b.frame(f"p {int(q * 100)} %", cx, cy, cw, ch, t["surface"], parent=f, clip=True)
            b.rect(c, 0, 0, cw, ch, "none", 12, stroke=t["text"], sw=1.5)
            st_mini_top(b, c, t, -q * 0.3 * cw, max(0.0, 1 - q))
            st_mini_sub(b, c, t, (1 - q) * 0.3 * cw, max(0.0, q))
            b.text(f, f"{int(p * 100)} %  ·  p = {q:.1f}", cx, cy + ch + 8, BODY, 10, t["dim"], w=cw, align="center")
    lines = [
        "One spring level p (0 → 1) drives both pages: the top level moves left by p · 30 % of the width and fades to 0; the subpage comes in from (1 − p) · 30 % and fades in. Back runs it in reverse; the leaving subpage stays drawn until p = 0.",
        "Opening Settings itself: the A1 push from the right (fx.settings). Search results fold in and out (height + alpha). Jump highlight fades over ~1.5 s.",
        "Reduce motion: every level jumps to its end state (left and right columns only); nothing pops otherwise.",
    ]
    yy = 104 + 2 * (ch + 64) + 8
    for s_ in lines:
        b.text(f, s_, 24, yy, BODY, 11, t["text"], w=W - 48); yy += 15 * (1 + len(s_) // 50) + 10
    return f


if __name__ == "__main__":
    sec = sys.argv[1]; b = B(); X0, GAP = 0, W + 80
    if sec == "wallpapers":
        label(b, "Wallpapers", X0, -60)
        pass   # Cover keeps its curated wallpaper frames; not rebuilt
    elif sec == "home":
        label(b, "Home · theme from wallpaper", X0, 1180)
        for i, n in enumerate(THEMES): home(b, n, X0 + i * GAP, 1240)
        for i, n in enumerate(THEMES): typing(b, n, X0 + (i + 3) * GAP, 1240)
    elif sec == "perms":
        longpress_perms(b, "Stone Light", X0 + 2 * GAP, 2300)
        longpress_perms(b, "Steel Dark", X0 + 3 * GAP, 2300)
    elif sec == "tabs":
        label(b, "Long-press tabs: Actions / Permissions", X0, 3260)
        for i, (n, tab) in enumerate((("Stone Light", "actions"), ("Stone Light", "permissions"), ("Steel Dark", "actions"), ("Steel Dark", "permissions"))):
            longpress_tabs(b, n, X0 + i * GAP, 3320, tab)
    elif sec == "tabs2":
        label(b, "Long-press tabs v2: icon tabs + overflow rules", X0, 3260)
        cfg = [("Stone Light", "actions", False), ("Stone Light", "permissions", False), ("Steel Dark", "actions", True), ("Steel Dark", "permissions", True)]
        for i, (n, tab, st) in enumerate(cfg): frame_v2(b, n, X0 + i * GAP, 3320, tab, st)
        spec_card(b, X0 + 4 * GAP, 3320)
    elif sec == "phase4":
        Y = 4320
        label(b, "Phase 4 — Pixel shell", X0, Y - 60)
        p4_home(b, "Stone Light", X0, Y)
        p4_home(b, "Steel Dark", X0 + GAP, Y, dock_apps=DOCK5[:4], tag="home · 4-app dock")
        p4_swipe(b, "Stone Light", X0 + 2 * GAP, Y)
        p4_drawer(b, "Stone Light", X0 + 3 * GAP, Y, scrolled_letter="M", tag="drawer · A–Z scrub")
        p4_drawer(b, "Steel Dark", X0 + 4 * GAP, Y, query="s", tag="drawer · search")
        p4_home_longpress(b, "Stone Light", X0 + 5 * GAP, Y)
        p4_drag(b, "Steel Dark", X0 + 6 * GAP, Y)
        p4_spec(b, X0 + 7 * GAP, Y)
    elif sec == "phase4v2":
        Y = 4320; Y2 = Y + H + 300
        label(b, "Phase 4 — Pixel shell (after review)", X0, Y - 60)
        v2_home(b, "Stone Light", X0, Y)
        v2_home(b, "Steel Dark", X0 + GAP, Y, dock_apps=DOCK5[:4], tag="home · 4-app dock")
        v2_swipe(b, "Stone Light", X0 + 2 * GAP, Y)
        drawer2(b, "Stone Light", X0 + 3 * GAP, Y, scrub="M", tag="drawer · A–Z scrub")
        drawer2(b, "Steel Dark", X0 + 4 * GAP, Y, query="s", tag="drawer · filter")
        drawer2(b, "Steel Dark", X0 + 5 * GAP, Y, query="zq", tag="drawer · no match")
        v2_home_longpress(b, "Stone Light", X0 + 6 * GAP, Y)
        v2_spec(b, X0 + 10 * GAP, Y)   # two rows tall: its own column right of both rows, so nothing sits under it
        v2_dock_longpress(b, "Steel Dark", X0, Y2)
        v2_drag_add(b, "Steel Dark", X0 + GAP, Y2)
        v2_drag_swap(b, "Stone Light", X0 + 2 * GAP, Y2)
        v2_drawer_to_home(b, "Stone Light", X0 + 3 * GAP, Y2)
        v2_home_full(b, "Steel Dark", X0 + 4 * GAP, Y2)
        v2_settings(b, "Stone Light", X0 + 5 * GAP, Y2)
        v2_home_search(b, "Stone Light", X0 + 6 * GAP, Y2)
        v2_home_search_t9(b, "Steel Dark", X0 + 7 * GAP, Y2)
        sys.modules[__name__].FS = 2.0   # (module attr: polish runs this block on a copy of globals) Android Font size at its largest step: labels and pill text double, layout stays
        v2_home(b, "Stone Light", X0 + 8 * GAP, Y2, tag="home · font size 2× (rem sizing)")
        sys.modules[__name__].FS = 1.0
        WP_ONCE.append(1); v2_home(b, "Stone Dark", X0 + 9 * GAP, Y2, tag="home · Stone 1 (a light wallpaper) in dark mode")
    elif sec == "density":
        Y = 6340
        label(b, "Icon density: columns 4 … Fit, labels full → first word → hidden", X0, Y - 60)
        dense_drawer(b, "Stone Light", X0, Y, 4)
        dense_drawer(b, "Stone Light", X0 + GAP, Y, 5)
        dense_drawer(b, "Steel Dark", X0 + 2 * GAP, Y, 6)
        dense_drawer(b, "Steel Dark", X0 + 3 * GAP, Y, 8)
        dense_drawer(b, "Stone Light", X0 + 4 * GAP, Y, 12, preview=53, tag="12 cols (Fit) · press preview")
    elif sec == "desktop":
        Y = 7320
        label(b, "Desktop density: columns 4 … Fit", X0, Y - 60)
        desktop_dense(b, "Stone Light", X0, Y, 4, dock_count=3)
        desktop_dense(b, "Steel Dark", X0 + GAP, Y, 6, dock_count=5)
        desktop_dense(b, "Tang Light", X0 + 2 * GAP, Y, 8, dock_count=7)
        desktop_dense(b, "Stone Light", X0 + 3 * GAP, Y, 12, dock_count=12)
        desktop_dense(b, "Steel Dark", X0 + 4 * GAP, Y, 12, preview=16, tag="12 cols · dock 6 · press preview", dock_count=6)
        desktop_dense(b, "Steel Dark", X0 + 5 * GAP, Y, 6, dock_count=6, dock_rows=2)
        desktop_dense(b, "Stone Light", X0 + 6 * GAP, Y, 12, dock_count=8, dock_rows=3)
        two_sliders(b, "Stone Light", X0 + 7 * GAP, Y, 8, 7, dock_r=2)
        desktop_full_note(b, X0 + 8 * GAP, Y)
    elif sec == "folders":
        Y = 8300
        label(b, "Folders (open card superseded by the radial folder below)", X0, Y - 60)
        folders_home(b, "Stone Light", X0, Y)
        folders_create(b, "Steel Dark", X0 + GAP, Y)
        folder_open(b, "Stone Light", X0 + 2 * GAP, Y, "Social", SOCIAL)
        folder_open(b, "Steel Dark", X0 + 3 * GAP, Y, "Google apps and services I rarely open", GOOGLE, tag="open · overflow")
        folder_open(b, "Stone Light", X0 + 4 * GAP, Y, "Social", SOCIAL, tag="rename", renaming=True)
        folder_longpress(b, "Steel Dark", X0 + 5 * GAP, Y)
        folder_dense(b, "Stone Light", X0 + 6 * GAP, Y)
        folder_search(b, "Steel Dark", X0 + 7 * GAP, Y)
        folder_spec(b, X0 + 8 * GAP, Y)
    elif sec == "radialfolder":
        Y = 9500
        label(b, "Radial folder — opens around your press, edge aware (motion-polish 3R)", X0, Y - 60)
        rf_scene(b, "Stone Light", X0, Y, (W / 2, 420), RF_APPS[:8], "Social", "centre · 8 apps")
        rf_scene(b, "Steel Dark", X0 + GAP, Y, (60, 300), RF_APPS[:8], "Social", "top-left corner · 8 (centre slides, then arcs)")
        rf_scene(b, "Stone Light", X0 + 2 * GAP, Y, (W - 40, 460), RF_APPS[:12], "Social", "right edge · 12 (arc faces away)")
        rf_scene(b, "Steel Dark", X0 + 3 * GAP, Y, (W * 0.3, DOCK_Y + 30), ["Spotify", "YouTube Music", "Music", "Photos", "Gallery", "Camera"], "Media", "dock folder · 6", over_dock=True)
        rf_scene(b, "Stone Light", X0 + 4 * GAP, Y, (W / 2, 400), RF_APPS[:22], "Everything", "22 apps · page 1 of 2")
        rf_scene(b, "Stone Light", X0 + 5 * GAP, Y, (W / 2, 420), RF_APPS[:3], "Trio", "3 apps · left / top / right")
        rf_spec(b, X0 + 6 * GAP, Y)
        Y2 = Y + H + 160
        label(b, "Radial folder — bloom (LAUNCH, 24 ms stagger by angle) and close", X0, Y2 - 60)
        for k, (pp, lab) in enumerate([(0.0, "0 ms · press: scrim starts, face puffs"), (0.3, "~90 ms · inner ring leaves the face"), (0.6, "~180 ms · overshoot, outer ring follows"), (1.0, "settled · labels fade in")]):
            rf_scene(b, "Stone Light", X0 + k * GAP, Y2, (W / 2, 420), RF_APPS[:12], "Social", lab, p=max(pp, 0.001))
        rf_scene(b, "Stone Light", X0 + 4 * GAP, Y2, (W / 2, 420), RF_APPS[:12], "Social", "close · CLOSE back into the icon, catch bounce", p=0.35)
    elif sec == "phase5":
        Y = 9280
        label(b, "Phase 5 — workspaces & themes", X0, Y - 60)
        p5_workspace(b, "Stone Light", X0, Y)
        p5_workspace_swipe(b, "Steel Dark", X0 + GAP, Y)
        p5_workspace_edit(b, "Stone Light", X0 + 2 * GAP, Y)
        p5_search_first(b, "Stone Light", X0 + 3 * GAP, Y)
        p5_palette(b, "Steel Dark", X0 + 4 * GAP, Y, ">", [(">theme ‹name›", "Switch theme instantly", None), (">settings ‹page›", "Jump to a Settings page (wifi, battery…)", None),
                   (">ws ‹n | name›", "Jump to a workspace", None), (">dock ‹n›", "Dock icons per row", None), (">cols ‹n›", "Grid columns", None)], "command palette")
        p5_palette(b, "Stone Light", X0 + 5 * GAP, Y, ">theme to", [(">theme Craft dark", "Craft · dark mode", [real_theme("Craft Dark")[k] for k in ("bg", "accent", "accent2", "text")]),
                   (">theme Steel", "Steel · keeps your light/dark", [real_theme("Steel Dark")[k] for k in ("bg", "accent", "accent2", "text")])], ">theme drill-in")
        p5_live_recolor(b, X0 + 6 * GAP, Y)
        p5_spec(b, X0 + 7 * GAP, Y)
    elif sec == "resultsmotion":
        Y = 2600
        label(b, "Results motion — rise, pop in, re-rank, settle & sink", X0, Y - 60)
        rm_rise(b, "Stone Light", X0, Y)
        rm_popin(b, "Stone Light", X0 + GAP, Y)
        rm_rerank(b, "Stone Light", X0 + 2 * GAP, Y)
        rm_settle(b, "Stone Light", X0 + 3 * GAP, Y)
    elif sec == "roundbuttonmotion":
        Y = 4400
        label(b, "Round button motion — sticker, ripple, glyph moments (spec O)", X0, Y - 60)
        rb_ripple(b, "Stone Light", X0, Y)
        rb_glyphs(b, "Stone Light", X0 + GAP, Y)
        rb_ripple(b, "Steel Dark", X0 + 2 * GAP, Y)
    elif sec == "tangwidgets":
        Y = 16400
        label(b, "Tang widgets — wordmark, workspaces, The Lowdown (picker, default, narrow, tall)", X0, Y - 60)
        tw_picker(b, "Stone Light", X0, Y)
        tw_home(b, "Stone Light", X0 + GAP, Y, [("wordmark", 0, 0, 4, 1, False), ("workspaces", 0, 1, 4, 1, False), ("lowdown", 0, 2, 4, 1, False)], "defaults (4×1 each)",
                "Today's home, rebuilt from three ordinary widgets: each can move, resize or go.")
        tw_home(b, "Stone Light", X0 + 2 * GAP, Y, [("wordmark", 0, 0, 2, 1, False), ("lowdown", 2, 0, 2, 1, True), ("workspaces", 0, 1, 2, 1, False)], "minimum 2×1",
                "At 2×1 the wordmark shrinks to fit, the lowdown drops weather and shortens the date, the chips scroll (edge fade). Selected widget shows resize handles.")
        tw_home(b, "Steel Dark", X0 + 3 * GAP, Y, [("wordmark", 0, 0, 4, 2, False), ("lowdown", 0, 2, 4, 2, True)], "tall 4×2",
                "Wordmark scales with height. Lowdown at 4×2 adds the next event or alarm. Workspaces stays 1 row tall (horizontal resize only).")
        tw_spec(b, X0 + 4 * GAP, Y)
    elif sec == "togglemotion":
        Y = 5500
        label(b, "Toggle motion — sticker, stretch, ink, ripple, pending (spec P)", X0, Y - 60)
        tg_flip(b, "Stone Light", X0, Y)
        tg_wait(b, "Stone Light", X0 + GAP, Y)
        tg_flip(b, "Steel Dark", X0 + 2 * GAP, Y)
    elif sec == "menumotion":
        Y = 6600
        label(b, "Context menu motion — open, tabs, drag, close (spec Q)", X0, Y - 60)
        cm_open(b, "Stone Light", X0, Y)
        cm_inside(b, "Stone Light", X0 + GAP, Y)
        cm_close(b, "Stone Light", X0 + 2 * GAP, Y)
        cm_open(b, "Steel Dark", X0 + 3 * GAP, Y)
    elif sec == "setup":
        Y = 7400
        label(b, "First-open setup flow (sketch)", X0, Y - 60)
        for i, fn in enumerate((su_welcome, su_default, su_theme, su_extras, su_spaces, su_reveal, su_home)):
            fn(b, X0 + i * GAP, Y)
    elif sec == "chipmotion":
        Y = 7700
        label(b, "Chip motion — filter slide, hint morph (spec R)", X0, Y - 60)
        ch_filter(b, "Stone Light", X0, Y)
        ch_hint(b, "Stone Light", X0 + GAP, Y)
        ch_filter(b, "Steel Dark", X0 + 2 * GAP, Y)
    elif sec == "pages":
        Y = 7200
        label(b, "Home pages — each workspace is a page set (user decision, Phase 5)", X0, Y - 60)
        pages_home(b, "Stone Light", X0, Y)
        pages_feed(b, "Steel Dark", X0 + GAP, Y)
        pages_recordings(b, "Stone Light", X0 + 2 * GAP, Y)
        pages_edit(b, "Stone Light", X0 + 3 * GAP, Y)
        pages_edit(b, "Stone Light", X0 + 4 * GAP, Y, drag=True)
        pages_edit(b, "Stone Light", X0 + 5 * GAP, Y, picker=True)
        pages_remove_confirm(b, "Stone Light", X0 + 6 * GAP, Y)
        pages_spec(b, X0 + 7 * GAP, Y)
    elif sec == "bundles":
        Y = 10260
        label(b, "Theme bundles: colours + wallpaper + icons, per workspace", X0, Y - 60)
        tb_picker(b, X0, Y)
        tb_workspace(b, X0 + GAP, Y, BUNDLES[0], "Home", "letter")
        tb_workspace(b, X0 + 2 * GAP, Y, BUNDLES[2], "Work", "tinted")
        tb_workspace(b, X0 + 3 * GAP, Y, BUNDLES[3], "Play", "tinted")
        tb_swipe(b, X0 + 4 * GAP, Y)
        tb_edit(b, X0 + 5 * GAP, Y)
        tb_spec(b, X0 + 6 * GAP, Y)
        tb_auto(b, "light", X0 + 7 * GAP, Y)
        tb_auto(b, "dark", X0 + 8 * GAP, Y)
    elif sec == "phase6":
        Y = 11240
        label(b, "Phase 6 — The Lowdown + icon theming", X0, Y - 60)
        p6_home(b, "Stone Light", X0, Y)
        p6_home(b, "Steel Dark", X0 + GAP, Y, tag="lowdown + weather", weather=True)
        p6_event(b, X0 + 2 * GAP, Y)
        p6_charging(b, X0 + 3 * GAP, Y)
        p6_overflow(b, X0 + 4 * GAP, Y)
        p6_empty(b, X0 + 5 * GAP, Y)
        p6_taps(b, X0 + 6 * GAP, Y)
        p6_longpress(b, X0 + 7 * GAP, Y)
        p6_edit_menu(b, X0 + 8 * GAP, Y)
        p6_weather_optin(b, X0 + 9 * GAP, Y)
        p6_weather_sheet(b, X0 + 15 * GAP, Y)
        p6_icon_style(b, X0 + 10 * GAP, Y, "original", "Craft Dark")
        p6_icon_style(b, X0 + 11 * GAP, Y, "tinted", "Craft Dark")
        p6_icon_style(b, X0 + 12 * GAP, Y, "pack", "Craft Dark")
        p6_pack_picker(b, X0 + 13 * GAP, Y)
        p6_spec(b, X0 + 14 * GAP, Y)
    elif sec == "phase7":
        Y = 12220
        label(b, "Phase 7 — Feed (−1 page)", X0, Y - 60)
        feed_frame(b, "Stone Light", X0, Y, "Discover-style", draw_tag=True)
        feed_frame(b, "Craft Dark", X0 + GAP, Y, "Work workspace", draw_tag=True, sel=1)
        p7_swipe(b, X0 + 2 * GAP, Y)
        p7_longpress(b, X0 + 3 * GAP, Y)
        p7_reader(b, X0 + 4 * GAP, Y)
        p7_add_menu(b, X0 + 5 * GAP, Y)
        p7_add_url(b, X0 + 6 * GAP, Y)
        p7_curated(b, X0 + 7 * GAP, Y)
        p7_list_detail(b, X0 + 8 * GAP, Y)
        p7_add_git(b, X0 + 9 * GAP, Y)
        p7_manage(b, X0 + 10 * GAP, Y)
        p7_states(b, X0 + 11 * GAP, Y)
        p7_spec(b, X0 + 12 * GAP, Y)
    elif sec == "ranking":
        Y = 13200
        label(b, "Feed ranking: algorithms, tags, bring your own", X0, Y - 60)
        alg_picker(b, X0, Y)
        alg_weights(b, X0 + GAP, Y)
        alg_why(b, X0 + 2 * GAP, Y)
        alg_tags(b, X0 + 3 * GAP, Y)
        alg_tag_weights(b, X0 + 4 * GAP, Y)
        alg_rules(b, X0 + 5 * GAP, Y)
        alg_script(b, X0 + 6 * GAP, Y)
        alg_embed(b, X0 + 7 * GAP, Y)
        alg_spec(b, X0 + 8 * GAP, Y)
    elif sec == "recordings":
        Y = 14180
        label(b, "GrapheneOS call recordings", X0, Y - 60)
        cr_access(b, X0, Y)
        cr_list(b, X0 + GAP, Y)
        cr_playing(b, X0 + 2 * GAP, Y)
        cr_select(b, X0 + 3 * GAP, Y)
        cr_system_dialog(b, X0 + 4 * GAP, Y)
        cr_cleanup(b, X0 + 5 * GAP, Y)
        cr_search(b, X0 + 6 * GAP, Y)
        cr_spec(b, X0 + 7 * GAP, Y)
    elif sec == "settings":
        Y = 0
        label(b, "Settings — Android Settings pattern (docs/design/settings.md)", X0, Y - 60)
        st_top(b, "Stone Light", X0, Y)
        st_top(b, "Craft Dark", X0 + GAP, Y, icons="tinted")
        st_top_scrolled(b, "Stone Light", X0 + 2 * GAP, Y)
        st_home(b, "Stone Light", X0 + 3 * GAP, Y)
        st_home(b, "Craft Dark", X0 + 4 * GAP, Y)
        st_drawer(b, "Stone Light", X0 + 5 * GAP, Y)
        st_look(b, "Stone Light", X0 + 6 * GAP, Y)
        st_search(b, "Stone Light", X0 + 7 * GAP, Y)
        st_home(b, "Stone Light", X0 + 8 * GAP, Y, hl=True)
        st_motion(b, X0 + 9 * GAP, Y)
        st_look(b, "Tang Dark", X0 + 10 * GAP, Y)
        st_look(b, "Tang Light", X0 + 11 * GAP, Y, shape="Squircle")
    elif sec == "menu":
        label(b, "Long-press menu (Pixel-style, Tang styling)", X0, 2240)
        for i, n in enumerate(("Stone Light", "Steel Dark")): longpress(b, n, X0 + i * GAP, 2300)
    b.dump(f"{sec}.json", sec)
    print(sec, len(b.steps), "steps")

