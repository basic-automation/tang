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


THEMES_ALL = dict(**{k: v for k, v in K.THEMES.items()}, **K.OMARCHY)
THEMES_ALL["Outrun"] = dict(mode="dark", bg="#1E1A4D", surface="#020618", text="#FFEDD4", dim="#00D3F2", accent="#FF6900", accent2="#155DFC", muted="#162456", hl="#FFB900")
# Curated themes = the wallpaper sets on the Cover page (frames "<Theme> 1..4").
# A theme is a preset: wallpaper set + icon style + icon shape + colours.
# Colours come from tang-palette (crates/palette, the launcher's own generator) run on
# the theme's first wallpaper, mode picked like Android's HINT_SUPPORTS_DARK_THEME
# (mean relative luminance < 0.3 -> dark). Role mapping (crates/theme Theme accessors):
# bg=background, surface=lighter_background, text=bright_foreground, dim=dark_foreground,
# accent=accent, accent2=blue (ridges::accent2), muted=muted, hl=yellow (AA-adjusted vs surface).
# Regenerate: cargo build -p tang-palette --features desktop --bin tang-palette, then
#   tang-palette <wallpaper.webp> --light|--dark
# wallpapers are relative to design/themes/ (source AVIF, 3000 px).
CURATED = {
    'Stone': dict(mode='light', bg='#F8ECE5', surface='#FDEAE2', text='#211A14', dim='#78685D', accent='#905628', accent2='#486088', muted='#BBA79E', hl='#726B52',
        icon_style='Tinted', icon_shape='Squircle', wallpapers=['stone theme/Macaubas_Giotto_honed.avif', 'stone theme/Valcamonica waterjet.avif', 'stone theme/Tropical Storm leather.avif', 'stone theme/Nero Assoluto honed Tafel.avif']),
    'Wood': dict(mode='light', bg='#F5EDE3', surface='#F9EDDB', text='#201B13', dim='#746A5C', accent='#835D1A', accent2='#475F86', muted='#B4A999', hl='#726B51',
        icon_style='Original', icon_shape='Rounded', wallpapers=['wood theme/R55006_R4558_Rapport.avif', 'wood theme/Lausanne 3549.avif', 'wood theme/NV 3517.avif', 'wood theme/NV 3525.avif']),
    'Steel': dict(mode='light', bg='#F8ECE6', surface='#FDE9E5', text='#221A15', dim='#78685F', accent='#945332', accent2='#496188', muted='#BCA7A2', hl='#726B51',
        icon_style='Tinted', icon_shape='Square', wallpapers=['steel theme/Edelstahl.avif', 'steel theme/Nital Etched Steel - Epoxy View.avif', 'steel theme/Montank Black honed.avif', 'steel theme/golden_steel_by_physics515_de0odu5.avif']),
    'Craft': dict(mode='light', bg='#FEFBFF', surface='#E8EEFD', text='#1E1A1E', dim='#6F6970', accent='#486396', accent2='#485F86', muted='#A6ABB9', hl='#726B51',
        icon_style='Original', icon_shape='Teardrop', wallpapers=['craft theme/image-from-rawpixel-id-585132-jpeg.avif', 'craft theme/image-from-rawpixel-id-577359-jpeg.avif', 'craft theme/image-from-rawpixel-id-377617-jpeg.avif', 'craft theme/image-from-rawpixel-id-377680-jpeg.avif']),
    'Tang': dict(mode='light', bg='#DBF5F5', surface='#E8F3DA', text='#1D1C13', dim='#6E6D5E', accent='#756B22', accent2='#345C9F', muted='#A5B098', hl='#786C3E',
        icon_style='Original', icon_shape='Circle', wallpapers=['tang theme/image-from-rawpixel-id-2287215-original_upscayl_2x_remacri-4x.avif', 'tang theme/image-from-rawpixel-id-2255365-jpeg_upscayl_2x_remacri-4x.avif', 'tang theme/image-from-rawpixel-id-324198-jpeg_upscayl_2x_remacri-4x.avif', 'tang theme/image-from-rawpixel-id-562007-original_upscayl_2x_remacri-4x.avif']),
}
THEMES_ALL.update({k: {r: v_ for r, v_ in d.items() if r in ("mode", "bg", "surface", "text", "dim", "accent", "accent2", "muted", "hl")} for k, d in CURATED.items()})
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
    """Add missing THEMES_ALL modes to the Theme collection in place (keeps bindings), then set_vars()."""
    col = next(c for c in cmd("variable.list")["collections"] if c["name"] == "Theme")
    have = {m["name"] for m in col["modes"]}
    for m in THEMES_ALL:
        if m not in have: cmd("variable.addMode", {"collection": "Theme", "name": m})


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
        tw = ", ".join(f"{m}: {TW['themes'][m][key]}" for m in names if m in TW["themes"])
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

SHAPES = {"Squircle": (22, 22, 22, 22), "Rounded": (14, 14, 14, 14), "Square": (4, 4, 4, 4),
          "Teardrop": (32, 32, 8, 32), "Circle": (32, 32, 32, 32)}   # corner radii at 64 dp (tl, tr, br, bl)
ICON_COLS = ["#E8553B", "#2F8F6B", "#3D6FB6", "#F2B33D"]   # sample brand colours for "Original" icons


def themes_section(b, y):
    """Themes · curated presets: one card per CURATED theme (wallpapers, icon style, icon shape, colours)."""
    n = len(CURATED); ch = 420
    f = section(b, None, "Themes · curated presets", 0, y, 1960, 130 + n * (ch + 24),
                "A theme is a preset: a wallpaper set from the Cover page + icon style + icon shape + colours. Applying one copies the values; each then edits on its own. Colours are generated by tang-palette from the theme's first wallpaper (the launcher's own generator).")
    for i, (name, d) in enumerate(CURATED.items()):
        cy = 120 + i * (ch + 24)
        c = b.frame(f"Theme {name}", 32, cy, 1896, ch, d["bg"], parent=f, radii=(20, 20, 20, 20))
        b._add({"type": "text", "parent": c, "x": 28, "y": 24, "text": name, "props": dict(K.DISP, fontSize=34, fill=d["text"])})
        b._add({"type": "text", "parent": c, "x": 28, "y": 80, "text": f"{d['mode']} · icons {d['icon_style']} · {d['icon_shape']}", "props": dict(K.BODY, fontSize=12, fill=d["dim"])})
        # wallpapers
        b._add({"type": "text", "parent": c, "x": 28, "y": 120, "text": "WALLPAPERS", "props": dict(K.BODY, fontSize=9, fill=d["dim"], letterSpacing="20%")})
        for k in range(4):
            b._add({"type": "frame", "parent": c, "name": f"wp:{name} {k + 1}", "x": 28 + k * 124, "y": 144, "width": 112, "height": 242,
                    "props": {"fill": d["muted"], "clip": True, "topLeftRadius": 12, "topRightRadius": 12, "bottomRightRadius": 12, "bottomLeftRadius": 12}})
            b._add({"type": "text", "parent": c, "x": 28 + k * 124, "y": 392, "text": f"{name} {k + 1}", "props": dict(K.BODY, fontSize=9, fill=d["dim"])})
        # icon shape + style
        x0 = 560
        b._add({"type": "text", "parent": c, "x": x0, "y": 120, "text": "ICON SHAPE · STYLE", "props": dict(K.BODY, fontSize=9, fill=d["dim"], letterSpacing="20%")})
        r = SHAPES[d["icon_shape"]]
        b.frame("shape", x0, 144, 96, 96, d["text"], parent=c, radii=tuple(v * 1.5 for v in r))
        b._add({"type": "text", "parent": c, "x": x0, "y": 248, "text": d["icon_shape"], "props": dict(K.SUBF, fontSize=14, fill=d["text"])})
        for k in range(4):
            ix = x0 + 128 + k * 80
            tinted = d["icon_style"] == "Tinted"
            ic = b.frame(f"icon {k}", ix, 160, 64, 64, d["surface"] if tinted else ICON_COLS[k], parent=c, radii=r)
            g = d["accent"] if tinted else "#FFFFFF"
            if k == 0: b.ell(ic, 32, 32, 14, g)
            elif k == 1: b.rect(ic, 18, 18, 28, 28, g, 6)
            elif k == 2: b.rect(ic, 14, 28, 36, 8, g, 4); b.rect(ic, 28, 14, 8, 36, g, 4)
            else: b.ell(ic, 32, 32, 16, "none", stroke=g, sw=6)
        b._add({"type": "text", "parent": c, "x": x0 + 128, "y": 248, "text": d["icon_style"] + (" · monochrome glyph in accent on surface" if d["icon_style"] == "Tinted" else " · the app's own colours"), "props": dict(K.BODY, fontSize=11, fill=d["dim"])})
        # colours
        b._add({"type": "text", "parent": c, "x": x0, "y": 290, "text": "COLOURS", "props": dict(K.BODY, fontSize=9, fill=d["dim"], letterSpacing="20%")})
        for j, (vn, key) in enumerate(ROLES):
            sx = x0 + j * 164
            b.rect(c, sx, 314, 40, 40, d[key], 10, stroke=d["text"], sw=1)
            b._add({"type": "text", "parent": c, "x": sx + 48, "y": 316, "text": vn, "props": dict(K.SUBF, fontSize=12, fill=d["text"])})
            b._add({"type": "text", "parent": c, "x": sx + 48, "y": 336, "text": d[key], "props": dict(K.BODY, fontSize=10, fill=d["dim"])})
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
            cmd("image.place", {"path": wallpaper_webp(CURATED[th]["wallpapers"][int(k) - 1]), "target": res["id"], "mode": "fill"})


def foundations(page_id):
    cmd("page.select", {"id": page_id})
    doc = tool("inspect_document", {"depth": 1, "fields": ["name"]})
    kids = [c["id"] for p in doc["pages"] if "children" in p for c in p["children"]]
    if kids: cmd("edit.delete", {"ids": kids})
    b = K.B()
    # colour tokens per theme
    names = list(THEMES_ALL)
    f = section(b, None, "Colour tokens · Theme collection", 0, 0, 1960, 140 + len(names) * 64,
                "Every screen binds its colours to these roles; a frame's Theme mode picks the theme. Values are Tailwind CSS v4 colours (OKLCH), snapped from the original palette by OKLab distance and checked for WCAG AA. Wallpaper (auto) themes are generated on device from Monet + tang-palette.")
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
                twn = THEMES_ALL[m][key]; sub_ = "tang-palette"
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
    themes_section(b, ey + 360)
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
    P_.stdin.close(); P_.wait(timeout=10)
