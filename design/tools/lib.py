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
        tw = ", ".join(f"{m}: {TW['themes'][m][key]}" for m in names)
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
            twn = TW["themes"][m][key]; L_, C_, H_ = TW["oklch"][twn]
            b._add({"type": "text", "parent": f, "x": 260 + j * 206 + 64, "y": y0 + 8, "text": twn, "props": dict(K.SUBF, fontSize=12, fill="#13304A")})
            b._add({"type": "text", "parent": f, "x": 260 + j * 206 + 64, "y": y0 + 26, "text": f"oklch({L_*100:.1f}% {C_:.3f} {H_:.0f})", "props": dict(K.BODY, fontSize=9, fill="#2F6E99")})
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
    out = batch(b.steps, "Foundations")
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
        set_vars()
        print("foundations steps", foundations(pl["Foundations"]))
    P_.stdin.close(); P_.wait(timeout=10)
