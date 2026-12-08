"""Generate FigCraft batch steps for the Tang mocks. Writes one calls file per section."""
import json, math, os, random, sys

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
    def image(s, par, path, x, y, w, h, name="Image"):
        """A bitmap from disk (image.place, fill mode), as a child of `par`."""
        import base64
        s.n += 1; nm = f"n{s.n}"
        s.parent[nm] = par["$ref"] if isinstance(par, dict) else None
        data = base64.b64encode(open(path, "rb").read()).decode()   # FigCraft is sandboxed: send bytes, not a path
        s.steps.append({"as": nm, "command": "image.place", "params": {"data": data, "parent": par, "x": x, "y": y, "width": w, "height": h, "name": name, "mode": "fill"}})
        return {"$ref": nm}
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
# Theme::danger (crates/theme danger_pair): the palette red (OKLCH hue 27) with only its lightness
# stepped 0.01 at a time (chroma gamut-mapped) until it reaches WCAG AA 4.5:1 against both the
# mode's bg and surface: darker in light modes, lighter in dark modes.
def _srgb_hex(L_, C_, h):
    import math as _m
    a, b_ = C_ * _m.cos(_m.radians(h)), C_ * _m.sin(_m.radians(h))
    l_ = (L_ + 0.3963377774 * a + 0.2158037573 * b_) ** 3
    m_ = (L_ - 0.1055613458 * a - 0.0638541728 * b_) ** 3
    s_ = (L_ - 0.0894841775 * a - 1.2914855480 * b_) ** 3
    lin = (4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
           -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
           -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_)
    if min(lin) < -1e-4 or max(lin) > 1 + 1e-4: return None
    enc = lambda x: 12.92 * x if x <= 0.0031308 else 1.055 * x ** (1 / 2.4) - 0.055
    return "#" + "".join(f"{round(max(0, min(1, enc(max(0, x)))) * 255):02X}" for x in lin)


def _lum(hx):
    c = [int(hx[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    c = [x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def contrast(a, b_):
    la, lb = sorted((_lum(a), _lum(b_)), reverse=True); return (la + 0.05) / (lb + 0.05)


def danger_for(pal, dark):
    L_, C0, H_ = (0.70, 0.19, 27.0) if dark else (0.56, 0.20, 27.0)
    for _ in range(100):
        C_ = C0
        while (hx := _srgb_hex(L_, C_, H_)) is None: C_ -= 0.002
        if min(contrast(hx, pal["bg"]), contrast(hx, pal["surface"])) >= 4.5: return hx
        L_ += 0.01 if dark else -0.01
    return hx


for _d in THEME_SETS.values():
    _d["light"]["danger"] = danger_for(_d["light"], False); _d["dark"]["danger"] = danger_for(_d["dark"], True)
# on_danger: ink on a danger fill. The mode's bg when it reaches AA 4.5:1 on danger, else white or near-black (higher).
def on_danger_for(pal):
    if contrast(pal["bg"], pal["danger"]) >= 4.5: return pal["bg"]
    return max(("#FFFFFF", "#111111"), key=lambda c: contrast(c, pal["danger"]))


for _d in THEME_SETS.values():
    for _m in ("light", "dark"): _d[_m]["on_danger"] = on_danger_for(_d[_m])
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


def wallpaper(b, name, x, y, k=None, parent=None):
    f = b.frame(f"{name}", x, y, W, H, THEMES[name]["bg"], parent=parent)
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
    "pause": lambda b, f, x, y, c: (b.ell(f, x + 12, y + 12, 9, "none", stroke=c), b.path(f, [(x + 10, y + 9), (x + 10, y + 15)], c, 2), b.path(f, [(x + 14, y + 9), (x + 14, y + 15)], c, 2)),
    "updates": lambda b, f, x, y, c: (b.path(f, [(x + 4, y + 7), (x + 20, y + 7)], c, 2), b.path(f, [(x + 9.5, y + 4.5), (x + 11, y + 2), (x + 14, y + 2), (x + 15.5, y + 4)], c, 2), b.path(f, [(x + 9.5, y + 4.5), (x + 9.5, y + 2)], c, 2),
                                      b.path(f, [(x + 6, y + 7), (x + 7, y + 21), (x + 17, y + 21), (x + 18, y + 7)], c, 2)),
    "open": lambda b, f, x, y, c: (b.path(f, [(x + 13, y + 4), (x + 20, y + 4), (x + 20, y + 11)], c, 2), b.path(f, [(x + 20, y + 4), (x + 11, y + 13)], c, 2),
                                   b.path(f, [(x + 17, y + 15), (x + 17, y + 20), (x + 4, y + 20), (x + 4, y + 7), (x + 9, y + 7)], c, 2)),
}


def _g_refresh(b, f, x, y, c):
    """Refresh / retry: a clockwise arc (gap top right) ending at 12 o'clock in a right-pointing chevron. Stroke 2, 24 grid."""
    import math as _m
    pts = [(x + 12 + 7.5 * _m.cos(_m.radians(a)), y + 12 + 7.5 * _m.sin(_m.radians(a))) for a in range(-35, 271, 10)] + [(x + 12, y + 4.5)]
    b.path(f, pts, c, 2)
    b.path(f, [(x + 9, y + 1.5), (x + 12.5, y + 4.5), (x + 9, y + 7.5)], c, 2)


def _g_share(b, f, x, y, c):
    """Share: three nodes (right top, left middle, right bottom) joined by two strokes. Stroke 2, 24 grid."""
    for nx, ny in ((18, 5.5), (6, 12), (18, 18.5)): b.ell(f, x + nx, y + ny, 2.6, "none", stroke=c, sw=2)
    b.path(f, [(x + 8.3, y + 10.8), (x + 15.7, y + 6.7)], c, 2); b.path(f, [(x + 8.3, y + 13.2), (x + 15.7, y + 17.3)], c, 2)


ICONS["refresh"] = _g_refresh
ICONS["share"] = _g_share
# Glyphs for icon buttons on mocks (24 grid, stroke 2): ICONS plus the action glyphs Form components draws itself.
GLYPHS = dict(ICONS)
GLYPHS.update({
    "plus": lambda b, f, x, y, c: (b.path(f, [(x + 12, y + 5), (x + 12, y + 19)], c, 2), b.path(f, [(x + 5, y + 12), (x + 19, y + 12)], c, 2)),
    "check": lambda b, f, x, y, c: b.path(f, [(x + 5, y + 12.5), (x + 10, y + 17.5), (x + 19, y + 7)], c, 2),
    "close": lambda b, f, x, y, c: (b.path(f, [(x + 6, y + 6), (x + 18, y + 18)], c, 2), b.path(f, [(x + 18, y + 6), (x + 6, y + 18)], c, 2)),
    "pencil": lambda b, f, x, y, c: (b.path(f, [(x + 4, y + 20), (x + 4, y + 16), (x + 15, y + 5), (x + 19, y + 9), (x + 8, y + 20)], c, 2, closed=True),
                                     b.path(f, [(x + 12.5, y + 7.5), (x + 16.5, y + 11.5)], c, 2)),
    "play": lambda b, f, x, y, c: b.path(f, [(x + 8, y + 5), (x + 19, y + 12), (x + 8, y + 19)], None, 0, fill=c, closed=True),
    "more": lambda b, f, x, y, c: [b.ell(f, x + 12, y + yy, 2, c) for yy in (5, 12, 19)],   # ⋮ overflow
})


def ibtn(b, f, t, cx, cy, glyph, kind="plain", label=None, col=None, r=20):
    """Icon button (Form components · Icon button): 24 dp glyph centred on (cx, cy) in a 48 dp hit.
    kind (Icon button Kind): plain (glyph only), tonal (muted disc), outlined / round (surface disc + 1.5 text ring,
    the reader header style), accent (Accent filled: accent disc, bg glyph), danger (danger disc, on_danger glyph).
    `label` is the a11y label (the literal action); it names the layer so the mock carries it."""
    g = b.frame(f"icon button · {label or glyph}", cx - 24, cy - 24, 48, 48, "#00000000", parent=f, clip=False)
    ink = col or t["text"]
    if kind in ("round", "outlined"): b.ell(g, 24, 24, r, t["surface"], stroke=t["text"], sw=1.5)
    elif kind == "tonal": b.ell(g, 24, 24, r, t["muted"])
    elif kind == "accent": b.ell(g, 24, 24, r, t["accent"]); ink = col or t["bg"]
    elif kind == "danger": b.ell(g, 24, 24, r, t["danger"]); ink = col or t["on_danger"]
    GLYPHS[glyph](b, g, 12, 12, ink)
    return g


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
    b.ell(f, x + (26 if on else 10), y + 10, 8, t["surface"] if on else t["dim"])   # code: KNOB 16, inset 2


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


def popup_v2(b, f, t, pressed_top, tab, app, shortcuts, perms, limit_top, limit_bottom, PX=20, pins=(), buttons=("info", "trash", "hide"), disabled=()):
    """pins: pin rows after the shortcuts (ui.rs:8733), e.g. ("-", "Remove from home screen"), ("+", "Add to dock"), ("w", "Widgets").
    buttons: round buttons in menu_items order (App info, Uninstall | Uninstall updates, Hide, Pause); disabled: dimmed ones (hide_blocked)."""
    PW, PAD, HEAD, TABS = min(256, W - 32), 8, 24, 34
    nat_list = max((1 + len(shortcuts) + len(pins)) * LH + ACT_FOOT, len(perms) * LH + PERM_FOOT)  # same height for both tabs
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
    items = ([("open", "Open")] + [("sc", s) for s in shortcuts] + [("pin", p_) for p_ in pins]) if tab == "actions" else [("perm", p) for p in perms]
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
        elif kind == "pin":
            sign, lab = it
            if sign == "w":   # 2x2 tiles glyph (ui.rs MenuItem::Widgets)
                for gx_ in (0, 10):
                    for gy_ in (0, 10): b.rect(clip, x0 + 2 + gx_, yy + 10 + gy_, 8, 8, "none", 2, stroke=t["text"], sw=1.6)
            else:
                b.text(clip, "−" if sign == "-" else "+", x0, yy + 6, SUBF, 18, t["text"], w=22, align="center")
            tt(b, clip, lab, x0 + 30, yy + 9, PW - 4 - x0 - 30 - 12, SUBF, 15, t["text"])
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
        for i, ic in enumerate(buttons):
            cx, cy = PX + 14 + 16 + i * 44, fy + 9 + 20
            op_ = 0.4 if ic in disabled else None
            e_ = b.ell(f, cx, cy, 16, t["muted"]); ICONS[ic](b, f, cx - 12, cy - 12, t["text"])
            if op_: b.ell(f, cx, cy, 17, t["surface"], opacity=0.6)   # Disabled: 40 % (Round button)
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
    """ui.rs widget_picker_view: full-screen surface page, back + 'Widgets', TANG group first, then app groups."""
    t = THEMES[name]; f = b.frame(f"Widgets · {name}", x, y, W, H, t["surface"], clip=True)
    st_subbar(b, f, t, "Widgets")
    yy = 104
    def group(lab):
        nonlocal yy
        b.text(f, lab, 16, yy + 16, BODY, 11, t["accent"], ls=1.5); yy += 40
    def row(lab, size, draw=None, pressed=False):
        nonlocal yy
        if pressed: b.rect(f, 0, yy, W, 80, t["muted"])
        pv = b.frame(f"preview · {lab}", 16, yy + 8, 96, 64, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
        b.rect(pv, 0, 0, 96, 64, t["bg"], 12, opacity=0.38)
        if draw: draw(b, pv, t, 96, 64)
        else:
            b.rect(pv, 10, 12, 76, 10, t["dim"], 5, opacity=0.5); b.rect(pv, 10, 30, 52, 8, t["dim"], 4, opacity=0.35); b.rect(pv, 10, 44, 64, 8, t["dim"], 4, opacity=0.35)
        tt(b, f, lab, 124, yy + 20, W - 140, SUBF, 16, t["text"])
        b.text(f, size, 124, yy + 44, BODY, 12, t["dim"])
        yy += 80
    group("TANG")
    row("Tang wordmark", "4×1", tw_wordmark); row("Workspaces", "4×1", tw_chips, pressed=True); row("The Lowdown", "4×1", tw_lowdown)
    group("CALENDAR"); row("Agenda", "4×2"); row("Month", "4×3")
    group("CLOCK"); row("Analog clock", "2×2")
    group("WEATHER"); row("Today", "4×1")
    theme_tag(b, f, t, f"{name} · Tang widgets · picker")
    note(b, f, t, 0, 0, W, "widget_picker_view (ui.rs:4693): a full-screen page, not a sheet. Back + 'Widgets' header (48 dp). Group labels in accent caps: TANG first (Tang wordmark, Workspaces, The Lowdown, each 4×1 by default), then each app's widgets under its name. Rows ≥ 80 dp: 96×64 preview, name, default size. Tap adds at the first free spot; long-press lifts the preview to drag onto any page. Pressed row: muted fill. The page rises in and leaves the same way; previews that arrive late fade in over the muted slot.")
    return f


def tw_picker_states(b, name, x, y):
    """Picker opened from one app (widget_picker_pkg) and its empty / failed states."""
    t = THEMES[name]; f = b.frame(f"Widgets · one app · {name}", x, y, W, H, t["surface"], clip=True)
    st_subbar(b, f, t, "Widgets")
    b.text(f, "CLOCK", 16, 120, BODY, 11, t["accent"], ls=1.5)
    pv = b.frame("preview · Analog clock", 16, 152, 96, 64, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
    b.ell(pv, 48, 32, 24, "none", stroke=t["text"], sw=1.5); b.path(pv, [(48, 32), (48, 16)], t["text"], 2); b.path(pv, [(48, 32), (60, 38)], t["text"], 2)
    tt(b, f, "Analog clock", 124, 164, W - 140, SUBF, 16, t["text"]); b.text(f, "2×2", 124, 188, BODY, 12, t["dim"])
    b.text(f, "One app (from its icon menu → Widgets): the TANG group is skipped; only that app's widgets list.", 16, 248, BODY, 11.5, t["dim"], w=W - 32)
    b.path(f, [(16, 320), (W - 16, 320)], t["dim"], 1)
    b.text(f, "EMPTY", 16, 344, BODY, 11, t["dim"], ls=1.5)
    b.text(f, "Not a dang widget that dang would.", 16, 372, BODY, 14, t["dim"], w=W - 32)
    b.text(f, "FAILED TO ADD (toast)", 16, 440, BODY, 11, t["dim"], ls=1.5)
    b.rect(f, 40, 472, W - 80, 44, t["text"], 22)
    b.text(f, "Dang, that widget wouldn't.", 40, 485, BODY, 13, t["bg"], w=W - 80, align="center")
    theme_tag(b, f, t, f"{name} · Tang widgets · picker · one app, empty, failed")
    return f


def tw_pin(b, name, x, y, kind="widget", frac=1.0, label_=None):
    """ui.rs pin-sheet: an app asks to put a widget / shortcut on Home. 50 % black scrim, card 12 dp from the edges."""
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    for s_ in b.steps:
        if s_.get("as") == f["$ref"]: s_["params"]["name"] = f"Pin sheet · {kind} · {name}"
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.5 * frac, name="scrim")
    ch = 148; cy = H - 12 - 24 - ch * frac + (1 - frac) * 40
    if frac > 0:
        b.rect(f, 12, cy, W - 24, ch, t["surface"], 20, stroke=t["text"], sw=1.5, shadow=(t["accent"], 3, 3), opacity=frac if frac < 1 else None)
        app = "Weather" if kind == "widget" else "Signal"
        ttl = label_ or ("Today" if kind == "widget" else "Note to self")
        app_icon(b, f, t, 12 + 16 + 24, cy + 18, app, size=48, label=False)
        tt(b, f, f"Put “{ttl}”'s thang on Home?", 12 + 84, cy + 18, W - 24 - 100, SUBF, 18, t["text"])
        b.text(f, f"{app} · {kind}", 12 + 84, cy + 70, BODY, 12.5, t["dim"])
        b.rect(f, W - 12 - 16 - 72, cy + ch - 56, 72, 40, t["accent"], 16)
        b.text(f, "Add", W - 12 - 16 - 72, cy + ch - 46, SUBF, 15, t["bg"], w=72, align="center")
        b.text(f, "Cancel", W - 12 - 16 - 72 - 8 - 80, cy + ch - 46, SUBF, 15, t["text"], w=80, align="center")
    gbar(b, f, t)
    tag = f"pin sheet · {kind}" + ("" if frac >= 1 else f" · {int(frac * 100)} %")
    theme_tag(b, f, t, f"{name} · {tag}")
    return f


def tw_pin_motion(b, name, x, y):
    t = THEMES[name]; f = b.frame(f"pin sheet motion · {name}", x, y, W, H, t["surface"], clip=True)
    b.text(f, "PIN SHEET · ENTER / EXIT", 24, 44, BODY, 10, t["dim"]); b.text(f, "Card rises, scrim fades", 24, 60, SUBF, 20, t["text"], w=W - 48)
    for k, (fr_, ms) in enumerate(((0.0, 0), (0.4, 80), (0.85, 160), (1.0, 240))):
        ox = 24 + (k % 2) * ((W - 48) / 2 + 8); oy = 120 + (k // 2) * 330
        cw, chh = (W - 48) / 2 - 8, 300
        c = b.frame(f"pin {ms} ms", ox, oy, cw, chh, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
        b.rect(c, 0, 0, cw, chh, "#000000", opacity=0.5 * fr_)
        if fr_ > 0:
            sy = chh - 8 - 70 * fr_ + (1 - fr_) * 20
            b.rect(c, 6, sy, cw - 12, 62, t["surface"], 10, stroke=t["text"], sw=1.2, opacity=fr_)
            b.rect(c, 14, sy + 10, 20, 20, t["accent"], 6, opacity=fr_)
            b.rect(c, cw - 50, sy + 38, 36, 16, t["accent"], 8, opacity=fr_)
        b.rect(c, 0, 0, cw, chh, "none", 12, stroke=t["text"], sw=1.2)
        b.text(f, f"{ms} ms", ox, oy + chh + 6, BODY, 10.5, t["dim"])
    b.text(f, "Enter: the card rises 40 dp from below and fades in, 240 ms ease-out; scrim 0 → 50 % black. Cancel, scrim tap or Back: reversed in 180 ms. Add: the card fades while the new widget or shortcut grows into its home cell (FLIP); nothing pops.",
           24, 120 + 2 * 330 + 30, BODY, 11, t["text"], w=W - 48)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · pin sheet motion")
    return f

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
    btn(b, f, t, 24, H - 104, W - 48, "Get started")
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
    btn(b, f, t, 24, H - 104, W - 48, f"Use {t['theme']}")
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
    btn(b, f, t, 24, H - 104, W - 48, "Continue")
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
    btn(b, f, t, 24, H - 104, W - 48, "Continue")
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
    btn(b, f, t, 24, H - 104, W - 48, "Go to home")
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


def gbar(b, f, t, h=H):
    b.rect(f, W / 2 - 54, h - 14, 108, 4, t["text"], 2, opacity=0.7)
    b.rect(f, 0, h - 32, W, 32, "none", name="system gesture inset (no app gestures)")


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
    cw = (CW - 24) / cols; icon = max(24, min(54, cw - 10)); labels = False; ch = icon + 16   # no labels inside a folder
    rows_total = (len(apps) - 1) // cols + 1
    max_rows = 4
    rows_vis = min(rows_total, max_rows)
    head = 58
    CH = head + rows_vis * ch + 16 + (0 if rows_total <= max_rows else 0)
    cy0 = (H - CH) / 2 - 40
    b.rect(f, cx0, cy0, CW, CH, t["surface"], 26, stroke=t["text"], shadow=(t["accent"], 5, 5), name="folder card")
    # title: tap the name to edit it in place (no Rename button); editing shows a ✓ submit
    if renaming:
        b.rect(f, cx0 + 16, cy0 + 10, CW - 32 - 48, 40, t["muted"], 20, stroke=t["accent"], sw=2.5, name="name field · editing")
        tt(b, f, fname, cx0 + 32, cy0 + 19, CW - 32 - 48 - 34, SUBF, 18, t["text"])
        b.rect(f, cx0 + 32 + min(len(fname) * 10.5, CW - 32 - 48 - 34), cy0 + 18, 2, 24, t["accent"], 1, name="caret")
        bx = cx0 + CW - 16 - 40
        b.rect(f, bx, cy0 + 10, 40, 40, t["accent"], 20, shadow=(t["text"], 2, 2), name="✓ submit")
        b.path(f, [(bx + 12, cy0 + 30), (bx + 18, cy0 + 36), (bx + 29, cy0 + 24)], t["bg"], 2.6)
    else:
        tt(b, f, fname, cx0 + 20, cy0 + 18, CW - 40, SUBF, 19, t["text"])
    clip = b.frame("folder grid (scrolls)", cx0 + 2, cy0 + head, CW - 4, rows_vis * ch + 8, "#00000000", parent=f, clip=True)
    for i, a in enumerate(apps):
        cx = 10 + cw * (i % cols + 0.5); tp = 4 + (i // cols) * ch
        fill = app_fill(t, a)
        b.rect(clip, cx - icon / 2, tp, icon, icon, fill, icon_r(t, icon), shadow=(t["text"], 2, 2))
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
    if renaming:
        keyboard_ok(b, f, t, H - 270)
        note(b, f, t, 0, 0, W, "Tap the name to edit it in place: field with caret, visible ✓ button. ✓ key submits. No Rename button.")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")


def folder_longpress(b, name, x, y):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    pos = home_with_folders(b, f, t); dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    cx, tp, ic = pos[1]
    folder_tile(b, f, t, cx, tp, ic, "Social", SOCIAL)
    PW, PX = 256, max(16, min(W - 16 - 256, cx - 40))
    rows = [("open", "Open"), ("pen", "Rename"), ("ungroup", "Ungroup (apps go to free home cells)"), ("trash", "Remove folder…")]
    PH = 8 + 22 + sum(54 if len(l) > 20 else 36 for _, l in rows) + 8; PY = tp - 10 - PH
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    nx = cx - 8; b.path(f, [(nx, PY + PH - 2), (nx + 8, PY + PH + 7), (nx + 16, PY + PH - 2)], t["text"], 2, fill=t["surface"])
    tt(b, f, "FOLDER · SOCIAL · 6 IN THE GANG", PX + 14, PY + 10, PW - 28, BODY, 10, t["dim"])
    yy = PY + 30
    for kind, lab in rows:
        gx, gy = PX + 14, yy + 8; c = t["text"]
        if kind == "open": ICONS["open"](b, f, gx - 2, gy - 2, c)
        elif kind == "pen": b.path(f, [(gx + 3, gy + 15), (gx + 13, gy + 5), (gx + 16, gy + 8), (gx + 6, gy + 18), (gx + 2, gy + 19)], c, 1.6, closed=True)
        elif kind == "ungroup":
            b.rect(f, gx, gy + 2, 8, 8, "none", 2, stroke=c, sw=1.5); b.rect(f, gx + 11, gy + 2, 8, 8, "none", 2, stroke=c, sw=1.5)
            b.rect(f, gx, gy + 12, 8, 8, "none", 2, stroke=c, sw=1.5); b.rect(f, gx + 11, gy + 12, 8, 8, "none", 2, stroke=c, sw=1.5)
        else: ICONS["trash"](b, f, gx - 2, gy - 2, t["danger"])
        if len(lab) > 20: b.text(f, lab, PX + 44, yy + 9, SUBF, 15, t["text"], w=PW - 58); yy += 54; continue
        tt(b, f, lab, PX + 44, yy + 9, PW - 58, SUBF, 15, t["danger"] if kind == "trash" else t["text"])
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
        ("Open", "Centred card over a scrim, above the dock. Title on one line (ellipsis allowed for titles); tap it to edit in place with a ✓ submit (✓ key submits). No labels inside. 4 columns (follows grid columns, max 6), up to 4 rows visible, then the grid scrolls with a fade and thumb."),
        ("Inside", "Same icon rules as home. Drag an app out of the card to place it on home or the dock; the card closes when the finger leaves it."),
        ("Long-press", "Popup: Open, Rename, Ungroup (apps go to free home cells), Remove folder… (asks first: Ditch “Social”? Its 6 apps hang back.)."),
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
def rf_layout(press, n, over_dock=False, icon=48, page=0, bottom=None):
    sp = RFSpec(icon); S = (RF_SIDE, RF_STATUS, W - RF_SIDE, bottom or ((SEARCH_Y4 - 8) if over_dock else (DOCK_Y - 8)))
    cap = RF_SHIFT_DOCK if over_dock else RF_SHIFT
    if bottom: cap = 1000                       # keyboard up: the ring re-runs above it, however far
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

def rf_icon(b, f, t, cx, cy, name, size=48, alpha=None, label=False):
    """Icon inside an open folder: the theme's icon shape (Tang: Leaf), never a label (user rule)."""
    fill = app_fill(t, name)
    b.rect(f, cx - size / 2, cy - size / 2, size, size, fill, icon_r(t, size), shadow=(t["text"], 2, 2), opacity=alpha)
    b.text(f, name[0], cx - size / 2, cy - size / 2 + size * 0.2, SUBF, size * 0.46, t["text"] if fill == t["muted"] else "#FFFFFF", w=size, align="center")


def name_pill(b, f, t, cx, cy, fname, editing=False):
    """Folder name pill (app ui.rs open folder): 48 tall, r24, text centred with 16 dp each side; tap to edit in
    place. Editing is the Text field · Pill: the resting chip fades out as the field fades in (one outline only):
    muted fill, 2 dp accent border, 4 dp accent halo at 18 %, ✓ (40 accent disc) inside the right end."""
    tw = min(len(fname) * 8.4, 180) + 32
    if not editing:
        b.rect(f, cx - tw / 2, cy - 24, tw, 48, t["surface"], 24, stroke=t["text"], sw=1.5, name="name pill · tap to edit")
        tt(b, f, fname, cx - tw / 2 + 16, cy - 9, tw - 32, SUBF, 15, t["text"], align="center")
        return
    bw = 48; tw += bw - 16; x0 = cx - tw / 2
    b.rect(f, x0 - 4, cy - 28, tw + 8, 56, "none", 28, stroke=t["accent"], sw=4, opacity=0.18, name="halo 18 %")
    b.rect(f, x0, cy - 24, tw, 48, t["muted"], 24, stroke=t["accent"], sw=2, name="name field · editing")
    tt(b, f, fname, x0 + 16, cy - 9, tw - 16 - bw, SUBF, 15, t["text"])
    b.rect(f, x0 + 16 + min(len(fname) * 9, tw - 16 - bw), cy - 11, 2, 22, t["accent"], 1, name="caret")
    dx, dy = x0 + tw - bw / 2, cy
    b.ell(f, dx, dy, 20, t["accent"], name="✓ submit")
    b.path(f, [(dx - 8, dy), (dx - 2, dy + 6), (dx + 9, dy - 6)], t["bg"], 2.4)


def keyboard_ok(b, f, t, top):
    """IME with the ✓ (IME_ACTION_DONE) key bottom-right: it submits like the ✓ button."""
    keyboard(b, f, t, top)
    kx, ky = W - 12 - 72, top + 12 + 3 * 52
    b.rect(f, kx, ky, 72, 44, t["accent"], 8, name="✓ key")
    b.path(f, [(kx + 26, ky + 22), (kx + 33, ky + 29), (kx + 47, ky + 15)], t["bg"], 2.6)

RF_HOME = ["Calendar", "Maps", "Keep Notes", "Weather", "Bitwarden", "Files", "Drive"]


def rf_scene(b, name, x, y, slot, apps, fname, tag, over_dock=False, p=1.0, page=0, tether=True, note_=None, editing=False, parent=None):
    """Home + scrim + radial folder at open progress p (1 = settled). The ring centres on the collapsed tile's
    centre (home slot 0-7, or the dock's Media folder when over_dock), clamped to the screen edges. No copy of the
    folder sits in the middle: the name pill does (tap to edit). Icons inside carry no labels."""
    t = THEMES[name]; f = wallpaper(b, name, x, y, parent=parent)
    wordmark(b, f, t, 24, 70)
    items = list(RF_HOME); items.insert(0 if over_dock else slot, ("Media" if over_dock else fname, apps))
    if over_dock: items = RF_HOME + ["Clock"]
    pos = home_with_folders(b, f, t, items=items); dock_with_folder(b, f, t); pill(b, f, t, SEARCH_Y4)
    if over_dock:
        step, ic, _, top = dock_geom(5, 1); tile = (12 + step * 1.5, top + 6 + ic / 2)
    else:
        cx_, tp_, ic = pos[slot]; tile = (cx_, tp_ + ic / 2)
    L = rf_layout(tile, len(apps), over_dock=over_dock, page=page, bottom=(H - 270 - 8) if editing else None)
    c = L["c"]
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55 * min(1, p * 1.6), name="scrim")
    if tether and L["shift"] >= 32 and p > 0.3:
        b.path(f, [tile, c], t["accent"], 2, opacity=0.7)
        b.ell(f, tile[0], tile[1], 4, t["accent"])
    if p > 0.5: name_pill(b, f, t, c[0], c[1], fname, editing=editing)
    base = page * L["cap"]
    for i, (ri, th, pt) in enumerate(L["slots"]):
        # stagger by angular order within each ring (24 ms, cap 8); LAUNCH overshoot ~14%
        delay = min(i if ri == 0 else i - sum(1 for s in L["slots"] if s[0] == 0), 8) * 0.07 + 0.08 * ri
        q = max(0.0, min(1.0, (p - delay) / max(0.01, 1 - delay)))
        ov = 1 + 0.14 * _rf_m.sin(_rf_m.pi * q) if 0 < q < 1 else 1
        px_ = c[0] + (pt[0] - c[0]) * q * ov; py_ = c[1] + (pt[1] - c[1]) * q * ov
        if q <= 0: continue
        rf_icon(b, f, t, px_, py_, apps[base + i], size=48 * (0.5 + 0.5 * q), alpha=None if q >= 1 else 0.3 + 0.7 * q)
    if L["pages"] > 1 and p >= 1:
        for k in range(L["pages"]):
            b.rect(f, W / 2 - L["pages"] * 8 + k * 16 + 4, DOCK_Y - 2, 8, 8, t["text"] if k == page else t["dim"], 4)
        hint(b, f, t, W / 2, DOCK_Y - 36, "Swipe for the rest of the gang")
    if editing:
        keyboard_ok(b, f, t, H - 270)
        note(b, f, t, 16, 120, W - 32, "Editing the name in place: tap the pill; it becomes a field with an accent ring and caret, and a visible ✓ button submits. ✓ key submits. Back or a scrim tap cancels. The ring re-runs above the keyboard.", 2)
    if note_: note(b, f, t, 16, 120, W - 32, note_, 2)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")
    return L

def rf_ring(b, f, t, cx, cy, apps, fname, editing=False):
    """The open folder alone (component variant): name pill at the centre, unlabeled icons on the rings."""
    L = rf_layout((W / 2, H / 2 - 80), len(apps))
    dx, dy = cx - L["c"][0], cy - L["c"][1]
    name_pill(b, f, t, cx, cy, fname, editing=editing)
    for i, (ri, th, pt) in enumerate(L["slots"]):
        rf_icon(b, f, t, pt[0] + dx, pt[1] + dy, apps[i])
    return L


def rf_spec(b, x, y):
    f = b.frame("Radial folder spec", x, y, 412, 892, P["paper"])
    b.text(f, "Radial folder (3R)", 24, 26, SUBF, 22, P["navy"], w=364)
    rules = [
        ("Centre", "The collapsed tile's centre, clamped to the screen edges. No copy of the folder sits in the middle: only the name pill. A dock folder's ring stays above the command bar."),
        ("Rings", "Inner ring r 96 (≤ 8 apps), outer r 160 (≤ 13) for 48 dp icons; 128/256 at 64 dp. Slots ≥ 64 dp apart (icon + 16). Reading order: inner ring clockwise from 10:30, then outer."),
        ("1–3 apps", "2 = side by side, 3 = left / top / right. Never a slot over the tile: nothing within icon/2 + 24 dp of its centre."),
        ("Edges", "Safe area = side insets 16, status bar, and the dock band (a dock folder instead stops above the command bar). First slide the centre up to 64 dp (96 from the dock) to keep full circles; if that isn't enough, rings become arcs facing away from the edge. A tether shows when the centre moved ≥ 32 dp."),
        ("Pages", "Page capacity = what fits here. More apps → pages with dots and a swipe; the hint says 'Swipe for the rest of the gang'."),
        ("Open", "Scrim FADE. Apps bloom from the face along their radius on LAUNCH (≈14% overshoot), staggered 24 ms by angle within each ring (cap 8), outer ring after inner. The face ripples (wavy edge)."),
        ("Close", "Reverse on CLOSE back into the folder tile; icons fade + shrink over the last 30%; the folder icon catches them with one SETTLE bounce + CLOCK_TICK. Back, scrim tap, HOME, launch, drag-out and Paused all use the same path."),
        ("Inside", "Icons only, no labels. Tap launches. Drag an app out past the ring to place it on home/dock."),
        ("Name", "Tap the name pill to edit it in place (no Rename button): a field with a caret and a visible ✓ button; the ✓ key submits too. The ring re-runs above the keyboard."),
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


def mini_page(b, f, t, x, y, w, h, kind, home=False, removable=True, lifted=False, dim=False, label=None, first=False, last=False, reorder=False):
    """A page card in the edit strip: a zoomed-out page (≈ 0.4) with its controls.
    label: the code's card label ('Icon grid · N', 'Feed', 'Recordings', '‹kind› (newer Tang)') at the bottom.
    reorder: ◀ ⌂ ▶ row under the card (◀ hidden on the first page, ▶ on the last)."""
    lift = -6 if lifted else 0
    sh = 8 if lifted else 4
    unknown = kind == "unknown"
    chip = label is not None   # Edit pages: name chip top-left, home wears the accent ring (as workspace cards)
    ring = (t["accent"], 2.5) if (chip and home) else (t["text"], 2 if not chip else 1.5)
    b.rect(f, x + lift, y + lift, w, h, t["bg"], 16, stroke=ring[0], sw=ring[1], shadow=(t["accent"], sh, sh), opacity=0.45 if (dim or unknown) else None)
    px_, py_ = x + lift, y + lift
    if chip and kind == "grid":
        # The page's real grid over the workspace wallpaper, dock at the foot.
        b.rect(f, px_ + 2, py_ + 2, w - 4, h - 4, t["accent2"], 14, opacity=0.25)
        n = 12 if home else 7
        for i in range(n):
            b.rect(f, px_ + 10 + (i % 4) * ((w - 20) / 4), py_ + 48 + (i // 4) * 22, 12, 12, t["accent2"] if i % 2 else t["accent"], 4)
        for i in range(4):
            b.rect(f, px_ + 10 + i * ((w - 20) / 4), py_ + h - 26, 12, 12, t["accent"], 4)
    elif chip and kind == "radar":
        for k in range(1, 6): b.rect(f, px_, py_ + h * k / 6, w, 1, t["dim"], opacity=0.35)
        for k in range(1, 4): b.rect(f, px_ + w * k / 4, py_, 1, h, t["dim"], opacity=0.35)
        b.ell(f, px_ + w * 0.4, py_ + h * 0.5, w * 0.35, "#3FAE5A", opacity=0.55)
        b.ell(f, px_ + w * 0.46, py_ + h * 0.5, w * 0.2, "#E6C03A", opacity=0.65)
        b.ell(f, px_ + w * 0.45, py_ + h * 0.52, w * 0.09, "#D8453B", opacity=0.75)
        b.ell(f, px_ + w * 0.5, py_ + h * 0.52, 4, t["accent"], stroke=t["bg"], sw=1)
        b.rect(f, px_ + 6, py_ + h - 26, w - 12, 18, t["bg"], 9, stroke=t["dim"], sw=1)
        b.rect(f, px_ + 22, py_ + h - 18, w - 36, 3, t["dim"], 2); b.rect(f, px_ + 22, py_ + h - 18, 24, 3, t["accent"], 2)
    elif kind == "grid":
        for i in range(8 if home else 4):
            cx = px_ + 14 + (i % 4) * ((w - 28) / 3); cy = py_ + h - (78 if label else 56) + (i // 4) * 22
            b.ell(f, cx, cy, 7, t["accent2"] if i % 2 else t["accent"])
        if home: b.text(f, "Tang", px_ + 10, py_ + 18, DISP, 18, t["text"])
    elif kind == "feed":
        if not label: b.text(f, "Feed", px_ + 10, py_ + 12, DISP, 16, t["text"])
        o = -28 if label else 0
        b.rect(f, px_ + 8, py_ + 40 + o, w - 16, 48, t["accent"], 8)
        for i in range(4): b.rect(f, px_ + 8, py_ + 96 + o + i * 20, (w - 16) * (0.9 - 0.15 * (i % 2)), 12, t["muted"], 6)
    elif unknown:
        ICONS["info"](b, f, px_ + w / 2 - 12, py_ + h / 2 - 30, t["dim"])
    else:
        if not label: b.text(f, "Recordings", px_ + 10, py_ + 14, DISP, 11, t["text"])
        o = -28 if label else 0
        for i in range(5):
            b.ell(f, px_ + 18, py_ + 48 + o + i * 28, 7, t["accent"]); b.rect(f, px_ + 30, py_ + 43 + o + i * 28, w - 42, 10, t["muted"], 5)
    if label:
        cwid = min(w - 52, 12 + len(label) * 6.2)
        b.rect(f, px_ + 8, py_ + 8, cwid, 28, t["surface"], 8)
        b.text(f, label, px_ + 14, py_ + 15, BODY, 10.5, t["dim"] if unknown else t["text"], w=cwid - 10)
    # controls: remove (top-right), home mark (bottom-centre)
    if chip:
        # ⋮ overflow (Set as home page, Remove), as on workspace cards; home gets a "Home" tag.
        b.ell(f, px_ + w - 22, py_ + 22, 14, t["surface"])
        for d in (-5, 0, 5): b.ell(f, px_ + w - 22, py_ + 22 + d, 1.6, t["text"])
        if home:
            b.rect(f, px_ + 12, py_ + 40, 44, 20, t["surface"], 10)
            b.text(f, "Home", px_ + 20, py_ + 44, BODY, 10, t["text"])
        return
    if removable:
        b.ell(f, px_ + w - 6, py_ + 6, 13, t["surface"], stroke=t["text"], sw=1.5)
        b.path(f, [(px_ + w - 11, py_ + 1), (px_ + w - 1, py_ + 11)], t["text"], 2); b.path(f, [(px_ + w - 1, py_ + 1), (px_ + w - 11, py_ + 11)], t["text"], 2)
    hx, hy = px_ + w / 2, py_ + h + 22
    b.ell(f, hx, hy, 16, t["text"] if home else t["surface"], stroke=t["text"], sw=1.5)
    c_ = t["bg"] if home else t["text"]
    b.path(f, [(hx - 7, hy), (hx, hy - 7), (hx + 7, hy)], c_, 2); b.rect(f, hx - 5, hy, 10, 7, "none", 1, stroke=c_, sw=1.8)
    if reorder:
        for side, show in ((-1, not first), (1, not last)):
            if not show: continue
            ax_ = px_ + w / 2 + side * 38
            b.ell(f, ax_, hy, 14, t["muted"])
            b.path(f, [(ax_ - 3 * side, hy - 5), (ax_ + 3 * side, hy), (ax_ - 3 * side, hy + 5)], t["text"], 2)


def pages_edit(b, name, x, y, drag=False, picker=False, unknown=False, single=False, sheet_p=None):
    t = THEMES[name] if name in THEMES else THEMES[name]
    f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.82)
    b.text(f, "Edit pages", 24, 112, SUBF, 24, t["text"])
    sub_ = "Work · 1 page · it's the home page, so it stays" if single else "Work · 5 pages · home hangs on page 2"
    tt(b, f, sub_, 24, 146, W - 48, BODY, 12, t["dim"])
    # Overview grid: 3 columns × 2 rows, so a workspace's pages and the + card all fit.
    cols_, gap = 3, 16
    cw = (W - 48 - gap * (cols_ - 1)) / cols_; ch = 196
    kinds = [("feed", False), ("grid", True), ("grid", False), ("rec", False), ("radar", False)]
    if drag: kinds = [kinds[0], kinds[2], kinds[1], kinds[3]]   # page 3 dragged in front of page 2
    if unknown: kinds = [kinds[0], kinds[1], ("unknown", False), kinds[3]]
    if single: kinds = [("grid", True)]
    labels = {"feed": "Feed", "rec": "Recordings", "radar": "Radar", "unknown": "clock (newer Tang)"}
    def slot(i): return 24 + (i % cols_) * (cw + gap), 176 + (i // cols_) * (ch + 56)
    for i, (kd, home) in enumerate(kinds):
        cx, cy = slot(i)
        if drag and i == 1: b.rect(f, cx - 4, cy - 4, cw + 8, ch + 8, "none", 18, stroke=t["accent"], sw=2)   # drop slot
        lab = labels.get(kd) or "Icon grid"
        mini_page(b, f, t, cx, cy, cw, ch, kd, home=home, removable=not (kd == "grid" and home), lifted=(drag and i == 1), dim=picker,
                  label=lab, first=i == 0, last=i == len(kinds) - 1, reorder=True)
    ax, ay = slot(len(kinds))
    b.rect(f, ax, ay, cw, ch, "none", 16, stroke=t["dim"], sw=2)
    ibtn(b, f, t, ax + cw / 2, ay + ch / 2, "plus", label="Add page", col=t["dim"])   # + tile, no caption; a11y "Add page"
    if not single:
        b.text(f, "Drag a card to shuffle · ⋮ for Set as home page and Remove (its apps hang back in the drawer)", 24, 176 + 2 * (196 + 56) - 8, BODY, 11, t["dim"], w=W - 48)
    b.ell(f, W / 2, H - 62, 26, t["text"], shadow=(t["accent"], 3, 3)); ibtn(b, f, t, W / 2, H - 62, "check", label="Done", col=t["bg"])   # ✓ round button, a11y "Done"
    if picker:
        p_ = 1.0 if sheet_p is None else sheet_p
        sh_h = 380
        sy = H - sh_h * p_
        b.rect(f, 0, 0, W, H, t["text"], opacity=round(0.32 * p_, 2), name="scrim")
        b.rect(f, 0, sy, W, sh_h + 30, t["surface"], 28, stroke=t["text"], sw=2)
        b.rect(f, W / 2 - 18, sy + 8, 36, 4, t["dim"], 2)
        b.text(f, "Brang in a page", 24, sy + 28, SUBF, 24, t["text"])
        rows = [("grid", "Icon grid", "A blank grid. Drop apps, folders and widgets on that thang.", True),
                ("feed", "Feed", "Already hangin' in this set: one Feed per workspace.", False),
                ("rec", "Recordings", "Can't yet: no calls on tape. Turn on call recording in Phone → Settings.", False)]
        for i, (kd, ttl, sub, ok) in enumerate(rows):
            ry = sy + 76 + i * 92
            b.rect(f, 16, ry, W - 32, 80, t["bg"], 16, stroke=t["text"] if ok else t["dim"], sw=1.5, opacity=None if ok else 0.55)
            if kd == "grid":       # 2x2 icon-grid glyph (a lone pill reads as a dash)
                for gi in range(4): b.rect(f, 36 + (gi % 2) * 7, ry + 33 + (gi // 2) * 7, 5, 5, t["text"], 1.5)
            else: page_dot(b, f, t, 40, ry + 40, kd, True)
            b.text(f, ttl, 76, ry + 14, SUBF, 18, t["text"] if ok else t["dim"])
            b.text(f, sub, 76, ry + 40, BODY, 11, t["dim"], w=W - 32 - 76 - 12)
    tag = "Edit pages" + (" · drag" if drag else "") + (" · add sheet, Feed and Recordings off" if picker and sheet_p is None else "") \
        + (f" · add sheet {int((sheet_p or 0) * 100)} %" if sheet_p is not None else "") + (" · page from a newer Tang" if unknown else "") + (" · single page, no ✕" if single else "")
    if unknown: note(b, f, t, 0, 0, W, "A page kind this build doesn't know ('clock (newer Tang)', e.g. after restoring a backup from a newer Tang) stays in its slot at 45 %, info glyph, never deleted; it can still be moved or ditched.")
    if single: note(b, f, t, 0, 0, W, "Single page: it is the home page, so it has no ✕ and no ◀ ▶; only + adds. A workspace never has zero pages.")
    if picker and sheet_p is None: note(b, f, t, 0, 0, W, "Kinds that can't be added stay listed at 55 % with the reason, not hidden. One Feed per workspace (proposed copy: 'Already hangin' in this set').")
    theme_tag(b, f, t, f"{name} · {tag}")
    return f


def pages_sheet_motion(b, x, y):
    t = THEMES["Tang Light"]
    FW = 24 + 4 * 112 + 3 * 12 + 24
    f = b.frame("Edit pages · add sheet motion", x, y, FW, 520, "#FBF6EE", clip=True)
    b.text(f, "BRANG IN A PAGE · ENTER / EXIT", 24, 32, BODY, 10, t["dim"])
    b.text(f, "Sheet rises, scrim fades", 24, 48, SUBF, 24, t["text"])
    cw, ch = 112, 220
    for k, p in enumerate((0.0, 0.4, 0.8, 1.0)):
        cx = 24 + k * (cw + 12); cy = 104
        c = b.frame(f"p {int(p * 100)} %", cx, cy, cw, ch, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
        for i in range(3): b.rect(c, 8 + i * 34, 30, 30, 50, t["surface"], 6, stroke=t["text"], sw=1)
        b.rect(c, 0, 0, cw, ch, t["text"], opacity=round(0.32 * p, 2))
        sy = ch - 96 * p
        b.rect(c, 0, sy, cw, 110, t["surface"], 12, stroke=t["text"], sw=1)
        b.rect(c, 8, sy + 14, 60, 8, t["text"], 3)
        for i in range(3): b.rect(c, 8, sy + 32 + i * 20, 96, 14, t["bg"], 4, opacity=1 if i == 0 else 0.55)
        b.rect(c, 0, 0, cw, ch, "none", 12, stroke=t["text"], sw=1.5)
        b.text(f, f"{int(p * 100)} %", cx, cy + ch + 8, BODY, 10, t["dim"], w=cw, align="center")
    s_ = ("Enter: fx.sheet, the sheet rises from below its height to rest while the scrim goes 0 → 32 % (one spring, ~280 ms). Exit: the same frames right to left, "
          "on tap outside, back, or after a pick (the new card then grows into its slot, FLIP). Disabled rows fade in with the sheet; nothing pops.")
    b.text(f, s_, 24, 104 + ch + 40, BODY, 11, t["text"], w=FW - 48)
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
    mini_page(b, f, t, cx, cy, cw, ch, "grid", home=False, removable=False, label="Icon grid · 7")
    b.rect(f, cx - 4, cy - 4, cw + 8, ch + 8, "none", 18, stroke=t["danger"], sw=2)
    if sheet_instance(b, f, "Danger confirm", "Remove page", "Default", scrim=0):
        theme_tag(b, f, t, f"{name} · pages · remove (confirm)"); return
    sh_h = 272; sy = H - sh_h
    b.rect(f, 0, sy, W, sh_h + 32, t["surface"], 24, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    b.rect(f, W / 2 - 16, sy + 8, 32, 4, t["dim"], 2)                              # grab handle
    b.text(f, "Ditch this page?", 24, sy + 32, SUBF, 24, t["text"])
    b.text(f, "6 apps and 1 folder hang back in the drawer. The clock widget gets the boot.", 24, sy + 72, BODY, 12, t["text"], w=W - 48)
    b.text(f, "Work · page 3 of 4", 24, sy + 120, BODY, 10, t["dim"])
    bw = (W - 48 - 16) / 2
    b.rect(f, 24, sy + 160, bw, 48, t["muted"], 24)
    b.text(f, "Cancel", 24, sy + 173, SUBF, 16, t["text"], w=bw, align="center")
    # Theme::danger (Theme `danger` variable): palette red stepped to AA 4.5:1 on bg and surface; bg label.
    danger = t["danger"]
    b.rect(f, 24 + bw + 16, sy + 160, bw, 48, danger, 24, shadow=(t["text"], 2, 2))
    b.text(f, "Remove", 24 + bw + 16, sy + 173, SUBF, 16, t["bg"], w=bw, align="center")
    theme_tag(b, f, t, f"{name} · pages · remove (confirm)")


def pages_spec(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Home pages · spec", x, y, W, H, "#FBF6EE", clip=True)
    lines = [
        ("PAGE SETS", "Each workspace is an ordered set of pages, swiped sideways like Pixel. Workspaces never swipe: they switch through the workspace bar. A new workspace starts as Feed | Grid and lands on the grid; migrated layouts keep one grid page."),
        ("KINDS", "Icon grid (any number, own cells and widgets). Feed and Recordings: special pre-made pages, any slot, any number of times, any workspace. Unavailable ones (Recordings before any are found, Feed before Phase 7) are skipped, not removed."),
        ("DOTS", "Above the dock, one per page. Grid: 6 dp dot, current = 16 dp pill. Feed / Recordings: glyph dot, current = 2 dp underline. On special pages the dots float at the bottom on a surface capsule (no dock or pill there)."),
        ("SPECIAL PAGES", "Full height to the dots; no dock or command bar. Recordings hosted as a page has an H1 title, no back chevron; its ⋮ menu and select bar stay. Opened from search it is still full screen with a chevron."),
        ("EDIT", "Home edit mode only (long-press empty home → Edit pages). Edits the workspace on screen (no workspace bar: switch workspaces on home first). Cards: drag to reorder (lifts 6 dp, accent drop slot), ✕ removes (apps go to the drawer; the home grid page can't be removed), ⌂ sets the home page. Trailing + opens Add a page."),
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
    b.text(f, "Drag to shuffle · More for options", 24, 94, BODY, 11.5, t["dim"])
    ox = (W - 2 * WS_CW - 12) / 2
    for k, (nm_, dflt) in enumerate((("Home", True), ("Work", False), ("Play", False))):
        ws_mock(b, f, t, ox + (k % 2) * (WS_CW + 12), 130 + (k // 2) * (WS_CH + 14), nm_, default=dflt)
    ws_fab(b, f, t)
    note(b, f, t, 16, 470, W - 32, "Each workspace is its own home (grid + dock + look), shown as a phone-shaped miniature. ⋮ holds every action; + is the FAB. Home press returns to the default workspace. `>ws 2` switches from search.", 5)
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
    b.text(f, "Import a desktop theme (colors.toml)…", 24, H - 92, BODY, 12.5, t["text"], w=W - 48, align="center")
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
        ("Edit", "Long-press empty home → Edit workspaces: reorder by drag (or Move up / Move down in ⋮, for screen readers), rename, set default, delete (apps return to the drawer), add."),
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
    "light": (1, dict(bg="#DBF5F5", surface="#E8F3DA", text="#1D1C13", dim="#6E6D5E", accent="#756B22", accent2="#8C6640", muted="#A5B098", hl="#786C3E", danger="#B60413")),
    "dark": (3, dict(bg="#161D17", surface="#2A3329", text="#EFF2EB", dim="#969A93", accent="#A2DB9F", accent2="#D6B596", muted="#404A3F", hl="#D5C99B", danger="#FF655A")),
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
    t = THEMES["Tang Dark"]; f = wallpaper(b, "Tang Dark", x, y)
    wordmark(b, f, t, 24, 70)
    bottom = lowdown(b, f, t, 196, GL_FULL, weather="14°")
    bundle_home(b, f, t, HOME8, "letter"); dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55, name="scrim")
    lowdown(b, f, t, 196, GL_FULL, weather="14°")
    b.rect(f, 14, 186, W - 28, bottom - 186 + 10, "none", 16, stroke=t["accent"], sw=2)
    PX, PW = 24, 230; PY = bottom + 18
    rows = [("Settings", g_cal), ("Weather…", g_cloud), ("Calendars…", g_cal), ("Remove", None)]
    PH = 8 + 22 + len(rows) * 36 + 8
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.path(f, [(PX + 28, PY + 2), (PX + 36, PY - 7), (PX + 44, PY + 2)], t["text"], 2, fill=t["surface"])
    tt(b, f, "The Lowdown", PX + 14, PY + 10, PW - 28, BODY, 10, t["dim"])
    for i, (lab, g) in enumerate(rows):
        yy = PY + 30 + i * 36
        if g: g(b, f, PX + 14, yy + 7, t["text"], k=0.85)
        else: ICONS["trash"](b, f, PX + 12, yy + 6, t["danger"])
        tt(b, f, lab, PX + 44, yy + 9, PW - 58, SUBF, 15, t["danger"] if lab == "Remove" else t["text"])
    haptic(b, f, t, 16, PY + PH + 16, "LONG_PRESS")
    gbar(b, f, t); theme_tag(b, f, t, "Topo · long-press lowdown")


def p6_edit_menu(b, x, y, overflow=False):
    """Home menu (ui.rs home_menu_view): WORKSPACES header with an edit icon
    button (opens Edit workspaces), the workspace pill tab under it when there
    are several, then literal rows. `overflow`: more workspaces than fit, so
    the pill tab scrolls sideways (never wraps, never truncates)."""
    t = THEMES["Tang Light"]; f = wallpaper(b, "Tang Light", x, y)
    wordmark(b, f, t, 24, 70)
    bundle_home(b, f, t, HOME8, "letter"); dock_n(b, f, t, 5); pill(b, f, t, SEARCH_Y4)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.ell(f, 300, 300, 20, t["text"], opacity=0.25)
    PX, PW, PY = 100, 260, 310
    rows = ["Edit pages", "Add a Feed page", "Widgets", "Look & theme", "Settings"]
    PH = 8 + 48 + 48 + len(rows) * 40 + 8
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    # Header: label + edit icon button (48 dp hit), a11y "Edit workspaces".
    b.text(f, "WORKSPACES", PX + 16, PY + 24, BODY, 10, t["dim"])
    GLYPHS["pencil"](b, f, PX + PW - 36, PY + 16, t["text"])
    # Pill tab: muted track, current on the inverted pill.
    TX, TW, TY, TH = PX + 12, PW - 24, PY + 62, 36
    names = ("Home", "Work", "Night", "Weekend", "Travel", "Studio") if overflow else ("Home", "Work", "Night")
    b.rect(f, TX, TY, TW, TH, t["muted"], TH / 2, name="pill tab track")
    ws = [len(nm) * 7.6 + 24 for nm in names]
    spare = max(0.0, (TW - 4 - sum(ws)) / len(ws))
    sx = TX + 2 - (64 if overflow else 0)            # overflow: scrolled a little
    for k, (nm, w0) in enumerate(zip(names, ws)):
        w1 = w0 + spare
        if sx + w1 > TX and sx < TX + TW:
            vis_l, vis_r = max(sx, TX + 2), min(sx + w1, TX + TW - 2)
            if k == (2 if overflow else 0):
                b.rect(f, vis_l, TY + 2, vis_r - vis_l, TH - 4, t["text"], (TH - 4) / 2, name="pill")
            if sx >= TX and sx + w1 <= TX + TW:
                b.text(f, nm, sx, TY + 11, BODY, 12, t["bg"] if k == (2 if overflow else 0) else t["text"], w=w1, align="center")
            else:
                # Clipped segment under an edge fade.
                b.text(f, nm, max(sx, TX), TY + 11, BODY, 12, t["dim"], w=vis_r - vis_l, align="center")
        sx += w1
    if overflow:
        b.rect(f, TX, TY, 24, TH, t["muted"], TH / 2, opacity=0.8, name="fade left")
        b.rect(f, TX + TW - 24, TY, 24, TH, t["muted"], TH / 2, opacity=0.8, name="fade right")
    for i, lab in enumerate(rows):
        yy = PY + 104 + i * 40
        tt(b, f, lab, PX + 16, yy + 10, PW - 32, SUBF, 15, t["text"])
    if overflow:
        hint(b, f, t, W / 2, 250, "More workspaces than fit: swipe the tabs")
        theme_tag(b, f, t, "home menu · pill tab scrolls")
    else:
        hint(b, f, t, W / 2, 250, "Long-press empty home space")
        theme_tag(b, f, t, "home menu")
    gbar(b, f, t)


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
    # History (clock; fills while History shows), Sort, then ⋮ (Refresh feed, Feed settings); Add is the FAB.
    # History is a header button, never a tag chip.
    hx_ = W - 124
    b.ell(f, hx_, y + 22, 16, t["surface"], stroke=t["text"], sw=1.5)
    b.ell(f, hx_, y + 22, 7.5, "none", stroke=t["text"], sw=1.8)
    b.path(f, [(hx_, y + 17.5), (hx_, y + 22), (hx_ + 3, y + 24)], t["text"], 1.8)
    sx_ = W - 76   # sort / algorithm button (48 dp hits, 48 dp stride)
    b.ell(f, sx_, y + 22, 16, t["surface"], stroke=t["text"], sw=1.5)
    for k_, wl in enumerate((14, 10, 6)): b.path(f, [(sx_ - 7, y + 16 + k_ * 6), (sx_ - 7 + wl, y + 16 + k_ * 6)], t["text"], 1.8)
    mx = W - 28    # ⋮ More feed options
    b.ell(f, mx, y + 22, 16, t["surface"], stroke=t["text"], sw=1.5)
    kebab(b, f, t, mx, y + 22)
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
    # FAB · Standard: Add feed, bottom-right over the list (it blocks the card under it).
    fx_, fy_ = W - 16 - 56, H - 48 - 16 - 56
    b.rect(f, fx_, fy_, 56, 56, t["accent"], icon_r(t, 56), name="FAB · Add feed")
    b.path(f, [(fx_ + 28, fy_ + 18), (fx_ + 28, fy_ + 38)], t["bg"], 2.4); b.path(f, [(fx_ + 18, fy_ + 28), (fx_ + 38, fy_ + 28)], t["bg"], 2.4)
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


def p7_header_menu(b, x, y):
    """Feed header ⋮ → context menu card: Refresh feed, Feed settings (literal rows)."""
    t, f = feed_frame(b, "Stone Light", x, y, "header ⋮ menu", draw_tag=True)
    b.ell(f, W - 28, 48 + 22, 20, t["muted"], opacity=0.8); kebab(b, f, t, W - 28, 48 + 22)
    ws_menu(b, f, t, W - 16 - 220, 48 + 48, [("Refresh feed", "ok"), ("Feed settings", "ok")], w=220)
    note(b, f, t, 0, 0, W, "⋮ (a11y 'More feed options') opens a context card under the button, not an accordion: Refresh feed, Feed settings. It rises 4 dp and fades; a tap outside closes it. Settings live behind ⋮ (user decision); Add is the FAB.")
    return f


def p7_longpress(b, x, y):
    t, f = feed_frame(b, "Steel Dark", x, y, "long-press item", draw_tag=True, pressed=2)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5, name="scrim")
    # re-draw the pressed card above the scrim
    ay = 48 + 118 + 8 + 286 + 14 + 128 + 12
    compact_card(b, f, t, 16, ay, W - 32, ARTICLES[2], 8, pressed=True)
    # feed_view.rs:1651 feed_item_menu: full-width card under the header (not anchored), literal rows, Mute in danger.
    rows = ["Mark as read", "Open in browser", "Share link", "Why this is in your feed", "Show similar articles", "Edit tags",
            "Hide this and show fewer like it", "Mute The Verge (hide all its articles)"]
    PX, PW, PY = 16, W - 32, 96; PH = 8 + 22 + len(rows) * 44 + 8
    b.rect(f, PX, PY, PW, PH, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    tt(b, f, "ARTICLE · THEVERGE.COM", PX + 16, PY + 10, PW - 32, BODY, 10, t["dim"])
    for i, lab in enumerate(rows):
        yy = PY + 30 + i * 44
        tt(b, f, lab, PX + 16, yy + 12, PW - 32, SUBF, 15, t["danger"] if lab.startswith("Mute") else t["text"])
    haptic(b, f, t, 16, ay + 110, "LONG_PRESS")


def p7_reader(b, x, y):
    t = THEMES["Stone Light"]
    f = b.frame("Feed · reader", x, y, W, H, t["bg"], clip=True)
    b.path(f, [(30, 62), (20, 72), (30, 82)], t["text"], 2.2)
    b.text(f, "Ars Technica", 46, 62, BODY, 12.5, t["dim"])
    ibtn(b, f, t, W - 40, 71, "open", kind="round", label="Open in Vanadium")   # ↗, a11y "Open in Vanadium"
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
    b.text(f, "+  Add a list from Git…", 16, yy + 16, SUBF, 15, t["text"], w=W - 32, align="center")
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
    btn(b, f, t, 16, H - 84, W - 32, "Import 3 · tag Tech")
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
    t, f = feed_frame(b, "Tang Light", x, y, "algorithm picker")
    sheet(b, f, t, 112, "Sort the gang", "Everythang gets scored on this phone. Nothang about your reading leaves it.")
    # Rows as feed_view.rs feed_sheet_sort: builtins, then rules files, then scripts, then the three add rows.
    algs = [("Latest", "Newest first, nothing else", False, False), ("Unread first", "Fresh stuff up, read stuff sinks", False, False),
            ("Balanced", "Takes turns so loud sites can't bury quiet ones", False, False), ("For you", "Read time + your tags, fading with age", True, True),
            ("Digest", "Top 5 per tag, twice a day", False, False), ("Rules 1", "Your rules file", False, True), ("focus", "Your Rhai script", False, True),
            ("+ New rules file", "Start from For you", False, False), ("+ New script", "Rhai \u00b7 fn score(a, me) \u00b7 your code, your rang", False, False),
            ("Import\u2026", "A rules .toml or script .rhai file", False, False)]
    yy = 218
    for nm, d, sel, edit in algs:
        if sel: b.rect(f, 2, yy, W - 4, 56, t["muted"])
        b.text(f, nm, 20, yy + 8, SUBF, 15, t["accent"] if sel else t["text"])
        tt(b, f, d, 20, yy + 32, W - 20 - (96 if edit else 20), BODY, 11, t["dim"])
        if edit:
            # Edit is a common action: pencil icon button (48 dp hit), a11y "Edit".
            GLYPHS["pencil"](b, f, W - 20 - 36, yy + 16, t["text"])
        yy += 60
    note(b, f, t, 16, H - 70, W - 32, "Tap a row: picks it, re-ranks, closes. The pencil (For you, rules files, scripts only) opens Weights / rules / script editor.", lines=2)
    theme_tag(b, f, t, "feed \u00b7 algorithm picker")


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
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Show less like this", primary=False)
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
    b.text(f, "Suggestions come from the article text (YAKE / TF-IDF over your library), never a server. ✓ keeps one as your tag, ✕ drops it.", 24, yy + 50, BODY, 10.5, t["dim"], w=W - 48)
    ry = yy + 104
    b.rect(f, 24, ry, W - 48, 1, t["dim"], opacity=0.3)
    tt(b, f, "Your tags", 24, ry + 12, W - 100, SUBF, 16, t["text"]); b.text(f, "Weights −3 … +3", 24, ry + 36, BODY, 12, t["dim"])
    b.path(f, [(W - 36, ry + 22), (W - 29, ry + 30), (W - 36, ry + 38)], t["text"], 2)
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
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Test rules", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Save rules")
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
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Test on feed", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Use script")
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "feed · script (Rhai)")


def alg_embed(b, x, y):
    t, f = feed_frame(b, "Steel Dark", x, y, "smart topics opt-in")
    sheet(b, f, t, 180, "Smart topics", "Groups your library by meanin', not just tags. Bang!")
    st_info_rows(b, f, t, 262)
    btn(b, f, t, 16, H - 84, (W - 44) / 2, "Not now", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Download 23 MB")
    theme_tag(b, f, t, "feed · smart topics opt-in")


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


def g_undo(b, f, cx, cy, size, c, sw=2):
    """Undo: a counter-clockwise arrow (open hook over the top, arrowhead at its left end, pointing down).
    Stroke 2 like back / close; drawn in a 24 grid scaled to `size`."""
    import math as _m
    h = size / 2; ox, oy, r = cx + h * .1, cy + h * .15, h * .58
    pts = [(ox + r * _m.cos(_m.radians(a)), oy + r * _m.sin(_m.radians(a))) for a in range(70, -181, -10)]
    b.path(f, pts, c, sw)
    ex, ey = pts[-1]
    b.path(f, [(ex - h * .32, ey - h * .05), (ex, ey + h * .3), (ex + h * .32, ey - h * .05)], c, sw)


def undo_btn(b, f, t, cx, cy, pressed=False):
    """Snackbar Undo (Form components · Icon button, Kind=Accent): undo glyph 24 in accent, 48 hit;
    pressed fills an accent 18 % tint circle (r 20). a11y label: "Undo"."""
    if pressed: b.ell(f, cx, cy, 20, t["accent"], opacity=0.18)
    g_undo(b, f, cx, cy, 24, t["accent"])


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
        # speed is a text chip (its value is the label; tap cycles 1× → 1.5× → 2×); Share / Open in / Note / Delete are 48 dp icon buttons (a11y = the literal action)
        b.rect(f, x + 14, y + h - 46, 56, 32, t["bg"], 16, stroke=t["text"], sw=1.2, name="speed chip · Playback speed")
        b.text(f, "1.5×", x + 14, y + h - 39, BODY, 12, t["text"], w=56, align="center")
        for i, (g_, lab_) in enumerate((("share", "Share recording"), ("open", "Open in another app"), ("pencil", "Edit note"), ("trash", "Delete recording"))):
            ibtn(b, f, t, x + w - 38 - (3 - i) * 52, y + h - 30, g_, kind="danger" if g_ == "trash" else "plain", label=lab_)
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
    ibtn(b, f, t, W / 2 - 40, H - 54, "share", kind="tonal", label="Share selected")
    ibtn(b, f, t, W / 2 + 40, H - 54, "trash", kind="danger", label="Delete selected")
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
    t, f = rec_frame(b, "Tang Dark", x, y, "access")
    b.text(f, "Call recordings", 24, 70, SUBF, 24, t["text"])
    b.text(f, "The Phone app stashes recordings in Recordings/CallRecordings. Tang shows 'em, plays 'em and tidies 'em up.", 24, 108, BODY, 12, t["dim"], w=W - 48)
    opts = [("Allow all audio", "Recommended. Read-only access to audio files (music too). Tang only looks in the call recordings folder and never uploads a thang.", True),
            ("Grant one folder only", "Least access, where the system allows it. GrapheneOS / Android 11+ refuse Recordings/CallRecordings in the picker (\u201cCan't use this folder\u201d); this works only for a vendor app's own folder.", False)]
    yy = 186
    for nm, d, rec in opts:
        b.rect(f, 16, yy, W - 32, 112 if rec else 128, t["surface"], 18, stroke=t["accent"] if rec else t["text"], sw=2 if rec else 1.2, shadow=(t["accent"], 3, 3) if rec else None)
        b.ell(f, 40, yy + 30, 9, t["accent"] if rec else "none", stroke=t["text"], sw=1.5)
        b.text(f, nm, 62, yy + 18, SUBF, 16, t["text"]); b.text(f, d, 62, yy + 44, BODY, 11, t["dim"], w=W - 32 - 62 - 16)
        yy += (112 if rec else 128) + 12
    b.text(f, "EXTRA TWANG", 24, yy + 6, BODY, 10, t["dim"], ls=2); yy += 26
    for nm, d, on in (("Show contact names", "Contacts permission · names instead of numbers", True), ("Show call direction", "Call log permission · matched by time and number", False)):
        b.text(f, nm, 24, yy, SUBF, 15, t["text"]); b.text(f, d, 24, yy + 22, BODY, 10.5, t["dim"], w=W - 110)
        toggle(b, f, t, W - 24 - 36, yy + 4, on); yy += 58
    b.rect(f, 16, yy + 6, W - 32, 66, t["muted"], 16)
    b.text(f, "Recording laws differ by place. GrapheneOS leaves tellin' the other party to you.", 30, yy + 18, BODY, 11, t["text"], w=W - 60)
    btn(b, f, t, 16, H - 84, W - 32, "Allow all audio…")
    theme_tag(b, f, t, "recordings · access")


def cr_cleanup(b, x, y):
    t, f = rec_frame(b, "Tang Light", x, y, "storage")
    rec_header(b, f, t, "Storage & cleanup", "412 MB in 143 recordings")
    segs = [("Contacts", 0.46, t["accent"]), ("Strangers", 0.31, t["danger"]), ("Older than 90 days", 0.23, t["dim"])]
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
        ("Access", "Recommended: READ_MEDIA_AUDIO (“Allow all audio”, read-only; Tang only reads the call recordings folder). Alternative: a folder grant (ACTION_OPEN_DOCUMENT_TREE), which GrapheneOS / Android 11+ refuse for Recordings/CallRecordings, so it only works for vendor folders. Status line once granted; toggles show Pending while a permission dialog is up. Ignore rows still IS_PENDING (call in progress)."),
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
            "Weather on", "Tang is your default home", "2 hidden apps"]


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
    for i, s_ in enumerate(st_summaries(t['theme'], "original" if t["theme"] == "Tang" else icons)): st_cat_row(b, f, t, i, 224 + i * 72, s_)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · top level · {name}")
    note(b, f, t, 0, 0, W, "One row per category (tang_settings::Section::ALL order), 72 dp: accent glyph on a muted disc, title, one-line summary from tang_settings::summary over current values. Tap opens the subpage.")
    note(b, f, t, 0, 0, W, "Solid surface background (no wallpaper); all colours from the active theme.")
    return f


def st_top_scrolled(b, name, x, y):
    t, f = st_frame(b, "Top level scrolled", name, x, y)
    sums = st_summaries(t['theme'], "original")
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
    tl_ = 1 + len(title) // 34
    h = 44 + 16 * lines + 22 * (tl_ - 1)
    if hl:
        b.rect(f, 8, y, W - 16, h, t["accent"], 16, opacity=0.28, name="jump highlight")
        b.rect(f, 8, y, W - 16, h, "none", 16, stroke=t["accent"], sw=2, name="jump highlight ring")
    if tl_ > 1: b.text(f, title, 24, y + 12, SUBF, 16, t["text"], w=W - 108)
    else: tt(b, f, title, 24, y + 12, W - 108, SUBF, 16, t["text"])
    b.text(f, desc, 24, y + 36 + 22 * (tl_ - 1), BODY, 12, t["dim"], w=W - 108)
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
    yy = st_subhead(b, f, t, 88, "APP DRAWER")
    yy = st_switch_row(b, f, t, yy, "App labels in drawer and folders", "Show app names in the drawer and in folders", True)
    yy = st_switch_row(b, f, t, yy, "A–Z rail in drawer", "Letter scrubber along the drawer's edge", True)
    yy = st_subhead(b, f, t, yy + 8, "COMMAND BAR")
    yy = st_switch_row(b, f, t, yy, "Contacts in the command bar", "Command bar results include your contacts", True)
    yy = st_switch_row(b, f, t, yy, "Web suggestions in the command bar (DuckDuckGo)", "Sends what you type in the command bar to DuckDuckGo", False)
    yy = st_switch_row(b, f, t, yy, "Search-first", "Home opens the command bar with the keyboard and frequent apps; dock hides", False)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · Drawer & search · {name}")
    note(b, f, t, 0, 0, W, "Two kinds of rows, so the page gets small accent subheaders: APP DRAWER / COMMAND BAR (settings_subheader). Every row is a switch with a one-line description in text_dim; long titles and descriptions wrap (no ellipsis) so font scale 2.0 never clips.")
    return f


def st_look(b, name, x, y, shape=None):
    """Look & theme (ui.rs:7129): five rows in code order; Theme, Icon style and Icon shape open their sheets."""
    t, f = st_frame(b, "Look & theme" + (f" · {shape}" if shape else ""), name, x, y)
    st_look_rows(b, f, t, shape)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · Look & theme · {name}" + (f" with {shape}" if shape else ""))
    if shape:
        note(b, f, t, 0, 0, W, f"After picking {shape} in the Icon shape picker: only that row's value changes; the theme row still names the theme. Icon shape is its own setting; the theme only set the default.")
    note(b, f, t, 0, 0, W, "Rows as built: Theme (value = theme name, › opens the Themes sheet over home), Dark mode (switch), Icon style (value Original / Tinted / Icon pack, › opens the Icon style sheet), Wallpaper (› opens the system wallpaper picker; Tang draws no backdrop), Icon shape (value = shape, › opens the shape picker card).")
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
    t = THEMES["Tang Light"]
    f = b.frame("Settings · motion · shared axis X", x, y, W, H, t["bg"], clip=True)
    theme_tag(b, f, t, "Settings · motion · shared axis X")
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


# ---- G6 Settings subpages (Gestures, Dock, System, Hidden apps, Workspaces, Lowdown) + G7 Import diff in context ----
def st_value_row(b, f, t, y, title, desc, value, accent=False, hl=False):
    """Row with a trailing text value + chevron ('Allow ›', '✓ Default', 'Set…')."""
    h = 60 + 16 * (len(desc) // 40)
    if hl: b.rect(f, 8, y, W - 16, h, t["accent"], 16, opacity=0.18, name="jump highlight")
    tt(b, f, title, 24, y + 12, W - 150, SUBF, 16, t["text"])
    b.text(f, desc, 24, y + 36, BODY, 12, t["dim"], w=W - 150)
    if value: b.text(f, value, W - 150, y + 21, SUBF if accent else BODY, 14 if accent else 12, t["accent"] if accent else t["dim"], w=104, align="right")
    b.path(f, [(W - 34, y + 22), (W - 27, y + 30), (W - 34, y + 38)], t["accent"] if accent else t["text"], 2)
    return y + h


def st_gestures(b, name, x, y, access=True, hl=False):
    lab = "Gestures" + (" · jump" if hl else "") + ("" if access else " · no access")
    t, f = st_frame(b, lab, name, x, y)
    st_subbar(b, f, t, "Gestures & feedback")
    # header illustration: a phone outline with a swipe-up and a swipe-down arrow
    hx, hy = W / 2, 96
    b.rect(f, hx - 44, hy, 88, 150, t["bg"], 18, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    b.path(f, [(hx - 16, hy + 120), (hx - 16, hy + 60)], t["accent"], 3); b.path(f, [(hx - 24, hy + 70), (hx - 16, hy + 60), (hx - 8, hy + 70)], t["accent"], 3)
    b.path(f, [(hx + 16, hy + 30), (hx + 16, hy + 90)], t["dim"], 3); b.path(f, [(hx + 8, hy + 80), (hx + 16, hy + 90), (hx + 24, hy + 80)], t["dim"], 3)
    b.rect(f, hx - 18, hy + 138, 36, 4, t["text"], 2)
    yy = st_subhead(b, f, t, hy + 166, "GESTURES")
    yy = st_switch_row(b, f, t, yy, "Swipe up to open the app drawer", "Swipe up on home to see all apps", True)
    yy = st_switch_row(b, f, t, yy, "Swipe down for notifications", "Swipe down on home to open the notification shade", True)
    yy = st_subhead(b, f, t, yy + 8, "FEEDBACK")
    yy = st_switch_row(b, f, t, yy, "Haptics", "Vibrate on taps, drags and long-presses", True)
    if access: yy = st_switch_row(b, f, t, yy, "Notification dots", "On · uses notification access", True, hl=hl)
    else: yy = st_value_row(b, f, t, yy, "Notification dots", "Needs notification access · tap to allow", "Allow", accent=True)
    gbar(b, f, t)
    if hl:
        theme_tag(b, f, t, f"Settings · Gestures · jump to Notification dots · {name}")
        note(b, f, t, 0, 0, W, "Opened from search (\"dots\"): the page scrolls the row into view and it flashes the accent at 18 %, fading out over ~1.5 s (settings_flash_lv). Reduce motion: the flash shows and goes without a fade.")
    elif access:
        theme_tag(b, f, t, f"Settings · Gestures · access granted · {name}")
        note(b, f, t, 0, 0, W, "Two subheaders split what you do (GESTURES) from what Tang gives back (FEEDBACK). Notification dots shows a real switch only once notification access is granted; the switch then turns dots on and off.")
    else:
        theme_tag(b, f, t, f"Settings · Gestures · access denied · {name}")
        note(b, f, t, 0, 0, W, "No notification access: no fake switch. The row shows an accent \"Allow ›\" value; tap opens the system Notification access screen. Coming back with access granted crossfades the value into the switch (200 ms).")
    return f


def st_dock_preview(b, f, t, name, y, rows=1, cols=5):
    w, h = 176, 304; x0 = (W - w) / 2
    b.rect(f, x0, y, w, h, t["bg"], 20, shadow=(t["accent"], 4, 4))
    pv = b.frame("preview", x0, y, w, h, t["bg"], parent=f, clip=True, radii=(20, 20, 20, 20)); wp_fill(b, pv, name)
    b.rect(f, x0, y, w, h, "none", 20, stroke=t["text"], sw=2)
    b.text(f, "Tang", x0 + 14, y + 22, DISP, 18, t["text"])
    pal = [t["accent"], t["accent2"], t["dim"], t["muted"]]
    for i in range(8):
        cx = x0 + 10 + (w - 20) / 4 * (i % 4 + 0.5); cy = y + 110 + (i // 4) * 34
        b.ell(f, cx, cy, 10, pal[i % 4], stroke=t["text"], sw=1)
    dh = 8 + rows * 22; dy = y + h - 40 - dh
    b.rect(f, x0 + 8, dy, w - 16, dh, t["surface"], 12, stroke=t["accent"], sw=2, name="dock (live)")
    for r_ in range(rows):
        for k in range(cols):
            b.ell(f, x0 + 8 + (w - 16) / cols * (k + 0.5), dy + 15 + r_ * 22, min(8, (w - 16) / cols / 2 - 2), pal[(k + r_) % 4])
    b.rect(f, x0 + 10, y + h - 30, w - 20, 18, t["text"], 9)
    return y + h + 24


def st_segmented(b, f, t, x, y, w, opts, sel, fill=1.0, labels=True, r=12):
    """Segmented (Tabs · Style=Segmented), code metrics (ui.rs dock rows): 48 tall, 2 dp text border,
    container radius 12, selected segment accent with ends radius 10, label bg on accent / text otherwise, no check."""
    sw_ = (w - 4) / len(opts)
    b.rect(f, x, y, w, 52, "none", r, stroke=t["text"], sw=2)
    for k, o in enumerate(opts):
        sx = x + 2 + k * sw_
        if k == sel and fill > 0:
            rr = (10, 0, 0, 10) if k == 0 else ((0, 10, 10, 0) if k == len(opts) - 1 else (0, 0, 0, 0))
            seg = b.frame(f"selected {o}", sx, y + 2, sw_, 48, t["accent"], parent=f, clip=True, radii=rr)
            for s_ in b.steps:
                if s_.get("as") == seg["$ref"]: s_["params"].setdefault("props", {})["opacity"] = fill
        col = t["bg"] if (k == sel and fill > 0.5) else t["text"]
        if labels: b.text(f, o, sx, y + 16, SUBF, 15, col, w=sw_, align="center")


def st_dock(b, name, x, y, rows=1, cols=5):
    stops = [3, 4, 5, 6, "Fit"]
    t, f = st_frame(b, f"Dock · {rows} row{'s' if rows > 1 else ''}" + (" · max" if cols == "Fit" else ""), name, x, y)
    st_subbar(b, f, t, "Dock")
    yy = st_dock_preview(b, f, t, name, 96, rows, 7 if cols == "Fit" else cols)
    yy = st_slider(b, f, t, yy, "Icons per row", "Lowering moves the rightmost dock apps to home", stops, cols)
    tt(b, f, "Rows", 24, yy + 12, W - 48 - 160, SUBF, 16, t["text"])
    b.text(f, "Number of dock rows", 24, yy + 36, BODY, 12, t["dim"], w=W - 48 - 160)
    st_segmented(b, f, t, W - 24 - 144, yy + 8, 144, ["1", "2", "3"], rows - 1, r=12)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · Dock · {rows} row{'s' if rows > 1 else ''}" + (" · Icons per row at Fit" if cols == "Fit" else "") + f" · {name}")
    if cols == "Fit":
        note(b, f, t, 0, 0, W, "Slider at its maximum: \"Fit\" = as many 48 dp icons as the width holds (lay::fit_dock_icons, 7 here). The preview dock fills live as the knob moves.")
    else:
        note(b, f, t, 0, 0, W, "Preview on top: the dock (accent outline) redraws live with the chosen icons per row and rows. Rows: a trailing bordered 1 / 2 / 3 box, three 48 dp segments; the picked one fills accent and its fill crossfades on change.")
    return f


def st_dock_motion(b, x, y):
    t = THEMES["Tang Light"]
    f = b.frame("Settings · Dock · Rows segment motion · Tang Light", x, y, W, H, t["surface"], clip=True)
    b.text(f, "ROWS 1 → 3", 24, 32, BODY, 10, t["dim"]); b.text(f, "Segment fill", 24, 48, SUBF, 24, t["text"])
    for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
        yy = 112 + k * 150
        b.text(f, f"{int(p * 200)} ms", 24, yy, BODY, 11, t["dim"])
        # old segment fades out as the new fills
        st_segmented(b, f, t, W - 24 - 144, yy + 22, 144, ["1", "2", "3"], 0 if p < 0.5 else 2, fill=(1 - p) if p < 0.5 else p, r=12)
        if 0 < p < 1: st_segmented(b, f, t, W - 24 - 144, yy + 22, 144, ["1", "2", "3"], 2 if p < 0.5 else 0, fill=p if p < 0.5 else 1 - p, labels=False, r=12)
        b.rect(f, 24, yy + 86, (W - 48) * p, 4, t["accent"], 2); b.rect(f, 24 + (W - 48) * p, yy + 86, (W - 48) * (1 - p), 4, t["muted"], 2)
    lines = ["Crossfade, ease-out, 200 ms: the old segment's fill and check fade out while the new one's fade in; the dock in the preview grows a row in the same 200 ms (height spring).",
             "Reduce motion: the fill moves at once; the preview jumps to its new height."]
    yy = 112 + 4 * 150 + 8
    for s_ in lines: b.text(f, s_, 24, yy, BODY, 11, t["text"], w=W - 48); yy += 15 * (1 + len(s_) // 50) + 10
    theme_tag(b, f, t, "Settings · Dock · Rows segment motion · Tang Light")
    return f


def st_banner(b, f, t, y, text, action, danger=False, icon=None):
    """Settings banner. With `icon` the action is a 48 dp icon button on the banner colour, `action` its a11y label."""
    col = t["danger"] if danger else t["accent"]
    lines = 1 + len(text) // 34
    if icon:
        h = 40 + 16 * lines
        b.rect(f, 16, y, W - 32, h, col, 20, opacity=0.16)
        b.rect(f, 16, y, W - 32, h, "none", 20, stroke=col, sw=1.5)
        b.text(f, text, 32, y + 18, BODY, 13, t["text"], w=W - 64 - 56)
        ibtn(b, f, t, W - 32 - 24, y + h / 2, icon, kind="danger" if danger else "accent", label=action)
        return y + h + 12
    h = 40 + 16 * lines + (40 if action else 0)
    b.rect(f, 16, y, W - 32, h, col, 20, opacity=0.16)
    b.rect(f, 16, y, W - 32, h, "none", 20, stroke=col, sw=1.5)
    b.text(f, text, 32, y + 18, BODY, 13, t["text"], w=W - 64)
    if action:
        aw = len(action) * 9 + 32
        b.rect(f, W - 32 - aw, y + h - 52, aw, 40, col, 20)
        b.text(f, action, W - 32 - aw, y + h - 42, SUBF, 15, t["bg"], w=aw, align="center")
    return y + h + 12


def st_system(b, name, x, y, default=True, toast=False):
    t, f = st_frame(b, "System" + ("" if default else " · not default") + (" · export failed" if toast else ""), name, x, y)
    st_subbar(b, f, t, "Default home & backup")
    yy = 96
    if not default:
        yy = st_banner(b, f, t, yy, "Tang isn't your default home yet. The Home button still opens the old launcher.", "Set as default")
    yy = st_subhead(b, f, t, yy, "HOME")
    yy = st_value_row(b, f, t, yy, "Set Tang as default home", "Home button opens Tang", "✓ Default" if default else "", accent=not default)
    yy = st_subhead(b, f, t, yy + 8, "BACKUP")
    yy = st_nav_row(b, f, t, yy, "Export settings", "Share a backup file")
    yy = st_nav_row(b, f, t, yy, "Import settings", "Restore from a backup file")
    yy = st_subhead(b, f, t, yy + 8, "ABOUT")
    tt(b, f, "About Tang", 24, yy + 12, W - 140, SUBF, 16, t["text"]); b.text(f, "Version 1.0.0 · GPL-3.0", 24, yy + 36, BODY, 12, t["dim"], w=W - 48)
    if toast: hg_toast(b, f, t, "Couldn't sling that thang. Dang.", y=H - 120)
    gbar(b, f, t)
    theme_tag(b, f, t, "Settings · System · " + ("is default" if default else "not default") + (" · export failed" if toast else "") + f" · {name}")
    if default: note(b, f, t, 0, 0, W, "Three subheaders: HOME, BACKUP (Export / Import), ABOUT (version row, new). Default home shows \"✓ Default\" in text_dim and is not a button any more.")
    else: note(b, f, t, 0, 0, W, "Not the default home: a tonal accent banner leads the page with a 48 dp \"Set as default\" button (actions::request_default_home); the row keeps only its accent chevron (the banner carries the label). The banner folds away (height + alpha) once Tang is default.")
    if toast: note(b, f, t, 0, 0, W, "Export failed: the toast rises 6 dp and fades in above the gesture bar, holds 3 s, fades out. Copy from backup_view.rs.")
    return f


def st_import_sheet(b, f, t, state):
    """Import bottom sheet (Component · Sheet, Kind=Diff / Info/error) over the System page, scrim 40 %."""
    if sheet_instance(b, f, *{"changes": ("Diff", "Import settings", "Default"), "none": ("Diff", "Import settings", "No changes"),
                              "bad": ("Info/error", "Import settings", "Bad file / error")}[state]): return
    D = t["accent2"]
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.4, name="scrim")
    if state == "changes":
        title, sub = "Hang these on?", "From tang-settings.toml: 5 changes. These replace your current settings."
        rows = [("h", "HOME"), ("r", "columns: 4 → 5", 0), ("r", "icon shape: Leaf → Squircle", 0), ("h", "DOCK"), ("r", "+ slot: Weather", 1),
                ("h", "SEARCH"), ("r", "web search: off → on", 0), ("h", "HIDDEN APPS"), ("r", "− Chrome (shows in the drawer again)", -1)]
        btns = [("Import", True), ("Cancel", False)]
    elif state == "none":
        title, sub, rows, btns = "Same old thang, nothin' to change", "The file matches your settings.", [], [("OK", True)]
    else:
        title, sub, rows, btns = "That file's a dud, dang", None, "bad", [("OK", True)]
    body = 0 if not rows else (88 if rows == "bad" else 16 + 24 * len(rows))
    tl = 1 + len(title) // 22
    sh = 32 + tl * 34 + (40 if sub else 0) + body + 24 + 56 * len(btns) + 40
    sy = H - sh
    b.rect(f, 0, sy, W, sh + 40, t["surface"], 28, stroke=t["text"], sw=2, name="sheet")
    b.rect(f, W / 2 - 16, sy + 10, 32, 4, t["dim"], 2)
    yy = sy + 32
    b.text(f, title, 24, yy, DISP, 26, t["text"], w=W - 48); yy += tl * 34 + 4
    if sub: b.text(f, sub, 24, yy, BODY, 12, t["dim"], w=W - 48); yy += 40
    if rows == "bad":
        b.rect(f, 24, yy, W - 48, 72, D, 12, opacity=0.14); b.rect(f, 24, yy, W - 48, 72, "none", 12, stroke=D, sw=1.5)
        b.text(f, "Couldn't read tang-settings.toml: it isn't a Tang settings file.", 40, yy + 16, BODY, 12, t["text"], w=W - 80)
        yy += 88
    elif rows:
        b.rect(f, 24, yy, W - 48, body, t["muted"], 12, opacity=0.45)
        ry = yy + 8
        for r_ in rows:
            if r_[0] == "h": b.text(f, r_[1], 40, ry + 8, BODY, 9, t["dim"])
            else: tt(b, f, r_[1], 40, ry + 4, W - 80, BODY, 12, D if r_[2] < 0 else (t["accent"] if r_[2] > 0 else t["text"]))
            ry += 24
        yy += body + 16
    for lab, prim in btns:
        if prim: b.rect(f, 24, yy, W - 48, 48, t["accent"], 24, shadow=(t["text"], 3, 3))
        b.text(f, lab, 24, yy + 13, SUBF, 16, t["bg"] if prim else t["text"], w=W - 48, align="center"); yy += 56


def st_import(b, name, x, y, state):
    t, f = st_frame(b, f"System · Import · {state}", name, x, y)
    st_subbar(b, f, t, "Default home & backup")
    yy = st_subhead(b, f, t, 96, "HOME")
    yy = st_value_row(b, f, t, yy, "Set Tang as default home", "Home button opens Tang", "✓ Default")
    yy = st_subhead(b, f, t, yy + 8, "BACKUP")
    yy = st_nav_row(b, f, t, yy, "Export settings", "Share a backup file")
    b.rect(f, 8, yy, W - 16, 60, t["accent"], 16, opacity=0.18, name="pressed")
    yy = st_nav_row(b, f, t, yy, "Import settings", "Restore from a backup file")
    st_import_sheet(b, f, t, state)
    gbar(b, f, t)
    lab = {"changes": "changes", "none": "no changes", "bad": "bad file"}[state]
    theme_tag(b, f, t, f"Settings · System · Import settings · {lab} · {name}")
    note(b, f, t, 0, 0, W, "After the file picker returns, Component · Sheet (Kind=Diff) rises as a bottom sheet over System (the Sheet enter/exit: scrim fades to 40 %, sheet slides up 250 ms emphasized-decelerate; out 200 ms accelerate).")
    if state == "changes": note(b, f, t, 0, 0, W, "Rows read setting: old → new, grouped by section; + additions accent, − removals danger. Import applies, the sheet drops, toast \"Settings hung on. Bang!\". Cancel closes with nothing changed. Buttons are literal (action copy); only the title and toast keep the -ang voice.")
    elif state == "none": note(b, f, t, 0, 0, W, "Nothing differs: one OK, no list.")
    else: note(b, f, t, 0, 0, W, "Not a Tang settings file: the literal reason in a danger box, one OK.")
    return f


HIDDEN = ["Chrome", "YouTube", "Podcasts", "Fitbit"]


def st_hidden_rows(b, f, t, yy, apps, op=None, gone=None, p=0.0):
    for k, a in enumerate(apps):
        if a == gone:
            hh = 64 * (1 - p)
            if hh > 2:
                c = b.frame(f"leaving {a}", 0, yy, W, hh, "#00000000", parent=f, clip=True)
                app_icon2(b, c, t, 44, 8, a, size=40, label=None, opacity=1 - p)
                b.text(c, a, 80, 18, SUBF, 16, t["text"])
            yy += hh; continue
        app_icon2(b, f, t, 44, yy + 8, a, size=40, label=None)
        tt(b, f, a, 80, yy + 18, W - 220, SUBF, 16, t["text"])
        b.text(f, "Unhide", W - 112, yy + 18, SUBF, 16, t["accent"], w=88, align="center")
        yy += 64
    return yy


def st_hidden(b, name, x, y, state="list"):
    t, f = st_frame(b, f"Hidden apps · {state}", name, x, y)
    st_subbar(b, f, t, "Hidden apps")
    b.text(f, "Unhide apps you hid from the drawer", 24, 96, BODY, 12, t["dim"], w=W - 48)
    yy = 128
    if state == "error":
        yy = st_banner(b, f, t, yy, "Couldn't unhide that thang. Edit search.hidden in config.toml by hand.", "Try again", danger=True, icon="refresh")
    if state == "empty":
        cx, cy = W / 2, 330
        b.ell(f, cx, cy, 56, t["muted"], shadow=(t["accent"], 4, 4))
        b.path(f, [(cx - 26, cy), (cx - 12, cy - 14), (cx + 12, cy - 14), (cx + 26, cy), (cx + 12, cy + 14), (cx - 12, cy + 14), (cx - 26, cy)], t["accent"], 3)
        b.ell(f, cx, cy, 6, t["accent"]); b.path(f, [(cx - 24, cy + 24), (cx + 24, cy - 24)], t["accent"], 3)
        b.text(f, "Nothin' hidden, nothin' hangin'", 24, cy + 84, DISP, 22, t["text"], w=W - 48, align="center")
        b.text(f, "No hidden apps. To hide one, long-press it and tap Hide.", 48, cy + 164, BODY, 13, t["dim"], w=W - 96, align="center")
    else:
        apps = HIDDEN[1:] if state == "undo" else HIDDEN
        st_hidden_rows(b, f, t, yy, apps)
    if state == "undo":
        sy = H - 120
        b.rect(f, 8, sy, W - 16, 52, t["surface"], 16, stroke=t["text"], sw=1.5, shadow=(t["accent"], 3, 3))
        b.text(f, "Chrome's back in the gang", 24, sy + 17, BODY, 13, t["text"], w=W - 180)
        undo_btn(b, f, t, W - 8 - 8 - 24, sy + 24)   # icon button, a11y "Undo"
        b.rect(f, 24, sy + 48, (W - 48) * 0.6, 2, t["accent"], 1); b.rect(f, 24 + (W - 48) * 0.6, sy + 48, (W - 48) * 0.4, 2, t["dim"], 1, opacity=0.3)
    gbar(b, f, t)
    lab = {"list": "several hidden", "empty": "empty", "undo": "after Unhide · undo", "error": "write error"}[state]
    theme_tag(b, f, t, f"Settings · Hidden apps · {lab} · {name}")
    if state == "list": note(b, f, t, 0, 0, W, "Each row: 40 dp app icon (theme shape), name, and a trailing accent text button \"Unhide\" (48 dp touch target). Tap Unhide: the row collapses (see the FLIP strip) and the undo snackbar rises.")
    elif state == "empty": note(b, f, t, 0, 0, W, "Empty: centred Hide glyph on a muted disc, a Tang-voice title, then the literal how-to from the code. The block grows and fades in as the last row leaves.")
    elif state == "undo": note(b, f, t, 0, 0, W, "After Unhide: Component · Snackbar with the Undo icon button (a11y label \"Undo\", 4 s countdown). Undo puts the app back in the list at its old place (rows part to make room) and re-hides it.")
    else: note(b, f, t, 0, 0, W, "config.toml won't save: an inline danger banner at the top of the list (not only a toast) with a ⟳ icon button (a11y \"Try again\"); the row stays in the list. The banner folds in (height + alpha).")
    return f


def st_hidden_motion(b, x, y):
    t = THEMES["Tang Light"]
    f = b.frame("Settings · Hidden apps · Unhide FLIP · Tang Light", x, y, W, H, t["surface"], clip=True)
    b.text(f, "UNHIDE CHROME", 24, 32, BODY, 10, t["dim"]); b.text(f, "Row collapse (FLIP)", 24, 48, SUBF, 24, t["text"])
    cw, ch = 176, 300
    for k, p in enumerate((0.0, 0.3, 0.6, 1.0)):
        cx = 20 + (k % 2) * (cw + 20); cy = 100 + (k // 2) * (ch + 40)
        c = b.frame(f"p {int(p * 100)}", cx, cy, cw, ch, t["surface"], parent=f, clip=True)
        b.rect(c, 0, 0, cw, ch, "none", 12, stroke=t["text"], sw=1.5)
        yy = 16
        for a in HIDDEN:
            hh = 56 * ((1 - p) if a == "Chrome" else 1); op = (1 - p) if a == "Chrome" else 1
            if hh >= 20:
                rc = b.frame(f"row {a}", 0, yy, cw, hh, "#00000000", parent=c, clip=True)
                isz = 32 * min(1, hh / 56 + 0.3); dy = (hh - 56) / 2
                app_icon2(b, rc, t, 28, 8 + dy + (32 - isz) / 2, a, size=isz, label=None, opacity=op)
                if hh >= 36:
                    b.text(rc, a, 54, 15 + dy, SUBF, 13, t["text"], w=cw - 54 - 58)
                    b.text(rc, "Unhide", cw - 54, 16 + dy, SUBF, 11, t["accent"], w=44, align="right")
            yy += hh
        b.text(f, f"{int(p * 220)} ms", cx, cy + ch + 8, BODY, 10, t["dim"], w=cw, align="center")
    lines = ["Unhide: the row's height springs to 0 while it fades (220 ms, emphasized); the rows below slide up from their old place (FLIP), never jump. The snackbar rises once the row has gone.",
             "Undo reverses it: rows part, the row grows and fades back in. Reduce motion: rows move at once."]
    yy = 100 + 2 * (ch + 40) + 8
    for s_ in lines: b.text(f, s_, 24, yy, BODY, 11, t["text"], w=W - 48); yy += 15 * (1 + len(s_) // 50) + 10
    theme_tag(b, f, t, "Settings · Hidden apps · Unhide FLIP · Tang Light")
    return f


WS_STRIP = [("Home", "Tang", 3), ("Work", "Tang", 2), ("Play", "Tang", 4)]


def st_workspaces(b, name, x, y, feed=True):
    t, f = st_frame(b, "Workspaces" + ("" if feed else " · feed off"), name, x, y)
    st_subbar(b, f, t, "Workspaces")
    cw = (W - 48 - 16) / 3
    for k, (n, th, pg) in enumerate(WS_STRIP):
        cx = 24 + k * (cw + 8)
        c = b.frame(f"ws {n}", cx, 96, cw, 150, t["bg"], parent=f, clip=True, radii=(16, 16, 16, 16))
        wp_fill(b, c, name, (1, 2, 1)[k] + (2 if t["mode"] == "dark" else 0))
        b.rect(f, cx, 96, cw, 150, "none", 16, stroke=t["accent"] if k == 0 else t["text"], sw=3 if k == 0 else 1.5)
        b.text(f, n, cx, 256, SUBF, 15, t["text"], w=cw, align="center")
        b.rect(f, cx + cw / 2 - 34, 280, 68, 22, t["muted"], 11)
        b.text(f, f"{th} · {pg}p", cx + cw / 2 - 34, 283, BODY, 11, t["text"], w=68, align="center")
    yy = 320
    yy = st_nav_row(b, f, t, yy, "Edit workspaces", "Add, rename and reorder workspaces and pages")
    yy = st_switch_row(b, f, t, yy, "Feed pages", "Allow Feed pages in workspaces", feed)
    if not feed:
        yy = st_banner(b, f, t, yy + 8, "2 Feed pages stay put but hang back: they're skipped when you swipe until Feed pages are on again.", None)
    gbar(b, f, t)
    theme_tag(b, f, t, "Settings · Workspaces · " + ("feed on" if feed else "feed off with Feed pages") + f" · {name}")
    if feed: note(b, f, t, 0, 0, W, "Preview strip: one card per workspace (its wallpaper, name, theme chip with page count); the current one has the accent outline. Tap a card or Edit workspaces: settings slides out and the workspace editor slides in (shared axis X), nothing cuts.")
    else: note(b, f, t, 0, 0, W, "Feed off while Feed pages exist: a tonal note says what happens. Pages are kept, not deleted; they are skipped by the pager and by the workspace editor's page dots until Feed is on again.")
    return f


def st_lowdown(b, name, x, y):
    t, f = st_frame(b, "Lowdown", name, x, y)
    st_subbar(b, f, t, "The Lowdown")
    # mini Lowdown preview card
    b.rect(f, 24, 96, W - 48, 112, t["bg"], 20, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    b.text(f, "Thu 3 Dec", 44, 116, DISP, 22, t["text"])
    b.text(f, "72° · sunny", W - 160, 122, SUBF, 15, t["accent"], w=96, align="right")
    b.text(f, "10:00  Standup  ·  Work", 44, 156, BODY, 12, t["dim"], w=W - 96)
    b.text(f, "18:30  Climbing", 44, 176, BODY, 12, t["dim"], w=W - 96)
    yy = st_subhead(b, f, t, 232, "WHAT SHOWS")
    yy = st_value_row(b, f, t, yy, "Calendars", "Which calendars show in the Lowdown", "3 calendars")
    yy = st_value_row(b, f, t, yy, "Weather in the Lowdown", "On · Location and units (Open-Meteo)", "Austin · °F")
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · The Lowdown · {name}")
    note(b, f, t, 0, 0, W, "Rows show live values (\"3 calendars\", \"Austin · °F\") instead of static text; a preview of today's Lowdown on top updates as they change. Calendars › opens the calendars screen, Weather › the weather sheet.")
    return f


# ---- Home gaps (G1 undo snackbar, G5 widget drag, G13 overflow placement, G15 safe mode) ----
FULL20 = ["Clock", "Contacts", "Drive", "Photos", "Messages", "Chrome", "YouTube", "Translate", "Podcasts", "Fitbit",
          "Wallet", "Recorder"] + HOME8          # a packed page: 5 rows × 4


def hg_row_top(r): return GRID_Y4 + r * CELL_H    # r < 0 = rows above the pinned two


def hg_full(b, f, t, skip=(), ring=None, nolabel=()):
    for i, a in enumerate(FULL20):
        if i in skip: continue
        app_icon2(b, f, t, cell_cx(i), hg_row_top(i // 4 - 3), a, label=None if i in nolabel else "chip",
                  opacity=0.45 if i in nolabel else None)   # the cell under a lifted icon dims and drops its label
    if ring is not None:
        b.rect(f, cell_cx(ring) - ICON / 2 - 5, hg_row_top(ring // 4 - 3) - 5, ICON + 10, ICON + 10, "none", 20, stroke=t["accent"], sw=2.5, name="pushed icon")


def hg_dashed(b, f, x, y, w, h, col, sw=2, dash=8, gap=6, opacity=None):
    """Dashed box (FigCraft has no dash on a rect stroke here): short bars along each edge."""
    for (x0, y0, length, horiz) in ((x, y, w, True), (x, y + h - sw, w, True), (x, y, h, False), (x + w - sw, y, h, False)):
        p = 0
        while p < length:
            d = min(dash, length - p)
            if horiz: b.rect(f, x0 + p, y0, d, sw, col, 1, opacity=opacity)
            else: b.rect(f, x0, y0 + p, sw, d, col, 1, opacity=opacity)
            p += dash + gap


def hg_widget(b, f, t, x, y, w, h, lift=False, opacity=None):
    """A 2×1 clock widget card (Tang card: surface, 2 dp text outline, accent hard shadow)."""
    sh = (t["accent"], 8, 8) if lift else (t["accent"], 4, 4)
    b.rect(f, x, y, w, h, t["surface"], 16, stroke=t["text"], sw=2, shadow=sh, opacity=opacity, name="widget · clock 2×1")
    b.text(f, "9:41", x + 16, y + 10, SUBF, 30, t["text"])
    b.text(f, "Fri 23 · 14°", x + 16, y + h - 26, BODY, 12, t["dim"])
    if lift: b.ell(f, x + w - 10, y + h + 18, 18, t["text"], opacity=0.22)   # finger


def hg_fp(r, c, cw=2):   # footprint rect of a cw×1 widget at row r, col c
    return 12 + CELL_W * c + 4, hg_row_top(r) - 8, CELL_W * cw - 8, CELL_H - 8


def hg_toast(b, f, t, text, action=None, y=None, op=1.0, dy=0):
    """Toast card above the dock: one line wraps to two; an action is an accent text button on the right."""
    y = (DOTS_Y - 72 if y is None else y) + dy
    w = W - 32; aw = len(action) * 8.4 + 24 if action else 0
    lines = 1 + int(len(text) * 7.2 > w - 32 - aw)
    h = 24 + 18 * lines
    b.rect(f, 16, y, w, h, t["text"], 16, opacity=op, name="toast")
    b.text(f, text, 32, y + 12, BODY, 12, t["bg"], w=w - 32 - aw)
    if action:
        b.text(f, action, 16 + w - aw - 8, y + h / 2 - 9, SUBF, 15, t["bg"], w=aw, align="center")   # bold inverse: 7:1+ on the toast
        b.rect(f, 16 + w - aw + 4, y + h / 2 + 10, aw - 24, 1.5, t["bg"], 1, name="action underline")
    return h


def hg_frame(b, name, x, y, tag, grid="home8", skip=(), ring=None, dots=None, k=None, nolabel=()):
    t = THEMES[name]; f = wallpaper(b, name, x, y, k)   # k: one wallpaper per motion strip
    if grid == "full": hg_full(b, f, t, skip, ring, nolabel)
    elif grid == "home8": wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8, skip)
    if dots: page_dots(b, f, t, dots[0], dots[1])
    pill(b, f, t, SEARCH_Y4); dock2(b, f, t, DOCK5); gbar(b, f, t)
    theme_tag(b, f, t, f"{name} · {tag}")
    return t, f


# Icon drag · Pixel-style drop targets (app: drag Remove / Uninstall at the bottom). Glyph + literal label,
# no pill, sitting where the command bar is; the command bar fades out under them.
DT_Y = SEARCH_Y4 + 8                       # targets row (48 dp hit height) over the command bar body


def _setop(b, ref, op):
    for s_ in b.steps:
        if s_.get("as") == ref["$ref"]: s_["params"]["props"]["opacity"] = op
    return ref


def dt_glyph_x(b, f, cx, cy, c):
    b.path(f, [(cx - 7, cy - 7), (cx + 7, cy + 7)], c, 2.4); b.path(f, [(cx + 7, cy - 7), (cx - 7, cy + 7)], c, 2.4)


def drop_targets(b, f, t, hover=None, op=1.0, dy=0.0):
    """Remove (✕) left, Uninstall (trash) right, centred in two halves. hover: None | 'remove' | 'uninstall'."""
    g = b.frame("drop targets", 0, 0, W, H, "#00000000", parent=f, clip=False)
    if op < 1: _setop(b, g, op)
    y = DT_Y + dy
    # soft bg fade from the dock's bottom edge down keeps glyphs and labels legible on any wallpaper (not a pill)
    b._add({"type": "rectangle", "parent": g, "x": 0, "y": DT_Y - 16, "width": W, "height": H - DT_Y + 16, "name": "legibility fade",
            "props": {"fills": [{"type": "linearGradient", "stops": [str(t["bg"]) + "00", str(t["bg"]) + "D9"], "from": [0.5, 0], "to": [0.5, 0.45]}]}})
    for k, (key, lab) in enumerate((("remove", "Remove"), ("uninstall", "Uninstall"))):
        col = (t["accent"] if key == "remove" else t["danger"]) if hover == key else t["text"]
        tw = len(lab) * 9.6
        cx = W / 4 + k * W / 2; x0 = cx - (24 + 12 + tw) / 2
        b.rect(g, x0 - 12, y, 24 + 8 + tw + 24, 48, "none", 0, name=f"{lab} target · 48 dp hit")
        gx, gy = x0 + 12, y + 24
        if hover == key: b.ell(g, gx, gy, 20, col, opacity=0.18)          # hover: soft tint disc behind the glyph only
        if key == "remove": dt_glyph_x(b, g, gx, gy, col)
        else: ICONS["trash"](b, g, gx - 12, gy - 12, col)
        b.text(g, lab, x0 + 36, y + 13, SUBF, 16, col)
    return g


def dt_frame(b, name, x, y, tag, hover=None, op=1.0, dy=0.0, pill_op=0.0, icon_at=None, icon_scale=1.0):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8, (2,))
    i = 2; b.rect(f, cell_cx(i) - ICON / 2, cell_top(i), ICON, ICON, "none", icon_r(t, ICON), stroke=t["dim"], sw=1.5, opacity=0.7, name="source cell")
    dock2(b, f, t, DOCK5)
    if pill_op > 0:
        pg = b.frame("command bar (fading)", 0, 0, W, H, "#00000000", parent=f, clip=False)
        if pill_op < 1: _setop(b, pg, pill_op)
        pill(b, pg, t, SEARCH_Y4)
    if op > 0: drop_targets(b, f, t, hover, op, dy)
    if icon_at:
        cx, cy = icon_at
        if icon_scale < 1:
            s_ = 66 * icon_scale
            b.rect(f, cx - s_ / 2, cy - s_ / 2, s_, s_, app_fill(t, "Maps"), 20 * icon_scale, opacity=0.5)
        else: lifted(b, f, t, cx, cy, "Maps")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")
    return t, f


def drop_target_rows(b, x, y):
    """Row 1: idle, hover Remove, hover Uninstall, drop. Row 2: 3-frame enter strip."""
    G = W + 80
    rx, ux = W / 4, 3 * W / 4
    t, f = dt_frame(b, "Tang Light", x, y, "drag · drop targets · idle", icon_at=(W / 2, 420))
    note(b, f, t, 0, 0, W, "Idle: the icon is lifted. Remove (✕) and Uninstall (trash) sit at the bottom where the command bar was: glyph + literal label in text colour, no pill. Hit areas 48 dp. Uninstall is left out for system apps; Remove then centres.")
    t, f = dt_frame(b, "Tang Light", x + G, y, "drag · hover Remove", hover="remove", icon_at=(rx, DT_Y - 40))
    note(b, f, t, 0, 0, W, "Hover Remove: glyph and label tint accent, with a soft accent disc behind the glyph. Haptic CLOCK_TICK on enter.")
    t, f = dt_frame(b, "Tang Dark", x + 2 * G, y, "drag · hover Uninstall", hover="uninstall", icon_at=(ux, DT_Y - 40))
    note(b, f, t, 0, 0, W, "Hover Uninstall: glyph and label tint danger (Theme::danger), with a soft danger disc behind the glyph. Haptic CLOCK_TICK on enter.")
    t, f = dt_frame(b, "Tang Light", x + 3 * G, y, "drag · drop on Remove", hover="remove", icon_at=(rx - (36 + 6 * 9.6) / 2 + 12, DT_Y + 24), icon_scale=0.4)
    note(b, f, t, 0, 0, W, "Drop: the icon shrinks into the target and fades (CONFIRM haptic). Remove takes it off home, with the Undo snackbar; Uninstall hands over to Android's ACTION_DELETE confirm. Then the targets fade and the command bar fades back in.")
    y2 = y + H + 200
    for k, (p, lab) in enumerate(((0.0, "enter 1/3 · 0 ms · lift"), (0.5, "enter 2/3 · ~90 ms · cross-fade"), (1.0, "enter 3/3 · ~180 ms · settled"))):
        t, f = dt_frame(b, "Tang Light", x + k * G, y2, f"drag · drop targets {lab}", op=p, dy=12 * (1 - p), pill_op=1 - p, icon_at=(W / 2, 420))
        note(b, f, t, 0, 0, W, ["Long-press lifts the icon; the command bar is still fully drawn.",
                                "The command bar fades out (alpha 1 → 0) while the targets fade in and rise 12 dp → 0 in its place.",
                                "Settled: targets at full alpha; the command bar is gone until the drop."][k])


# G5 · widget drag strip: 6 frames, left to right
def wd_strip(b, name, x, y):
    G = W + 80
    # 1 lifted: ghost 4 % bigger with an 8 dp hard shadow; the source spot keeps a dim outline
    t, f = hg_frame(b, name, x, y, "widget drag 1/6 · lifted", k=1)
    sx, sy, sw_, sh_ = hg_fp(-2, 0)
    b.rect(f, sx, sy, sw_, sh_, "none", 16, stroke=t["dim"], sw=1.5, opacity=0.7, name="source spot")
    hg_widget(b, f, t, sx + 30, sy - 40, sw_ * 1.04, sh_ * 1.04, lift=True)
    haptic(b, f, t, 16, 120, "LONG_PRESS on lift")
    # 2 fits: solid accent stroke + accent 0x22 fill
    t, f = hg_frame(b, name, x + G, y, "widget drag 2/6 · footprint fits", k=1)
    fx, fy, fw, fh = hg_fp(-2, 2)
    b.rect(f, fx, fy, fw, fh, str(t["accent"]) + "22" if isinstance(t["accent"], str) else t["accent"], 16, stroke=t["accent"], sw=2.5, name="footprint · fits")
    hg_widget(b, f, t, fx - 14, fy - 22, fw * 1.04, fh * 1.04, lift=True)
    hint(b, f, t, W / 2, 150, "Drop it, it fits")
    # 3 doesn't fit: dashed dim stroke, no fill (shape, not colour, says no)
    t, f = hg_frame(b, name, x + 2 * G, y, "widget drag 3/6 · footprint doesn't fit", k=1)
    fx, fy, fw, fh = hg_fp(0, 3)          # col 3 of 4: a 2-wide widget runs off the edge and Keep Notes can't move
    hg_dashed(b, f, fx, fy, W - fx + 2, fh, t["dim"])
    hg_widget(b, f, t, W - fw * 1.04 - 20, fy - 70, fw * 1.04, fh * 1.04, lift=True)   # ghost stays on screen; the footprint runs off
    # 4 icons reflow: the footprint claims row 0 cols 0–1; Calendar and Gmail slide up out of the way
    t, f = hg_frame(b, name, x + 3 * G, y, "widget drag 4/6 · icons reflow", skip=(0, 1), k=1)
    fx, fy, fw, fh = hg_fp(0, 0)
    for i, a in enumerate(("Calendar", "Gmail")):
        cx_ = cell_cx(i); app_icon2(b, f, t, cx_, hg_row_top(-1) - 16, a)
        ax = cx_ + ICON / 2 + 10   # beside the icon, clear of its label
        rm_arrow(b, f, t, ax, hg_row_top(0) + ICON / 2, ax, hg_row_top(-1) - 16 + ICON / 2)
    b.rect(f, fx, fy, fw, fh, str(t["accent"]) + "22" if isinstance(t["accent"], str) else t["accent"], 16, stroke=t["accent"], sw=2.5, name="footprint · fits")
    hg_widget(b, f, t, fx + 6, fy - 10, fw * 1.04, fh * 0.9, lift=True)   # settles inside the footprint, above row 1's labels
    # 5 pending bind: placeholder card with a shimmer band, "Hang tight, gang"
    t, f = hg_frame(b, name, x + 4 * G, y, "widget drag 5/6 · pending bind (shimmer)", skip=(0, 1), k=1)
    for i, a in enumerate(("Calendar", "Gmail")): app_icon2(b, f, t, cell_cx(i), hg_row_top(-1) - 16, a)
    fx, fy, fw, fh = hg_fp(0, 0)
    b.rect(f, fx, fy, fw, fh, t["surface"], 16, stroke=t["accent"], sw=2, name="placeholder")
    for k_ in range(6):   # shimmer: a soft diagonal band sweeping left → right, 1.2 s loop
        b.rect(f, fx + 70 + k_ * 9, fy + 2, 9, fh - 4, t["text"], 0, opacity=[0.03, 0.06, 0.09, 0.09, 0.06, 0.03][k_])
    b.text(f, "Hang tight, gang", fx, fy + fh / 2 - 10, SUBF, 15, t["text"], w=fw, align="center")
    # 6 failure: the placeholder fades, the icons slide back, a toast says why
    t, f = hg_frame(b, name, x + 5 * G, y, "widget drag 6/6 · bind refused (shown) · configure failed, no room, provider removed use the same exit with their toasts: see spec card →", skip=(0, 1), k=1)
    b.rect(f, fx, fy, fw, fh, t["surface"], 16, stroke=t["accent"], sw=2, opacity=0.3, name="placeholder fading")
    for i, a in enumerate(("Calendar", "Gmail")):
        cx_ = cell_cx(i); app_icon2(b, f, t, cx_, hg_row_top(0) - 22, a)
        ax = cx_ + ICON / 2 + 10
        rm_arrow(b, f, t, ax, hg_row_top(-1) - 16 + ICON / 2, ax, hg_row_top(0) - 22 + ICON / 2)
    hg_toast(b, f, t, "No bind, no thang. Dang!", y=DOCK_Y - 60)
    haptic(b, f, t, 16, 120, "REJECT")
    # failure toast spec card
    s = b.frame("Widget drag · failure toast spec", x + 6 * G, y, W, H, P["paper"])
    b.text(s, "Widget drag · failures", 24, 26, SUBF, 21, P["navy"], w=364)
    rows = [("BIND REFUSED", "Android said no to the bind permission. Placeholder fades 160 ms, icons slide back on 500/28/1.\n“No bind, no thang. Dang!”"),
            ("CONFIGURE FAILED", "The widget's setup screen was cancelled or crashed.\n“Dang, that widget wouldn't hang.”"),
            ("NO ROOM", "The footprint never fit anywhere on this page; the drop is refused with one head shake.\n“No room on this home for that thang. Dang!” (widget_drag.rs NO_ROOM; an icon drag onto packed pages says “No room for that thang, the whole gang's packed. Dang!”, see G13-C)"),
            ("PROVIDER REMOVED", "The app was updated or removed while the widget was pending or placed; its card fades out and the gap closes.\n“The app snatched its widget back. Rude as hell.”"),
            ("FOOTPRINT", "Fits: solid 2.5 dp accent stroke + accent at 0x22. Doesn't fit: dashed dim stroke, no fill, so it never depends on colour alone. Springs between cells on 400/28/1."),
            ("PENDING", "Placeholder card (surface, accent stroke) with a shimmer band sweeping every 1.2 s until bind / configure answers; reduce motion: static text.")]
    yy = 70
    for h_, body in rows:
        b.text(s, h_, 24, yy, SUBF, 13, P["steel"], w=364); yy += 20
        b.text(s, body, 24, yy, BODY, 12, P["navy"], w=364)
        yy += 16 * sum(max(1, math.ceil(len(par) / 54)) for par in body.split("\n")) + 18   # ~54 chars per 364 px line


# G13 · overflow placement outcomes: three 3-frame strips
def op_strips(b, x, y):
    G = W + 80; R = H + 200
    L_, D_ = "Stone Light", "Steel Dark"
    # A · new page created
    t, f = hg_frame(b, L_, x, y, "overflow A1 · drop on a packed page", grid="full", dots=(["grid"], 0), k=1, nolabel=(9,))
    lifted(b, f, t, cell_cx(9) + 6, hg_row_top(-1) + 24, "Signal")
    hint(b, f, t, W / 2, 140, "Page's packed · Signal gets its own page")
    t, f = hg_frame(b, L_, x + G, y, "overflow A2 · a second page dot grows in (0 → 6 dp, 200 ms), toast offers Show me", grid="full", dots=(["grid", "grid"], 0), k=1)
    hg_toast(b, f, t, "No room for that thang, so it got its own page. Bang!", action="Show me", y=None)
    haptic(b, f, t, 16, 120, "CONFIRM on drop")
    t, f = hg_frame(b, L_, x + 2 * G, y, "overflow A3 · Show me: pager slides to the new page, Signal lands", grid=None, dots=(["grid", "grid"], 1), k=1)
    app_icon2(b, f, t, cell_cx(0), hg_row_top(-3), "Signal")
    b.rect(f, cell_cx(0) - ICON / 2 - 5, hg_row_top(-3) - 5, ICON + 10, ICON + 10, "none", 20, stroke=t["accent"], sw=2.5)
    rm_arrow(b, f, t, W - 40, 300, W - 160, 300)
    b.text(f, "pager · 400/28/1", W - 200, 312, BODY, 11, t["text"], w=180, align="right")
    # B · pushed right
    y2 = y + R
    t, f = hg_frame(b, D_, x, y2, "overflow B1 · drop into a packed page: last icon must move", grid="full", ring=19, dots=(["grid", "grid"], 0), k=4, nolabel=(4,))
    lifted(b, f, t, cell_cx(4) + 6, hg_row_top(-2) + 24, "Maps")
    t, f = hg_frame(b, D_, x + G, y2, "overflow B2 · the gang shifts one cell; Files rides to the next page (no Show me: you stay where you dropped)", grid="full", skip=(19,), dots=(["grid", "grid"], 0), k=4)
    app_icon2(b, f, t, W - 8, hg_row_top(1), "Files", label=None, opacity=0.7)
    rm_arrow(b, f, t, cell_cx(19) - 10, hg_row_top(1) + 24, W - 40, hg_row_top(1) + 24)
    hg_toast(b, f, t, "No room on that page, so the gang moved right. Bang!", y=None)
    t, f = hg_frame(b, D_, x + 2 * G, y2, "overflow B3 · after a manual swipe (the pager does not follow): Files sits at the first free cell", grid=None, dots=(["grid", "grid"], 1), k=4)
    for i, a in enumerate(["Recorder", "Wallet", "Files"]):
        app_icon2(b, f, t, cell_cx(i), hg_row_top(-3), a)
    b.rect(f, cell_cx(2) - ICON / 2 - 5, hg_row_top(-3) - 5, ICON + 10, ICON + 10, "none", 20, stroke=t["accent"], sw=2.5)
    # C · all packed: refused
    y3 = y2 + R
    t, f = hg_frame(b, L_, x, y3, "overflow C1 · every page packed: dashed footprint", grid="full", dots=(["grid", "grid"], 1), k=2, nolabel=(6,))
    fx, fy = cell_cx(6) - ICON / 2 - 6, hg_row_top(-2) - 6
    hg_dashed(b, f, fx, fy, ICON + 12, ICON + 12, t["dim"])
    lifted(b, f, t, cell_cx(6) + 30, hg_row_top(-2) + 50, "Signal")
    t, f = hg_frame(b, L_, x + G, y3, "overflow C2 · release: one head shake, icon springs home", grid="full", dots=(["grid", "grid"], 1), k=2, nolabel=(6,))
    lifted(b, f, t, cell_cx(6) - 4, hg_row_top(-2) + 30, "Signal")
    rm_arrow(b, f, t, cell_cx(6) - 10, hg_row_top(-2) + 80, cell_cx(1), DOCK_Y - 10)
    haptic(b, f, t, 16, 120, "REJECT (API 30+, else LONG_PRESS)")
    t, f = hg_frame(b, L_, x + 2 * G, y3, "overflow C3 · toast holds 2 s, sinks 6 dp and fades", grid="full", dots=(["grid", "grid"], 1), k=2)
    hg_toast(b, f, t, "No room for that thang, the whole gang's packed. Dang!", y=None)


# G15 · safe mode: theme-independent, system font, high contrast
SAFE_F = {"fontFamily": "Noto Sans", "fontStyle": "Regular"}
SAFE_B = {"fontFamily": "Noto Sans", "fontStyle": "Bold"}
SAFE_APPS = ["Bitwarden", "Calendar", "Camera", "Chrome", "Clock", "Contacts", "Files", "Gmail", "Keep Notes", "Maps", "Messages", "Music"]


def safe_mode(b, x, y, pressed=False):
    t = {"text": "#000000", "mode": "system", "surface": "#FFFFFF"}
    nm = "Safe mode · " + ("retry pressed: fill darkens + ripple; release clears the guard and Tang reloads" if pressed else "default · theme-independent, system font (Noto Sans), high contrast")
    f = b.frame(nm, x, y, W, H, "#FFFFFF")
    theme_tag(b, f, t, nm)
    b.rect(f, 16, 56, W - 32, 160, "#FFFFFF", 16, stroke="#000000", sw=2, name="warning card")
    b.path(f, [(44, 90), (34, 108), (54, 108)], "#000000", 2.2, closed=True)
    b.rect(f, 43, 96, 2, 6, "#000000", 1); b.ell(f, 44, 105, 1.2, "#000000")
    b.text(f, "Tang crashed a few times, so here's the plain list. We'll fix our shit.", 68, 82, SAFE_F, 16, "#000000", w=W - 116)
    by = 148; bw = 200
    if pressed:
        b.rect(f, 32, by, bw, 48, "#3A3A3A", 24, name="retry · pressed")
        b.ell(f, 90, by + 24, 30, "#FFFFFF", opacity=0.18)
    else: b.rect(f, 32, by, bw, 48, "#000000", 24, name="retry")
    b.text(f, "Try again", 32, by + 13, SAFE_B, 15, "#FFFFFF", w=bw, align="center")
    b.rect(f, 244, by, 120, 48, "none", 24, stroke="#000000", sw=2, name="report")
    b.text(f, "Report", 244, by + 13, SAFE_B, 15, "#000000", w=120, align="center")
    b.rect(f, 16, 236, W - 32, 48, "#F1F1F1", 24, stroke="#000000", sw=1.5, name="search apps")
    b.ell(f, 42, 258, 7, "none", stroke="#000000", sw=2); b.path(f, [(47, 263), (53, 269)], "#000000", 2)
    b.text(f, "Search apps", 62, 248, SAFE_F, 16, "#555555")
    yy = 300; last = None
    for a in SAFE_APPS:
        if yy > H - 60: break
        if a[0] != last:
            b.text(f, a[0], 24, yy, SAFE_B, 13, "#000000"); yy += 22; last = a[0]
        b.ell(f, 44, yy + 20, 18, "#DDDDDD")
        b.text(f, a[0], 26, yy + 8, SAFE_B, 16, "#000000", w=36, align="center")
        b.text(f, a, 76, yy + 9, SAFE_F, 16, "#000000"); yy += 48
    b.rect(f, W / 2 - 54, H - 14, 108, 4, "#000000", 2)


# G1 · Home · Undo after remove (busy wallpaper)
def undo_home(b, name, x, y, stage="live"):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8, skip=(2,))
    pill(b, f, t, SEARCH_Y4); dock2(b, f, t, DOCK5)
    rise = {"enter": 8, "live": 0, "fade": 0}[stage]; op = {"enter": 0.5, "live": 1.0, "fade": 0.4}[stage]
    sy = DOCK_Y - 64 + rise
    b.rect(f, 8, sy, W - 16, 48, t["surface"], 16, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4), opacity=op, name="undo snackbar")
    if stage != "enter":   # text fades in only once the card is opaque: at 50 % over a busy wallpaper it fails 4.5:1
        b.text(f, "Gone with a bang", 24, sy + 14, BODY, 13, t["text"])
    if stage == "live":
        undo_btn(b, f, t, W - 8 - 8 - 24, sy + 24)   # icon button, a11y "Undo"
    b.rect(f, 10, sy + 44, (W - 20) * (0.62 if stage == "live" else 0.95), 2, t["accent"], 1, opacity=op, name="countdown 4 s")
    gbar(b, f, t)
    tag = {"enter": "undo · entering (rises 16 dp, smoothstep); card first, text fades in at 100 % so it never sits low-contrast on the wallpaper",
           "live": "undo · live, countdown running (pressed, above a full dock, long-label ellipsis: Components · Snackbar)",
           "fade": "undo · timed out, fading (text and button fade with the card)"}[stage]
    theme_tag(b, f, t, f"{name} · Home · Undo after remove · {tag}")



# ---- G4 · Edit workspaces (current model: per-workspace look) ----
def ws_danger(t): return t["danger"]


def kebab(b, f, t, cx, cy, col=None):
    for k in (-6, 0, 6): b.ell(f, cx, cy + k, 2.2, col or t["text"])


def chev(b, f, t, x, y, col=None, d="right"):
    c = col or t["text"]
    if d == "right": b.path(f, [(x, y - 7), (x + 7, y), (x, y + 7)], c, 2)
    elif d == "left": b.path(f, [(x + 7, y - 7), (x, y), (x + 7, y + 7)], c, 2)
    else: b.path(f, [(x - 7, y - 3), (x, y + 4), (x + 7, y - 3)], c, 2)


def ws_badge(b, f, t, x, y, text_, kind, op=None):
    """Badge chip: default = muted, preset = inverse, remixed = accent outline + dot, own = dim outline."""
    w = len(text_) * 6.9 + (34 if kind == "remixed" else 22)
    if kind == "default": b.rect(f, x, y, w, 24, t["muted"], 12, opacity=op); col = t["text"]
    elif kind == "preset": b.rect(f, x, y, w, 24, t["text"], 12, opacity=op); col = t["bg"]
    elif kind == "remixed":
        b.rect(f, x, y, w, 24, "none", 12, stroke=t["accent"], sw=1.5, opacity=op); b.ell(f, x + 13, y + 12, 3.5, t["accent"], opacity=op); col = t["text"]
    else: b.rect(f, x, y, w, 24, "none", 12, stroke=t["dim"], sw=1.5, opacity=op); col = t["text"]
    pr = dict(BODY, fontSize=11, fill=col)
    if op is not None: pr["opacity"] = op
    b._add({"type": "text", "parent": f, "x": x + (24 if kind == "remixed" else 11), "y": y + 5, "text": text_, "props": pr})
    return w


def ws_thumb(b, f, t, x, y, s, hue=0):
    """Workspace look swatch in the Tang Leaf shape: preset wallpaper colour + accent dot."""
    b.rect(f, x, y, s, s, (t["accent"], t["accent2"], t["hl"])[hue % 3], icon_r(t, s))
    b.ell(f, x + s * 0.68, y + s * 0.68, s * 0.16, t["bg"])


WS_CARD_H = 200   # app edit_view.rs: p 12 + preview 120 + gap 8 + name row 48 + p 12


def ws_card(b, f, t, x, y, w):
    """Workspace card box (app): surface fill, r16, no stroke."""
    b.rect(f, x, y, w, WS_CARD_H, t["surface"], 16, name="workspace card")


def ws_thumb_phone(b, f, t, x, y, pw=72, ph=120):
    """Home preview (app ws_preview): 72 × 120 phone outline with the home grid's icons and the dock row."""
    b.rect(f, x, y, pw, ph, t["bg"], 12, stroke=t["text"], sw=1.2)
    for r in range(3):
        for k in range(4):
            if (r * 4 + k) % 3 == 0: b.ell(f, x + 12 + k * 16, y + 16 + r * 16, 5, t["accent"], opacity=0.8)
    for k in range(4): b.rect(f, x + 9 + k * 14, y + ph - 18, 11, 11, t["muted"], 3)


def ws_header(b, f, t, x, y, w, name_, default=False, editing=False, kebab_on=True, op_def=1.0):
    """Card content (app edit_view.rs): home preview on top, then the name row — name, 'default' tag
    (default workspace only), ⋮ at the far right. No theme badge: theme and icon style are set in
    Settings, not on the card (user, 2026-12-04). Returns the card height."""
    ws_thumb_phone(b, f, t, x + 12, y + 12)
    ry = y + 12 + 120 + 8          # name row, 48 tall
    if editing:
        fw = w - 24
        b.rect(f, x + 12 - 4, ry - 4, fw + 8, 56, "none", 28, stroke=t["accent"], sw=4, opacity=0.18, name="halo 18 %")
        b.rect(f, x + 12, ry, fw, 48, t["muted"], 24, stroke=t["accent"], sw=2)
        tt(b, f, name_ + "▏", x + 28, ry + 13, fw - 80, SUBF, 16, t["text"])
        cx = x + 12 + fw - 24; cy = ry + 24
        b.ell(f, cx, cy, 20, t["accent"])
        b.path(f, [(cx - 8, cy), (cx - 2, cy + 6), (cx + 9, cy - 6)], t["bg"], 2.6)
        return WS_CARD_H
    tagw = 0
    if default:
        tagw = len("default") * 6.9 + 20
        tx = x + w - 12 - 48 - 8 - tagw
        b.rect(f, tx, ry + 12, tagw, 24, "none", 12, stroke=t["text"], sw=1.2, opacity=op_def)
        b._add({"type": "text", "parent": f, "x": tx + 10, "y": ry + 17, "text": "default", "props": dict(BODY, fontSize=11, fill=t["text"], opacity=op_def)})
    tt(b, f, name_, x + 20, ry + 13, w - 40 - 56 - tagw, SUBF, 18, t["text"])
    if kebab_on: kebab(b, f, t, x + w - 12 - 24, ry + 24)
    return WS_CARD_H


def ws_row(b, f, t, x, y, w, title, value, sw_=None, op=None):
    tt(b, f, title, x + 16, y + 9, w - 80, SUBF, 15, t["text"])
    tt(b, f, value, x + 16, y + 31, w - 80, BODY, 12, t["dim"])
    if sw_ is None: chev(b, f, t, x + w - 28, y + 28)
    else: toggle(b, f, t, x + w - 56, y + 18, sw_)
    return 56


def ws_menu(b, f, t, x, y, rows, w=236):
    """Overflow menu: literal labels. state: ok | off (38 %) | danger (error tint, never accent)."""
    h = 16 + 48 * len(rows)
    b.rect(f, x, y, w, h, t["bg"], 18, stroke=t["text"], sw=1.5, shadow=(t["accent"], 4, 4), name="menu")
    for i, (lab, st_) in enumerate(rows):
        ry = y + 8 + i * 48
        col = ws_danger(t) if st_ == "danger" else t["text"]
        b.text(f, lab, x + 20, ry + 13, SUBF, 16, col)
        if st_ == "off": b.rect(f, x + 8, ry, w - 16, 48, t["bg"], 10, opacity=0.62, name="disabled")
    return h


WSE_ROWS = [("Theme", "Tang · preset applied"), ("Wallpaper", "The preset's own · 2 of 4"), ("Colours", "From the wallpaper (bang!)"),
            ("Icons", "Original · Leaf"), ("Pages", "Feed · Icon grid ⌂ · Icon grid")]


WS_LOOKS = {"Home": "Stone", "Work": "Steel", "Play": "Craft"}   # each workspace's own look in the mocks
WS_CW = 132
WS_CH = round(WS_CW * H / W)   # the phone's own aspect


def ws_mock(b, f, t, x, y, nm, default=False, look=None, lift=False, rename=False, system=False):
    """Workspace card (app edit_view.rs workspaces_editor): that workspace's home screen in miniature —
    the phone's aspect, its wallpaper and colours, the home grid at its real cells (folders 2 × 2), its dock.
    Name top-left, ⋮ (every action) top-right, 'Default' badge under the name. Default card: 2.5 accent
    ring, others 1.5 text; hard accent shadow (lifted while dragged: text shadow, 6 dp up)."""
    th = real_theme(f"{look or WS_LOOKS.get(nm, 'Tang')} {t['mode'].title()}")
    if lift: y -= 6
    g = b.frame(f"workspace card · {nm}", x, y, WS_CW, WS_CH, th["bg"], parent=f, clip=True)
    b.rect(f, x, y, WS_CW, WS_CH, "none", 16, stroke=t["accent"] if default else t["text"], sw=2.5 if default else 1.5,
           shadow=(t["text"] if lift else t["accent"], 3, 3), name="card ring")
    if system:
        b.text(g, "System wallpaper", 0, WS_CH / 2 - 8, BODY, 11, th["dim"], w=WS_CW, align="center")
    else:   # the look's wallpaper, cover-cropped (ridges stand in)
        for k in range(4):
            b.ell(g, WS_CW * (0.2 + 0.25 * k), WS_CH * (0.35 + 0.12 * (k % 2)), 40 - 6 * k, th["accent"] if k % 2 else th["accent2"], opacity=0.18)
    cols, rows = 4, 6
    cw_, chh_ = (WS_CW - 12) / cols, (WS_CH - 64 - 34 - 8) / rows
    sz = min(cw_, chh_) * 0.72
    apps = WS_APPS.get(nm, [])
    for k, a in enumerate(apps[:6]):
        r_, c_ = (k // cols) + (2 if k >= 4 else 0), k % cols
        cx = 6 + c_ * cw_ + (cw_ - sz) / 2; cy = 64 + r_ * chh_ + (chh_ - sz) / 2
        b.rect(g, cx, cy, sz, sz, app_fill(th, a), sz / 4)
    for k in range(4):   # this workspace's own dock (folders draw 2 × 2)
        cx = 6 + k * cw_ + (cw_ - sz) / 2; cy = WS_CH - 8 - 34 + (34 - sz) / 2
        b.rect(g, cx, cy, sz, sz, th["surface"], sz / 3)
        for q in range(4): b.rect(g, cx + 1 + (q % 2) * (sz / 2), cy + 1 + (q // 2) * (sz / 2), sz / 2 - 2, sz / 2 - 2, app_fill(th, apps[(k + q) % len(apps)] if apps else "x"), 2)
    if rename:   # renaming: the name chip shows the typed name with an accent ring (the field is in the sheet)
        b.rect(g, 8, 8, len(nm) * 7.4 + 16, 28, th["surface"], 8, stroke=th["accent"], sw=2)
        tt(b, g, nm, 16, 14, WS_CW - 60, BODY, 12, th["text"])
        kebab(b, g, th, WS_CW - 24, 24)
    else:
        tt(b, g, nm, 12, 16, WS_CW - 60, BODY, 12, th["text"])
        kebab(b, g, th, WS_CW - 24, 24)
        if default:
            b.rect(g, 12, 40, 58, 20, th["surface"], 10)
            b.text(g, "Default", 12, 43, BODY, 10.5, th["text"], w=58, align="center")
    return th


def ws_fab(b, f, t, label="New workspace"):
    """FAB · Standard (as on Feed): New workspace, bottom-right above the command bar."""
    fx_, fy_ = W - 16 - 56, H - 48 - 72 - 56
    b.rect(f, fx_, fy_, 56, 56, t["accent"], icon_r(t, 56), name=f"FAB · {label}")
    b.path(f, [(fx_ + 28, fy_ + 18), (fx_ + 28, fy_ + 38)], t["bg"], 2.4); b.path(f, [(fx_ + 18, fy_ + 28), (fx_ + 38, fy_ + 28)], t["bg"], 2.4)


WS_MENU_ROWS = ["Rename", "Set as default", "Move left", "Move right", "Delete…"]


def ws_editor(b, name, x, y, menu=False, confirm=None, drag=False, rename=False):
    t = THEMES[name]
    f = b.frame(f"Edit workspaces · {name}", x, y, W, H, t["bg"], clip=True)
    st_title(b, f, t, "Edit workspaces", y=64)
    tt(b, f, "Drag to shuffle · More for options", 24, 112, W - 48, BODY, 12, t["dim"])
    ox = (W - 2 * WS_CW - 12) / 2
    pos = [(ox, 144), (ox + WS_CW + 12, 144), (ox, 144 + WS_CH + 14)]
    order = [("Home", True), ("Work", False), ("Play", False)]
    for k, (nm_, dflt) in enumerate(order):
        if drag and k == 2: continue
        ws_mock(b, f, t, *pos[k], nm_, default=dflt)
    tag = "Edit workspaces"
    if drag:   # Play lifted over Work; the drop cursor sits on Work's left (moving back lands before it)
        b.rect(f, pos[1][0] - 8, pos[1][1] + 8, 4, WS_CH - 16, t["accent"], 2, name="drop cursor")
        ws_mock(b, f, t, pos[1][0] + 30, pos[1][1] + 40, "Play", lift=True)
        tag += " · drag (drop cursor)"
        note(b, f, t, 0, 0, W, "Long-press a card to lift it (6 dp up, text shadow, drawn over the others). An accent drop cursor (4 dp bar) shows where it lands: before the target when moving back, after it when moving on. Release drops it; the others FLIP into place.")
    ws_fab(b, f, t)
    if menu:
        b.ell(f, pos[1][0] + WS_CW - 24, pos[1][1] + 24, 20, t["muted"], opacity=0.8)
        ws_menu(b, f, t, W - 16 - 236, pos[1][1] + 48, [("Rename", "ok"), ("Set as default", "ok"), ("Move left", "ok"), ("Move right", "off"), ("Delete…", "danger")])
        tag += " · ⋮ menu"
        note(b, f, t, 0, 0, W, "⋮ holds every action: Rename, Set as default, Move left, Move right, Delete… (literal labels; ones that can't run sit at 38 %). A context card anchored under ⋮ and kept on screen; it rises 4 dp and fades; a tap outside closes it.")
    elif rename:
        ws_rename_sheet(b, f, t)
        tag += " · rename (sheet)"
        note(b, f, t, 0, 0, W, "Tap a card's name, or ⋮ → Rename: the standard Sheet rises over the keyboard with the standard boxed text field (name selected), then Cancel and Rename. The ✓ key submits; scrim or Back cancels. The card's name chip shows the typed name live.")
    elif confirm is not None:
        ws_confirm_sheet(b, f, t, confirm)
        tag += " · delete workspace (confirm)"
        note(b, f, t, 0, 0, W, "⋮ → Delete… opens confirm_sheet: 'Ditch Work?', 'Its apps hang back in the drawer.', Cancel and Remove (danger). Remove deletes the workspace and its look; the card's slot closes.")
    elif not drag and not rename:
        note(b, f, t, 0, 0, W, "Each card is that workspace's home screen in miniature: the phone's aspect, its own wallpaper, colours, home grid and dock. Cards wrap into a grid. Every action lives behind ⋮; + is the FAB. A new workspace copies the shown workspace's look (theme, colours, icons, wallpaper).")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · {tag}")
    return f


def doc_head(b, f, t, x, y, w, title, body):
    b.text(f, title, x, y, SUBF, 26, t["text"], w=w)
    b.text(f, body, x, y + 44, BODY, 12, t["text"], w=w)


def ws_states(b, x, y):
    tl, td = THEMES["Tang Light"], THEMES["Tang Dark"]
    cellw, CAP = WS_CW + 48, 70
    cells = [("default", "Default · 2.5 accent ring and a 'Default' badge under the name.", tl),
             ("other", "Other workspace · 1.5 text ring; its own look and dock.", tl),
             ("rename", "Renaming · the name chip gets an accent ring and shows the typed name; the field lives in the Rename workspace sheet.", tl),
             ("lift", "Dragged · lifted 6 dp with a text shadow, drawn over the others.", tl),
             ("system", "System wallpaper Tang can't read · says so instead of a blank card.", tl),
             ("dark", "Tang Dark ring and shadow around the same card.", td)]
    fh = 40 + WS_CH + 24 + CAP + 40
    f = b.frame("Edit workspaces · states", x, y, 320 + len(cells) * (cellw + 20), fh + 260, "#FBF6EE", clip=True)
    doc_head(b, f, tl, 32, 32, 256, "Workspace card",
             "One card per workspace: a miniature of its home screen at the phone's aspect, with its own wallpaper, colours, grid and dock. Name and ⋮ on top; ⋮ holds Rename, Set as default, Move left, Move right, Delete…. Cards wrap into a grid; + is the FAB.")
    for k, (kd, cap_, t) in enumerate(cells):
        x0 = 320 + k * (cellw + 20); y0 = 40
        b.rect(f, x0, y0, cellw, WS_CH + 24 + 12, t["bg"], 24)
        cx, cy = x0 + 24, y0 + 18
        if kd == "default": ws_mock(b, f, t, cx, cy, "Home", default=True)
        elif kd == "other": ws_mock(b, f, t, cx, cy, "Work")
        elif kd == "rename": ws_mock(b, f, t, cx, cy, "Wor", look="Steel", rename=True)
        elif kd == "lift": ws_mock(b, f, t, cx, cy, "Play", lift=True)
        elif kd == "system": ws_mock(b, f, t, cx, cy, "Work", system=True)
        else: ws_mock(b, f, t, cx, cy, "Home", default=True)
        b.text(f, cap_, x0, y0 + WS_CH + 50, BODY, 11, tl["dim"], w=cellw)
    b.text(f, "Menu (⋮)", 320, fh, SUBF, 20, tl["text"])
    ws_menu(b, f, tl, 320, fh + 40, [("Rename", "ok"), ("Set as default", "off"), ("Move left", "off"), ("Move right", "ok"), ("Delete…", "off")], w=236)
    b.text(f, "On the default, leftmost card: Set as default, Move left and Delete… sit at 38 % (a11y disabled), never hidden.", 580, fh + 48, BODY, 11, tl["text"], w=360)
    b.text(f, "Motion: ⋮ menu rises 4 dp and fades; Default badge fades with the default; rename cross-fades name ↔ field; dropped cards FLIP into place; a deleted card's slot closes.", 580, fh + 110, BODY, 11, tl["text"], w=360)
    return f


def wp_picker_phone(b, name, x, y):
    """Theme presets sheet with the remix header (replaces the old p5_theme_picker swatch grid)."""
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.45, name="scrim")
    top = 92
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    b.text(f, "Work · look", 24, top + 24, SUBF, 22, t["text"])
    b.text(f, "Themes are presets: slap one on, then remix the thang", 24, top + 58, BODY, 11.5, t["dim"], w=W - 48)
    hy = top + 100
    b.rect(f, 16, hy, W - 32, 136, t["bg"], 18, stroke=t["accent"], sw=1.5)
    ws_badge(b, f, t, 32, hy + 14, "Stone, remixed", "remixed")
    b.text(f, "You changed the thang, it's your own gang", 32, hy + 46, BODY, 12, t["text"], w=W - 64)
    bw = (W - 32 - 32 - 12) / 2
    b.rect(f, 32, hy + 82, bw, 40, t["text"], 20); b.text(f, "Restore preset", 32, hy + 94, SUBF, 12, t["bg"], w=bw, align="center")
    b.rect(f, 32 + bw + 12, hy + 82, bw, 40, "none", 20, stroke=t["text"], sw=1.5); b.text(f, "Unlink preset", 32 + bw + 12, hy + 94, SUBF, 12, t["text"], w=bw, align="center")
    # preset strip
    py = hy + 156
    b.text(f, "PRESETS", 24, py, BODY, 10, t["dim"], ls=2)
    for i, nm_ in enumerate(("Stone", "Wood", "Steel", "Craft", "Tang")):
        th = real_theme(f"{nm_} {t['mode'].title()}")
        px = 24 + i * 74
        b.rect(f, px, py + 22, 60, 60, th["accent"], icon_r(t, 60), stroke=t["text"] if nm_ == "Stone" else None, sw=2.5)
        b.ell(f, px + 42, py + 62, 9, th["accent2"])
        b.text(f, nm_, px - 6, py + 88, BODY, 11, t["text"], w=72, align="center")
    # look rows
    ly = py + 124
    b.text(f, "Look · each bit on its own, no gang-up", 24, ly, BODY, 12, t["dim"], w=W - 48)
    ly += 26
    for ttl, val, sw_ in (("Wallpaper", "The preset's own · 3 of 4", None), ("Colours", "From the wallpaper (bang!)", None),
                          ("Icons", "Tinted · Bevel · swap 'em from Home › Icons", None), ("Lock screen", "Hang it on the lock screen", False)):
        ly += ws_row(b, f, t, 8, ly, W - 16, ttl, val, sw_=sw_)
    b.rect(f, 24, ly + 10, W - 48, 44, "none", 22, stroke=t["text"], sw=1.5)
    b.text(f, "Next background", 24, ly + 22, SUBF, 15, t["text"], w=W - 48, align="center")
    gbar(b, f, t)
    note(b, f, t, 0, 0, W, "The header replaces the swatch grid: badge + one line say where the look stands; the two buttons only show when a preset is behind it. Applying a preset toasts 'Preset slapped on. Undo if you want your old thang'.")
    theme_tag(b, f, t, f"{name} · Theme presets · remix header")
    return f


def wp_headers(b, x, y):
    tl = THEMES["Tang Light"]
    FW, FH = 760, 600
    f = b.frame("Theme presets · remix headers", x, y, FW, FH, "#FBF6EE", clip=True)
    doc_head(b, f, tl, 32, 32, 256, "Remix header", "Top of the look sheet for a workspace. Exactly one of four states shows; switching fades through (out, then in) with a 4 dp rise. Badge copy matches the workspace card: preset name, '‹preset›, remixed', 'Your own thang', 'Default thang'.")
    # rows paired by content: badge-only states, then badge + line states; each cell fits its content
    rows_ = [[("Stone", "preset", None, "Applied · preset as shipped"),
              ("Your own thang", "own", None, "Your own · no preset behind it")],
             [("Stone, remixed", "remixed", "You changed the thang, it's your own gang", "Remixed · two buttons: Restore preset / Unlink preset"),
              ("Default thang", "default", "Touch anything below and this workspace forks its own thang", "Riding the default gang · follows the default workspace")]]
    y0 = 40
    for row in rows_:
        h_ = 52 if row[0][2] is None else 100
        for i, (bd, kd, sub, cap_) in enumerate(row):
            x0 = 320 + i * 216
            b.rect(f, x0, y0, 200, h_, tl["surface"], 18)
            ws_badge(b, f, tl, x0 + 14, y0 + 14, bd, kd)
            if sub: b.text(f, sub, x0 + 14, y0 + 48, BODY, 11, tl["text"], w=172)
            b.text(f, cap_, x0, y0 + h_ + 8, BODY, 10.5, tl["dim"], w=200)
        y0 += h_ + 8 + 48 + 16
    my = y0 + 8
    b.text(f, "Header change · fade-through + 4 dp rise, fx.fade (200 ms, smoothstep): old out over 0–50 %, new in over 50–100 %", 32, my, SUBF, 16, tl["text"], w=FW - 64)
    my += 24
    for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
        x0 = 32 + k * 176; y0 = my + 40
        o_out = round(max(0.0, 1 - 2 * p), 2); o_in = round(max(0.0, 2 * p - 1), 2)
        b.rect(f, x0, y0, 160, 120, tl["surface"], 16)
        if o_out > 0: ws_badge(b, f, tl, x0 + 12, y0 + 20 - 8 * p, "Stone", "preset", op=o_out)
        if o_in > 0:
            ws_badge(b, f, tl, x0 + 12, y0 + 20 + 4 * (1 - p), "Stone, remixed", "remixed", op=o_in)
            b._add({"type": "text", "parent": f, "x": x0 + 12, "y": y0 + 56 + 4 * (1 - p), "text": "You changed the thang, it's your own gang", "width": 136,
                    "props": dict(BODY, fontSize=10, fill=tl["text"], opacity=o_in, textAutoResize="height")})
        b.text(f, f"{int(p * 100)} % · out {o_out:.2f} · in {o_in:.2f}", x0, y0 + 128, BODY, 9.5, tl["dim"], w=160, align="center")
    return f


def ws_mini_editor(b, c, t, dx, op):
    b.path(c, [(10 + dx, 24), (18 + dx, 24)], t["text"], 1.6, opacity=op)
    b.rect(c, 8 + dx, 36, 80, 12, t["text"], 4, opacity=op)
    b.rect(c, 8 + dx, 58, 96, 104, t["bg"], 8, stroke=t["text"], sw=1, opacity=op)
    b.rect(c, 14 + dx, 64, 14, 14, t["accent"], 4, opacity=op); b.rect(c, 32 + dx, 66, 40, 5, t["text"], 2, opacity=op)
    for k in range(4): b.rect(c, 14 + dx, 88 + k * 18, 60, 4, t["dim"], 2, opacity=op)
    for k in range(2): b.rect(c, 8 + dx, 170 + k * 22, 96, 18, t["bg"], 6, stroke=t["text"], sw=1, opacity=op)


def ws_mini_settings(b, c, t, dx, op):
    b.path(c, [(10 + dx, 24), (18 + dx, 24)], t["text"], 1.6, opacity=op)
    b.rect(c, 8 + dx, 36, 64, 10, t["text"], 4, opacity=op)
    for k in range(3): b.rect(c, 8 + dx + k * 34, 58, 30, 40, t["bg"], 6, opacity=op)
    for k in range(2):
        yy = 112 + k * 26
        b.rect(c, 8 + dx, yy, 64, 5, t["text"], 2, opacity=op); b.rect(c, 8 + dx, yy + 8, 48, 3, t["dim"], 1.5, opacity=op)
    b.rect(c, 8 + dx, 112, 96, 18, t["accent"], 5, opacity=0.25 * (op or 1), name="pressed row")


def ws_sheet_frame(b, f, t, sh_h, frac=1.0, kb=0):
    """Sheet (component): scrim, surface with r24 top and a 2 dp text edge, grabber. Returns the sheet's top y."""
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.4 * frac, name="scrim")
    sy = H - kb - sh_h * frac
    b.rect(f, 0, sy, W, sh_h + kb + 32, t["surface"], (24, 24, 0, 0), stroke=t["text"], sw=2, opacity=frac if frac < 1 else None, name="sheet")
    b.rect(f, W / 2 - 16, sy + 8, 32, 4, t["dim"], 2, name="grabber")
    return sy


def ws_buttons(b, f, t, y, go, danger=False):
    """Button · Outlined Split (Cancel) + Button · Filled Split (go; danger fill on deletes)."""
    bw = (W - 48 - 8) / 2
    b.rect(f, 24, y, bw, 48, "none", 24, stroke=t["text"], sw=1.5, name="Button · Outlined · Cancel")
    b.text(f, "Cancel", 24, y + 15, BODY, 14, t["text"], w=bw, align="center")
    b.rect(f, 24 + bw + 8, y, bw, 48, t["danger"] if danger else t["text"], 24, name=f"Button · Filled · {go}")
    b.text(f, go, 24 + bw + 8, y + 15, BODY, 14, t["on_danger"] if danger else t["bg"], w=bw, align="center")


def ws_confirm_sheet(b, f, t, frac=1.0, ws="Work"):
    """edit_view.rs confirm_sheet (DeleteWorkspace) on the standard Sheet: title, danger callout, Cancel + Remove workspace."""
    sy = ws_sheet_frame(b, f, t, 208, frac)
    b.text(f, f"Ditch {ws}?", 24, sy + 32, SUBF, 24, t["text"])
    b.rect(f, 24, sy + 76, W - 48, 48, "none", 12, stroke=t["danger"], sw=1.5, name="what gets deleted")
    ICONS["trash"](b, f, 36, sy + 88, t["danger"])
    b.text(f, "Its apps hang back in the drawer.", 72, sy + 92, BODY, 12, t["text"], w=W - 108)
    ws_buttons(b, f, t, sy + 136, "Remove workspace", danger=True)


def ws_rename_sheet(b, f, t, nm="Work"):
    """Rename workspace (edit_view.rs rename_sheet) on the standard Sheet, lifted over the keyboard:
    the standard boxed text field (name selected, focus ring) then Cancel + Rename; the ✓ key submits."""
    sy = ws_sheet_frame(b, f, t, 184, kb=270)
    keyboard(b, f, t, H - 270)
    b.text(f, "Rename workspace", 24, sy + 32, SUBF, 24, t["text"])
    b.rect(f, 24, sy + 72, W - 48, 48, t["muted"], 12, stroke=t["text"], sw=2, name="Text field · Boxed · Focused")
    b.rect(f, 38, sy + 86, len(nm) * 8.2, 20, t["accent"], 3, opacity=0.3, name="selection")
    b.text(f, nm, 40, sy + 87, BODY, 14, t["text"])
    ws_buttons(b, f, t, sy + 132, "Rename")


def ws_confirm_motion(b, name, x, y):
    t = THEMES[name]
    f = b.frame(f"Ditch workspace · motion · {name}", x, y, W, H, t["surface"], clip=True)
    b.text(f, "DELETE WORKSPACE · CONFIRM", 24, 44, BODY, 10, t["dim"]); b.text(f, "Sheet slides up, scrim fades in", 24, 60, SUBF, 20, t["text"], w=W - 48)
    for k, (fr_, ms) in enumerate(((0.0, 0), (0.45, 90), (0.85, 180), (1.0, 260))):
        ox = 24 + (k % 2) * ((W - 48) / 2 + 8); oy = 120 + (k // 2) * 330
        cw, chh = (W - 48) / 2 - 8, 300
        c = b.frame(f"confirm {ms} ms", ox, oy, cw, chh, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
        b.rect(c, 0, 0, cw, chh, t["text"], opacity=0.28 * fr_)
        sh = 120; sy = chh - sh * fr_
        if fr_ > 0:
            b.rect(c, 0, sy, cw, sh + 20, t["surface"], 14, stroke=t["text"], sw=1.5, opacity=fr_)
            b.text(c, "Ditch Work?", 12, sy + 14, SUBF, 13, t["text"])
            b.rect(c, cw - 12 - 56, sy + 64, 56, 26, t["danger"], 13); b.rect(c, cw - 12 - 120, sy + 64, 56, 26, t["muted"], 13)
        b.rect(c, 0, 0, cw, chh, "none", 12, stroke=t["text"], sw=1.2)
        b.text(f, f"{ms} ms", ox, oy + chh + 6, BODY, 10.5, t["dim"])
    b.text(f, "Enter: sheet rises from the bottom edge and fades in, 260 ms ease-out; scrim 0 → 28 %. Exit (Cancel, scrim, Back): the same path reversed in 200 ms. Remove: the sheet drops while the Work card folds shut (height + alpha) and the list closes the gap; nothing pops.",
           24, 120 + 2 * 330 + 30, BODY, 11, t["text"], w=W - 48)
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · Ditch workspace motion")
    return f


def ws_motion(b, x, y):
    t = THEMES["Tang Light"]
    FW = 24 + 4 * 112 + 3 * 12 + 24
    f = b.frame("Settings → Edit workspaces · motion", x, y, FW, 760, "#FBF6EE", clip=True)
    b.text(f, "SETTINGS · WORKSPACES → EDIT WORKSPACES", 24, 32, BODY, 10, t["dim"])
    b.text(f, "Shared axis X, no cut", 24, 48, SUBF, 24, t["text"])
    cw, ch = 112, 220
    for row, (lab, back) in enumerate((("Enter: tap 'Edit workspaces'", False), ("Exit: ← or system back returns to Settings", True))):
        oy = 104 + row * (ch + 64)
        b.text(f, lab, 24, oy, BODY, 12, t["text"])
        for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
            q = 1 - p if back else p
            cx = 24 + k * (cw + 12); cy = oy + 24
            c = b.frame(f"p {int(q * 100)} %", cx, cy, cw, ch, t["surface"], parent=f, clip=True, radii=(12, 12, 12, 12))
            b.rect(c, 0, 0, cw, ch, "none", 12, stroke=t["text"], sw=1.5)
            ws_mini_settings(b, c, t, -q * 0.3 * cw, max(0.0, 1 - q))
            ws_mini_editor(b, c, t, (1 - q) * 0.3 * cw, max(0.0, q))
            b.text(f, f"{int(p * 100)} %  ·  p = {q:.2f}", cx, cy + ch + 8, BODY, 10, t["dim"], w=cw, align="center")
    s_ = ("One spring level p drives both: Settings slides left by p · 30 % and fades out while the editor comes in from the right; "
          "back runs it in reverse and Settings returns on the Workspaces subpage, scroll kept. Today the app closes Settings and opens the editor with a cut; this is the target. Reduce motion: cross-fade only.")
    b.text(f, s_, 24, 104 + 2 * (ch + 64), BODY, 11, t["text"], w=FW - 48)
    return f



# ---- G8 Calendars flow (crates/app/src/calendars_view.rs + tang_core::calendar) ----
CAL_DOTS = ["#E8590C", "#2B8A3E", "#1971C2", "#AE3EC9", "#F08C00"]
CAL_DEV = [("Personal", "you@gmail.com", 0, True), ("Work", "you@company.com · Exchange", 2, True), ("Holidays in US", "you@gmail.com", 4, False)]
CAL_LINK = [("Proton", "Synced 12 min ago, bang", 3, True), ("Climbing gym", "Synced 2 h ago, bang", 1, True)]


def cal_row(b, f, t, y, dot, title, sub, on=None, more=False, danger=False):
    """Calendar row: colour dot, title, one-line sub, trailing visibility switch (and ⋮ for link calendars)."""
    h = 64
    rw = W - 24 - (48 if more else 0)
    if dot is not None: b.ell(f, 34, y + 32, 7, CAL_DOTS[dot])
    tx = 56 if dot is not None else 24
    tt(b, f, title, tx, y + 12, rw - tx - 56, SUBF, 16, t["text"])
    tt(b, f, sub, tx, y + 36, rw - tx - 56, BODY, 12, t["danger"] if danger else t["dim"])
    if on is not None: toggle(b, f, t, rw - 40, y + 22, on)
    if more:
        for k in range(3): b.ell(f, W - 36, y + 22 + k * 9, 2.5, t["text"])
    return y + h


def cal_link_row(b, f, t, y, title, desc, value, accent=True):
    return st_value_row(b, f, t, y, title, desc, value, accent=accent)


def cal_foot(b, f, t, y):
    b.text(f, "Your calendars stay on this phone. Links are locked in the Keystore — no cloud thang.", 24, y, BODY, 11, t["dim"], w=W - 48)


def cal_list(b, name, x, y, state="list"):
    lab = {"list": "list", "denied": "permission denied", "nodev": "nothin' synced", "empty": "no calendars"}[state]
    t, f = st_frame(b, f"Calendars · {lab}", name, x, y)
    st_subbar(b, f, t, "Calendars")
    b.text(f, "Calendars — the whole gang", 24, 92, DISP, 20, t["text"], w=W - 48)
    b.text(f, "Every calendar, one lowdown.", 24, 124, BODY, 12, t["dim"])
    yy = 152
    if state == "empty":
        cx, cy = W / 2, 290
        b.rect(f, cx - 44, cy - 40, 88, 84, t["muted"], 18, shadow=(t["accent"], 4, 4), name="bobbing calendar")
        b.rect(f, cx - 44, cy - 40, 88, 22, t["accent"], 18)
        b.rect(f, cx - 44, cy - 26, 88, 8, t["accent"], 0)
        for k in (-20, 20): b.rect(f, cx + k - 3, cy - 50, 6, 18, t["text"], 3)
        for r_ in range(2):
            for q in range(3): b.rect(f, cx - 28 + q * 22, cy - 6 + r_ * 20, 12, 12, t["dim"] if (r_, q) != (1, 1) else t["accent"], 3)
        b.text(f, "No calendars in the gang yet", 24, cy + 70, DISP, 20, t["text"], w=W - 48, align="center")
        b.text(f, "Add one and get this thang hangin'.", 24, cy + 104, BODY, 13, t["dim"], w=W - 48, align="center")
        yy = 430
        b.rect(f, 48, yy, W - 96, 48, t["accent"], 24)
        b.text(f, "Add a calendar", 48, yy + 13, SUBF, 16, t["bg"], w=W - 96, align="center")
        yy += 72
        yy = st_subhead(b, f, t, yy, "ON THIS PHONE")
        yy = st_banner(b, f, t, yy, "Let Tang peek at your calendars. Read-only. Google, Outlook, Samsung, DAVx⁵ — the whole shebang.", "Allow access")
    else:
        yy = st_subhead(b, f, t, yy, "ON THIS PHONE")
        if state == "denied":
            yy = st_banner(b, f, t, yy, "Let Tang peek at your calendars. Read-only. Google, Outlook, Samsung, DAVx⁵ — the whole shebang.", "Allow access")
        elif state == "nodev":
            b.rect(f, 16, yy, W - 32, 72, t["muted"], 16, opacity=0.6)
            b.text(f, "Nothin' synced on this phone", 32, yy + 12, SUBF, 15, t["text"], w=W - 64)
            b.text(f, "Add an account in Android Settings, or bring DAVx⁵ to the gang", 32, yy + 36, BODY, 11, t["dim"], w=W - 64)
            yy += 84
        else:
            for nm_, ac, d, on in CAL_DEV: yy = cal_row(b, f, t, yy, d, nm_, ac, on)
        yy = st_subhead(b, f, t, yy + 4, "LINKED BY URL")
        links = CAL_LINK if state != "denied" else CAL_LINK[:1]
        for i, (nm_, sub, d, on) in enumerate(links):
            bad = state == "nodev" and i == 1
            yy = cal_row(b, f, t, yy, d, nm_, "That link went bang: 404" if bad else sub, on, more=True, danger=bad)
        yy = st_subhead(b, f, t, yy + 4, "MORE")
        yy = cal_link_row(b, f, t, yy, "Add a calendar", "Proton, Google, Outlook, iCloud, Fastmail, Nextcloud, any ICS", "Add")
        yy = cal_link_row(b, f, t, yy, "Refresh calendar links", "Every 6 h on Wi-Fi, never when the battery's hangin' low", "Every 6 h", accent=False)
        b.text(f, "Synced 12 min ago, bang", 24, yy + 6, BODY, 12, t["accent"])
        cal_foot(b, f, t, yy + 30)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Calendars · {lab} · {name}")
    notes = {
        "list": "Target: Settings app bar + rows. Device and link calendars sit under subheaders; each row has its colour dot and a visibility switch (today a tap flips an \"On/Off\" text). Link rows add ⋮ (48 dp) → Edit link. The sync line uses ago(): \"Synced N min ago, bang\".",
        "denied": "Calendar permission not granted: the device group collapses to an accent banner with the code's copy and a \"Allow access\" button that asks Android for READ_CALENDAR. Link calendars still work without it.",
        "nodev": "Granted but no synced accounts: a muted info card (\"Nothin' synced on this phone\"). A broken link shows its error in danger colour in the sub-line (\"That link went bang: …\").",
        "empty": "No sources at all: the calendar glyph bobs (2 dp, 2.4 s ease-in-out loop; still under Reduce motion), Tang-voice title, then a primary \"Add a calendar\" button.",
    }
    note(b, f, t, 0, 0, W, notes[state])
    return f


PROVIDERS = [("Proton Calendar", "Paste a share link, bang"), ("Any ICS / webcal link", "Paste a share link, bang"),
             ("iCloud", "DAVx⁵ or a share link, your bang"), ("Fastmail", "DAVx⁵ or a share link, your bang"),
             ("Nextcloud · CalDAV", "DAVx⁵ or a share link, your bang"), ("Google", "Already synced on this phone thang"),
             ("Outlook · Exchange · 365", "Not synced yet — add the account in Settings, bang"), ("Samsung", "Not synced yet — add the account in Settings, bang")]


def cal_pick(b, name, x, y):
    t, f = st_frame(b, "Calendars · pick provider", name, x, y)
    st_subbar(b, f, t, "Add a calendar")
    b.text(f, "Pick your gang.", 24, 96, BODY, 13, t["dim"])
    yy = 124
    for k, (p, h) in enumerate(PROVIDERS):
        if k in (0, 2, 5): yy = st_subhead(b, f, t, yy, {0: "PASTE A LINK", 2: "DAVx⁵ OR A LINK", 5: "SYNCED ON THIS PHONE"}[k])
        yy = st_nav_row(b, f, t, yy - 4, p, h)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Calendars · pick provider · {name}")
    note(b, f, t, 0, 0, W, "Provider::ALL as nav rows: label + pick_hint() as the sub-line, chevron. Target groups them by path (link, DAVx⁵ or link, device). Opens the provider page with shared axis X.")
    return f


def cal_field(b, f, t, y, text_, ph, focus=False, err=None, dim=False):
    col = t["accent2"] if err else (t["accent"] if focus else t["dim"])
    b.rect(f, 24, y, W - 48, 52, t["muted"], 12, stroke=col, sw=2, opacity=0.6 if dim else None)
    tt(b, f, (text_ + ("▏" if focus else "")) if text_ else ph, 40, y + 16, W - 80, BODY, 14, t["text"] if text_ else t["dim"])
    if err:
        b.text(f, err, 28, y + 58, BODY, 12, t["accent2"], w=W - 56); return y + 58 + 16 * (1 + len(err) // 44) + 8
    return y + 64


HOW = {
    "proton": ("Proton Calendar", "Proton keeps your calendar end-to-end encrypted, so there's no direct hookup. In Proton Calendar: Settings → Calendars → "
               "Share via link → Full view, copy it and paste it here. Heads up: anyone with that link can read the calendar. Tang locks it in the Keystore and keeps it on this phone."),
    "icloud": ("iCloud", "Full sync: DAVx⁵ with an Apple app password (best bang). Or in iCloud Calendar share it as a Public Calendar and paste that link — read-only, anyone with it can peek."),
    "google": ("Google", "Already on your phone? Then it's already in the gang. Add the Google account in Android Settings → Passwords & accounts, and its calendars land below."),
}


def cal_provider(b, name, x, y, state="filled", prov="proton"):
    lab = {"filled": "add link", "error": "add link · error", "busy": "add link · busy"}[state]
    if prov == "icloud": lab = "iCloud · DAVx⁵ or link"
    if prov == "google": lab = "Google · on this phone"
    t, f = st_frame(b, f"Calendars · {lab}", name, x, y)
    title, how = HOW[prov]
    st_subbar(b, f, t, title)
    b.text(f, "Here's how it hangs.", 24, 96, BODY, 13, t["dim"])
    b.text(f, how, 24, 124, BODY, 12.5, t["text"], w=W - 48)
    yy = 124 + 17 * (1 + len(how) // 50) + 20
    if prov == "google":
        yy = st_nav_row(b, f, t, yy, "Back to the gang list", "Your synced calendars hang out there")
        gbar(b, f, t)
        theme_tag(b, f, t, f"Calendars · {lab} · {name}")
        note(b, f, t, 0, 0, W, "Device path (Google, Outlook · Exchange · 365, Samsung): how() text, no form. One nav row back to the list, where the account's calendars appear under On this phone. Shared axis X back.")
        return f
    if prov == "icloud":
        yy = cal_link_row(b, f, t, yy - 8, "Get DAVx⁵ (full two-way sync)", "Free, open source. Your calendars then show up under On this phone.", "Open")
        yy = st_subhead(b, f, t, yy + 4, "OR PASTE A PUBLIC LINK")
    b.text(f, "Link", 28, yy, BODY, 11, t["dim"]); yy += 18
    err = "That link's plain http. Only https links hang here." if state == "error" else None
    url = "calendar.proton.me/••••••" if state != "error" else "http://calendar.proton.me/api/calendar/v1/url/zQ"
    if prov == "icloud": url = ""
    yy = cal_field(b, f, t, yy, url, "https:// or webcal:// link", focus=state == "error", err=err, dim=state == "busy")
    b.text(f, "Name", 28, yy, BODY, 11, t["dim"]); yy += 18
    yy = cal_field(b, f, t, yy, ("Proton" if state != "error" else "") if prov == "proton" else "", "Name it (optional, no pang)", focus=state == "filled", dim=state == "busy")
    yy += 8
    busy = state == "busy"
    b.rect(f, 24, yy, W - 48, 48, t["muted"] if busy else t["accent"], 24, shadow=None if busy else (t["text"], 3, 3))
    if busy:
        b.ell(f, W / 2 - 66, yy + 24, 8, "none", stroke=t["text"], sw=2.5)
        b.rect(f, W / 2 - 66, yy + 14, 6, 6, t["muted"], 1)
    b.text(f, "Adding…" if busy else "Add calendar", 24, yy + 13, SUBF, 16, t["text"] if busy else t["bg"], w=W - 48, align="center")
    yy += 64
    b.text(f, "✓ key submits", 24, yy, BODY, 11, t["dim"], w=W - 48, align="center")
    if busy:
        b.text(f, "Fetchin' that thang…", 24, yy + 24, BODY, 12, t["accent"], w=W - 48, align="center")
    if state == "filled" and prov == "proton":   # keyboard up, ✓ key
        ky = H - 300
        b.rect(f, 0, ky, W, 300, t["muted"], 0)
        for r_ in range(3):
            for q in range(10 - r_):
                b.rect(f, 8 + r_ * 18 + q * 40, ky + 16 + r_ * 52, 34, 42, t["surface"], 8)
        b.rect(f, W - 84, ky + 172, 72, 42, t["accent"], 21, name="✓ key")
        b.path(f, [(W - 58, ky + 193), (W - 50, ky + 201), (W - 36, ky + 185)], t["bg"], 2.6)
        b.rect(f, 100, ky + 172, W - 200, 42, t["surface"], 8)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Calendars · {lab} · {name}")
    notes = {
        "filled": "Form: link field (masked to host/•••••• once you leave it — it's a secret), optional name, a visible \"Add calendar\" submit. ✓ key submits from either field (cal_submit).",
        "error": "normalize_url() rejects the link: its own copy (\"That link's plain http. Only https links hang here.\" / \"That ain't a link. Paste the whole https or webcal thang.\") sits inline under the field in danger colour, ring turns danger, focus stays. Fetch failures use \"That link went bang: {why}\" the same way. Today s.msg shows it in the status line.",
        "busy": "Busy: fields dim and lock, the button turns muted with a spinner and \"Adding…\" (a11y DISABLED), status \"Fetchin' that thang…\". Success returns to the list with \"Hooked up! N thangs this week\".",
    }
    if prov == "icloud": notes = {"filled": "DAVx⁵-or-link path (iCloud, Fastmail, Nextcloud): how() text, a \"Get DAVx⁵\" row (Open → davx5.com), then the same link form as Proton. Empty fields show the code's placeholders; the button stays visible, ✓ key submits."}
    note(b, f, t, 0, 0, W, notes[state])
    return f


def cal_edit(b, name, x, y, confirm=False):
    lab = "edit link · remove confirm" if confirm else "edit link"
    t, f = st_frame(b, f"Calendars · {lab}", name, x, y)
    cal = "Work" if confirm else "Proton"
    st_subbar(b, f, t, cal)
    b.text(f, "Tweak this thang", 24, 96, BODY, 13, t["dim"])
    b.text(f, "Synced 12 min ago, bang · all good", 24, 118, BODY, 12, t["accent"])
    yy = 148
    yy = cal_row(b, f, t, yy, 3, "Show in the Lowdown", "4 thangs this week", True)
    yy = st_value_row(b, f, t, yy, "Name", "What the Lowdown calls it", cal)
    yy = st_value_row(b, f, t, yy, "Colour", "Dot on the Lowdown and the list", "")
    b.ell(f, W - 60, yy - 30, 9, CAL_DOTS[3])
    yy = st_subhead(b, f, t, yy + 4, "ACTIONS")
    yy = st_value_row(b, f, t, yy, "Refresh now", "One fetch, any network", "")
    tt(b, f, "Remove", 24, yy + 12, W - 48, SUBF, 16, t["danger"])
    b.text(f, "Link, key and cached events all go bang", 24, yy + 36, BODY, 12, t["dim"], w=W - 48)
    yy += 64
    if confirm:
        if sheet_instance(b, f, "Danger confirm", "Remove calendar", "Default"): pass
        else:
            top = H - 330
            sheet(b, f, t, top, "Kick Work out of the gang?", "Its events leave the Lowdown. The calendar on the server hangs on.")
    gbar(b, f, t)
    theme_tag(b, f, t, f"Calendars · {lab} · {name}")
    if confirm: note(b, f, t, 0, 0, W, "Remove opens an instance of Component · Sheet (Kind=Danger confirm, Use=Remove calendar) instead of the \"Tap again: kick it out\" double tap. Sheet rises 280 ms emphasized-decelerate over a 50 % scrim; Cancel or scrim tap slides it back down.")
    else: note(b, f, t, 0, 0, W, "Edit link (from ⋮): literal action rows — \"Refresh now\" (today \"Refresh it now, bang\") and \"Remove\" in danger colour. Status line keeps the voice. Visibility switch mirrors the list row.")
    return f


def sheet_instance(b, f, kind, use, state, scrim=0.4):
    """Scrim + an instance of Component · Sheet sitting on the frame's bottom edge. False when the library has no Sheet."""
    if "lib_instance" not in globals() or "Sheet" not in LIB: return False
    import comp_more as CM
    if scrim: b.rect(f, 0, 0, W, H, "#000000", 0, opacity=scrim, name="scrim")
    ref = lib_instance(b, f, "Sheet", 0, H - CM.sheet_height(kind, use, state))
    b.steps.append({"command": "instance.setProperties", "params": {"ids": [ref], "properties": {"Kind": kind, "Use": use, "State": state}}})
    return True


def cal_motion(b, x, y):
    t = THEMES["Tang Light"]
    FW = 24 + 4 * 112 + 3 * 12 + 24
    f = b.frame("Calendars · motion · Tang Light", x, y, FW, 760, "#FBF6EE", clip=True)
    b.text(f, "CALENDARS: LIST → ADD → PROVIDER, AND BACK", 24, 32, BODY, 10, t["dim"])
    b.text(f, "Shared axis X, no cut", 24, 48, SUBF, 24, t["text"])
    cw, ch = 112, 220
    for row, (lab, back) in enumerate((("Enter: tap 'Add a calendar' (and again for a provider)", False), ("Exit: ← or system back, one screen at a time", True))):
        oy = 104 + row * (ch + 64)
        b.text(f, lab, 24, oy, BODY, 12, t["text"])
        for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
            q = 1 - p if back else p
            cx = 24 + k * (cw + 12); cy = oy + 24
            c = b.frame(f"p {int(q * 100)} %", cx, cy, cw, ch, t["surface"], parent=f, clip=True, radii=(12, 12, 12, 12))
            b.rect(c, 0, 0, cw, ch, "none", 12, stroke=t["text"], sw=1.5)
            st_mini_top(b, c, t, -q * 0.3 * cw, max(0.0, 1 - q))
            st_mini_sub(b, c, t, (1 - q) * 0.3 * cw, max(0.0, q))
            b.text(f, f"{int(p * 100)} %  ·  p = {q:.2f}", cx, cy + ch + 8, BODY, 10, t["dim"], w=cw, align="center")
    s_ = ("One spring level p drives both screens: the leaving one slides p · 30 % left and fades, the new one comes in from the right. "
          "Busy → list after a successful add runs the same back motion; the new row folds in (height + alpha) and its dot scales from 0. Reduce motion: cross-fade.")
    b.text(f, s_, 24, 104 + 2 * (ch + 64), BODY, 11, t["text"], w=FW - 48)
    return f

# ================= Feed gaps: read aloud, settings hub, history, read your way, smart topics, reader edges, pull =================
def fg_frame(b, label_, name, x, y, h=H, fill="bg"):
    t = THEMES[name]
    f = b.frame(f"Feed · {label_} · {name}", x, y, W, h, t[fill], clip=True)
    return t, f


def fg_end(b, f, t, label_, name, note_=None, h=H):
    gbar(b, f, t, h)
    theme_tag(b, f, t, f"Feed · {label_} · {name}")
    if note_: note(b, f, t, 0, 0, W, note_)


def fg_lines(s_, cpl): return 1 + len(s_) // cpl


def fg_back(b, f, t, y=62):
    b.path(f, [(30, y), (20, y + 10), (30, y + 20)], t["text"], 2.2)


def fg_round(b, f, t, cx, cy, r=20, fill=None, stroke=True, op=None):
    b.ell(f, cx, cy, r, fill or t["surface"], stroke=t["text"] if stroke else None, sw=1.5, opacity=op)


def g_speaker(b, f, cx, cy, c, k=1.0, op=None):
    P_ = lambda a, b_: (cx + a * k, cy + b_ * k)
    b.path(f, [P_(-8, -3), P_(-4, -3), P_(1, -8), P_(1, 8), P_(-4, 3), P_(-8, 3)], c, 1.8, closed=True, opacity=op)
    b.path(f, [P_(4, -4), P_(6, 0), P_(4, 4)], c, 1.8, opacity=op)
    b.path(f, [P_(7, -7), P_(10, 0), P_(7, 7)], c, 1.8, opacity=op)


def g_aa(b, f, t, cx, cy, op=None):
    b.text(f, "Aa", cx - 14, cy - 10, SUBF, 15, t["text"], w=28, align="center")


def g_ext(b, f, cx, cy, c):
    b.path(f, [(cx - 2, cy - 7), (cx - 7, cy - 7), (cx - 7, cy + 7), (cx + 7, cy + 7), (cx + 7, cy + 2)], c, 1.8)
    b.path(f, [(cx, cy), (cx + 7, cy - 7)], c, 1.8); b.path(f, [(cx + 2, cy - 7), (cx + 7, cy - 7), (cx + 7, cy - 2)], c, 1.8)


def rd_header(b, f, t, speak="ready"):
    """Reader header: back · source · Aa (Read your way) · Read aloud · open in browser (all 40 dp round, 48 dp targets)."""
    fg_back(b, f, t, 58)
    fg_round(b, f, t, W - 136, 68); g_aa(b, f, t, W - 136, 68)
    dim = speak == "dim"
    on = speak == "on"
    fg_round(b, f, t, W - 88, 68, fill=t["accent"] if on else None, op=0.4 if dim else None)
    g_speaker(b, f, W - 89, 68, t["bg"] if on else t["text"], op=0.4 if dim else None)
    # Open in browser: 40 dp round ↗ like Aa / speaker; a11y label "Open in Vanadium" (FEED_READER_OPEN).
    ibtn(b, f, t, W - 40, 68, "open", kind="round", label="Open in Vanadium")


RD_SENT = ["Feeds never really left. They went quiet while the platforms got loud, and now the readers are back on the home screen.",
           "Tang reads the article on this phone, sentence by sentence, with the voice you pick.",
           "Nothing is sent to a cloud voice, and the text stays put while you listen.",
           "Scroll away and a pill offers to take you back to the sentence being read."]


def rd_body(b, f, t, y0, hl=None, top=None):
    """Article text as sentences (DM Mono 15, ~38 chars a line, 22 dp leading); sentence `hl` gets the 20 % accent tint."""
    yy = y0
    if top is None:
        b.text(f, "The quiet return of the RSS reader", 22, yy, SUBF, 24, t["text"], w=W - 44); yy += 70
        b.text(f, "Ars Technica · 2 h · 6 min read", 22, yy, BODY, 11.5, t["dim"]); yy += 30
    for k in range(3):
        for i, s_ in enumerate(RD_SENT):
            n = fg_lines(s_, 44); h_ = n * 16
            if hl == (k, i):
                b.rect(f, 16, yy - 4, W - 32, h_ + 8, t["accent"], 10, opacity=0.2, name="current sentence")
                b.rect(f, 16, yy - 4, 3, h_ + 8, t["accent"], 2)
            b.text(f, s_, 22, yy, BODY, 14, t["text"], w=W - 44)
            yy += h_ + 12
        yy += 10
    return yy


def rd_player(b, f, t, state="playing", idx=7, total=42, dy=0, op=None):
    """Docked read-aloud player: status + n of N, rate chip, close; prev · 48 dp play/pause · next; progress = idx / total."""
    x0, w0, h0 = 12, W - 24, 128
    y0 = H - 30 - h0 + dy
    pl = b.frame("read-aloud player", x0, y0, w0, h0, t["surface"], parent=f, clip=True, radii=(24, 24, 24, 24))
    if op is not None:
        for s_ in b.steps:
            if s_.get("as") == pl["$ref"]: s_["params"]["props"]["opacity"] = op
    b.rect(pl, 0, 0, w0, h0, "none", 24, stroke=t["text"], sw=2)
    b.rect(pl, 20, 14, w0 - 40, 4, t["muted"], 2, name="progress track")
    b.rect(pl, 20, 14, (w0 - 40) * idx / total, 4, t["accent"], 2, name="progress")
    st = "Readin' the thang" if state == "playing" else "Paused, hang on"
    tt(b, pl, st, 20, 30, w0 - 150, SUBF, 15, t["text"])
    b.text(pl, f"Sentence {idx} of {total}", 20, 52, BODY, 11.5, t["dim"])
    b.rect(pl, w0 - 118, 30, 54, 28, t["muted"], 14); b.text(pl, "1.2x", w0 - 118, 36, BODY, 12, t["text"], w=54, align="center")
    b.path(pl, [(w0 - 38, 36), (w0 - 26, 48)], t["text"], 2); b.path(pl, [(w0 - 26, 36), (w0 - 38, 48)], t["text"], 2)
    cx, cy = w0 / 2, 96
    for d in (-1, 1):   # previous / next sentence
        bx = cx + d * 72
        b.ell(pl, bx, cy, 20, t["muted"])
        if d < 0: b.rect(pl, bx - 8, cy - 7, 2.5, 14, t["text"], 1); b.path(pl, [(bx + 6, cy - 7), (bx - 4, cy), (bx + 6, cy + 7)], t["text"], 2, fill=t["text"], closed=True)
        else: b.rect(pl, bx + 6, cy - 7, 2.5, 14, t["text"], 1); b.path(pl, [(bx - 6, cy - 7), (bx + 4, cy), (bx - 6, cy + 7)], t["text"], 2, fill=t["text"], closed=True)
    b.ell(pl, cx, cy, 24, t["accent"], shadow=(t["text"], 2, 2))
    if state == "playing":
        b.rect(pl, cx - 7, cy - 9, 5, 18, t["bg"], 2); b.rect(pl, cx + 2, cy - 9, 5, 18, t["bg"], 2)
    else:
        b.path(pl, [(cx - 5, cy - 10), (cx + 9, cy), (cx - 5, cy + 10)], t["bg"], 2, fill=t["bg"], closed=True)
    return y0


def rd_follow(b, f, t, y):
    w0 = 176
    b.rect(f, W / 2 - w0 / 2, y, w0, 36, t["text"], 18, shadow=(t["accent"], 3, 3), name="follow pill")
    b.path(f, [(W / 2 - w0 / 2 + 22, y + 13), (W / 2 - w0 / 2 + 28, y + 21), (W / 2 - w0 / 2 + 34, y + 13)], t["bg"], 2)
    b.text(f, "Follow along", W / 2 - w0 / 2 + 44, y + 9, SUBF, 14, t["bg"])


def rd_speak(b, name, x, y, state):
    lab = {"idle": "read aloud · idle", "playing": "read aloud · playing", "paused": "read aloud · paused",
           "away": "read aloud · scrolled away", "novoice": "read aloud · no voice", "dim": "read aloud · voice not ready"}[state]
    t, f = fg_frame(b, f"reader · {lab.split(' · ')[1]}", name, x, y)
    rd_header(b, f, t, "on" if state in ("playing", "paused", "away") else ("dim" if state == "dim" else "ready"))
    body = b.frame("article (scrolls)", 0, 100, W, H - 100, "#00000000", parent=f, clip=True)
    if state == "away":
        rd_body(b, body, t, -40, hl=None, top=True)
    else:
        if state in ("idle", "dim", "novoice"): thumb(b, body, t, 20, 4, W - 40, 150, 3); y0 = 172
        else: y0 = 8
        rd_body(b, body, t, y0, hl=(0, 1) if state in ("playing", "paused") else None)
    if state in ("playing", "paused", "away"):
        py = rd_player(b, f, t, "paused" if state == "paused" else "playing", idx=7 if state != "away" else 9)
        if state == "away": rd_follow(b, f, t, py - 52)
    if state == "novoice":
        e = ws_danger(t); cy = H - 30 - 112
        b.rect(f, 12, cy, W - 24, 112, t["surface"], 24, stroke=e, sw=2, shadow=(e, 3, 3))
        b.ell(f, 40, cy + 30, 11, e); b.text(f, "!", 34, cy + 20, SUBF, 15, t["surface"], w=12, align="center")
        b.text(f, "No offline voice on this phone, dang. Add one in Android's text-to-speech settings.", 62, cy + 16, BODY, 12.5, t["text"], w=W - 24 - 62 - 40)
        b.path(f, [(W - 44, cy + 18), (W - 32, cy + 30)], t["text"], 2); b.path(f, [(W - 32, cy + 18), (W - 44, cy + 30)], t["text"], 2)
        b.text(f, "Voice settings", W - 24 - 150, cy + 80, SUBF, 14, t["accent"], w=136, align="right")
    notes = {
        "idle": "Reader header gets a Read aloud button (speaker, 40 dp round, 48 dp target) between Aa (Read your way) and Open in browser. Tap it to start at the first sentence; the player slides up.",
        "playing": "Docked player in Tang surface: status 'Readin' the thang · n of N', rate chip (same setting as Read aloud → Reading speed), ✕ Stop reading aloud; Previous sentence · 48 dp Play/Pause · Next sentence. A 4 dp bar shows sentence n / N. The sentence being read gets a 20 % accent tint and a 3 dp accent edge.",
        "paused": "Paused: status reads 'Paused, hang on', play shows ▶. The tint stays on the paused sentence. Headset, focus loss and the media notification pause it the same way.",
        "away": "Scrolled away from the current sentence: the 'Follow along' pill floats 16 dp above the player; tap scrolls back and the pill fades out (a11y: Follow along: scroll back to the sentence being read).",
        "novoice": "Engine error with no offline voice: the player gives way to an inline error card in danger colour with the code's copy, a 'Voice settings' text button (opens Android TTS settings) and ✕. Never a toast.",
        "dim": "Voice not ready (engine still binding): the Read aloud button is drawn at 40 % and not tappable; it fades to full once the engine reports ready.",
    }
    fg_end(b, f, t, f"reader · {lab.split(' · ')[1]}", name, notes[state])
    return f


def fg_strip_board(b, title, sub, name, x, y, h=H):
    t = THEMES[name]
    f = b.frame(f"Feed · {title} · {name}", x, y, W, h, t["surface"], clip=True)
    b.text(f, sub.upper(), 24, 44, BODY, 10, t["dim"]); b.text(f, title[:1].upper() + title[1:], 24, 60, SUBF, 22, t["text"], w=W - 48)
    return t, f


def rd_player_motion(b, name, x, y):
    t, f = fg_strip_board(b, "player motion", "read aloud · enter and exit", name, x, y)
    cw, ch = 84, 180
    for row, (lab, back) in enumerate((("Enter: tap Read aloud", False), ("Exit: ✕ or the article ends", True))):
        oy = 116 + row * (ch + 70)
        b.text(f, lab, 24, oy, BODY, 12, t["text"])
        for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
            q = 1 - p if back else p
            cx = 24 + k * (cw + 10); cy = oy + 24
            c = b.frame(f"p {int(q * 100)} %", cx, cy, cw, ch, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
            b.rect(c, 0, 0, cw, ch, "none", 12, stroke=t["text"], sw=1.5)
            for i in range(7): b.rect(c, 8, 12 + i * 14, cw - 16 - (i % 3) * 10, 5, t["dim"], 2, opacity=0.6)
            ph = 40; py = ch - 8 - ph + (1 - q) * (ph + 12)
            b.rect(c, 6, py, cw - 12, ph, t["surface"], 10, stroke=t["text"], sw=1.2, opacity=max(0.0, min(1.0, q * 1.4)))
            b.ell(c, cw / 2, py + 24, 8, t["accent"], opacity=max(0.0, min(1.0, q * 1.4)))
            b.text(f, f"{int(p * 240)} ms", cx, cy + ch + 8, BODY, 10, t["dim"], w=cw, align="center")
    s_ = ("Enter: the player rises from below the gesture bar (translate 100 % → 0, 240 ms, emphasized-decelerate) while it fades in over the first 70 %. "
          "Exit runs it back (200 ms, accelerate). The sentence tint cross-fades from one sentence to the next (120 ms); the follow pill scales 0.9 → 1 and fades. Reduce motion: fade only.")
    b.text(f, s_, 24, 116 + 2 * (ch + 70), BODY, 11, t["text"], w=W - 48)
    theme_tag(b, f, t, f"Feed · read aloud · player motion · {name}")
    return f


# ---- Read aloud settings ----
def fg_radio(b, f, t, x, cy, on):
    b.ell(f, x, cy, 10, "none", stroke=t["accent"] if on else t["dim"], sw=2)
    if on: b.ell(f, x, cy, 5, t["accent"])


def fg_chip_btn(b, f, t, x, y, label_, play=True, w=None):
    w = w or len(label_) * 8 + (40 if play else 26)
    b.rect(f, x, y, w, 32, "none", 16, stroke=t["text"], sw=1.5)
    if play: b.path(f, [(x + 14, y + 10), (x + 24, y + 16), (x + 14, y + 22)], t["text"], 1.6, fill=t["text"], closed=True)
    b.text(f, label_, x + (30 if play else 13), y + 8, BODY, 12, t["text"])
    return w


def ra_voice_row(b, f, t, y, title, sub, on):
    fg_radio(b, f, t, 36, y + 30, on)
    tt(b, f, title, 60, y + 12, W - 60 - 120, SUBF, 15, t["text"])
    tt(b, f, sub, 60, y + 34, W - 60 - 120, BODY, 11.5, t["dim"])
    ibtn(b, f, t, W - 40, y + 30, "play", kind="outlined", label="Preview voice")   # ▶, a11y "Preview voice"
    return y + 64


def fg_value_slider(b, f, t, y, title, desc, frac, val, lo, hi):
    tt(b, f, title, 24, y + 12, W - 140, SUBF, 16, t["text"])
    b.rect(f, W - 24 - 64, y + 8, 64, 28, t["muted"], 14); b.text(f, val, W - 24 - 64, y + 14, BODY, 12.5, t["text"], w=64, align="center")
    b.text(f, desc, 24, y + 38, BODY, 12, t["dim"], w=W - 48)
    ty = y + 82; x0, x1 = 32, W - 32; kx = x0 + (x1 - x0) * frac
    b.rect(f, x0, ty - 2, x1 - x0, 4, t["muted"], 2); b.rect(f, x0, ty - 2, kx - x0, 4, t["accent"], 2)
    b.ell(f, kx, ty, 10, t["accent"], shadow=(t["text"], 2, 2))
    b.text(f, lo, x0 - 8, ty + 14, BODY, 10, t["dim"]); b.text(f, hi, x1 - 52, ty + 14, BODY, 10, t["dim"], w=60, align="right")
    return y + 120


def ra_tang(b, f, t, y, state):
    """Tang voice section in one of its states. Returns the y after it."""
    e = ws_danger(t)
    if state == "unavailable":
        tt(b, f, "Tang voice", 24, y + 12, W - 48, SUBF, 16, t["dim"])
        b.text(f, "Neural voice download · not available yet", 24, y + 36, BODY, 12, t["dim"], w=W - 48)
        return y + 72
    if state == "downloading":
        tt(b, f, "Tang voice", 24, y + 12, W - 48, SUBF, 16, t["text"])
        b.text(f, "Downloadin' 23 MB of 64 MB", 24, y + 36, BODY, 12, t["dim"])
        b.text(f, "36 %", W - 24 - 60, y + 36, BODY, 12, t["accent"], w=60, align="right")
        b.rect(f, 24, y + 62, W - 48 - 52, 6, t["muted"], 3); b.rect(f, 24, y + 62, (W - 48 - 52) * 23 / 64, 6, t["accent"], 3)
        ibtn(b, f, t, W - 40, y + 65, "close", label="Cancel download")   # ✕ after the bar, a11y "Cancel download"
        return y + 96
    if state == "installed":
        tt(b, f, "Tang voice", 24, y + 12, W - 48, SUBF, 16, t["text"])
        b.text(f, "Installed, 64 MB · back to the phone voice", 24, y + 36, BODY, 12, t["dim"], w=W - 48)
        w_ = 220; b.rect(f, 24, y + 64, w_, 40, "none", 20, stroke=e, sw=1.5)
        b.text(f, "Delete the Tang voice", 24, y + 74, SUBF, 14, e, w=w_, align="center")
        return y + 120
    # available / metered / failed: the get button, errors inline under it
    tt(b, f, "Tang voice", 24, y + 12, W - 48, SUBF, 16, t["text"])
    b.text(f, "A neural voice that runs on this phone.", 24, y + 36, BODY, 12, t["dim"], w=W - 48)
    b.rect(f, 24, y + 62, W - 48, 44, t["accent"], 22)
    b.text(f, "Get the Tang voice (64 MB, Wi-Fi only)", 24, y + 74, SUBF, 14, t["bg"], w=W - 48, align="center")
    yy = y + 118
    if state in ("metered", "failed"):
        msg = "Wi-Fi only for this one, mang. Metered data stays unbanged." if state == "metered" else "That went bang: connection reset at 41 MB"
        b.ell(f, 32, yy + 8, 7, e); b.text(f, "!", 28, yy + 1, BODY, 10, t["surface"], w=8, align="center")
        b.text(f, msg, 46, yy, BODY, 12, e, w=W - 70); yy += 16 * fg_lines(msg, 42) + 12
    return yy


def ra_settings(b, name, x, y, state="list"):
    lab = {"list": "voice list", "loading": "loading voices"}[state]
    t, f = fg_frame(b, f"Read aloud · {lab}", name, x, y, fill="surface")
    st_subbar(b, f, t, "Read aloud")
    b.text(f, "Out loud, on this phone only, no cloud twang.", 24, 88, BODY, 12, t["dim"], w=W - 48)
    yy = st_subhead(b, f, t, 112, "VOICE OF THE GANG")
    if state == "loading":
        ra_voice_row(b, f, t, yy, "Phone's default voice", "Whatever the phone's set to", True); yy += 64
        b.text(f, "Loadin' the gang…", 60, yy + 6, BODY, 12, t["dim"])
        for k in range(3):
            b.ell(f, 36, yy + 52 + k * 56, 10, t["muted"])
            b.rect(f, 60, yy + 40 + k * 56, 170 - k * 24, 12, t["muted"], 6); b.rect(f, 60, yy + 58 + k * 56, 110, 8, t["muted"], 4, opacity=0.6)
        yy += 40 + 3 * 56
    else:
        for tl, sb, on in (("Phone's default voice", "Whatever the phone's set to", False), ("English (US)", "Phone voice · en-us-x-tpf", True),
                           ("English (UK)", "Phone voice · en-gb-x-gba", False), ("Deutsch", "Phone voice · de-de-x-deb", False)):
            yy = ra_voice_row(b, f, t, yy, tl, sb, on)
    yy = st_subhead(b, f, t, yy + 4, "PLAYBACK")
    yy = fg_value_slider(b, f, t, yy - 8, "Reading speed", "0.1x to 4x · the player changes this same one", 0.28, "1.2x", "0.1x", "4x")
    yy = st_switch_row(b, f, t, yy - 8, "Read code blocks aloud", "Off: skips them with a short cue", False)
    yy = st_subhead(b, f, t, yy + 4, "TANG VOICE")
    ra_tang(b, f, t, yy - 8, "available")
    notes = {"list": "Android-Settings grouped sections: VOICE OF THE GANG (radio rows, the picked one in accent, each with a trailing outlined ▶ icon button (48 dp, a11y \"Preview voice\") that speaks 'Dang! This is how I sound reading your thangs.'), PLAYBACK (speed slider with its value chip; the player's rate chip is the same setting), TANG VOICE (download). Changes apply live, no submit.",
             "loading": "Voices still loading from the engine: the default row is usable at once; the rest of the list is 3 skeleton rows under 'Loadin' the gang…', which cross-fade into the real rows (150 ms) when they land."}
    fg_end(b, f, t, f"Read aloud · {lab}", name, notes[state])
    return f


def ra_tang_states(b, name, x, y):
    t, f = fg_strip_board(b, "Tang voice states", "read aloud · tang voice section", name, x, y, h=1240)
    yy = 112
    for st_, lab in (("available", "Available"), ("downloading", "Downloading (determinate)"), ("installed", "Installed"),
                     ("unavailable", "Not available yet"), ("metered", "Metered network: inline error"), ("failed", "Download failed: inline error")):
        b.text(f, lab.upper(), 24, yy, BODY, 10, t["accent"]); yy += 10
        yy = ra_tang(b, f, t, yy, st_) + 8
        b.rect(f, 24, yy, W - 48, 1, t["dim"], opacity=0.4); yy += 20
    theme_tag(b, f, t, f"Feed · read aloud · Tang voice states · {name}")
    note(b, f, t, 0, 0, W, "Errors sit inline under the button in danger colour with a ! dot, never a toast; tapping Get again retries. The bar is determinate (bytes / total); the ✕ after it (48 dp, a11y \"Cancel download\") drops the partial file. Delete is an outlined danger button and returns to the phone voice.")
    return f


# ---- Feed settings hub ----
def fg_seg(b, f, t, x, y, w, opts, sel):
    """Segmented button, 48 dp; the picked segment is accent with a check set just left of its label."""
    sw_ = w / len(opts)
    b.rect(f, x, y, w, 48, "none", 24, stroke=t["text"], sw=1.5)
    for k, o in enumerate(opts):
        sx = x + k * sw_
        if k: b.rect(f, sx, y, 1.5, 48, t["text"])
        on = k == sel
        if on:
            rr = (24, 0, 0, 24) if k == 0 else ((0, 24, 24, 0) if k == len(opts) - 1 else (0, 0, 0, 0))
            b.frame(f"selected {o}", sx + 1, y + 1, sw_ - 2, 46, t["accent"], parent=f, clip=True, radii=rr)
        col = t["bg"] if on else t["text"]
        lw = len(o) * 9.2
        lx = sx + sw_ / 2 - lw / 2 + (10 if on else 0)
        if on: b.path(f, [(lx - 22, y + 24), (lx - 18, y + 28), (lx - 11, y + 19)], col, 2)
        b.text(f, o, lx, y + 14, SUBF, 15, col)


def fs_info_row(b, f, t, y, title, desc, action=None, enabled=True):
    tt(b, f, title, 24, y + 12, W - 140, SUBF, 16, t["text"])
    b.text(f, desc, 24, y + 36, BODY, 12, t["dim"], w=W - 130)
    if action: b.text(f, action, W - 24 - 90, y + 22, SUBF, 15, t["accent"] if enabled else t["dim"], w=90, align="right")
    return y + 44 + 16 * fg_lines(desc, 34)


def fs_hub(b, name, x, y, learned=True):
    lab = "speed learned" if learned else "speed default"
    t, f = fg_frame(b, f"settings · {lab}", name, x, y, h=1180, fill="surface")
    st_subbar(b, f, t, "Feed settings")
    b.text(f, "Stored on this phone only.", 24, 88, BODY, 12, t["dim"])
    yy = st_subhead(b, f, t, 112, "DISPLAY")
    yy = st_switch_row(b, f, t, yy - 8, "Mark read on scroll past", "Cards you scroll by turn read", True)
    tt(b, f, "Card size", 24, yy + 12, W - 48, SUBF, 16, t["text"])
    fg_seg(b, f, t, 24, yy + 44, W - 48, ["Large", "Compact"], 0)
    b.text(f, "Big photos", 24, yy + 100, BODY, 11, t["dim"], w=(W - 48) / 2, align="center")
    b.text(f, "Small thumbnails", 24 + (W - 48) / 2, yy + 100, BODY, 11, t["dim"], w=(W - 48) / 2, align="center")
    yy += 132
    b.rect(f, 24, yy, W - 48, 1, t["dim"], opacity=0.3)
    yy = st_subhead(b, f, t, yy + 4, "READING")
    yy = st_nav_row(b, f, t, yy - 8, "Reading", "Font, size, spacing and theme", "Tang mono")
    if learned: yy = fs_info_row(b, f, t, yy - 4, "Reading speed", "248 wpm · learned from 37 articles")
    else: yy = fs_info_row(b, f, t, yy - 4, "Reading speed", "230 wpm · a common average, not measured for you yet")
    yy = st_nav_row(b, f, t, yy - 8, "Reset reading speed", "Back to 230 wpm")
    b.rect(f, 24, yy, W - 48, 1, t["dim"], opacity=0.3)
    yy = st_subhead(b, f, t, yy + 4, "SMARTS")
    yy = st_nav_row(b, f, t, yy - 8, "Smart topics", "On · topics and More like this" if learned else "Off · opt-in model download")
    yy = st_nav_row(b, f, t, yy - 8, "Read aloud", "Voice, speed and the Tang voice", "Phone · 1.2x")
    yy = st_nav_row(b, f, t, yy - 8, "Your tags", "Weights −3 … +3")
    e = ws_danger(t)
    yy += 4
    b.text(f, "RESET", 24, yy + 12, BODY, 12, e); yy += 36
    rows = [("Clear articles", "Deletes stored articles; feeds fetch fresh ones"), ("Reset what Tang learned", "Forgets learned weights, tags and reading speed"),
            ("Reset the Feed completely", "Deletes feeds, articles, learning and Smart topics"), ("Turn the feed page off", "Feed slots are skipped; nothing runs in the background")]
    ch_ = len(rows) * 72 + 8
    b.rect(f, 16, yy, W - 32, ch_, e, 20, opacity=0.08); b.rect(f, 16, yy, W - 32, ch_, "none", 20, stroke=e, sw=1.5)
    for i, (a, d) in enumerate(rows):
        ry = yy + 4 + i * 72
        if i: b.rect(f, 32, ry, W - 64, 1, e, opacity=0.3)
        tt(b, f, a, 32, ry + 12, W - 100, SUBF, 16, e)
        b.text(f, d, 32, ry + 36, BODY, 11.5, t["dim"], w=W - 100)
        b.path(f, [(W - 44, ry + 26), (W - 37, ry + 34), (W - 44, ry + 42)], e, 2)
    note_ = ("Grouped like Android Settings: DISPLAY, READING, SMARTS, then a RESET danger zone (8 % danger tint, danger outline and labels). Card size is a 48 dp segmented button. "
             "Rows follow feed_view.rs feed_sheet_settings order. Reading speed is an info row, not tappable; the next row, 'Reset reading speed · Back to 230 wpm', sets it back. Each reset row opens the two-tap confirm (Tap again: …) before it acts.") if learned else \
            "Speed never measured: the row reads '230 wpm · a common average, not measured for you yet'; 'Reset reading speed' is still listed (the code always shows it; tapping it changes nothing). Smart topics shows its opt-in state."
    fg_end(b, f, t, f"settings · {lab}", name, note_, h=1180)
    return f


# ---- History ----
HIST = [("TODAY", [("The quiet return of the RSS reader", "Ars Technica", "09:41", 3), ("Europa Clipper completes its second gravity assist", "NASA Breaking News", "08:12", 11)]),
        ("YESTERDAY", [("A deep look at the new Rust-based Android graphics stack", "LWN.net", "21:30", None), ("Seventy years of supermarket typography", "Kottke", "18:05", 4),
                       ("How to build a solar-powered website", "Low-tech Magazine", "07:55", None)]),
        ("THU, NOV 28", [("Why every phone maker is rethinking the home screen", "The Verge", "22:14", 8), ("The case for boring technology", "Dan McKinley", "12:40", None)])]


def hist_row(b, f, t, y, title, src, when, seed):
    tw = W - 32 - 48 - (68 if seed else 0)
    b.text(f, title, 24, y + 10, SUBF, 14.5, t["dim"], w=tw)
    my = y + 10 + 20 * fg_lines(title, int(tw / 8.4)) + 4
    tt(b, f, f"{src} · {when}", 24, my, tw, BODY, 11, t["dim"])
    if seed: thumb(b, f, t, 24 + tw + 12, y + 10, 52, 52, seed, radii=(10, 10, 10, 10))
    return y + 72


def hist_rail(b, f, t, top, thumb_y, drag=False, day="Wed, Nov 27"):
    rx = W - 24
    b.rect(f, rx - 1, top, 2, H - 40 - top, t["dim"], 1, opacity=0.35, name="rail track")
    for lab, my in (("Dec", top + 6), ("Nov", top + 300), ("Oct", top + 560)):
        b.rect(f, rx - 6, my, 12, 2, t["dim"], 1); b.text(f, lab, rx - 44, my - 7, BODY, 10, t["dim"], w=32, align="right")
    th = 56 if drag else 44
    b.rect(f, rx - (6 if drag else 4), thumb_y, 12 if drag else 8, th, t["accent"], 6, name="rail thumb")
    if drag:
        bw, bh = 150, 48
        bx = rx - 22 - bw; by = thumb_y + th / 2 - bh / 2
        b.rect(f, bx, by, bw, bh, t["accent"], (24, 24, 6, 24), shadow=(t["text"], 3, 3), name="date bubble")
        b.text(f, day, bx, by + 13, SUBF, 16, t["bg"], w=bw, align="center")


def hist_page(b, name, x, y, state="list"):
    lab = {"list": "history", "drag": "history · rail drag", "empty": "history · empty"}[state]
    t, f = fg_frame(b, lab, name, x, y)
    fg_back(b, f, t, 58)
    b.text(f, "History", 46, 50, DISP, 26, t["text"])
    b.text(f, "Everythang you opened, newest first", 46, 92, BODY, 11.5, t["dim"])
    if state == "empty":
        cx, cy = W / 2, 330
        b.ell(f, cx, cy, 52, t["muted"], shadow=(t["accent"], 4, 4))
        b.ell(f, cx, cy, 30, "none", stroke=t["text"], sw=3)
        b.path(f, [(cx, cy - 18), (cx, cy), (cx + 13, cy + 8)], t["text"], 3)
        b.text(f, "Nothin' read yet.", 32, cy + 82, DISP, 22, t["text"], w=W - 64, align="center")
        b.text(f, "Open an article and it hangs out here, out of your feed.", 48, cy + 122, BODY, 13, t["dim"], w=W - 96, align="center")
        b.text(f, "Back to the feed", 32, cy + 184, SUBF, 16, t["accent"], w=W - 64, align="center")
        fg_end(b, f, t, lab, name, "Empty: centred clock glyph on a muted disc, the code's copy split into a Shrikhand title and a body line, and a 'Back to the feed' text button (48 dp tall). No rail when there is nothing to scroll.")
        return f
    top = 124
    lst = b.frame("history (scrolls)", 0, top, W - 48, H - 30 - top, "#00000000", parent=f, clip=True)
    yy = 0
    groups = HIST if state == "list" else [("WED, NOV 27", HIST[1][1]), ("TUE, NOV 26", HIST[0][1]), ("MON, NOV 25", HIST[2][1])]
    for g, rows in groups:
        b.text(lst, g, 24, yy + 14, BODY, 11, t["accent"]); b.rect(lst, 24, yy + 39, W - 96, 1, t["dim"], opacity=0.3); yy += 40
        for ti, src, when, seed in rows: yy = hist_row(b, lst, t, yy, ti, src, when, seed)
    # sticky header pinned at the top of the list
    stick = "TODAY" if state == "list" else "WED, NOV 27"
    b.rect(f, 0, top, W - 48, 40, t["bg"], name="sticky day header")
    b.text(f, stick, 24, top + 14, BODY, 11, t["accent"])
    b.rect(f, 24, top + 39, W - 96, 1, t["dim"], opacity=0.3)
    hist_rail(b, f, t, top + 8, top + 18 if state == "list" else top + 300, drag=state == "drag")
    notes = {"list": "Rows 72 dp: title in Righteous at text_dim (already read), 'source · opened time' in DM Mono, small thumb when the article had one. Day headers (Today, Yesterday, date, Earlier) are 40 dp Label style in accent and stick to the top while their rows scroll. Date rail 48 dp wide on the right with month marks; its thumb is the drawer fast-scroller's thumb.",
             "drag": "Rail mid-drag: the thumb widens 8 → 12 dp and the date bubble (accent, Righteous 16) scales in from the thumb (0.6 → 1, 150 ms, origin at the thumb) and names the day under the finger; the list jumps there and the sticky header follows. Lift: bubble fades out over 200 ms."}
    fg_end(b, f, t, lab, name, notes[state])
    return f


def hist_motion(b, name, x, y):
    t, f = fg_strip_board(b, "history rail bubble", "history · bubble in and out", name, x, y, h=560)
    for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
        cx = 24 + k * 94; cy = 120
        c = b.frame(f"p {int(p * 100)} %", cx, cy, 84, 220, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
        b.rect(c, 0, 0, 84, 220, "none", 12, stroke=t["text"], sw=1.5)
        b.rect(c, 72, 10, 2, 200, t["dim"], 1, opacity=0.4)
        b.rect(c, 69, 90, 8, 44 + 12 * p, t["accent"], 4)
        s = 0.6 + 0.4 * p; bw, bh = 56 * s, 22 * s
        if p > 0: b.rect(c, 64 - bw, 112 - bh / 2, bw, bh, t["accent"], 11 * s, opacity=p)
        b.text(f, f"{int(p * 150)} ms", cx, cy + 228, BODY, 10, t["dim"], w=84, align="center")
    b.text(f, "Touch the rail: the bubble scales 0.6 → 1 from the thumb and fades in (150 ms, decelerate); the thumb widens with it. Lift: the bubble fades out (200 ms) while the thumb narrows. Reduce motion: fade only.",
           24, 380, BODY, 11, t["text"], w=W - 48)
    theme_tag(b, f, t, f"Feed · history rail bubble · {name}")
    return f


# ---- Read your way ----
READ_THEMES = [("Wallpaper", None, None), ("Paper", "#FFFDF8", "#1F1B16"), ("Sepia", "#F4ECD8", "#5B4636"), ("Dusk", "#2B2F3A", "#E6E1D6"), ("Night", "#000000", "#C8C8C8")]
READ_FACES = [("Tang mono", "DM Mono, the house twang", {"fontFamily": "DM Mono", "fontStyle": "Medium"}),
              ("Serif swang", "Literata, built for long reads", {"fontFamily": "Liberation Serif", "fontStyle": "Regular"}),
              ("Sans sprang", "Inter, clean screen slang", {"fontFamily": "Adwaita Sans", "fontStyle": "Regular"}),
              ("Hyperlegible, clear as a clang", "Atkinson: b d p q never tangle", {"fontFamily": "Nimbus Sans", "fontStyle": "Regular"}),
              ("OpenDyslexic, no letter wrang", "Weighted bottoms keep letters hanging", {"fontFamily": "Liberation Sans", "fontStyle": "Bold"})]


def ryw_preview(b, f, t, x, y, w, h, theme_i, face_i, op=None):
    nm_, bg, fg = READ_THEMES[theme_i]
    bg = bg or t["bg"]; fg = fg or t["text"]
    c = b.frame("live preview", x, y, w, h, bg, parent=f, clip=True, radii=(18, 18, 18, 18))
    if op is not None:
        for s_ in b.steps:
            if s_.get("as") == c["$ref"]: s_["params"]["props"]["opacity"] = op
    b.rect(c, 0, 0, w, h, "none", 18, stroke=t["text"], sw=1.5)
    fc = READ_FACES[face_i][2]
    b.text(c, "A link that rang", 16, 14, fc, 18, fg, w=w - 32)
    b.text(c, "The quick feed went bang; the lazy reader sprang.", 16, 44, fc, 14, fg, w=w - 32)
    return c


def ryw_sheet(b, name, x, y, theme_i=2, face_i=1, scrolled=False):
    t, f = fg_frame(b, "Read your way · scrolled" if scrolled else "Read your way", name, x, y)
    rd_header(b, f, t); rd_body(b, f, t, 108)
    top = 40 if scrolled else 96
    # Rows exactly as feed_view.rs feed_sheet_reading: every option is a 52 dp sheet row with a radio ring.
    items = [("title",), ("sample",), ("head", "Page tang")]
    items += [("row", nm_, "", i == theme_i) for i, (nm_, _, _) in enumerate(READ_THEMES)]
    items += [("head", "Letter gang")]
    items += [("row", nm_, d, i == face_i, fc) for i, (nm_, d, fc) in enumerate(READ_FACES)]
    items += [("size",), ("head", "Breathing room")]
    items += [("row", l, "", l == "Normal") for l in ("Compact", "Normal", "Airy")]
    items += [("head", "Margins")]
    items += [("row", l, "", l == "Normal") for l in ("Narrow", "Normal", "Wide")]
    hts = {"title": 84, "sample": 132, "head": 32, "row": 56, "size": 56}
    total = sum(hts[i[0]] for i in items)
    lo, hi = top + 20, H - 24
    off = (total - (hi - lo)) if scrolled else 0
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.5)
    b.rect(f, 0, top, W, H - top + 30, t["surface"], 28, stroke=t["text"], sw=2)
    b.rect(f, W / 2 - 18, top + 8, 36, 4, t["dim"], 2)
    yy = lo - off
    for it in items:
        h_ = hts[it[0]]
        if yy >= lo - 1 and yy + h_ <= hi + 1:
            k_ = it[0]
            if k_ == "title":
                b.text(f, "Read your way, gang", 24, yy + 4, SUBF, 20, t["text"])
                b.text(f, "Only the reader changes; the launcher keeps its tang.", 24, yy + 34, BODY, 11, t["dim"], w=W - 48)
            elif k_ == "sample":
                ryw_preview(b, f, t, 20, yy, W - 40, 116, theme_i, face_i)
            elif k_ == "head":
                b.text(f, it[1], 20, yy + 12, BODY, 11, t["dim"])
            elif k_ == "row":
                on = it[3]
                b.ell(f, 31, yy + h_ / 2, 11, "none", stroke=t["accent"] if on else t["text"], sw=2)
                if on: b.ell(f, 31, yy + h_ / 2, 5, t["accent"])
                if it[2]:
                    tt(b, f, it[1], 54, yy + 8, W - 74, SUBF, 15, t["text"])
                    tt(b, f, it[2], 54, yy + 32, W - 74, BODY, 11, t["dim"])
                else:
                    b.text(f, it[1], 54, yy + 18, SUBF, 15, t["text"])
            elif k_ == "size":
                b.text(f, "Size", 20, yy + 8, SUBF, 15, t["text"]); b.text(f, "18 dp", 20, yy + 32, BODY, 11, t["dim"])
                for j_, sg in enumerate(("\u2212", "+")):
                    bx = W - 20 - 96 + j_ * 52
                    b.ell(f, bx + 22, yy + 28, 22, "none", stroke=t["text"], sw=2)
                    b.text(f, sg, bx, yy + 16, SUBF, 18, t["text"], w=44, align="center")
        yy += h_
    cap = ("Same sheet scrolled to the end: Letter gang rows carry a second line, then Size (18 dp, round \u2212 / + 44 dp buttons, 2 dp a tap), Breathing room and Margins as radio rows. "
           if scrolled else
           "Bottom sheet over the reader; it scrolls. The live preview sits under the title and redraws in the picked face and reading theme "
           f"({READ_THEMES[theme_i][0]} \u00b7 {READ_FACES[face_i][0]}). Every option is a 52 dp sheet row with a radio ring (accent dot when picked), as in feed_view.rs feed_sheet_reading. ")
    fg_end(b, f, t, "Read your way \u00b7 scrolled" if scrolled else "Read your way", name, cap +
           "Reading themes recolour the article only, never the launcher. Settings apply live (no submit); the radio dot grows in, nothing pops. Literata, Inter, Atkinson and OpenDyslexic are drawn with stand-in faces.")
    return f


def ryw_motion(b, name, x, y):
    t, f = fg_strip_board(b, "Read your way crossfade", "read your way · preview between states", name, x, y, h=700)
    for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
        yy = 112 + k * 112
        b.text(f, f"{int(p * 200)} ms", 24, yy + 40, BODY, 11, t["dim"])
        ryw_preview(b, f, t, 96, yy, W - 120, 96, 1, 0, op=1 - p)
        ryw_preview(b, f, t, 96, yy, W - 120, 96, 2, 1, op=p)
    b.text(f, "Paper + Tang mono → Sepia + Serif: the preview (and the article behind the sheet) cross-fade old to new over 200 ms, ease-in-out; text never reflows mid-frame, the new face fades in on its own layout. Reduce motion: 0 ms swap is allowed only under Reduce motion.",
           24, 112 + 4 * 112 + 8, BODY, 11, t["text"], w=W - 48)
    theme_tag(b, f, t, f"Feed · Read your way crossfade · {name}")
    return f


# ---- Smart topics ----
ST_INFO = [("Model", "all-MiniLM-L6-v2 · int8 · ONNX Runtime"), ("Download", "Once, 23 MB from the tang-models release only · checksums pinned"),
           ("Runs", "Right after new articles while plugged in; about hourly on battery (not when low)"), ("Privacy", "Vectors stay on this phone. Nothin' leaves, no shebang.")]
ST_TOPICS = [("spaceflight", 24), ("android internals", 18), ("type & print", 9), ("energy", 14), ("rust tooling", 21), ("climate", 7)]


def st_info_rows(b, f, t, yy):
    for k, v in ST_INFO:
        b.text(f, k, 24, yy, SUBF, 14, t["text"]); b.text(f, v, 122, yy + 1, BODY, 11.5, t["dim"], w=W - 146)
        yy += 16 * fg_lines(v, 34) + 16
    return yy


def sm_state(b, name, x, y, state):
    lab = {"opt": "opt-in", "dl": "downloading", "on": "on", "novec": "no vectors", "off": "confirm off", "err": "error"}[state]
    t, f = fg_frame(b, f"smart topics · {lab}", name, x, y)
    feed_page(b, f, t)
    sheet(b, f, t, 150, "Smart topics", "Groups your library by meanin', not just tags. Bang!")
    yy = st_info_rows(b, f, t, 232)
    e = ws_danger(t)
    if state in ("opt", "err"):
        if state == "err":
            msg = "That went bang: checksum didn't match, so nothin' was kept"
            b.ell(f, 32, yy + 18, 7, e); b.text(f, "!", 28, yy + 11, BODY, 10, t["surface"], w=8, align="center")
            b.text(f, msg, 46, yy + 10, BODY, 12, e, w=W - 70)
        btn(b, f, t, 16, H - 84, (W - 44) / 2, "Not now", primary=False); btn(b, f, t, 28 + (W - 44) / 2, H - 84, (W - 44) / 2, "Download 23 MB")
    elif state == "dl":
        b.text(f, "Downloadin' 9.1 MB of 23 MB", 24, yy + 10, BODY, 12, t["text"])
        b.rect(f, 24, yy + 36, W - 48 - 52, 6, t["muted"], 3); b.rect(f, 24, yy + 36, (W - 48 - 52) * 9.1 / 23, 6, t["accent"], 3)
        ibtn(b, f, t, W - 40, yy + 39, "close", label="Cancel download")   # ✕ after the bar, a11y "Cancel download"
    else:
        sub = {"on": "412 of 418 articles have a vector", "novec": "No vectors yet · the first pass runs within the hour, or right away when plugged in",
               "off": "412 of 418 articles have a vector"}[state]
        b.text(f, sub, 24, yy + 6, BODY, 11.5, t["accent"] if state != "novec" else t["dim"], w=W - 48); yy += 16 * fg_lines(sub, 44) + 24
        b.text(f, "TOPICS FOUND IN YOUR LIBRARY", 24, yy, BODY, 10, t["dim"]); yy += 22
        if state == "novec":
            b.rect(f, 16, yy, W - 32, 56, t["muted"], 16, opacity=0.6)
            b.text(f, "Not enough vectors to hang topics on yet.", 32, yy + 12, BODY, 12, t["text"], w=W - 64); yy += 72
        else:
            cx, cy = 24, yy
            for tg, n in ST_TOPICS:
                lab_ = f"{tg} · {n}"; wv = len(lab_) * 7.6 + 28
                if cx + wv > W - 24: cx = 24; cy += 40
                b.rect(f, cx, cy, wv, 32, "none", 16, stroke=t["accent"], sw=1.5); b.text(f, tg, cx + 14, cy + 8, BODY, 12, t["text"])
                b.text(f, f"· {n}", cx + 14 + len(tg) * 7.6, cy + 8, BODY, 12, t["dim"])
                cx += wv + 8
            yy = cy + 52
        ry = yy + 4
        if state == "off":
            b.rect(f, 16, ry, W - 32, 72, e, 18, opacity=0.16); b.rect(f, 16, ry, W - 32, 72, "none", 18, stroke=e, sw=2)
            b.text(f, "Tap again: delete the model and vectors", 32, ry + 14, SUBF, 15, e, w=W - 64)
            b.rect(f, 32, ry + 50, W - 64, 4, e, 2, opacity=0.25); b.rect(f, 32, ry + 50, (W - 64) * 0.6, 4, e, 2, name="countdown")
        else:
            b.rect(f, 16, ry, W - 32, 72, "none", 18, stroke=t["text"], sw=1.5)
            b.text(f, "Turn smart topics off", 32, ry + 12, SUBF, 15, t["text"]); b.text(f, "Deletes the 23 MB model and every vector", 32, ry + 38, BODY, 11.5, t["dim"], w=W - 64)
    notes = {"opt": "Opt-in, copy from feed_smart.rs: Model, Download (once, 23 MB, release only, checksums pinned), Runs (after new articles while plugged in, about hourly on battery), Privacy. 'Not now' and 'Download 23 MB' are equal-width buttons; no topic chips before the model exists.",
             "dl": "Downloading: determinate bar 'Downloadin' a of b', the buttons fold away and a ✕ icon button sits after the bar (48 dp, a11y \"Cancel download\"). The sheet stays dismissable; the download keeps going.",
             "on": "On: vector count in accent, topic chips as 'label · count' (count in text_dim); tap a chip to filter the feed. The off row sits at the bottom with what it deletes.",
             "novec": "Model installed but nothing embedded yet: the count line explains when the first pass runs; the chip area is a muted note 'Not enough vectors to hang topics on yet.'",
             "off": "First tap arms the off row: danger tint and outline, label 'Tap again: delete the model and vectors', and a 3 s countdown bar draining; if it runs out the row fades back to normal (300 ms). Second tap deletes.",
             "err": "Download error: inline danger line 'That went bang: …' under the info rows (never a toast); Download stays available to retry."}
    fg_end(b, f, t, f"smart topics · {lab}", name, notes[state])
    return f


def sm_topic_feed(b, name, x, y):
    t, f = fg_frame(b, "topic filter", name, x, y)
    y0 = feed_header(b, f, t, sel=-1)
    b.rect(f, 16, y0 + 4, W - 32, 76, t["accent"], 20, opacity=0.16); b.rect(f, 16, y0 + 4, W - 32, 76, "none", 20, stroke=t["accent"], sw=1.5)
    b.text(f, "Topic: spaceflight", 32, y0 + 16, SUBF, 16, t["text"], w=W - 120)
    b.text(f, "24 articles hang together here", 32, y0 + 44, BODY, 11.5, t["dim"])
    b.ell(f, W - 44, y0 + 42, 16, t["surface"], stroke=t["text"], sw=1.5)
    b.path(f, [(W - 49, y0 + 37), (W - 39, y0 + 47)], t["text"], 2); b.path(f, [(W - 39, y0 + 37), (W - 49, y0 + 47)], t["text"], 2)
    clip = b.frame("feed (scrolls)", 0, y0 + 92, W, H - 24 - y0 - 92, "#00000000", parent=f, clip=True)
    yy = 0
    for i, a in enumerate((ARTICLES[4], ARTICLES[0], ARTICLES[1], ARTICLES[2])):
        yy = compact_card(b, clip, t, 16, yy, W - 32, a, i + 11) + 12
    fg_end(b, f, t, "topic filter", name, "Topic-filtered feed: a dismissible accent banner 'Topic: spaceflight · 24 articles hang together here' replaces the tag chip selection; ✕ (a11y: Show the whole gang) clears it and the full feed cross-fades back.")
    return f


# ---- Reader edge states ----
def rd_edge(b, name, x, y, state):
    lab = {"loading": "reader · loading", "error": "reader · error", "img": "reader · images"}[state]
    t, f = fg_frame(b, lab, name, x, y)
    rd_header(b, f, t, "dim" if state != "img" else "ready")
    e = ws_danger(t)
    if state == "loading":
        b.rect(f, 20, 104, W - 40, 190, t["muted"], 18, opacity=0.7)
        for k, w_ in enumerate((0.9, 0.6)): b.rect(f, 22, 316 + k * 36, (W - 44) * w_, 24, t["muted"], 8)
        b.rect(f, 22, 394, 180, 10, t["muted"], 5, opacity=0.7)
        for k in range(10): b.rect(f, 22, 430 + k * 24, (W - 44) * (0.62 if k % 4 == 3 else 0.96 - (k % 3) * 0.05), 12, t["muted"], 6, opacity=0.8)
        note_ = "Loading: a skeleton of image, title and paragraph bars in muted (shimmer sweeps left → right, 1.2 s; still under Reduce motion) instead of the plain 'Loading…' line. Read aloud stays dimmed until the text lands; the real article cross-fades in."
    elif state == "error":
        cy = 280
        b.rect(f, 24, cy, W - 48, 236, t["surface"], 24, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
        b.ell(f, W / 2, cy + 48, 22, e, opacity=0.18); b.text(f, "!", W / 2 - 10, cy + 34, SUBF, 22, e, w=20, align="center")
        b.text(f, "Couldn't load the article", 40, cy + 84, SUBF, 18, t["text"], w=W - 80, align="center")
        b.text(f, "arstechnica.com timed out after 15 s", 40, cy + 114, BODY, 12, t["dim"], w=W - 80, align="center")
        ibtn(b, f, t, W / 2 - 32, cy + 186, "refresh", kind="accent", label="Retry")
        ibtn(b, f, t, W / 2 + 32, cy + 186, "open", kind="outlined", label="Open in browser")
        note_ = "Error: centred card with the reason from the fetch on its own line, then two 48 dp round icon buttons: ⟳ Retry (accent fill; a11y \"Retry\") and ↗ Open in browser (outlined; a11y \"Open in browser\", Vanadium on GrapheneOS). Replaces the bare 'Couldn't load the article: {err}' line."
    else:
        b.text(f, "The quiet return of the RSS reader", 22, 104, SUBF, 24, t["text"], w=W - 44)
        b.text(f, RD_SENT[0], 22, 176, BODY, 14, t["text"], w=W - 44)
        iy = 264; ih = (W - 44) * 9 / 16
        hg_dashed(b, f, 22, iy, W - 44, ih, t["dim"], sw=2)
        b.rect(f, W / 2 - 20, iy + ih / 2 - 34, 40, 30, "none", 6, stroke=t["text"], sw=2)
        b.path(f, [(W / 2 - 14, iy + ih / 2 - 10), (W / 2 - 4, iy + ih / 2 - 22), (W / 2 + 4, iy + ih / 2 - 14), (W / 2 + 14, iy + ih / 2 - 10)], t["text"], 2)
        b.text(f, "Tap to load image, hang", 22, iy + ih / 2 + 8, BODY, 12, t["text"], w=W - 44, align="center")
        b.text(f, "16 : 9 · 180 KB · metered", 22, iy + ih / 2 + 28, BODY, 10.5, t["dim"], w=W - 44, align="center")
        b.text(f, RD_SENT[1], 22, iy + ih + 18, BODY, 14, t["text"], w=W - 44)
        iy2 = iy + ih + 96; ih2 = (W - 44) * 3 / 4 * 0.62
        hg_dashed(b, f, 22, iy2, W - 44, ih2, e, sw=2)
        b.ell(f, W / 2, iy2 + ih2 / 2 - 18, 14, e, opacity=0.2); b.text(f, "!", W / 2 - 6, iy2 + ih2 / 2 - 28, SUBF, 14, e, w=12, align="center")
        b.text(f, "Image went bang · tap to try again, gang", 22, iy2 + ih2 / 2 + 6, BODY, 12, e, w=W - 44, align="center")
        note_ = "Inline images: on metered data (auto-load off) a dashed box at the image's own aspect ratio with an image glyph, 'Tap to load image, hang' and size; tapped, it fades into the image. Failed: the same box in danger dashes with 'Image went bang · tap to try again, gang'."
    fg_end(b, f, t, lab, name, note_)
    return f


# ---- Pull to refresh and empties ----
def fp_arc(b, f, t, cx, cy, r, sweep, stretch=0.0, spin=0.0):
    import math as _m
    pts = []
    a0 = -_m.pi / 2 + spin
    for i in range(25):
        a = a0 + sweep * i / 24
        pts.append((cx + r * _m.cos(a), cy + (r + stretch) * _m.sin(a)))
    b.path(f, pts, t["accent"], 4)


def fp_state(b, name, x, y, state):
    lab = {"pull": "pull", "release": "release", "fetch": "fetching", "tag": "tag empty", "new": "nothing new"}[state]
    t, f = fg_frame(b, f"pull & empties · {lab}", name, x, y)
    if state in ("pull", "release", "fetch"):
        drop = {"pull": 56, "release": 104, "fetch": 72}[state]
        y0 = feed_header(b, f, t)
        cy = y0 + drop / 2 + 4
        if state == "pull": fp_arc(b, f, t, W / 2, cy, 14, 3.6, stretch=2)
        elif state == "release": fp_arc(b, f, t, W / 2, cy, 15, 6.0, stretch=8); b.ell(f, W / 2, cy, 4, t["accent"])
        else: fp_arc(b, f, t, W / 2, cy, 14, 4.4, spin=1.4)
        copy = {"pull": "Pull for fresh slang", "release": "Let go, bang", "fetch": "Fetching the gang…"}[state]
        b.text(f, copy, 24, cy + 24, BODY, 12, t["text"] if state != "pull" else t["dim"], w=W - 48, align="center")
        clip = b.frame("feed (scrolls)", 0, y0 + drop + 40, W, H - 24 - y0 - drop - 40, "#00000000", parent=f, clip=True)
        yy = hero_card(b, clip, t, 16, 8, W - 32, ARTICLES[0], 3) + 14
        compact_card(b, clip, t, 16, yy, W - 32, ARTICLES[1], 7)
        notes = {"pull": "Pulling: the list follows the finger with resistance; an accent arc draws in proportional to the pull and stretches downward as it nears the threshold. Copy 'Pull for fresh slang' in text_dim.",
                 "release": "Past the threshold: the arc closes into a ring and over-stretches by 8 dp, copy 'Let go, bang' in text; a light haptic tick at the threshold.",
                 "fetch": "Released: the list springs back to a 72 dp gap, the arc spins (900 ms per turn) with 'Fetching the gang…'; new cards fold in at the top and the gap closes (240 ms)."}
    else:
        y0 = feed_header(b, f, t, sel=2 if state == "tag" else 0)
        if state == "tag":
            b.rect(f, 16, y0 + 8, W - 32, 96, t["muted"], 18, opacity=0.6)
            b.text(f, "Nothing under this tag yet.", 32, y0 + 26, SUBF, 15, t["text"], w=W - 64)
            b.text(f, "Pull to refresh, or tag a feed News in Feed settings.", 32, y0 + 52, BODY, 11.5, t["dim"], w=W - 64)
            notes = {"tag": "Tag with no articles: a small inline muted note under the chips (not a full empty state); the chips stay so you can switch back."}
        else:
            b.rect(f, 16, y0 + 8, W - 32, 168, t["surface"], 22, stroke=t["text"], shadow=(t["accent"], 4, 4))
            b.text(f, "DIGEST · LAST 24 H", 32, y0 + 26, BODY, 10, t["dim"])
            b.text(f, "Nothing new in the last day.", 32, y0 + 48, SUBF, 17, t["text"], w=W - 64)
            b.text(f, "Your feeds have been quiet. Older reads are below.", 32, y0 + 80, BODY, 11.5, t["dim"], w=W - 64)
            b.text(f, "History", 32, y0 + 132, SUBF, 15, t["accent"])
            clip = b.frame("feed (scrolls)", 0, y0 + 196, W, H - 24 - y0 - 196, "#00000000", parent=f, clip=True)
            compact_card(b, clip, t, 16, 0, W - 32, ARTICLES[3], 9); compact_card(b, clip, t, 16, 140, W - 32, ARTICLES[5], 10)
            notes = {"new": "Digest with nothing in the last 24 h: the digest card keeps its frame and says so ('Nothing new in the last day.'), with a History text button; older items follow at text_dim."}
    fg_end(b, f, t, f"pull & empties · {lab}", name, notes[state])
    return f


# ---- G20 · Web search consent + web result rows; command palette empty + T9 (Search & popup) ----
def globe(b, f, cx, cy, r, col, sw=1.6):
    b.ell(f, cx, cy, r, "none", stroke=col, sw=sw)
    import math as _m
    b.path(f, [(cx + r * 0.45 * _m.sin(a / 12 * _m.tau), cy - r * _m.cos(a / 12 * _m.tau)) for a in range(13)], col, sw)
    b.path(f, [(cx - r, cy), (cx + r, cy)], col, sw)


def ws_consent(b, name, x, y, lv=1.0, after="off", tag="open", notes=(), exiting=False):
    """Settings › Drawer & search with the opt-in sheet over it. lv = sheet progress (0..1)."""
    t, f = st_frame(b, "Drawer & search", name, x, y)
    st_subbar(b, f, t, "Drawer & search")
    yy = st_subhead(b, f, t, 88, "Command bar")
    yy = st_switch_row(b, f, t, yy, "Contacts in the command bar", "Command bar results include your contacts", True)
    yy = st_switch_row(b, f, t, yy, "Web suggestions in the command bar (DuckDuckGo)", "Sends what you type in the command bar to DuckDuckGo", after in ("on", "flipped"), hl=(after in ("pending", "flipped")))
    yy = st_switch_row(b, f, t, yy, "Search-first", "Home opens the command bar with the keyboard and frequent apps; dock hides", False)
    if lv > 0:
        b.rect(f, 0, 0, W, H, t["bg"], opacity=0.55 * lv, name="scrim")
        cy = 150 + 24 * (1 - lv); op = None if lv >= 1 else lv
        if exiting: cy = 150 + 24 * (1 - lv)   # sinks the same 24 dp it rose
        cw = W - 32; ch = 428
        b.rect(f, 16, cy, cw, ch, t["surface"], 24, stroke=t["text"], shadow=(t["accent"], 4, 4), opacity=op, name="consent sheet")
        if lv >= 0.6 or exiting:   # copy waits for an opaque-enough card (contrast), as the undo snackbar
            to = None if lv >= 1 else lv
            b._add({"type": "text", "parent": f, "x": 36, "y": cy + 22, "width": cw - 40, "text": "Spill your search to DuckDuckGo?",
                    "props": dict(SUBF, fontSize=22, fill=t["text"], textAutoResize="height", **({"opacity": to} if to else {}))})
            b.text(f, "Straight talk, no slang:", 36, cy + 84, BODY, 12, t["dim"], w=cw - 40)
            facts = [("send", "SENT", "What you type in home search (3+ letters), as you type. Never keypad digits or commands."),
                     ("eye", "SEEN", "DuckDuckGo sees those words and your IP address."),
                     ("lock", "NEVER LEAVES", "Apps, contacts, settings and recordings stay on the phone.")]
            fy = cy + 112
            for g, head, body in facts:
                b.rect(f, 36, fy, 32, 32, t["muted"], 10)
                gx, gy = 52, fy + 16
                if g == "send": b.path(f, [(gx, gy + 7), (gx, gy - 7)], t["text"], 2); b.path(f, [(gx - 6, gy - 1), (gx, gy - 7), (gx + 6, gy - 1)], t["text"], 2)
                elif g == "eye":
                    b.path(f, [(gx - 9, gy), (gx - 4, gy - 5), (gx + 4, gy - 5), (gx + 9, gy), (gx + 4, gy + 5), (gx - 4, gy + 5), (gx - 9, gy)], t["text"], 1.8); b.ell(f, gx, gy, 2.8, t["text"])
                else: b.rect(f, gx - 7, gy - 1, 14, 10, t["text"], 2); b.path(f, [(gx - 4, gy - 1), (gx - 4, gy - 5), (gx - 2, gy - 8), (gx + 2, gy - 8), (gx + 4, gy - 5), (gx + 4, gy - 1)], t["text"], 1.8)
                b.text(f, head, 80, fy, BODY, 10, t["accent"], w=cw - 80)
                b._add({"type": "text", "parent": f, "x": 80, "y": fy + 16, "width": cw - 76, "text": body,
                        "props": dict(BODY, fontSize=12, fill=t["text"], textAutoResize="height")})
                fy += 16 + 16 * (1 + len(body) // 36) + 18
            b.text(f, "Flip it off any time.", 36, cy + ch - 104, BODY, 12, t["dim"], w=cw - 40)
            bw = (cw - 40 - 12) / 2; by = cy + ch - 72
            b.rect(f, 36, by, bw, 48, "none", 24, stroke=t["text"], sw=2, name="Keep it local (default)")
            b.rect(f, 32, by - 4, bw + 8, 56, "none", 28, stroke=t["accent"], sw=2, name="focus ring (default)")
            b.text(f, "Keep it local", 36, by + 15, SUBF, 14, t["text"], w=bw, align="center")
            if exiting:   # pressed: darker press layer + ripple dot, focus moved to Search the web
                b.rect(f, 36 + bw + 8, by - 4, bw + 8, 56, "none", 28, stroke=t["text"], sw=2, opacity=to, name="Search the web pressed ring")
            b.rect(f, 36 + bw + 12, by, bw, 48, t["accent"], 24, name="Search the web")
            if exiting: b.rect(f, 36 + bw + 12, by, bw, 48, t["text"], 24, opacity=0.22 * lv, name="Search the web press layer")
            b.text(f, "Search the web", 36 + bw + 12, by + 15, SUBF, 14, t["bg"], w=bw, align="center")
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · web search consent · {tag} · {name}")
    for n_ in notes: note(b, f, t, 0, 0, W, n_)
    return f


def ws_rows_card(b, f, t, local, web, bottom, pressed=None, q="pizza"):
    """Results card with the web rows set apart: a 'DuckDuckGo' header + hairline above them,
    globe glyph tiles, typed prefix plain and the suggested rest in the highlight colour; local hits stay
    best-last right above the command bar."""
    HDR = 28
    ch = ROWH * (len(local) + len(web)) + HDR + 12; ry = bottom - ch
    b.rect(f, 12, ry, W - 24, ch, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    globe(b, f, 34, ry + 18, 6, t["dim"], 1.3)
    b.text(f, "ON THE WEB · DUCKDUCKGO", 48, ry + 11, BODY, 10, t["dim"])
    yy = ry + HDR
    for i, s in enumerate(web):
        if pressed == i: b.rect(f, 18, yy + 2, W - 36, ROWH - 4, t["muted"], 12)
        b.ell(f, 26 + RICON / 2, yy + ROWH / 2, RICON / 2, t["accent"] if pressed == i else t["muted"])
        globe(b, f, 26 + RICON / 2, yy + ROWH / 2, 7, t["bg"] if pressed == i else t["text"], 1.4)
        b.text(f, s, 62, yy + 10, SUBF, 16, t["hl"])
        b.text(f, q, 62, yy + 10, SUBF, 16, t["text"])
        b.path(f, [(W - 44, yy + 26), (W - 34, yy + 16)], t["dim"], 1.8); b.path(f, [(W - 41, yy + 16), (W - 34, yy + 16), (W - 34, yy + 23)], t["dim"], 1.8)
        yy += ROWH
    b.rect(f, 24, yy + 4, W - 48, 1.5, t["muted"], 1, name="divider web | on the phone")
    yy += 8
    for nm, why in local:
        tile(b, f, 26, yy + (ROWH - RICON) / 2, RICON, nm[0], t, t["accent2"])
        b.text(f, nm, 62, yy + 10, SUBF, 16, t["text"]); b.text(f, nm[:len(q)], 62, yy + 10, SUBF, 16, t["hl"])
        b.text(f, "· " + why, 62 + len(nm) * 9.6 + 8, yy + 13, BODY, 12, t["dim"])
        yy += ROWH
    return ry


def ws_results(b, name, x, y, pressed=None, tag="web rows", notes=()):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70); home_grid2(b, f, t, HOME8)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.35, name="dim home")
    ws_rows_card(b, f, t, [("Pizza Hut", "app · 6 opens")], ["pizza dough recipe", "pizza near me", "pizza hut deals"], SEARCH_Y4 - 12, pressed=pressed)
    pill(b, f, t, SEARCH_Y4, q="pizza")
    gbar(b, f, t); theme_tag(b, f, t, f"{name} · home search · {tag}")
    for n_ in notes: note(b, f, t, 0, 0, W, n_)


def pal_card(b, f, t, rows, bottom):
    """Command palette rows, best row (index 0) nearest the command bar, as palette_view.
    rows: (title, desc, kind, hot) — kind cmd | none | search; hot = Enter runs it (muted fill)."""
    ch = ROWH * len(rows) + 8; ry = bottom - ch
    b.rect(f, 12, ry, W - 24, ch, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
    for k, (title, desc, kind, hot) in enumerate(rows):
        yy = bottom - 4 - (k + 1) * ROWH
        if hot: b.rect(f, 18, yy + 2, W - 36, ROWH - 4, t["muted"], 12)
        ix, iy = 28, yy + (ROWH - RICON) / 2
        if kind == "cmd":
            b.rect(f, ix, iy, RICON, RICON, t["text"], 7); b.text(f, title[0], ix, iy + 3, BODY, 14, t["bg"], w=RICON, align="center")
        elif kind == "none":
            b.ell(f, ix + RICON / 2, iy + RICON / 2, RICON / 2 - 1, "none", stroke=t["dim"], sw=1.6)
            b.text(f, "?", ix, iy + 4, BODY, 13, t["dim"], w=RICON, align="center")
        else:
            b.ell(f, ix + 10, iy + 10, 7, "none", stroke=t["text"], sw=2); b.path(f, [(ix + 15, iy + 15), (ix + 21, iy + 21)], t["text"], 2.2)
        col = t["dim"] if kind == "none" else t["text"]
        b.text(f, title, 64, yy + (5 if desc else 11), SUBF, 15, col)
        if desc: b.text(f, desc, 64, yy + 23, BODY, 10.5, t["dim"], w=W - 64 - 30)
        if hot:
            b.rect(f, W - 64, yy + 11, 36, 18, "none", 9, stroke=t["dim"], sw=1)
            b.text(f, "↵", W - 64, yy + 12, BODY, 11, t["dim"], w=36, align="center")
    return ry


def t9_keys(b, f, t, kb_top):
    b.rect(f, 0, kb_top, W, H - kb_top, t["muted"], 0, name="IME (phone keypad)")
    keys = ["1", "2 ABC", "3 DEF", "4 GHI", "5 JKL", "6 MNO", "7 PQRS", "8 TUV", "9 WXYZ", "*", "0 +", "⌫"]
    kw, kh = (W - 32) / 3, 58
    for i, k_ in enumerate(keys):
        kx, ky = 16 + (i % 3) * kw, kb_top + 12 + (i // 3) * (kh + 6)
        b.rect(f, kx + 3, ky, kw - 6, kh, t["surface"], 12)
        b.text(f, k_, kx + 3, ky + 18, SUBF, 17, t["text"], w=kw - 6, align="center")


def pal_screen(b, name, x, y, q, rows, tag, t9=False, notes=()):
    t = THEMES[name]; f = wallpaper(b, name, x, y)
    wordmark(b, f, t, 24, 70)
    b.rect(f, 0, 0, W, H, t["bg"], opacity=0.35, name="dim home")
    kb_top = H - 270; py = kb_top - 64
    pal_card(b, f, t, rows, py - 12)
    b.rect(f, 0, kb_top - 76, W, 76, t["bg"], 0, name="search strip")
    pill(b, f, t, py, q=q, kb=("ABC" if t9 else "T9"))
    if t9: t9_keys(b, f, t, kb_top)
    else: keyboard(b, f, t, kb_top)
    theme_tag(b, f, t, f"{name} · command palette · {tag}")
    for n_ in notes: note(b, f, t, 0, 0, W, n_)
    return f


# ---- G12 / G21 · Recordings states, Access redraw, note editing, ⋮ menu, banners, select (rec_view.rs) ----
# Theme::danger / on_danger: the Theme `danger` variable, with a bg label (t["danger"], t["bg"]).


def rg_frame(b, label_, name, x, y, h=H, fill="bg"):
    t = THEMES[name]
    f = b.frame(f"Recordings · {label_} · {name}", x, y, W, h, t[fill], clip=True)
    return t, f


def rg_end(b, f, t, label_, name, note_=None, h=H):
    gbar(b, f, t, h)
    theme_tag(b, f, t, f"Recordings · {label_} · {name}")
    if note_: note(b, f, t, 0, 0, W, note_)


def rg_search(b, f, t, y=112, q=None, clear=False):
    b.rect(f, 16, y, W - 32, 46, t["text"], 23, shadow=(t["accent"], 3, 3))
    if q:
        b.text(f, q + "▏", 36, y + 13, BODY, 13, t["bg"])
        if clear:
            b.ell(f, W - 44, y + 23, 11, t["bg"]); b.path(f, [(W - 48, y + 19), (W - 40, y + 27)], t["text"], 1.8); b.path(f, [(W - 40, y + 19), (W - 48, y + 27)], t["text"], 1.8)
    else: b.text(f, "Find a name, number or note…", 36, y + 13, BODY, 13, t["dim"])


def rg_chips(b, f, t, top, sel=0):
    cx = 16
    for i, c in enumerate(("The whole gang", "Contacts", "Strangers", "Long hauls > 10 min")):
        w = len(c) * 7.8 + 26
        b.rect(f, cx, top, w, 30, t["text"] if i == sel else t["surface"], 15, stroke=t["text"], sw=1.2)
        b.text(f, c, cx, top + 7, BODY, 12, t["bg"] if i == sel else t["text"], w=w, align="center"); cx += w + 8


def g_clock(b, f, cx, cy, r, c):
    b.ell(f, cx, cy, r, "none", stroke=c, sw=1.8); b.path(f, [(cx, cy - r * 0.55), (cx, cy), (cx + r * 0.45, cy + r * 0.3)], c, 1.8)


def g_x(b, f, cx, cy, r, c, sw=1.8):
    b.path(f, [(cx - r, cy - r), (cx + r, cy + r)], c, sw); b.path(f, [(cx + r, cy - r), (cx - r, cy + r)], c, sw)


def g_warn(b, f, cx, cy, r, c):
    b.path(f, [(cx, cy - r), (cx + r * 1.1, cy + r * 0.8), (cx - r * 1.1, cy + r * 0.8)], c, 1.8, closed=True)
    b.path(f, [(cx, cy - r * 0.35), (cx, cy + r * 0.25)], c, 1.8); b.ell(f, cx, cy + r * 0.55, 1.2, c)


def g_info(b, f, cx, cy, r, c):
    b.ell(f, cx, cy, r, "none", stroke=c, sw=1.6); b.path(f, [(cx, cy - 1), (cx, cy + r * 0.5)], c, 1.8); b.ell(f, cx, cy - r * 0.45, 1.2, c)


def g_pencil(b, f, x, y, c):
    b.path(f, [(x + 2, y + 12), (x + 11, y + 3), (x + 13, y + 5), (x + 4, y + 14), (x + 1, y + 15), (x + 2, y + 12)], c, 1.5)


def g_check(b, f, cx, cy, r, c, sw=2.2):
    b.path(f, [(cx - r, cy), (cx - r * 0.3, cy + r * 0.7), (cx + r, cy - r * 0.7)], c, sw)


def g_back(b, f, t, y=62):
    b.path(f, [(30, y), (20, y + 10), (30, y + 20)], t["text"], 2.2)


def rg_skel(b, f, t, y, k, op=1.0):
    """Skeleton rec-row: same 64 dp box, muted bars where name / meta / duration sit."""
    b.rect(f, 16, y, W - 32, 64, t["surface"], 16, opacity=0.55 * op)
    b.ell(f, 46, y + 32, 18, t["muted"], opacity=op)
    b.rect(f, 76, y + 16, [150, 110, 180][k % 3], 12, t["muted"], 6, opacity=op)
    b.rect(f, 76, y + 38, [96, 128, 80][k % 3], 9, t["muted"], 5, opacity=0.7 * op)
    b.rect(f, W - 76, y + 16, 44, 12, t["muted"], 6, opacity=op)
    if k == 1: b.rect(f, 76, y + 16, 60, 12, t["surface"], 6, opacity=0.7 * op, name="shimmer")


def rg_status(b, f, t, state, top=216, q="zed"):
    """Centered list-area state. Returns bottom y."""
    cw = W - 32
    if state == "loading":
        b.text(f, "TODAY", 24, top, BODY, 10, t["dim"], ls=2)
        for k in range(3): rg_skel(b, f, t, top + 24 + k * 74, k)
        b.text(f, "Loading recordings…", 16, top + 24 + 3 * 74 + 8, BODY, 12, t["dim"], w=cw, align="center")
        return top + 280
    if state == "error":
        b.rect(f, 16, top, cw, 210, t["surface"], 22, stroke=t["text"], shadow=(t["accent"], 4, 4))
        b.ell(f, 52, top + 40, 18, t["muted"]); g_warn(b, f, 52, top + 40, 9, t["text"])
        b.text(f, "Couldn't read recordings.", 82, top + 28, SUBF, 17, t["text"], w=cw - 82)
        b.rect(f, 32, top + 72, cw - 32, 58, t["bg"], 12)
        b.text(f, "SecurityException: READ_MEDIA_AUDIO not granted for MediaStore.Audio", 44, top + 82, BODY, 10.5, t["dim"], w=cw - 56)
        ibtn(b, f, t, 56, top + 169, "refresh", kind="accent", label="Retry")   # ⟳, a11y "Retry"
        b.text(f, "Access…", 96, top + 159, SUBF, 14, t["accent"])
        return top + 210
    if state in ("empty", "empty-vendor"):
        b.ell(f, W / 2, top + 60, 46, t["surface"], stroke=t["text"], sw=1.5, shadow=(t["accent"], 3, 3)); g_play(b, f, W / 2 + 3, top + 60, 34, t["accent"])
        b.text(f, "Not a dang call on tape.", 16, top + 128, SUBF, 20, t["text"], w=cw, align="center")
        if state == "empty":
            b.text(f, "The Phone app stashes recordings in Recordings/CallRecordings.", 40, top + 164, BODY, 12, t["dim"], w=W - 80, align="center")
            b.text(f, "Turn on call recording in Phone › Settings and they'll show up here.", 40, top + 214, BODY, 11, t["dim"], w=W - 80, align="center")
            return top + 260
        b.text(f, "Tang reads call recordings from vendor phone apps, or a folder you pick. Google Phone hoards its recordings, so Tang can't show 'em.",
               32, top + 164, BODY, 11.5, t["dim"], w=W - 64, align="center")
        yy = top + 250
        b.rect(f, 16, yy, cw, 196, t["surface"], 18, stroke=t["text"], sw=1.2)
        b.text(f, "Where Tang looks", 32, yy + 14, SUBF, 15, t["text"]); b.path(f, [(W - 46, yy + 26), (W - 40, yy + 20), (W - 34, yy + 26)], t["text"], 2)
        for i, (v, p_) in enumerate((("Samsung", "Recordings/Call"), ("OnePlus · Oppo · Realme", "Recordings/Call Recordings"), ("Xiaomi", "MIUI/sound_recorder/call_rec"), ("GrapheneOS", "Recordings/CallRecordings"))):
            ry = yy + 50 + i * 36
            b.text(f, v, 32, ry, BODY, 11.5, t["text"]); b.text(f, p_, 32, ry + 16, BODY, 10, t["dim"])
        btn(b, f, t, 16, yy + 214, cw, "Pick a folder…")
        return yy + 256
    if state == "nomatch":
        b.text(f, f"Nothang matches “{q}”.", 16, top + 40, SUBF, 18, t["text"], w=cw, align="center")
        b.text(f, "Search looks at names, numbers and your notes.", 16, top + 74, BODY, 11.5, t["dim"], w=cw, align="center")
        ibtn(b, f, t, W / 2, top + 130, "close", kind="outlined", label="Clear search")   # ✕, a11y "Clear search"
        return top + 150


RG_STATE_NOTES = {
    "loading": "Loading: three skeleton rec-rows in the list area (same 64 dp boxes, muted bars, one soft shimmer sweep, 1.2 s loop, off under Reduce motion), status line 'Loading recordings…' under them. Replaces the bare centred text (rec_view.rs:1076).",
    "error": "Error: card with a warning glyph, headline 'Couldn't read recordings.', the raw error in a dim mono box, a 48 dp accent ⟳ icon button (a11y \"Retry\"; rec_view.rs:1114 rec-retry) and an 'Access…' text link (stays text: a permission destination). Card rises 12 dp + fades in (ids 194-196).",
    "empty": "Empty on GrapheneOS: play-glyph illustration, 'Not a dang call on tape.' + source_text for GrapheneOS (rec_view.rs:136); one short hint where to switch recording on.",
    "empty-vendor": "Empty elsewhere: the long vendor paragraph (rec_view.rs:138) splits into a short line plus a collapsible 'Where Tang looks' list (vendor · path), collapsed by default; CTA 'Pick a folder…' opens Access.",
    "nomatch": "Search with no hits: echoes the query ('Nothang matches “zed”.') like the drawer, explains what search covers, and offers an outlined ✕ icon button (a11y \"Clear search\") that empties the field, like the ✕ in the field.",
}


def rg_state(b, name, x, y, state):
    lab = {"loading": "loading", "error": "error", "empty": "empty (GrapheneOS)", "empty-vendor": "empty (other phones)", "nomatch": "no match"}[state]
    t, f = rg_frame(b, f"states · {lab}", name, x, y)
    sub = {"loading": "Tang · lookin'…", "error": "Recordings/CallRecordings", "empty": "0 on tape · Recordings/CallRecordings", "empty-vendor": "0 on tape", "nomatch": "143 on tape · 412 MB · Recordings/CallRecordings"}[state]
    rec_header(b, f, t, sub=sub)
    rg_search(b, f, t, q="zed" if state == "nomatch" else None, clear=state == "nomatch")
    rg_chips(b, f, t, 172)
    rg_status(b, f, t, state)
    rg_end(b, f, t, f"states · {lab}", name, RG_STATE_NOTES[state])
    return f


def rg_state_motion(b, name, x, y):
    t, f = rg_frame(b, "states crossfade", name, x, y, fill="surface")
    b.text(f, "RECORDINGS · BETWEEN STATES", 24, 44, BODY, 10, t["dim"]); b.text(f, "States crossfade", 24, 60, SUBF, 22, t["text"], w=W - 48)
    cw, ch = 84, 180
    for row, (lab, a, z) in enumerate((("Loading → list", "loading", "list"), ("List → no match", "list", "nomatch"))):
        oy = 120 + row * 300
        b.text(f, lab, 24, oy, SUBF, 15, t["text"])
        for k, p in enumerate((0.0, 0.33, 0.66, 1.0)):
            fx = 24 + k * (cw + 12); fy = oy + 30
            fr = b.frame(f"{lab} {int(p * 100)}%", fx, fy, cw, ch, t["bg"], parent=f)
            for side, op in ((a, 1 - p), (z, p)):
                if op <= 0.02: continue
                for j in range(4):
                    ry = 20 + j * 34 - (6 * (1 - p) if side == z else 0)
                    if side == "loading": b.rect(fr, 6, ry, cw - 12, 26, t["muted"], 7, opacity=0.6 * op)
                    elif side == "list": b.rect(fr, 6, ry, cw - 12, 26, t["surface"], 7, stroke=t["text"], sw=0.8, opacity=op)
                    elif j == 1: b.rect(fr, 14, 60 + 8 * (1 - p), cw - 28, 10, t["text"], 5, opacity=op); b.rect(fr, 28, 80 + 8 * (1 - p), cw - 56, 16, "none", 8, stroke=t["text"], sw=1, opacity=op)
            b.text(f, f"{int(p * 180)} ms", fx, fy + ch + 8, BODY, 10.5, t["dim"], w=cw, align="center")
    b.text(f, "Nothing pops: the outgoing state fades out while the incoming one fades in and rises 6 dp, 180 ms ease-out (anim ids 194-196). Skeleton rows hand over to real rows in place. Reduce motion: plain 120 ms crossfade, no rise.",
           24, 760, BODY, 11, t["text"], w=W - 48)
    rg_end(b, f, t, "states crossfade", name)
    return f


# ---- Access (redraw) ----
def ra_card(b, f, t, y, title, body, sel, chip=None, h=None):
    h = h or (112 if chip is None else 160)
    b.rect(f, 16, y, W - 32, h, t["surface"], 18, stroke=t["accent"] if sel else t["text"], sw=2 if sel else 1.2, shadow=(t["accent"], 3, 3) if sel else None)
    b.ell(f, 40, y + 28, 9, "none", stroke=t["text"], sw=1.5)
    if sel: b.ell(f, 40, y + 28, 5, t["accent"])
    b.text(f, title, 62, y + 16, SUBF, 16, t["text"])
    b.text(f, body, 62, y + 42, BODY, 10.5, t["dim"], w=W - 32 - 62 - 16)
    if chip:
        b.rect(f, 62, y + h - 64, W - 32 - 62 - 16, 50, t["muted"], 12)
        g_warn(b, f, 78, y + h - 39, 6, t["text"])
        b.text(f, chip, 92, y + h - 58, BODY, 10, t["text"], w=W - 32 - 92 - 24)
    return y + h + 12


def ra_access(b, name, x, y, state="none"):
    lab = {"none": "nothing granted", "all": "all audio granted", "folder": "folder granted", "pending": "toggle pending", "denied": "permission denied"}[state]
    t, f = rg_frame(b, f"access · {lab}", name, x, y)
    g_back(b, f, t)
    b.text(f, "Call recordings", 46, 56, SUBF, 22, t["text"])
    b.text(f, "The Phone app stashes recordings in Recordings/CallRecordings.", 24, 98, BODY, 11.5, t["dim"], w=W - 48)
    yy = 140
    if state in ("all", "folder", "denied"):
        ok = state != "denied"
        b.rect(f, 16, yy, W - 32, 38, t["muted"] if ok else t["danger"], 19, opacity=None)
        if ok: g_check(b, f, 36, yy + 19, 6, t["accent"])
        else: g_x(b, f, 36, yy + 19, 5, t["bg"])
        b.text(f, {"all": "Allowed · all audio · 143 on tape", "folder": "Allowed · Recordings/Call (one folder)", "denied": "Android said no. Allow it in App info › Permissions."}[state],
               52, yy + 11, BODY, 11, t["text"] if ok else t["bg"], w=W - 84)
        yy += 50
    sel_all = state in ("none", "all", "pending", "denied")
    yy = ra_card(b, f, t, yy, "Allow all audio", "Recommended. Read-only access to audio files (music too). Tang only looks in the call recordings folder and never uploads a thang.", sel_all)
    yy = ra_card(b, f, t, yy, "Grant one folder only", "Least access, where the system allows it. Works for a vendor app's own folder.", not sel_all,
                 chip="GrapheneOS / Android 11+ refuse Recordings/CallRecordings in the picker (“Can't use this folder”).")
    b.text(f, "EXTRA TWANG", 24, yy + 6, BODY, 10, t["dim"], ls=2); yy += 28
    for i, (nm, d) in enumerate((("Show contact names", "Contacts permission · names instead of numbers"), ("Show call direction", "Call log permission · matched by time and number"))):
        b.text(f, nm, 24, yy, SUBF, 15, t["text"]); b.text(f, d, 24, yy + 22, BODY, 10.5, t["dim"], w=W - 110)
        if state == "pending" and i == 1:
            b.rect(f, W - 60, yy + 4, 36, 20, t["accent"], 10, opacity=0.45); b.ell(f, W - 42, yy + 14, 7, t["surface"])
            b.ell(f, W - 42, yy + 14, 5, "none", stroke=t["accent"], sw=1.6)
        else: toggle(b, f, t, W - 60, yy + 4, i == 0)
        yy += 56
    g_info(b, f, 32, yy + 14, 7, t["dim"])
    b.text(f, "Recording laws differ by place. GrapheneOS leaves tellin' the other party to you.", 48, yy + 6, BODY, 10.5, t["dim"], w=W - 72)
    cta = {"none": "Allow all audio…", "all": "Done", "folder": "Pick another folder…", "pending": "Allow all audio…", "denied": "Allow all audio…"}[state]
    btn(b, f, t, 16, H - 84, W - 32, cta, primary=state != "folder")
    if state == "pending":
        b.rect(f, 0, 0, W, H, "#000000", opacity=0.5)
        dx, dy, dw, dh = 28, 330, W - 56, 210
        b.rect(f, dx, dy, dw, dh, "#ECE6F0", 28)
        b.text(f, "Allow Tang to access your phone call logs?", dx + 24, dy + 28, dict(BODY, fontStyle="Medium"), 17, "#1D1B20", w=dw - 48)
        b.text(f, "Allow", dx + 24, dy + dh - 92, SUBF, 15, "#6750A4"); b.text(f, "Don't allow", dx + 24, dy + dh - 52, SUBF, 15, "#6750A4")
    notes = {
        "none": "First run (no access): 'Allow all audio' first and selected, marked Recommended; the folder card carries a caution chip explaining why GrapheneOS refuses the folder in the picker. CTA 'Allow all audio…' (rec_view.rs:1627).",
        "all": "Granted: a status line under the intro says what Tang can see ('Allowed · all audio · 143 on tape'); CTA becomes 'Done'. The status line slides down 8 dp + fades in when the grant lands.",
        "folder": "Folder granted (vendor phones): status line names the folder; folder card selected; CTA 'Pick another folder…' as the secondary (muted) button.",
        "pending": "Toggle pending: while Android's permission dialog is up the switch shows a half-opaque accent track with a ring thumb (Toggle switch, State=Pending); it settles on or springs back off when the dialog returns.",
        "denied": "Denied: the status line turns Theme::danger with what to do next; the radio stays on all audio and the CTA retries the request.",
    }
    rg_end(b, f, t, f"access · {lab}", name, notes[state])
    return f


def ra_buttons(b, name, x, y):
    t, f = rg_frame(b, "access buttons", name, x, y, fill="surface")
    b.text(f, "RECORDINGS · ACCESS CTA", 24, 44, BODY, 10, t["dim"]); b.text(f, "Access button, every variant", 24, 60, SUBF, 22, t["text"], w=W - 48)
    rows = [("Allow all audio…", True, "Nothing granted, all-audio card selected (primary)."),
            ("Pick a folder…", True, "Nothing granted, folder card selected (primary)."),
            ("Pick another folder…", False, "A folder is granted: re-pick is secondary (muted)."),
            ("Done", True, "All audio granted: closes Access back to the list."),
            ("Allow all audio…", None, "Pressed: 96 % scale, accent darkens, 90 ms.")]
    yy = 124
    for lab, prim, cap_ in rows:
        if prim is None:
            b.rect(f, 24, yy, W - 48, 42, t["accent"], 21, opacity=0.85); b.text(f, lab, 24, yy + 11, SUBF, 14, t["bg"], w=W - 48, align="center")
        else: btn(b, f, t, 24, yy, W - 48, lab, primary=prim)
        b.text(f, cap_, 24, yy + 52, BODY, 11, t["dim"], w=W - 48)
        yy += 104
    b.text(f, "TOGGLE STATES", 24, yy + 4, BODY, 10, t["dim"], ls=2); yy += 28
    for k, (lab, st_) in enumerate((("Off", 0), ("Pending", 1), ("On", 2))):
        tx = 24 + k * 120
        if st_ == 1: b.rect(f, tx, yy, 36, 20, t["accent"], 10, opacity=0.45); b.ell(f, tx + 18, yy + 10, 7, t["bg"]); b.ell(f, tx + 18, yy + 10, 5, "none", stroke=t["accent"], sw=1.6)
        else: toggle(b, f, t, tx, yy, st_ == 2)
        b.text(f, lab, tx + 44, yy + 2, BODY, 11.5, t["text"])
    b.text(f, "Pending holds while Android's permission dialog is up, then animates to On or back to Off (160 ms).", 24, yy + 36, BODY, 11, t["dim"], w=W - 48)
    rg_end(b, f, t, "access buttons", name)
    return f


# ---- Note on a playing recording ----
def rn_row(b, f, t, y, mode, txt=""):
    """Expanded playing row with the note area. mode: edit | saved | grow (p) . Returns bottom."""
    rec = RECS[0][1][0]
    base = 200
    extra = {"edit": 64, "saved": 56 if len(txt) < 60 else 72}.get(mode, 0)
    if isinstance(mode, float): extra = 56 * mode
    if extra:   # one card: hard shadow + fill run down through the note row
        b.rect(f, 16, y, W - 32, 200 + extra, t["surface"], 16, shadow=(t["accent"], 3, 3))
    rec_row(b, f, t, 16, y, W - 32, rec, expanded=True)
    if extra:
        b.rect(f, 18, y + 190, W - 36, extra + 8, t["surface"], (0, 0, 14, 14))
        b.rect(f, 16, y, W - 32, 200 + extra, "none", 16, stroke=t["accent"], sw=2)
        ny = y + 204
        if mode == "edit":
            b.rect(f, 30, ny, W - 60 - 52, 44, t["bg"], 12, stroke=t["accent"], sw=1.5)
            b.text(f, (txt or "Jot sumthang, Enter saves it") + ("▏" if txt else ""), 44, ny + 13, BODY, 12, t["text"] if txt else t["dim"])
            b.ell(f, W - 52, ny + 22, 22, t["accent"]); g_check(b, f, W - 52, ny + 22, 8, t["bg"])
        else:
            op = None if not isinstance(mode, float) else mode
            b.rect(f, 30, ny, W - 60, extra - 8, t["text"], 10, opacity=0.06 if op is None else 0.06 * op)
            if op is None or op > 0.4:
                g_pencil(b, f, 40, ny + 10, t["dim"])
                b._add({"type": "text", "parent": f, "x": 62, "y": ny + 9, "width": W - 60 - 52, "height": 34, "text": txt,
                        "props": dict(BODY, fontSize=11.5, fill=t["text"], textAutoResize="truncate", maxLines=2)})
    return y + 200 + extra


def rn_note(b, name, x, y, state):
    lab = {"edit": "editing", "saved": "saved", "long": "long note"}[state]
    t, f = rg_frame(b, f"note · {lab}", name, x, y)
    rec_header(b, f, t)
    rg_chips(b, f, t, 112)
    b.text(f, "TODAY", 24, 160, BODY, 10, t["dim"], ls=2)
    if state == "edit":
        rn_row(b, f, t, 184, "edit", "Ask about the lease renewal")
        keyboard(b, f, t, H - 270)
        b.rect(f, W - 64, H - 270 + 12 + 3 * 52, 52, 44, t["accent"], 8); g_check(b, f, W - 38, H - 270 + 34 + 3 * 52, 8, t["bg"])
        nt = "Editing: Note pill opens an inline field under the actions (grows in, tog 203), focused with the keyboard up. A visible ✓ button saves; ✓ key submits; Back/tap outside keeps the draft. Placeholder 'Jot sumthang, Enter saves it'."
    elif state == "saved":
        yy = rn_row(b, f, t, 184, "saved", "Ask about the lease renewal")
        rec_row(b, f, t, 16, yy + 10, W - 32, RECS[0][1][1])
        nt = "Saved: note line on a 6 % text tint under the actions with a pencil glyph; tap it to edit again. Notes are Tang-side only and searchable."
    else:
        txt = "She'll call back Thursday about the flat on Rue Oberkampf; wants the deposit receipt, the inventory list and the keys for the cellar before the 1st, and asked if we can …"
        yy = rn_row(b, f, t, 184, "saved", txt)
        rec_row(b, f, t, 16, yy + 10, W - 32, RECS[0][1][1])
        nt = "Long note: clamped to 2 lines with an ellipsis; tapping the line opens the editor with the full text (field grows to 4 lines, then scrolls)."
    rg_end(b, f, t, f"note · {lab}", name, nt)
    return f


def rn_motion(b, name, x, y):
    t, f = rg_frame(b, "note grow-in", name, x, y, fill="surface")
    b.text(f, "RECORDINGS · NOTE", 24, 44, BODY, 10, t["dim"]); b.text(f, "Note line grows in", 24, 60, SUBF, 22, t["text"], w=W - 48)
    for k, p in enumerate((0.0, 0.5, 1.0)):
        oy = 116 + k * 230
        b.text(f, f"{int(p * 200)} ms", 24, oy, BODY, 10.5, t["dim"])
        fr = b.frame(f"grow {int(p * 100)}%", 0, oy + 4, W, 220, "#00000000", parent=f)
        rn_row(b, fr, t, -110, p if p < 1 else "saved", "Ask about the lease renewal")
    b.text(f, "After ✓: the field collapses into the note line; the row grows 0 → 56 dp while the line fades in from 40 %, 200 ms ease-out. Clearing a note runs it backwards.",
           24, 820 - 40, BODY, 11, t["text"], w=W - 48)
    rg_end(b, f, t, "note grow-in", name)
    return f


# ---- G21 · ⋮ menu, banners, select ----
def rm_menu(b, f, t, s=1.0, op=1.0, pressed=None, ay=96):
    """192 dp card anchored top-right (top+56, right 16) — scales from the ⋮ corner."""
    rows = ["Storage & cleanup", "Access"]   # rec_view.rs:838 rec_menu_view: text-only H4 rows
    mw, rh = 192, 48
    mh = rh * len(rows) + 8
    ax = W - 16
    mx, my = ax - mw * s, ay
    b.rect(f, mx, my, mw * s, mh * s, t["surface"], 16 * s, stroke=t["text"], shadow=(t["accent"], 3, 3), opacity=op if op < 1 else None, name="menu")
    if s < 0.7: return
    for i, lab in enumerate(rows):
        ry = my + 4 + i * rh
        if i == pressed: b.rect(f, mx + 4, ry, mw - 8, rh, t["muted"], 10)
        tt(b, f, lab, mx + 16, ry + 13, mw - 32, SUBF, 16, t["text"])


def rm_open(b, name, x, y):
    t, f = rg_frame(b, "⋮ menu · open", name, x, y)
    rec_header(b, f, t); rg_search(b, f, t); rec_list(b, f, t, 172)
    b.ell(f, W - 34, 72, 18, t["muted"]); [b.ell(f, W - 34, 65 + k * 7, 1.6, t["text"]) for k in range(3)]
    rm_menu(b, f, t, pressed=0)
    rg_end(b, f, t, "⋮ menu · open", name,
           "⋮ opens a 192 dp card 56 dp under the header top, right 16 (rec_view.rs:838): Storage & cleanup · Access. Text-only 48 dp rows, literal labels, no glyphs. Pressed row: muted fill. The scrim is clear (tap outside or Back closes); the list stays readable behind it.")
    return f


def rm_motion(b, name, x, y):
    t, f = rg_frame(b, "⋮ menu motion", name, x, y, h=1340, fill="surface")
    b.text(f, "RECORDINGS · ⋮ MENU", 24, 44, BODY, 10, t["dim"]); b.text(f, "Menu scales from its anchor", 24, 60, SUBF, 22, t["text"], w=W - 48)
    for k, (s, op, ms) in enumerate(((0.3, 0.2, 0), (0.65, 0.6, 60), (0.92, 0.9, 120), (1.0, 1.0, 160))):
        oy = 112 + k * 280
        fr = b.frame(f"menu {ms} ms", 0, oy, W, 270, t["bg"], parent=f)
        b.ell(fr, W - 34, 22, 14, t["muted"])
        rm_menu(b, fr, t, s=s, op=op, ay=44)
        b.text(f, f"{ms} ms", 24, oy + 8, BODY, 10.5, t["dim"])
    b.text(f, "Enter: scale 0.3 → 1 and fade from the top-right corner (the ⋮), 160 ms ease-out; the clear scrim only catches taps. Exit runs back in 120 ms. Rows don't draw until the card is past 70 %.",
           24, 112 + 4 * 280 + 6, BODY, 11, t["text"], w=W - 48)
    rg_end(b, f, t, "⋮ menu motion", name, h=1340)
    return f


def rb_banner(b, f, t, y, kind, text_, link=None):
    """Banner, Kind=remind|error|info. Returns bottom."""
    cw = W - 32; one = not link and len(text_) <= 44; h = 52 if one else 80
    col = t["danger"] if kind == "error" else t["text"]
    b.rect(f, 16, y, cw, h, t["muted"] if kind == "remind" else t["surface"], 16, stroke=col, sw=1.5 if kind != "remind" else 0.01)
    if kind == "remind": g_clock(b, f, 40, y + h / 2, 9, t["text"])
    elif kind == "error": g_warn(b, f, 40, y + h / 2, 9, t["danger"])
    else: g_info(b, f, 40, y + h / 2, 9, t["text"])
    b.text(f, text_, 62, y + (h / 2 - 8 if one else 12), BODY, 11.5, t["text"], w=cw - 62 - 40)
    if link: b.text(f, link, 62, y + h - 24, SUBF, 13, t["accent"])
    g_x(b, f, W - 40, y + (h / 2 if one else 18), 5, t["dim"])
    return y + h


def rb_reminder(b, name, x, y):
    t, f = rg_frame(b, "banner · review reminder", name, x, y)
    rec_header(b, f, t); rg_search(b, f, t)
    yy = rb_banner(b, f, t, 172, "remind", "33 recordings older than 90 days.", "Review")
    clip = b.frame("recordings (scrolls)", 0, yy + 12, W, H - 40 - yy - 12, "#00000000", parent=f, clip=True)
    rec_list(b, clip, t, 0)
    rg_end(b, f, t, "banner · review reminder", name,
           "Review reminder (Storage › 'Holler about old recordings' on, and anything is older than 90 days): muted banner with a clock glyph, '{N} older than 90 days.' and a bold Review link; ✕ hides it until more pile up. Grows in (height 0 → 64 dp + fade, 200 ms).")
    return f


def rs_select(b, name, x, y, review=False):
    lab = "review mode" if review else "select"
    t, f = rg_frame(b, lab, name, x, y)
    g_x(b, f, 30, 72, 7, t["text"], 2.2)
    b.text(f, ("Older than 90 days · 12 selected") if review else "3 selected", 54, 58, SUBF, 20, t["text"], w=W - 120)
    b.text(f, "34.6 MB" if review else "8.9 MB", 56, 90, BODY, 11, t["dim"])
    # select-all
    b.rect(f, W - 52, 60, 24, 24, t["accent"] if review else "none", 7, stroke=t["text"], sw=1.5)
    if review: g_check(b, f, W - 40, 72, 6, t["bg"])
    else: b.path(f, [(W - 46, 72), (W - 34, 72)], t["text"], 2)
    b.text(f, "All", W - 58, 88, BODY, 10, t["dim"], w=36, align="center")
    if review:
        clip = b.frame("recordings (scrolls)", 0, 120, W, H - 96 - 120, "#00000000", parent=f, clip=True)
        b.text(clip, "THU 24 AUG", 24, 4, BODY, 10, t["dim"], ls=2)
        old = [("+1 555 010 3321", "unknown number", "in", "10:12", "0:32", "130 KB", False), ("Plumber", "+1 555 010 6610", "out", "08:55", "6:18", "1.5 MB", True)]
        older = [("Landlord", "+1 555 010 4102", "in", "17:30", "2:47", "680 KB", True), ("Pharmacy", "+1 555 010 8835", "out", "11:05", "1:14", "300 KB", True)]
        yy = 28
        for r in old: yy = rec_row(b, clip, t, 16, yy, W - 32, r, selected=True) + 10
        b.text(clip, "TUE 15 AUG", 24, yy + 6, BODY, 10, t["dim"], ls=2); yy += 30
        for r in older: yy = rec_row(b, clip, t, 16, yy, W - 32, r, selected=True) + 10
    else:
        rec_list(b, f, t, 120, select={1, 3, 4})
    b.rect(f, 0, H - 96, W, 96, t["surface"], 0, stroke=t["text"], sw=1.2)
    ibtn(b, f, t, W / 2 - 40, H - 54, "share", kind="tonal", label="Share selected")   # a11y "Share selected"
    ibtn(b, f, t, W / 2 + 40, H - 54, "trash", kind="danger", label="Delete selected")   # a11y "Delete selected"
    nt = ("Review mode (banner Review, or Storage › Review): selection opens pre-filled with the review set; header names the set and the count ('Older than 90 days · 12 selected'), size below; list starts at the first selected row. Bar: two 48 dp icon buttons, share (muted disc; a11y \"Share selected\") and trash (danger disc; a11y \"Delete selected\") → Android's trash prompt, which keeps its text."
          if review else "Select (long-press a row): ✕ + 'N selected' in H2 and total size in Details; select-all box on the right (dash = some, ✓ = all). Bottom bar: icon buttons, share on a muted disc (a11y \"Share selected\") and trash on Theme::danger (a11y \"Delete selected\"); the confirm is Android's own trash prompt. Header crossfades with the normal one.")
    rg_end(b, f, t, lab, name, nt)
    return f


def rb_notices(b, name, x, y):
    t, f = rg_frame(b, "notice banner", name, x, y)
    b.text(f, "RECORDINGS · NOTICE", 24, 44, BODY, 10, t["dim"]); b.text(f, "Notice banner", 24, 60, SUBF, 22, t["text"], w=W - 48)
    items = [("error", "Dang, that thang won't play.", None, "Error · play failed. Danger outline + warning glyph; tap or ✕ dismisses."),
             ("info", "Trashin' needs “Allow all audio”.", "Open Access", "Info · needs access. The link replaces the '(⋮ → Access)' text hint and opens Access."),
             ("error", "Android said hell no to the trash.", None, "Error · trash denied by the system prompt."),
             ("remind", "33 recordings older than 90 days.", "Review", "Reminder · clock glyph, muted fill, Review link.")]
    yy = 116
    for kind, txt, link, cap_ in items:
        yy = rb_banner(b, f, t, yy, kind, txt, link)
        b.text(f, cap_, 24, yy + 8, BODY, 10.5, t["dim"], w=W - 48); yy += 58
    b.text(f, "MOTION", 24, yy + 4, BODY, 10, t["dim"], ls=2)
    for k, p in enumerate((0.0, 0.5, 1.0)):
        bx = 24 + k * 124
        b.rect(f, bx, yy + 28, 112, 40 * p + 2, t["bg"], 10, stroke=t["text"], sw=1, opacity=0.3 + 0.7 * p)
        b.text(f, f"{int(p * 200)} ms", bx, yy + 76, BODY, 10, t["dim"], w=112, align="center")
    b.text(f, "Grows in above the list (height 0 → full + fade, 200 ms ease-out); dismiss shrinks it back; the list slides with it.", 24, yy + 98, BODY, 11, t["text"], w=W - 48)
    rg_end(b, f, t, "notice banner", name)
    return f


def rb_notice_live(b, name, x, y):
    t, f = rg_frame(b, "notice · needs access", name, x, y)
    rec_header(b, f, t); rg_search(b, f, t)
    yy = rb_banner(b, f, t, 172, "info", "Trashin' needs “Allow all audio”.", "Open Access")
    clip = b.frame("recordings (scrolls)", 0, yy + 12, W, H - 40 - yy - 12, "#00000000", parent=f, clip=True)
    rec_list(b, clip, t, 0)
    rg_end(b, f, t, "notice · needs access", name, "Notice in context: appears above the list after a failed trash without all-audio access; 'Open Access' goes straight to the Access page.")
    return f


# ---- Settings sheets reached from Look & theme / The Lowdown (ui.rs:4166 weather, 4459 icon style, 7576 shape; edit_view.rs:860 theme picker) ----
SHAPE_CODE = ["System", "Circle", "Squircle", "Rounded", "Square", "Teardrop", "Bevel", "Notch", "Scoop", "Leaf"]   # IconShape::ALL


def st_pill_item(b, f, t, x, y, label_, on=False, w=None, col=None):
    """edit_item: 32 dp muted pill, P text; a selected choice gets a 2 dp accent ring. Returns its width."""
    w = w or round(len(label_) * 7.6 + 26)
    b.rect(f, x, y, w, 32, t["muted"], 16, stroke=t["accent"] if on else None, sw=2)
    tt(b, f, label_, x + 12, y + 8, w - 24, BODY, 12.5, col or t["text"])
    return w


def st_sheet_body(b, f, t, top, name_="sheet body"):
    """Bottom sheet (Edit sheet): 40 % scrim, surface card rounded 24 on top, max 560 dp, scrolls inside."""
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.38, name="scrim")
    return b.frame(name_, 0, top, W, H - top, t["surface"], parent=f, clip=True, radii=(24, 24, 0, 0))


def st_preset_row(b, s, t, y, nm, sub, icons, on=False, remixed=False):
    th = real_theme(f"{nm} {t['mode'].title()}")
    b.rect(s, 16, y, W - 32, 88, t["muted"], 14, stroke=t["accent"] if on else None, sw=2)
    th_ = b.frame(f"thumb {nm}", 24, y + 8, 44, 72, th["bg"], parent=s, clip=True, radii=(8, 8, 8, 8)); wp_fill(b, th_, f"{nm} {t['mode'].title()}", real=True)
    tt(b, s, nm, 80, y + 10, W - 32 - 80 - (152 if on else 16), SUBF, 15, t["text"])
    tt(b, s, sub, 80, y + 34, W - 32 - 80 - 16, BODY, 11.5, t["dim"])
    for k, col in enumerate((th["accent"], th["accent2"], th["text"])): b.ell(s, 88 + k * 16, y + 66, 6, col)
    tx = 136
    for tg in [icons] + (["remixed"] if remixed else []):
        tw = len(tg) * 7 + 16
        b.rect(s, tx, y + 57, tw, 20, t["surface"], 10); b.text(s, tg, tx, y + 60, BODY, 10.5, t["text"], w=tw, align="center"); tx += tw + 6
    if on:
        b.rect(s, W - 32 - 8 - 132, y + 6, 132, 26, t["surface"], 13)
        tt(b, s, "Next background", W - 32 - 8 - 132, y + 11, 132, BODY, 12.5, t["text"], align="center")
    return y + 92


def st_theme_sheet(b, name, x, y, state="top"):
    """Themes sheet (edit_view.rs:860-1097) opened from Settings › Look & theme › Theme (no workspace target)."""
    t = THEMES[name]; f = b.frame(f"Themes sheet · {state} · {name}", x, y, W, H, t["bg"]); wp_fill(b, f, name)
    top = H - 560
    s = st_sheet_body(b, f, t, top)
    pn = "Tang"
    if state == "presets":
        yy = 16 - 8
        b.text(s, "Presets", 16, yy, BODY, 12, t["dim"]); yy += 24
        rows = [("Tang", "4 backgrounds · original · leaf", "original", True), ("Stone", "4 backgrounds · original · squircle", "original", False),
                ("Wood", "4 backgrounds · original · round", "original", False), ("Steel", "4 backgrounds · tinted · bevel", "tinted", False),
                ("Craft", "4 backgrounds · tinted · notch", "tinted", False)]
        for nm, sub, ic, on in rows: yy = st_preset_row(b, s, t, yy, nm, sub, ic, on)
        st_pill_item(b, s, t, 16, yy + 4, "Import…  (Omarchy theme folder)")
        b.rect(f, W - 8, top + 12, 4, 120, t["dim"], 2, opacity=0.5, name="scrollbar")
    else:
        b.text(s, "Themes", 16, 16, SUBF, 21, t["text"])
        b.text(s, "Themes are presets: slap one on, then remix the thang", 16, 50, BODY, 12.5, t["dim"], w=W - 32)
        yy = 94
        if state == "top":
            b.text(s, pn, 16, yy, SUBF, 16, t["text"]); yy += 32
        else:
            b.text(s, f"{pn}, remixed", 16, yy, SUBF, 16, t["text"])
            b.text(s, "You changed the thang, it's your own gang", 16, yy + 24, BODY, 12.5, t["dim"], w=W - 32); yy += 52
            w1 = st_pill_item(b, s, t, 16, yy, "Restore preset"); st_pill_item(b, s, t, 16 + w1 + 8, yy, "Forget preset"); yy += 40
            st_pill_item(b, s, t, 16, yy, "Undo: restore previous look"); yy += 40
        b.text(s, "Look · each bit on its own, no gang-up", 16, yy + 8, BODY, 12, t["dim"]); yy += 32
        b.text(s, "Wallpaper ›  " + ("Tang #2" if state == "top" else "your own pic"), 16, yy, SUBF, 15, t["text"]); yy += 28
        w1 = st_pill_item(b, s, t, 16, yy, "Pick from the system")
        st_pill_item(b, s, t, 16 + w1 + 8, yy, "The preset's own", on=state == "top")
        st_pill_item(b, s, t, 16, yy + 40, "Leave it to the system"); yy += 80
        b.text(s, "Colours ›", 16, yy + 6, SUBF, 15, t["text"])
        st_pill_item(b, s, t, 108, yy, "From the wallpaper", on=state != "top")
        st_pill_item(b, s, t, 16, yy + 40, "Fixed (from the preset)", on=state == "top"); yy += 80
        b.text(s, "Icons ›  original · swap 'em from Home › Icons, no harangue", 16, yy, BODY, 12, t["dim"], w=W - 32); yy += 40
        st_pill_item(b, s, t, 16, yy, "Set as lock screen wallpaper"); yy += 40
        b.text(s, "Presets", 16, yy + 8, BODY, 12, t["dim"]); yy += 32
        st_preset_row(b, s, t, yy, "Tang", "4 backgrounds · original · leaf", "original", True, remixed=state != "top")
    gbar(b, f, t)
    tag_ = {"top": "applied preset", "remixed": "remixed + undo", "presets": "scrolled to Presets"}[state]
    theme_tag(b, f, t, f"Settings › Look & theme › Theme · Themes sheet · {tag_} · {name}")
    if state == "top":
        note(b, f, t, 0, 0, W, "Opened from Settings › Look & theme › Theme: Settings closes and the Themes sheet rises over home (scrim 40 %, max 560 dp, scrolls). Header = the preset's name; the Look block edits wallpaper, colours and icons each on its own; the picked choice wears a 2 dp accent ring.")
        note(b, f, t, 0, 0, W, "Order as built: intro, header, Look · each bit on its own, Wallpaper ›, Colours ›, Icons ›, Set as lock screen wallpaper (Settings only), Presets. Tap the scrim or Back to close.")
    elif state == "remixed":
        note(b, f, t, 0, 0, W, "Remixed: the header gains a line and Restore preset / Forget preset fold in (height 0 → 32 + fade). Undo: restore previous look shows for 6 s after colours were adopted from a new wallpaper, then folds away. The preset tile adds a \"remixed\" tag (fade + 3 dp rise).")
    else:
        note(b, f, t, 0, 0, W, "Scrolled to Presets: one row per preset: its wallpaper thumb (44 × 72), name, subtitle (backgrounds · icons · shape), palette dots, icon tag. The applied one wears the accent ring and Next background. Last row: Import…  (Omarchy theme folder). No Default row here; that one is only in a workspace's look sheet.")
    return f


def st_icon_sheet(b, name, x, y, loading=False):
    """Icon style sheet (ui.rs:4459-4545): opened from Settings › Look & theme › Icon style."""
    t = THEMES[name]; f = b.frame(f"Icon style sheet · {'loading' if loading else 'packs'} · {name}", x, y, W, H, t["bg"]); wp_fill(b, f, name)
    top = 300
    s = st_sheet_body(b, f, t, top)
    b.text(s, "Icon style", 20, 20, SUBF, 22, t["text"])
    rows = [("Original", "Icons as they came", None, True), ("Tinted", "One-color layer in your theme's twang · 92 % have one", None, False)]
    if not loading: rows += [("Arcticons", "Icon pack · dresses 41 / 48 apps", 85, False), ("Lawnicons", "Icon pack · dresses 37 / 48 apps", 77, False)]
    yy = 60
    for nm, d, cov, sel in rows:
        b.rect(s, 12, yy, W - 24, 72, t["muted"] if sel else t["surface"], 16, stroke=t["accent"] if sel else None, sw=2)
        for k in range(3):
            cx = 36 + k * 30
            if nm == "Tinted": tinted_icon(b, s, t, cx, yy + 22, 26, "SMV"[k])
            elif nm == "Original": b.rect(s, cx - 13, yy + 23, 26, 26, [t["accent"], t["accent2"], t["hl"]][k], 8)
            else: b.ell(s, cx, yy + 36, 13, t["text"])
        b.text(s, nm, 132, yy + 12, SUBF, 15, t["text"])
        b.text(s, d, 132, yy + 34, BODY, 11, t["dim"], w=W - 24 - 132 - 8)
        if cov: b.rect(s, 132, yy + 60, (W - 180) * cov / 100, 4, t["accent"], 2); b.rect(s, 132 + (W - 180) * cov / 100, yy + 60, (W - 180) * (100 - cov) / 100, 4, t["bg"], 2)
        yy += 80
    if loading:
        b.text(s, "Looking for icon packs…", 20, yy + 4, BODY, 12, t["dim"]); yy += 28
    b.text(s, "Packs = installed apps with an ADW/Nova appfilter. Any app a pack skips gets Tinted.", 20, yy + 8, BODY, 11, t["dim"], w=W - 40)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings › Look & theme › Icon style · {'looking for packs' if loading else 'packs found'} · {name}")
    if loading:
        note(b, f, t, 0, 0, W, "First open: Original and Tinted show at once; while the appfilter scan runs, one dim line \"Looking for icon packs…\". Found packs then fold in below (height + fade) and the line fades out.")
    else:
        note(b, f, t, 0, 0, W, "Rows: Original (\"Icons as they came\"), Tinted (share of apps with a monochrome layer), one per pack (\"Icon pack · dresses n / tot apps\" + coverage bar). The current style is the filled row with the accent ring; tap applies and closes. Scrim tap or Back closes.")
    return f


def st_shape_sheet(b, name, x, y, cur="Leaf"):
    """Icon shape picker (ui.rs:7576): scrim + card at the bottom over the Look & theme page; 96 dp cells."""
    t, f = st_frame(b, f"Icon shape picker · {cur}", name, x, y)
    st_look_rows(b, f, t, cur)
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.38, name="scrim")
    cw = 96; per = 3 if W - 24 - 24 < 4 * cw else 4
    n_rows = (len(SHAPE_CODE) + per - 1) // per
    ch = n_rows * 92 + 56
    cy = H - 12 - 22 - ch
    b.rect(f, 12, cy, W - 24, ch, t["surface"], 24, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    b.text(f, "Icon shape", 32, cy + 16, SUBF, 17, t["text"])
    for k, nm in enumerate(SHAPE_CODE):
        r_, q = divmod(k, per)
        in_row = min(per, len(SHAPE_CODE) - r_ * per)
        x0 = (W - in_row * cw) / 2 + q * cw; y0 = cy + 48 + r_ * 92
        on = nm == cur
        if on: b.rect(f, x0 + 4, y0, cw - 8, 86, t["muted"], 12)
        b.shape(f, x0 + (cw - 48) / 2, y0 + 8, 48, {"System": "Circle", "Rounded": "Round"}.get(nm, nm), t["accent"])
        b.text(f, nm, x0, y0 + 62, BODY, 11, t["text"], w=cw, align="center")
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings › Look & theme › Icon shape · picker · {cur} selected · {name}")
    note(b, f, t, 0, 0, W, f"Icon shape row opens this card over Look & theme (Settings stays open). Ten 48 dp accent swatches in IconShape::ALL order: System (the device mask's corner), Circle, Squircle, Rounded, Square, Teardrop, Bevel, Notch, Scoop, Leaf. The current one ({cur}) sits on a muted 12 dp plate.")
    note(b, f, t, 0, 0, W, "Tap a shape: it applies, the card closes and the Icon shape row's value changes. Tap the scrim or Back closes without a change.")
    return f


def st_look_rows(b, f, t, shape=None, theme_=None):
    st_subbar(b, f, t, "Look & theme")
    yy = 88
    yy = st_nav_row(b, f, t, yy, "Theme", theme_ or t.get("theme", "Tang"))
    yy = st_switch_row(b, f, t, yy, "Dark mode", "Light or dark colours for this theme; a new wallpaper never flips it", t["mode"] == "dark")
    yy = st_nav_row(b, f, t, yy, "Icon style", t.get("icon_style", "Original"))
    yy = st_nav_row(b, f, t, yy, "Wallpaper", "Opens the system wallpaper picker")
    yy = st_nav_row(b, f, t, yy, "Icon shape", shape or t.get("icon_shape", "Leaf"))
    return yy


def st_weather_form(b, name, x, y, state="off"):
    """Weather in the Lowdown card (ui.rs:4166-4330): states off / editing / error / places / on."""
    t, f = st_frame(b, f"Weather · {state}", name, x, y)
    st_subbar(b, f, t, "The Lowdown")
    st_nav_row(b, f, t, 88, "Calendars", "Which calendars show in the Lowdown")
    st_nav_row(b, f, t, 148, "Weather in the Lowdown", "Location and units (Open-Meteo)")
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.38, name="scrim")
    cw = W - 32; cx = 16; cy = 96
    place = {"off": "", "editing": "Berl", "error": "Berlni", "places": "Berlin, Germany", "on": "Berlin, Germany"}[state]
    rows = [("Location", place or "Where ya at?", "Your city stays on this phone. Only its coordinates go out."),
            ("Provider", "Open-Meteo", "Keyless open API. Sends lat, lon, units. Nothang that's you."),
            ("Refresh", "Every 2 h, unmetered", "Only while chargin' on unmetered. Never wakes your phone."),
            ("Units", "°C", "")]
    extra = (56 if state == "editing" else 0) + (24 if state == "error" else 0) + (3 * 48 if state == "places" else 0)
    ch = 108 + 3 * 72 + 44 + extra + 12 + 48 + 16
    b.rect(f, cx, cy, cw, ch, t["surface"], 24, stroke=t["text"], sw=2, shadow=(t["accent"], 4, 4))
    g_cloud(b, f, cx + 20, cy + 18, t["accent"], k=1.3)
    b.text(f, "Weather in the Lowdown", cx + 64, cy + 20, SUBF, 19, t["text"])
    b.text(f, "Off till you say so. No GPS, no account, no tracking.", cx + 20, cy + 58, BODY, 12, t["dim"], w=cw - 40)
    yy = cy + 108
    for lab, val, sub in rows:
        b.text(f, lab, cx + 20, yy, SUBF, 15, t["text"])
        if lab == "Location" and state == "editing":
            b.rect(f, cx + cw - 20 - 180, yy - 7, 180, 32, t["bg"], 16, stroke=t["accent"], sw=2)
            tt(b, f, val + "▏", cx + cw - 20 - 168, yy, 156, BODY, 13, t["text"])
        else:
            vw = min(180, len(val) * 7.8 + 26)
            b.rect(f, cx + cw - 20 - vw, yy - 7, vw, 32, t["muted"], 16)
            tt(b, f, val, cx + cw - 20 - vw + 12, yy, vw - 24, BODY, 13, t["dim"] if val == "Where ya at?" else t["text"])
        if sub: b.text(f, sub, cx + 20, yy + 30, BODY, 11, t["dim"], w=cw - 40)
        yy += 72 if sub else 44
        if lab == "Location":
            if state == "editing":
                b.rect(f, cx + 20, yy - 4, cw - 40, 48, t["accent"], 24); b.text(f, "Look it up", cx + 20, yy + 10, SUBF, 15, t["bg"], w=cw - 40, align="center"); yy += 56
            if state == "error":
                b.text(f, "Who the what? Check the spelling, or try a town next door.", cx + 20, yy - 6, BODY, 11.5, t["accent"], w=cw - 40); yy += 24
            if state == "places":
                for i, p in enumerate(("Berlin, Germany", "Berlin, New Hampshire, US", "Berlin, Wisconsin, US")):
                    b.text(f, p, cx + 20, yy + 12, BODY, 13, t["accent"] if i == 0 else t["dim"], w=cw - 40); yy += 48
    by = cy + ch - 16 - 48; bw = (cw - 40 - 12) / 2
    was_on = state == "on"; ready = state in ("places", "on")
    b.rect(f, cx + 20, by, bw, 48, t["muted"], 24)
    b.text(f, "Turn weather off" if was_on else "Not now", cx + 20, by + 14, SUBF, 14, t["text"], w=bw, align="center")
    b.rect(f, cx + 32 + bw, by, bw, 48, t["accent"] if ready else t["muted"], 24)
    b.text(f, "Save" if was_on else "Turn on", cx + 32 + bw, by + 14, SUBF, 14, t["bg"] if ready else t["dim"], w=bw, align="center")
    if state == "editing": keyboard(b, f, t, H - 290)
    gbar(b, f, t)
    cap = {"off": "first open, no place yet", "editing": "typing a place", "error": "no match", "places": "pick one of several matches", "on": "already on · edit"}[state]
    theme_tag(b, f, t, f"Settings › The Lowdown › Weather in the Lowdown · {cap} · {name}")
    notes = {
        "off": "Card at the top (96 dp down), not a bottom sheet. Nothing is on until Turn on. With no place yet, Turn on is muted and does nothing (disabled); Not now closes.",
        "editing": "Tapping Location turns the value into a text field (\"Where ya at?\") with the keyboard. Look it up grows in under it (height 0 → 56 + fade) so the form submits with a button too; the ✓ key does the same.",
        "error": "Lookup found nothing: one accent status line under Location (the copy from ui.rs:4147). While it runs the line reads \"Looking up…\".",
        "places": "Several matches: one 48 dp row each; the picked one is accent, the rest dim. Turn on is ready (accent) once a place is set.",
        "on": "Weather already on: the buttons say Turn weather off / Save. Turn weather off turns it off and closes; Save keeps the edits.",
    }
    note(b, f, t, 0, 0, W, notes[state])
    return f


def st_search_none(b, name, x, y):
    t, f = st_frame(b, "Search no match", name, x, y)
    st_back(b, f, t); st_title(b, f, t, "Settings")
    d = pill_focus(b, f, t, 160)
    pill_body(b, f, t, 16 + d, 160 + d, W - 32, q="zebra", kb=None, hint="Search settings")
    b.text(f, "No settings match", 16 + 16, 236, BODY, 13, t["dim"])
    keyboard(b, f, t, H - 300)
    gbar(b, f, t)
    theme_tag(b, f, t, f"Settings · search · no match · {name}")
    note(b, f, t, 0, 0, W, "Query with no hits: the category list folds away and one dim line \"No settings match\" folds in (height 0 → 64 + fade, ui.rs:6927). Clearing the query folds it back out and the categories return.")
    return f


def st_sheet_motion(b, name, x, y):
    t = THEMES[name]
    f = b.frame(f"Settings · sheets in / out · {name}", x, y, W, H, t["surface"], clip=True)
    b.text(f, "THEMES · ICON STYLE · ICON SHAPE · WEATHER", 24, 52, BODY, 10, t["dim"])
    b.text(f, "Sheets in / out", 24, 68, SUBF, 24, t["text"])
    cw, ch_ = 112, 200
    for row, (lab, card) in enumerate((("Bottom sheet (Themes, Icon style, Icon shape)", False), ("Top card (Weather in the Lowdown)", True))):
        oy = 120 + row * (ch_ + 72)
        b.text(f, lab, 24, oy, BODY, 12, t["text"], w=W - 48)
        for k, p in enumerate((0.0, 0.5, 1.0)):
            px_ = 24 + k * (cw + 12); py_ = oy + 26
            c = b.frame(f"p {int(p * 100)} %", px_, py_, cw, ch_, t["bg"], parent=f, clip=True, radii=(12, 12, 12, 12))
            b.rect(c, 0, 0, cw, ch_, "#000000", opacity=round(0.38 * p, 2))
            if card:
                b.rect(c, 8, 22 + 12 * (1 - p), cw - 16, 120, t["surface"], 12, stroke=t["text"], sw=1, opacity=round(max(p, 0.01), 2))
            else:
                sy = ch_ - 120 * p
                b.rect(c, 0, sy, cw, 130, t["surface"], 12, stroke=t["text"], sw=1)
            b.rect(c, 0, 0, cw, ch_, "none", 12, stroke=t["text"], sw=1.5)
            b.text(f, f"{int(p * 100)} %", px_, py_ + ch_ + 8, BODY, 10, t["dim"], w=cw, align="center")
    lines = ["Open: the scrim fades 0 → 38 % while the sheet rises from below the screen edge (or the weather card fades in with a 12 dp drop). Close runs it in reverse; the sheet stays drawn until it is fully off-screen.",
             "Rows that come and go inside a sheet (Restore / Forget preset, Undo, Look it up, found icon packs) fold: height 0 → full + fade, never a cut.",
             "Reduce motion: scrim and sheet jump to their end state."]
    yy = 120 + 2 * (ch_ + 72) + 8
    for s_ in lines: b.text(f, s_, 24, yy, BODY, 11, t["text"], w=W - 48); yy += 15 * (1 + len(s_) // 50) + 10
    theme_tag(b, f, t, f"Settings · sheets in / out · {name}")
    return f



# ================= Phase 16 — Radar page =================
def _ne_lines():
    """Natural Earth 1:50m lines bundled with tang-radar (crates/radar/data), decoded."""
    import os, struct
    raw = open(os.path.join(os.path.dirname(os.path.abspath(globals().get("__file__", "build.py"))), "../../crates/radar/data/natural_earth_50m.bin"), "rb").read()
    out, i = [], 4
    def vi():
        nonlocal i
        z = sh = 0
        while True:
            by = raw[i]; i += 1; z |= (by & 0x7F) << sh
            if not by & 0x80: break
            sh += 7
        return (z >> 1) ^ -(z & 1)
    while i + 5 <= len(raw):
        k = raw[i]; n = struct.unpack("<I", raw[i + 1:i + 5])[0]; i += 5
        x = y = 0; pts = []
        for _ in range(n): x += vi(); y += vi(); pts.append((x / 1000, y / 1000))
        out.append((k, pts))
    return out


RADAR_PLACE = (41.6, -93.6, "Des Moines")


def radar_proj(z, lat0, lon0):
    """lon/lat → artboard px: the app's 768×1024 canvas centred on the place, shown Cover-fit (W×H)."""
    import math
    n = 256 * 2 ** z
    gx = lambda lo: (lo + 180) / 360 * n
    gy = lambda la: (lambda r: (1 - math.log(math.tan(r) + 1 / math.cos(r)) / math.pi) / 2 * n)(math.radians(max(-85.0, min(85.0, la))))
    cx, cy = gx(lon0), gy(lat0); s = max(W / 768, H / 1024)
    return lambda lo, la: (W / 2 + (gx(lo) - cx) * s, H / 2 + (gy(la) - cy) * s)


RADAR_MAPS = os.path.join(os.path.dirname(os.path.abspath(globals().get("__file__", "build.py"))), "radar_maps")
# The app's radar colour code in Tang's own shades (crates/theme/themes/tang-*.toml):
# rain green, heavy yellow, severe red, hail magenta; snow = cyan-tinted whites.
RADAR_COL = {"light": dict(green="#3E7140", yellow="#6B4A12", red="#943F38", magenta="#853D80", cyan="#3E6C6F"),
             "dark": dict(green="#72C876", yellow="#E3D06A", red="#E0938A", magenta="#E183D9", cyan="#72C0C4")}


def _places():
    """places.bin (crates/radar/data): (min zoom, lat, lon, name), biggest first."""
    import struct
    raw = open(os.path.join(RADAR_MAPS, "../../../crates/radar/data/places.bin"), "rb").read()
    out, i = [], 4
    while i + 10 <= len(raw):
        mz, la, lo = struct.unpack("<Bii", raw[i:i + 9]); n = raw[i + 9]
        out.append((mz, la / 1e5, lo / 1e5, raw[i + 10:i + 10 + n].decode())); i += 10 + n
    return out


def radar_labels(b, f, t, z, lat0, lon0, top=128, bottom=H - 140):
    """Place names like the app: biggest first, more as zoom grows, never overlapping."""
    pr = radar_proj(z, lat0, lon0); boxes = [(W / 2 - 10, H / 2 - 10, W / 2 + 10, H / 2 + 10)]; n = 0
    for mz, la, lo, name in _places():
        if mz > z + 0.25: break
        x, y = pr(lo, la)
        if not (0 < x < W and top < y < bottom): continue
        w = len(name) * 6.6 + 10; bx = (x - 3, y - 9, x + 6 + w, y + 9)
        if bx[2] > W - 4 or any(bx[0] < o[2] and bx[2] > o[0] and bx[1] < o[3] and bx[3] > o[1] for o in boxes): continue
        boxes.append(bx)
        b.ell(f, x, y, 2.5, t["text"], opacity=0.67)
        b.rect(f, x + 3, y - 8, w - 4, 16, t["bg"], 4, opacity=0.6)
        b.text(f, name, x + 6, y - 7, BODY, 10, t["text"])
        n += 1
        if n >= 48: break


def radar_map(b, f, t, z=6, lines=True, place=None):
    lat0, lon0, _ = place or RADAR_PLACE
    pr = radar_proj(z, lat0, lon0)
    png = os.path.join(RADAR_MAPS, f"{t['mode']}_z{z}.png")
    if lines and os.path.exists(png):
        # Rendered by crates/radar/examples/radar_design.rs: the app's own map layers
        # (Terrain Tiles hillshade, OpenFreeMap water + roads, Census counties, Natural
        # Earth coasts/borders) in this look's ink. Shown Cover-fit like the app.
        sc = max(W / 768, H / 1024)
        b.image(f, png, W / 2 - 384 * sc, H / 2 - 512 * sc, 768 * sc, 1024 * sc, name="Base map")
        return pr
    if lines:
        style = {0: (0.55, 1.4), 1: (0.45, 1.3), 2: (0.25, 1.1), 3: (0.55, 1.3)}
        for k, pts in _ne_lines():
            q = [pr(lo, la) for lo, la in pts]
            # keep runs inside the artboard (with margin), simplify to ~2 px steps
            run = []
            def flush():
                if len(run) > 1: b.path(f, list(run), t["text"], style[k][1], opacity=style[k][0])
                run.clear()
            for p_ in q:
                if -20 < p_[0] < W + 20 and -20 < p_[1] < H + 20:
                    if not run or abs(p_[0] - run[-1][0]) + abs(p_[1] - run[-1][1]) > 2.5: run.append(p_)
                else: flush()
            flush()
    return pr


def radar_cells(b, f, t, cells, snow=False):
    """Echoes as soft blobs, banded like Ramp::themed: rain green (light rain see-through),
    heavy yellow, severe red, hail magenta; snow in cyan-tinted whites."""
    rc = RADAR_COL[t["mode"]]
    def white(h, k):
        c = [int(h[i:i + 2], 16) for i in (1, 3, 5)]
        return "#" + "".join(f"{round(v + (255 - v) * k):02X}" for v in c)
    for (cx, cy, r, band) in cells:
        if snow:
            col, op = [(white(rc["cyan"], 0.55), 0.45), (white(rc["cyan"], 0.7), 0.7), (white(rc["cyan"], 0.85), 0.88), ("#FFFFFF", 0.98), ("#FFFFFF", 0.98)][band]
        else:
            col, op = [(rc["green"], 0.35), (rc["green"], 0.75), (rc["yellow"], 0.9), (rc["red"], 0.95), (rc["magenta"], 0.98)][band]
        b.ell(f, cx, cy, r, col, opacity=op)


def radar_storm(x0, y0, sc=1.0, seed=1):
    import random
    rnd = random.Random(seed); cells = []
    for k in range(26):
        a = rnd.random() * 6.283; d = rnd.random() ** 0.7 * 90 * sc
        import math
        cx, cy = x0 + math.cos(a) * d * 1.6, y0 + math.sin(a) * d * 0.7
        core = max(0, 4 - int(d / (22 * sc)))
        cells.append((cx, cy, (26 - core * 4) * sc * (0.7 + rnd.random() * 0.5), 0))
        for band in range(1, core + 1): cells.append((cx + rnd.uniform(-6, 6), cy + rnd.uniform(-4, 4), (22 - band * 4) * sc, band))
    return cells


def radar_controls(b, f, t, y, playing=True, frac=0.45, now=0.37, credits="Natural Earth · US Census · © OpenStreetMap contributors · Terrain Tiles · IEM / NOAA", recenter=False, n=33, now_i=13, pan=False):
    b.rect(f, 20, y - 26, len(credits) * 6.6 + 16, 18, t["bg"], 8, opacity=0.7)
    b.text(f, credits, 28, y - 24, BODY, 10, t["dim"])
    b.rect(f, 12, y, W - 24, 52, t["surface"], 26, opacity=0.9, name="Radar controls")
    # play / pause (icon button, 44 dp)
    if playing:
        b.rect(f, 34, y + 17, 5, 18, t["text"], 1.5); b.rect(f, 44, y + 17, 5, 18, t["text"], 1.5)
    else:
        b.path(f, [(35, y + 16), (51, y + 26), (35, y + 36)], t["text"], 2, fill=t["text"], closed=True)
    # Timeline: one segment per frame the data has (it steps, never fills smoothly);
    # played frames filled, the shown one full height, forecast past a gap at "now".
    sx = 72; sw = W - 72 - 112 - (44 if recenter else 0)
    gap = 2; seg = (sw - 5 - gap * (n - 1)) / n; shown = min(n - 1, round(frac * (n - 1)))
    xx = sx
    for i in range(n):
        if i == now_i and i: xx += 5
        if i < shown: col, op = t["accent"], 0.6
        elif i == shown: col, op = t["accent"], 1.0
        else: col, op = t["text"], (0.13 if i >= now_i else 0.25)
        hh = 10 if i == shown else 6
        b.rect(f, xx, y + 26 - hh / 2, seg, hh, col, 2, opacity=op)
        xx += seg + gap
    if recenter:
        # Back to my place (crosshair), only once the map is panned away.
        cxr = W - 112 - 22
        b.ell(f, cxr, y + 26, 7, "none", stroke=t["text"], sw=2)
        for (x1, y1, x2, y2) in ((cxr, y + 14, cxr, y + 19), (cxr, y + 33, cxr, y + 38), (cxr - 12, y + 26, cxr - 7, y + 26), (cxr + 7, y + 26, cxr + 12, y + 26)):
            b.path(f, [(x1, y1), (x2, y2)], t["text"], 2)
    b.text(f, "−", W - 112 + 22, y + 12, SUBF, 22, t["text"])
    b.path(f, [(W - 46, y + 18), (W - 46, y + 34)], t["text"], 2.4); b.path(f, [(W - 54, y + 26), (W - 38, y + 26)], t["text"], 2.4)


def radar_header(b, f, t, title, sub):
    w = max(len(title) * 11 + 28, len(sub) * 6.8 + 28)
    b.rect(f, 16, 44, w, 58, t["surface"], 14, opacity=0.9)
    b.text(f, title, 28, 52, SUBF, 19, t["text"])
    b.text(f, sub, 28, 78, BODY, 10.5, t["dim"])
    b.ell(f, W - 38, 66, 22, t["surface"], opacity=0.9)
    kebab(b, f, t, W - 38, 66)


def radar_dots(b, f, t, n=4, cur=0):
    w = n * 14 + 16
    b.rect(f, W / 2 - w / 2, H - 52, w, 22, t["surface"], 11, opacity=0.9)
    for k in range(n): b.ell(f, W / 2 - w / 2 + 15 + k * 14, H - 41, 3.2, t["text"], opacity=1.0 if k == cur else 0.4)


def radar_frame(b, name, x, y, tag, title="Now", sub="Radar · Des Moines", cells=(), snow=False, playing=True, frac=0.37, z=6, recenter=False, place=None, pan=False):
    t = THEMES[name]
    f = b.frame(f"Radar · {tag}", x, y, W, H, t["bg"], clip=True)
    radar_map(b, f, t, z, place=place)
    radar_cells(b, f, t, cells, snow)
    lat0, lon0, _ = place or RADAR_PLACE
    radar_labels(b, f, t, z, lat0, lon0)
    b.ell(f, W / 2, H / 2, 8, t["accent"], stroke=t["bg"], sw=2.5)
    radar_header(b, f, t, title, sub)
    radar_controls(b, f, t, H - 120, playing, frac, recenter=recenter, pan=pan)
    radar_dots(b, f, t)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, f"radar · {tag}")
    return t, f


def radar_states(b, x, y):
    for i, (nm, head, body) in enumerate((
        ("Tang Light", "Fetching the radar…", "Clouds incoming, hang tight."),
        ("Tang Dark", "Where you at?", "Set a place in Weather (Settings › The Lowdown) and the radar will hang right there."),
        ("Tang Light", "No radar right now", "Every source let us down. It'll try again in a few minutes, no need to bang."))):
        t = THEMES[nm]
        f = b.frame(f"Radar · state {i + 1}", x + i * (W + 80), y, W, H, t["bg"], clip=True)
        radar_map(b, f, t, 6)
        radar_header(b, f, t, "Radar", "Des Moines" if i != 1 else "")
        b.rect(f, 28, H / 2 - 60, W - 56, 120, t["surface"], 18, opacity=0.95)
        b.text(f, head, 48, H / 2 - 42, SUBF, 18, t["text"], w=W - 96)
        b.text(f, body, 48, H / 2 - 12, BODY, 11.5, t["dim"], w=W - 96)
        radar_controls(b, f, t, H - 120, False, 0.0, 0.0, "Natural Earth")
        radar_dots(b, f, t)
        theme_tag(b, f, t, ["radar · loading", "radar · no place", "radar · all sources down"][i])


def radar_keys(b, x, y):
    t = THEMES["Tang Dark"]
    f = b.frame("Radar · sources sheet", x, y, W, H, t["bg"], clip=True)
    radar_map(b, f, t, 6)
    radar_cells(b, f, t, radar_storm(150, 640, 1.0, 5))
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.45)
    cy = 56
    b.rect(f, 12, cy, W - 24, 600, t["surface"], 20)
    b.text(f, "Radar sources", 28, cy + 18, SUBF, 19, t["text"])
    b.path(f, [(W - 46, cy + 22), (W - 32, cy + 36)], t["text"], 2.2); b.path(f, [(W - 32, cy + 22), (W - 46, cy + 36)], t["text"], 2.2)
    b.text(f, "Free: US radar and the HRRR forecast (US), RainViewer worldwide. Add a key for forecasts everywhere.", 28, cy + 54, BODY, 11, t["dim"], w=W - 56)
    yy = cy + 108
    for lab, val, help_, lim, day, use in (
            ("Rainbow Weather key", "rbw_••••••••••••••3f9a", "Forecast to +2 h, worldwide · Working · 25 frames", "10000", "5", "10000 of 10000 requests this month · used up, back on the 5th"),
            ("WeatherAPI.com key", "", "Forecast to +1 h, US & Europe · Not set", "", "", "0 requests this month")):
        b.text(f, lab, 28, yy, SUBF, 13, t["text"])
        b.rect(f, 28, yy + 22, W - 56, 48, t["muted"], 12)
        b.text(f, val or "Paste key", 42, yy + 38, BODY, 13, t["text"] if val else t["dim"])
        b.text(f, help_, 28, yy + 78, BODY, 10, t["dim"], w=W - 56)
        rw = W - 56 - 96 - 8
        b.text(f, "Requests per month", 28, yy + 100, BODY, 10, t["dim"])
        b.text(f, "Resets on day", 28 + rw + 8, yy + 100, BODY, 10, t["dim"])
        b.rect(f, 28, yy + 116, rw, 44, t["muted"], 12)
        b.text(f, lim or "Free plan", 42, yy + 130, BODY, 13, t["text"] if lim else t["dim"])
        b.rect(f, 28 + rw + 8, yy + 116, 96, 44, t["muted"], 12)
        b.text(f, day or "1st", 42 + rw + 8, yy + 130, BODY, 13, t["text"] if day else t["dim"])
        b.text(f, use, 28, yy + 168, BODY, 10, t["dim"], w=W - 56)
        yy += 206
    b.rect(f, 28, yy, W - 56, 48, t["text"], 24)
    b.text(f, "Save", 28, yy + 14, SUBF, 15, t["bg"], w=W - 56, align="center")
    theme_tag(b, f, t, "radar · ⋮ → sources")


def radar_controls_doc(b, x, y):
    t = THEMES["Tang Light"]
    f = b.frame("Radar controls · states", x, y, W, H, t["bg"], clip=True)
    b.text(f, "Radar controls", 24, 28, SUBF, 21, t["text"])
    yy = 90
    for cap, kw in (("Playing · steps one segment per frame", dict(playing=True, frac=0.30)),
                    ("Paused · tapped a segment (scrub)", dict(playing=False, frac=0.20)),
                    ("In the forecast · past the gap at now", dict(playing=True, frac=0.72)),
                    ("Panned away · Back to my place shows", dict(playing=True, frac=0.37, recenter=True, pan=True))):
        b.text(f, cap, 24, yy, BODY, 11, t["dim"])
        radar_controls(b, f, t, yy + 44, credits="Natural Earth · IEM / NOAA", **kw)
        yy += 150
    b.text(f, "Targets 44 dp: Play/Pause · timeline (one segment and tap target per frame, TalkBack 'Timeline') · Back to my place (fades in once panned) · Zoom out · Zoom in. Credits pill above, one line, ellipsised.", 24, yy, BODY, 10.5, t["dim"], w=W - 48)


def radar_spec(b, x, y):
    f = b.frame("Phase 16 spec", x, y, 412, 892, P["paper"])
    b.text(f, "Phase 16 — Radar page", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("Page", "A page type like Feed and Recordings: any slot, any workspace (home edit › Brang in a page › Radar). Opens on the Lowdown's weather place; zoom 2 (whole world) – 16 (house level) kept per page."),
        ("Map", "One finger pans the map; two fingers pinch to zoom (snaps to a whole level, eases). Pages swipe from the strip below the controls (the page dots). The first two map drags show 'Swipe below the controls to swang pages.' The map one level in and out is drawn ahead, so −/+ land sharp; Back to my place glides home. Layers bottom up: hillshade (Terrain Tiles, ink), water + rivers (OpenFreeMap, cyan), roads by class and zoom (OpenFreeMap), US county lines from 7 and city limits from 9 (Census), coasts and borders (Natural Earth), place names (biggest first, never overlapping)."),
        ("Sources", "Merged on one dBZ scale, best first: IEM NEXRAD (US) · Rainbow (key) · WeatherAPI (key) · RainViewer (world, past only) · HRRR forecast (US, to +18 h). Each fades in over 28 px at its edge; a failing source backs off and the rest carry the map."),
        ("Colours", "The usual radar code in the look's own shades: rain green (light rain see-through), heavy yellow, severe red, hail (60+ dBZ) magenta; snow in cyan-tinted whites. Map in the look's ink."),
        ("Loop", "−2 h … +6 h. 8 motion-morphed in-betweens per frame, no cross-fade (stacked see-through frames flashed). Never runs past a frame still loading. Holds 1.2 s on the last frame. Reduce motion: opens paused."),
        ("Header", "Clock time of the frame, 12-hour ('Now', '9:40 pm', '11:20 pm') · Radar/Forecast · place. ⋮ opens Radar sources (keys, with Working / Not working status)."),
        ("States", "Fetching · no place set · every source down: a centred card that fades in and out."),
        ("Cost", "Fetches only while the page is on screen. Frame lists at most every 5 min (IEM), 10 (RainViewer), 30 (HRRR, Rainbow, WeatherAPI). Tiles cached for a whole loop; paid tiles kept on disk 8 h."),
        ("Budgets", "Paid keys: requests per month (blank = the free plan: Rainbow 10,000, WeatherAPI 100,000) and an optional reset day. Every request counted (survives restarts), the month paced. 429 pauses an hour; 403 with a reset day waits for it, retrying hourly through that day and the next."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 15, BODY, 11.5, P["navy"], w=364)
        yy += 15 + 16 * (1 + len(d) // 50) + 14


# ---------------- Phase 19: onboarding wizard ----------------
OB_STEPS = ["Welcome", "Bring your stuff", "Look", "Home and grid", "Workspaces and pages", "Feed", "Read aloud",
            "Lowdown and weather", "Calls and recordings", "Notifications and gestures", "Make Tang your home", "Done"]


def ob_dots(b, f, t, cur, y=56):
    n = len(OB_STEPS); gap = 14; w = (n - 1) * gap
    x0 = W / 2 - w / 2
    for k in range(n):
        if k == cur: b.rect(f, x0 + k * gap - 9, y - 4, 18, 8, t["text"], 4)
        else: b.ell(f, x0 + k * gap, y, 3.2, t["text"], opacity=1.0 if k < cur else 0.35)


def ob_close(b, f, t):
    b.ell(f, W - 36, 56, 20, t["surface"], opacity=0.9)
    b.path(f, [(W - 42, 50), (W - 30, 62)], t["text"], 2.2); b.path(f, [(W - 30, 50), (W - 42, 62)], t["text"], 2.2)


def ob_footer(b, f, t, action="Next", back=True, skip=True, y=None, w_=None, bar=True):
    y = H - 92 if y is None else y
    W = w_ or globals()["W"]
    b.rect(f, 0, y - 16, W, 108, t["bg"], 0, opacity=0.96)
    if back: b.text(f, "Back", 24, y + 11, SUBF, 14, t["text"])
    if skip: b.text(f, "Skip", 104, y + 11, SUBF, 14, t["dim"])
    w = max(112, len(action) * 10 + 40)
    btn(b, f, t, W - 24 - w, y, w, action)
    if bar: b.rect(f, W / 2 - 54, y + 78, 108, 4, t["text"], 2, opacity=0.6)


def ob_frame(b, name, x, y, i, title, line, action="Next", back=True, skip=True, tag=None):
    t = THEMES[name]
    f = b.frame(f"Onboarding · {i + 1:02d} {OB_STEPS[i]}" + (f" · {tag}" if tag else ""), x, y, W, H, t["bg"], clip=True)
    ob_dots(b, f, t, i); ob_close(b, f, t)
    b.text(f, title, 24, 96, SUBF, 24, t["text"], w=W - 48)
    b.text(f, line, 24, 96 + 34 * (1 + len(title) // 26), BODY, 12, t["dim"], w=W - 48)
    ob_footer(b, f, t, action, back, skip)
    return t, f


def ob_card(b, f, t, x, y, w, h, head, sub, sel=False, glyph=None, pressed=False, focused=False):
    if focused: b.rect(f, x - 4, y - 4, w + 8, h + 8, "none", 20, stroke=t["accent"], sw=2)
    b.rect(f, x + (2 if pressed else 0), y + (2 if pressed else 0), w, h, t["muted"] if pressed else t["surface"], 16, stroke=t["accent"] if sel else t["text"], sw=3 if sel else 1.5, shadow=(t["accent"], 3, 3) if sel else None)
    gx = x + 16
    if glyph: b.ell(f, gx + 14, y + h / 2, 14, t["muted"]); glyph(b, f, gx + 4, y + h / 2 - 10, t["text"]); gx += 40
    b.text(f, head, gx, y + 14, SUBF, 15, t["text"], w=w - (gx - x) - 40)
    if sub: b.text(f, sub, gx, y + 38, BODY, 10.5, t["dim"], w=w - (gx - x) - 40)
    b.ell(f, x + w - 22, y + 22, 8, t["accent"] if sel else "none", stroke=t["text"], sw=1.5)


def ob_mini_home(b, f, t, x, y, w, h, name=None, cols=5, rows=5, labels=True):
    """Scaled live home preview: wallpaper, wordmark, grid, dock row, command bar."""
    fr = b.frame("home preview", x, y, w, h, t["bg"], parent=f, clip=True, radii=(18, 18, 18, 18))
    wp_fill(b, fr, name or ("Tang Light" if t["mode"] == "light" else "Tang Dark"))
    b.rect(f, x, y, w, h, "none", 18, stroke=t["text"], sw=1.5)
    for col, o in ((t["accent"], 3), (t["text"], 0)): b.text(fr, "Tang", 12 + o, 14 + o, DISP, 26, col)
    s = min((w - 24) / cols * 0.62, 26); gx = (w - 24) / cols; top = 64
    for r_ in range(rows):
        for c_ in range(cols):
            if (r_ * cols + c_) % 3 == 1: continue
            tile(b, fr, 12 + c_ * gx + (gx - s) / 2, top + r_ * (s + (16 if labels else 8)), s, "ABCDEFGHJKMNPRST"[(r_ * cols + c_) % 16], t, t["accent2"])
    dy = h - 74
    for c_ in range(cols): tile(b, fr, 12 + c_ * gx + (gx - s) / 2, dy, s, "PMCSB"[c_ % 5], t, t["accent"])
    b.rect(fr, 10, h - 36, w - 20, 26, t["surface"], 13)
    b.text(fr, "Do that thang…", 22, h - 30, BODY, 9, t["dim"])
    return fr


def ob_toggle_row(b, f, t, y, head, sub, on):
    b.text(f, head, 24, y, SUBF, 14, t["text"], w=W - 110)
    if sub: b.text(f, sub, 24, y + 22, BODY, 10, t["dim"], w=W - 110)
    toggle(b, f, t, W - 60, y + 4, on)


def ob_welcome(b, x, y):
    t = THEMES["Tang Dark"]
    f = b.frame("Onboarding · 01 Welcome", x, y, W, H, t["bg"], clip=True)
    wp_fill(b, f, "Tang Dark")
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.25)
    wordmark(b, f, t, 40, 250, 96)
    b.rect(f, 24, 420, W - 48, 150, t["surface"], 20, opacity=0.95)
    b.text(f, "Welcome to Tang, let's get this thang hangin'.", 44, 440, SUBF, 20, t["text"], w=W - 88)
    b.text(f, "A private home screen. Everything it learns stays on this phone.", 44, 512, BODY, 11.5, t["dim"], w=W - 88)
    btn(b, f, t, 24, H - 168, W - 48, "Get started")
    btn(b, f, t, 24, H - 114, W - 48, "Restore from backup", primary=False)
    b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.6)
    theme_tag(b, f, t, "onboarding · welcome")


def ob_bring(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 1, "Bring your stuff", "Start clean or bring your old home along. Nothing changes until you tap Next.")
    yy = 176
    for head, sub, sel in (("Start fresh", "A clean grid, with your most-used apps in the dock", False),
                           ("Copy my current home", "Pixel Launcher layout found: 4 pages, 38 apps", True),
                           ("Restore a Tang backup", "A Tang .tar or layout.toml file", False)):
        ob_card(b, f, t, 24, yy, W - 48, 76, head, sub, sel); yy += 88
    b.text(f, "PREVIEW", 24, yy + 6, BODY, 10, t["dim"], ls=2)
    ob_mini_home(b, f, t, W / 2 - 92, yy + 26, 184, 300)
    theme_tag(b, f, t, "onboarding · bring")


def ob_look(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 2, "Pick your look", "A theme sets wallpapers, icons and colours. Change any part later on its own.")
    ws = (W - 48 - 16) / 3
    for j, (th, k) in enumerate((("Tang", 1), ("Stone", 1), ("Craft", 1))):
        theme_card(b, f, t, 24 + j * (ws + 8), 168, ws, 150, th, th, k, "dark" if th == "Tang" else "light", sel=j == 0)
    for j, lab in enumerate(("Light", "Dark", "Auto")):
        on = lab == "Auto"
        b.rect(f, 24 + j * 92, 340, 84, 36, t["text"] if on else t["muted"], 18)
        b.text(f, lab, 24 + j * 92, 349, SUBF, 13, t["bg"] if on else t["text"], w=84, align="center")
    ob_mini_home(b, f, t, W / 2 - 92, 396, 184, 360, "Tang Dark")
    theme_tag(b, f, t, "onboarding · look")


def ob_grid(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 3, "Set up your home", "Size the grid and the dock. The preview updates as you go.")
    b.text(f, "Grid", 24, 170, SUBF, 14, t["text"])
    for j, (lab, val) in enumerate((("Columns", "5"), ("Rows", "5"))):
        xx = 24 + j * 186
        b.text(f, lab, xx, 196, BODY, 10, t["dim"])
        b.rect(f, xx, 214, 172, 40, t["muted"], 20)
        b.text(f, "−", xx + 14, 222, SUBF, 16, t["text"]); b.text(f, val, xx, 222, SUBF, 16, t["text"], w=172, align="center"); b.text(f, "+", xx + 146, 222, SUBF, 16, t["text"])
    ob_toggle_row(b, f, t, 276, "Icon labels", "Names under icons", True)
    ob_toggle_row(b, f, t, 326, "Command bar", "Search and actions below the dock", True)
    ob_mini_home(b, f, t, W / 2 - 92, 386, 184, 380)
    theme_tag(b, f, t, "onboarding · grid")


def ob_pages(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 4, "Workspaces and pages", "Each workspace is a set of pages. Drag to reorder, ✕ to remove.")
    yy = 170
    for ws_, pages_ in (("Home", ["Feed", "Home", "Radar"]), ("Work", ["Home", "Recordings"])):
        b.rect(f, 24, yy, W - 48, 140, t["surface"], 18, stroke=t["text"], sw=1.5)
        b.text(f, ws_, 40, yy + 14, SUBF, 16, t["text"])
        for j, p_ in enumerate(pages_):
            px = 40 + j * 82
            b.rect(f, px, yy + 46, 74, 78, t["muted"], 12)
            b.text(f, p_, px, yy + 76, SUBF, 11, t["text"], w=74, align="center")
            b.text(f, "✕", px + 58, yy + 50, BODY, 10, t["dim"])
        b.rect(f, 40 + len(pages_) * 82, yy + 46, 74, 78, "none", 12, stroke=t["dim"], sw=1.5)
        b.text(f, "+", 40 + len(pages_) * 82, yy + 70, SUBF, 22, t["dim"], w=74, align="center")
        yy += 156
    b.text(f, "Add workspace", 24, yy + 4, SUBF, 14, t["accent"])
    b.text(f, "PAGE TYPES", 24, yy + 44, BODY, 10, t["dim"], ls=2)
    for j, (p_, d_) in enumerate((("Lowdown", "Today at a glance"), ("Radar", "Needs a place · step 8"), ("Chat", "Coming later"))):
        b.rect(f, 24, yy + 64 + j * 52, W - 48, 44, t["surface"], 12)
        b.text(f, p_, 40, yy + 76 + j * 52, SUBF, 13, t["text"]); b.text(f, d_, 150, yy + 79 + j * 52, BODY, 10, t["dim"])
    theme_tag(b, f, t, "onboarding · pages")


def ob_feed(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 5, "What you into?", "Pick topics to start your feed. Everything is fetched by this phone, no account.")
    chips = ["Tech", "Science", "Crypto", "Design", "World", "Business", "Gaming", "Linux", "Privacy", "Space", "Food", "Sport"]
    xx, yy = 24, 170
    for j, c_ in enumerate(chips):
        w_ = len(c_) * 9 + 32
        if xx + w_ > W - 24: xx = 24; yy += 44
        on = j in (0, 2, 7, 8)
        b.rect(f, xx, yy, w_, 34, t["text"] if on else t["surface"], 17, stroke=t["text"], sw=1.5)
        b.text(f, c_, xx, yy + 8, BODY, 12, t["bg"] if on else t["text"], w=w_, align="center")
        xx += w_ + 8
    yy += 60
    b.text(f, "Add a site", 24, yy, SUBF, 14, t["text"])
    b.rect(f, 24, yy + 24, W - 48 - 80, 44, t["muted"], 12); b.text(f, "example.com", 38, yy + 38, BODY, 12, t["dim"])
    btn(b, f, t, W - 24 - 72, yy + 25, 72, "Add")
    b.text(f, "Import OPML", 24, yy + 84, SUBF, 13, t["accent"])
    ob_toggle_row(b, f, t, yy + 124, "Smart topics", "Sorts stories on this phone · 23 MB download", True)
    ob_toggle_row(b, f, t, yy + 178, "Refresh on Wi-Fi only", None, True)
    theme_tag(b, f, t, "onboarding · feed")


def ob_voice(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 6, "Pick a voice", "Tang can read articles to you. The Tang voice runs on this phone.")
    yy = 170
    for nm, sub, sel in (("Tang · Heart", "Tang voice", True), ("Tang · Michael", "Tang voice", False), ("Phone voice", "English (US) · offline", False)):
        b.rect(f, 24, yy, W - 48, 60, t["surface"], 14, stroke=t["accent"] if sel else t["text"], sw=3 if sel else 1.5)
        b.text(f, nm, 40, yy + 10, SUBF, 14, t["text"]); b.text(f, sub, 40, yy + 34, BODY, 10, t["dim"])
        b.rect(f, W - 24 - 96, yy + 13, 84, 34, t["muted"], 17); b.text(f, "Hear it", W - 24 - 96, yy + 21, SUBF, 12, t["text"], w=84, align="center")
        yy += 70
    b.rect(f, 24, yy + 8, W - 48, 118, t["surface"], 16)
    b.text(f, "Get the Tang voice", 40, yy + 22, SUBF, 15, t["text"])
    b.text(f, "139 MB + fast voice 25 MB · Wi-Fi only", 40, yy + 46, BODY, 10, t["dim"])
    b.rect(f, 40, yy + 74, W - 80 - 92, 8, t["muted"], 4); b.rect(f, 40, yy + 74, (W - 80 - 92) * 0.42, 8, t["accent"], 4)
    b.text(f, "42 %", 40, yy + 90, BODY, 10, t["dim"])
    b.text(f, "Cancel", W - 24 - 76, yy + 70, SUBF, 13, t["text"])
    slider_row(b, f, t, 24, yy + 150, W - 48, "Reading speed", 0.4, "0.5x", "4x")
    theme_tag(b, f, t, "onboarding · voice")


def ob_place(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 7, "Where you hangin'?", "A place gives the Lowdown its weather and the Radar its map.")
    b.rect(f, 24, 168, W - 48, 48, t["surface"], 24, stroke=t["text"], sw=1.5)
    glyph_pin(b, f, 40, 180, t["text"]); b.text(f, "Use my location", 70, 182, SUBF, 14, t["text"])
    b.text(f, "or", 24, 230, BODY, 11, t["dim"], w=W - 48, align="center")
    b.rect(f, 24, 254, W - 48 - 80, 44, t["muted"], 12); b.text(f, "Des Moi▏", 38, 268, BODY, 13, t["text"])
    btn(b, f, t, W - 24 - 72, 255, 72, "Set")
    b.rect(f, 24, 304, W - 48 - 80, 44, t["surface"], 12, stroke=t["text"], sw=1); b.text(f, "Des Moines, Iowa", 38, 318, BODY, 12, t["text"])
    b.text(f, "Units", 24, 372, SUBF, 14, t["text"])
    for j, lab in enumerate(("°F", "°C")):
        on = j == 0
        b.rect(f, 24 + j * 64, 398, 56, 34, t["text"] if on else t["muted"], 17); b.text(f, lab, 24 + j * 64, 406, SUBF, 13, t["bg"] if on else t["text"], w=56, align="center")
    b.text(f, "From your phone's region", 160, 408, BODY, 10, t["dim"])
    b.text(f, "On the Lowdown", 24, 458, SUBF, 14, t["text"])
    ob_toggle_row(b, f, t, 488, "Weather", None, True)
    ob_toggle_row(b, f, t, 528, "Calendar", "Asks for calendar access", True)
    ob_toggle_row(b, f, t, 584, "Reminders", None, False)
    theme_tag(b, f, t, "onboarding · place")


def ob_calls(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 8, "Call recordings", "GrapheneOS can record calls. Tang lists them, plays them and keeps them on this phone.")
    b.rect(f, 24, 176, W - 48, 130, t["surface"], 16)
    b.text(f, "Before you record", 40, 192, SUBF, 15, t["text"])
    b.text(f, "Some places need everyone on the call to agree. Check the law where you and they are.", 40, 220, BODY, 10.5, t["dim"], w=W - 80)
    ob_toggle_row(b, f, t, 330, "Show call recordings", "Off by default", False)
    b.text(f, "Keep for", 24, 388, SUBF, 14, t["dim"])
    b.rect(f, 24, 412, W - 48, 44, t["muted"], 12, opacity=0.5); b.text(f, "Forever", 38, 426, BODY, 12, t["dim"])
    theme_tag(b, f, t, "onboarding · calls")


def ob_notify(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 9, "Notifications and gestures", "Badges and the Lowdown need notification access. Gestures are yours to pick.")
    ob_toggle_row(b, f, t, 216, "App badges", "Opens Android's notification access", False)
    b.text(f, "Swipe down on home", 24, 286, SUBF, 14, t["text"])
    for j, lab in enumerate(("Notifications", "Search")):
        on = j == 0
        b.rect(f, 24 + j * 136, 312, 128, 36, t["text"] if on else t["muted"], 18); b.text(f, lab, 24 + j * 136, 321, SUBF, 12, t["bg"] if on else t["text"], w=128, align="center")
    ob_toggle_row(b, f, t, 376, "Double-tap to lock", "Needs Accessibility. Tang only uses it to lock the screen.", False)
    theme_tag(b, f, t, "onboarding · notifications")


def ob_role(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 10, "Make Tang your home", "Then the home button brangs you here.", action="Set as home")
    ob_mini_home(b, f, t, W / 2 - 110, 190, 220, 400, "Tang Dark")
    theme_tag(b, f, t, "onboarding · home role")


def ob_done(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 11, "All set, thang!", "Here's what you picked. Tap Edit to change any of it.", action="Finish", skip=False)
    yy = 168
    for k_, v_ in (("Home", "Copied from Pixel Launcher"), ("Look", "Tang · Auto"), ("Grid", "5 × 5 · labels on"), ("Pages", "2 workspaces · 5 pages"),
                   ("Feed", "4 topics · smart topics on"), ("Voice", "Tang · Heart · 1.5x"), ("Place", "Des Moines · °F"), ("Calls", "Off"),
                   ("Badges", "Off"), ("Home app", "Tang")):
        b.text(f, k_, 24, yy, SUBF, 13, t["text"]); b.text(f, v_, 120, yy + 2, BODY, 11, t["dim"], w=210)
        b.text(f, "Edit", W - 60, yy, SUBF, 12, t["accent"])
        yy += 50
    theme_tag(b, f, t, "onboarding · done")


def ob_state_refused(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 7, "Where you hangin'?", "A place gives the Lowdown its weather and the Radar its map.", tag="location refused")
    b.rect(f, 24, 168, W - 48, 120, t["surface"], 16, stroke=t["text"], sw=1.5)
    b.text(f, "No location, no problem", 40, 184, SUBF, 15, t["text"])
    b.text(f, "Type a place instead. To use your location later: Settings › Apps › Tang › Permissions.", 40, 212, BODY, 10.5, t["dim"], w=W - 80)
    b.rect(f, 24, 304, W - 48 - 80, 44, t["muted"], 12); b.text(f, "Type a place", 38, 318, BODY, 13, t["dim"])
    btn(b, f, t, W - 24 - 72, 305, 72, "Set")
    theme_tag(b, f, t, "onboarding · refused")


def ob_state_later(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 5, "What you into?", "", tag="finish later")
    b.rect(f, 0, 0, W, H, "#000000", opacity=0.4)
    b.rect(f, 32, H / 2 - 110, W - 64, 200, t["surface"], 22, stroke=t["text"], shadow=(t["accent"], 4, 4))
    b.text(f, "Finish later?", 56, H / 2 - 88, SUBF, 19, t["text"])
    b.text(f, "Tang keeps what you picked and comes back to this step next time.", 56, H / 2 - 56, BODY, 11, t["dim"], w=W - 112)
    btn(b, f, t, 56, H / 2 + 20, 132, "Finish later", primary=False)
    btn(b, f, t, W - 56 - 132, H / 2 + 20, 132, "Keep going")
    theme_tag(b, f, t, "onboarding · ✕")


def ob_state_new(b, x, y):
    t = THEMES["Tang Dark"]
    f = b.frame("Onboarding · What's new", x, y, W, H, t["bg"], clip=True)
    ob_close(b, f, t)
    b.text(f, "New in Tang 1.2", 24, 96, SUBF, 24, t["text"])
    b.text(f, "Two new thangs to set up. Your other choices stay as they are.", 24, 132, BODY, 12, t["dim"], w=W - 48)
    for j, (h_, s_) in enumerate((("Radar page", "Live rain and snow for your place"), ("Read aloud", "The Tang voice reads articles to you"))):
        ob_card(b, f, t, 24, 186 + j * 88, W - 48, 76, h_, s_, j == 0)
    ob_footer(b, f, t, "Set up", back=False, skip=True)
    theme_tag(b, f, t, "onboarding · update")


def ob_state_landscape(b, x, y):
    t = THEMES["Tang Light"]
    f = b.frame("Onboarding · 06 Feed · landscape", x, y, H, W, t["bg"], clip=True)
    ob_dots(b, f, t, 5, y=28)
    b.ell(f, H - 36, 30, 18, t["surface"], opacity=0.9)
    b.path(f, [(H - 42, 24), (H - 30, 36)], t["text"], 2.2); b.path(f, [(H - 30, 24), (H - 42, 36)], t["text"], 2.2)
    b.text(f, "What you into?", 24, 56, SUBF, 22, t["text"], w=300)
    b.text(f, "Pick a few topics. The Feed learns the rest.", 24, 92, BODY, 11.5, t["dim"], w=300)
    for j, (h_, s_) in enumerate((("Tech", "12 feeds"), ("Science", "8 feeds"), ("World", "10 feeds"), ("Linux", "6 feeds"))):
        ob_card(b, f, t, 340 + (j % 2) * 236, 56 + (j // 2) * 84, 220, 72, h_, s_, j in (0, 3))
    ob_footer(b, f, t, "Next", y=W - 76, w_=H, bar=False)
    theme_tag(b, f, t, "onboarding · landscape: two columns, footer stays")


def ob_state_bigfont(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 9, "", "", tag="200 % font")
    b.rect(f, 0, 80, W, 60, t["bg"])
    b.text(f, "Pang when it matters", 24, 90, SUBF, 40, t["text"], w=W - 48)
    b.text(f, "Badges and the swipe-down shade.", 24, 196, BODY, 22, t["dim"], w=W - 48)
    yy = 280
    for h_, on in (("Badges", False), ("Swipe down for shade", True)):
        b.text(f, h_, 24, yy, SUBF, 26, t["text"], w=W - 120); toggle(b, f, t, W - 60, yy + 8, on); yy += 96
    b.rect(f, W - 8, 260, 4, 200, t["dim"], 2, opacity=0.6)
    b.rect(f, 0, H - 200, W, 92, t["bg"], 0, opacity=0.0)
    theme_tag(b, f, t, "onboarding · 200 %: content scrolls, footer fixed")


def ob_state_dlerror(b, x, y):
    t, f = ob_frame(b, "Tang Light", x, y, 6, "Hear it sang", "The Tang voice reads articles to you, on this phone.", tag="download error")
    ob_card(b, f, t, 24, 168, W - 48, 76, "Tang voice", "Heart · 82 MB · Wi-Fi only", True)
    b.rect(f, 24, 260, W - 48, 132, t["surface"], 16, stroke=t["danger"], sw=2)
    b.ell(f, 48, 284, 10, t["danger"]); b.text(f, "!", 42, 275, SUBF, 13, t["on_danger"], w=12, align="center")
    b.text(f, "Download stopped at 31 MB", 66, 274, SUBF, 14, t["text"], w=W - 120)
    b.text(f, "The Wi-Fi dropped. Tang will pick up where it left off.", 40, 304, BODY, 10.5, t["dim"], w=W - 80)
    btn(b, f, t, 40, 340, 112, "Retry")
    btn(b, f, t, 164, 340, 168, "Use phone voice", primary=False)
    theme_tag(b, f, t, "onboarding · download failed: Retry or fall back; Next still works")


def ob_state_role_refused(b, x, y):
    t, f = ob_frame(b, "Tang Dark", x, y, 10, "Make Tang your home", "Then the home button brangs you here.", action="Try again", tag="home role refused")
    ob_mini_home(b, f, t, W / 2 - 90, 180, 180, 300, "Tang Dark")
    b.rect(f, 24, 500, W - 48, 110, t["surface"], 16, stroke=t["text"], sw=1.5)
    b.text(f, "Tang isn't your home yet", 40, 516, SUBF, 15, t["text"])
    b.text(f, "Everything you set up is saved. Pick Tang later in Settings › Apps › Default apps › Home app.", 40, 544, BODY, 10.5, t["dim"], w=W - 80)
    theme_tag(b, f, t, "onboarding · role refused")


def ob_spec(b, x, y):
    f = b.frame("Phase 19 spec", x, y, 412, 892, P["paper"])
    b.text(f, "Phase 19 — Onboarding wizard", 24, 26, SUBF, 21, P["navy"], w=364)
    rules = [
        ("When", "First launch; after an update, only new steps (What's new); any time from Settings › Set up Tang again."),
        ("Frame", "Progress dots (current is a bar) · ✕ asks Finish later? · title (Tang voice) · one line · content scrolls under a fixed footer: Back, Skip, Next (or the step's action)."),
        ("Skip", "Every step. Skipping keeps the step's default; closing keeps choices made so far and resumes at that step."),
        ("Permissions", "Asked on the step that needs them, after a one-line reason. A refusal shows how to grant it later; nothing blocks."),
        ("Motion", "Steps slide sideways (Back the other way); previews and cards fade and move, nothing pops. 120 Hz."),
        ("Colour", "From the wallpaper picked in Look; Tang Light / Dark before that."),
        ("Network", "Only downloads the user picks (Tang voice, smart topics, feeds), with sizes, Wi-Fi only by default."),
        ("Access", "TalkBack reads every step; 200 % fonts and landscape fit (content scrolls)."),
    ]
    yy = 72
    for h_, d in rules:
        b.text(f, h_.upper(), 24, yy, BODY, 10, P["crimson"], ls=2)
        b.text(f, d, 24, yy + 18, BODY, 11, P["navy"], w=364)
        yy += 30 + 15 * (len(d) // 46 + 1)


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
        # G13: the old "sprang back" frame is replaced by the overflow placement strips (sec homegaps)
        v2_settings(b, "Stone Light", X0 + 5 * GAP, Y2)
        v2_home_search(b, "Stone Light", X0 + 6 * GAP, Y2)
        v2_home_search_t9(b, "Steel Dark", X0 + 7 * GAP, Y2)
        sys.modules[__name__].FS = 2.0   # (module attr: polish runs this block on a copy of globals) Android Font size at its largest step: labels and pill text double, layout stays
        v2_home(b, "Stone Light", X0 + 8 * GAP, Y2, tag="home · font size 2× (rem sizing)")
        sys.modules[__name__].FS = 1.0
        WP_ONCE.append(1); v2_home(b, "Stone Dark", X0 + 9 * GAP, Y2, tag="home · Stone 1 (a light wallpaper) in dark mode")
    elif sec == "homegaps":
        Y = 0; G2 = H + 200
        label(b, "Widget drag (G5)", X0, Y - 60)
        wd_strip(b, "Stone Light", X0, Y)
        label(b, "Overflow placement outcomes: new page · pushed right · all packed (G13)", X0, Y + G2 - 60)
        op_strips(b, X0, Y + G2)
        Y4 = Y + 4 * G2
        label(b, "Safe mode (G15) · Home · Undo after remove (G1)", X0, Y4 - 60)
        safe_mode(b, X0, Y4); safe_mode(b, X0 + GAP, Y4, pressed=True)
        WP_ONCE.append(2); undo_home(b, "Stone Light", X0 + 2 * GAP, Y4, "enter")
        WP_ONCE.append(2); undo_home(b, "Stone Light", X0 + 3 * GAP, Y4, "live")
        WP_ONCE.append(3); undo_home(b, "Steel Dark", X0 + 4 * GAP, Y4, "live")
        WP_ONCE.append(3); undo_home(b, "Steel Dark", X0 + 5 * GAP, Y4, "fade")
        Y5 = Y4 + G2
        label(b, "Icon drag · drop targets: Remove / Uninstall at the bottom (Pixel)", X0, Y5 - 60)
        drop_target_rows(b, X0, Y5)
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
        folder_open(b, "Stone Light", X0 + 4 * GAP, Y, "Social", SOCIAL, tag="name · editing (✓ submits)", renaming=True)
        folder_longpress(b, "Steel Dark", X0 + 5 * GAP, Y)
        folder_dense(b, "Stone Light", X0 + 6 * GAP, Y)
        folder_search(b, "Steel Dark", X0 + 7 * GAP, Y)
        folder_spec(b, X0 + 8 * GAP, Y)
    elif sec == "radialfolder":
        Y = 9500
        label(b, "Radial folder — opens around your press, edge aware (motion-polish 3R)", X0, Y - 60)
        rf_scene(b, "Tang Light", X0, Y, 1, RF_APPS[:8], "Social", "centre tile · 8 apps")
        rf_scene(b, "Tang Dark", X0 + GAP, Y, 4, RF_APPS[:8], "Social", "left-edge tile · 8 (centre clamped, then arcs)")
        rf_scene(b, "Tang Light", X0 + 2 * GAP, Y, 7, RF_APPS[:12], "Social", "right-edge tile · 12 (arc faces away)")
        rf_scene(b, "Tang Dark", X0 + 3 * GAP, Y, 0, ["Spotify", "YouTube Music", "Music", "Photos", "Gallery", "Camera"], "Media", "dock folder · 6 (ring above the command bar)", over_dock=True)
        rf_scene(b, "Tang Light", X0 + 4 * GAP, Y, 1, RF_APPS[:22], "Everything", "22 apps · page 1 of 2")
        rf_scene(b, "Tang Light", X0 + 5 * GAP, Y, 1, RF_APPS[:3], "Trio", "3 apps · left / top / right")
        rf_scene(b, "Tang Light", X0 + 6 * GAP, Y, 1, RF_APPS[:8], "Social", "name · editing (✓ submits)", editing=True)
        rf_spec(b, X0 + 7 * GAP, Y)
        Y2 = Y + H + 160
        label(b, "Radial folder — bloom (LAUNCH, 24 ms stagger by angle) and close", X0, Y2 - 60)
        for k, (pp, lab) in enumerate([(0.0, "0 ms · tap: scrim starts"), (0.3, "~90 ms · inner ring leaves the face"), (0.6, "~180 ms · overshoot, outer ring follows"), (1.0, "settled · name pill, no labels")]):
            rf_scene(b, "Tang Light", X0 + k * GAP, Y2, 1, RF_APPS[:12], "Social", lab, p=max(pp, 0.001))
        rf_scene(b, "Tang Light", X0 + 4 * GAP, Y2, 1, RF_APPS[:12], "Social", "close · CLOSE back into the tile, catch bounce", p=0.35)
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
        Y2 = Y + H + 300
        label(b, "Widget picker (ui.rs:4693) and the app pin request sheet (ui.rs:5313, pin-sheet)", X0, Y2 - 60)
        tw_picker(b, "Tang Dark", X0, Y2); tw_picker_states(b, "Tang Light", X0 + GAP, Y2)
        tw_pin(b, "Tang Light", X0 + 2 * GAP, Y2, "widget"); tw_pin(b, "Tang Dark", X0 + 3 * GAP, Y2, "widget")
        tw_pin(b, "Tang Light", X0 + 4 * GAP, Y2, "shortcut"); tw_pin_motion(b, "Tang Light", X0 + 5 * GAP, Y2)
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
    elif sec == "websearch":
        Y = 0
        label(b, "Web search opt-in — sheet rises over Settings, three facts, equal buttons (G20)", X0, Y - 60)
        ws_consent(b, "Tang Light", X0, Y, lv=0.35, tag="enter ~60 ms (rises 24 dp, fades in; copy waits)")
        ws_consent(b, "Tang Light", X0 + GAP, Y, tag="open (Keep it local is the outlined default)", notes=("Change from code: the one long paragraph becomes three labelled facts (Sent / Seen / Never leaves) with glyphs; buttons are equal width, side by side, local first and focused.", "Tapping the scrim = Keep it local. Back does the same."))
        ws_consent(b, "Tang Dark", X0 + 2 * GAP, Y, tag="open")
        ws_consent(b, "Tang Light", X0 + 3 * GAP, Y, lv=0.7, after="off", exiting=True, tag="exit after Search the web (pressed; sinks 24 dp, copy + card fade together)")
        ws_consent(b, "Tang Light", X0 + 4 * GAP, Y, lv=0, after="flipped", tag="after Search the web (sheet gone; Web search switch flips on)")
        ws_consent(b, "Tang Light", X0 + 5 * GAP, Y, lv=0, after="off", tag="after Keep it local (switch stays off)")
        Y2 = Y + H + 300
        label(b, "Web suggestion rows — globe tiles under a DuckDuckGo header, apart from phone results (G20)", X0, Y2 - 60)
        ws_results(b, "Tang Light", X0, Y2, notes=("Change from code: the provider label moves from every row into one header; each row gets a globe tile and a trailing ↗ (leaves Tang). Typed prefix plain, suggested rest in the highlight colour.", "Rows only show after consent, for 3+ letters, never for keypad digits or > / # commands. Old rows stay while the next answer loads (no flicker)."))
        ws_results(b, "Tang Dark", X0 + GAP, Y2)
        ws_results(b, "Tang Light", X0 + 2 * GAP, Y2, pressed=1, tag="web row pressed (opens the browser, clears the bar)")
        Y3 = Y2 + H + 300
        label(b, "Command palette — no command, and the T9 # variant", X0, Y3 - 60)
        nc = [("No command", "“zap”", "none", False), ("Search for it instead", "Enter searches “zap”", "search", True)]
        pal_screen(b, "Tang Light", X0, Y3, ">zap", nc, "no command", notes=("command::unknown: “No command” is inert (dim, ? glyph); change from code: “Search for it instead” takes the Enter highlight and ↵ hint, so Enter does something.", "Rows FLIP to their slot as you type; new rows grow in, dropped rows close (nothing pops)."))
        pal_screen(b, "Tang Dark", X0 + GAP, Y3, ">zap", nc, "no command")
        pal_screen(b, "Tang Light", X0 + 2 * GAP, Y3, "#8", [("#theme ‹name›", "Switch theme bundle (next = cycle background)", "cmd", True)], "T9 # (8 = t: theme)", t9=True, notes=("On the T9 pad # leads commands (> on letters). Digits narrow command names: 8 = t → theme only. Enter completes to “#theme ”.",))
        pal_screen(b, "Tang Dark", X0 + 3 * GAP, Y3, "#99", [("No command", "“99”", "none", False), ("Search for it instead", "Enter searches “99”", "search", True)], "T9 # · no command", t9=True)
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
        Y2 = Y + H + 300   # G14: Edit pages states, next to the edit / drag / add row
        label(b, "Edit pages — labels, ◀ ▶, newer-Tang page, disabled kinds, single page (G14)", X0, Y2 - 60)
        pages_edit(b, "Tang Dark", X0, Y2)
        pages_edit(b, "Tang Light", X0 + GAP, Y2, unknown=True)
        pages_edit(b, "Tang Dark", X0 + 2 * GAP, Y2, picker=True)
        pages_edit(b, "Tang Light", X0 + 3 * GAP, Y2, single=True)
        pages_sheet_motion(b, X0 + 4 * GAP, Y2)
    elif sec == "wsedit":
        Y = 0
        label(b, "Edit workspaces — current model: per-workspace look, remix states (G4)", X0, Y - 60)
        ws_editor(b, "Tang Light", X0, Y)
        ws_editor(b, "Tang Dark", X0 + GAP, Y)
        ws_editor(b, "Tang Light", X0 + 2 * GAP, Y, menu=True)
        ws_editor(b, "Tang Light", X0 + 9 * GAP, Y, drag=True)
        ws_editor(b, "Tang Light", X0 + 10 * GAP, Y, rename=True)
        ws_editor(b, "Tang Dark", X0 + 11 * GAP, Y, rename=True)
        wp_picker_phone(b, "Tang Light", X0 + 3 * GAP, Y)
        wp_picker_phone(b, "Tang Dark", X0 + 4 * GAP, Y)
        ws_motion(b, X0 + 5 * GAP, Y)
        ws_editor(b, "Tang Light", X0 + 6 * GAP, Y, confirm=1.0)
        ws_editor(b, "Tang Dark", X0 + 7 * GAP, Y, confirm=1.0)
        ws_confirm_motion(b, "Tang Light", X0 + 8 * GAP, Y)
        Y2 = Y + H + 300
        ws_states(b, X0, Y2)
        wp_headers(b, X0 + 3 * GAP + 80, Y2)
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
        p6_edit_menu(b, X0 + 16 * GAP, Y, overflow=True)
        p6_weather_optin(b, X0 + 9 * GAP, Y)
        p6_weather_sheet(b, X0 + 15 * GAP, Y)
        p6_icon_style(b, X0 + 10 * GAP, Y, "original", "Craft Dark")
        p6_icon_style(b, X0 + 11 * GAP, Y, "tinted", "Craft Dark")
        p6_icon_style(b, X0 + 12 * GAP, Y, "pack", "Craft Dark")
        p6_pack_picker(b, X0 + 13 * GAP, Y)
        p6_spec(b, X0 + 14 * GAP, Y)
    elif sec == "onboarding":
        Y = 0
        label(b, "Phase 19 — Onboarding wizard", X0, Y - 60)
        for j, fn in enumerate((ob_welcome, ob_bring, ob_look, ob_grid, ob_pages, ob_feed, ob_voice, ob_place, ob_calls, ob_notify, ob_role, ob_done)):
            fn(b, X0 + j * GAP, Y)
        label(b, "States", X0, Y + H + 140)
        ob_state_refused(b, X0, Y + H + 200)
        ob_state_later(b, X0 + GAP, Y + H + 200)
        ob_state_new(b, X0 + 2 * GAP, Y + H + 200)
        ob_state_role_refused(b, X0 + 3 * GAP, Y + H + 200)
        ob_state_dlerror(b, X0 + 4 * GAP, Y + H + 200)
        ob_state_bigfont(b, X0 + 5 * GAP, Y + H + 200)
        ob_state_landscape(b, X0 + 6 * GAP, Y + H + 200)
        ob_spec(b, X0 + 6 * GAP + H + 120, Y + H + 200)
    elif sec == "radar":
        Y = 0
        label(b, "Phase 16 — Radar page", X0, Y - 60)
        radar_frame(b, "Tang Dark", X0, Y, "now · playing", "Now", "Radar · Des Moines", radar_storm(130, 700, 1.1, 3) + radar_storm(330, 150, 0.6, 8), frac=0.37)
        radar_frame(b, "Tang Light", X0 + GAP, Y, "forecast +1 h", "11:20 pm", "Forecast · Des Moines", radar_storm(190, 560, 1.1, 3) + radar_storm(370, 110, 0.6, 8), frac=0.52)
        radar_frame(b, "Tang Dark", X0 + 2 * GAP, Y, "snow · paused", "10:00 pm", "Radar · Des Moines", radar_storm(250, 300, 1.2, 11), snow=True, playing=False, frac=0.31)
        radar_frame(b, "Tang Light", X0 + 3 * GAP, Y, "zoomed in · panned", "10:10 pm", "Radar · Des Moines", radar_storm(300, 380, 1.6, 4), playing=False, frac=0.36, z=10, recenter=True, pan=True, place=(41.59, -93.62, "Des Moines"))
        radar_keys(b, X0 + 4 * GAP, Y)
        radar_controls_doc(b, X0 + 5 * GAP, Y)
        radar_spec(b, X0 + 6 * GAP, Y)
        radar_states(b, X0, Y + H + 200)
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
        p7_header_menu(b, X0 + 13 * GAP, Y)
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
    elif sec == "feedgaps":
        L_, D_ = "Tang Light", "Tang Dark"; Y = 0
        label(b, "Read aloud: reader player, states, settings (feed_speak.rs)", X0, Y - 60)
        for i, (nm_, st_) in enumerate(((L_, "idle"), (L_, "playing"), (D_, "playing"), (L_, "paused"), (D_, "away"), (L_, "novoice"), (D_, "dim"))):
            rd_speak(b, nm_, X0 + i * GAP, Y, st_)
        rd_player_motion(b, L_, X0 + 7 * GAP, Y)
        Y += H + 560
        label(b, "Read aloud settings + Feed settings hub (feed_view.rs feed_sheet_settings)", X0, Y - 60)
        ra_settings(b, L_, X0, Y); ra_settings(b, D_, X0 + GAP, Y); ra_settings(b, L_, X0 + 2 * GAP, Y, "loading")
        ra_tang_states(b, D_, X0 + 3 * GAP, Y)
        fs_hub(b, L_, X0 + 4 * GAP, Y, True); fs_hub(b, D_, X0 + 5 * GAP, Y, False)
        Y += 1180 + 560
        label(b, "Feed · History with the date rail (feed_history.rs)", X0, Y - 60)
        hist_page(b, L_, X0, Y); hist_page(b, D_, X0 + GAP, Y); hist_page(b, L_, X0 + 2 * GAP, Y, "drag"); hist_page(b, D_, X0 + 3 * GAP, Y, "empty")
        hist_motion(b, L_, X0 + 4 * GAP, Y)
    elif sec == "feedgaps2":
        L_, D_ = "Tang Light", "Tang Dark"; Y = 0
        label(b, "Read your way (reader typography + reading themes)", X0, Y - 60)
        ryw_sheet(b, L_, X0, Y, 2, 1); ryw_sheet(b, D_, X0 + GAP, Y, 4, 3, scrolled=True); ryw_motion(b, L_, X0 + 2 * GAP, Y)
        Y += H + 560
        label(b, "Smart topics: every state (feed_smart.rs)", X0, Y - 60)
        for i, (nm_, st_) in enumerate(((L_, "opt"), (D_, "dl"), (L_, "on"), (D_, "novec"), (L_, "off"), (D_, "err"))):
            sm_state(b, nm_, X0 + i * GAP, Y, st_)
        sm_topic_feed(b, L_, X0 + 6 * GAP, Y); sm_topic_feed(b, D_, X0 + 7 * GAP, Y)
        Y += H + 560
        label(b, "Reader edge states: loading, error, inline images", X0, Y - 60)
        rd_edge(b, L_, X0, Y, "loading"); rd_edge(b, D_, X0 + GAP, Y, "error"); rd_edge(b, L_, X0 + 2 * GAP, Y, "img"); rd_edge(b, D_, X0 + 3 * GAP, Y, "img")
        Y += H + 560
        label(b, "Feed pull to refresh and small empties", X0, Y - 60)
        for i, (nm_, st_) in enumerate(((L_, "pull"), (D_, "release"), (L_, "fetch"), (D_, "tag"), (L_, "new"))):
            fp_state(b, nm_, X0 + i * GAP, Y, st_)
    elif sec == "recordings":
        Y = 14180
        label(b, "GrapheneOS call recordings", X0, Y - 60)
        ra_access(b, "Tang Dark", X0, Y, "none")
        cr_list(b, X0 + GAP, Y)
        cr_playing(b, X0 + 2 * GAP, Y)
        rs_select(b, "Tang Light", X0 + 3 * GAP, Y)
        cr_system_dialog(b, X0 + 4 * GAP, Y)
        cr_cleanup(b, X0 + 5 * GAP, Y)
        cr_search(b, X0 + 6 * GAP, Y)
        cr_spec(b, X0 + 7 * GAP, Y)
    elif sec == "recgaps":
        L_, D_ = "Tang Light", "Tang Dark"; Y = 0
        label(b, "Recordings · loading, error, empty, no match (rec_view.rs:1070-1120)", X0, Y - 60)
        for i, (nm_, st_) in enumerate(((L_, "loading"), (D_, "error"), (L_, "empty"), (D_, "empty-vendor"), (L_, "nomatch"))):
            rg_state(b, nm_, X0 + i * GAP, Y, st_)
        rg_state_motion(b, D_, X0 + 5 * GAP, Y)
        Y += H + 560
        label(b, "Recordings · Access, redrawn (rec_view.rs:1620-1740)", X0, Y - 60)
        for i, (nm_, st_) in enumerate(((L_, "none"), (D_, "all"), (L_, "folder"), (D_, "pending"), (L_, "denied"))):
            ra_access(b, nm_, X0 + i * GAP, Y, st_)
        ra_buttons(b, D_, X0 + 5 * GAP, Y)
        Y += H + 560
        label(b, "Recordings · note on a playing recording (rec_view.rs:1507-1550)", X0, Y - 60)
        rn_note(b, L_, X0, Y, "edit"); rn_note(b, D_, X0 + GAP, Y, "saved"); rn_note(b, L_, X0 + 2 * GAP, Y, "long"); rn_motion(b, D_, X0 + 3 * GAP, Y)
        Y += H + 560
        label(b, "Recordings · ⋮ menu, banners, select (rec_view.rs:838-880, 930-1070)", X0, Y - 60)
        rm_open(b, L_, X0, Y); rm_motion(b, D_, X0 + GAP, Y)
        rb_reminder(b, L_, X0 + 2 * GAP, Y); rs_select(b, D_, X0 + 3 * GAP, Y, review=True)
        rb_notices(b, L_, X0 + 4 * GAP, Y); rb_notice_live(b, D_, X0 + 5 * GAP, Y)
        rs_select(b, D_, X0 + 6 * GAP, Y)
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
    elif sec == "settings2":
        Y = 0
        label(b, "Settings subpages: Gestures, Dock, System + Import, Hidden apps, Workspaces, Lowdown", X0, Y - 60)
        st_gestures(b, "Tang Light", X0, Y)
        st_gestures(b, "Tang Dark", X0 + GAP, Y, access=False)
        st_gestures(b, "Tang Light", X0 + 2 * GAP, Y, hl=True)
        st_dock(b, "Tang Light", X0 + 3 * GAP, Y, rows=1)
        st_dock(b, "Tang Dark", X0 + 4 * GAP, Y, rows=3)
        st_dock(b, "Tang Light", X0 + 5 * GAP, Y, rows=2, cols="Fit")
        st_dock_motion(b, X0 + 6 * GAP, Y)
        Y2 = Y + H + 420
        label(b, "Default home & backup, Import settings in context", X0, Y2 - 60)
        st_system(b, "Tang Light", X0, Y2)
        st_system(b, "Tang Dark", X0 + GAP, Y2, default=False, toast=True)
        st_import(b, "Tang Light", X0 + 2 * GAP, Y2, "changes")
        st_import(b, "Tang Dark", X0 + 3 * GAP, Y2, "changes")
        st_import(b, "Tang Light", X0 + 4 * GAP, Y2, "none")
        st_import(b, "Tang Dark", X0 + 5 * GAP, Y2, "bad")
        Y3 = Y2 + H + 420
        label(b, "Hidden apps, Workspaces, The Lowdown", X0, Y3 - 60)
        st_hidden(b, "Tang Light", X0, Y3, "list")
        st_hidden(b, "Tang Dark", X0 + GAP, Y3, "empty")
        st_hidden(b, "Tang Light", X0 + 2 * GAP, Y3, "undo")
        st_hidden(b, "Tang Dark", X0 + 3 * GAP, Y3, "error")
        st_hidden_motion(b, X0 + 4 * GAP, Y3)
        st_workspaces(b, "Tang Light", X0 + 5 * GAP, Y3)
        st_workspaces(b, "Tang Dark", X0 + 6 * GAP, Y3, feed=False)
        st_lowdown(b, "Tang Light", X0 + 7 * GAP, Y3)
        st_lowdown(b, "Tang Dark", X0 + 8 * GAP, Y3)
    elif sec == "settings3":
        Y = 0; L_, D_ = "Tang Light", "Tang Dark"
        label(b, "Settings sheets: Themes, Icon style, Icon shape (Look & theme); search no match", X0, Y - 60)
        st_theme_sheet(b, L_, X0, Y, "top"); st_theme_sheet(b, D_, X0 + GAP, Y, "remixed"); st_theme_sheet(b, L_, X0 + 2 * GAP, Y, "presets")
        st_icon_sheet(b, D_, X0 + 3 * GAP, Y); st_icon_sheet(b, L_, X0 + 4 * GAP, Y, loading=True)
        st_shape_sheet(b, L_, X0 + 5 * GAP, Y, "Leaf"); st_shape_sheet(b, D_, X0 + 6 * GAP, Y, "Notch")
        st_search_none(b, D_, X0 + 7 * GAP, Y); st_sheet_motion(b, L_, X0 + 8 * GAP, Y)
        Y2 = Y + H + 460
        label(b, "Weather in the Lowdown (from Settings › The Lowdown, ui.rs:4166)", X0, Y2 - 60)
        for i, (n_, st_) in enumerate(((L_, "off"), (D_, "editing"), (L_, "error"), (D_, "places"), (L_, "on"))): st_weather_form(b, n_, X0 + i * GAP, Y2, st_)
    elif sec == "calendars":
        Y = 0; L_, D_ = "Tang Light", "Tang Dark"
        label(b, "Calendars — list, states, add, edit (calendars_view.rs)", X0, Y - 60)
        for i, st_ in enumerate(("list", "denied", "nodev", "empty")):
            cal_list(b, L_, X0 + 2 * i * GAP, Y, st_); cal_list(b, D_, X0 + (2 * i + 1) * GAP, Y, st_)
        cal_motion(b, X0 + 8 * GAP, Y)
        Y2 = Y + H + 520
        label(b, "Calendars — pick provider, add link (Proton)", X0, Y2 - 60)
        cal_pick(b, L_, X0, Y2); cal_pick(b, D_, X0 + GAP, Y2)
        for i, st_ in enumerate(("filled", "error", "busy")):
            cal_provider(b, L_, X0 + (2 + 2 * i) * GAP, Y2, st_); cal_provider(b, D_, X0 + (3 + 2 * i) * GAP, Y2, st_)
        Y3_ = Y2 + H + 520
        label(b, "Calendars — other provider paths, edit link, remove", X0, Y3_ - 60)
        for i, pv in enumerate(("icloud", "google")):
            cal_provider(b, L_, X0 + 2 * i * GAP, Y3_, prov=pv); cal_provider(b, D_, X0 + (2 * i + 1) * GAP, Y3_, prov=pv)
        cal_edit(b, L_, X0 + 4 * GAP, Y3_); cal_edit(b, D_, X0 + 5 * GAP, Y3_)
        cal_edit(b, L_, X0 + 6 * GAP, Y3_, confirm=True); cal_edit(b, D_, X0 + 7 * GAP, Y3_, confirm=True)
    elif sec == "menu":
        label(b, "Long-press menu (Pixel-style, Tang styling)", X0, 2240)
        for i, n in enumerate(("Stone Light", "Steel Dark")): longpress(b, n, X0 + i * GAP, 2300)
    b.dump(f"{sec}.json", sec)
    print(sec, len(b.steps), "steps")

