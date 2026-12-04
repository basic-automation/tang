"""Form components page: buttons, selection controls, inputs, pickers and tabs as documented variant sets.

    python3 forms.py                 # clear and rebuild the whole "Form components" page
    python3 forms.py "Filled button" # rebuild only these boards (appended at the end of the page)
    python3 forms.py --export DIR    # also export every built board to DIR/<board>.png

Each board follows the component-docs pattern of polish.components(): doc column (purpose, properties,
tokens, code status with file:line), the variant set (real FigCraft components, combineVariants), States
(chip label + one-line caption over an instance of each variant), "In each theme" (Tang Light and Tang Dark
side by side, instances) and a motion strip (0 / mid / end frames with timings: nothing pops).
Colours are Theme variables. Hit areas are a dashed 48 dp overlay layer ("Hit areas") inside each variant.
Boards are registered with @board in page order; later parts append below and the full rebuild keeps them.
"""
import sys, os, base64, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import polish as P       # patches build's themes into variable-aware dicts; reuses lib's MCP client
import comp_more as CM
K, L = P.K, P.L

PAGE = "Form components"
AFTER = "Components"
INK, DIM, PAPER = P.INK, P.DIM, P.PAPER
HIT = "#D6336C"                       # annotation colour for the Hit areas overlay (not UI, not themed)
STATUS_COL = {"In app": "#1F6F43", "In app, design differs": "#9A5B00", "Design only, not in app": "#C8261D", "Open items": "#4A3F7A"}
AW, PADA, COL = 1600, 64, 360
RX = PADA + COL + PADA
RW = AW - RX - PADA
t = P.VT["Tang Light"]               # Var colours: bind to Theme variables (bg, surface, text, text_dim, accent, muted, danger, on_danger)
BOARDS = []                            # registered board builders, in page order


def board(fn):
    BOARDS.append(fn); return fn


# ---------------- drawing helpers ----------------
def last_props(b): return b.steps[-1 if b.steps[-1].get("command") == "node.create" else -2]["params"]["props"]


def R(b, f, x, y, w, h, fill, r=0, stroke=None, sw=2, opacity=None, name=None, dashes=None, shadow=None):
    """Rect with the exact radius / stroke from code (build.B snaps them to the 2^n ramp)."""
    ref = b.rect(f, x, y, w, h, fill, r, stroke=stroke, sw=sw, opacity=opacity, name=name, shadow=shadow)
    pr = next(s_ for s_ in b.steps if s_.get("as") == ref["$ref"])["params"]["props"]
    if not isinstance(r, tuple): pr["cornerRadius"] = r
    if stroke: pr["strokeWeight"] = sw
    if dashes: pr["dashes"] = dashes
    return ref


def T(b, f, s, x, y, size, col, font=None, w=None, align=None, name=None):
    ref = b.text(f, s, x, y, font or K.BODY, size, col, w=w, align=align)
    if name:
        next(s_ for s_ in b.steps if s_.get("as") == ref["$ref"])["params"]["name"] = name
    return ref


def op(b, ref, o): return CM.setop(b, ref, o)


def label_y(cy, size): return cy - {9: 6, 10: 7, 12: 8, 16: 10, 18: 12, 24: 16}.get(size, size * 0.65)


def hits(b, f, boxes):
    """'Hit areas' overlay layer: a dashed outline per 48 dp touch target. boxes = [(x, y, w, h, r)]."""
    xs = [x for x, y, w, h, r in boxes]; ys = [y for x, y, w, h, r in boxes]
    x0, y0 = min(xs), min(ys)
    x1 = max(x + w for x, y, w, h, r in boxes); y1 = max(y + h for x, y, w, h, r in boxes)
    g = b.frame("Hit areas", x0, y0, x1 - x0, y1 - y0, "#00000000", parent=f, clip=False)
    for x, y, w, h, r in boxes:
        R(b, g, x - x0, y - y0, w, h, "none", r, stroke=HIT, sw=1, name=f"hit {int(w)}x{int(h)}", dashes=[4, 3])
    return g


class Scaled:
    """Draw a 24-grid icon from build.ICONS at another size: scales coordinates about (ox, oy)."""
    def __init__(s, b, ox, oy, k): s.b, s.ox, s.oy, s.k = b, ox, oy, k
    def _p(s, x, y): return (s.ox + (x - s.ox) * s.k, s.oy + (y - s.oy) * s.k)
    def ell(s, par, cx, cy, r, fill, stroke=None, sw=2, **kw):
        cx, cy = s._p(cx, cy); return s.b.ell(par, cx, cy, r * s.k, fill, stroke=stroke, sw=sw * s.k if stroke else sw, **kw)
    def path(s, par, pts, col, sw, **kw): return s.b.path(par, [s._p(*p) for p in pts], col, sw * s.k, **kw)
    def rect(s, par, x, y, w, h, fill, r=0, **kw):
        x, y = s._p(x, y); return s.b.rect(par, x, y, w * s.k, h * s.k, fill, r * s.k, **kw)
    def text(s, par, txt, x, y, font, size, col, **kw):
        x, y = s._p(x, y); return s.b.text(par, txt, x, y, font, size * s.k, col, **kw)


def icon(b, f, name, cx, cy, size, col):
    """Glyph `name` centred at (cx, cy), `size` dp."""
    k = size / 24
    if name in K.ICONS:
        # scale the 24-grid glyph about its own centre (scaling about the box corner shifted it up-left by 12 (1 - k))
        K.ICONS[name](Scaled(b, cx, cy, k), f, cx - 12, cy - 12, col); return
    h = size / 2
    if name == "close":
        b.path(f, [(cx - h * .6, cy - h * .6), (cx + h * .6, cy + h * .6)], col, 2)
        b.path(f, [(cx + h * .6, cy - h * .6), (cx - h * .6, cy + h * .6)], col, 2)
    elif name == "back":
        b.path(f, [(cx + h * .3, cy - h * .65), (cx - h * .35, cy), (cx + h * .3, cy + h * .65)], col, 2.2)
    elif name == "kebab":
        for d in (-h * .62, 0, h * .62): b.ell(f, cx, cy + d, max(1.6, size / 11), col)
    elif name == "play": K.g_play(b, f, cx + h * .05, cy, h * 1.1, col)
    elif name == "pausebars":
        R(b, f, cx - h * .5, cy - h * .6, h * .34, h * 1.2, col, 1.5); R(b, f, cx + h * .16, cy - h * .6, h * .34, h * 1.2, col, 1.5)
    elif name == "plus":
        b.path(f, [(cx - h * .6, cy), (cx + h * .6, cy)], col, 2.2); b.path(f, [(cx, cy - h * .6), (cx, cy + h * .6)], col, 2.2)
    elif name == "left": b.path(f, [(cx + h * .45, cy - h * .55), (cx - h * .5, cy), (cx + h * .45, cy + h * .55)], None, 0, fill=col, closed=True)
    elif name == "right": b.path(f, [(cx - h * .45, cy - h * .55), (cx + h * .5, cy), (cx - h * .45, cy + h * .55)], None, 0, fill=col, closed=True)
    elif name == "down": b.path(f, [(cx - h * .5, cy - h * .25), (cx, cy + h * .3), (cx + h * .5, cy - h * .25)], col, 2)
    elif name == "up": b.path(f, [(cx - h * .5, cy + h * .25), (cx, cy - h * .3), (cx + h * .5, cy + h * .25)], col, 2)
    elif name == "mic":
        R(b, f, cx - h * .3, cy - h * .7, h * .6, h * 1.0, "none", h * .3, stroke=col, sw=2)
        b.path(f, [(cx - h * .6, cy - h * .05), (cx - h * .6, cy + h * .1), (cx, cy + h * .55), (cx + h * .6, cy + h * .1), (cx + h * .6, cy - h * .05)], col, 2)
        b.path(f, [(cx, cy + h * .55), (cx, cy + h * .8)], col, 2)
    elif name == "pencil":
        b.path(f, [(cx - h * .6, cy + h * .6), (cx - h * .6, cy + h * .25), (cx + h * .35, cy - h * .7), (cx + h * .7, cy - h * .35), (cx - h * .25, cy + h * .6)], col, 2, closed=True)
    elif name == "calendar":
        R(b, f, cx - h * .7, cy - h * .55, h * 1.4, h * 1.3, "none", 2, stroke=col, sw=2)
        b.path(f, [(cx - h * .7, cy - h * .15), (cx + h * .7, cy - h * .15)], col, 2)
        b.path(f, [(cx - h * .35, cy - h * .8), (cx - h * .35, cy - h * .45)], col, 2); b.path(f, [(cx + h * .35, cy - h * .8), (cx + h * .35, cy - h * .45)], col, 2)
    elif name == "keyboard":
        R(b, f, cx - h * .8, cy - h * .5, h * 1.6, h * 1.0, "none", 2, stroke=col, sw=2)
        for i in range(4):
            for j in range(2): R(b, f, cx - h * .55 + i * h * .33, cy - h * .3 + j * h * .3, h * .16, h * .16, col, 0.5)
        b.path(f, [(cx - h * .35, cy + h * .3), (cx + h * .35, cy + h * .3)], col, 1.6)
    elif name == "clock":
        b.ell(f, cx, cy, h * .75, "none", stroke=col)
        b.path(f, [(cx, cy - h * .45), (cx, cy), (cx + h * .35, cy + h * .2)], col, 2)
    elif name == "undo": K.g_undo(b, f, cx, cy, size, col)
    elif name == "check": b.path(f, [(cx - h * .55, cy), (cx - h * .15, cy + h * .4), (cx + h * .6, cy - h * .45)], col, 2.2)


def dots3(b, f, cx, cy, col, k=1.0, o=None):
    for d in (-10, 0, 10): b.ell(f, cx + d, cy, 3 * k, col, opacity=o)


def pressed_veil(b, f, x, y, w, h, r, o=0.08): R(b, f, x, y, w, h, "#000000", r, opacity=o, name="pressed 8%")


def focus_ring(b, f, x, y, w, h, r): R(b, f, x - 4, y - 4, w + 8, h + 8, "none", r + 4, stroke=t["accent"], sw=2, name="focus ring")


# ---------------- board engine ----------------
def lines(s, size=12, w=COL): return CM.lines(s, size, w, 0.64)   # DM Mono runs ~0.6 em; margin for arrows and wide glyphs


def build_board(spec, Y):
    """Draw one board as batch steps. Returns (builder, plan)."""
    b = K.B()
    name, variants = spec["name"], spec["variants"]
    status = spec["status"]
    # ---- right column layout ----
    vy = PADA + 40 + (32 if spec.get("design_only") else 0)
    x = 0; rowh = 0; vpos = []
    for vn, fn, w, h in variants:
        if x and x + w > RW: x = 0; vy += rowh + 32 + (32 if spec.get("design_only") else 0); rowh = 0
        vpos.append((x, vy)); x += w + 32; rowh = max(rowh, h)
    sy = vy + rowh + 40 + 64                       # combineVariants pads 20 around the set
    cells = [(vn, w, h, None) for vn, fn, w, h in variants if vn not in spec.get("skip_states", ())] + [(lab, w, h, fn) for lab, fn, w, h in spec.get("extras", [])]
    cy = sy + 56; x = 0; rowh = 0; spos = []
    for lab, w, h, fn in cells:
        cw = max(w, 220)
        if x and x + cw > RW: x = 0; cy += rowh + 72 + 40; rowh = 0
        spos.append((x, cy)); x += cw + 40; rowh = max(rowh, h)
    ty = cy + rowh + 72 + 48 if cells else sy
    tv = spec.get("themes") or [variants[0][0]]
    tws = [next(w for vn, fn, w, h in variants if vn == n) for n in tv]
    ths = [next(h for vn, fn, w, h in variants if vn == n) for n in tv]
    half = (RW - 32) // 2
    if sum(tws) + 24 * (len(tws) - 1) + 48 <= half: fw, stacked = half, False
    else: fw, stacked = RW, True
    tpos = []; x = 24; yy = 48; rh = 0
    for w, h in zip(tws, ths):
        if x > 24 and x + w > fw - 24: x = 24; yy += rh + 24; rh = 0
        tpos.append((x, yy)); x += w + 24; rh = max(rh, h)
    fh = yy + rh + 24
    my = ty + 48 + (fh * 2 + 32 if stacked else fh) + 72
    mrows = []
    yy = my + 48
    for title, frames in spec.get("motion", []):
        fwm = max(w for _, _, w, _ in frames); fhm = max(h for _, _, _, h in frames)
        per = max(1, (RW + 40) // (fwm + 40))
        nrow = (len(frames) + per - 1) // per
        mrows.append((title, frames, yy, fwm, fhm, per))
        yy += 32 + nrow * (fhm + 48)
    rend = yy + 16 if mrows else my
    # ---- doc column height ----
    dl = [("PURPOSE", [spec["purpose"]]), ("PROPERTIES", spec["props"]), ("TOKENS", spec["tokens"]), ("CODE", [spec["code"]])]
    if spec.get("motion_doc"): dl.append(("MOTION", spec["motion_doc"]))
    if spec.get("notes"): dl.append(("NOTES", spec["notes"]))
    tl = max(1, math.ceil(len(name) * 22 / COL))
    ly0 = PADA + tl * 48 + 16
    lh = ly0 + 40
    for _, ls in dl: lh += 24 + sum(16 * lines(s) + 8 for s in ls) + 16
    AH = max(rend, lh) + PADA
    ab = b.frame(name, 0, Y, AW, AH, PAPER, clip=False)
    # ---- doc column ----
    T(b, ab, name, PADA, PADA, 34, INK, font=K.DISP, w=COL)
    sw_ = len(status) * 7.4 + 24
    R(b, ab, PADA, ly0, sw_, 24, STATUS_COL[status], 12, name="Code status")
    T(b, ab, status, PADA, ly0 + 4, 12, "#FFFFFF", w=sw_, align="center")
    ly = ly0 + 40
    for head, ls in dl:
        T(b, ab, head, PADA, ly, 9, DIM); ly += 24
        for s in ls: T(b, ab, s, PADA, ly, 12, INK, w=COL); ly += 16 * lines(s) + 8
        ly += 16
    # ---- variants ----
    T(b, ab, "VARIANTS", RX, PADA, 9, DIM)
    if status != "Open items":
        R(b, ab, RX + RW - 236, PADA - 2, 18, 12, "none", 4, stroke=HIT, sw=1, dashes=[4, 3], name="legend hit")
        T(b, ab, "48 dp hit area (annotation)", RX + RW - 210, PADA, 9, DIM)
    if status == "Design only, not in app":
        R(b, ab, RX + 90, PADA - 6, 200, 24, STATUS_COL[status], 12, name="Design only tag")
        T(b, ab, "Design only, not in app", RX + 90, PADA - 2, 12, "#FFFFFF", w=200, align="center")
    roots, labels = [], []
    for (vn, fn, w, h), (vx, vyy) in zip(variants, vpos):
        f = b.frame(vn, RX + vx, vyy, w, h, "#00000000", parent=ab, clip=False)
        lab = fn(b, f)
        roots.append(f); labels.append(lab)
        if vn in spec.get("design_only", ()):
            R(b, ab, RX + vx, vyy - 30, 200, 24, STATUS_COL["Design only, not in app"], 12, name="Design only tag")
            T(b, ab, "Design only, not in app", RX + vx, vyy - 26, 12, "#FFFFFF", w=200, align="center")
    # ---- states ----
    if cells: T(b, ab, "States", RX, sy, 24, INK, font=K.SUBF)
    caps = spec.get("captions", {})
    inst = []
    for (lab, w, h, fn), (sx, scy) in zip(cells, spos):
        short = ", ".join(p_.split("=")[1] for p_ in lab.split(", ")) if "=" in lab else lab
        cw_ = len(short) * 7.4 + 20
        R(b, ab, RX + sx, scy, cw_, 22, INK, 11, name="state chip")
        T(b, ab, short, RX + sx, scy + 3, 12, PAPER, w=cw_, align="center")
        if lab in spec.get("design_only", ()):
            R(b, ab, RX + sx + cw_ + 8, scy, 200, 22, STATUS_COL["Design only, not in app"], 11, name="Design only tag")
            T(b, ab, "Design only, not in app", RX + sx + cw_ + 8, scy + 3, 12, "#FFFFFF", w=200, align="center")
        cap = caps.get(lab, "")
        if cap: T(b, ab, cap, RX + sx, scy + 30, 10, DIM, w=max(w, 220))
        if fn is None: inst.append((lab, RX + sx, scy + 72))
        else:
            g = b.frame(lab, RX + sx, scy + 72, w, h, "#00000000", parent=ab, clip=False); fn(b, g)
    # ---- in each theme ----
    T(b, ab, "In each theme", RX, ty, 24, INK, font=K.SUBF)
    tframes = []
    for j, mode in enumerate(("Tang Light", "Tang Dark")):
        fx, fy = (RX, ty + 48 + j * (fh + 32)) if stacked else (RX + j * (half + 32), ty + 48)
        fr = b.frame(f"{name} · {mode}", fx, fy, fw, fh, t["bg"], parent=ab, clip=True)
        R(b, fr, 0, 0, fw, fh, "none", 16, stroke=t["muted"], sw=1, name="edge")
        T(b, fr, mode, 24, 16, 10, t["dim"])
        tframes.append((mode, fr))
    # ---- motion ----
    if mrows:
        T(b, ab, "Motion", RX, my, 24, INK, font=K.SUBF)
        for title, frames, yy, fwm, fhm, per in mrows:
            T(b, ab, title, RX, yy, 12, INK)
            for i, (lab, fn, w, h) in enumerate(frames):
                mx = RX + (i % per) * (fwm + 40); myy = yy + 32 + (i // per) * (fhm + 48)
                g = b.frame(f"{title} · {lab}", mx, myy, fwm, fhm, t["bg"], parent=ab, clip=True)
                R(b, g, 0, 0, fwm, fhm, "none", 12, stroke=t["muted"], sw=1, name="edge")
                fn(b, g)
                T(b, ab, lab, mx, myy + fhm + 8, 10, DIM, w=fwm)
                if i % per: T(b, ab, "→", mx - 30, myy + fhm / 2 - 8, 12, DIM)
    for s_ in b.steps:
        s_.pop("_th", None)
        pr = s_.get("params", {}).get("props") or {}
        for k_ in ("fill", "stroke"):
            if isinstance(pr.get(k_), dict) and "$var" in pr[k_]: pr[k_] = {"$var": pr[k_]["$var"]}
    return b, dict(ab=ab, AH=AH, roots=roots, labels=labels, inst=inst, tframes=tframes, tv=tv, tpos=tpos)


def realise(spec, b, plan):
    out = L.batch(b.steps, spec["name"])
    idm = {st["as"]: res["id"] for st, res in zip(b.steps, out) if st.get("as") and isinstance(res, dict) and "id" in res}
    ab = idm[plan["ab"]["$ref"]]
    L.cmd("variable.setMode", {"ids": [ab], "collection": "Theme", "mode": "Tang Light"})
    for mode, fr in plan["tframes"]: L.cmd("variable.setMode", {"ids": [idm[fr["$ref"]]], "collection": "Theme", "mode": mode})
    ids = [idm[r["$ref"]] for r in plan["roots"]]
    made = L.cmd("component.createMultiple", {"ids": ids})
    cids = [m["id"] if isinstance(m, dict) else m for m in (made if isinstance(made, list) else made.get("ids", made.get("components", [])))] or ids
    vnames = [vn for vn, *_ in spec["variants"]]
    byname = dict(zip(vnames, cids))
    sid = cids[0]
    if len(cids) > 1:
        res = L.cmd("component.combineVariants", {"ids": cids})
        sid = res.get("id") if isinstance(res, dict) else cids[0]
    L.tool("set_properties", {"ids": [sid], "props": {"name": spec["name"]}})
    # text property: the label layer of every variant binds to one "Label" property
    labs = [(idm[l["$ref"]] if isinstance(l, dict) and "$ref" in l else None) for l in plan["labels"]]
    if spec.get("label_prop") and any(labs):
        first = next(x for x in labs if x)
        try:
            L.cmd("component.addProperty", {"id": sid, "name": spec["label_prop"], "type": "text", "layer": first})
            for x in labs:
                if x and x != first: L.cmd("component.bindProperty", {"layer": x, "property": spec["label_prop"], "field": "characters"})
        except Exception as e: print("label prop", spec["name"], e)
    steps = [{"command": "instance.create", "params": {"component": byname[lab], "parent": ab, "x": x, "y": y}} for lab, x, y in plan["inst"]]
    for mode, fr in plan["tframes"]:
        for n, (x, y) in zip(plan["tv"], plan["tpos"]):
            steps.append({"command": "instance.create", "params": {"component": byname[n], "parent": idm[fr["$ref"]], "x": x, "y": y}})
    if steps:
        res = L.batch(steps, spec["name"] + " instances")
        # hit areas are documented once, on the variant set: hide the overlay inside every instance
        hide = []
        def walk(n):
            if n.get("name") == "Hit areas": hide.append(n["id"]); return
            for c in n.get("children", []) or []: walk(c)
        for r in res or []:
            if isinstance(r, dict) and "id" in r:
                try: walk(L.tool("get_node", {"id": r["id"], "depth": 4}))
                except Exception as e: print("hit walk", e)
        if hide: L.tool("set_properties", {"ids": hide, "props": {"visible": False}})
        ov = spec.get("inst_labels", {})
        if ov and spec.get("label_prop"):
            comps = [s_["params"]["component"] for s_ in steps]
            rid = {cid: n for n, cid in byname.items()}
            for r, c_ in zip(res or [], comps):
                n = rid.get(c_)
                if n in ov and isinstance(r, dict) and "id" in r:
                    try: L.cmd("instance.setProperties", {"ids": [r["id"]], "properties": {spec["label_prop"]: ov[n]}})
                    except Exception as e: print("inst label", n, e)
    return ab, sid


def export(nid, path, scale=1):
    r = L.rpc("tools/call", {"name": "export", "arguments": {"ids": [nid], "format": "png", "scale": scale}})
    for c in r.get("result", {}).get("content", []):
        if c.get("type") == "image":
            open(path, "wb").write(base64.b64decode(c["data"])); return path
    print("export failed", nid, str(r)[:300])


def ensure_page():
    pl = {p["name"]: p["id"] for p in L.cmd("page.list")}
    if PAGE not in pl:
        L.cmd("page.add", {"name": PAGE})
        pl = {p["name"]: p["id"] for p in L.cmd("page.list")}
        names = [p["name"] for p in L.cmd("page.list")]
        L.cmd("page.move", {"id": pl[PAGE], "index": names.index(AFTER) + 1})
        L.cmd("page.setBackground", {"id": pl[PAGE], "color": "#EFE8DC"})
    return pl[PAGE]


# =====================================================================================
# A. Buttons
# =====================================================================================
FW = K.W - 40            # full-width sheet button: 20 side margins on a 412 screen
SPLIT = (FW - 8) // 2    # flex_1 pair with an 8 gap


def filled(b, f, x, y, w, label, fill, ink, size=12, font=None, state="Default", r=24, h=48):
    """Pill button. state: Default | Pressed | Disabled | Busy. Returns the label ref."""
    if state == "Pressed":                                   # scale 0.98 about the centre, 8 % darker
        dw, dh = w * 0.02, h * 0.02
        x, y, w, h = x + dw / 2, y + dh / 2, w - dw, h - dh
    if state == "Disabled": fill, ink = t["muted"], t["dim"]
    R(b, f, x, y, w, h, fill, r, name="fill")
    if state == "Pressed": pressed_veil(b, f, x, y, w, h, r)
    lab = None
    if state == "Busy": dots3(b, f, x + w / 2, y + h / 2, ink)
    else: lab = T(b, f, label, x, label_y(y + h / 2, size), size, ink, font=font, w=w, align="center", name="Label")
    return lab


def fb_variant(width, typ, state):
    w = FW if width == "Full" else SPLIT
    def fn(b, f):
        lab = filled(b, f, 0, 0, w, "Save", t["text"], t["bg"], 12 if typ == "P" else 16, None if typ == "P" else K.SUBF, state)
        hits(b, f, [(0, 0, w, 48, 24)]); return lab
    return fn


def dg_variant(kind, state):
    def fn(b, f):
        if kind == "Row":   # delete from a row: icon-only trash on a danger disc, 48 hit; a11y label "Delete"
            b.ell(f, 24, 24, 20, t["danger"])
            if state == "Pressed": op(b, b.ell(f, 24, 24, 20, "#000000"), 0.08)
            icon(b, f, "trash", 24, 24, 24, t["on_danger"])
            hits(b, f, [(0, 0, 48, 48, 24)]); return None
        if kind == "Pair":
            filled(b, f, 0, 0, SPLIT, "Cancel", t["muted"], t["text"])
            lab = filled(b, f, SPLIT + 8, 0, SPLIT, "Delete", t["danger"], t["on_danger"])
            hits(b, f, [(0, 0, SPLIT, 48, 24), (SPLIT + 8, 0, SPLIT, 48, 24)]); return lab
        lab = filled(b, f, 0, 0, SPLIT, "Delete", t["danger"], t["on_danger"], state=state)
        hits(b, f, [(0, 0, SPLIT, 48, 24)]); return lab
    return fn


def tonal(b, f, x, y, content, state="Default", o=None):
    """32 dp tonal pill inside a 48 dp hit (8 slop above/below)."""
    ic = content in ("left", "right", "pencil", "refresh")
    w = 32 if ic else 24 + len(content) * 7.2
    g = b.frame("pill", x, y + 8, w, 32, "#00000000", parent=f, clip=False)
    if o is not None: op(b, g, o)
    R(b, g, 0, 0, w, 32, t["muted"], 16)
    if state == "Pressed": pressed_veil(b, g, 0, 0, w, 32, 16)
    lab = None
    if ic: icon(b, g, content, w / 2, 16, 16 if content in ("left", "right") else 20, t["text"])
    else: lab = T(b, g, content, 0, 8, 12, t["text"], w=w, align="center", name="Label")
    return w, lab



def outlined(b, f, x, y, w, label, state="Default", border=None):
    g = b.frame("button", x, y, w, 48, "#00000000", parent=f, clip=False)
    if state == "Disabled": op(b, g, 0.38)
    if state == "Focused": R(b, g, -4, -4, w + 8, 56, "none", 28, stroke=t["accent"], sw=4, opacity=0.18, name="focus halo 18 %")
    R(b, g, 0, 0, w, 48, t["muted"] if state == "Pressed" else "none", 24, stroke=border or (t["accent"] if state == "Focused" else t["dim"]), sw=2, name="outline")
    return T(b, g, label, 0, label_y(24, 12), 12, t["text"], w=w, align="center", name="Label")


RSUB = "Every {} h on Wi-Fi, never when the battery's hangin' low"


def trow(b, f, y, state="Default", hrs=6, roll=None):
    """Settings row with a trailing text action (calendars_view.rs:281). roll = (old, new, p)."""
    H_ = 64
    if state == "Pressed": R(b, f, 0, y, FW, H_, t["muted"], 0, name="row pressed")
    T(b, f, "Refresh calendar links", 20, y + 10, 12, t["text"])
    if roll:
        a, c, p = roll
        g = b.frame("subtitle roll", 20, y + 28, 260, 28, "#00000000", parent=f, clip=True)
        op(b, T(b, g, RSUB.format(a), 0, -28 * p, 10, t["dim"], w=260), 1 - p)
        op(b, T(b, g, RSUB.format(c), 0, 28 * (1 - p), 10, t["dim"], w=260), p)
    else: T(b, f, RSUB.format(hrs), 20, y + 28, 10, t["dim"], w=260)
    # Drop-target treatment (build.py drop_targets hover): a soft accent tint (18 %) behind the accent word, so the
    # action reads as a button even where accent sits close to text (Tang Light: accent #2C4829 vs text #1E2A14).
    R(b, f, FW - 88, y + H_ / 2 - 16, 76, 32, t["accent"], 16, opacity=0.18, name="action tint 18 %")
    return T(b, f, "Change", FW - 88, label_y(y + H_ / 2, 12), 12, t["accent"], w=76, align="center", name="Label")


@board
def button():
    """Filled + Outlined + Danger merged (user, 2026-12-03): one Button whose fill takes any colour."""
    def fv(width, state, fill="text", ink="bg", label="Save"):
        w = FW if width == "Full" else SPLIT
        def fn(b, f):
            lab = filled(b, f, 0, 0, w, label, t[fill], t[ink], 12, None, state)
            hits(b, f, [(0, 0, w, 48, 24)]); return lab
        return fn
    def ov(width, state):
        w = FW if width == "Full" else SPLIT
        def fn(b, f):
            lab = outlined(b, f, 0, 0, w, "Cancel", state); hits(b, f, [(0, 0, w, 48, 24)]); return lab
        return fn
    V = [(f"Style=Filled, Width=Full, State={st}", fv("Full", st), FW, 48) for st in ("Default", "Pressed", "Disabled", "Busy")] + \
        [(f"Style=Filled, Width=Split, State={st}", fv("Split", st), SPLIT, 48) for st in ("Default", "Pressed", "Disabled")] + \
        [(f"Style=Outlined, Width=Split, State={st}", ov("Split", st), SPLIT, 48) for st in ("Default", "Pressed", "Focused", "Disabled")] + \
        [("Style=Outlined, Width=Full, State=Default", ov("Full", "Default"), FW, 48)] + \
        [(f"Style=Filled, Width=Hug, State={st}", (lambda st: lambda b, f: hug(st)(b, f))(st), 96, 48) for st in ("Default", "Pressed")]
    def hug(state, label="Change"):
        """Width=Hug: compact 32 dp pill sized to its label, inside a 48 dp hit (trailing action in a row). Default fill muted."""
        def fn(b, f):
            w = 24 + len(label) * 7.2
            lab = filled(b, f, (96 - w) / 2, 8, w, label, t["muted"], t["text"], 12, None, state, r=16, h=32)
            hits(b, f, [(0, 0, 96, 48, 24)]); return lab
        return fn
    def row(hrs=6, state="Default", roll_=None):
        def fn(b, f):
            H_ = 64
            if state == "Pressed": R(b, f, 0, 0, FW, H_, t["muted"], 0, name="row pressed")
            T(b, f, "Refresh calendar links", 20, 10, 12, t["text"])
            if roll_ is not None:
                g = b.frame("subtitle roll", 20, 28, 240, 28, "#00000000", parent=f, clip=True)
                op(b, T(b, g, RSUB.format(6), 0, -28 * roll_, 10, t["dim"], w=240), 1 - roll_)
                op(b, T(b, g, RSUB.format(12), 0, 28 * (1 - roll_), 10, t["dim"], w=240), roll_)
            else: T(b, f, RSUB.format(hrs), 20, 28, 10, t["dim"], w=240)
            w = 24 + 6 * 7.2
            filled(b, f, FW - 12 - w, 16, w, "Change", t["muted"], t["text"], 12, None, "Pressed" if state == "Pressed" else "Default", r=16, h=32)
            hits(b, f, [(FW - 12 - w - 8, 8, w + 16, 48, 24)])
        return fn
    def swatch_row(b, f):   # the Fill property: any colour; ink is its on-colour
        for i, (fill, ink, lab) in enumerate((("text", "bg", "Save"), ("danger", "on_danger", "Delete"), ("accent", "bg", "Apply"), ("muted", "text", "Cancel"))):
            filled(b, f, (i % 2) * (SPLIT + 8), (i // 2) * 64, SPLIT, lab, t[fill], t[ink])
            T(b, f, f"Fill {fill} · ink {ink}", (i % 2) * (SPLIT + 8), (i // 2) * 64 + 50, 9, t["dim"], w=SPLIT, align="center")
        hits(b, f, [((i % 2) * (SPLIT + 8), (i // 2) * 64, SPLIT, 48, 24) for i in range(4)])
    def press(k, veil, fill="text", ink="bg", lab="Save"):
        def fn(b, f):
            w = 300 * (1 - 0.02 * k); R(b, f, 20 + (300 - w) / 2, 24 + 0.48 * k, w, 48 - 0.96 * k, t[fill], 24)
            if veil: R(b, f, 20 + (300 - w) / 2, 24 + 0.48 * k, w, 48 - 0.96 * k, "#000000", 24, opacity=0.08 * veil)
            T(b, f, lab, 20, 40, 12, t[ink], w=300, align="center")
        return fn
    def busy(p):
        def fn(b, f):
            R(b, f, 20, 24, 300, 48, t["text"], 24)
            if p < 0.5: op(b, T(b, f, "Save", 20, 40, 12, t["bg"], w=300, align="center"), 1 - 2 * p)
            if p > 0.5: dots3(b, f, 170, 48, t["bg"], o=2 * p - 1)
        return fn
    def focus(k):
        def fn(b, f):
            outlined(b, f, 20, 24, SPLIT, "Cancel", "Default")
            if k:
                op(b, R(b, f, 16, 20, SPLIT + 8, 56, "none", 28, stroke=t["accent"], sw=4), 0.18 * k)
                op(b, R(b, f, 20, 24, SPLIT, 48, "none", 24, stroke=t["accent"], sw=2), k)
        return fn
    return dict(name="Button", status="In app, design differs",
        purpose="The one text button (was Filled, Danger, Outlined and Text button). Full / Split in sheets and dialogs; Hug is the compact trailing action in a settings row (Change). Filled is the confirm; Outlined is the secondary beside it (Cancel). The fill takes any colour: text for a plain confirm, danger for anything that deletes, accent, muted… and the label uses that colour's on-colour. Labels are literal. One confirm per sheet, at the bottom; a pair is Outlined Cancel + Filled confirm.",
        props=["Style: Filled, Outlined", "Width: Full (20 side margins), Split (flex_1 pair, 8 gap), Hug (32 dp pill sized to the label, 48 dp hit; trailing action in a row, default fill muted)", "State: Default, Pressed, Disabled, Busy (Filled); Focused (Outlined)",
               "Fill (Filled): any theme colour; override the 'fill' layer — text (default), danger (deletes), accent, muted. Ink = its on-colour (bg, on_danger, bg, text). Outlined: override the 'outline' stroke the same way",
               "Label: text property (literal: Save, Delete, Cancel, OK)", "Type: P; Recordings uses H4 Righteous (set on the label)"],
        tokens=["filled: fill any role (default text), ink its on-colour", "outlined: text_dim 2 dp border, text ink; focused: accent border + 4 dp 18 % halo", "pressed: scale 0.98 + 8 % black veil (Filled); muted fill (Outlined)", "disabled: muted fill, text_dim ink (Filled); 38 % (Outlined)"],
        code="Hug: calendars_view.rs:281 row(..., \"Change\") (code draws a bare accent word; each tap cycles REFRESH_CHOICES). feed_view.rs:2100 sheet_button · rec_view.rs:1189 btn (fill / ink already passed in, so any colour works) · rec_view.rs:1227 delete confirm (danger fill). Height 48, radius 24. Outlined: not in app yet. Pressed style: design only. Code delete label \"Trash that thang\" → literal \"Delete\".",
        motion_doc=["Press in 60 ms, out 120 ms (scale 0.98 + veil); Outlined fills muted on the same timing", "Label ↔ busy dots crossfade 120 ms; width never changes", "Focus: border crossfades to accent in 120 ms", "Hug in a row: the row's subtitle rolls to the new value (P5); the button stays put"],
        notes=["The icon-only trash that deletes a row is Icon button · Danger, not a Button."],
        variants=V, label_prop="Label",
        inst_labels={vn: ("Change" if "Hug" in vn else "Cancel") for vn, *_ in V if "Hug" in vn or "Outlined" in vn},
        captions={V[0][0]: "Resting. Fill text, ink bg. Literal label.", V[1][0]: "0.98 scale, 8 % black veil.", V[2][0]: "muted fill, text_dim ink.", V[3][0]: "Label crossfades to 3 dots; width unchanged.",
                  V[4][0]: "Half of a pair (8 gap).", V[5][0]: "Split pressed.", V[6][0]: "Split disabled.",
                  V[7][0]: "Transparent, 2 dp text_dim border.", V[8][0]: "Fills muted.", V[9][0]: "Accent border + soft halo.", V[10][0]: "38 %.", V[11][0]: "Full-width secondary.", V[12][0]: "Hug: 32 dp pill, muted fill, literal label; 48 dp hit.", V[13][0]: "0.98 + 8 % veil.",
                  "In a settings row": "Trailing Button · Hug. The row title/subtitle say what it changes.",
                  "Fill: any colour": "Same component, the fill overridden; ink follows.", "Pair: Cancel + Save": "Outlined Cancel, Filled confirm.", "Pair: Cancel + Delete": "Fill danger for anything that deletes."},
        extras=[("Fill: any colour", swatch_row, FW, 120), ("In a settings row", row(), FW, 64),
                ("Pair: Cancel + Save", lambda b, f: (outlined(b, f, 0, 0, SPLIT, "Cancel"), filled(b, f, SPLIT + 8, 0, SPLIT, "Save", t["text"], t["bg"]), hits(b, f, [(0, 0, SPLIT, 48, 24), (SPLIT + 8, 0, SPLIT, 48, 24)])), FW, 48),
                ("Pair: Cancel + Delete", lambda b, f: (outlined(b, f, 0, 0, SPLIT, "Cancel"), filled(b, f, SPLIT + 8, 0, SPLIT, "Delete", t["danger"], t["on_danger"]), hits(b, f, [(0, 0, SPLIT, 48, 24), (SPLIT + 8, 0, SPLIT, 48, 24)])), FW, 48)],
        themes=[V[0][0], V[4][0], V[7][0], V[2][0]],
        motion=[("Press · 60 ms in, 120 ms out", [("0 ms", press(0, 0), 340, 96), ("60 ms · held", press(1, 1), 340, 96), ("120 ms after release", press(0, 0), 340, 96)]),
                ("Press · danger fill, same timing", [("0 ms", press(0, 0, "danger", "on_danger", "Delete"), 340, 96), ("60 ms · held", press(1, 1, "danger", "on_danger", "Delete"), 340, 96), ("120 ms after release", press(0, 0, "danger", "on_danger", "Delete"), 340, 96)]),
                ("Busy · 120 ms fade-through", [("0 ms", busy(0), 340, 96), ("30 ms", busy(0.25), 340, 96), ("90 ms", busy(0.75), 340, 96), ("120 ms", busy(1), 340, 96)]),
                ("Hug in a row · tap, the subtitle rolls (P5)", [("0 ms", row(roll_=0.0), FW, 64), ("~100 ms · old out", row(roll_=0.5), FW, 64), ("~250 ms · settled", row(roll_=1.0), FW, 64)]),
                ("Outlined focus · border 120 ms", [("0 ms", focus(0), SPLIT + 40, 96), ("60 ms", focus(0.5), SPLIT + 40, 96), ("120 ms", focus(1), SPLIT + 40, 96)])])


GLYPH = {"AppInfo": "info", "Hide": "hide", "Uninstall": "trash", "Pause": "pause", "UninstallUpdates": "updates"}


def sticker(b, f, cx, cy, glyph, state="Idle", sink=None, gk=1.0, dx=0):
    """Round sticker button: face 36 raised 2 dp over a hard text shadow; glyph 18."""
    cx += dx
    d = 2 if state == "Pressed" else (sink if sink is not None else 0)
    if state == "Focused": b.ell(f, cx, cy, 22, "none", stroke=t["accent"], sw=2)
    b.ell(f, cx + 2, cy + 2, 18, t["text"])
    b.ell(f, cx + d, cy + d, 18, t["accent"] if state == "Pressed" else t["muted"])
    icon(b, f, GLYPH[glyph], cx + d, cy + d, 18 * gk, t["bg"] if state == "Pressed" else (t["dim"] if state == "Disabled" else t["text"]))




def kebab_btn(b, f, cx, cy, active=False, fill_k=None):
    k = (1.0 if active else 0.0) if fill_k is None else fill_k
    r = b.ell(f, cx, cy, 14, t["muted"])
    op(b, r, k)
    icon(b, f, "kebab", cx, cy, 18, t["text"])


def icon_btn(b, f, cx, cy, kind, state="Default", glyph=None, roll=None, tint=None):
    if kind == "Accent":   # snackbar Undo: accent glyph 24; pressed = accent 18 % tint circle (the drop-target / action-pill tint)
        k = (1.0 if state == "Pressed" else 0.0) if tint is None else tint
        if k: op(b, b.ell(f, cx, cy, 20, t["accent"]), 0.18 * k)
        icon(b, f, glyph or "undo", cx, cy, 24, t["accent"]); return
    if kind in ("Tonal", "Outlined", "Accent filled", "Danger"):   # icon buttons on mocks (build.ibtn): 40 disc, glyph 24, 48 hit
        disc, ink = {"Tonal": (t["muted"], t["text"]), "Outlined": (t["surface"], t["text"]), "Accent filled": (t["accent"], t["bg"]), "Danger": (t["danger"], t["on_danger"])}[kind]
        b.ell(f, cx, cy, 20, disc, stroke=t["text"] if kind == "Outlined" else None, sw=1.5)
        if state == "Pressed": op(b, b.ell(f, cx, cy, 20, "#000000"), 0.08)
        icon(b, f, glyph, cx, cy, 24, ink); return
    if kind == "Standard":
        if state == "Active": b.ell(f, cx, cy, 20, t["muted"])
        icon(b, f, glyph or "close", cx, cy, 20, t["text"])
    else:
        b.ell(f, cx, cy, 20, t["text"])
        if roll is not None:
            g = b.frame("glyph roll", cx - 20, cy - 20, 40, 40, "#00000000", parent=f, clip=True)
            o_ = b.frame("old", 0, -30 * roll, 40, 40, "#00000000", parent=g, clip=False); op(b, o_, 1 - roll)
            icon(b, o_, "play", 20, 20, 28, t["bg"])
            n = b.frame("new", 0, 30 * (1 - roll), 40, 40, "#00000000", parent=g, clip=False); op(b, n, roll)
            icon(b, n, "pausebars", 20, 20, 28, t["bg"])
        else: icon(b, f, {"pause": "pausebars"}.get(glyph or "play", glyph or "play"), cx, cy, 28, t["bg"])


def wave_disc(b, f, cx, cy, r, ms, fill, amp=0.06, stroke=None):
    """The press ripple (menu.rs ripple_radius): r(θ) = R(1 + a·env·sin(6θ + φ)), φ = 3 turns/s, env = e^(−t/110 ms)(1 − t/360 ms).
    amp is drawn at 0.06 like the code; the motion strip exaggerates it so the wave reads at doc scale."""
    ts = ms / 1000; env = math.exp(-ts / 0.11) * max(0.0, 1 - ts / 0.36); phi = 2 * math.pi * 3 * ts
    pts = [(cx + r * (1 + amp * env * math.sin(6 * th + phi)) * math.cos(th), cy + r * (1 + amp * env * math.sin(6 * th + phi)) * math.sin(th))
           for th in (2 * math.pi * k / 72 for k in range(72))]
    return b.path(f, pts, stroke, 2 if stroke else 0, fill=fill, closed=True)


def wave_pts(pts, cx, cy, ms, amp=0.06):
    """Each point moved along its ray from (cx, cy) by the press ripple (menu.rs ripple_radius)."""
    if ms is None: return pts
    ts = ms / 1000; env = math.exp(-ts / 0.11) * max(0.0, 1 - ts / 0.36); phi = 2 * math.pi * 3 * ts
    out = []
    for x, y in pts:
        th = math.atan2(y - cy, x - cx); k = 1 + amp * env * math.sin(6 * th + phi)
        out.append((cx + (x - cx) * k, cy + (y - cy) * k))
    return out


def rrect_pts(x, y, w, h, r, n=10):
    pts = []
    for (ccx, ccy, a0) in ((x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)):
        for i in range(n + 1):
            a = math.radians(a0 + 90 * i / n); pts.append((ccx + r * math.cos(a), ccy + r * math.sin(a)))
    return pts


def ell_pts(cx, cy, rx, ry, n=72):
    return [(cx + rx * math.cos(2 * math.pi * k / n), cy + ry * math.sin(2 * math.pi * k / n)) for k in range(n)]


@board
def icon_button():
    def v(kind, state, glyph=None):
        def fn(b, f): icon_btn(b, f, 24, 24, kind, state, glyph); hits(b, f, [(0, 0, 48, 48, 24)])
        return fn
    V = [("Kind=Standard, State=Default", v("Standard", "Default"), 48, 48), ("Kind=Standard, State=Active", v("Standard", "Active"), 48, 48),
         ("Kind=Filled toggle, State=Play", v("Filled toggle", "Default", "play"), 48, 48), ("Kind=Filled toggle, State=Pause", v("Filled toggle", "Default", "pause"), 48, 48),
         ("Kind=Accent, State=Default", v("Accent", "Default", "undo"), 48, 48), ("Kind=Accent, State=Pressed", v("Accent", "Pressed", "undo"), 48, 48),
         ("Kind=Tonal, State=Default", v("Tonal", "Default", "pencil"), 48, 48), ("Kind=Outlined, State=Default", v("Outlined", "Default", "open"), 48, 48),
         ("Kind=Accent filled, State=Default", v("Accent filled", "Default", "refresh"), 48, 48), ("Kind=Danger, State=Default", v("Danger", "Default", "trash"), 48, 48),
         ("Kind=Tonal, State=Pressed", v("Tonal", "Pressed", "pencil"), 48, 48),
         ("Kind=Tonal, State=Reorder", lambda b, f: (tonal(b, f, 8, 8, "left"), hits(b, f, [(0, 0, 48, 48, 24)])), 48, 48)] + \
        [(f"Kind=Sticker, State={st_}", (lambda st_: lambda b, f: (sticker(b, f, 24, 24, "AppInfo", st_), hits(b, f, [(0, 0, 48, 48, 24)])))(st_), 48, 48)
         for st_ in ("Idle", "Pressed", "Focused", "Disabled")] + \
        [("Kind=Overflow, State=Default", lambda b, f: (kebab_btn(b, f, 24, 24, False), hits(b, f, [(0, 0, 48, 48, 24)])), 48, 48),
         ("Kind=Overflow, State=Active", lambda b, f: (kebab_btn(b, f, 24, 24, True), hits(b, f, [(0, 0, 48, 48, 24)])), 48, 48),
         ("Kind=Back, State=Default", lambda b, f: (back_btn(b, f, 24, 24), hits(b, f, [(0, 0, 48, 48, 24)])), 48, 48),
         ("Kind=Back, State=Entering", lambda b, f: (back_btn(b, f, 24, 24, 0.5), hits(b, f, [(0, 0, 48, 48, 24)])), 48, 48)]
    def bf(k): return lambda b, f: (back_btn(b, f, 40, 40, k), T(b, f, "Recordings", 72, 30, 16, t["text"], font=K.SUBF))
    def ov_ctx(ctx, active=False):
        def fn(b, f):
            if ctx == "Feed card": R(b, f, 0, 0, 184, 48, t["surface"], (0, 16, 0, 0)); T(b, f, "The Verge", 12, 16, 10, t["dim"])
            else: T(b, f, "Call recordings", 0, 12, 16, t["text"], font=K.SUBF)
            kebab_btn(b, f, 160, 24, active); hits(b, f, [(136, 0, 48, 48, 24)])
        return fn
    def ov_fill(k): return lambda b, f: (R(b, f, 16, 24, 160, 48, t["surface"], (0, 16, 0, 0)), kebab_btn(b, f, 152, 48, fill_k=k))
    def ov_menu(b, f):
        R(b, f, 16, 24, 160, 48, t["surface"], (0, 16, 0, 0)); kebab_btn(b, f, 152, 48, True)
        op(b, R(b, f, 40, 82, 150, 24, t["surface"], 12, stroke=t["text"], sw=2), 0.6); op(b, T(b, f, "Card settings", 52, 87, 10, t["text"]), 0.6)
    def ripple(kind, ms, glyph=None):
        def fn(b, f):
            if kind == "Sticker": sticker(b, f, 60, 44, "Hide", "Pressed" if ms < 120 else "Idle")
            elif kind == "Standard":
                if ms: op(b, wave_disc(b, f, 60, 44, 20, ms, t["muted"], amp=0.18), max(0.4, math.exp(-ms / 110)))
                icon(b, f, "close", 60, 44, 20, t["text"])
            else:
                wave_disc(b, f, 60, 44, 20, ms, t["accent"], amp=0.18); icon(b, f, glyph, 60, 44, 24, t["bg"])
            if kind == "Sticker" and ms: wave_disc(b, f, 60, 44, 22, ms, "none", amp=0.18, stroke=t["accent"])
        return fn
    def popin(ms):   # long-press menu footer: stickers rise 6 dp and fade in, 24 ms apart, 120 ms after the card
        def fn(b, f):
            for i, g in enumerate(("AppInfo", "Hide", "Uninstall")):
                k = max(0.0, min(1.0, (ms - 24 * i) / 120))
                gr = b.frame(g, 0, 0, 200, 88, "#00000000", parent=f, clip=False); op(b, gr, k)
                sticker(b, gr, 40 + 60 * i, 44 + 6 * (1 - k), g)
        return fn
    GL = [("refresh", "Retry / Try again"), ("share", "Share"), ("open", "Open in…"), ("pencil", "Edit / Rename"), ("play", "Preview"), ("check", "Done"), ("plus", "Add / New"), ("close", "Cancel / Clear"), ("trash", "Delete"), ("undo", "Undo")]
    def glyphs(b, f):
        for i, (g_, a_) in enumerate(GL):
            x_ = 8 + (i % 5) * 64; y_ = (i // 5) * 72
            icon(b, f, g_, x_ + 24, y_ + 24, 24, t["text"]); T(b, f, a_, x_ - 8, y_ + 50, 9, t["dim"], w=64, align="center")
    def roll(p): return lambda b, f: icon_btn(b, f, 60, 44, "Filled toggle", roll=p)
    def bar(b, f):
        R(b, f, 0, 0, FW, 56, t["surface"], 28)
        icon_btn(b, f, 32, 28, "Filled toggle", glyph="pause"); T(b, f, "Reading aloud · 1.0×", 64, 20, 12, t["text"])
        icon_btn(b, f, FW - 32, 28, "Standard"); hits(b, f, [(8, 4, 48, 48, 24), (FW - 56, 4, 48, 48, 24)])
    return dict(name="Icon button", status="In app",
        purpose="Common actions as icons (the rule: icon over text for common actions; sheet confirms, choices, permission grants and menu rows stay text). Every icon button has a 48 dp hit and keeps the literal action as its a11y label. Speak bar: Play/Pause (filled toggle), Close (standard). Snackbar Undo (accent). Tonal ✎ Rename / Edit and ◀ ▶ reorder (was Tonal button); outlined ↗ Open in, ▶ Preview, + New workspace, ✕ Clear; accent-filled ⟳ Retry; danger trash Delete; Sticker (was Round button): the long-press menu footer (App info, Hide, Uninstall, Pause, Uninstall updates) and drag drop targets. Back ‹ leaves a sub-screen (was Close and Back; Close is Standard ✕), a11y \"Back\". Overflow (was Overflow button): ⋮ opens a card or header settings menu (settings live in overflow), a11y \"More options\". Every kind plays the sine-wave ripple on press.",
        props=["Kind: Standard, Filled toggle, Accent, Tonal, Outlined, Accent filled, Danger, Sticker, Overflow (⋮; Active while its menu is open), Back (‹; Entering scales with b; not drawn when the screen is hosted as a page)", "State: Default, Active, Play, Pause, Pressed, Reorder (Tonal ◀ ▶); Sticker: Idle, Pressed, Focused, Disabled", "Glyph (24 grid, stroke 2): refresh, share, open, pencil, play, check, plus, close, trash, undo"],
        tokens=["standard glyph: text; active fill: muted", "filled disc: text, glyph bg", "accent glyph: accent, 24; pressed: accent 18 % tint circle (r 20)",
                "tonal: muted disc r 20, text glyph", "outlined: surface disc, 1.5 text ring, text glyph", "accent filled: accent disc, bg glyph", "danger: danger disc, on_danger glyph", "pressed (disc kinds): 8 % black veil", "sticker: muted face (accent pressed) over a hard 2 dp text shadow; glyph text (bg pressed, text_dim disabled); focus ring accent"],
        code="ui.rs icon_btn / icon_btn_disc (press ripple, 2026-12-03); feed_speak.rs:327. Box 40, radius 20, hit 48. Sticker: menu.rs round_button_ex (face 36, shadow 2, glyph 18). Tonal: edit_view.rs edit_btn_ax. Close: rec_view.rs:928, feed_speak.rs:356 (glyph 20). Back: rec_view.rs:782-795, :1645 (glyph 24; size 48·b, opacity b). Overflow: feed_view.rs:1513 (card), rec_view.rs:765 (header): ring 28, glyph 18, hit 48.",
        motion_doc=["Press, every kind: the disc's edge is a travelling sine wave for 360 ms, r(θ) = R(1 + 0.06·env·sin(6θ + φ)), φ = 3 turns/s, env = e^(−t/110 ms)(1 − t/360 ms); a circle again by 360 ms. Standard (no disc) waves an 18 % ink disc",
                    "Sticker: face sinks 2 dp onto its shadow and fills accent (spring 600/22/1); glyph moment with the ripple (240 ms): info dot hops, eye blinks, lid tips 18°; disabled tap head-shakes; menu footer pops in left to right (6 dp rise + fade, 24 ms apart)",
                    "Back: scales and fades with b (0 → 0.5 → 1) as the sub-screen enters; not drawn when the screen is a page",
                    "Overflow: ring fills muted over 120 ms, then the menu grows out of it; empties 120 ms when it closes",
                    "Tonal ◀ ▶: fades on its level (~160 ms) when the row becomes first or last",
                    "Play ↔ Pause: the glyph rolls (P5): old rises and fades, new rises in", "Accent press: the 18 % tint fades in 60 ms, out 120 ms; it fades with the snackbar on exit",
                    "Disc kinds press: 8 % black veil in 60 ms, out 120 ms, as Filled button", "⟳ Retry: the glyph turns one clockwise turn (360 ms) while it reloads; ✓ Done: the edit chrome fades out (no cut)",
                    "Reduce motion: veil / state change only: no ripple, turn, glyph moment, pop-in or shake"],
        variants=V,
        captions={V[0][0]: "Close, glyph 20 in a 40 box.", V[1][0]: "muted fill while held.", V[2][0]: "Paused: shows Play.", V[3][0]: "Playing: shows Pause.",
                  V[4][0]: "Snackbar Undo · a11y \"Undo\". Undo arrow 24 in accent, 48 hit.", V[5][0]: "Accent 18 % tint circle while held.",
                  V[6][0]: "Tonal ✎ · a11y \"Rename ‹name›\" (workspace card).", V[7][0]: "Outlined ↗ · a11y \"Open in Vanadium\" (reader header).",
                  V[8][0]: "Accent filled ⟳ · a11y \"Retry\" (error cards; was the Retry pill).", V[9][0]: "Danger trash · a11y \"Delete recording\" / \"Delete selected\".", V[10][0]: "8 % black veil while held (all disc kinds).",
                  V[11][0]: "◀ ▶ reorder (workspace / page rows in Edit); fades on its level when first or last.",
                  V[12][0]: "Sticker · menu footer and drop targets. Face 2 dp over its shadow.", V[13][0]: "Sinks onto the shadow; accent face, bg glyph.",
                  V[14][0]: "2 dp accent ring at radius 22.", V[15][0]: "text_dim glyph; a tap head-shakes.",
                  V[16][0]: "Overflow ⋮ · a11y \"More options\". Ring 28, glyph 18.", V[17][0]: "Ring muted while its menu is open.", V[18][0]: "Back ‹ · a11y \"Back\". Glyph 24.", V[19][0]: "b = 0.5: size 24, opacity 0.5.",
                  "On a feed card": "Card corner; opens Card settings.", "In the Recordings header": "Opens the page's settings."},
        extras=[("On a feed card", ov_ctx("Feed card"), 184, 48), ("In the Recordings header", ov_ctx("Rec header", True), 184, 48), ("In the speak bar", bar, FW, 56), ("Glyphs · 24 grid, stroke 2 · a11y is the literal action", glyphs, 320, 140)],
        themes=[V[0][0], V[2][0], V[4][0], V[6][0], V[7][0], V[8][0], V[9][0], V[12][0], V[16][0]],
        motion=[("Press · sine-wave ripple, every kind (360 ms; wave exaggerated here)", [(f"{k_} · {ms} ms", ripple(k_, ms, "refresh"), 120, 88) for k_ in ("Standard", "Accent filled", "Sticker") for ms in (0, 60, 160, 360)]),
                ("Overflow · ring fills 120 ms, then the menu opens", [("0 ms", ov_fill(0), 200, 120), ("60 ms", ov_fill(0.5), 200, 120), ("120 ms", ov_fill(1), 200, 120), ("~180 ms · menu growing", ov_menu, 200, 120)]),
                ("Back enters with b", [("b = 0", bf(0), 220, 80), ("b = 0.5", bf(0.5), 220, 80), ("b = 1", bf(1), 220, 80)]),
                ("Sticker · menu footer pops in, 24 ms apart", [(f"{ms} ms", popin(ms), 200, 88) for ms in (0, 40, 80, 168)]),
                ("Active · muted fill in 120 ms", [(l_, (lambda k: lambda b, f: (op(b, b.ell(f, 60, 44, 20, t["muted"]), k) if k else None, icon(b, f, "close", 60, 44, 20, t["text"])))(k_), 120, 88) for l_, k_ in (("0 ms", 0), ("60 ms", 0.5), ("120 ms", 1))]),
                ("Play → Pause roll · P5", [("0 ms", roll(0), 120, 88), ("~100 ms · old out", roll(0.5), 120, 88), ("~250 ms · settled", roll(1), 120, 88)]),
                ("Accent (Undo) press · tint in 60 ms, out 120 ms", [(l_, (lambda k: lambda b, f: icon_btn(b, f, 60, 44, "Accent", tint=k))(k_), 120, 88) for l_, k_ in (("0 ms", 0), ("60 ms · held", 1), ("120 ms after release", 0.5), ("180 ms", 0))])])


def back_btn(b, f, cx, cy, bk=1.0):
    g = b.frame("back", cx - 24 * bk, cy - 24 * bk, 48 * bk, 48 * bk, "#00000000", parent=f, clip=False)
    op(b, g, bk)
    if bk > 0: icon(b, g, "back", 24 * bk, 24 * bk, 24 * bk, t["text"])


def fab_shape(b, f, x, y, w, h, fill, ms=None, amp=0.06):
    """The FAB face in the current icon shape (CSS corner-shape, same as app icons; Tang: Leaf), corner radius from the
    56 dp side. ms: press ripple — the edge is the sine wave r(θ)(1 + a·env·sin(6θ + φ)) around the centre, as Icon button."""
    nm = t.get("icon_shape", "Circle") if hasattr(t, "get") else "Circle"
    cs = [(R_ * min(w, h), K_) for R_, K_ in K.SHAPES.get(nm, K.SHAPES["Circle"])]
    pts = K.shape_poly(w, h, cs)
    if ms:
        ts = ms / 1000; env = math.exp(-ts / 0.11) * max(0.0, 1 - ts / 0.36); phi = 2 * math.pi * 3 * ts
        cx, cy = w / 2, h / 2
        def wv(p):
            dx, dy = p[0] - cx, p[1] - cy; th = math.atan2(dy, dx); k = 1 + amp * env * math.sin(6 * th + phi)
            return (cx + dx * k, cy + dy * k)
        pts = [wv(p) for p in pts]
    return b.path(f, [(x + p[0], y + p[1]) for p in pts], None, 0, fill=fill, closed=True)


def fab(b, f, x, y, kind, state="Default", dy=0, o=None, ms=None, amp=0.06):
    w = 56 if kind == "Standard" else 56 + 16 + len("New recording") * 7.2 - 16
    g = b.frame("fab", x, y + dy, w, 56, "#00000000", parent=f, clip=False)
    if o is not None: op(b, g, o)
    fab_shape(b, g, 0, 0, w, 56, t["accent"], ms=ms if ms is not None else (60 if state == "Pressed" else None), amp=amp)
    if kind == "Standard": icon(b, g, "plus", w / 2, 28, 24, t["bg"]); lab = None
    else:
        icon(b, g, "plus", 16 + 12, 28, 24, t["bg"])
        lab = T(b, g, "New recording", 48, label_y(28, 12), 12, t["bg"], name="Label")
    return w, lab


@board
def fab_board():
    def v(kind, state):
        def fn(b, f):
            w, lab = fab(b, f, 0, 0, kind, state); hits(b, f, [(0, 0, w, 56, 16)]); return lab
        return fn
    EW = 56 + len("New recording") * 7.2
    V = [("Kind=Standard, State=Default", v("Standard", "Default"), 56, 56), ("Kind=Standard, State=Pressed", v("Standard", "Pressed"), 56, 56),
         ("Kind=Extended, State=Default", v("Extended", "Default"), EW, 56)]
    def hide(k): return lambda b, f: (R(b, f, 16, 16, 208, 40, t["surface"], 12), R(b, f, 16, 64, 208, 40, t["surface"], 12), fab(b, f, 152, 112 - 16, "Standard", dy=16 * k, o=1 - k))
    return dict(name="FAB", status="Design only, not in app",
        purpose="Candidate for Add on the Feed and New recording in Recordings.",
        props=["Kind: Standard (56), Extended (glyph + label)", "Shape: the current icon shape (CSS corner-shape, same as app icons and folders; Tang: Leaf), corners sized from the 56 dp side", "State: Default, Pressed (sine ripple), Hidden on scroll"],
        tokens=["fill: accent", "ink: bg"],
        code="Not in app. 56, icon shape (tang_ui icon_shape corners, as app icons), glyph 24; extended: height 56, side padding 16. Ripple: tang_ui::menu::ripple_radius applied to the shape outline.",
        motion_doc=["Press: the shape's edge is a travelling sine wave for 360 ms, r(θ)(1 + 0.06·env·sin(6θ + φ)), φ = 3 turns/s, env = e^(−t/110 ms)(1 − t/360 ms); back to the plain shape by 360 ms (as Icon button)", "Hide on scroll: slides down 16 and fades, LIFT spring", "Reduce motion: no ripple"],
        notes=["[Guessing] A FAB may clash with the dock grid in the Grid like Pixel model (dock on every page). Raise with Design before building."],
        variants=V, label_prop="Label",
        captions={V[0][0]: "Add.", V[1][0]: "Sine ripple on the shape's edge (60 ms shown).", V[2][0]: "Glyph + literal label.", "Hidden on scroll": "Slid 16 down, faded out."},
        extras=[("Hidden on scroll", hide(0.8), 240, 176)],
        themes=[V[0][0], V[2][0]],
        motion=[("Press · sine ripple on the icon shape, 360 ms (wave exaggerated here)", [(f"{ms} ms", (lambda ms: lambda b, f: fab(b, f, 32, 20, "Standard", ms=ms or None, amp=0.16))(ms), 120, 96) for ms in (0, 60, 160, 360)]),
                ("Press · extended", [(f"{ms} ms", (lambda ms: lambda b, f: fab(b, f, 16, 20, "Extended", ms=ms or None, amp=0.16))(ms), 200, 96) for ms in (0, 60, 160, 360)]),
                ("Hide on scroll down · LIFT spring", [("0 ms", hide(0), 240, 176), ("~120 ms", hide(0.5), 240, 176), ("~250 ms", hide(1), 240, 176)]),
                ("Show on scroll up · LIFT spring", [("0 ms", hide(1), 240, 176), ("~120 ms", hide(0.5), 240, 176), ("~250 ms", hide(0), 240, 176)])])


def split_btn(b, f, x, y, style, state="Default", rot=0.0):
    """Split button: main action + menu chevron, 2 gap; outer radius 24, inner 4."""
    mw, cw = 120, 48
    filled_ = style == "Filled"
    fill = t["text"] if filled_ else "none"
    ink = t["bg"] if filled_ else t["text"]
    st = dict(stroke=t["dim"], sw=2) if not filled_ else {}
    R(b, f, x, y, mw, 48, fill, (24, 4, 4, 24), **st)
    R(b, f, x + mw + 2, y, cw, 48, t["accent"] if state == "Menu open" and filled_ else fill, (4, 24, 24, 4), **st)
    if state == "Pressed main": pressed_veil(b, f, x, y, mw, 48, (24, 4, 4, 24))
    if state == "Pressed menu": pressed_veil(b, f, x + mw + 2, y, cw, 48, (4, 24, 24, 4))
    lab = T(b, f, "Save", x, label_y(y + 24, 12), 12, ink, w=mw, align="center", name="Label")
    icon(b, f, "up" if (rot > 0.5 or state == "Menu open") else "down", x + mw + 2 + cw / 2, y + 24, 20, t["bg"] if (filled_) else ink)
    return lab


@board
def split_button():
    def v(style, state):
        def fn(b, f):
            lab = split_btn(b, f, 0, 0, style, state); hits(b, f, [(0, 0, 120, 48, 24), (122, 0, 48, 48, 24)]); return lab
        return fn
    V = [(f"Style={s}, State={st}", v(s, st), 170, 48) for s in ("Filled",) for st in ("Default", "Pressed main", "Pressed menu", "Menu open")] + \
        [("Style=Outlined, State=Default", v("Outlined", "Default"), 170, 48)]
    def opening(k):
        def fn(b, f):
            split_btn(b, f, 16, 16, "Filled", "Menu open" if k >= 1 else "Default", rot=k)
            if k:   # popup card: surface, radius 20, padding 8, 48-high rows; grows (scale 0.9 -> 1 from the top right) and fades in
                sc = 0.9 + 0.1 * k; w_, h_ = 170 * sc, 112 * sc
                g = b.frame("menu", 16 + 170 - w_, 72, w_, h_, "#00000000", parent=f, clip=False); op(b, g, k)
                R(b, g, 0, 0, w_, h_, t["surface"], 20 * sc)
                for i, row in enumerate(("Save as copy", "Save and close")):
                    T(b, g, row, 20 * sc, (8 + 48 * i) * sc + label_y(24 * sc, 12), 12, t["text"])
        return fn
    return dict(name="Split button", status="Design only, not in app",
        purpose="A main action with a menu of related actions (Save · Save as copy, Save and close). Both halves are separate 48 dp targets.",
        props=["Style: Filled, Outlined", "State: Default, Pressed main, Pressed menu, Menu open", "Label: text property (main action)"],
        tokens=["filled: text fill, bg ink; open: accent menu half", "outlined: text_dim 2 dp border, text ink", "pressed: 8 % black veil on the pressed half"],
        code="Not in app. Main 120 × 48, menu half 48 × 48, 2 gap, outer radius 24, inner radius 4. Menu is the popup card: surface, radius 20, padding 8, literal 48-high rows.",
        motion_doc=["The arrow flips and the menu grows down from the button, 120 ms; closing reverses (never a cut)"],
        variants=V, label_prop="Label",
        captions={V[0][0]: "Two targets, 2 dp gap.", V[1][0]: "Only the main half darkens.", V[2][0]: "Only the menu half darkens.",
                  V[3][0]: "Menu half accent, chevron up.", V[4][0]: "Secondary weight."},
        themes=[V[0][0], V[3][0], V[4][0]],
        motion=[("Menu opens · 120 ms", [("0 ms", opening(0), 210, 200), ("60 ms", opening(0.5), 210, 200), ("120 ms", opening(1), 210, 200)]),
                ("Menu closes · 120 ms, reverses", [("0 ms", opening(1), 210, 200), ("60 ms", opening(0.5), 210, 200), ("120 ms · gone", opening(0), 210, 200)])])


# =====================================================================================
# B. Selection controls
# =====================================================================================
def below48(b, f, x, y, txt="Below 48 dp"):
    w = len(txt) * 6.6 + 16
    R(b, f, x, y, w, 18, STATUS_COL["Design only, not in app"], 9, name="Below 48 dp flag")
    T(b, f, txt, x, y + 3, 10, "#FFFFFF", w=w, align="center")


def switch(b, f, x, y, p=0.0, stretch=None, pressed=False, focused=False, knob_p=None, ripple=None, o=None):
    """36x20 fully rounded track, 16 knob inset 2, travel 16. p = on-ness (colours); knob_p = knob position."""
    g = b.frame("switch", x, y, 36, 20, "#00000000", parent=f, clip=False)
    if o is not None: op(b, g, o)
    if focused: R(b, g, -4, -4, 44, 28, "none", 14, stroke=t["accent"], sw=2, name="focus ring")
    R(b, g, 0, 0, 36, 20, t["muted"], 10, name="track off")
    if p > 0:
        ink = R(b, g, 0, 0, 20 + 16 * p, 20, t["accent"], 10, name="accent ink")
        op(b, ink, min(1, p / 0.15))
    kp = p if knob_p is None else knob_p
    st = (1 + 0.4 * math.sin(math.pi * kp)) if stretch is None else stretch
    if pressed: st = max(st, 1.4)
    kw = 16 * st; kx = 2 + 16 * kp + 8 - kw / 2
    kx = max(0, min(36 - kw, kx))           # stretch stays inside the track; drag may rubber-band 2 dp past the inset
    if ripple is not None:   # ms: the knob's outline waves (sine ripple, 360 ms), both directions
        kc = t["surface"] if p >= 0.5 else t["dim"]
        b.path(g, wave_pts(ell_pts(kx + kw / 2, 10, kw / 2, 8), kx + kw / 2, 10, ripple, 0.16), None, 0, fill=kc, closed=True)
        return g
    R(b, g, kx, 2, kw, 16, t["dim"], 8, name="knob off")
    if p > 0: op(b, R(b, g, kx, 2, kw, 16, t["surface"], 8, name="knob on"), p)
    return g


def toggle_row(b, f, y, label, p=0.0, **kw):
    lab = T(b, f, label, 20, label_y(y + 24, 12), 12, t["text"], name="Label")
    switch(b, f, FW - 20 - 36, y + 14, p, **kw)
    return lab


@board
def toggle_board():
    def v(state, kind="Animated"):
        def fn(b, f):
            kw = dict(Off=dict(p=0), On=dict(p=1), Pressed=dict(p=0, pressed=True), Focused=dict(p=1, focused=True),
                      Disabled=dict(p=1, o=0.38), Pending=dict(p=0.7, stretch=1.0))[state]
            lab = toggle_row(b, f, 0, "Show notification dots" if kind == "Animated" else "Location (read-only)", **kw)
            hits(b, f, [(0, 0, FW, 48, 0)]); return lab
        return fn
    V = [(f"Kind=Animated, State={s}", v(s), FW, 48) for s in ("Off", "On", "Pressed", "Focused", "Disabled", "Pending")] + \
        [("Kind=Static, State=On", v("On", "Static"), FW, 48)]
    def flip(p): return lambda b, f: toggle_row(b, f, 16, "Show notification dots", p)
    def rip(ms): return lambda b, f: toggle_row(b, f, 16, "Show notification dots", min(1, ms / 240), knob_p=min(1, ms / 240), stretch=1.0, ripple=ms)
    def kn(pos, p=None, st=1.0): return lambda b, f: toggle_row(b, f, 16, "Show notification dots", pos if p is None else p, knob_p=pos, stretch=st)
    def shake(dx, o=0.38): return lambda b, f: switch(b, f, FW - 56 + dx, 30, 1, o=o) and T(b, f, "Show notification dots", 20, 32, 12, t["text"])   # shake shown at ±6 (0.5 of the 12 dp command-bar travel)
    return dict(name="Toggle switch", status="In app, design differs",
        purpose="On/off for a setting, the trailing control of a settings or permissions row. The whole row is the hit.",
        props=["Kind: Animated (toggle_ex), Static (read-only Row::toggle, permissions tab)", "State: Off, On, Pressed, Focused, Disabled, Pending", "Label: text property (literal setting name)"],
        tokens=["on: track accent, knob surface (right)", "off: track muted, knob text_dim (left)", "focus ring: accent", "disabled: 38 %"],
        code="ui/menu.rs:66-69 SWITCH_W 36, SWITCH_H 20, KNOB 16 (inset 2, travel 16, fully rounded) · menu.rs:496 switch, :1042 toggle_ex. Was drawn radius 10 track + 7 knob in build.py toggle() L565: redrawn from code here.",
        motion_doc=["Flip: LIFT spring; knob stretches ×(1 + 0.4 sin πp); accent ink grows from the left, alpha p/0.15", "Switch ripple: from the tap, the knob's outline waves like an Icon button press, r(θ)(1 + 0.06·env·sin(6θ + φ)), 360 ms, on and off alike",
                    "Pending: after 150 ms the knob parks at p = 0.7 and breathes (1.2 s)", "Refused: knob returns from 0.7, then head-shakes", "Drag: rubber-band 2 dp past the ends; release at p ≥ 0.5 = on", "Disabled tap: head-shake at 0.5 amplitude",
                    "Flip lands round with a small overshoot (500/18/1); off mirrors on: ink drains back the way it came, knob waves the same",
                    "Pending only after 150 ms with no answer (quick prefs never show it); confirmed → finishes the flip; refused reuses the drop-refused head shake",
                    "Reduce motion: state changes only, no wave"],
        notes=["Flips on tap; Pending while the system confirms; Disabled when the setting is managed elsewhere (a permission not granted).",
               "Used in the long-press menu (Permissions tab, Static) and in Settings rows (Animated).",
               "Spec P (design, not in code): a sticker, the track over a 2 dp hard text shadow; finger down presses it 2 dp onto the shadow (600/22/1); drag rubber-bands 4 dp. Code draws the flat track and 2 dp rubber-band.",
               "Moved from the Components page (was Toggle, Value On/Off × State). Flip/wait strips merged from the Search & popup togglemotion section."],
        variants=V, label_prop="Label",
        captions={V[0][0]: "muted track, text_dim knob on the left.", V[1][0]: "accent track, surface knob on the right.", V[2][0]: "Knob stretches while held.",
                  V[3][0]: "2 dp accent ring.", V[4][0]: "38 %; a tap head-shakes at half amplitude.", V[5][0]: "After 150 ms: knob parks at p = 0.7 and breathes.",
                  V[6][0]: "Permissions tab: read-only, the row opens system settings.", "Flipping · mid-flip": "p = 0.5: knob stretched ×1.4 mid-travel.", "Knob wave · 60 ms": "The knob's outline waves from the tap (360 ms).", "Dragging · 2 dp past the end": "Rubber-bands 2 dp past the end.", "Refused · back from 0.7": "Knob returns from 0.7, then shakes."},
        extras=[("Flipping · mid-flip", lambda b, f: toggle_row(b, f, 0, "Show notification dots", 0.5), FW, 48),
                ("Knob wave · 60 ms", lambda b, f: toggle_row(b, f, 0, "Show notification dots", 0.6, ripple=60), FW, 48),
                ("Dragging · 2 dp past the end", lambda b, f: toggle_row(b, f, 0, "Show notification dots", 1, knob_p=1.12, stretch=1.0), FW, 48),
                ("Refused · back from 0.7", lambda b, f: (toggle_row(b, f, 0, "Show notification dots", 0.35, knob_p=0.35, stretch=1.1)), FW, 48)],
        inst_labels={V[6][0]: "Location (read-only)"},
        themes=[V[0][0], V[1][0], V[4][0], V[5][0]],
        motion=[("Flip · LIFT spring (knob stretch), ~240 ms", [("0 ms · p = 0", flip(0), FW, 80), ("~90 ms · p = 0.5 · ×1.4", flip(0.5), FW, 80), ("~240 ms · p = 1", flip(1), FW, 80)]),
                ("Knob wave on switch · 360 ms, both ways (exaggerated)", [("0 ms", rip(0), FW, 80), ("60 ms", rip(60), FW, 80), ("160 ms", rip(160), FW, 80), ("360 ms", rip(359), FW, 80)]),
                ("Pending → refused", [("150 ms · parks at 0.7", kn(0.7, 0.7), FW, 80), ("0.6 s · breathe", kn(0.7, 0.7, 1.08), FW, 80), ("refused · returns", kn(0.2, 0.2), FW, 80), ("shake", kn(0.06, 0.0), FW, 80), ("off", kn(0, 0.0), FW, 80)]),
                ("Drag · rubber-band, release at p ≥ 0.5 = on", [("finger at 0.3", kn(0.3, 0.3, 1.0), FW, 80), ("finger at 0.6", kn(0.6, 0.6, 1.0), FW, 80), ("past the end · +2 dp", kn(1.12, 1, 1.0), FW, 80), ("released · settles on", kn(1, 1, 1.0), FW, 80)]),
                ("Flip off · ink drains (knob waves as above), ~240 ms", [("0 ms · p = 1", flip(1), FW, 80), ("~90 ms · p = 0.5 · ×1.4", flip(0.5), FW, 80), ("~180 ms · p = 0.15", flip(0.15), FW, 80), ("~240 ms · p = 0", flip(0), FW, 80)]),
                ("Pending → confirmed", [("tap · p = 0", kn(0, 0.0), FW, 80), ("150 ms · parks at 0.7", kn(0.7, 0.7), FW, 80), ("breathes ±1 dp", kn(0.7, 0.7, 1.08), FW, 80), ("confirmed · finishes", kn(1, 1), FW, 80)]),
                ("Disabled tap · head-shake, 0.5 amplitude", [("0 ms", shake(0), FW, 80), ("~190 ms · −6", shake(-6), FW, 80), ("~380 ms · +6", shake(6), FW, 80), ("~570 ms", shake(0), FW, 80)])])


def checkbox(b, f, x, y, kind="List", lv=0.0, pressed=False, wave=None):
    s = 22 if kind == "List" else 20
    sw = 2 if kind == "List" else 1.5
    cx, cy = x + s / 2, y + s / 2
    if wave is not None:   # ms: the box's outline waves (sine ripple, 360 ms, exaggerated)
        ring = t["accent"] if lv >= 0.5 else t["text"]
        b.path(f, wave_pts(rrect_pts(x, y, s, s, 6), cx, cy, wave, 0.16), None, 0, fill=ring, closed=True)
        b.path(f, wave_pts(rrect_pts(x + sw, y + sw, s - 2 * sw, s - 2 * sw, 6 - sw), cx, cy, wave, 0.16), None, 0, fill=t["accent"] if lv > 0 else t["bg"], closed=True)
    else:
        R(b, f, x, y, s, s, "none", 6, stroke=t["text"], sw=sw, name="box")
        if lv > 0: op(b, R(b, f, x, y, s, s, t["accent"], 6, name="checked fill"), min(1, lv * 2))
    if lv > 0:
        # The check strokes in: short arm, then long arm, to length lv of the whole.
        P = [(x + 0.27 * s, y + 0.52 * s), (x + 0.44 * s, y + 0.69 * s), (x + 0.75 * s, y + 0.34 * s)]
        L = [math.dist(P[0], P[1]), math.dist(P[1], P[2])]; left = lv * sum(L); pts = [P[0]]
        for i in range(2):
            if left <= 0: break
            fr = min(1, left / L[i]); pts.append((P[i][0] + (P[i + 1][0] - P[i][0]) * fr, P[i][1] + (P[i + 1][1] - P[i][1]) * fr)); left -= L[i]
        if len(pts) > 1: b.path(f, pts, t["bg"], 2 * s / 22, closed=False)


def check_row(b, f, y, label, kind="List", lv=0.0, pressed=False, w=FW, wave=None):
    H_ = 52 if kind == "List" else 48
    if pressed: R(b, f, 0, y, w, H_, t["muted"], 0, name="row pressed")
    s = 22 if kind == "List" else 20
    checkbox(b, f, 20, y + (H_ - s) / 2, kind, lv, wave=wave)
    return T(b, f, label, 20 + s + 12, label_y(y + H_ / 2, 12), 12, t["text"], name="Label")


@board
def checkbox_board():
    def v(kind, st):
        H_ = 52 if kind == "List" else 48
        def fn(b, f):
            lab = check_row(b, f, 0, "The Verge" if kind == "List" else "Call · 12:40", kind, {"Unchecked": 0, "Checked": 1, "Pressed": 0}[st], st == "Pressed")
            hits(b, f, [(0, 0, FW, H_, 0)]); return lab
        return fn
    V = [(f"Kind={k}, State={s}", v(k, s), FW, 52 if k == "List" else 48) for k in ("List", "Multi-select") for s in ("Unchecked", "Checked", "Pressed")]
    def anim(lv, ms=None): return lambda b, f: check_row(b, f, 14, "The Verge", "List", lv, wave=ms)
    return dict(name="Checkbox", status="In app",
        purpose="Pick any number of items: feed source lists and Recordings multi-select.",
        props=["Kind: List (feed, 22 box), Multi-select (Recordings, 20 box)", "State: Unchecked, Checked, Pressed", "Label: text property"],
        tokens=["border: text", "checked: accent fill, check in bg", "pressed row: muted"],
        code="tang_ui::marker(MarkerKind::Check) · feed_view.rs sheet_row (box 22, radius 6, border 2, check stroke 2, row min 52, padding 20, gap 12). Multi-select 20 box: design.",
        motion_doc=["Level animation tog(): the box fills in and the check strokes itself in (short arm, then long arm); unchecking draws it back out",
                    "Press: the box's outline waves like an Icon button, r(θ)(1 + 0.06·env·sin(6θ + φ)), 360 ms (tang_ui::marker)", "Reduce motion: level only, no wave"],
        variants=V, label_prop="Label",
        captions={V[0][0]: "Empty box, 2 dp text border.", V[1][0]: "accent fill, bg check.", V[2][0]: "Row fills muted while held.",
                  V[3][0]: "20 box, 1.5 dp border.", V[4][0]: "Selected in multi-select.", V[5][0]: "Row fills muted.", "Animating · level 0.5": "Fill half in; check drawn halfway."},
        extras=[("Animating · level 0.5", lambda b, f: check_row(b, f, 0, "The Verge", "List", 0.5), FW, 52)],
        themes=[V[0][0], V[1][0], V[2][0], V[4][0]],
        motion=[("Check · box waves, check strokes in (wave exaggerated)", [("0 ms", anim(0, 0), FW, 80), ("60 ms · short arm", anim(0.3, 60), FW, 80), ("160 ms · long arm", anim(0.8, 160), FW, 80), ("360 ms", anim(1), FW, 80)]),
                ("Uncheck · box waves, check draws back out", [("0 ms", anim(1, 0), FW, 80), ("60 ms", anim(0.6, 60), FW, 80), ("160 ms", anim(0.15, 160), FW, 80), ("360 ms", anim(0), FW, 80)]),
                ("Pressed row · muted in 60 ms, out 120 ms", [(l_, (lambda pr_: lambda b, f: check_row(b, f, 14, "The Verge", "List", 0, pr_))(pr_), FW, 80) for l_, pr_ in (("0 ms", False), ("60 ms · held", True), ("120 ms after release", False))])])


def radio(b, f, cx, cy, lv=0.0, wave=None):
    if wave is not None:   # ms: the ring waves (sine ripple, 360 ms, exaggerated)
        b.path(f, wave_pts(ell_pts(cx, cy, 11, 11), cx, cy, wave, 0.16), None, 0, fill=t["accent"] if lv >= 0.5 else t["text"], closed=True)
        b.path(f, wave_pts(ell_pts(cx, cy, 9, 9), cx, cy, wave, 0.16), None, 0, fill=t["bg"], closed=True)
        if lv > 0: b.ell(f, cx, cy, 5 * lv, t["accent"])
        return
    b.ell(f, cx, cy, 11, "none", stroke=t["text"], sw=2)
    if lv > 0:
        op(b, b.ell(f, cx, cy, 11, "none", stroke=t["accent"], sw=2), lv)
        b.ell(f, cx, cy, 5 * lv, t["accent"])


def radio_row(b, f, y, label, lv=0.0, bgc=None, w=FW, wave=None):
    if bgc: R(b, f, 0, y, w, 52, bgc, 0, name="row fill")
    radio(b, f, 31, y + 26, lv, wave)
    return T(b, f, label, 54, label_y(y + 26, 12), 12, t["text"], name="Label")


@board
def radio_board():
    def v(st):
        def fn(b, f):
            lab = radio_row(b, f, 0, "Every 6 hours", 1 if st in ("Selected", "Current") else 0, t["muted"] if st in ("Pressed", "Current") else None)
            hits(b, f, [(0, 0, FW, 52, 0)]); return lab
        return fn
    V = [(f"State={s}", v(s), FW, 52) for s in ("Unselected", "Selected", "Pressed", "Current")]
    def swap(p):
        def fn(b, f):
            radio_row(b, f, 8, "Every 6 hours", 1 - p); radio_row(b, f, 60, "Every 12 hours", p, wave=p * 360 if p < 1 else None)
        return fn
    return dict(name="Radio row", status="In app",
        purpose="Pick exactly one option in a list (refresh interval, reading palette, sources).",
        props=["State: Unselected, Selected, Pressed, Current", "Label: text property"],
        tokens=["ring: text (accent when selected)", "dot: accent", "pressed / current row: muted"],
        code="tang_ui::marker(MarkerKind::Radio) · feed_view.rs sheet_row, row_marker(). Ring 22, border 2, dot 10 scaled by the level, row min 52, padding 20, gap 12.",
        motion_doc=["Old dot shrinks while the new dot grows, overlapping (level animation)",
                    "Press: the tapped ring waves like an Icon button, r(θ)(1 + 0.06·env·sin(6θ + φ)), 360 ms (tang_ui::marker)", "Reduce motion: level only, no wave"],
        variants=V, label_prop="Label",
        captions={V[0][0]: "Ring in text.", V[1][0]: "Ring and 10 dot in accent.", V[2][0]: "Row fills muted while held.", V[3][0]: "The current choice keeps a muted row.", "Dot growing · level 0.5": "Dot at half size; the old one shrinks in step."},
        extras=[("Dot growing · level 0.5", lambda b, f: radio_row(b, f, 0, "Every 12 hours", 0.5), FW, 52)],
        themes=[V[0][0], V[1][0], V[2][0], V[3][0]],
        motion=[("Selection moves · dots overlap, tapped ring waves (exaggerated)", [("0 ms", swap(0), FW, 120), ("~60 ms", swap(0.25), FW, 120), ("~160 ms", swap(0.5), FW, 120), ("360 ms", swap(1), FW, 120)])])


def seg_outlined(b, f, x, y, sel=1, p=1.0, prev=None):
    """Dock rows 1/2/3: 3 segments 48x48 in a radius-12 container, 2 dp text border; ends radius 10."""
    R(b, f, x, y, 144 + 4, 52, "none", 12, stroke=t["text"], sw=2, name="container")
    for i in range(3):
        sx = x + 2 + 48 * i
        rr = (10, 0, 0, 10) if i == 0 else ((0, 10, 10, 0) if i == 2 else 0)
        a = (p if i == sel else (1 - p if i == prev else 0))
        if a > 0: op(b, R(b, f, sx, y + 2, 48, 48, t["accent"], rr, name="selected fill"), a)
        ink = t["bg"] if a >= 0.5 else t["text"]
        T(b, f, str(i + 1), sx, label_y(y + 26, 16), 16, ink, font=K.SUBF, w=48, align="center")


def seg_pill(b, f, x, y, w, sel=0, p=None, frm=None, glyphs=("bolt", "shield"), pressed=None, focused=False, disabled=False):
    """Icon tab pill (popup tab band): muted 24 track, 2 inset, 20 pill in text, glyph 18 in bg."""
    g = b.frame("tab band", x, y, w, 24, "#00000000", parent=f, clip=False)
    if disabled: op(b, g, 0.38)
    R(b, g, 0, 0, w, 24, t["muted"], 12, name="track")
    n = len(glyphs); segw = (w - 4) / n
    if p is None: pos, wf = sel, 1.0
    else:
        pos = frm + (sel - frm) * p; wf = 1 + 0.4 * math.sin(math.pi * p)
    R(b, g, 2 + pos * segw + segw * (1 - wf) / 2, 2, segw * wf, 20, t["text"], 10, name="selected pill")
    px0 = 2 + pos * segw + segw * (1 - wf) / 2
    for i, gl in enumerate(glyphs):
        cx = 2 + segw * i + segw / 2
        on = px0 <= cx <= px0 + segw * wf          # glyph ink follows the pill: bg wherever the pill covers it
        col = t["bg"] if on else t["text"]
        gg = b.frame(f"tab {i}", cx - 9, 3, 18, 18, "#00000000", parent=g, clip=False)
        if pressed == i: op(b, gg, 0.7)
        if gl == "bolt": K.glyph_bolt(b, gg, 0, 0, col, k=0.75)
        elif gl == "shield": K.glyph_shield(b, gg, 0, 0, col, k=0.75)
        else: T(b, gg, gl, -segw / 2 + 9, 2, 10, col, w=segw, align="center")
    if focused: R(b, g, -4, -4, w + 8, 32, "none", 16, stroke=t["accent"], sw=2, name="focus ring")
    return g


def segmented_board():
    def v(kind, sel):
        def fn(b, f):
            if kind == "Outlined number":
                T(b, f, "Dock rows", 20, label_y(32, 12), 12, t["text"])
                seg_outlined(b, f, FW - 20 - 148, 6, sel)
                hits(b, f, [(FW - 18 - 148 + 48 * i, 8, 48, 48, 0) for i in range(3)])
            else:
                seg_pill(b, f, 0, 12, 224, sel)
                hits(b, f, [(2, 0, 110, 48, 0), (112, 0, 110, 48, 0)])
        return fn
    V = [(f"Kind=Outlined number, Selected={i + 1}", v("Outlined number", i), FW, 64) for i in range(3)] + \
        [(f"Kind=Icon tab pill, Selected={n}", v("Icon tab pill", i), 224, 48) for i, n in enumerate(("Actions", "Permissions"))]
    def cross(p): return lambda b, f: seg_outlined(b, f, 24, 22, 2, p, prev=1)
    def slide(p): return lambda b, f: seg_pill(b, f, 16, 28, 224, 1, p, 0)
    return dict(name="Segmented control", status="In app, design differs",
        purpose="Pick one of a few values in place: Dock rows 1 / 2 / 3, and the icon tab pill of the long-press card.",
        props=["Kind: Outlined number (Dock rows), Icon tab pill (popup tabs)", "Selected: 1, 2, 3 / Actions, Permissions"],
        tokens=["outlined: 2 dp text border, selected fill accent, label bg (text when unselected)", "pill: track muted, selected pill text, glyph bg"],
        code="ui.rs ~L7050 dock rows: segments 48×48, container radius 12, 2 dp text border, end segments radius 10, row min 64 · ui.rs ~L10045 menu_tabs: TABS_H 24, TAB_INSET 2, hit 48. Replaces the Material drawing (48 tall, radius 24, check mark) in build.py st_segmented L4626.",
        motion_doc=["Outlined: accent fill crossfades in, the label flips to bg at the halfway point", "Pill: slides on the LIFT spring, stretching ×(1 + 0.4 sin πp)"],
        variants=V,
        captions={V[0][0]: "Segment 1 filled accent; 2 and 3 unselected (no fill, text label).", V[1][0]: "Segment 2.", V[2][0]: "Segment 3; ends keep radius 10.", V[3][0]: "Bolt selected: text pill, bg glyph.", V[4][0]: "Shield selected.",
                  "Pill sliding · ×1.4": "Pill stretched mid-travel; glyphs under it take bg."},
        extras=[("Pill sliding · ×1.4", slide(0.5), 256, 56)],
        themes=[V[1][0], V[3][0], V[4][0]],
        motion=[("Outlined · 2 → 3 crossfade 120 ms, label flips at 60 ms", [("0 ms", cross(0), 196, 96), ("60 ms", cross(0.5), 196, 96), ("120 ms", cross(1), 196, 96)]),
                ("Pill · LIFT spring, ×1.4 mid-travel", [("0 ms", slide(0), 256, 80), ("~120 ms · ×1.4", slide(0.5), 256, 80), ("~240 ms", slide(1), 256, 80)])])


def stepper(b, f, x, y, val="3", pressed=None, at=None, roll=None, shake=0):
    for i, gl in enumerate(("−", "+")):
        bx = x + (0 if i == 0 else 112) + (shake if at == ("min" if i == 0 else "max") else 0)
        g = b.frame("minus" if i == 0 else "plus", bx, y, 48, 48, "#00000000", parent=f, clip=False)
        if at == ("min" if i == 0 else "max"): op(b, g, 0.38)
        R(b, g, 0, 0, 48, 48, t["muted"], 24)
        if pressed == i: pressed_veil(b, g, 0, 0, 48, 48, 24)
        T(b, g, gl, 0, label_y(24, 24), 24, t["text"], w=48, align="center")
    if roll:
        a, c_, p = roll
        g = b.frame("value roll", x + 56, y, 48, 48, "#00000000", parent=f, clip=True)
        op(b, T(b, g, a, 0, label_y(24, 24) - 24 * p, 24, t["accent"], font=K.SUBF, w=48, align="center"), 1 - p)
        op(b, T(b, g, c_, 0, label_y(24, 24) + 24 * (1 - p), 24, t["accent"], font=K.SUBF, w=48, align="center"), p)
    else: T(b, f, val, x + 56, label_y(y + 24, 24), 24, t["accent"], font=K.SUBF, w=48, align="center", name="Value")


@board
def stepper_board():
    def v(st):
        def fn(b, f):
            stepper(b, f, 0, 0, {"At min": "1", "At max": "12"}.get(st, "3"), 1 if st == "Pressed" else None, {"At min": "min", "At max": "max"}.get(st))
            hits(b, f, [(0, 0, 48, 48, 24), (112, 0, 48, 48, 24)])
        return fn
    V = [(f"State={s}", v(s), 160, 48) for s in ("Default", "Pressed", "At min", "At max")]
    def roll(p): return lambda b, f: stepper(b, f, 20, 20, roll=("3", "4", p), pressed=1 if p < 1 else None)
    def sh(dx): return lambda b, f: stepper(b, f, 20, 20, "1", at="min", shake=dx)
    return dict(name="Stepper", status="Design only, not in app",
        purpose="Nudge a small number by one: candidate for refresh hours or Dock rows.",
        props=["State: Default, Pressed, At min, At max", "Value: text (Type::H4)"],
        tokens=["buttons: muted fill, text glyph (tonal)", "value: accent, Type::H4", "pressed: muted + 8 % black", "at a limit: that button 38 %"],
        code="Not in app. Two 48×48 tonal buttons (radius 24) around a value with min width 48; height 48.",
        motion_doc=["Value rolls (P5) up on +, down on −; ClockTick haptic per step", "Tap on a disabled end: head-shake"],
        variants=V,
        captions={V[0][0]: "− value +, 8 gaps.", V[1][0]: "+ darkens 8 % while held.", V[2][0]: "− at 38 %; taps shake.", V[3][0]: "+ at 38 %.",
                  "Value rolling": "3 rolls up to 4 (P5).", "Disabled-tap shake": "Whole control shifts −8 and back."},
        extras=[("Value rolling", lambda b, f: stepper(b, f, 0, 0, roll=("3", "4", 0.5), pressed=1), 160, 48), ("Disabled-tap shake", lambda b, f: stepper(b, f, 8, 0, "1", at="min", shake=-8), 176, 48)],
        themes=[V[0][0], V[1][0], V[2][0], V[3][0]],
        motion=[("+ tap · value roll P5 · ClockTick", [("0 ms", roll(0), 200, 88), ("~100 ms", roll(0.5), 200, 88), ("~250 ms", roll(1), 200, 88)]),
                ("Disabled tap · head-shake ±8", [("0 ms", sh(0), 200, 88), ("~190 ms · −8", sh(-8), 200, 88), ("~380 ms · +8", sh(8), 200, 88), ("~570 ms", sh(0), 200, 88)])])


SL_KIND = {"Columns": ("Columns", ["3", "4", "5", "6", "(Fit)"], 2), "Dock icons": ("Dock icons", ["3", "4", "5", "6"], 1), "Read rate": ("Read rate", ["0.1×", "1×", "2×", "3×", "4×"], 1)}


def slider(b, f, y, kind="Columns", pos=None, readout=None, flash=False, dragging=False, w=FW, roll=None):
    title, stops, sel = SL_KIND[kind]
    pos = sel if pos is None else pos
    if flash: op(b, R(b, f, 0, y, w, 64, t["accent"], 0, name="search flash"), 0.28)
    T(b, f, title, 16, y + 6, 12, t["text"])
    rd = readout or stops[min(len(stops) - 1, round(pos))]
    if roll:
        a, c_, p = roll
        g = b.frame("readout roll", w - 16 - 60, y - 8, 60, 40, "#00000000", parent=f, clip=True)
        op(b, T(b, g, a, 0, 14 - 18 * p, 12, t["accent"], w=60, align="right"), max(0.35, 1 - p) if p < 1 else 0)
        op(b, T(b, g, c_, 0, 14 + 18 * (1 - p), 12, t["accent"], w=60, align="right"), max(0.35, p) if p > 0 else 0)
    else: T(b, f, rd, w - 16 - 60, y + 6, 12, t["accent"], w=60, align="right", name="Readout")
    hy = y + 28; x0, x1 = 16 + 8, w - 16 - 8
    tw = x1 - x0 - 20; tx = x0 + 10
    n = len(stops) - 1
    R(b, f, tx, hy + 22, tw, 4, t["dim"], 2, opacity=0x60 / 255, name="track")
    R(b, f, tx, hy + 22, tw * pos / n, 4, t["accent"], 2, name="fill")
    for i in range(len(stops)): R(b, f, tx + tw * i / n - 1, hy + 20, 2, 8, t["dim"], 1, opacity=0xA0 / 255, name="tick")
    cx = tx + tw * pos / n
    if dragging: op(b, b.ell(f, cx, hy + 24, 18, t["accent"]), 0.16)
    b.ell(f, cx, hy + 24, 10, t["accent"], stroke=t["text"], sw=2)
    return hy, x0, x1


@board
def slider_board():
    def v(kind, st):
        def fn(b, f):
            hy, x0, x1 = slider(b, f, 0, kind, flash=st == "Search flash", dragging=st == "Dragging", pos=(SL_KIND[kind][2] + 0.6 if st == "Dragging" else None))
            hits(b, f, [(x0, hy, x1 - x0, 48, 0)])
        return fn
    V = [(f"Kind={k}, State=Rest", v(k, "Rest"), FW, 80) for k in SL_KIND] + [(f"Kind=Columns, State={s}", v("Columns", s), FW, 80) for s in ("Dragging", "Search flash")]
    def snap(p): return lambda b, f: slider(b, f, 12, "Columns", pos=2 + 0.6 * (1 - p) if p < 1 else 3, dragging=p < 1)
    def ro(p): return lambda b, f: slider(b, f, 12, "Columns", pos=3, roll=("5", "6", p))
    def fl(o): return lambda b, f: (op(b, R(b, f, 0, 12, FW, 64, t["accent"], 0), 0.28 * o) if o else None, slider(b, f, 12, "Columns"))
    return dict(name="Slider", status="In app",
        purpose="Discrete value on a track with ticks: Columns, Dock icons, Read rate. Tap a stop or drag; the readout says the value.",
        props=["Kind: Columns (max reads (Fit)), Dock icons, Read rate (0.1×–4×, a tick every 1.0×)", "State: Rest, Dragging, Search flash"],
        tokens=["title: text; readout: accent", "track: text_dim at 0x60; fill accent", "ticks: text_dim at 0xA0", "thumb: accent with a 2 dp text border", "search flash: accent at 28 %"],
        code="ui.rs slider(). Row padding 16 h / 4 v; the 48-tall strip is the hit, with 8 side margins; track top 22, h 4, radius 2; ticks 2×8 at top 20; thumb 20 round, top 14.",
        motion_doc=["Thumb snaps to the nearest stop on release", "Readout rolls to the new value; ClockTick per step while dragging", "Search flash fades out"],
        variants=V,
        captions={V[0][0]: "Max stop reads (Fit).", V[1][0]: "Dock icons per row.", V[2][0]: "0.1×–4×, ticks every 1.0×.", V[3][0]: "Pending value; halo on the thumb.", V[4][0]: "Opened from settings search: accent 28 %.", "Tap-to-set": "Tap a stop: the thumb jumps there, readout reads (Fit).", "Released": "Value applied; thumb on the stop.", "Readout rolling": "5 rolls to 6 (P5)."},
        extras=[("Tap-to-set", lambda b, f: slider(b, f, 0, "Columns", pos=4), FW, 80),
                ("Released", lambda b, f: slider(b, f, 0, "Columns", pos=3), FW, 80), ("Readout rolling", lambda b, f: slider(b, f, 0, "Columns", pos=3, roll=("5", "6", 0.5)), FW, 80)],
        themes=[V[0][0], V[3][0], V[4][0]],
        motion=[("Release · thumb snaps to a stop, LIFT", [("0 ms · drag", snap(0), FW, 88), ("~60 ms", snap(0.5), FW, 88), ("~160 ms · snapped", snap(1), FW, 88)]),
                ("Readout roll · P5", [("0 ms", ro(0), FW, 88), ("~100 ms", ro(0.5), FW, 88), ("~250 ms", ro(1), FW, 88)]),
                ("Search flash fades · 600 ms", [("0 ms", fl(1), FW, 88), ("300 ms", fl(0.5), FW, 88), ("600 ms", fl(0), FW, 88)])])


def chip_w(label, mark=False): return 32 + len(label) * 7.2 + (18 if mark else 0)


def chipd(b, f, x, y, label, sel=False, pressed=False, disabled=False, mark=False, sc=1.0, o=None, dy=0):
    w = chip_w(label, mark) * sc; d = 2 if pressed else 0
    g = b.frame("chip", x, y + 8 + dy, w, 32, "#00000000", parent=f, clip=sc < 1)
    if disabled: op(b, g, 0.38)
    if o is not None: op(b, g, o)
    if sel:
        R(b, g, d, d, w, 32, t["text"], 16, shadow=(t["accent"], 2 - d, 2 - d), name="selected fill")
        ink = t["bg"]
    else:
        R(b, g, d, d, w, 32, t["muted"] if pressed else t["surface"], 16, stroke=t["text"], sw=1, name="chip body")
        ink = t["text"]
    lab = T(b, g, label, d + 16 * sc, d + 8, 12, ink, name="Label")
    if mark: T(b, g, "×", d + w - 26, d + 7, 12, ink)
    return w, lab


@board
def chips_board():
    def v(st, mark=False):
        def fn(b, f):
            w, lab = chipd(b, f, 0, 0, "Contacts", st == "Selected", st == "Pressed", st == "Disabled", mark)
            hits(b, f, [(0, 0, w, 48, 16)]); return lab
        return fn
    cw = chip_w("Contacts") + 4
    V = [(f"State={s}, Mark=None", v(s), cw, 48) for s in ("Unselected", "Selected", "Pressed", "Disabled")] + [("State=Selected, Mark=Trailing", v("Selected", True), chip_w("Contacts", True) + 4, 48)]
    LAB = ("All", "Contacts", "Unknown", "Long")
    def row(b, f, sel=1, slide=None, dx=0, y=16, extra=None):
        x = 16 + dx; boxes = []
        for i, l in enumerate(LAB):
            w = chip_w(l); boxes.append((x, w))
            chipd(b, f, x, y, l, sel == i and slide is None); x += w + 8
        if slide is not None:
            a, c_, p = slide
            (xa, wa), (xc, wc) = boxes[a], boxes[c_]
            st = 1 + 0.4 * math.sin(math.pi * p); fx = xa + (xc - xa) * p; fw_ = (wa + (wc - wa) * p) * st
            fx -= (fw_ - (wa + (wc - wa) * p)) / 2
            R(b, f, fx, y + 8, fw_, 32, t["text"], 16, shadow=(t["accent"], 2, 2), name="travelling fill")
            m = b.frame("labels in the fill", fx, y + 8, fw_, 32, "#00000000", parent=f, clip=True)   # labels under the fill read bg
            for (xb, wb), l in zip(boxes, LAB): T(b, m, l, xb - fx + 16, 8, 12, t["bg"])
    def add(k):
        def fn(b, f):
            x = 16
            for l in ("All", "Contacts"): w = chip_w(l); chipd(b, f, x, 16, l); x += w + 8
            if k > 0: chipd(b, f, x, 16, "Work", sc=k, o=k)
        return fn
    def pop(k): return lambda b, f: [chipd(b, f, 16 + sum(chip_w(l) + 8 for l in LAB[:i]), 16, LAB[i], dy=6 * max(0, min(1, 1 - (k * 3 - i))), o=max(0, min(1, k * 3 - i))) for i in range(4)]
    RWm = 16 + sum(chip_w(l) + 8 for l in LAB) + 8
    def vp(dx):
        def fn(b, f):
            g = b.frame("row viewport", 16, 0, RWm - 32, 80, "#00000000", parent=f, clip=True)
            R(b, f, 15, 8, 1, 64, t["dim"], 0, opacity=0.5, name="edge L"); R(b, f, RWm - 16, 8, 1, 64, t["dim"], 0, opacity=0.5, name="edge R")
            row(b, g, dx=dx - 16)
        return fn
    return dict(name="Filter chips", status="In app, design differs",
        purpose="Filter a list by one category (Recordings: All, Contacts, Unknown, Long). One chip is selected; the fill travels to the next.",
        props=["State: Unselected, Selected, Pressed, Disabled", "Mark: None, Trailing (optional mark after the label)", "Label: text property"],
        tokens=["unselected: surface body, 1 dp text outline (code; spec said bg)", "selected: text fill, bg label, 2 dp accent hard shadow", "pressed: moves 2 dp into its shadow, body muted", "disabled: 38 %"],
        code="chip_row.rs:337, metrics() L88: h 32 (2 rem), side padding 16, gap 8, margin 16, radius 16, 1 dp outline, 2 dp shadow, 2 dp press, rise 6, hit 48, Type::P. Was drawn 20 tall / radius 10 in build.py chip() L489: redrawn from code.",
        motion_doc=["Fill travels and stretches to the new chip (LIFT spring, ×(1 + 0.4 sin πp))", "Adding / removing: box grows / shrinks over 120 ms", "Pop-in: staggered rise of 6", "Overscroll at an end: the row shakes"],
        variants=V, label_prop="Label",
        captions={V[0][0]: "surface body, 1 dp text outline.", V[1][0]: "text fill, bg label, accent shadow.", V[2][0]: "Sinks 2 dp into its shadow.", V[3][0]: "38 %, not hit.", V[4][0]: "Trailing mark after the label.",
                  "Row: Contacts selected": "One selected chip in a row.", "Adding": "New chip half grown (120 ms).", "Removing": "Chip shrinking out (120 ms).",
                  "Pop-in": "Chips rise 6 in turn.", "Fill travelling": "Fill stretched between chips.", "Overscroll": "Row shakes at the end."},
        extras=[("Row: Contacts selected", lambda b, f: row(b, f, y=0), RWm, 48), ("Adding", add(0.5), 300, 48), ("Removing", add(0.3), 300, 48),
                ("Pop-in", pop(0.6), RWm, 56), ("Fill travelling", lambda b, f: row(b, f, y=0, slide=(1, 2, 0.5)), RWm, 48), ("Overscroll", vp(-6), RWm, 80)],
        themes=[V[0][0], V[1][0], V[2][0]],
        motion=[("Fill travels · LIFT spring", [("0 ms", lambda b, f: row(b, f, slide=(1, 2, 0)), RWm, 80), ("~120 ms · ×1.4", lambda b, f: row(b, f, slide=(1, 2, 0.5)), RWm, 80), ("~240 ms", lambda b, f: row(b, f, slide=(1, 2, 1)), RWm, 80)]),
                ("Adding · box grows 120 ms", [("0 ms", add(0), 300, 80), ("60 ms", add(0.5), 300, 80), ("120 ms", add(1), 300, 80)]),
                ("Removing · box shrinks 120 ms", [("0 ms", add(1), 300, 80), ("60 ms", add(0.5), 300, 80), ("120 ms · gone", add(0), 300, 80)]),
                ("Pop-in · staggered rise 6 (40 ms stagger)", [("0 ms", pop(0.15), RWm, 80), ("~100 ms", pop(0.6), RWm, 80), ("~240 ms", pop(1.4), RWm, 80)]),
                ("Overscroll · row shakes, clipped at the row edges", [(l_, vp(d_), RWm, 80) for l_, d_ in (("0 ms · 0", 0), ("~60 ms · −6", -6), ("~120 ms · +4", 4), ("~200 ms · 0", 0))])])


THEME_DOTS = ("accent", "accent2", "muted", "hl")


def swatch_card(b, f, x, y, name, sel=False, auto=False):
    w = 150
    if sel: R(b, f, x, y, w, 48, t["muted"], 12, stroke=t["text"], sw=2, name="selected ring")
    T(b, f, name, x + 12, label_y(y + 24, 12), 12, t["text"])
    if auto: T(b, f, "auto", x + w - 60, label_y(y + 24, 12), 12, t["dim"], w=48, align="right")
    else:
        for i, k in enumerate(THEME_DOTS): b.ell(f, x + w - 12 - 6 - (3 - i) * 16, y + 24, 6, t[k], stroke=t["dim"], sw=1)


def shape_tile(b, f, x, y, shape, sel=False):
    if sel: R(b, f, x, y, 96, 88, t["muted"], 12, name="selected")
    if shape == "System":
        R(b, f, x + 24, y + 8, 48, 48, "none", 12, stroke=t["accent"], sw=2, dashes=[3, 3]);
    else: b.shape(f, x + 24, y + 8, 48, shape, t["accent"])
    T(b, f, shape, x, y + 64, 10, t["text"], w=96, align="center", name="Label")


LINKC = ["#6D4AFF", "#E8710A", "#1A73E8", "#188038", "#D93025", "#9334E6"]


def colour_grid(b, f, x, y, sel=0):
    for i, c_ in enumerate(LINKC):
        cx = x + 24 + 48 * i; cy = y + 24
        if i == sel: b.ell(f, cx, cy, 20, "none", stroke=t["text"], sw=2)
        b.ell(f, cx, cy, 16, c_)


STW = 412 - 32


def style_row(b, f, name, desc, sel=False):
    """ui.rs icon_picker_view() L4483: mx 16, p 12, radius 16, 2 dp border (accent selected / muted), gap 12, 104 preview of three 28 faces gap 8."""
    R(b, f, 0, 0, STW, 68, t["muted"] if sel else t["bg"], 16, stroke=t["accent"] if sel else t["muted"], sw=2, name="row")
    for i in range(3):
        b.ell(f, 12 + 14 + 36 * i, 34, 14, t["accent"] if sel else t["muted"])
        T(b, f, "ABC"[i], 12 + 36 * i, 26, 12, t["bg"] if sel else t["text"], w=28, align="center")
    T(b, f, name, 12 + 104 + 12, 12, 18, t["text"], font=K.SUBF, name="Label")
    T(b, f, desc, 12 + 104 + 12, 40, 10, t["dim"])


@board
def swatch_board():
    V = [("Kind=Theme swatch, State=Normal", lambda b, f: (swatch_card(b, f, 0, 0, "Tang"), hits(b, f, [(0, 0, 150, 48, 12)])), 150, 48),
         ("Kind=Theme swatch, State=Selected", lambda b, f: (swatch_card(b, f, 0, 0, "Tang", True), hits(b, f, [(0, 0, 150, 48, 12)])), 150, 48),
         ("Kind=Theme swatch, State=Auto", lambda b, f: (swatch_card(b, f, 0, 0, "Wallpaper", auto=True), hits(b, f, [(0, 0, 150, 48, 12)])), 150, 48),
         ("Kind=Shape tile, State=Unselected", lambda b, f: (shape_tile(b, f, 0, 0, "Squircle"), hits(b, f, [(0, 0, 96, 88, 12)])), 96, 88),
         ("Kind=Shape tile, State=Selected", lambda b, f: (shape_tile(b, f, 0, 0, "Leaf", True), hits(b, f, [(0, 0, 96, 88, 12)])), 96, 88),
         ("Kind=Style tile, State=Unselected", lambda b, f: (style_row(b, f, "Original", "Icons as they came"), hits(b, f, [(0, 0, STW, 68, 16)])), STW, 68),
         ("Kind=Style tile, State=Selected", lambda b, f: (style_row(b, f, "Tinted", "One colour from the theme", True), hits(b, f, [(0, 0, STW, 68, 16)])), STW, 68),
         ("Kind=Colour input, State=Default", lambda b, f: (colour_grid(b, f, 0, 0, 2), hits(b, f, [(48 * i, 0, 48, 48, 24) for i in range(6)])), 288, 48)]
    shapes = ["System", "Circle", "Squircle", "Round", "Square", "Teardrop", "Bevel", "Notch", "Scoop", "Leaf"]
    def sheet(k):
        def fn(b, f):
            op(b, R(b, f, 0, 0, 420, 260, t["text"], 0, name="scrim 0x60"), (0x60 / 255) * k)
            g = b.frame("sheet", 0, 64 + 196 * (1 - k), 420, 196, t["surface"], parent=f, clip=True)
            for i, s_ in enumerate(shapes[:8]): shape_tile(b, g, 8 + (i % 4) * 100, 8 + (i // 4) * 92, s_, i == 9)
        return fn
    return dict(name="Swatch pickers", status="In app",
        purpose="Pick a theme, icon shape, icon style or a calendar colour by looking at it, not by name.",
        props=["Kind: Theme swatch, Shape tile, Style tile, Colour input", "State: Normal / Unselected, Selected, Auto (wallpaper colours)"],
        tokens=["theme dots: accent, accent2 (blue), muted, hl (highlight); 1 dp text_dim border", "selected: muted background (+ text ring on cards)", "shape preview: accent", "Colour input: calendar LINK_COLOURS (data colours, the one allowed non-theme use)"],
        code="Theme: edit_view.rs swatches() L1175, palette_view.rs L105 (4 dots of 12, radius 6, gap 4). Shape: shape_picker_view() L7576 (tiles 96 wide, padding 8, radius 12, gap 4, 48 preview, one per IconShape::ALL incl. System). Style: ui.rs icon_picker_view() L4483, a full-width row: mx 16, padding 12, radius 16, 2 dp border (accent selected, muted otherwise), bg / muted when selected, gap 12, 104 preview (three 28 faces, gap 8), H4 name over Details description. Colour input: Design only, not in app.",
        motion_doc=["Shape sheet slides up over a text scrim at 0x60 and back down; never a cut", "Selection: muted background crossfades 120 ms"],
        design_only=["Kind=Colour input, State=Default"],
        notes=["Colour input is Design only, not in app (calendar colour today is assigned in order)."],
        variants=V,
        captions={V[0][0]: "4 dots of 12 in palette order.", V[1][0]: "muted card with a text ring.", V[2][0]: "Colours from the wallpaper: auto.", V[3][0]: "48 accent preview, 96 wide.",
                  V[4][0]: "muted tile.", V[5][0]: "bg row, 2 dp muted border, letter faces.", V[6][0]: "muted row, 2 dp accent border, real icons.", V[7][0]: "Design only: 32 dots in 48 cells, 2 dp text ring."},
        themes=[V[0][0], V[1][0], V[4][0]],
        motion=[("Shape sheet in · scrim 0x60", [("0 ms", sheet(0.02), 420, 260), ("~60 ms", sheet(0.3), 420, 260), ("~140 ms", sheet(0.65), 420, 260), ("~240 ms · settled", sheet(1), 420, 260)]),
                ("Shape sheet out · scrim fades", [("0 ms", sheet(1), 420, 260), ("~100 ms", sheet(0.5), 420, 260), ("~200 ms · gone", sheet(0.02), 420, 260)]),
                ("Selection · muted tile crossfades 120 ms", [(l_, (lambda k: lambda b, f: (shape_tile(b, f, 16, 16, "Squircle"), op(b, R(b, f, 16, 16, 96, 88, t["muted"], 12), k) if k else None, shape_tile(b, f, 16, 16, "Squircle") if k else None))(k_), 128, 120) for l_, k_ in (("0 ms", 0), ("60 ms", 0.5), ("120 ms", 1))])])


# =====================================================================================
# C. Text input
# =====================================================================================
CW12 = 7.2                       # DM Mono 12 advance
TF_VAL = "https://cal.example.org/work.ics"


def caret(b, f, x, y, h=20, o=None, kind="Bar"):
    if kind == "Noodle":
        r = b.path(f, [(x, y), (x + 2, y + h * .3), (x - 1, y + h * .65), (x + 1, y + h)], t["bg"], 2)
    else: r = R(b, f, x, y, 2, h, t["accent"], 1, name="caret")
    if o is not None: op(b, r, o)
    return r


def teardrop(b, f, x, y, kind, sc=1.0, o=None):
    """Selection handle 22 (48 hit): start = square top-right corner pointing at the text, end mirrored, caret handle round."""
    s = 22 * sc
    rr = {"start": (s / 2, 0, s / 2, s / 2), "end": (0, s / 2, s / 2, s / 2), "caret": s / 2}[kind]
    hx = x - s if kind == "start" else (x if kind == "end" else x - s / 2)
    R(b, f, x - 1, y, 2, 4, t["accent"], 0, name="stem 2x4")
    r = R(b, f, hx, y + 4 + (2 if kind == "caret" else 0), s, s, t["accent"], rr, name=f"handle {kind}")
    if o is not None: op(b, r, o)
    return (hx + s / 2 - 24, y + 4 + s / 2 - 24, 48, 48, 24)


def tf_toolbar(b, f, cx, y, items=("Cut", "Copy", "Paste", "Select all"), sc=1.0, o=None, disabled=()):
    ws = [len(s) * 7.2 + 24 for s in items]; tw = sum(ws) + 8
    g = b.frame("toolbar", cx - tw * sc / 2, y + 48 * (1 - sc) / 2, tw, 48, "#00000000", parent=f, clip=False)
    if o is not None: op(b, g, o)
    R(b, g, 0, 0, tw * sc, 48 * sc, t["surface"], 16 * sc, stroke=t["text"], sw=2, name="card")
    xx = 4
    for s_, w_ in zip(items, ws):
        lt = T(b, g, s_, xx * sc, label_y(24 * sc, 12), 12, t["dim"] if s_ in disabled else t["text"], w=w_ * sc, align="center")
        if s_ in disabled: op(b, lt, 0.38)
        xx += w_
    return g


def core_field(state, value=None, caret_at=None, sel=None, toolbar=False, top=0, glyph_o=None, sel_o=1.0, ime=None, toast=None, paste_off=False, drag=False, kbd="Default"):
    W_ = FW
    def fn(b, f):
        y = top
        T(b, f, "Calendar link", 0, y, 10, t["dim"]); y += 16
        foc = state in ("Focused", "Typing") or caret_at is not None or sel is not None
        if foc: R(b, f, -4, y - 4, W_ + 8, 56, "none", 20, stroke=t["accent"], sw=4, opacity=0.18, name="focus halo 18 %")
        R(b, f, 0, y, W_, 48, t["surface"], 16, stroke=t["accent"] if foc else t["text"], sw=2 if foc else 1.5, name="field")
        box = b.frame("text", 16, y, W_ - 32, 48, "#00000000", parent=f, clip=True)
        lab = None
        if value is None:
            lab = T(b, box, {"URL": "https://…", "Phone": "+1 555 0100"}.get(kbd, "Paste a calendar link (.ics)"), 0, 16, 12, t["dim"], name="Placeholder")
        else:
            if sel:
                s0, s1 = sel; op(b, R(b, box, s0 * CW12, 12, (s1 - s0) * CW12, 24, t["accent"], 2, name="selection accent 32 %"), 0.32 * sel_o)
            if glyph_o is not None:
                T(b, box, value[:-3], 0, 16, 12, t["text"]); op(b, T(b, box, value[-3:], (len(value) - 3) * CW12, 16, 12, t["text"]), glyph_o)
            else: lab = T(b, box, value, 0, 16, 12, t["text"], name="Value")
            if ime: R(b, box, ime[0] * CW12, 33, (ime[1] - ime[0]) * CW12, 1, t["text"], 0, name="IME underline 1 px")
        if caret_at is not None: caret(b, f, 16 + caret_at * CW12, y + 14)
        boxes = [(0, y, W_, 48, 16)]
        if sel and not drag:
            boxes += [teardrop(b, f, 16 + sel[0] * CW12, y + 36, "start"), teardrop(b, f, 16 + sel[1] * CW12, y + 36, "end")]
        if state == "Caret handle": boxes.append(teardrop(b, f, 16 + caret_at * CW12 + 2, y + 36, "caret"))
        if drag:
            op(b, R(b, f, 150, y - 30, 120, 28, t["surface"], 8, stroke=t["accent"], sw=1, name="drag ghost"), 0.85)
            T(b, f, value[sel[0]:sel[1]], 158, y - 24, 12, t["text"])
        if toolbar:
            mid = 16 + ((sel[0] + sel[1]) / 2 * CW12 if sel else (caret_at or 0) * CW12)
            tf_toolbar(b, f, min(max(mid, 140), W_ - 140), top - 56, ("Paste",) if value is None else ("Cut", "Copy", "Paste", "Select all"), disabled=("Paste",) if paste_off else ())
        if toast:
            tw = len(toast) * 7.2 + 32
            R(b, f, (W_ - tw) / 2, top - 44, tw, 32, t["text"], 16, name="toast"); T(b, f, toast, (W_ - tw) / 2, top - 36, 12, t["bg"], w=tw, align="center")
        hits(b, f, boxes)
        return lab
    return fn


def text_field():
    S = (12, 19)
    H = 72
    V = [("State=Empty", core_field("Empty"), FW, H), ("State=Unfocused", core_field("Unfocused", TF_VAL), FW, H),
         ("State=Focused", core_field("Focused", caret_at=0), FW, H), ("State=Typing", core_field("Typing", TF_VAL, len(TF_VAL), glyph_o=0.5), FW, H),
         ("State=Selection", core_field("Focused", TF_VAL, sel=S), FW, 112), ("State=Caret handle", core_field("Caret handle", TF_VAL, 20), FW, 112),
         ("State=Toolbar", core_field("Focused", TF_VAL, sel=S, toolbar=True, top=64), FW, 176),
         ("State=Paste disabled", core_field("Focused", None, 0, toolbar=True, top=64, paste_off=True), FW, 136),
         ("State=IME composing", core_field("Typing", "https://cal.exa", 15, ime=(11, 15)), FW, H),
         ("State=Trimmed to cap", core_field("Focused", TF_VAL, len(TF_VAL), top=56, toast="Trimmed it to fit, thang!"), FW, 128),
         ("State=Dragging", core_field("Focused", TF_VAL, sel=S, drag=True, top=40), FW, 112),
         ("State=Caret moving", core_field("Focused", TF_VAL, 14), FW, H),
         ("Keyboard=URL, State=Empty", core_field("Empty", kbd="URL"), FW, H), ("Keyboard=Phone, State=Empty", core_field("Empty", kbd="Phone"), FW, H)]
    def blink(o): return lambda b, f: (R(b, f, 20, 24, 300, 48, t["surface"], 16, stroke=t["accent"], sw=2), caret(b, f, 36, 38, o=o))
    def selfade(k): return lambda b, f: (R(b, f, 20, 24, 300, 48, t["surface"], 16, stroke=t["accent"], sw=2), op(b, R(b, f, 36 + 12 * CW12, 36, 7 * CW12, 24, t["accent"], 2), 0.32 * k),
                                         T(b, f, TF_VAL[:36], 36, 40, 12, t["text"]), teardrop(b, f, 36 + 12 * CW12, 60, "start", sc=max(.1, k), o=k), teardrop(b, f, 36 + 19 * CW12, 60, "end", sc=max(.1, k * .9), o=k))
    def tbar(k):
        def fn(b, f):
            g = b.frame("inset", 20, 0, FW, 150, "#00000000", parent=f, clip=False)
            core_field("Focused", TF_VAL, sel=S, top=64)(b, g); tf_toolbar(b, g, 170, 8 + 4 * (1 - k), sc=0.9 + 0.1 * k, o=k)
        return fn
    def glyph(o): return lambda b, f: (R(b, f, 20, 24, 300, 48, t["surface"], 16, stroke=t["accent"], sw=2), T(b, f, "cal.exam", 36, 40, 12, t["text"]), op(b, T(b, f, "ple", 36 + 8 * CW12, 40, 12, t["text"]), o), caret(b, f, 36 + (8 + 3 * min(1, o * 2)) * CW12, 38))
    def cmove(k): return lambda b, f: (R(b, f, 20, 24, 300, 48, t["surface"], 16, stroke=t["accent"], sw=2), T(b, f, TF_VAL[:36], 36, 40, 12, t["text"]), caret(b, f, 36 + (8 + 12 * k) * CW12, 38))
    return dict(name="Text field", status="In app",
        purpose="The shared single-line and multi-line text field (calendar link, wordmark, renames, feed URL). Moved here from Components. Long-press or double-tap selects: teardrop handles and a toolbar with literal rows.",
        props=["Lines: SingleLine, MultiLine", "Caret: Bar (accent), Noodle (command bar, bg)", "Font: from_theme, mono (optional line numbers)", "Colours: from_theme, or on(ink, placeholder)", "Keyboard: Default, URL, Phone", "State: Empty, Unfocused, Focused, Typing, Selection, Caret handle, Toolbar, Paste disabled, IME composing, Trimmed to cap, Dragging, Caret moving"],
        tokens=["field: surface; border text 1.5 (accent 2 when focused, plus a 4 dp accent 18 % halo so focus reads in Tang Light)", "caret: accent", "selection: accent at 32 %", "handles: accent", "toolbar: surface card, 2 dp text border", "placeholder: text_dim", "toast: text pill, bg ink"],
        code="text_field.rs, text_edit.rs, text_input.rs (drawing was comp_more.py field() L192). Caret 2 × line height, radius 1. Handles 22, 48 hit, stem 2×4, caret handle offset +2. Touch slop 8, double-tap 300 ms.",
        motion_doc=["Caret blinks on a 500 ms half-cycle with a 100 ms ramp; solid for 500 ms after an edit; slides 90 ms", "New glyphs fade in over 140 ms", "Selection in 120 ms, out 100 ms; handles scale in 20 ms apart", "Toolbar in 180 ms (scale 0.9 → 1, rises 4), out 120 ms", "Toasts keep the -ang voice: Yanked it, bang! / Snagged, the clipboard sang!"],
        notes=["Toolbar rows are literal (Cut, Copy, Paste, Select all); only the toast rhymes."],
        variants=V, label_prop=None,
        captions={V[0][0]: "Placeholder in text_dim.", V[1][0]: "Value, 1.5 dp text border.", V[2][0]: "accent border 2 dp, caret blinking.",
                  V[3][0]: "New glyphs fade in over 140 ms.", V[4][0]: "accent 32 %, two teardrop handles.", V[5][0]: "Round caret handle, offset +2.",
                  V[6][0]: "Literal rows: Cut, Copy, Paste, Select all.", V[7][0]: "Empty clipboard: Paste at 38 %.", V[8][0]: "1 px underline under the composing run.",
                  V[9][0]: "Hit the cap: text trimmed, toast rhymes.", V[10][0]: "Selection lifted as a ghost while dragging.", V[11][0]: "Caret slides to the tap point over 90 ms.", V[12][0]: "URL keyboard, URL hint.", V[13][0]: "Phone keyboard."},
        themes=[V[1][0], V[4][0]],
        motion=[("Caret blink · 500 ms half-cycle, 100 ms ramp", [("0 ms · on", blink(1), 340, 96), ("450 ms · ramping", blink(0.5), 340, 96), ("550 ms · off", blink(0.0), 340, 96), ("1000 ms · back on", blink(1), 340, 96)]),
                ("Glyph in · 140 ms", [("0 ms", glyph(0.0), 340, 96), ("70 ms", glyph(0.5), 340, 96), ("140 ms", glyph(1), 340, 96)]),
                ("Selection + handles in · 120 ms, 20 ms stagger", [("0 ms", selfade(0.05), 340, 110), ("60 ms", selfade(0.5), 340, 110), ("120 ms", selfade(1), 340, 110)]),
                ("Caret moving · slides 90 ms", [("0 ms", cmove(0), 340, 96), ("45 ms", cmove(0.5), 340, 96), ("90 ms", cmove(1), 340, 96)]),
                ("Selection + handles out · 100 ms", [("0 ms", selfade(1), 340, 110), ("50 ms", selfade(0.5), 340, 110), ("100 ms · gone", selfade(0.02), 340, 110)]),
                ("Toolbar in · 180 ms", [("0 ms", tbar(0.05), FW + 40, 150), ("90 ms", tbar(0.5), FW + 40, 150), ("180 ms", tbar(1), FW + 40, 150)]),
                ("Toolbar out · 120 ms", [("0 ms", tbar(1), FW + 40, 150), ("60 ms", tbar(0.5), FW + 40, 150), ("120 ms · gone", tbar(0.02), FW + 40, 150)])])


def sheet_field(b, f, x, y, w, state="Empty", value=None, ph="Paste a feed link", h=48, helper="No feed at that link."):
    foc = state in ("Focused", "Error")
    bd = t["danger"] if state == "Error" else (t["accent"] if foc else t["dim"])
    if foc and state != "Error": R(b, f, x - 4, y - 4, w + 8, h + 8, "none", 16, stroke=t["accent"], sw=4, opacity=0.18, name="focus halo 18 %")
    R(b, f, x, y, w, h, t["muted"], 12, stroke=bd, sw=2, name="field")
    if state == "Masked": value = "cal.example.org/••••••"
    lab = T(b, f, value if value else ph, x + 12, label_y(y + h / 2, 12), 12, t["text"] if value else t["dim"], w=w - 24, name="Text")
    if foc and state != "Error": caret(b, f, x + 12 + (len(value) * CW12 if value else 0), y + 14)
    if state == "Error":
        T(b, f, helper, x, y + h + 6, 10, t["danger"], w=w, name="helper")
    return lab


def sheet_field_board():
    def v(st, val=None, h=48):
        def fn(b, f):
            lab = sheet_field(b, f, 0, 0, FW, st, val, h=h); hits(b, f, [(0, 0, FW, 48, 12)])
            if h < 48: below48(b, f, FW - 90, -24)
            return lab
        return fn
    V = [(f"State={s}", v(s, val), FW, 72 if s == "Error" else 48) for s, val in (("Empty", None), ("Filled", "https://hang.example/feed.xml"), ("Focused", "https://hang.ex"), ("Unfocused", "https://hang.example/feed.xml"), ("Masked", "x"), ("Error", "https://hang.example/fed"))] + \
        [("State=Feed field 44", v("Empty", None, 44), FW, 48)]
    def focus(k): return lambda b, f: (R(b, f, 20, 20, 300, 48, t["muted"], 12, stroke=t["dim"], sw=2), op(b, R(b, f, 20, 20, 300, 48, "none", 12, stroke=t["accent"], sw=2), k), T(b, f, "Paste a feed link", 32, 36, 12, t["dim"]))
    return dict(name="Boxed sheet field", status="In app",
        purpose="The boxed field inside bottom sheets (calendar link, feed URL, secrets). Side margin 20.",
        props=["State: Empty, Filled, Focused, Unfocused, Masked (secret), Error", "Height: 48 (calendar); feed fields are 44 in code"],
        tokens=["fill: muted", "border 2 dp: accent focused (plus a 4 dp accent 18 % halo, as the drop targets, so focus reads where accent is close to text_dim), text_dim otherwise, danger on error", "helper: danger", "text Type::P"],
        code="Calendar and feed sheets: padding 12 h / 8 v, radius 12, min height 48 (calendar), 44 (feed).",
        motion_doc=["Border colour crossfades 120 ms on focus / blur", "Masked: the secret collapses to •••••• after blur (120 ms crossfade)", "Error: field shakes once at half travel"],
        notes=["Below 48 dp: the feed field is 44 in code. Raise it to 48."],
        variants=V, label_prop=None,
        captions={V[0][0]: "Placeholder, text_dim border.", V[1][0]: "Value in text.", V[2][0]: "accent border, caret.", V[3][0]: "Blur: border back to text_dim.",
                  V[4][0]: "Host plus •••••• after blur.", V[5][0]: "danger border + literal danger helper.", V[6][0]: "44 in code: flagged, raise to 48."},
        themes=[V[0][0], V[2][0], V[5][0]],
        motion=[("Focus · border crossfade 120 ms", [("0 ms", focus(0), 340, 88), ("60 ms", focus(0.5), 340, 88), ("120 ms", focus(1), 340, 88)]),
                ("Masked · secret collapses after blur, 120 ms", [(l_, (lambda k: lambda b, f: (R(b, f, 20, 20, 300, 48, t["muted"], 12, stroke=t["dim"], sw=2),
                    op(b, T(b, f, "cal.example.org/k3y-s3cr3t", 32, 36, 12, t["text"], w=276), 1 - k) if k < 1 else None,
                    op(b, T(b, f, "cal.example.org/••••••", 32, 36, 12, t["text"], w=276), k) if k > 0 else None))(k_), 340, 88) for l_, k_ in (("0 ms", 0), ("60 ms", 0.5), ("120 ms", 1))]),
                ("Error · one shake at half travel, 240 ms", [(l_, (lambda dx: lambda b, f: sheet_field(b, f, 20 + dx, 12, 300, "Error", "https://hang.example/fed"))(dx_), 340, 88) for l_, dx_ in (("0 ms", 0), ("60 ms · +6", 6), ("120 ms · −6", -6), ("240 ms", 0))])])


def cmd_bar(b, f, x, y, w, state="Idle", q=None):
    R(b, f, x, y, w, 48, t["text"], 24, name="pill")
    lab = None
    if state == "Loading": R(b, f, x + 24, y + 40, (w - 48) * 0.6, 4, t["bg"], 2, name="progress")
    if state == "Error":
        R(b, f, x - 2, y - 2, w + 4, 52, "none", 26, stroke=t["danger"], sw=2, name="error ring")
    txt = q if q else ("Search apps" if state == "Drawer filter" else "Do that thang…")
    foc = state in ("Focused", "Query typed", "Drawer filter")
    lab = T(b, f, txt, x + 24 + (8 if foc and not q else 0), label_y(y + 24, 12), 12, t["bg"], name="Text")   # empty + focused: caret leads, placeholder after it
    if not q: op(b, lab, 0.72)
    if foc:
        caret(b, f, x + 24 + (len(q) * CW12 + 2 if q else 0), y + 14, kind="Noodle")
    if state == "T9 key": R(b, f, x + w - 44, y + 8, 36, 32, t["bg"], 16, name="mode key"); T(b, f, "T9", x + w - 44, y + 16, 12, t["text"], w=36, align="center")
    if state == "Long-press popup":
        R(b, f, x + 8, y - 112, 220, 104, t["surface"], 20, stroke=t["text"], sw=2, name="popup")
        for i, r_ in enumerate(("Paste", "Clear history")): T(b, f, r_, x + 24, y - 96 + 48 * i + 8, 12, t["text"])
    if state == "Error": T(b, f, "Couldn't load apps. Tap to retry.", x, y + 54, 10, t["danger"], w=w)
    return lab


def command_bar_field():
    def v(st, q=None, h=48, top=0):
        def fn(b, f):
            lab = cmd_bar(b, f, 0, top, FW, st, q)
            hits(b, f, [(0, top, FW, 48, 24)] + ([(FW - 48, top, 48, 48, 24)] if st == "T9 key" else [])); return lab
        return fn
    V = [(f"State={s}", v(s, q, h, top), FW, h) for s, q, h, top in (("Idle", None, 48, 0), ("Focused", None, 48, 0), ("Query typed", "map", 48, 0), ("Drawer filter", None, 48, 0),
                                                                    ("T9 key", None, 48, 0), ("Long-press popup", None, 168, 120), ("Loading", None, 48, 0), ("Error", "map", 72, 0))]
    def foc(k): return lambda b, f: (R(b, f, 16, 24, 340, 48, t["text"], 24), op(b, T(b, f, "Do that thang…", 40 + 8 * k, 40, 12, t["bg"]), 0.72), op(b, caret(b, f, 40, 38, kind="Noodle"), k))
    def typed(k):
        def fn(b, f):
            R(b, f, 16, 24, 340, 48, t["text"], 24)
            if k < 0.5: op(b, T(b, f, "Do that thang…", 48, 40, 12, t["bg"]), 0.72 * (1 - 2 * k))   # fade-through, no overprint
            if k > 0.5: op(b, T(b, f, "map", 40, 40, 12, t["bg"]), 2 * k - 1)
            caret(b, f, 40 + (3 * CW12 + 2 if k >= 0.5 else 0), 38, kind="Noodle")
        return fn
    def pop(k):
        def fn(b, f):
            g = b.frame("pill", 16, 0, 340, 168, "#00000000", parent=f, clip=False)
            cmd_bar(b, g, 0, 120, 340, "Idle")
            p = b.frame("popup", 8, 8 + 104 * (1 - (0.9 + 0.1 * k)), 220, 104, "#00000000", parent=g, clip=False); op(b, p, k)
            sc = 0.9 + 0.1 * k
            R(b, p, 0, 0, 220 * sc, 104 * sc, t["surface"], 20, stroke=t["text"], sw=2)
            for i, r_ in enumerate(("Paste", "Clear history")): T(b, p, r_, 16, 16 + 48 * i * sc, 12, t["text"])
        return fn
    def load(k): return lambda b, f: (R(b, f, 16, 24, 340, 48, t["text"], 24), op(b, T(b, f, "Do that thang…", 40, 40, 12, t["bg"]), 0.72), R(b, f, 40, 64, 292 * k + 1, 4, t["bg"], 2))
    def err(k): return lambda b, f: (cmd_bar(b, b.frame("in", 16, 16, 340, 72, "#00000000", parent=f, clip=False), 0, 0, 340, "Error" if k > 0 else "Query typed", "map"), op(b, R(b, f, 14, 14, 344, 52, "none", 26, stroke=t["danger"], sw=2), k) if 0 < k < 1 else None)
    return dict(name="Command bar input", status="In app",
        purpose="The home command bar as a text input: inverted pill, noodle caret. The same field filters the drawer.",
        props=["State: Idle, Focused, Query typed, Drawer filter, T9 key, Long-press popup, Loading, Error"],
        tokens=["pill: text", "ink, placeholder (72 %) and noodle caret: bg", "error ring and helper: danger", "popup: surface, text border"],
        code="pill.rs animated_search_pill; height 48, radius 24, bottom margin 16, top 8 in the drawer slot. Placeholder \"Do that thang…\".",
        motion_doc=["Noodle caret fades in 120 ms on focus", "Placeholder crossfades to the query 120 ms", "Popup scales from 0.9 at the pill (LIFT)"],
        variants=V, label_prop=None,
        captions={V[0][0]: "Inverted pill, -ang placeholder.", V[1][0]: "Noodle caret in bg.", V[2][0]: "Query in bg ink.", V[3][0]: "Drawer filter keeps the word search.",
                  V[4][0]: "Mode key: T9 / ABC.", V[5][0]: "Literal rows: Paste, Clear history.", V[6][0]: "4 dp progress inside the pill.", V[7][0]: "danger ring and literal helper."},
        themes=[V[0][0], V[2][0]],
        motion=[("Focus · noodle in 120 ms", [("0 ms", foc(0), 372, 96), ("60 ms", foc(0.5), 372, 96), ("120 ms", foc(1), 372, 96)]),
                ("Placeholder → query · crossfade 120 ms", [("0 ms", typed(0), 372, 96), ("30 ms", typed(0.25), 372, 96), ("90 ms", typed(0.75), 372, 96), ("120 ms", typed(1), 372, 96)]),
                ("Long-press popup · scale 0.9 → 1 at the pill, LIFT", [("0 ms", pop(0.05), 372, 184), ("~90 ms", pop(0.5), 372, 184), ("~200 ms", pop(1), 372, 184)]),
                ("Loading · 4 dp bar fills", [("0 ms", load(0), 372, 96), ("~400 ms", load(0.5), 372, 96), ("~800 ms", load(1), 372, 96)]),
                ("Error · ring and helper fade in 120 ms", [("0 ms", err(0), 372, 104), ("60 ms", err(0.5), 372, 104), ("120 ms", err(1), 372, 104)])])


INLINE = [("Recordings search", "Search recordings"), ("Recording note", "Add a note"), ("Settings search", "Search settings"), ("Folder rename", "Folder name"),
          ("Weather location", "City or ZIP"), ("Wordmark", "Tang"), ("Workspace rename", "Workspace name")]


def inline_field(b, f, ph, state="Placeholder", val=None, w=FW):
    R(b, f, 0, 0, w, 48, t["muted"] if state != "Blur commits" else "#00000000", 24, name="field")
    if state in ("Focused", "Typing", "Submit"):
        R(b, f, -4, -4, w + 8, 56, "none", 28, stroke=t["accent"], sw=4, opacity=0.18, name="focus halo 18 %")
        R(b, f, 0, 0, w, 48, "none", 24, stroke=t["accent"], sw=2, name="focus")
    v_ = val if state in ("Typing", "Submit", "Blur commits") else None
    lab = T(b, f, v_ or ph, 20, label_y(24, 12), 12, t["text"] if v_ else t["dim"], name="Text")
    if state in ("Focused", "Typing"): caret(b, f, 20 + (len(v_) * CW12 if v_ else 0) + 1, 14)
    # trailing 48 ✓ submit (compact form): live once there is text
    on = state in ("Typing", "Submit")
    if state != "Blur commits":
        b.ell(f, w - 24, 24, 16, t["accent"] if on else t["muted"], stroke=None if on else t["dim"], sw=1)
        icon(b, f, "check", w - 24, 24, 16, t["bg"] if on else t["dim"])
        if state == "Submit": op(b, b.ell(f, w - 24, 24, 22, t["accent"]), 0.25)
    return lab


def inline_fields():
    def v(ph, st, val):
        def fn(b, f):
            lab = inline_field(b, f, ph, st, val)
            hits(b, f, [(0, 0, FW, 48, 24)] if st == "Blur commits" else [(0, 0, FW - 48, 48, 24), (FW - 48, 0, 48, 48, 24)]); return lab
        return fn
    V = [(f"Field={n}, State={s}", v(ph, s, val), FW, 48) for (n, ph), s, val in
         [(INLINE[3], s, "Work stuff") for s in ("Placeholder", "Focused", "Typing", "Submit", "Blur commits")] + [(i, "Placeholder", None) for i in INLINE if i[0] != "Folder rename"]]
    def commit(k): return lambda b, f: (op(b, R(b, f, 16, 20, 340, 48, t["muted"], 24), 1 - k), op(b, R(b, f, 16, 20, 340, 48, "none", 24, stroke=t["accent"], sw=2), 1 - k), T(b, f, "Work stuff", 36, 36, 12, t["text"]))
    return dict(name="Inline fields", status="In app",
        purpose="Compact single fields that edit in place: search boxes and renames. A trailing 48 ✓ submits; blur also commits.",
        props=["Field: " + ", ".join(n for n, _ in INLINE), "State: Placeholder, Focused, Typing, Submit, Blur commits"],
        tokens=["fill: muted", "focus border: accent 2 dp", "✓: accent with bg ink when live; muted ring otherwise"],
        code="rec_view.rs search / note, settings search, folder rename (ui.rs), weather location, wordmark, workspace rename. Keyboard DONE calls the same on_field_submit. Trailing ✓ is design only.",
        motion_doc=["Blur commits: the field fill fades 120 ms and the value stays as plain text", "✓ press: ring pulse 120 ms"],
        variants=V, label_prop=None, design_only=(),
        captions={V[0][0]: "Placeholder; ✓ waits (muted).", V[1][0]: "accent border, caret.", V[2][0]: "✓ goes live.", V[3][0]: "✓ pressed: ring pulse.", V[4][0]: "Blur: field fades, value stays."},
        themes=[V[0][0], V[2][0]],
        motion=[("Blur commits · 120 ms", [("0 ms", commit(0), 372, 88), ("60 ms", commit(0.5), 372, 88), ("120 ms", commit(1), 372, 88)]),
                ("✓ press · ring pulse 120 ms", [(l_, (lambda k: lambda b, f: (inline_field(b, b.frame("in", 0, 20, 340, 48, "#00000000", parent=f, clip=False), "Folder name", "Typing", "Work stuff", w=340),
                                                                                op(b, b.ell(f, 340 - 24, 44, 16 + 8 * k, t["accent"]), 0.3 * (1 - k)) if k > 0 else None))(k_), 360, 88)
                                                  for l_, k_ in (("0 ms", 0), ("60 ms", 0.5), ("120 ms", 1.0))])])


TF_STYLES = ("Boxed", "Pill", "Command")
TF_PH = {"Boxed": "Paste a calendar link (.ics)", "Pill": "Folder name", "Command": "Do that thang…"}
TF_V = {"Boxed": "https://cal.example.org/work.ics", "Pill": "Work stuff", "Command": "map"}


def tfield(b, f, x, y, w, style="Boxed", state="Empty", value=None, ph=None, label=None, k=1.0, glyph_o=None,
           sel=None, sel_o=1.0, check_ms=None, masked=False, t9=False, loading=None, err_o=None, dx=0.0, caret_o=None, caret_at=None, fill_o=1.0):
    """The one Text field. Style: Boxed (radius 12, muted, 2 dp border), Pill (radius 24, muted, trailing 48 ✓),
    Command (inverted text pill, noodle caret in bg). k = focus level (border / halo / caret crossfade 120 ms)."""
    x += dx
    ph = ph or TF_PH[style]
    cmd = style == "Command"
    r = {"Boxed": 12, "Pill": 24, "Command": 24}[style]
    ink = t["bg"] if cmd else t["text"]
    if label: T(b, f, label, x, y - 16, 10, t["dim"], name="field label")
    foc = state in ("Focused", "Filled", "Selection") and state != "Filled" or state == "Focused"
    foc = state in ("Focused", "Selection") or caret_at is not None
    kf = k if foc else 0.0
    err = state == "Error"
    eo = (1.0 if err else 0.0) if err_o is None else err_o
    if kf > 0: op(b, R(b, f, x - 4, y - 4, w + 8, 56, "none", r + 4, stroke=t["accent"], sw=4, name="focus halo 18 %"), 0.18 * kf)
    fill = R(b, f, x, y, w, 48, t["text"] if cmd else t["muted"], r, stroke=None if cmd else t["dim"], sw=2, name="field")
    if fill_o < 1: op(b, fill, fill_o)
    if kf > 0: op(b, R(b, f, x, y, w, 48, "none", r, stroke=t["accent"], sw=2, name="focus border"), kf)
    if eo > 0: op(b, R(b, f, x - (2 if cmd else 0), y - (2 if cmd else 0), w + (4 if cmd else 0), 48 + (4 if cmd else 0), "none", r + (2 if cmd else 0), stroke=t["danger"], sw=2, name="error border"), eo)
    tw = w - 32 - (48 if style == "Pill" else 0) - (44 if t9 else 0)
    box = b.frame("text", x + 16, y, tw, 48, "#00000000", parent=f, clip=True)
    v = value if value is not None else (TF_V[style] if state in ("Filled", "Selection", "Error") else None)
    if masked and v: v = v.split("/")[0] + "/" + "••••••"
    lab = None
    if v is None:
        lab = T(b, box, ph, 0, label_y(24, 12), 12, t["bg"] if cmd else t["dim"], name="Placeholder")
        if cmd: op(b, lab, 0.72)
    else:
        if sel:
            s0, s1 = sel; op(b, R(b, box, s0 * CW12, 12, (s1 - s0) * CW12, 24, t["accent"], 2, name="selection accent 32 %"), 0.32 * sel_o)
        if glyph_o is not None:
            T(b, box, v[:-3], 0, label_y(24, 12), 12, ink); op(b, T(b, box, v[-3:], (len(v) - 3) * CW12, label_y(24, 12), 12, ink), glyph_o)
        else: lab = T(b, box, v, 0, label_y(24, 12), 12, ink, name="Value")
    ca = caret_at if caret_at is not None else ((len(v) if v else 0) if state == "Focused" else None)
    if ca is not None and kf > 0:
        c_ = caret(b, f, x + 16 + ca * CW12, y + 14, kind="Noodle" if cmd else "Bar")
        op(b, c_, kf if caret_o is None else caret_o)
    if style == "Pill":
        live = bool(v) and state not in ("Error",)
        cx, cy = x + w - 24, y + 24
        cg = b.frame("submit", cx - 24, cy - 24, 48, 48, "#00000000", parent=f, clip=False)
        if fill_o < 1: op(b, cg, fill_o)      # blur commits: the ✓ leaves with the fill
        if check_ms is not None: wave_disc(b, cg, 24, 24, 16, check_ms, t["accent"], amp=0.16)
        else: b.ell(cg, 24, 24, 16, t["accent"] if live else t["muted"], stroke=None if live else t["dim"], sw=1)
        icon(b, cg, "check", 24, 24, 16, t["bg"] if (live or check_ms is not None) else t["dim"])
    if t9: R(b, f, x + w - 44, y + 8, 36, 32, t["bg"], 16, name="mode key"); T(b, f, "T9", x + w - 44, y + 16, 12, t["text"], w=36, align="center")
    if loading is not None: R(b, f, x + 24, y + 40, (w - 48) * loading + 1, 4, t["bg"] if cmd else t["accent"], 2, name="progress")
    if eo > 0:
        op(b, T(b, f, {"Boxed": "No calendar at that link.", "Pill": "That name's taken.", "Command": "Couldn't load apps. Tap to retry."}[style], x, y + 54, 10, t["danger"], w=w, name="helper"), eo)
    return lab


@board
def text_field_unified():
    H = {"Boxed": 72, "Pill": 48, "Command": 48}
    def v(st, sty):
        def fn(b, f):
            top = 16 if sty == "Boxed" else 0
            hh = 48 + (24 if st == "Error" else 0) + (40 if st == "Selection" and sty != "Command" else 0)
            lab = tfield(b, f, 0, top, FW, sty, st, label="Calendar link" if sty == "Boxed" else None,
                         sel=(12, 19) if (st == "Selection" and sty == "Boxed") else ((0, 4) if st == "Selection" and sty == "Pill" else ((0, 3) if st == "Selection" else None)))
            boxes = [(0, top, FW - (48 if sty == "Pill" else 0), 48, 24 if sty != "Boxed" else 12)] + ([(FW - 48, top, 48, 48, 24)] if sty == "Pill" else [])
            if st == "Selection" and sty != "Command":
                s0, s1 = (12, 19) if sty == "Boxed" else (0, 4)
                boxes += [teardrop(b, f, 16 + s0 * CW12, top + 36, "start"), teardrop(b, f, 16 + s1 * CW12, top + 36, "end")]
            hits(b, f, boxes); return lab
        return fn
    STATES = ("Empty", "Focused", "Filled", "Selection", "Error")
    def hh(sty, st): return (16 if sty == "Boxed" else 0) + 48 + (24 if st == "Error" else 0) + (40 if st == "Selection" and sty != "Command" else 0)
    V = [(f"Style={sty}, State={st}", v(st, sty), FW, hh(sty, st)) for sty in TF_STYLES for st in STATES]
    # --- shared motion: same timings on every style ---
    def strip(fn_, lbls, wd=372, ht=96):
        return [(l_, (lambda a: lambda b, f: fn_(b, f, a))(a_), wd, ht) for l_, a_ in lbls]
    def focus(b, f, a):
        y = 24
        for i, sty in enumerate(TF_STYLES): pass
    def per_style(draw, gap=64):
        def fn(b, f, a):
            for i, sty in enumerate(TF_STYLES): draw(b, f, sty, 20, 20 + gap * i, a)
        return fn
    W3 = 300
    focus_d = per_style(lambda b, f, sty, x, y, a: tfield(b, f, x, y, W3, sty, "Focused", k=a))
    blink_d = per_style(lambda b, f, sty, x, y, a: tfield(b, f, x, y, W3, sty, "Focused", value=TF_V[sty], caret_o=a))
    typed_d = per_style(lambda b, f, sty, x, y, a: (tfield(b, f, x, y, W3, sty, "Focused", value="" if a < 0.5 else TF_V[sty], ph=TF_PH[sty] if a < 0.5 else None, caret_at=0 if a < 0.5 else len(TF_V[sty]), glyph_o=None if a < 0.5 else min(1, (a - 0.5) * 2)),
                                                    ) if True else None)
    def typed_fix(b, f, a):
        for i, sty in enumerate(TF_STYLES):
            x, y = 20, 20 + 64 * i
            if a < 0.5:
                tfield(b, f, x, y, W3, sty, "Focused", caret_at=0)
                # placeholder fades out (fade-through, no overprint)
            else:
                tfield(b, f, x, y, W3, sty, "Focused", value=TF_V[sty], caret_at=len(TF_V[sty]), glyph_o=min(1.0, (a - 0.5) * 2))
    sel_d = per_style(lambda b, f, sty, x, y, a: (tfield(b, f, x, y, W3, sty, "Selection", sel=(0, 3) if sty != "Boxed" else (12, 19), sel_o=a)))
    err_d = per_style(lambda b, f, sty, x, y, a: tfield(b, f, x, y, W3, sty, "Error" if a[1] > 0 else "Filled", err_o=a[1], dx=a[0]), gap=84)
    def chk(b, f, a): tfield(b, f, 20, 20, W3, "Pill", "Filled", check_ms=a)
    def commit(b, f, a):
        for i, sty in enumerate(TF_STYLES[:2]):
            x, y = 20, 20 + 64 * i
            tfield(b, f, x, y, W3, sty, "Filled", fill_o=1 - a)
    def tbar(b, f, a):
        g = b.frame("inset", 20, 0, W3, 150, "#00000000", parent=f, clip=False)
        tfield(b, g, 0, 88, W3, "Boxed", "Selection", sel=(12, 19))
        tf_toolbar(b, g, W3 / 2, 16 + 4 * (1 - a), sc=0.9 + 0.1 * a, o=a)
    def pop(b, f, a):
        g = b.frame("inset", 20, 0, W3, 184, "#00000000", parent=f, clip=False)
        tfield(b, g, 0, 128, W3, "Command", "Empty")
        p = b.frame("popup", 8, 16 + 4 * (1 - a), 220, 104, "#00000000", parent=g, clip=False); op(b, p, a)
        sc = 0.9 + 0.1 * a
        R(b, p, 0, 0, 220 * sc, 104 * sc, t["surface"], 20, stroke=t["text"], sw=2)
        for i, r_ in enumerate(("Paste", "Clear history")): T(b, p, r_, 16, 16 + 48 * i * sc, 12, t["text"])
    TH = 20 + 64 * 3 + 4
    ex = [("Masked secret", lambda b, f: tfield(b, f, 0, 0, FW, "Boxed", "Filled", value="cal.example.org/k3y", masked=True), FW, 48),
          ("Toolbar", lambda b, f: (tfield(b, f, 0, 64, FW, "Boxed", "Selection", sel=(12, 19)), tf_toolbar(b, f, FW / 2, 0)), FW, 112),
          ("Paste disabled", lambda b, f: (tfield(b, f, 0, 64, FW, "Boxed", "Focused"), tf_toolbar(b, f, 60, 0, ("Paste",), disabled=("Paste",))), FW, 112),
          ("IME composing", lambda b, f: (tfield(b, f, 0, 0, FW, "Boxed", "Focused", value="https://cal.exa", caret_at=15), R(b, f, 16 + 11 * CW12, 33, 4 * CW12, 1, t["text"], 0, name="IME underline 1 px")), FW, 48),
          ("Trimmed to cap", lambda b, f: (tfield(b, f, 0, 48, FW, "Boxed", "Focused", value=TF_V["Boxed"]), R(b, f, (FW - 200) / 2, 0, 200, 32, t["text"], 16, name="toast"), T(b, f, "Trimmed it to fit, thang!", (FW - 200) / 2, 8, 12, t["bg"], w=200, align="center")), FW, 96),
          ("Caret handle", lambda b, f: (tfield(b, f, 0, 0, FW, "Boxed", "Focused", value=TF_V["Boxed"], caret_at=20), teardrop(b, f, 16 + 20 * CW12 + 2, 36, "caret")), FW, 88),
          ("Pill · blur committed", lambda b, f: tfield(b, f, 0, 0, FW, "Pill", "Filled", fill_o=0.0), FW, 48),
          ("Command · drawer filter", lambda b, f: tfield(b, f, 0, 0, FW, "Command", "Focused", ph="Search apps"), FW, 48),
          ("Command · T9 key", lambda b, f: tfield(b, f, 0, 0, FW, "Command", "Empty", t9=True), FW, 48),
          ("Command · loading", lambda b, f: tfield(b, f, 0, 0, FW, "Command", "Empty", loading=0.6), FW, 48),
          ("Command · long-press popup", lambda b, f: pop(b, f, 1.0), FW, 184)]
    cap = {f"Style={sty}, State={st}": c for sty, d in (
        ("Boxed", ("Label above, placeholder in text_dim, 2 dp text_dim border.", "accent border + 18 % halo, bar caret.", "Value in text.", "accent 32 %, teardrop handles.", "danger border + literal helper.")),
        ("Pill", ("Muted pill; trailing ✓ waits (muted ring).", "accent border + halo, bar caret.", "✓ goes live (accent).", "accent 32 %, teardrop handles.", "danger border + helper; ✓ waits.")),
        ("Command", ("Inverted pill; -ang placeholder at 72 %.", "Noodle caret in bg; accent halo.", "Query in bg ink.", "accent 32 % on the query.", "danger ring + literal helper."))) for st, c in zip(STATES, d)}
    cap.update({"Masked secret": "Host plus •••••• after blur.", "Toolbar": "Literal rows: Cut, Copy, Paste, Select all.", "Paste disabled": "Empty clipboard: Paste at 38 %.",
                "IME composing": "1 px underline under the composing run.", "Trimmed to cap": "Text trimmed; the toast rhymes.", "Caret handle": "Round caret handle, offset +2.",
                "Pill · blur committed": "Blur commits: fill gone, value stays as text.", "Command · drawer filter": "Drawer filter keeps the word search.",
                "Command · T9 key": "Mode key: T9 / ABC.", "Command · loading": "4 dp progress inside the pill.", "Command · long-press popup": "Literal rows: Paste, Clear history."})
    return dict(name="Text field", status="In app, design differs",
        purpose="Every text input in Tang, one component. Boxed: forms and sheets (calendar link, feed URL, secrets, dates). Pill: edit in place with a trailing 48 ✓ (search boxes, renames, notes, weather location, wordmark). Command: the home command bar and drawer filter.",
        props=["Style: Boxed, Pill, Command", "State: Empty, Focused, Filled, Selection, Error",
               "Label (Boxed): text above the field, optional", "Trailing ✓ (Pill): submit, live once there is text; keyboard ✓ submits the same",
               "Options (not variants): Masked, Keyboard Default / URL / Phone, T9 key, Loading, Lines Single / Multi"],
        tokens=["fill: muted (Command: text)", "border: text_dim 2 dp (Command: none)", "focus: accent 2 dp border + 4 dp accent halo at 18 %, every style",
                "caret: noodle, every style (accent; Command: bg)", "text: text (Command: bg); placeholder text_dim (Command: bg 72 %)", "selection: accent 32 %; handles accent",
                "error: danger border + danger helper", "✓: accent with bg ink when live, muted ring otherwise", "toolbar / popup: surface card, 2 dp text border"],
        code="text_field.rs / text_edit.rs / text_input.rs (Boxed, Pill), pill.rs animated_search_pill (Command). Height 48 everywhere. Radius 12 Boxed, 24 Pill / Command. Padding 16. Caret 2 × line height; handles 22, 48 hit.",
        motion_doc=["One motion set for every style:",
                    "Focus / blur: border and halo crossfade 120 ms; the caret (bar or noodle) fades in with them",
                    "Caret blinks on a 500 ms half-cycle (100 ms ramp), solid 500 ms after an edit; caret 2 dp × 1.25 em, 1 dp clear of the glyph, one solid bar at rest; the noodle springs (HOLD) to a new spot, bottom first, top slice 64 ms behind",
                    "Placeholder → text: fade-through 120 ms (no overprint); new glyphs rise 6 dp as they fade in on the HOLD spring",
                    "Every keystroke (type or delete): the field's own shape ripples — fill, focus ring and halo together — a sine along the outline, 2 dp at most, ~48 dp per wave, button ripple envelope (360 ms); no press bounce; none under reduce motion",
                    "Selection in 120 ms / out 100 ms, handles scale in 20 ms apart",
                    "Toolbar and long-press popup: one menu motion, in 180 ms (scale 0.9 → 1, rise 4), out 120 ms",
                    "Error: danger border + helper fade in 120 ms with one head-shake at half travel",
                    "✓ submit: the Icon button sine ripple, 360 ms; blur commits: the fill fades 120 ms, value stays",
                    "Masked: the secret collapses to •••••• 120 ms after blur",
                    "Reduce motion: crossfades only (no shake, no wave, caret solid)"],
        notes=["In a form: a Boxed field, then a full-width Button (Filled, literal label: Add, Save, Rename). The button stays Disabled until the field is valid and shows Busy dots while it works; the keyboard ✓ does exactly what the button does; on error the field and button shake together; on success the sheet slides down while the scrim fades. Compact forms use the Pill ✓ instead of a button. (Was the Form submit bar board.)",
               "Merged from Text field, Boxed sheet field, Command bar input and Inline fields (2026-12-03): 40 variants → 15. Edge states (toolbar, IME, caret handle, masked, T9, loading, popup) are documented below, not variants.",
               "App gaps: Command has no focus halo or error shake yet; Pill's ✓ is design only; Boxed fill is surface in code (design: muted)."],
        variants=V,
        captions=cap, extras=ex,
        themes=[f"Style={sty}, State={st}" for sty in TF_STYLES for st in ("Focused", "Error")],
        motion=[("Focus · border, halo and caret crossfade 120 ms (all styles)", strip(focus_d, (("0 ms", 0.0), ("60 ms", 0.5), ("120 ms", 1.0)), 340, TH)),
                ("Caret blink · 500 ms half-cycle, 100 ms ramp", strip(blink_d, (("0 ms · on", 1.0), ("450 ms", 0.5), ("550 ms · off", 0.0), ("1000 ms · on", 1.0)), 340, TH)),
                ("Placeholder → text · fade-through, glyphs in 140 ms", strip(typed_fix, (("0 ms", 0.0), ("60 ms · placeholder out", 0.4), ("120 ms · text in", 0.75), ("200 ms", 1.0)), 340, TH)),
                ("Selection in · 120 ms", strip(sel_d, (("0 ms", 0.05), ("60 ms", 0.5), ("120 ms", 1.0)), 340, TH)),
                ("Error · helper fades in 120 ms with one shake", strip(err_d, (("0 ms", (0, 0.0)), ("60 ms · +6", (6, 0.5)), ("120 ms · −6", (-6, 1.0)), ("240 ms", (0, 1.0))), 340, 20 + 84 * 3)),
                ("✓ submit · sine ripple 360 ms (exaggerated)", strip(chk, (("0 ms", 0), ("60 ms", 60), ("160 ms", 160), ("360 ms", 359)), 340, 88)),
                ("Blur commits · fill fades 120 ms", strip(commit, (("0 ms", 0.0), ("60 ms", 0.5), ("120 ms", 1.0)), 340, 152)),
                ("Toolbar / popup in · 180 ms, scale 0.9 → 1", strip(tbar, (("0 ms", 0.05), ("90 ms", 0.5), ("180 ms", 1.0)), 340, 150)),
                ("Long-press popup · same menu motion", strip(pop, (("0 ms", 0.05), ("90 ms", 0.5), ("180 ms", 1.0)), 340, 184))])


CODE = ['[home]', 'columns = 5', 'icon_shape = "leaf"', 'dock = ["phone", "maps"', '', '[theme]']


def code_editor(b, f, err=None, nums=True, w=FW, focus=False):
    if focus: R(b, f, -4, -4, w + 8, 160, "none", 16, stroke=t["accent"], sw=4, opacity=0.18, name="focus halo 18 %")
    R(b, f, 0, 0, w, 152, t["surface"], 12, stroke=t["accent"] if focus else t["muted"], sw=2, name="editor")
    for i, ln in enumerate(CODE):
        y = 12 + i * 20
        if nums: T(b, f, f"{i + 1:>2}", 8, y + 2, 10, t["danger"] if err == i else t["dim"], w=16, align="right", name="line no")
        T(b, f, ln, 36 if nums else 12, y, 12, t["text"])
    if focus: caret(b, f, 36 + len(CODE[3]) * CW12 + 1, 72, h=16)
    if err is not None:
        T(b, f, "Line 4: missing ]", 0, 160, 10, t["danger"], w=w, name="status")


@board
def code_editor_board():
    V = [("Numbers=On, State=Default", lambda b, f: (code_editor(b, f), hits(b, f, [(0, 0, FW, 152, 12)])), FW, 152),
         ("Numbers=On, State=Focused", lambda b, f: code_editor(b, f, focus=True), FW, 152),
         ("Numbers=On, State=Error", lambda b, f: code_editor(b, f, err=3, focus=True), FW, 180),
         ("Numbers=Off, State=Default", lambda b, f: code_editor(b, f, nums=False), FW, 152)]
    def err(k):
        def fn(b, f):
            g = b.frame("inset", 20, 12, FW, 180, "#00000000", parent=f, clip=False)
            code_editor(b, g, err=3 if k else None)
            if 0 < k < 1: op(b, R(b, g, 0, 158, FW, 18, t["bg"], 0), 1 - k)
        return fn
    return dict(name="Code editor", status="In app",
        purpose="Mono multi-line field for layout.toml and import text. Right-aligned line numbers; an error line shows its number in danger with a status line below.",
        props=["Numbers: On, Off", "State: Default, Focused, Error"],
        tokens=["field: surface, muted border (accent focused)", "line numbers: text_dim, Type::Details, 2 chars right-aligned", "error number + status: danger"],
        code="text_edit.rs mono mode; cap 8000 chars.",
        motion_doc=["Error status line fades in 120 ms; the number turns danger in the same beat"],
        variants=V, captions={V[0][0]: "Mono, numbers in text_dim.", V[1][0]: "accent border, caret.", V[2][0]: "Number 4 in danger; status line below.", V[3][0]: "No gutter."},
        themes=[V[0][0], V[2][0]],
        motion=[("Error in · 120 ms", [("0 ms", err(0), FW + 40, 204), ("60 ms", err(0.5), FW + 40, 204), ("120 ms", err(1), FW + 40, 204)])])


def kbd_mock(b, f, x, y, w, hl=True):
    R(b, f, x, y, w, 120, t["muted"], 12, name="keyboard")
    for r_ in range(3):
        for c_ in range(10 - r_):
            R(b, f, x + 8 + r_ * 14 + c_ * (w - 16) / 10, y + 8 + r_ * 36, (w - 16) / 10 - 4, 30, t["surface"], 6)
    kx = x + w - 64
    R(b, f, kx, y + 80, 56, 32, t["accent"] if hl else t["surface"], 8, name="DONE key")
    icon(b, f, "check", kx + 28, y + 96, 18, t["bg"] if hl else t["text"])
    return kx + 28, y + 80


def submit_form(state, dy=0.0, shake=0, label="Add"):
    def fn(b, f):
        g = b.frame("form", 0, dy, FW, 140, "#00000000", parent=f, clip=False)
        T(b, g, "Calendar link", 0, 0, 10, t["dim"])
        val = None if state == "Disabled" else ("https://cal.example.org/wrok.ics" if state == "Error" else TF_VAL)
        sheet_field(b, g, shake, 16, FW, "Error" if state == "Error" else ("Filled" if val else "Empty"), val, ph="Paste a calendar link (.ics)", helper="No calendar at that link.")
        by = 16 + 48 + 8 + (20 if state == "Error" else 0)
        lab = filled(b, g, shake, by, FW, label, t["text"], t["bg"], state={"Disabled": "Disabled", "Busy": "Busy"}.get(state, "Default"))
        hits(b, g, [(0, 16, FW, 48, 12), (0, by, FW, 48, 24)])
        return lab
    return fn


def submit_bar():
    V = [(f"State={s}", submit_form(s), FW, 140) for s in ("Disabled", "Enabled", "Busy", "Error")]
    def kb(b, f):
        submit_form("Enabled")(b, f)
        kx, ky = kbd_mock(b, f, 0, 150, FW)
        b.path(f, [(kx + 28, ky + 16), (FW + 12, ky + 16), (FW + 12, 96), (FW + 2, 96)], t["accent"], 2)
        b.path(f, [(FW + 8, 91), (FW + 2, 96), (FW + 8, 101)], t["accent"], 2)
        T(b, f, "same action as the button", 12, 284, 10, t["dim"], w=FW)
    def inline(b, f):
        inline_field(b, f, "Folder name", "Typing", "Work stuff"); hits(b, f, [(FW - 48, 0, 48, 48, 24)])
    def en(k):
        def fn(b, f):
            R(b, f, 20, 20, FW, 48, t["muted"], 24); op(b, R(b, f, 20, 20, FW, 48, t["text"], 24), k)
            op(b, T(b, f, "Add", 20, 36, 12, t["dim"], w=FW, align="center"), 1 - k); op(b, T(b, f, "Add", 20, 36, 12, t["bg"], w=FW, align="center"), k)
        return fn
    def sh(dx): return lambda b, f: submit_form("Error", shake=dx)(b, b.frame("inset", 20, 12, FW, 140, "#00000000", parent=f, clip=False))
    def leave(k):
        def fn(b, f):
            op(b, R(b, f, 0, 0, FW + 32, 260, t["text"], 0, name="scrim"), 0.376 * (1 - k))
            g = b.frame("sheet", 0, 60 + 200 * k, FW + 32, 220, t["surface"], parent=f, clip=True); R(b, g, 0, 0, FW + 32, 220, t["surface"], 28)
            R(b, g, (FW + 32) / 2 - 16, 8, 32, 4, t["dim"], 2); submit_form("Enabled")(b, b.frame("in", 16, 40, FW, 140, "#00000000", parent=g, clip=False))
        return fn
    return dict(name="Form submit bar", status="In app, design differs",
        purpose="Every form shows a visible submit button, and the keyboard ✓ also submits. Field, then a full-width Filled button with a literal label.",
        props=["State: Disabled, Enabled, Busy, Error, Submitted", "Label: literal (Add, Save, Rename)", "Compact: trailing 48 ✓ inside the field instead of a button"],
        tokens=["button: Filled (text fill, bg ink); disabled muted", "error: danger border + helper", "keyboard DONE highlight: accent"],
        code="Keyboard submit in app (on_field_submit, IME DONE). The visible button / ✓ is design only on most forms. Button 48 / radius 24, side margin 20, top 8.",
        motion_doc=["Enabled ↔ disabled fill 120 ms", "Label ↔ busy dots crossfade 120 ms", "Error: the button and field shake once (half travel, 240 ms)", "Submitted: the sheet slides down while the scrim fades (nothing pops)"],
        variants=V, label_prop="Label",
        captions={V[0][0]: "Empty input: muted button.", V[1][0]: "Valid: Filled, literal Add.", V[2][0]: "Busy dots; width unchanged.", V[3][0]: "danger field + helper; button shakes."},
        extras=[("Keyboard ✓", kb, FW + 24, 300), ("Compact inline ✓", inline, FW, 48)],
        themes=[V[1][0], V[0][0]],
        motion=[("Enable · fill 120 ms", [("0 ms", en(0), 400, 88), ("60 ms", en(0.5), 400, 88), ("120 ms", en(1), 400, 88)]),
                ("Error shake · 240 ms", [("0 ms", sh(0), FW + 40, 164), ("60 ms · +6", sh(6), FW + 40, 164), ("120 ms · −6", sh(-6), FW + 40, 164), ("240 ms", sh(0), FW + 40, 164)]),
                ("Submitted · sheet exits", [("0 ms", leave(0), FW + 32, 260), ("120 ms", leave(0.5), FW + 32, 260), ("240 ms", leave(1), FW + 32, 260)])])


# =====================================================================================
# D. Dropdowns and pickers
# =====================================================================================
DD_OPTS = ["Every 3 hours", "Every 6 hours", "Every 12 hours", "Every 24 hours"]


def dd_anchor(b, f, x, y, w, value="Every 6 hours", state="Closed", rot=0.0, roll=None):
    if state == "Pressed": R(b, f, x, y, w, 48, t["muted"], 12, name="pressed")
    lab = T(b, f, "Refresh", x + 20, label_y(y + 24, 12), 12, t["text"], name="Title")
    vx = x + w - 48 - len(value) * CW12
    if roll is None: T(b, f, value, vx, label_y(y + 24, 12), 12, t["dim"], name="Value")
    else:
        vx = x + w - 48 - max(len(roll[0]), len(roll[1])) * CW12
        g = b.frame("roll", vx - 40, y + 8, max(len(roll[0]), len(roll[1])) * CW12 + 48, 32, "#00000000", parent=f, clip=True)
        op(b, T(b, g, roll[0], 40, 8 - 24 * roll[2], 12, t["dim"]), 1 - roll[2]); op(b, T(b, g, roll[1], 40, 8 + 24 * (1 - roll[2]), 12, t["dim"]), roll[2])
    icon(b, f, "up" if rot >= 0.5 else "down", x + w - 28, y + 24, 18, t["text"])
    if state == "Disabled": op(b, lab, 0.38)
    return lab


def dd_menu(b, f, x, y, w, sel=1, k=1.0, pressed=None, disabled=(), rows=DD_OPTS):
    h = 16 + 48 * len(rows)
    sc = 0.9 + 0.1 * k
    g = b.frame("menu", x, y, w, h, "#00000000", parent=f, clip=False); op(b, g, k)
    R(b, g, 0, 0, w * sc, h * sc, t["surface"], 20, stroke=t["text"], sw=2, name="card", shadow=(t["accent"], 4, 4))
    for i, r_ in enumerate(rows):
        ry = (8 + 48 * i) * sc + (1 - k) * 8 * i
        if i == sel: R(b, g, 8, ry, w * sc - 16, 48 * sc, t["muted"], 12, name="selected band")
        if i == pressed: pressed_veil(b, g, 8, ry, w * sc - 16, 48 * sc, 12)
        lt = T(b, g, r_, 24, label_y(ry + 24 * sc, 12), 12, t["text"])
        if i in disabled: op(b, lt, 0.38)
        if i == sel: icon(b, g, "check", w * sc - 32, ry + 24 * sc, 18, t["accent"])
    return g


def bsheet(b, f, W_, H_, title, k=1.0, scrim=True):
    f = b.frame("sheet viewport", 0, 0, W_, H_, "#00000000", parent=f, clip=True)   # the sheet slides within its screen, never past it
    if scrim: op(b, R(b, f, 0, 0, W_, H_, "#000000", 0, name="scrim 0x60"), 0.376 * k)
    sh = H_ - 40
    g = b.frame("sheet", 0, 40 + sh * (1 - k), W_, sh + 28, "#00000000", parent=f, clip=False)
    R(b, g, 0, 0, W_, sh + 28, t["surface"], 28, name="sheet")
    R(b, g, W_ / 2 - 16, 8, 32, 4, t["dim"], 2, name="drag handle")
    T(b, g, title, 20, 24, 18, t["text"], font=K.SUBF)
    return g


DDW = 340


@board
def dropdown_board():
    def v(st):
        def fn(b, f):
            if st in ("Open", "Option pressed", "Disabled option", "Dismissing"):
                dd_anchor(b, f, 0, 0, DDW, state="Closed", rot=1)
                dd_menu(b, f, DDW - 220, 52, 220, k=0.6 if st == "Dismissing" else 1, pressed=2 if st == "Option pressed" else None, disabled=(3,) if st == "Disabled option" else ())
                hits(b, f, [(DDW - 212, 60 + 48 * i, 204, 48, 12) for i in range(4)])
            else:
                lab = dd_anchor(b, f, 0, 0, DDW, value="Every 12 hours" if st == "Value updated" else "Every 6 hours", state=st)
                hits(b, f, [(0, 0, DDW, 48, 12)]); return lab
        return fn
    MH = 52 + 16 + 48 * 4 + 8
    V = [(f"Kind=Menu, State={s}", v(s), DDW, MH if s in ("Open", "Option pressed", "Disabled option", "Dismissing") else 48)
         for s in ("Closed", "Pressed", "Open", "Option pressed", "Disabled option", "Dismissing", "Value updated", "Disabled")]
    def sheetv(b, f):
        g = bsheet(b, f, FW + 32, 520, "Refresh every", scrim=True)
        for i, o_ in enumerate(DD_OPTS + ["Every 2 days", "Every week", "Never"]): radio_row(b, g, 56 + 52 * i, o_, 1 if i == 1 else 0)
        filled(b, g, 20, 56 + 52 * 7 + 8, FW - 8, "Done", t["text"], t["bg"])
        hits(b, g, [(0, 56 + 52 * i, FW + 32, 52, 0) for i in range(7)] + [(20, 56 + 52 * 7 + 8, FW - 8, 48, 24)])
    def legacy(b, f):
        R(b, f, 0, 0, DDW, 64, "#00000000", 0)
        T(b, f, "Refresh", 20, 12, 12, t["text"]); T(b, f, "Every 6 hours", 20, 32, 10, t["dim"])
        tonal(b, f, DDW - 90, 8, "Change"); hits(b, f, [(DDW - 90, 8, 82, 48, 16)])
    V += [("Kind=Bottom sheet, State=Open", sheetv, FW + 32, 520), ("Kind=Legacy cycle row, State=Closed", legacy, DDW, 64)]
    def open_(k): return lambda b, f: (dd_anchor(b, f, 16, 16, DDW, rot=k), dd_menu(b, f, DDW - 204, 68, 220, k=k))
    def roll(k): return lambda b, f: dd_anchor(b, f, 16, 20, DDW, roll=("Every 6 hours", "Every 12 hours", k))
    def sheet_in(k):
        def fn(b, f):
            g = bsheet(b, f, 380, 380, "Refresh every", k=k)
            for i, o_ in enumerate(DD_OPTS[:3]): radio_row(b, g, 56 + 52 * i, o_, 1 if i == 1 else 0, w=348)
            filled(b, g, 16, 56 + 52 * 3 + 8, 348, "Done", t["text"], t["bg"])
        return fn
    return dict(name="Dropdown", status="Design only, not in app",
        purpose="Pick one value from a list. Menu for 2–6 choices; bottom sheet for 7+ or rich rows. Replaces the cycle-on-tap rows (calendar refresh, voice, algorithm, units, page type).",
        props=["Kind: Menu, Bottom sheet, Legacy cycle row (current app)", "State: Closed, Pressed, Open, Option pressed, Disabled option, Dismissing, Value updated, Disabled", "Title, Value: text properties"],
        tokens=["anchor: title text, value text_dim, ▾ 18 text; pressed muted", "menu: surface card radius 20, padding 8, rows 48", "selected row: muted band + accent ✓", "disabled option: 38 %", "sheet: surface radius 28, scrim 0x60, Done is Filled"],
        code="Not in app. Legacy reference: calendars_view.rs:280-289 cycle row (3 / 6 / 12 / 24 h with \"Change\"). Menu rows reuse menu.rs row() metrics.",
        motion_doc=["Menu: scales from 0.9 at the anchor + fades, LIFT spring; rows rise in with a 20 ms stagger", "▾ rotates to ▴ with the open", "Sheet: slides up while the scrim fades in; exits the same way down", "Value updated: old value rolls up and out, new one rolls in (160 ms)"],
        variants=V, label_prop="Title",
        captions={V[0][0]: "Title, value in text_dim, ▾.", V[1][0]: "Anchor fills muted while held.", V[2][0]: "Menu grows from the anchor; ▴.", V[3][0]: "Row veiled 8 % while held.",
                  V[4][0]: "Unavailable row at 38 %.", V[5][0]: "Tap outside / back: fades and shrinks.", V[6][0]: "New value rolled in.", V[7][0]: "Whole row 38 %.",
                  V[8][0]: "7+ choices: radio rows, Done submits.", V[9][0]: "What ships today: tap Change to cycle."},
        themes=[V[0][0], V[2][0], V[8][0]],
        motion=[("Menu open · LIFT, scale 0.9 → 1, rows stagger", [("0 ms", open_(0.05), 380, 330), ("~90 ms", open_(0.5), 380, 330), ("~200 ms", open_(1), 380, 330)]),
                ("Value roll · 160 ms", [("0 ms", roll(0), 380, 88), ("80 ms", roll(0.5), 380, 88), ("160 ms", roll(1), 380, 88)]),
                ("Menu dismiss · fades + shrinks to 0.9", [("0 ms", open_(1), 380, 330), ("~60 ms", open_(0.5), 380, 330), ("120 ms · gone", open_(0.02), 380, 330)]),
                ("Sheet in · scrim 0x60", [("0 ms", sheet_in(0.05), 380, 380), ("~120 ms", sheet_in(0.6), 380, 380), ("~240 ms · settled", sheet_in(1), 380, 380)]),
                ("Sheet out · scrim fades", [("0 ms", sheet_in(1), 380, 380), ("~100 ms", sheet_in(0.5), 380, 380), ("~200 ms · gone", sheet_in(0.0), 380, 380)])])


CAL_W = 7 * 48 + 24


def cal_grid(b, f, x, y, sel=(17,), today=12, rng=None, pressed=None, disabled=(), dx=0.0, o=None, month="December 2026", first=2, ndays=31):
    g = b.frame("month", x + dx, y, 7 * 48, 6 * 48 + 24, "#00000000", parent=f, clip=False)
    if o is not None: op(b, g, o)
    for i, d in enumerate("SMTWTFS"): T(b, g, d, i * 48, 0, 10, t["dim"], w=48, align="center")
    for n in range(1, ndays + 1):
        c = (first + n - 1) % 7; r_ = (first + n - 1) // 7
        cx = c * 48 + 24; cy = 24 + r_ * 48 + 24
        if rng and rng[0] <= n <= rng[1]:
            lx = cx - (0 if n == rng[0] else 24); rx_ = cx + (0 if n == rng[1] else 24)
            if rx_ > lx: R(b, g, lx, cy - 20, rx_ - lx, 40, t["muted"], 0, name="range band")
        on = n in sel or (rng and n in rng)
        if on: b.ell(g, cx, cy, 20, t["accent"])
        elif n == today: b.ell(g, cx, cy, 20, "none", stroke=t["accent"], sw=1)
        if n == pressed: op(b, b.ell(g, cx, cy, 20, t["text"]), 0.12)
        lt = T(b, g, str(n), cx - 24, cy - 8, 12, t["bg"] if on else t["text"], w=48, align="center")
        if n in disabled: op(b, lt, 0.38)
    return g


def date_modal(b, f, mode="Calendar", **kw):
    R(b, f, 0, 0, CAL_W, 520 if mode == "Calendar" else 260, t["surface"], 28, name="sheet")
    T(b, f, "Select date", 24, 16, 10, t["dim"])
    T(b, f, kw.pop("head", "Thu, Dec 17"), 24, 32, 24, t["text"], font=K.SUBF)
    icon(b, f, "pencil" if mode == "Calendar" else "calendar", CAL_W - 36, 44, 20, t["text"])
    boxes = [(CAL_W - 60, 20, 48, 48, 24)]
    R(b, f, 0, 76, CAL_W, 1, t["muted"], 0)
    if mode == "Calendar":
        T(b, f, "December 2026 ▾", 24, 96, 12, t["text"])
        icon(b, f, "left", CAL_W - 84, 102, 14, t["text"]); icon(b, f, "right", CAL_W - 36, 102, 14, t["text"])
        boxes += [(CAL_W - 108, 78, 48, 48, 24), (CAL_W - 60, 78, 48, 48, 24)]
        if kw.pop("years", False):
            for i, yr in enumerate(range(2024, 2030)):
                cx = 12 + (i % 3) * 112; cy = 140 + (i // 3) * 56
                if yr == 2026: R(b, f, cx + 8, cy, 96, 36, t["accent"], 18)
                T(b, f, str(yr), cx + 8, cy + 10, 12, t["bg"] if yr == 2026 else t["text"], w=96, align="center")
        else:
            cal_grid(b, f, 12, 132, **kw)
            boxes += [(12 + c * 48, 156 + r_ * 48, 48, 48, 24) for r_ in range(5) for c in range(7)][:3]
    else:
        st = kw.pop("err", False)
        sheet_field(b, f, 24, 100, CAL_W - 48, "Error" if st else "Filled", "12/17/2026" if not st else "13/45/2026", ph="MM/DD/YYYY", helper="Invalid date")
        if st:
            pass
    by = (520 if mode == "Calendar" else 260) - 64
    T(b, f, "Cancel", CAL_W - 220, by + 16, 12, t["accent"], w=96, align="center")
    filled(b, f, CAL_W - 112, by, 96, "OK", t["text"], t["bg"])
    boxes += [(CAL_W - 220, by, 96, 48, 24), (CAL_W - 112, by, 96, 48, 24)]
    hits(b, f, boxes)


@board
def date_picker():
    def v(**kw): return lambda b, f: date_modal(b, f, **kw)
    V = [("Mode=Calendar, State=Selected", v(), CAL_W, 520), ("Mode=Calendar, State=Today", v(sel=(), head="Sat, Dec 12"), CAL_W, 520),
         ("Mode=Calendar, State=Day pressed", v(sel=(17,), pressed=22), CAL_W, 520), ("Mode=Calendar, State=Disabled days", v(disabled=tuple(range(1, 12))), CAL_W, 520),
         ("Mode=Range, State=Start middle end", v(sel=(), rng=(8, 15), head="Dec 8 – 15"), CAL_W, 520), ("Mode=Calendar, State=Year list", v(years=True), CAL_W, 520),
         ("Mode=Input, State=Filled", v(mode="Input"), CAL_W, 260), ("Mode=Input, State=Error", v(mode="Input", err=True), CAL_W, 260)]
    def closed(b, f):
        sheet_field(b, f, 0, 0, FW, "Filled", "Thu, Dec 17, 2026"); icon(b, f, "down", FW - 24, 24, 18, t["text"]); hits(b, f, [(0, 0, FW, 48, 12)])
    def docked(b, f):
        closed(b, f); R(b, f, 0, 56, CAL_W, 416, t["surface"], 16, stroke=t["muted"], sw=1); cal_grid(b, f, 12, 68)
        T(b, f, "Cancel", CAL_W - 220, 432, 12, t["accent"], w=96, align="center"); filled(b, f, CAL_W - 112, 416, 96, "OK", t["text"], t["bg"])
        hits(b, f, [(CAL_W - 220, 416, 96, 48, 24), (CAL_W - 112, 416, 96, 48, 24)])
    def slide(p): return lambda b, f: (cal_grid(b, f, 12, 16, dx=-CAL_W * p, o=1 - p), cal_grid(b, f, 12, 16, dx=CAL_W * (1 - p), o=p, sel=(), first=5, ndays=31))
    def grow(k): return lambda b, f: (b.ell(f, 60, 40, 20 * k, t["accent"]), T(b, f, "17", 36, 32, 12, t["bg"], w=48, align="center"))
    def sheet_in(k): return lambda b, f: (op(b, R(b, f, 0, 0, CAL_W + 40, 300, "#000000", 0), 0.376 * k), date_modal(b, b.frame("m", 20, 40 + 260 * (1 - k), CAL_W, 260, "#00000000", parent=f, clip=False), mode="Input"))
    def years(k):
        def fn(b, f):
            T(b, f, "December 2026 ▾", 24, 16, 12, t["text"])
            g = b.frame("years", 0, 48, CAL_W, 140 * k + 1, "#00000000", parent=f, clip=True); op(b, g, k)
            for i, yr in enumerate(range(2024, 2030)):
                cx = 12 + (i % 3) * 112; cy = 8 + (i // 3) * 56
                if yr == 2026: R(b, g, cx + 8, cy, 96, 36, t["accent"], 18)
                T(b, g, str(yr), cx + 8, cy + 10, 12, t["bg"] if yr == 2026 else t["text"], w=96, align="center")
        return fn
    return dict(name="Date picker", status="Design only, not in app",
        purpose="Pick a date for Lowdown reminders and events, and a date range for the Recordings filter. Material 3 layout in Tang colours.",
        props=["Mode: Calendar (modal), Input, Docked, Range", "State: Closed field, Open, Day pressed, Selected, Today, Disabled day, Range start / middle / end, Year list, Input error"],
        tokens=["sheet: surface radius 28", "today: 1 dp accent ring", "selected: accent fill, bg ink", "range: muted band", "disabled day: text_dim 38 %", "weekday labels: text_dim, Type::Details", "error: danger"],
        code="Not in app. Header date Type::H2; ◀ ▶ 48 hits; 7-column grid of 40 cells in 48 hits. Footer Cancel (text) + OK (Filled, visible submit).",
        motion_doc=["Month change: the grid slides ±width and crossfades (LIFT)", "Selection fill grows 0.6 → 1", "Year list expands from the month label", "Sheet slides in / out with the scrim"],
        notes=["[Guessing] cell 40, sheet radius 28 are Material 3 defaults adapted to Tang, not measured. Confirm with Design before code."],
        variants=V,
        captions={V[0][0]: "accent fill, bg ink on 17.", V[1][0]: "Today: 1 dp accent ring.", V[2][0]: "Pressed cell veil.", V[3][0]: "Past days at 38 %, not hit.",
                  V[4][0]: "Start, muted band, end.", V[5][0]: "Year list replaces the grid.", V[6][0]: "Type MM/DD/YYYY.", V[7][0]: "Invalid date: danger border + helper.",
                  "Closed field": "Field shows the date; tap opens the picker.", "Docked": "Grid under the field; Cancel / OK below."},
        extras=[("Closed field", closed, FW, 48), ("Docked", docked, CAL_W, 476)],
        themes=[V[0][0], V[4][0]],
        motion=[("Month change · slides ±width + crossfade", [("p = 0", slide(0), 7 * 48 + 24, 340), ("p = 0.5", slide(0.5), 7 * 48 + 24, 340), ("p = 1", slide(1), 7 * 48 + 24, 340)]),
                ("Selection fill · 0.6 → 1 · LIFT", [("0 ms", grow(0.6), 120, 80), ("~60 ms", grow(0.8), 120, 80), ("~120 ms", grow(1), 120, 80)]),
                ("Year list expands · 160 ms", [("0 ms", years(0.05), CAL_W, 200), ("80 ms", years(0.5), CAL_W, 200), ("160 ms", years(1), CAL_W, 200)]),
                ("Sheet in · scrim fades", [("0 ms", sheet_in(0.05), CAL_W + 40, 300), ("~120 ms", sheet_in(0.6), CAL_W + 40, 300), ("~240 ms · settled", sheet_in(1), CAL_W + 40, 300)]),
                ("Sheet out · scrim fades", [("0 ms", sheet_in(1), CAL_W + 40, 300), ("~100 ms", sheet_in(0.5), CAL_W + 40, 300), ("~200 ms · gone", sheet_in(0.0), CAL_W + 40, 300)])])


TP_W = 328


def tbox(b, f, x, y, val, active, w=96, h=80, err=False):
    R(b, f, x, y, w, h, t["accent"] if active else t["muted"], 8, stroke=t["danger"] if err else None, sw=2, name="box")
    T(b, f, val, x, y + h / 2 - 22, 34, t["bg"] if active else t["text"], font=K.SUBF, w=w, align="center")


def dial(b, f, cx, cy, ang=90.0, nums=range(1, 13), sel="3", k=1.0, o=None, inner=None, rad=100):
    g = b.frame("dial", cx - 128, cy - 128, 256, 256, "#00000000", parent=f, clip=False)
    if o is not None: op(b, g, o)
    b.ell(g, 128, 128, 128, t["muted"])
    a = math.radians(ang - 90)
    hx, hy = 128 + rad * math.cos(a), 128 + rad * math.sin(a)
    b.path(g, [(128, 128), (hx, hy)], t["accent"], 2); b.ell(g, 128, 128, 4, t["accent"]); b.ell(g, hx, hy, 24, t["accent"])
    def ring(ns, r0):
        for n in ns:      # each number sits at its clock position: hours n·30°, minutes (n/5)·30°, 12 / 00 at the top
            v_ = int(n); pos = (v_ / 5 if len(str(n)) == 2 and str(n).startswith(("0", "1", "2", "3", "4", "5")) and len(ns) == 12 and str(ns[0]) == "00" else v_) % 12
            aa = math.radians(pos * 30 - 90); rr = r0 * k
            T(b, g, str(n), 128 + rr * math.cos(aa) - 16, 128 + rr * math.sin(aa) - 8, 12 * k, t["bg"] if str(n) == sel else t["text"], w=32, align="center")
    ring(list(nums), 100)
    if inner: ring(list(inner), 64)
    return (cx - 128 + hx - 24, cy - 128 + hy - 24, 48, 48, 24)


def time_modal(b, f, mode="Dial", active="Hour", ang=90.0, ampm="PM", h24=False, err=False, numk=1.0, minute=False):
    H_ = 560 if mode == "Dial" else 280
    R(b, f, 0, 0, TP_W, H_, t["surface"], 28, name="sheet")
    T(b, f, "Select time" if mode == "Dial" else "Enter time", 24, 16, 10, t["dim"])
    bh = 80 if mode == "Dial" else 72
    tbox(b, f, 24, 40, "15" if h24 else "3", active == "Hour", h=bh)
    T(b, f, ":", 120, 40 + bh / 2 - 22, 34, t["text"], font=K.SUBF, w=24, align="center")
    tbox(b, f, 144, 40, "70" if err else "30", active == "Minute", h=bh, err=err)
    boxes = [(24, 40, 96, bh, 8), (144, 40, 96, bh, 8)]
    if not h24:
        R(b, f, 252, 40, 52, bh, "none", 8, stroke=t["dim"], sw=1)
        R(b, f, 252, 40 + (0 if ampm == "AM" else bh / 2), 52, bh / 2, t["accent"], (8, 8, 0, 0) if ampm == "AM" else (0, 0, 8, 8))
        T(b, f, "AM", 252, 40 + bh / 4 - 8, 12, t["bg"] if ampm == "AM" else t["text"], w=52, align="center"); T(b, f, "PM", 252, 40 + 3 * bh / 4 - 8, 12, t["bg"] if ampm == "PM" else t["text"], w=52, align="center")
        boxes.append((252, 40, 52, bh, 8))
    if err: T(b, f, "Minutes go up to 59.", 24, 40 + bh + 8, 10, t["danger"], w=TP_W - 48)
    if mode == "Dial":
        boxes.append(dial(b, f, TP_W / 2, 280, ang, nums=["00", "05", "10", "15", "20", "25", "30", "35", "40", "45", "50", "55"] if minute else range(1, 13), sel="30" if minute else ("15" if h24 else "3"), k=numk,
                          inner=["13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "00"] if h24 else None, rad=64 if h24 else 100))
    by = H_ - 64
    icon(b, f, "keyboard" if mode == "Dial" else "clock", 36, by + 24, 20, t["text"])
    T(b, f, "Cancel", TP_W - 208, by + 16, 12, t["accent"], w=88, align="center")
    filled(b, f, TP_W - 112, by, 96, "OK", t["text"], t["bg"])
    boxes += [(12, by, 48, 48, 24), (TP_W - 208, by, 88, 48, 24), (TP_W - 112, by, 96, 48, 24)]
    hits(b, f, boxes)


@board
def time_picker():
    def v(**kw): return lambda b, f: time_modal(b, f, **kw)
    V = [("Mode=Dial, State=Hour active", v(), TP_W, 560), ("Mode=Dial, State=Minute active", v(active="Minute", ang=180, minute=True), TP_W, 560),
         ("Mode=Dial, State=Dragging", v(ang=105), TP_W, 560), ("Mode=Dial, State=AM", v(ampm="AM"), TP_W, 560),
         ("Mode=24h, State=Hour active", v(h24=True, ang=90), TP_W, 560),
         ("Mode=Input, State=Default", v(mode="Input"), TP_W, 280), ("Mode=Input, State=Invalid", v(mode="Input", err=True, active="Minute"), TP_W, 280)]
    def closed(b, f): sheet_field(b, f, 0, 0, FW, "Filled", "3:30 PM"); hits(b, f, [(0, 0, FW, 48, 12)])
    def rot(a): return lambda b, f: dial(b, f, 148, 148, a)
    def swap(k): return lambda b, f: (dial(b, f, 148, 148, 90, k=1 - 0.1 * k, o=1 - k), dial(b, f, 148, 148, 180, nums=["00", "05", "10", "15", "20", "25", "30", "35", "40", "45", "50", "55"], sel="30", k=0.9 + 0.1 * k, o=k))
    def boxx(k):
        def fn(b, f):
            for x_, val, a_ in ((20, "3", 1 - k), (140, "30", k)):    # accent fill and bg ink fade in together over the muted box
                R(b, f, x_, 20, 96, 80, t["muted"], 8)
                if a_ > 0: op(b, R(b, f, x_, 20, 96, 80, t["accent"], 8), a_)
                if a_ < 1: op(b, T(b, f, val, x_, 38, 34, t["text"], font=K.SUBF, w=96, align="center"), 1 - a_)
                if a_ > 0: op(b, T(b, f, val, x_, 38, 34, t["bg"], font=K.SUBF, w=96, align="center"), a_)
        return fn
    return dict(name="Time picker", status="Design only, not in app",
        purpose="Pick a time for reminders, quiet hours and alarms. Material 3 layout in Tang colours. lowdown.rs:63 only reads alarms today.",
        props=["Mode: Dial, Input, 24h (no AM/PM)", "State: Hour active, Minute active, Dragging, Snapped, AM / PM, Input invalid, Closed field"],
        tokens=["active box: accent fill, bg ink", "inactive box: muted", "dial: muted, hand + 48 selector accent, 2 dp track", "AM/PM selected: accent fill, bg ink", "error: danger"],
        code="Not in app. Boxes 96×80 radius 8, value Type::H1; AM/PM 52×80; dial 256; input boxes 96×72. Footer: mode toggle (48 icon button), Cancel, OK (Filled).",
        motion_doc=["Hand rotates on the LIFT spring; snaps to the nearest value on release", "Hour → minute: numbers crossfade and scale 0.9 → 1", "Box selection crossfades 120 ms"],
        notes=["[Guessing] boxes 96×80, dial 256 are M3 defaults adapted to Tang, not measured. Confirm with Design."],
        variants=V,
        captions={V[0][0]: "Hour box accent; hand on 3.", V[1][0]: "Minute numbers on the dial.", V[2][0]: "Hand follows the finger.", V[3][0]: "AM selected: accent, bg ink.",
                  V[4][0]: "No AM/PM; inner ring 13–00, hand on 15.", V[5][0]: "Two 96×72 fields.", V[6][0]: "Minute 70: danger border on minutes + literal helper.",
                  "Closed field": "Field shows the time; tap opens the dial.", "Snapped": "Hand settled on 3 after release."},
        extras=[("Closed field", closed, FW, 48), ("Snapped", lambda b, f: dial(b, f, 148, 148, 90), 296, 296)],
        themes=[V[0][0], V[5][0]],
        motion=[("Hand · LIFT spring, snap", [("drag", rot(105), 296, 296), ("release", rot(96), 296, 296), ("snapped", rot(90), 296, 296)]),
                ("Hour → minute · crossfade, scale 0.9 → 1", [("0", swap(0), 296, 296), ("0.5", swap(0.5), 296, 296), ("1", swap(1), 296, 296)]),
                ("Box selection · 120 ms", [("0 ms", boxx(0), 256, 120), ("60 ms", boxx(0.5), 256, 120), ("120 ms", boxx(1), 256, 120)])])


@board
def sheet_picker():
    SW_ = FW + 32
    def theme_rows(g, sel=0, lift=None):
        for i, n in enumerate(("Tang", "Stone", "Wood", "Steel")):
            swatch_card(b_[0], g, 20 + (i % 2) * 170, 56 + (i // 2) * 60, n, sel=i == sel)
        filled(b_[0], g, 20, 200, SW_ - 40, "Next background", t["muted"], t["text"])
    b_ = [None]
    def v(kind, k=1.0, sel=0, lift=False):
        def fn(b, f):
            b_[0] = b
            g = bsheet(b, f, SW_, 340, {"Theme": "Theme", "Calendar": "Add a calendar", "Widgets": "Widgets", "Icons": "Icons"}[kind], k=k)
            if kind == "Theme": theme_rows(g, sel)
            elif kind == "Calendar":
                for i, n in enumerate(("Google", "iCloud", "Proton Calendar", "iCal link")): radio_row(b, g, 56 + 52 * i, n, 1 if i == sel else 0, t["muted"] if i == sel else None, w=SW_)
            elif kind == "Widgets":
                for i, n in enumerate(("Clock", "Weather", "Lowdown")):
                    yy = 56 + 72 * i - (8 if lift and i == 1 else 0)
                    R(b, g, 20, yy, SW_ - 40, 64, t["bg"], 16, stroke=t["accent"] if lift and i == 1 else t["muted"], sw=2, shadow=(t["accent"], 4, 4) if lift and i == 1 else None)
                    T(b, g, n, 36, yy + 24, 12, t["text"])
            else:
                for i in range(8):
                    if i == sel: R(b, g, 20 + (i % 4) * 92 - 24, 56 + (i // 4) * 88 - 8, 96, 64, t["muted"], 12, name="selected tile")
                    b.shape(g, 20 + (i % 4) * 92, 56 + (i // 4) * 88, 48, ("Squircle", "Round", "Bevel", "Notch", "Scoop", "Leaf", "Circle", "Square")[i], t["accent"])
            hits(b, g, [(20, 56, SW_ - 40, 48, 12)])
        return fn
    V = [("Kind=Theme, State=Open", v("Theme"), SW_, 340), ("Kind=Theme, State=Selected", v("Theme", sel=2), SW_, 340), ("Kind=Calendar, State=Open", v("Calendar"), SW_, 340),
         ("Kind=Widgets, State=Long-press lift", v("Widgets", lift=True), SW_, 340), ("Kind=Icons, State=Open", v("Icons", sel=5), SW_, 340),
         ("Kind=Theme, State=Opening", v("Theme", k=0.45), SW_, 340), ("Kind=Theme, State=Closing", v("Theme", k=0.3), SW_, 340)]
    def inn(k): return v("Calendar", k=k)
    return dict(name="Bottom-sheet picker", status="In app",
        purpose="The generic sheet that hosts a picker: theme, calendar provider, widgets, icons. Parent of the Dropdown bottom sheet and the swatch pickers.",
        props=["Kind: Theme, Calendar, Widgets, Icons", "State: Opening, Open, Selected, Long-press lift (widgets), Closing"],
        tokens=["sheet: surface radius 28, drag handle text_dim", "scrim: black 0x60", "selected: muted row / text ring / muted tile (icons)", "shape previews: accent", "lift: accent border + accent hard shadow"],
        code="edit_view.rs:757 sheet(), :840 theme_picker; CalScreen::Pick; widget picker. Title Righteous 18.",
        motion_doc=["fx layer slides up while the scrim fades in; exit slides down while it fades out (never a cut)", "Widget lift: rises 8 with an accent shadow (LIFT)"],
        variants=V, label_prop=None,
        captions={V[0][0]: "Swatch cards + Next background.", V[1][0]: "Wood selected: text ring on muted.", V[2][0]: "Provider radio rows.", V[3][0]: "Weather lifted to drag.",
                  V[4][0]: "Shapes in accent; Leaf on a muted tile.", V[5][0]: "Sliding up, scrim 45 %.", V[6][0]: "Sliding down, scrim fading."},
        themes=[V[0][0], V[2][0]],
        motion=[("Open · slides up with the scrim", [("0 ms", inn(0.05), SW_, 340), ("~120 ms", inn(0.6), SW_, 340), ("~240 ms · settled", inn(1), SW_, 340)]),
                ("Close · slides down while the scrim fades", [("0 ms", inn(1), SW_, 340), ("~100 ms", inn(0.5), SW_, 340), ("~200 ms · gone", inn(0.0), SW_, 340)])])


def scrub(b, f, w, pos=0.4, knob=True, drag=False, sweep=None):
    n = 54; bw = (w - 32) / n
    for i in range(n):
        hgt = 6 + 26 * abs(math.sin(i * 0.7) * math.cos(i * 0.23))
        played = (i + 0.5) / n <= (sweep if sweep is not None else pos)
        rb = R(b, f, 16 + i * bw + bw * 0.2, 32 - hgt / 2, bw * 0.6, hgt, t["accent"] if played else t["dim"], 1.5)
        if not played: op(b, rb, 0.45)
    kx = 16 + (w - 32) * pos
    if knob:
        if drag: op(b, b.ell(f, kx, 32, 16, t["accent"]), 0.2)
        b.ell(f, kx, 32, 8, t["accent"] if not drag else t["text"])
    return kx


@board
def rec_scrub():
    SW_ = FW
    def v(st, pos):
        def fn(b, f):
            kx = scrub(b, f, SW_, pos, drag=st == "Scrubbing")
            T(b, f, {"Playing": "0:52 / 2:10", "Scrubbing": "1:18 — polling paused", "Released": "1:18 · seeks once", "Tap-to-seek": "Tapped 1:44"}[st], 16, 60, 10, t["dim"])
            hits(b, f, [(16, 8, SW_ - 32, 48, 0)])   # the whole waveform strip is the hit (rec_view.rs hit(0, 8): 32 + 2×8)
        return fn
    V = [(f"State={s}", v(s, p), SW_, 80) for s, p in (("Playing", 0.4), ("Scrubbing", 0.6), ("Released", 0.6), ("Tap-to-seek", 0.8))]
    def sweep(p): return lambda b, f: scrub(b, f, SW_, p)
    def halo(k):
        def fn(b, f):
            scrub(b, f, SW_, 0.6, knob=False)
            kx = 16 + (SW_ - 32) * 0.6
            if k > 0: op(b, b.ell(f, kx, 32, 16, t["accent"]), 0.2 * k)
            b.ell(f, kx, 32, 8, t["text"] if k >= 0.5 else t["accent"])
        return fn
    def tap(p):
        def fn(b, f):
            kx = scrub(b, f, SW_, 0.4 + 0.4 * p, sweep=0.4 + 0.4 * p)
            if p < 1: op(b, b.ell(f, 16 + (SW_ - 32) * 0.8, 32, 20, t["text"]), 0.12 * (1 - p))
        return fn
    return dict(name="Recording scrub", status="In app",
        purpose="Seek within a recording by dragging along its waveform. Played bars are accent.",
        props=["State: Playing, Scrubbing, Released, Tap-to-seek"],
        tokens=["played bars: accent", "unplayed bars: text_dim at 45 % (muted is too faint on Tang Dark)", "knob: accent (text while dragging, 20 % accent halo)", "time readout: text_dim"],
        code="rec_view.rs:574-590. 54 bars, radius 1.5, knob 16 (radius 8). Polling paused while scrubbing; seeks once on release.",
        motion_doc=["Played bars sweep to accent as the knob passes (per-bar 80 ms crossfade)", "Knob halo fades in 100 ms on touch"],
        notes=["The knob is a 16 dp visual; the touch target is the whole waveform strip, 48 tall (rec_view.rs hit(0, 8))."],
        variants=V,
        captions={V[0][0]: "Bars up to the knob in accent.", V[1][0]: "Halo; polling paused.", V[2][0]: "Seeks once.", V[3][0]: "Tap anywhere jumps the knob."},
        themes=[V[0][0], V[1][0]],
        motion=[("Sweep · bars turn accent as the knob passes (80 ms per bar)", [("0 ms", sweep(0.4), SW_, 72), ("~400 ms", sweep(0.55), SW_, 72), ("~800 ms", sweep(0.7), SW_, 72)]),
                ("Touch · halo fades in 100 ms", [("0 ms", halo(0), SW_, 72), ("50 ms", halo(0.5), SW_, 72), ("100 ms", halo(1), SW_, 72)]),
                ("Release · halo fades out 100 ms, one seek", [("0 ms", halo(1), SW_, 72), ("50 ms", halo(0.5), SW_, 72), ("100 ms", halo(0), SW_, 72)]),
                ("Tap-to-seek · knob glides 160 ms, bars sweep", [("0 ms", tap(0), SW_, 72), ("80 ms", tap(0.5), SW_, 72), ("160 ms", tap(1), SW_, 72)])])


@board
def unresolved():
    rows = ["[Certain] Resolved 2026-12-03: hit areas are 48 (slider strip raised in code, scrub hit is the 48 strip, feed field 48 on tf-boxed); danger label is literal (\"Delete\"); toggle and segmented redrawn from code metrics in build.py.",
            "[Certain] Button pressed / disabled / busy states: tang-ui Button lands on branch fix-button (audit fix); until it merges these are design proposals.",
            "[Certain] Picker sizes are Tang's: cell 40, boxes 96×80, dial 256 (Design decision 2026-12-03; started from M3 defaults)."]
    def card(b, f):
        R(b, f, 0, 0, 760, 56 * len(rows) + 16, t["surface"], 16, stroke=t["danger"], sw=2)
        for i, r_ in enumerate(rows):
            b.ell(f, 24, 32 + 56 * i, 6, t["danger"]); T(b, f, r_, 40, 22 + 56 * i, 12, t["text"], w=700)
    return dict(name="Unresolved items", status="Open items",
        purpose="Open questions carried from the spec. Each also sits on its board.",
        props=["—"], tokens=["danger marks"], code="See the boards: Slider, Text field, Recording scrub, Button, Toggle switch, Tabs, Date picker, Time picker.",
        variants=[("Kind=List", card, 760, 56 * len(rows) + 16)], captions={}, skip_states=("Kind=List",), themes=["Kind=List"])



# =====================================================================================
# E. Tabs
# =====================================================================================
def popup_tabs():
    W_ = 224
    def v(st):
        def fn(b, f):
            seg_pill(b, f, 0, 12, W_, 1 if st == "Permissions" else 0, pressed=1 if st == "Pressed" else None,
                     focused=st == "Focused", disabled=st == "Disabled")
            hits(b, f, [(2, 0, 110, 48, 0), (112, 0, 110, 48, 0)])
        return fn
    V = [(f"Selected={'Permissions' if s == 'Permissions' else 'Actions'}, State={'Default' if s in ('Actions', 'Permissions') else s}", v(s), W_, 48)
         for s in ("Actions", "Permissions", "Pressed", "Focused", "Disabled")]
    def card(p, lst=None):
        def fn(b, f):
            R(b, f, 8, 8, 256, 220, t["surface"], 20)
            T(b, f, "Maps", 24, 22, 16, t["text"], font=K.SUBF)
            seg_pill(b, f, 24, 56, W_, 1, p, 0)
            g = b.frame("list", 24, 90, W_, 130, "#00000000", parent=f, clip=True)
            off = 16 * (1 - p)
            a = b.frame("actions", -16 * p, 0, W_, 130, "#00000000", parent=g, clip=False); op(b, a, max(0.0, 1 - p / 0.4))
            for i, r_ in enumerate(("Directions home", "Share location")): T(b, a, r_, 0, 14 + 40 * i, 12, t["text"])
            n = b.frame("permissions", off, 0, W_, 130, "#00000000", parent=g, clip=False); op(b, n, max(0.0, (p - 0.4) / 0.6))
            for i, r_ in enumerate(("Location", "Camera")):
                T(b, n, r_, 0, 14 + 40 * i, 12, t["text"]); switch(b, n, W_ - 36, 12 + 40 * i, 1 if i == 0 else 0)
        return fn
    return dict(name="Popup tab band", status="In app",
        purpose="The two icon tabs on the long-press card: bolt = Actions, shield = Permissions. Icon-only; a11y names say the words.",
        props=["Selected: Actions, Permissions", "State: Default, Pressed, Focused, Disabled (design only)"],
        tokens=["track: muted", "selected pill: text; glyph bg", "unselected glyph: text", "pressed: glyph 0.7 opacity", "focus ring: accent"],
        code="ui.rs ~L10045 menu_tabs; ui/menu.rs:48-52 TABS 34, TABS_H 24, TAB_INSET 2, TABS_GAP 10, TAB_GLYPH 18; :315 TAB_SLIDE 16. Hits 48 tall, ending at the strip's bottom edge. a11y tab(\"Actions\", 1, 2). Disabled has no code state: design only.",
        motion_doc=["Pill slides on LIFT, stretching ×(1 + 0.4 sin πp); a re-tap mid-switch starts from the pill's current spot", "List slides 16 dp and fades through: the old list is gone by 40 %, the new one fades in after (no overprint)", "New glyph plays its moment (bolt zaps, shield nods)"],
        variants=V,
        captions={V[0][0]: "Bolt in a text pill.", V[1][0]: "Shield selected.", V[2][0]: "Held tab glyph at 0.7.", V[3][0]: "2 dp accent ring around the band.", V[4][0]: "Design only: 38 %."},
        themes=[V[0][0], V[1][0]],
        motion=[("Actions → Permissions · LIFT (~240 ms), list slides 16", [("0 ms", card(0), 272, 236), ("~60 ms", card(0.25), 272, 236), ("~120 ms · ×1.4", card(0.5), 272, 236), ("~240 ms", card(1), 272, 236)])])


TABW = 120


def tab_item(b, f, x, y, label, typ="Primary", content="Label", state="Unselected", w=TABW, ind=True):
    H_ = 64 if content == "Both" else 48
    sel = state in ("Selected", "Focused")
    ink = t["accent"] if sel and typ == "Primary" else (t["text"] if sel else t["dim"])
    g = b.frame("tab", x, y, w, H_, "#00000000", parent=f, clip=False)
    if state == "Disabled": op(b, g, 0.38)
    if state == "Pressed": R(b, g, 0, 0, w, H_, t["muted"], 0, name="pressed")
    if state == "Focused": R(b, g, 4, 4, w - 8, H_ - 8, "none", 8, stroke=t["accent"], sw=2, name="focus ring")
    lab = None
    if content == "Icon": icon(b, g, "mic", w / 2, H_ / 2, 24, ink)
    elif content == "Both":
        icon(b, g, "mic", w / 2, 20, 24, ink); lab = T(b, g, label, 0, 38, 12, ink, w=w, align="center", name="Label")
    else: lab = T(b, g, label, 0, label_y(H_ / 2, 12), 12, ink, w=w, align="center", name="Label")
    if sel and ind:
        if typ == "Primary": R(b, g, w / 2 - 24, H_ - 3, 48, 3, t["accent"], (3, 3, 0, 0), name="indicator")
        else: R(b, g, 0, H_ - 2, w, 2, t["text"], 0, name="indicator")
    return lab


def tabs_board():
    def v(typ, content, st):
        def fn(b, f):
            lab = tab_item(b, f, 0, 0, "Calls", typ, content, st)
            hits(b, f, [(0, 0, TABW, 64 if content == "Both" else 48, 0)]); return lab
        return fn
    combos = [("Primary", "Label", s) for s in ("Selected", "Unselected", "Pressed", "Focused", "Disabled")] + \
             [("Primary", "Icon", "Selected"), ("Primary", "Both", "Selected"), ("Secondary", "Label", "Selected"), ("Secondary", "Label", "Unselected"), ("Secondary", "Both", "Selected"),
              ("Secondary", "Label", "Pressed"), ("Secondary", "Label", "Focused"), ("Secondary", "Label", "Disabled")]
    V = [(f"Type={a}, Content={c}, State={s}", v(a, c, s), TABW, 64 if c == "Both" else 48) for a, c, s in combos]
    LB = ("Calls", "Notes", "Voice")
    def bar(typ, sel=0, slide=None, content="Label"):
        def fn(b, f, y=0):
            H_ = 64 if content == "Both" else 48
            for i, l in enumerate(LB): tab_item(b, f, i * TABW, y, l, typ, content, "Selected" if (i == sel and slide is None) else "Unselected", ind=slide is None)
            R(b, f, 0, y + H_ - 1, 3 * TABW, 1, t["muted"], 0, name="divider")
            if slide is not None:
                a, c_, p = slide; st = 1 + 0.4 * math.sin(math.pi * p)
                cx = (a + (c_ - a) * p) * TABW + TABW / 2
                iw = (48 if typ == "Primary" else TABW) * st
                R(b, f, cx - iw / 2, y + H_ - (3 if typ == "Primary" else 2), iw, 3 if typ == "Primary" else 2, t["accent"] if typ == "Primary" else t["text"], (3, 3, 0, 0) if typ == "Primary" else 0, name="indicator")
                for i, l in enumerate(LB):
                    if i == (c_ if p >= 0.5 else a): tab_item(b, f, i * TABW, y, l, typ, content, "Selected", ind=False)
        return fn
    return dict(name="Tabs", status="Design only, not in app",
        purpose="Page or segment tabs across the top of a page (e.g. Recordings: Calls / Notes / Voice). Primary switches whole pages; Secondary splits one page's content.",
        props=["Type: Primary (accent label + 3 dp indicator under the content), Secondary (text label + 2 dp full-width line)", "Content: Label, Icon, Both (icon over label, 64 tall)", "State: Selected, Unselected, Pressed, Focused, Disabled", "Label: text property (literal)"],
        tokens=["primary selected: accent ink + accent indicator", "secondary selected: text ink + text line", "unselected: text_dim", "pressed: muted", "focus ring: accent", "divider: muted 1 dp", "disabled: 38 %"],
        code="Not in app (the only tabs in app are the popup tab band). Tab 120 wide here; height 48 (64 with icon + label); indicator 48 × 3 radius 3 top (primary), full width × 2 (secondary).",
        motion_doc=["Indicator slides on the LIFT spring and stretches ×(1 + 0.4 sin πp); the old label fades to text_dim as the new one takes the ink at the halfway point", "Page content slides 16 dp and crossfades (as TAB_SLIDE)"],
        variants=V, label_prop="Label",
        captions={V[0][0]: "accent label, 3 dp indicator.", V[1][0]: "text_dim label.", V[2][0]: "muted while held.", V[3][0]: "accent ring, inset 4.", V[4][0]: "38 %, not hit.",
                  V[5][0]: "Icon only; a11y says the word.", V[6][0]: "Icon over label, 64 tall.", V[7][0]: "text label, 2 dp full-width line.", V[8][0]: "text_dim.", V[9][0]: "Secondary, icon + label.", V[10][0]: "muted while held.", V[11][0]: "accent ring, inset 4; text line.", V[12][0]: "38 %, not hit."},
        extras=[("Primary bar", bar("Primary"), 3 * TABW, 48), ("Secondary bar", bar("Secondary", 1), 3 * TABW, 48), ("Primary bar · icon + label", bar("Primary", 2, content="Both"), 3 * TABW, 64)],
        themes=[V[0][0], V[1][0], V[2][0], V[3][0], V[4][0], V[7][0], V[10][0], V[11][0]],
        motion=[("Primary indicator slide · LIFT", [("0 ms", lambda b, f: bar("Primary", slide=(0, 2, 0))(b, f, 20), 3 * TABW, 88), ("~120 ms · ×1.4", lambda b, f: bar("Primary", slide=(0, 2, 0.5))(b, f, 20), 3 * TABW, 88), ("~240 ms", lambda b, f: bar("Primary", slide=(0, 2, 1))(b, f, 20), 3 * TABW, 88)]),
                ("Secondary line slide · LIFT", [("0 ms", lambda b, f: bar("Secondary", slide=(0, 1, 0))(b, f, 20), 3 * TABW, 88), ("~120 ms · ×1.4", lambda b, f: bar("Secondary", slide=(0, 1, 0.5))(b, f, 20), 3 * TABW, 88), ("~240 ms", lambda b, f: bar("Secondary", slide=(0, 1, 1))(b, f, 20), 3 * TABW, 88)]),
                ("Page content · slides 16 dp and fades through", [(l_, (lambda p: lambda b, f: (bar("Primary", 0 if p < 0.5 else 2)(b, f, 8),
                    op(b, T(b, f, "Call · 12:40\nCall · 09:15", 16 - 16 * p, 72, 12, t["text"], w=300), max(0.0, 1 - p / 0.4)) if p < 0.4 else None,
                    op(b, T(b, f, "Voice note · 2:10\nVoice note · 0:42", 16 + 16 * (1 - p), 72, 12, t["text"], w=300), max(0.0, (p - 0.4) / 0.6)) if p > 0.4 else None))(p_), 3 * TABW, 120)
                    for l_, p_ in (("0 ms", 0.0), ("~60 ms", 0.25), ("~150 ms", 0.65), ("~240 ms", 1.0))])])


def scroll_tabs():
    LBS = ("All", "Contacts", "Unknown", "Long calls", "Voice notes", "Starred", "Trash")
    VW = FW
    def tw(l): return 32 + len(l) * 7.2
    def row(off, sel=1, fade_l=None, fade_r=True, slide=None):
        def fn(b, f, y=0):
            g = b.frame("viewport", 0, y, VW, 48, "#00000000", parent=f, clip=True)
            x = 16 - off; boxes = []
            for i, l in enumerate(LBS):
                w = tw(l); boxes.append((x, w))
                st = "Selected" if (i == sel and slide is None) else "Unselected"
                tab_item(b, g, x, 0, l, "Primary", "Label", st, w=w, ind=slide is None)
                x += w
            if slide is not None:
                a, c_, p = slide; (xa, wa), (xc, wc) = boxes[a], boxes[c_]
                cx = xa + wa / 2 + (xc + wc / 2 - xa - wa / 2) * p; iw = 48 * (1 + 0.4 * math.sin(math.pi * p))
                R(b, g, cx - iw / 2, 45, iw, 3, t["accent"], (3, 3, 0, 0), name="indicator")
            R(b, g, 0, 47, VW, 1, t["muted"], 0, name="divider")
            for side, on_ in (("L", fade_l if fade_l is not None else off > 0), ("R", fade_r)):
                if not on_: continue
                for j, a_ in enumerate((0.95, 0.8, 0.6, 0.4, 0.2)):   # 5 stepped bg strips (bound to bg) read as a gradient
                    x_ = j * 6 if side == "L" else VW - (j + 1) * 6
                    op(b, R(b, g, x_, 0, 6, 46, t["bg"], 0, name=f"edge fade {side} {int(a_ * 100)} %"), a_)
        return fn
    total = 16 + sum(tw(l) for l in LBS) + 16
    mx = total - VW
    def v(off, sel, fr):
        def fn(b, f): row(off, sel, fade_r=fr)(b, f); hits(b, f, [(16 - off + sum(tw(l) for l in LBS[:i]), 0, tw(LBS[i]), 48, 0) for i in range(len(LBS)) if 0 <= 16 - off + sum(tw(l) for l in LBS[:i]) and 16 - off + sum(tw(l) for l in LBS[:i + 1]) <= VW])
        return fn
    V = [("Scroll=Start", v(0, 1, True), VW, 48), ("Scroll=Middle", v(mx / 2, 3, True), VW, 48), ("Scroll=End", v(mx, 6, False), VW, 48)]
    return dict(name="Scrollable tab row", status="Design only, not in app",
        purpose="When tabs don't fit the width: the row scrolls sideways, each tab is as wide as its label, and edges fade to show there is more.",
        props=["Scroll: Start, Middle, End", "Tabs: Tabs (Primary, Label) instances, width = label + 32"],
        tokens=["as Tabs (Primary)", "edge fades: bg, 30 wide, 95 → 20 % (stepped)", "divider: muted"],
        code="Not in app. Leading inset 16; tab padding 16 each side; 48 tall. Tapping a partly hidden tab scrolls it fully into view (as chip_row.rs scroll-into-view).",
        motion_doc=["Tap a tab near the edge: the indicator slides (LIFT) while the row scrolls it into view together", "Overscroll at an end: rubber-band, never a hard stop"],
        variants=V,
        captions={V[0][0]: "Right edge fades: more to the right.", V[1][0]: "Both edges fade.", V[2][0]: "Left edge fades only. Pressed / Focused / Disabled tabs are the Tabs board states."},
        themes=[V[0][0], V[2][0]],
        motion=[("Tap Long calls · indicator slides while the row scrolls", [("0 ms", lambda b, f: row(0, slide=(1, 3, 0))(b, f, 20), VW, 88), ("~120 ms · ×1.4", lambda b, f: row(mx * 0.25, slide=(1, 3, 0.5))(b, f, 20), VW, 88), ("~240 ms · LIFT settled", lambda b, f: row(mx * 0.5, slide=(1, 3, 1), fade_l=True)(b, f, 20), VW, 88)]),
                ("Overscroll at the end · rubber-band 8 dp, springs back", [("0 ms", lambda b, f: row(mx, 6, fade_r=False)(b, f, 20), VW, 88), ("~80 ms · +8", lambda b, f: row(mx + 8, 6, fade_r=False)(b, f, 20), VW, 88), ("~240 ms", lambda b, f: row(mx, 6, fade_r=False)(b, f, 20), VW, 88)])])


@board
def tabs_unified():
    """One Tabs component: Primary / Secondary underline tabs, the icon Pill (popup tab band) and
    Segmented (Dock rows); scrolling rows and every motion strip folded in from the old boards."""
    T_, P_, S_, R_ = tabs_board(), popup_tabs(), segmented_board(), scroll_tabs()
    V = [("Style=" + n.split("Type=")[1], fn, w, h) for n, fn, w, h in T_["variants"]]
    V += [(n.replace("Selected=Actions, State=", "Style=Pill, Content=Icon, State=").replace("Selected=Permissions, State=Default", "Style=Pill, Content=Icon, State=Second"), fn, w, h)
          for n, fn, w, h in P_["variants"]]
    seg = [x for x in S_["variants"] if x[0].startswith("Kind=Outlined number")]
    V += [(f"Style=Segmented, Content=Number, State=Selected {i + 1}", fn, w, h) for i, (n, fn, w, h) in enumerate(seg)]
    V = [(n.replace("Content=Label, State=", "Content=Label, State=").replace(", State=Default", ", State=Selected"), fn, w, h) for n, fn, w, h in V]
    cap = {}
    for src, vs in ((T_, T_["variants"]), (P_, P_["variants"]), (S_, seg)):
        for (on, *_), (nn, *_) in zip(vs, [v for v in V if any(v[1] is x[1] for x in vs)]): cap[nn] = src["captions"].get(on, "")
    ex = [("Scrollable · " + n.split("=")[1], fn, w, h) for n, fn, w, h in R_["variants"]] + T_["extras"] + [("Pill sliding · ×1.4",) + tuple(S_["extras"][0][1:])]
    for n, *_ in R_["variants"]: cap["Scrollable · " + n.split("=")[1]] = R_["captions"][n]
    cap.update({k: v for k, v in S_["captions"].items() if k.startswith("Pill")})
    names = [v[0] for v in V]
    def pick(*keys): return [n for n in names if all(k in n for k in keys)][:1]
    return dict(name="Tabs", status="In app, design differs",
        purpose="Switch between views or values in place. Primary switches whole pages; Secondary splits one page; Pill is the long-press card's icon tabs (Actions / Permissions); Segmented picks a small number (Dock rows 1 / 2 / 3). Rows that overflow scroll sideways with faded edges.",
        props=["Style: Primary, Secondary, Pill, Segmented", "Content: Label, Icon, Both (icon over label, 64 tall), Number (Segmented)", "State: Selected, Unselected, Pressed, Focused, Disabled; Pill: Second (other tab selected); Segmented: Selected 1–3", "Scroll (rows wider than the screen): Start, Middle, End", "Label: text property (literal); Pill is icon-only, a11y says the word"],
        tokens=["primary selected: accent ink + 3 dp accent indicator", "secondary selected: text ink + 2 dp text line", "pill: track muted, selected pill text, glyph bg", "segmented: 2 dp text border, selected fill accent, label bg", "unselected: text_dim (pill/segmented glyph: text)", "pressed: muted (pill: glyph 0.7)", "focus ring: accent", "divider: muted 1 dp", "edge fades: bg, 30 wide, 95 → 20 %", "disabled: 38 %"],
        code="Pill: ui.rs menu_tabs, ui/menu.rs TABS_H 24, TAB_INSET 2, TAB_GLYPH 18, TAB_SLIDE 16, hits 48. Segmented: ui.rs dock rows, segments 48×48, container radius 12, 2 dp border, ends radius 10. Primary / Secondary / scrolling: design only (tab 120 here, 48 tall, 64 with icon + label; scrolling tab = label + 32, leading inset 16).",
        motion_doc=["Selection moves on the LIFT spring and stretches ×(1 + 0.4 sin πp): the underline indicator, the pill, alike; a re-tap mid-switch starts from the current spot",
                    "Labels / glyphs take the ink at the halfway point; Segmented: accent fill crossfades in, label flips to bg at half",
                    "Content under the tabs slides 16 dp and fades through (old gone by 40 %, new fades in after)",
                    "Pill: the new glyph plays its moment (bolt zaps, shield nods)",
                    "Scrolling row: tapping a part-hidden tab scrolls it into view while the indicator slides; overscroll rubber-bands",
                    "Reduce motion: state changes only"],
        notes=["Merged from Popup tab band, Tabs, Scrollable tab row and Segmented control (2026-12-03): one component, four styles."],
        variants=V, label_prop="Label",
        captions=cap,
        extras=ex,
        themes=pick("Primary", "Label, State=Selected") + pick("Secondary", "Label, State=Selected") + pick("Pill", "State=Selected") + pick("Segmented", "Selected 2"),
        motion=T_["motion"] + P_["motion"] + S_["motion"] + R_["motion"])


# =====================================================================================
def run(only=None, export_dir=None):
    pid = ensure_page()
    L.cmd("page.select", {"id": pid})
    order = [fn for fn in BOARDS if fn is not unresolved] + [unresolved]
    specs = [fn() for fn in order]
    if only: specs = [s for s in specs if s["name"] in only]
    Y = P.partial_clear(pid, [s["name"] for s in specs]) if only else (P.clear_page(pid) or 0)
    built = []
    for s in specs:
        b, plan = build_board(s, Y)
        ab, sid = realise(s, b, plan)
        built.append((s["name"], ab))
        Y += plan["AH"] + 96
        print("built", s["name"], ab, sid, flush=True)
    if export_dir:
        os.makedirs(export_dir, exist_ok=True)
        for n, ab in built: print("export", export(ab, os.path.join(export_dir, n.replace(" ", "_").lower() + ".png")))
    return built


if __name__ == "__main__":
    a = sys.argv[1:]
    ex = None
    if "--export" in a: i = a.index("--export"); ex = a[i + 1]; a = a[:i] + a[i + 2:]
    run(a or None, ex)
    L.P_.stdin.close(); L.P_.wait(timeout=10)
