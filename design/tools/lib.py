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
THEMES_ALL["Outrun"] = dict(mode="dark", bg="#0E1647", surface="#070A24", text="#FFE9C7", dim="#3FD0FF", accent="#FF6A13", accent2="#1E5BFF", muted="#1A2A6C", hl="#FFB000")
ROLES = [("bg", "bg"), ("surface", "surface"), ("text", "text"), ("text_dim", "dim"), ("accent", "accent"), ("accent2", "accent2"), ("muted", "muted"), ("highlight", "hl")]
SIZES = {"border": 2, "border-thin": 1.5, "shadow": 4, "shadow-sm": 2, "radius-card": 20, "radius-pill": 26, "radius-tile": 16, "radius-item": 14,
         "row-result": 44, "row-popup": 40, "hit-min": 48, "icon-grid": 54, "icon-result": 30, "button-round": 36, "popup-max-w": 240}


def pages():
    have = {p["name"]: p["id"] for p in cmd("page.list")}
    want = ["Cover", "Foundations", "Components", "Search & popup", "Home, dock & drawer", "Density", "Folders",
            "Workspaces & themes", "Glance & icons", "Feed", "GrapheneOS"]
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


def v(role): return {"$var": role}


TYPE = [("Display/Wordmark", K.DISP, 84), ("Display/Title", K.DISP, 34), ("Title/L", K.SUBF, 22), ("Title/M", K.SUBF, 18),
        ("Label/L", K.SUBF, 15), ("Label/S", K.SUBF, 13), ("Body/M", K.BODY, 13.5), ("Body/S", K.BODY, 12),
        ("Caption", K.BODY, 10.5), ("Overline", K.BODY, 10)]


def section(b, par, title, x, y, w, h, sub=None):
    f = b.frame(title, x, y, w, h, "#FBF6EE", parent=par, clip=False)
    b._add({"type": "text", "parent": f, "x": 32, "y": 28, "text": title, "props": dict(K.SUBF, fontSize=26, fill="#13304A")})
    if sub: b._add({"type": "text", "parent": f, "x": 32, "y": 66, "text": sub, "width": w - 64, "props": dict(K.BODY, fontSize=13, fill="#2F6E99", textAutoResize="height")})
    return f


def foundations(page_id):
    cmd("page.select", {"id": page_id})
    b = K.B()
    # colour tokens per theme
    names = list(THEMES_ALL)
    f = section(b, None, "Colour tokens · Theme collection", 0, 0, 1700, 140 + len(names) * 64,
                "Every screen binds its colours to these roles; a frame's Theme mode picks the theme. Wallpaper (auto) themes are generated on device from Monet + tang-palette.")
    for j, (vn, _) in enumerate(ROLES):
        b._add({"type": "text", "parent": f, "x": 260 + j * 176, "y": 104, "text": vn, "props": dict(K.BODY, fontSize=12, fill="#13304A")})
    for i, m in enumerate(names):
        y0 = 132 + i * 64
        b._add({"type": "text", "parent": f, "x": 32, "y": y0 + 14, "text": m, "props": dict(K.SUBF, fontSize=16, fill="#13304A")})
        b._add({"type": "text", "parent": f, "x": 32, "y": y0 + 36, "text": THEMES_ALL[m]["mode"], "props": dict(K.BODY, fontSize=11, fill="#2F6E99")})
        for j, (vn, key) in enumerate(ROLES):
            b.rect(f, 260 + j * 176, y0, 56, 48, THEMES_ALL[m][key], 12, stroke="#13304A", sw=1)
            b._add({"type": "text", "parent": f, "x": 260 + j * 176 + 64, "y": y0 + 16, "text": THEMES_ALL[m][key], "props": dict(K.BODY, fontSize=11, fill="#13304A")})
    # palette
    p = section(b, None, "Retro Stripe palette · Palette collection", 0, 140 + len(names) * 64 + 60, 1700, 260, "The nine colours of the bundled Retro Stripe wallpapers.")
    for i, (n, hx) in enumerate(K.P.items()):
        b.rect(p, 32 + i * 184, 110, 160, 90, hx, 16, stroke="#13304A", sw=1.5)
        b._add({"type": "text", "parent": p, "x": 32 + i * 184, "y": 210, "text": f"{n}  {hx}", "props": dict(K.BODY, fontSize=12, fill="#13304A")})
    # type ramp
    ty = 140 + len(names) * 64 + 60 + 320
    tf = section(b, None, "Type", 0, ty, 1700, 820, "Shrikhand (wordmark, display) · Righteous (titles, labels) · DM Mono (body, captions). All OFL, bundled with the app.")
    yy = 110
    for name, font, size in TYPE:
        b._add({"type": "text", "parent": tf, "x": 32, "y": yy + size * 0.2, "text": name, "props": dict(K.BODY, fontSize=12, fill="#2F6E99")})
        b._add({"type": "text", "parent": tf, "x": 260, "y": yy, "text": "Tang" if size > 60 else "The quiet return of the RSS reader", "name": f"type:{name}",
                "props": dict(font, fontSize=size, fill="#13304A")})
        yy += max(36, size * 1.35) + 14
    # sizes
    sy = ty + 880
    sf = section(b, None, "Size tokens · Size collection", 0, sy, 1700, 300, "Outlines, offset shadows, radii, row heights and hit areas used by tang-ui.")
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
    # styles from the sample nodes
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
        variables()
        print("foundations steps", foundations(pl["Foundations"]))
    P_.stdin.close(); P_.wait(timeout=10)
