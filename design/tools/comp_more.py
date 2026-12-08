"""Components added from the 2026-12 gap analysis (G1 Snackbar, G3 Text field, G16 Context menu extras, G17 Reading). polish.components() appends these groups.
G2 Danger confirm + G7 Import diff are now one component, Sheet (sheet_spec, bottom of file).
Every builder draws in the Tang Light theme dict `t` (variable-bound), so the "Light and dark" row recolours."""
import math
import build as K

W = K.W
DANGER = None           # set per theme in groups(): the Theme `danger` variable (Theme::danger)
ON_DANGER = None
SCRIM = "#000000"

FACES = [   # (variant name, font, chip label from feed_view Read your way, width factor)
    ("Tang mono", {"fontFamily": "DM Mono", "fontStyle": "Medium"}, "Tang mono · DM Mono", 0.6),
    ("Inter", {"fontFamily": "Inter", "fontStyle": "Regular"}, "Sans sprang · Inter", 0.56),
    ("Literata", {"fontFamily": "Literata", "fontStyle": "Regular"}, "Serif swang · Literata", 0.56),
    ("Atkinson", {"fontFamily": "Atkinson Hyperlegible Next", "fontStyle": "Regular"}, "Atkinson Hyperlegible Next", 0.58),
    ("OpenDyslexic", {"fontFamily": "OpenDyslexic", "fontStyle": "Regular"}, "OpenDyslexic", 0.56),
]
PALETTES = [   # reading.rs Palette::colors: (bg, text, dim, link); Wallpaper follows the wallpaper theme
    ("Wallpaper", None),
    ("Paper", ("#FBFAF7", "#1F1E1C", "#5C5850", "#1A56A0")),
    ("Sepia", ("#F4ECD8", "#3B2F20", "#6B5A42", "#8A3A12")),
    ("Dusk", ("#2B2A33", "#E6E1D6", "#B3ADA0", "#9DC1FF")),
    ("Night", ("#000000", "#C9C5BC", "#8F8A80", "#8FB5F0")),
]
LHF = {"OpenDyslexic": 1.6}   # OpenDyslexic's tall ascenders need more leading than 135 %
SAMPLE_T, SAMPLE_P = "A link that rang", "Only the reader changes; the launcher keeps its tang."


def setop(b, ref, op):
    for s_ in b.steps:
        if s_.get("as") == ref["$ref"]: s_["params"]["props"]["opacity"] = op
    return ref


def lines(text, size, w, k=0.6):
    """Greedy word-wrap estimate: line count of `text` at `size` across `w` (k = advance / size)."""
    per = max(1, int(w // (size * k)))
    n, cur = 1, 0
    for word in text.split():
        L = len(word) + (1 if cur else 0)
        if cur + L > per: n += 1; cur = len(word)
        else: cur += L
    return n


FORM = {}   # {set: {variant: id}} on Form components; polish.components() fills it (Snackbar's Undo icon button)


def groups(t):
    # Danger = the Theme `danger` variable (crates/theme Theme::danger), bound so it recolours per mode;
    # the label on a danger fill is the Theme `on_danger` variable (bg in every mode today; AA 4.5:1 on danger).
    global DANGER, ON_DANGER
    DANGER, ON_DANGER = t["danger"], t["on_danger"]
    out = []

    # ---------------- G1 Snackbar ----------------
    SW = W - 16

    def snack(dy=0, op=1.0, pressed=False, label="Gone with a bang", prog=0.7, live=True, dock=False):
        def fn(b, f):
            g = b.frame("snackbar", 0, 4 + dy, SW + 4, 52, "#00000000", parent=f, clip=False)
            if op < 1: setop(b, g, op)
            b.rect(g, 0, 0, SW, 48, t["surface"], 16, stroke=t["text"], shadow=(t["accent"], 4, 4))
            K.tt(b, g, label, 16, 16, SW - 16 - 64, K.BODY, 12, t["text"])
            if live:   # Undo: Form components · Icon button (Kind=Accent), 48 hit; a11y label "Undo"
                ib = FORM.get("Icon button", {}).get(f"Kind=Accent, State={'Pressed' if pressed else 'Default'}")
                if ib:
                    b.n += 1; ref = f"n{b.n}"; b.parent[ref] = g["$ref"]
                    b.steps.append({"as": ref, "command": "instance.create", "params": {"component": ib, "parent": g, "x": SW - 4 - 48, "y": 0}})
                else: K.undo_btn(b, g, t, SW - 4 - 24, 24, pressed)
            b.rect(g, 16, 41, SW - 32, 2, t["dim"], 1, opacity=0.3)                 # countdown track
            if prog > 0: b.rect(g, 16, 41, (SW - 32) * prog, 2, t["accent"], 1)    # drains right to left
            if dock:
                for i, nm in enumerate(["Phone", "Signal", "Vanadium", "Camera", "Music"]):
                    K.tile(b, f, 8 + 24 + i * (SW - 48) / 4 - 24, 4 + 48 + 16, 48, nm[0], t, t["accent2"])
        return fn

    sv = [("State=Live", snack(), SW + 8, 76), ("State=Pressed", snack(pressed=True, prog=0.55), SW + 8, 76),
          ("State=Long label", snack(label="Gone with a bang: Google Play Services for AR", prog=0.4), SW + 8, 76),
          ("State=Above full dock", snack(dock=True, prog=0.6), SW + 8, 128),
          ("State=Enter 50 ms", snack(dy=13.5, op=0.16, prog=1), SW + 8, 76),
          ("State=Enter 100 ms", snack(dy=8, op=0.5, prog=1), SW + 8, 76),
          ("State=Enter 200 ms", snack(prog=1), SW + 8, 76),
          ("State=Timeout 4 s", snack(prog=0), SW + 8, 76),
          ("State=Exit 100 ms", snack(dy=8, op=0.5, prog=0, live=False), SW + 8, 76)]
    out.append(("Snackbar", sv))

    # ---------------- G3 Text field ----------------
    FW = W - 32
    CW = 7.2                      # DM Mono 12 advance
    VAL = "https://cal.example.org/work.ics"
    LONG = "https://calendar.example.org/remote.php/dav/public-calendars/x7Kq2/work.ics?export"

    def toolbar(b, par, cx, top, items, sc=1.0, op=1.0, lo=0, hi=FW):
        ws = [len(s) * 9.6 * sc + 32 * sc for s in items]
        tw = sum(ws) + 8 * sc; th = 48 * sc
        x = min(max(cx - tw / 2, lo), hi - tw)
        g = b.frame("toolbar", x, top + (48 - th) / 2, tw + 4, th + 4, "#00000000", parent=par, clip=False)
        if op < 1: setop(b, g, op)
        b.rect(g, 0, 0, tw, th, t["surface"], 16 * sc, stroke=t["text"], sw=2, shadow=(t["accent"], 4 * sc, 4 * sc))
        xx = 4 * sc
        for i, (s, w_) in enumerate(zip(items, ws)):
            if i: b.rect(g, xx, 12 * sc, 1, 24 * sc, t["text"], opacity=0.25)
            b.text(g, s, xx, 14 * sc, K.SUBF, 16 * sc, t["text"], w=w_, align="center")
            xx += w_
        return tw

    def handle(b, par, x, y, left, sc=1.0, op=1.0):
        s = 16 * sc
        r = b.rect(par, x - (s if left else 0) + (16 - s) / 2 * (1 if left else -1) * 0, y, s, s, t["accent"], (s / 2, 0, s / 2, s / 2) if left else (0, s / 2, s / 2, s / 2))
        if op < 1: setop(b, r, op)

    def field(state, top=0, value=None, sel=None, caret=None, bar=None, bar_below=False, sc_bar=1.0, op_bar=1.0, sc_h=1.0, op_h=1.0, toast=None):
        def fn(b, f):
            y = top
            b.text(f, "Calendar link", 0, y, K.BODY, 10, t["dim"]); y += 16
            focused = state in ("focused", "error") or caret is not None or sel is not None
            stroke, sw = (DANGER, 2) if state == "error" else ((t["accent"], 2) if focused else (t["text"], 1.5))
            if state == "readonly": stroke, sw = t["dim"], 1
            b.rect(f, 0, y, FW, 48, t["muted"] if state == "readonly" else t["surface"], 16, stroke=stroke, sw=sw,
                   shadow=(t["accent"], 2, 2) if focused and state != "error" else None)
            box = b.frame("text", 16, y, FW - 72, 48, "#00000000", parent=f, clip=True)
            v = value
            if v is None:
                b.text(box, "Paste a calendar link (.ics)", 0, 16, K.BODY, 12, t["dim"])
            else:
                off = 0
                if len(v) * CW > FW - 72: off = len(v) * CW - (FW - 72) + 8
                if sel:
                    s0, s1 = sel
                    b.rect(box, s0 * CW - off, 12, (s1 - s0) * CW, 24, t["hl"], 2, opacity=0.35)
                b.text(box, v, -off, 16, K.BODY, 12, t["dim"] if state == "readonly" else t["text"])
                if off:   # left fade: more text before
                    for i in range(4): b.rect(box, i * 6, 0, 6, 48, t["surface"], opacity=0.9 - i * 0.25)
            if caret is not None:
                cx_ = 16 + (caret * CW if value else 0) - (max(0, len(value) * CW - (FW - 72) + 8) if value and len(value) * CW > FW - 72 else 0)
                b.rect(f, cx_, y + 14, 2, 20, t["accent"], 1)
            # ✓ submit key (forms rule): live once there is something to submit
            on = value is not None and state not in ("disabled", "readonly", "error")
            if state != "readonly":
                b.ell(f, FW - 28, y + 24, 16, t["accent"] if on else t["muted"])
                b.path(f, [(FW - 35, y + 24), (FW - 30, y + 29), (FW - 21, y + 19)], t["bg"] if on else t["dim"], 2.2)
            hy = y + 56
            if sel:
                s0, s1 = sel
                handle(b, f, 16 + s0 * CW, y + 40, True, sc_h, op_h)
                handle(b, f, 16 + s1 * CW, y + 40, False, sc_h, op_h)
                hy = y + 64
            if state == "error":
                b.ell(f, 7, hy + 7, 7, DANGER)
                b.text(f, "!", 0, hy + 1, K.SUBF, 10, ON_DANGER, w=14, align="center")
                b.text(f, "That link went bang: no calendar at that address.", 22, hy + 1, K.BODY, 10, DANGER, w=FW - 22)
            elif state == "readonly":
                b.text(f, "Set by your calendar provider.", 0, hy, K.BODY, 10, t["dim"])
            elif not bar_below:
                b.text(f, "Ask your calendar for its secret iCal (.ics) address.", 0, hy, K.BODY, 10, t["dim"], w=FW)
            if bar:
                anchor = 16 + ((sel[0] + sel[1]) / 2 * CW if sel else (caret or 0) * CW)
                by = (y + 64 + 4) if bar_below else (top - 64)
                toolbar(b, f, anchor, by, bar, sc_bar, op_bar)
            if toast:
                tw = len(toast) * 7.2 + 32
                b.rect(f, (FW - tw) / 2, top - 48, tw, 32, t["text"], 16)
                b.text(f, toast, (FW - tw) / 2, top - 40, K.BODY, 12, t["bg"], w=tw, align="center")
            if state == "disabled":
                for s_ in b.steps:
                    if s_.get("as") == f["$ref"]: s_["params"]["props"]["opacity"] = 0.4
        return fn

    CB = ["Cut", "Copy", "Paste", "Select all"]
    S = (12, 19)
    tv = [("State=Empty", field("empty"), FW + 8, 96),
          ("State=Focused", field("focused", caret=0), FW + 8, 96),
          ("State=Filled", field("filled", value=VAL, caret=len(VAL)), FW + 8, 96),
          ("State=Selection", field("filled", value=VAL, sel=S), FW + 8, 104),
          ("State=Toolbar", field("filled", top=64, value=VAL, sel=S, bar=CB), FW + 8, 168),
          ("State=Toolbar below", field("filled", value=VAL, sel=S, bar=CB, bar_below=True), FW + 8, 160),
          ("State=Paste only", field("focused", top=64, caret=0, bar=["Paste"]), FW + 8, 160),
          ("State=Copied", field("filled", top=64, value=VAL, caret=len(VAL), toast="Snagged, the clipboard sang!"), FW + 8, 160),
          ("State=Long text", field("filled", value=LONG, caret=len(LONG)), FW + 8, 96),
          ("State=Error", field("error", value="https://cal.example.org/wrok.ics", caret=33), FW + 8, 96),
          ("State=Disabled", field("disabled", value=VAL), FW + 8, 96),
          ("State=Read-only", field("readonly", value=VAL), FW + 8, 96),
          ("State=Toolbar in 0 ms", field("filled", top=64, value=VAL, sel=S, bar=CB, sc_bar=0.9, op_bar=0.08, sc_h=0.4, op_h=0.2), FW + 8, 168),
          ("State=Toolbar in 90 ms", field("filled", top=64, value=VAL, sel=S, bar=CB, sc_bar=0.95, op_bar=0.55, sc_h=0.85, op_h=0.8), FW + 8, 168),
          ("State=Toolbar in 180 ms", field("filled", top=64, value=VAL, sel=S, bar=CB), FW + 8, 168)]
    out.append(("Text field", tv))

    # ---------------- G16 Context menu extras ----------------
    PW = 256

    def g_pencil(b, f, x, y, c):
        b.path(f, [(x + 5, y + 19), (x + 6, y + 15), (x + 16, y + 5), (x + 19, y + 8), (x + 9, y + 18), (x + 5, y + 19)], c, 1.8, closed=True)

    def g_ungroup(b, f, x, y, c):
        b.rect(f, x + 4, y + 4, 7, 7, "none", 2, stroke=c, sw=1.8); b.rect(f, x + 13, y + 4, 7, 7, "none", 2, stroke=c, sw=1.8)
        b.rect(f, x + 4, y + 13, 7, 7, "none", 2, stroke=c, sw=1.8); b.rect(f, x + 13, y + 13, 7, 7, "none", 2, stroke=c, sw=1.8)

    def g_cal(b, f, x, y, c):
        b.rect(f, x + 4, y + 5, 16, 15, "none", 3, stroke=c, sw=1.8); b.path(f, [(x + 4, y + 10), (x + 20, y + 10)], c, 1.8)

    def g_cloud(b, f, x, y, c):
        b.path(f, [(x + 7, y + 18), (x + 4, y + 15), (x + 5, y + 11), (x + 9, y + 10), (x + 12, y + 6), (x + 17, y + 7), (x + 19, y + 11), (x + 21, y + 14), (x + 19, y + 18)], c, 1.8, closed=True)

    GL = {"open": K.ICONS["open"], "trash": K.ICONS["trash"], "pencil": g_pencil, "ungroup": g_ungroup,
          "cal": g_cal, "cloud": g_cloud, "bolt": lambda b, f, x, y, c: K.glyph_bolt(b, f, x, y, c, k=20 / 24)}

    def rh(lab): return 40 if not isinstance(lab, str) or lines(lab, 15, PW - 54, 0.6) <= 1 else 58

    def mcard(b, f, x, y, head, rows, footer=None, fscale=1.0, pressed=None, lifted=None, ghost=False):
        fl = lines(footer, 9.5 * fscale, PW - 28, 0.62) if footer else 0
        ph = 8 + 24 + sum(rh(r[1]) for r in rows) + (fl * 16 * fscale + 16 if footer else 0) + 8
        if ghost:
            b.rect(f, x, y, PW, ph, "none", 20, stroke=t["dim"], sw=1, opacity=0.5); return ph
        b.rect(f, x, y, PW, ph, t["surface"], 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
        nx = x + 28
        b.path(f, [(nx, y + ph - 2), (nx + 8, y + ph + 7), (nx + 16, y + ph - 2)], t["text"], 2, fill=t["surface"])
        K.tt(b, f, head.upper(), x + 14, y + 10, PW - 28, K.BODY, 10, t["dim"])
        yy = y + 32
        for i, (g, lab, kind) in enumerate(rows):
            if lifted == i: yy += 40; continue
            c = DANGER if kind == "danger" else t["text"]
            if pressed == i: b.rect(f, x + 6, yy + 2, PW - 12, 36, DANGER if kind == "danger" else t["muted"], 12, opacity=0.14 if kind == "danger" else 1)
            if g == "sc": K.tile(b, f, x + 12, yy + 9, 22, lab[0], t, t["accent2"])
            elif g == "perm":
                lab_, sub_, on_ = lab
                K.glyph_wifi_off(b, f, x + 12, yy + 8, t["text"], k=20 / 24)
                K.tt(b, f, lab_, x + 42, yy + 9, PW - 100, K.SUBF, 15, t["text"])
                K.toggle(b, f, t, x + PW - 12 - 36, yy + 10, on_)
                yy += 40; continue
            else: GL[g](b, f, x + 12, yy + 8, c)
            if rh(lab) > 40:
                b.text(f, lab, x + 42, yy + 10, K.SUBF, 15, c, w=PW - 54); yy += rh(lab); continue
            K.tt(b, f, lab, x + 42, yy + 10, PW - 54 - (24 if g == "sc" else 0), K.SUBF, 15, c)
            if g == "sc":
                for dx in (0, 5):
                    for dy in (0, 5, 10): b.ell(f, x + PW - 20 + dx, yy + 14 + dy, 1.3, t["dim"])
            yy += 40
        if footer:
            b.path(f, [(x + 12, yy + 4), (x + PW - 12, yy + 4)], t["text"], 1.2, opacity=0.25)
            b.text(f, footer, x + 14, yy + 10, K.BODY, 9.5 * fscale, t["dim"], w=PW - 28)
        return ph

    def g_kbd(b, f, x, y, c):
        b.rect(f, x + 2, y + 6, 20, 13, "none", 3, stroke=c, sw=1.8)
        for kx in (6, 10, 14, 18): b.ell(f, x + kx, y + 10.5, 1, c)
        b.path(f, [(x + 8, y + 15), (x + 16, y + 15)], c, 1.8)

    def g_tiles(b, f, x, y, c):
        for gx_ in (0, 10):
            for gy_ in (0, 10): b.rect(f, x + 3 + gx_, y + 3 + gy_, 8, 8, "none", 2, stroke=c, sw=1.6)

    def g_bell(b, f, x, y, c):
        b.path(f, [(x + 6, y + 17), (x + 6, y + 10), (x + 9, y + 5), (x + 15, y + 5), (x + 18, y + 10), (x + 18, y + 17), (x + 20, y + 18), (x + 4, y + 18), (x + 6, y + 17)], c, 1.8, closed=True)
        b.ell(f, x + 12, y + 20.5, 1.6, c)

    def g_pal(b, f, x, y, c):
        b.ell(f, x + 12, y + 12, 9, "none", stroke=c, sw=1.8)
        for px_, py_ in ((8, 9), (12, 7), (16, 9), (9, 14)): b.ell(f, x + px_, y + py_, 1.4, c)

    def g_gear(b, f, x, y, c):
        b.ell(f, x + 12, y + 12, 7, "none", stroke=c, sw=1.8); b.ell(f, x + 12, y + 12, 2.6, "none", stroke=c, sw=1.6)
        for a in range(0, 360, 60):
            r_ = math.radians(a); b.path(f, [(x + 12 + 7 * math.cos(r_), y + 12 + 7 * math.sin(r_)), (x + 12 + 10 * math.cos(r_), y + 12 + 10 * math.sin(r_))], c, 2)

    def g_minus(b, f, x, y, c): b.path(f, [(x + 6, y + 12), (x + 18, y + 12)], c, 2)
    def g_plus(b, f, x, y, c): b.path(f, [(x + 6, y + 12), (x + 18, y + 12)], c, 2); b.path(f, [(x + 12, y + 6), (x + 12, y + 18)], c, 2)
    def g_share(b, f, x, y, c):
        for px_, py_ in ((17, 6), (7, 12), (17, 18)): b.ell(f, x + px_, y + py_, 2.6, "none", stroke=c, sw=1.6)
        b.path(f, [(x + 9, y + 11), (x + 15, y + 7)], c, 1.6); b.path(f, [(x + 9, y + 13), (x + 15, y + 17)], c, 1.6)
    def g_check_(b, f, x, y, c): b.path(f, [(x + 5, y + 12), (x + 10, y + 17), (x + 19, y + 7)], c, 2)
    def g_q(b, f, x, y, c): b.ell(f, x + 12, y + 12, 9, "none", stroke=c, sw=1.8); b.text(f, "?", x + 6, y + 4, K.SUBF, 13, c, w=12, align="center")
    def g_tag(b, f, x, y, c): b.path(f, [(x + 4, y + 4), (x + 12, y + 4), (x + 20, y + 12), (x + 12, y + 20), (x + 4, y + 12)], c, 1.8, closed=True); b.ell(f, x + 8.5, y + 8.5, 1.5, c)
    def g_less(b, f, x, y, c): K.ICONS["hide"](b, f, x, y, c)
    def g_mute(b, f, x, y, c):
        b.path(f, [(x + 4, y + 9), (x + 8, y + 9), (x + 13, y + 5), (x + 13, y + 19), (x + 8, y + 15), (x + 4, y + 15)], c, 1.8, closed=True)
        b.path(f, [(x + 16, y + 9), (x + 21, y + 15)], c, 1.8); b.path(f, [(x + 21, y + 9), (x + 16, y + 15)], c, 1.8)
    def g_sim(b, f, x, y, c): b.rect(f, x + 3, y + 3, 12, 12, "none", 3, stroke=c, sw=1.6); b.rect(f, x + 9, y + 9, 12, 12, "none", 3, stroke=c, sw=1.6)
    def g_none(b, f, x, y, c): pass

    GL.update({"kbd": g_kbd, "tiles": g_tiles, "bell": g_bell, "pal": g_pal, "gear": g_gear, "pin": lambda b, f, x, y, c: K.glyph_pin(b, f, x, y, c, k=20 / 24),
               "minus": g_minus, "plus": g_plus, "share": g_share, "check": g_check_, "q": g_q, "tag": g_tag, "less": g_less, "mute": g_mute, "sim": g_sim, "none": g_none})

    # Code labels: a11y.rs FM_* (folder), ui.rs widget_menu_view, home_menu_view (a11y HM_*), feed_view.rs feed_item_menu, rec_view.rs rec_menu_view.
    FOLDER = [("open", "Open", ""), ("kbd", "Rename", ""), ("ungroup", "Ungroup (apps go to free home cells)", ""), ("trash", "Remove folder…", "danger")]
    WIDGET = [("cal", "Settings", ""), ("cloud", "Weather…", ""), ("cal", "Calendars…", ""), ("trash", "Remove", "danger")]
    PERMR = [("perm", ("Network", "", False), ""), ("perm", ("Sensors", "", True), ""), ("perm", ("Camera", "", False), ""), ("perm", ("Location", "", True), "")]
    APPR = [("open", "Open", ""), ("sc", "History", ""), ("sc", "Scientific", ""), ("sc", "Converter", "")]

    def mv(rows, head, anchor="Social", **kw):
        fl = lines(kw.get("footer", ""), 9.5 * kw.get("fscale", 1), PW - 28, 0.62) if kw.get("footer") else 0
        ph = 8 + 24 + sum(rh(r[1]) for r in rows) + (fl * 16 * kw.get("fscale", 1) + 16 if kw.get("footer") else 0) + 8
        def fn(b, f):
            mcard(b, f, 4, 4, head, rows, **kw)
            K.tile(b, f, 4 + 12, 4 + ph + 14, 40, anchor[0], t, t["accent"])
        return fn, PW + 12, ph + 64

    cv = []
    fn, w_, h_ = mv(FOLDER, "Folder · Social · 6 in the gang"); cv.append(("Menu=Folder", fn, w_, h_))
    fn, w_, h_ = mv(FOLDER, "Folder · Social · 6 in the gang", pressed=3); cv.append(("State=Danger pressed, Menu=Folder", fn, w_, h_))
    fn, w_, h_ = mv(WIDGET, "The Lowdown", anchor="Lowdown"); cv.append(("Menu=Widget", fn, w_, h_))
    fn, w_, h_ = mv(PERMR, "Calculator", anchor="Calculator", footer="Tap a switch, go there. Bang!", fscale=2.0); cv.append(("Footer=Long, Tab=Permissions", fn, w_, h_))

    def dragging(b, f):
        ph = mcard(b, f, 4, 4, "Calculator", APPR, lifted=2)
        # neighbour Converter has slid up under the finger's path; Scientific rides 20 dp lower, lifted onto an 8 dp shadow
        ly = 4 + 32 + 2 * 40 - 4
        b.rect(f, 4 + 2, ly, PW - 4, 40, t["surface"], 12, stroke=t["text"], sw=1.5, shadow=(t["accent"], 8, 8))
        K.tile(b, f, 4 + 12, ly + 9, 22, "S", t, t["accent"])
        K.tt(b, f, "Scientific", 4 + 42, ly + 10, PW - 90, K.SUBF, 15, t["text"])
        for dx in (0, 5):
            for dy in (0, 5, 10): b.ell(f, 4 + PW - 20 + dx, ly + 14 + dy, 1.3, t["text"])
    cv.append(("State=Dragging, Tab=Actions", dragging, PW + 16, 8 + 24 + 4 * 40 + 16 + 16))
    for lab, dx in (("Reject −8 dp", -8), ("Reject +8 dp", 8), ("Reject settled", 0)):
        def rej(b, f, dx=dx):
            if dx: mcard(b, f, 12, 4, "Social", FOLDER, ghost=True)
            mcard(b, f, 12 + dx, 4, "Social", FOLDER)
        cv.append((f"State={lab}, Menu=Folder", rej, PW + 28, 8 + 24 + sum(rh(r[1]) for r in FOLDER) + 8 + 16))

    # ---- App menu, Actions tab, per where it was opened (ui.rs:8733 pins; menu.rs:58 footer order) ----
    def appv(sc, pins, foot=("info", "trash", "hide"), disabled=(), app="Calculator"):
        PW_, PAD_, HEAD_, TABS_ = min(256, K.W - 32), 8, 24, 34
        ph = PAD_ + HEAD_ + TABS_ + PAD_ + max((1 + len(sc) + len(pins)) * K.LH + K.ACT_FOOT, len(K.PERMS) * K.LH + K.PERM_FOOT)
        def fn(b, f):
            top = ph + 14
            K.popup_v2(b, f, t, top, "actions", app, sc, K.PERMS, 4, top + K.ROWH + 10, PX=4, pins=pins, buttons=foot, disabled=disabled)
            K.tile(b, f, 16, top + 2, 40, app[0], t, t["accent"])
        return fn, PW_ + 12, ph + K.ROWH + 28
    SC2 = ["History", "Scientific"]
    for nm, pins, foot, dis, app in (
            ("Menu=App on home", [("-", "Remove from home screen"), ("+", "Add to dock"), ("w", "Widgets")], ("info", "trash", "hide", "pause"), (), "Calculator"),
            ("Menu=App in dock", [("-", "Remove from dock"), ("+", "Add to home screen")], ("info", "trash", "hide"), (), "Calculator"),
            ("Menu=App in folder", [("-", "Remove from folder"), ("+", "Add to home screen"), ("+", "Add to dock")], ("info", "trash", "hide"), (), "Calculator"),
            ("Menu=App in drawer", [("+", "Add to home screen"), ("+", "Add to dock"), ("w", "Widgets")], ("info", "trash", "hide", "pause"), (), "Calculator"),
            ("Menu=System app updated", [("+", "Add to home screen")], ("info", "updates", "hide", "pause"), (), "Camera"),
            ("Menu=System app", [("+", "Add to home screen")], ("info", "hide"), (), "Phone"),
            ("Menu=Hide blocked", [("-", "Remove from home screen")], ("info", "trash", "hide"), ("hide",), "Calculator")):
        fn, w_, h_ = appv(SC2, pins, foot, dis, app); cv.append((nm + ", Tab=Actions", fn, w_, h_))

    # ---- Generic list card for the other menus ----
    def lrow_h(r): return {"size": 48, "chips": 48, "field": 92}.get(r[2], 52 if len(r) > 3 and r[3] else 40)

    def lcard(b, f, x, y, w, head, rows, notch="down", sheet=False):
        ph = (8 + (24 if head else 0)) + sum(lrow_h(r) for r in rows) + 8
        b.rect(f, x, y, w, ph, t["surface"], 24 if sheet else 20, stroke=t["text"], shadow=(t["accent"], 4, 4))
        nx = x + 28
        if notch == "down": b.path(f, [(nx, y + ph - 2), (nx + 8, y + ph + 7), (nx + 16, y + ph - 2)], t["text"], 2, fill=t["surface"])
        elif notch == "up": b.path(f, [(nx, y + 2), (nx + 8, y - 7), (nx + 16, y + 2)], t["text"], 2, fill=t["surface"])
        if head: K.tt(b, f, head.upper(), x + 14, y + 10, w - 28, K.BODY, 10, t["dim"])
        yy = y + 8 + (24 if head else 0)
        for r in rows:
            g, lab, kind = r[0], r[1], r[2]; sub = r[3] if len(r) > 3 else None
            c = DANGER if kind == "danger" else t["text"]
            if kind == "size":
                K.tt(b, f, "Size (rows)", x + 16, yy + 14, 116, K.SUBF, 15, t["text"])
                lo, hi, cur = lab; n = hi - lo + 1; sw_ = min(36, (w - 30 - 132) / n); sx = x + w - 14 - n * sw_
                b.rect(f, sx, yy + 8, n * sw_, 32, "none", 12, stroke=t["text"], sw=2)
                for k in range(n):
                    if lo + k == cur: b.rect(f, sx + k * sw_ + 1, yy + 9, sw_ - 2, 30, t["accent"], 11)
                    b.text(f, str(lo + k), sx + k * sw_, yy + 15, K.BODY, 13, t["bg"] if lo + k == cur else t["text"], w=sw_, align="center")
            elif kind == "chips":
                cx_ = x + 12
                for k, nm in enumerate(lab):
                    cw = len(nm) * 8 + 24; on = k == 0
                    b.rect(f, cx_, yy + 8, cw, 32, t["text"] if on else "none", 16, stroke=t["text"], sw=1.5)
                    b.text(f, nm, cx_, yy + 16, K.BODY, 12, t["bg"] if on else t["text"], w=cw, align="center"); cx_ += cw + 8
            elif kind == "field":
                K.tt(b, f, lab, x + 16, yy + 6, w - 32, K.BODY, 11, t["dim"])
                b.rect(f, x + 16, yy + 28, w - 32 - 52, 44, "none", 12, stroke=t["accent"], sw=2)
                K.tt(b, f, sub, x + 30, yy + 40, w - 120, K.SUBF, 15, t["text"])
                b.rect(f, x + w - 16 - 44, yy + 28, 44, 44, t["accent"], 22)
                b.path(f, [(x + w - 49, yy + 50), (x + w - 41, yy + 58), (x + w - 27, yy + 42)], t["bg"], 2.4)
                if len(r) > 4: K.tt(b, f, r[4], x + 16, yy + 76, w - 32, K.BODY, 10, t["dim"])
            else:
                lx = x + (42 if g else 16)
                if g: GL[g](b, f, x + 12, yy + (8 if not sub else 14), c)
                K.tt(b, f, lab, lx, yy + (10 if not sub else 7), w - (lx - x) - 14, K.SUBF, 15, c)
                if sub: K.tt(b, f, sub, lx, yy + 29, w - (lx - x) - 14, K.BODY, 10.5, t["dim"])
            yy += lrow_h(r)
        return ph

    def lv(head, rows, w=PW, anchor=None, notch="down", sheet=False):
        ph = (8 + (24 if head else 0)) + sum(lrow_h(r) for r in rows) + 8
        def fn(b, f):
            lcard(b, f, 4, 4, w, head, rows, notch=notch if anchor else None, sheet=sheet)
            if anchor: K.tile(b, f, 16, 4 + ph + 14, 40, anchor[0], t, t["accent"])
        return fn, w + 12, ph + (64 if anchor else 16)

    # Widget menu (ui.rs:5449): title = provider caps; Size picker only when not placed on the grid.
    for nm, head, rows, anc in (
            ("Menu=Widget wordmark", "Tang wordmark", [("kbd", "Edit text", ""), ("bolt", "Settings", ""), ("trash", "Remove", "danger")], "Tang"),
            ("Menu=Widget workspaces", "Workspaces", [("bolt", "Settings", ""), ("trash", "Remove", "danger")], "Workspaces"),
            ("Menu=Widget unplaced", "Widget", [(None, (1, 4, 2), "size"), ("trash", "Remove", "danger")], "Widget"),
            ("Menu=Wordmark unplaced", "Tang bang", [(None, (1, 3, 1), "size"), ("kbd", "Edit text", ""), ("bolt", "Settings", ""), ("trash", "Remove", "danger")], "Tang")):
        fn, w_, h_ = lv(head, rows, anchor=anc); cv.append((nm, fn, w_, h_))

    # Home background long-press (ui.rs:6495, a11y HM_*): chips only with >1 workspace; Add a Feed page only while it's off.
    HOME = [("pin", "Edit workspaces", ""), ("cal", "Edit pages", ""), ("bell", "Add a Feed page", ""), ("tiles", "Widgets", ""), ("pal", "Look & theme", ""), ("gear", "Settings", "")]
    fn, w_, h_ = lv(None, [(None, ["Home", "Work", "Night"], "chips")] + HOME); cv.append(("Menu=Home", fn, w_, h_))
    fn, w_, h_ = lv(None, [r for r in HOME if r[1] != "Add a Feed page"]); cv.append(("Menu=Home one workspace", fn, w_, h_))

    # Feed article ⋮ / long-press (feed_view.rs:1651): Show similar only with smart topics on; Mute is danger.
    ART = [("check", "Mark as read", ""), ("open", "Open in browser", ""), ("share", "Share link", ""), ("q", "Why this is in your feed", ""),
           ("sim", "Show similar articles", ""), ("tag", "Edit tags", ""), ("less", "Hide this and show fewer like it", ""), ("mute", "Mute The Verge (hide all its articles)", "danger")]
    fn, w_, h_ = lv("article · theverge.com", ART, w=K.W - 32); cv.append(("Menu=Feed article", fn, w_, h_))
    fn, w_, h_ = lv("article · theverge.com", [r for r in ART if r[1] != "Show similar articles"][:0] + [("check", "Mark as unread", "")] + [r for r in ART[1:] if r[1] != "Show similar articles"], w=K.W - 32); cv.append(("Menu=Feed article read, Smart=Off", fn, w_, h_))

    # Per-feed ⋮ sheet (feed_view.rs:2321, Screen::FeedMenu): rows with their current value; Remove feed is danger.
    FEED = [(None, "Rename", "", "The Verge"), (None, "Re-tag", "", "tech, news"), (None, "Mute", "", "Muted feeds don't refresh or show"),
            (None, "Refresh interval floor", "", "default (2 h, charging + unmetered)"), (None, "Open articles in", "", "Reader view"),
            (None, "Remove feed", "danger", "Its stored articles are deleted")]
    fn, w_, h_ = lv("The Verge", FEED, w=K.W - 32, sheet=True); cv.append(("Menu=Feed settings", fn, w_, h_))
    fn, w_, h_ = lv("The Verge · muted", [(None, "Unmute", "", "Muted feeds don't refresh or show") if r[1] == "Mute" else r for r in FEED], w=K.W - 32, sheet=True); cv.append(("Menu=Feed settings shushed", fn, w_, h_))
    fn, w_, h_ = lv("The Verge · rename", [(None, "Name", "field", "The Verge▏")] + FEED[1:], w=K.W - 32, sheet=True); cv.append(("Menu=Feed settings rename", fn, w_, h_))
    fn, w_, h_ = lv("The Verge · re-tag", [FEED[0], (None, "Tags, comma-separated", "field", "tech, news▏")] + FEED[2:], w=K.W - 32, sheet=True); cv.append(("Menu=Feed settings re-tag", fn, w_, h_))

    # Recordings header ⋮ (rec_view.rs:838): two rows.
    fn, w_, h_ = lv(None, [(None, "Storage & cleanup", ""), (None, "Access", "")], w=200, anchor="⋮", notch="down"); cv.append(("Menu=Recordings", fn, w_, h_))
    out.append(("Context menu+", cv))

    # ---------------- G17 Reading ----------------
    RWc = W - 32

    def est(face_k, size_t, size_p, w, lh=1.35):
        return 16 + 16 + lines(SAMPLE_T, size_t, w, face_k) * size_t * lh + 8 + lines(SAMPLE_P, size_p, w, face_k) * size_p * (lh + 0.1) + 20

    def page(name, font, chip, k, sc, pal=None, op=1.0, over=None):
        tsz, psz = 18 * sc, 16 * sc
        lh = LHF.get(name, 1.35)
        h = est(max(k, over[3] if over else 0), tsz, psz, RWc - 32, lh)
        def fn(b, f):
            bg, tx, dm, ln = pal if pal else (t["bg"], t["text"], t["dim"], t["accent"])
            b.rect(f, 0, 0, RWc, h, bg, 16, stroke=t["text"], sw=1)
            b.text(f, chip, 16, 12, K.BODY, 10, dm)
            def body(fnt, o):
                tr = b.text(f, SAMPLE_T, 16, 32, fnt, tsz, ln, w=RWc - 32)
                pr = b.text(f, SAMPLE_P, 16, 32 + lines(SAMPLE_T, tsz, RWc - 32, max(k, over[3] if over else 0)) * tsz * lh + 8, fnt, psz, tx, w=RWc - 32)
                for r_ in (tr, pr):
                    for s_ in b.steps:
                        if s_.get("as") == r_["$ref"]: s_["params"]["props"]["lineHeight"] = f"{round(lh * 100)}%"
                if o < 1: setop(b, tr, o); setop(b, pr, o)
            body(font, op)
            if over: body(over[1], 1 - op if op < 1 else 0.0)
        return fn, RWc + 8, h + 8

    rv = []
    for nm, font, chip, k in FACES:
        fn, w_, h_ = page(nm, font, chip, k, 1); rv.append((f"Face={nm}, Scale=1×", fn, w_, h_))
    for nm, font, chip, k in FACES:
        fn, w_, h_ = page(nm, font, chip, k, 2); rv.append((f"Scale=2×, Face={nm}", fn, w_, h_))

    def swatch(nm, pal, selected=False):
        def fn(b, f):
            bg, tx, dm, ln = pal if pal else (t["bg"], t["text"], t["dim"], t["accent"])
            if selected: b.rect(f, 0, 0, 184, 120, "none", 20, stroke=t["accent"], sw=2)
            b.rect(f, 4, 4, 176, 112, bg, 16, stroke=t["text"], sw=1)
            b.text(f, "Aa", 20, 16, FACES[2][1], 24, tx)
            b.text(f, SAMPLE_T, 20, 54, K.BODY, 10, ln)
            b.text(f, nm, 20, 88, K.BODY, 10, dm)
            if selected:
                b.ell(f, 160, 24, 12, t["accent"]); b.path(f, [(154, 24), (158, 28), (166, 20)], t["bg"], 2)
        return fn
    for nm, pal in PALETTES:
        rv.append((f"Palette={nm}", swatch(nm, pal), 184, 120))
    rv.append(("State=Selected, Palette=Paper", swatch("Paper", PALETTES[1][1], True), 184, 120))

    def loading(b, f):
        fn_, _, h = page("Tang mono", FACES[0][1], "Serif swang · Literata", FACES[0][3], 1)
        fn_(b, f)
        cx, cy, r = RWc - 24, 18, 6
        b.path(f, [(cx + r * math.cos(a / 10 * 4.7), cy + r * math.sin(a / 10 * 4.7)) for a in range(11)], t["accent"], 2)
    rv.append(("State=Loading, Face=Literata", loading, RWc + 8, page("Tang mono", FACES[0][1], "", FACES[0][3], 1)[2]))
    for lab, op, over in (("Swap out 45 ms", 0.5, None), ("Swap in 160 ms", 0.5, FACES[2]), ("Swap done 230 ms", 1.0, None)):
        if lab.startswith("Swap in"):
            fn, w_, h_ = page("Literata", FACES[0][1], "Serif swang · Literata", FACES[2][3], 1, op=0.0, over=FACES[2])
            # out finished: only the new face, half in
            def swin(b, f, h=h_ - 8):
                b.rect(f, 0, 0, RWc, h, t["bg"], 16, stroke=t["text"], sw=1)
                b.text(f, "Serif swang · Literata", 16, 12, K.BODY, 10, t["dim"])
                a = b.text(f, SAMPLE_T, 16, 32, FACES[2][1], 18, t["accent"], w=RWc - 32)
                p_ = b.text(f, SAMPLE_P, 16, 32 + 18 * 1.35 + 8, FACES[2][1], 16, t["text"], w=RWc - 32)
                setop(b, a, 0.5); setop(b, p_, 0.5)
            rv.append((f"State={lab}", swin, w_, h_))
        elif lab.startswith("Swap out"):
            fn, w_, h_ = page("Tang mono", FACES[0][1], "Tang mono · DM Mono", FACES[0][3], 1, op=0.5)
            rv.append((f"State={lab}", fn, w_, h_))
        else:
            fn, w_, h_ = page("Literata", FACES[2][1], "Serif swang · Literata", FACES[2][3], 1)
            rv.append((f"State={lab}", fn, w_, h_))
    out.append(("Reading", rv))

    # ---------------- Phase 19 onboarding pieces ----------------
    def dots(cur):
        return lambda b, f: K.ob_dots(b, f, t, cur, y=16)
    out.append(("Wizard progress", [(f"Step={lab}", dots(c), W, 32) for lab, c in (("First", 0), ("Middle", 5), ("Last", 11))]))
    def foot(action, back, skip):
        return lambda b, f: K.ob_footer(b, f, t, action, back, skip, y=16, bar=False)
    out.append(("Wizard footer", [("Kind=Next", foot("Next", True, True), W, 76), ("Kind=Action", foot("Set as home", True, True), W, 76),
                                  ("Kind=No back", foot("Set up", False, True), W, 76), ("Kind=Finish", foot("Finish", True, False), W, 76)]))
    def card(st):
        def fn(b, f):
            K.ob_card(b, f, t, 8, 8, W - 48, 76, "Tech", "12 feeds", sel=(st == "Selected"), pressed=(st == "Pressed"), focused=(st == "Focused"))
            if st == "Disabled": setop(b, f, 0.4)
        return fn
    out.append(("Choice card", [(f"State={st}", card(st), W - 32, 96) for st in ("Default", "Selected", "Pressed", "Focused", "Disabled")]))
    out.append(("Home preview", [(f"Mode={m}, Columns={c}", (lambda m=m, c=c: lambda b, f: K.ob_mini_home(b, f, t, 4, 4, 180, 300, "Tang " + m, cols=c))(), 188, 308)
                                 for m, c in (("Light", 5), ("Dark", 5), ("Light", 4), ("Light", 6))]))
    def prow(st):
        def fn(b, f):
            b.text(f, "Call recordings", 16, 12, K.SUBF, 14, t["text"], w=W - 120)
            sub = {"Off": "Needs the Files and Phone permissions", "On": "Granted · GrapheneOS recordings folder", "Asking": "Waiting for Android's dialog…",
                   "Refused": "Not allowed. Grant later: Settings › Apps › Tang"}[st]
            b.text(f, sub, 16, 34, K.BODY, 10, t["danger"] if st == "Refused" else t["dim"], w=W - 120)
            K.toggle(b, f, t, W - 92, 16, st in ("On", "Asking"))
            if st == "Asking": b.rect(f, 16, 56, W - 112, 3, t["accent"], 2, opacity=0.7)
        return fn
    out.append(("Permission row", [(f"State={st}", prow(st), W - 32, 64) for st in ("Off", "Asking", "On", "Refused")]))
    return out


DOCS = {
    "Wizard progress": ("The onboarding progress dots (Phase 19): one dot per step, the current step drawn as a bar, done steps full strength, the rest 35 %. Not tappable; TalkBack reads \"Step 6 of 12\".",
                        ["Step: First, Middle, Last"], ["text (dots, bar)"], "Planned · Phase 19 · build.py ob_dots"),
    "Wizard footer": ("The fixed footer under every onboarding step: Back and Skip as text on the left, the step's action button on the right. Content scrolls under it; it never moves, even at 200 % font or in landscape.",
                      ["Kind: Next, Action (the step's verb), No back (first step, What's new), Finish (no Skip)"], ["bg 96 % (band)", "text (Back, action)", "dim (Skip)", "accent (button shadow)"], "Planned · Phase 19 · build.py ob_footer"),
    "Choice card": ("A tappable card for one choice in a step (source launcher, topic, voice, theme): title, one line, and a radio or check on the right. Selected draws the accent border and hard shadow.",
                    ["State: Default, Selected, Pressed, Focused, Disabled"], ["surface (card)", "muted (pressed)", "text (outline, title)", "dim (line)", "accent (selected border, shadow, focus ring)"], "Planned · Phase 19 · build.py ob_card"),
    "Home preview": ("A scaled, live preview of Home that redraws as the user changes Look, grid columns and labels. Uses the real wallpaper and theme, so colours always match what they'll get.",
                     ["Mode: Light, Dark", "Columns: 4, 5, 6"], ["wallpaper", "text (outline)", "accent (wordmark shadow, dock tiles)", "accent2 (grid tiles)", "surface (command bar)"], "Planned · Phase 19 · build.py ob_mini_home"),
    "Permission row": ("A setting that needs an Android permission. Turning it on shows the reason line, then Android's dialog; a refusal turns it back off and says where to grant it later. Nothing blocks the wizard.",
                       ["State: Off, Asking, On, Refused"], ["text", "dim", "danger (refused line)", "accent (asking bar)"], "Planned · Phase 19 · permission helper"),
    "Snackbar": ("The undo bar after removing an item from home: a 48 dp card 64 dp above the dock, 8 dp side insets. Label on the left (one line, ellipsis), Undo as an accent icon button on the right (Form components · Icon button, Kind=Accent: undo arrow 24, 48 hit, a11y label \"Undo\"), and a 2 dp countdown line along the bottom edge that drains over the undo window. It owns its touches: nothing under it takes the tap.",
                 ["State: Live, Pressed, Long label, Above full dock", "Motion: Enter (50, 100, 200 ms), Timeout 4 s, Exit"],
                 ["surface (card)", "text (label, border)", "accent (Undo glyph, countdown, shadow)", "accent 18 % (pressed Undo tint)", "dim (countdown track, 30 %)"],
                 "Shipped: undo-snack in crates/app/src/ui.rs snackbar_view (2197-2245), Undo as a filled accent pill, no countdown. Planned: accent undo icon button (Icon button, Kind=Accent) + countdown line. UNDO_TIMEOUT 4 s (tang_core::shell), SNACK_ANIM 200 ms."),
    "Text field": ("Moved to the Form components page (design/tools/forms.py): Text field (Boxed, Pill and Command styles; form rules in its notes), Code editor.",
                   ["—"], ["—"], "See Form components"),
    "Context menu+": ("More of the long-press menu (tang_ui::menu): the folder and widget menus, the danger row, the Permissions footer at a large font, a shortcut row mid-drag, and the reject shake. Danger rows are error-tinted label and glyph, never accent, and always open Sheet (Kind=Danger confirm).",
                      ["Menu: Folder, Widget", "State: Danger pressed, Dragging, Reject (−8, +8, settled)", "Footer: Long (2× font)"],
                      ["surface", "text", "danger (Remove rows)", "accent (shadow, lifted row's 8 dp shadow)", "dim (header, footer)"],
                      "crates/ui/src/menu.rs: Row::danger (580), perm footer (143-151), card_shake (434-440). Folder menu ui.rs:3123, widget menu ui.rs:5550-5600. Code tints danger rows with accent today; planned: danger."),
    "Reading": ("Reader-only type and colour (tang_ui::reading). The same paragraph in each face at 1× and 2× font scale, the five reading palettes, the first-use font load and the face swap. Wallpaper follows the wallpaper theme; the other palettes are fixed. The reading palette never recolours the launcher.",
                ["Face: Tang mono, Inter, Literata, Atkinson, OpenDyslexic", "Scale: 1×, 2×", "Palette: Wallpaper, Paper, Sepia, Dusk, Night", "State: Selected, Loading, Swap"],
                ["Wallpaper: bg, text, dim, accent (link)", "Paper / Sepia / Dusk / Night: fixed hex from reading.rs Palette::colors"],
                "crates/ui/src/reading.rs (Face, Palette); feed_view.rs Read your way sheet (2747-2790). Faces ship gzipped and inflate on first use."),
}
MOTION = {
    "Wizard progress": ["Next: the bar slides to the next dot and shrinks back to a dot behind it (toggle knob motion)", "Reduce motion: the bar moves at once"],
    "Choice card": ["Tap: presses 2 dp (600/22/1); selection border and shadow fade in 120 ms; the check pops with a small overshoot", "Reduce motion: state changes only"],
    "Home preview": ["Changes cross-fade 200 ms; a new column count slides tiles to their new cells (500/28/1)"],
    "Permission row": ["Asking: a thin accent bar runs under the row until Android answers", "Refused: the switch slides back and the line cross-fades to the hint"],
    "Snackbar": ["Enter: rises 16 dp and fades in, smoothstep, 200 ms", "Live: the countdown line drains over 4 s; a touch on the bar restarts it", "Undo press: the accent 18 % tint circle fades in 60 ms behind the arrow", "Undo: bar sinks 16 dp and fades (200 ms) while the item springs back to its cell", "Timeout: the same exit; the removal commits", "Reduce motion: appears and goes at once"],
    "Context menu+": ["Danger row press: the row tints danger at 14 %, the card closes (120 ms), Sheet (Danger confirm) rises", "Drag: the row lifts 4 dp onto an 8 dp shadow; neighbours slide on the slide spring (500/28/1)", "Reject: 192 ms beat, then the card shakes ±8 dp (half the command bar's travel), 1.5 swings, 768 ms", "Reduce motion: no lift or shake"],
    "Reading": ["Face or palette change: old text fades out 90 ms, new fades in 140 ms (SWAP_OUT, SWAP_IN); never an instant reflow", "First use of a face: the page holds in Tang mono with a spinner until the face inflates, then swaps", "Reduce motion: instant swap"],
}
STATE_NOTES = {
    "Choice card": "Single-choice steps hold exactly one Selected card; multi-choice steps (topics) let any number be Selected.",
    "Permission row": "Refusing never blocks: the row says how to grant it later and the wizard carries on.",
    "Snackbar": "Shows after a home item is removed. The undo arrow (a11y label \"Undo\") puts it back where it was. The label is one line with an ellipsis; the 48 dp Undo button never shrinks.",
    "Context menu+": "Danger rows never use accent. A rejected action shakes the whole card at half the command bar's travel.",
    "Reading": "The reading palette never recolours the launcher: only the reader's page changes.",
}
CAPTIONS = {
    "Wizard progress:First": "Step 1: bar on the first dot.", "Wizard progress:Middle": "Step 6: done dots full, rest 35 %.", "Wizard progress:Last": "Step 12: every dot done.",
    "Wizard footer:Next": "Default step.", "Wizard footer:Action": "The step's own verb.", "Wizard footer:No back": "First step / What's new.", "Wizard footer:Finish": "Last step: no Skip.",
    "Choice card:Selected": "Accent border, hard shadow, filled radio.", "Choice card:Pressed": "Finger down: 2 dp press, muted fill.",
    "Home preview:Light": "Tang Light wallpaper.", "Home preview:Dark": "Tang Dark wallpaper.", "Home preview:4": "4 columns.", "Home preview:6": "6 columns.",
    "Permission row:Off": "Reason line before asking.", "Permission row:Asking": "Android's dialog is up.", "Permission row:On": "Granted.", "Permission row:Refused": "Back off; says where to grant it.",
    "Snackbar:Live": "Undo arrow (a11y \"Undo\"); the line drains over 4 s.", "Snackbar:Pressed": "Finger on Undo: accent 18 % tint circle.",
    "Snackbar:Long label": "One line, ellipsis; the 48 dp Undo keeps its place.", "Snackbar:Above full dock": "64 dp above the dock top, 8 dp side insets.",
    "Snackbar:Enter 50 ms": "Rising: 13 dp low, 16 % opacity.", "Snackbar:Enter 100 ms": "Halfway: 8 dp low, 50 %.", "Snackbar:Enter 200 ms": "Landed (smoothstep, 200 ms).",
    "Snackbar:Timeout 4 s": "Line empty: the removal commits.", "Snackbar:Exit 100 ms": "Sinks and fades; Undo is gone.",
    "Text field:Empty": "Placeholder; ✓ key waits (muted).", "Text field:Focused": "Accent border, caret; ✓ key submits.",
    "Text field:Filled": "✓ key live: tap it or the keyboard's ✓.", "Text field:Selection": "Highlight + two teardrop handles.",
    "Text field:Toolbar": "Sticker toolbar 8 dp above the selection.", "Text field:Toolbar below": "No room above: flips under the handles.",
    "Text field:Paste only": "Long-press an empty field.", "Text field:Copied": "Toolbar gone; the toast keeps the rhyme.",
    "Text field:Long text": "Scrolled to the caret; left fade.", "Text field:Error": "Danger border + helper with a ! mark.",
    "Text field:Disabled": "40 %; ✓ key muted.", "Text field:Read-only": "Muted fill, no caret, no ✓.",
    "Text field:Toolbar in 0 ms": "Handles start at 40 %, toolbar at 0.9×.", "Text field:Toolbar in 90 ms": "Halfway: rising and fading in.", "Text field:Toolbar in 180 ms": "Settled.",
    "Context menu+:Folder": "Long-press a closed folder.",
    "Context menu+:App on home": "Pin rows after shortcuts; footer adds Pause.",
    "Context menu+:App in dock": "Remove from dock; Add to home screen.", "Context menu+:App in folder": "Remove from folder takes only this copy.",
    "Context menu+:App in drawer": "Drawer/results: no Remove row.", "Context menu+:System app updated": "Uninstall updates replaces Uninstall.",
    "Context menu+:System app": "Factory system app: no uninstall button at all.", "Context menu+:Hide blocked": "Hide disabled (40 %) when hiding is blocked.",
    "Context menu+:Widget wordmark": "Placed wordmark: Edit text, Settings (Look), Remove.", "Context menu+:Widget workspaces": "Settings opens Workspaces.",
    "Context menu+:Widget unplaced": "Not on the grid: Size (rows) picker, 1-4.", "Context menu+:Wordmark unplaced": "Unplaced wordmark: Size 1-3.",
    "Context menu+:Home": "Workspace chips when >1 workspace.", "Context menu+:Home one workspace": "One workspace, Feed on: no chips or Add a Feed page.",
    "Context menu+:Feed article": "Card ⋮ or long-press; Mute is danger.", "Context menu+:Feed article read": "Read; smart topics off: no Show similar.",
    "Context menu+:Feed settings": "Per-feed ⋮ sheet; rows edit inline.", "Context menu+:Feed settings shushed": "Muted feed: the row says Unmute.", "Context menu+:Feed settings rename": "Rename opens inline: field + ✓ submits (✓ key too).", "Context menu+:Feed settings re-tag": "Re-tag opens inline: field + ✓ submits (✓ key too).",
    "Context menu+:Recordings": "Header ⋮ on Recordings: two rows.", "Context menu+:Danger pressed": "Danger tint 14 %; opens Sheet (Danger confirm).",
    "Context menu+:Widget": "Lowdown widget menu; Remove is danger.", "Context menu+:Long": "2× font, all four switches: the footer wraps and the card reserves every line.",
    "Context menu+:Dragging": "Row lifted onto an 8 dp shadow.", "Context menu+:Reject −8 dp": "After the 192 ms beat: left.",
    "Context menu+:Reject +8 dp": "Swing right (outline = rest).", "Context menu+:Reject settled": "Back at rest after 768 ms.",
    "Reading:Tang mono": "DM Mono, the default.", "Reading:Inter": "Sans sprang.", "Reading:Literata": "Serif swang.", "Reading:Atkinson": "Atkinson Hyperlegible Next.",
    "Reading:OpenDyslexic": "Widest face; wraps soonest.", "Reading:2×": "2× font scale: title and body double.",
    "Reading:Wallpaper": "Follows the wallpaper theme.", "Reading:Paper": "Fixed paper white.", "Reading:Sepia": "Fixed sepia.",
    "Reading:Dusk": "Fixed dusk.", "Reading:Night": "Pure black for OLED.", "Reading:Selected": "Accent ring and check.",
    "Reading:Loading": "Holds in Tang mono; spinner until it inflates.", "Reading:Swap out 45 ms": "Old face fading (90 ms).",
    "Reading:Swap in 160 ms": "New face fading in (140 ms).", "Reading:Swap done 230 ms": "Settled; no reflow jump.",
}
NAMES = list(DOCS)


# =====================================================================================
# Sheet: one bottom sheet for confirm, danger confirm, import diff and info / error (was G2 + G7)
# Built with the forms.py board engine (motion strips, In each theme) by polish.components().
# Buttons are instances of the Form components button sets: ids come in as `btn`.
# =====================================================================================
SM = 20                       # side margin = Form components Full button margin
SIW = W - 2 * SM              # 372 = forms.FW
SSPLIT = (SIW - 8) // 2       # 182 = forms.SPLIT
GESTURE = 32                  # the sheet runs under the system gesture inset
DIFF = [("HOME", [("columns: 4 → 5", 0), ("icon shape: Leaf → Squircle", 0)]),
        ("DOCK", [("+ slot: Weather", 1)]),
        ("SEARCH", [("web search: off → on", 0)]),
        ("HIDDEN APPS", [("− Chrome (shows in the drawer again)", -1)])]
LONGDIFF = DIFF + [("FEED", [("sort: smart → newest", 0), ("+ feed: lwn.net", 1), ("− feed: example.blog", -1)]),
                   ("WORKSPACES", [("+ Play: wallpaper Tang 3", 1), ("Work: page set Feed | Grid → Feed | Grid | Grid", 0)])]
# Use -> (title, text, what-gets-deleted box, primary label). Titles keep the voice; buttons are literal.
USES = {
    "Clear articles": ("Clear the gang?", "Articles, fetch state and smart vectors go bang. Feeds, settings and what you like hang on.",
                       "Deletes every article, its fetch state and smart vectors. Can't be undone.", "Delete articles"),
    "Reset learning": ("Forget my slang?", "Read dots, signals, tag weights, sort weights and reading speed go bang. Articles, feeds, sort, scripts and Smart topics hang on.",
                       "Deletes read dots, signals, tag and sort weights and reading speed. Can't be undone.", "Reset learning"),
    "Start over": ("Start the whole shebang over?", "Every feed, article, like, sort, script, rule, Smart topics model and cached image goes bang, like the feed never rang. The page itself hangs on.",
                   "Deletes every feed, article, like, sort, script, rule and the Smart topics model. Can't be undone.", "Start over"),
    "Remove calendar": ("Kick Work out of the gang?", "Its events leave the Lowdown. The calendar on the server hangs on.",
                        "Removes the link calendar “Work” from Tang. Can't be undone.", "Remove calendar"),
    "Remove folder": ("Ditch “Social”?", "Its 6 apps hang back.", "Removes the folder from home. The apps stay installed.", "Remove folder"),
    "Remove widget": ("Boot the Lowdown?", "It leaves this page. Add it back from Widgets.", "Removes the widget from home. Calendars and weather settings stay.", "Remove widget"),
    "Remove page": ("Ditch this page?", "6 apps and 1 folder hang back in the drawer. The clock widget gets the boot.",
                    "Removes page 3 from Work. The apps stay installed.", "Remove page"),
    "Apply theme": ("Wear the Dusk thang?", "Applying a theme copies its wallpapers, icon style, icon shape and colours over this workspace's look. Change any part after.", None, "Apply"),
    "Import settings": ("Hang these on?", "From tang-settings.toml: 5 changes. These replace your current settings.", None, "Import"),
}


def sheet_cfg(kind, use, state):
    """What one Sheet variant shows: (title, text, body, buttons). body = (type, data); buttons = [(set, variant, label)]."""
    title, text_, box, go = USES[use]
    body = ("none", None)
    if kind == "Danger confirm": body = ("box", box)
    if kind == "Diff":
        if state == "No changes": title, text_ = "Same old thang, nothin' to change", "The file matches your settings."
        elif state == "Long/scrolled": text_ = text_.replace("5 changes", "11 changes"); body = ("diff", (LONGDIFF, 216))
        else: body = ("diff", (DIFF, None))
    if kind == "Info/error": title, text_, body = "That file's a dud, dang", None, ("error", "Couldn't read tang-settings.toml: it isn't a Tang settings file.")
    pressed = state == "Pressed"
    # Button (Form components): Outlined Cancel + Filled confirm; deletes override the fill to danger
    if kind == "Info/error" or state == "No changes": btns = [("Button", f"Style=Filled, Width=Full, State={'Pressed' if pressed else 'Default'}", "OK")]
    elif kind == "Danger confirm": btns = [("Button", "Style=Outlined, Width=Split, State=Default", "Cancel"), ("Button", f"Style=Filled, Width=Split, State={'Pressed' if pressed else 'Default'}", go, "danger")]
    else: btns = [("Button", "Style=Outlined, Width=Split, State=Default", "Cancel"), ("Button", f"Style=Filled, Width=Split, State={'Pressed' if pressed else 'Default'}", go)]
    return title, text_, body, btns, pressed


def _body_h(body):
    k, d = body
    if k == "none": return 0
    if k in ("box", "error"): return lines(d, 12, SIW - 56) * 16 + 24
    rows, cap = d
    nat = sum(1 + len(r) for _, r in rows) * 24 + 16
    return min(nat, cap) if cap else nat


def sheet_height(kind, use, state):
    title, text_, body, btns, _ = sheet_cfg(kind, use, state)
    h = 32 + lines(title, 24, SIW, 0.5) * 30 + 8
    if text_: h += lines(text_, 12, SIW) * 16 + 16
    bh = _body_h(body)
    return h + (bh + 16 if bh else 0) + 48 + 24 + GESTURE


def draw_sheet(b, par, y, t, btn, kind, use, state):
    """Draw the sheet with its top edge at y inside par (full width). btn: {set: {variant: component id}}."""
    title, text_, body, btns, pressed = sheet_cfg(kind, use, state)
    h = sheet_height(kind, use, state)
    danger, on_danger = t["danger"], t["on_danger"]
    b.rect(par, 0, y, W, h, t["surface"], (24, 24, 0, 0), stroke=t["text"], sw=2, name="sheet")
    b.rect(par, W / 2 - 16, y + 8, 32, 4, t["dim"], 2, name="grabber")
    yy = y + 32
    b.text(par, title, SM, yy, K.SUBF, 24, t["text"], w=SIW); yy += lines(title, 24, SIW, 0.5) * 30 + 8
    if text_: b.text(par, text_, SM, yy, K.BODY, 12, t["text"], w=SIW); yy += lines(text_, 12, SIW) * 16 + 16
    k, d = body; bh = _body_h(body)
    if k == "box":
        b.rect(par, SM, yy, SIW, bh, "none", 12, stroke=danger, sw=1.5, name="what gets deleted")
        K.ICONS["trash"](b, par, SM + 12, yy + bh / 2 - 12, danger)
        b.text(par, d, SM + 48, yy + 12, K.BODY, 12, t["text"], w=SIW - 56)
    elif k == "error":
        b.rect(par, SM, yy, SIW, bh, danger, 12, opacity=0.14, name="error tint 14 %")
        b.rect(par, SM, yy, SIW, bh, "none", 12, stroke=danger, sw=1.5, name="error")
        b.ell(par, SM + 24, yy + bh / 2, 10, "none", stroke=danger, sw=1.8)
        b.text(par, "!", SM + 14, yy + bh / 2 - 8, K.SUBF, 14, danger, w=20, align="center")
        b.text(par, d, SM + 48, yy + 12, K.BODY, 12, t["text"], w=SIW - 56)
    elif k == "diff":
        rows, cap = d
        flat = [r for g, rs in rows for r in [("h", g)] + [("r", x) for x in rs]]
        nat = len(flat) * 24 + 16
        b.rect(par, SM, yy, SIW, bh, t["muted"], 12, opacity=0.45, name="diff well")
        c = b.frame("diff (scrolls)", SM, yy, SIW, bh, "#00000000", parent=par, clip=True)
        ry = 8 - (nat - bh) * 0.4 if cap else 8
        for kk, it in flat:
            if kk == "h": b.text(c, it, 16, ry + 8, K.BODY, 9, t["dim"], ls="20%")
            else:
                s_, sign = it
                K.tt(b, c, s_, 16, ry + 4, SIW - 32, K.BODY, 12, danger if sign < 0 else (t["accent"] if sign > 0 else t["text"]))
            ry += 24
        if cap and nat > bh:
            for i in range(3):
                b.rect(c, 0, i * 6, SIW, 6, t["surface"], opacity=0.8 - i * 0.3)
                b.rect(c, 0, bh - 6 - i * 6, SIW, 6, t["surface"], opacity=0.8 - i * 0.3)
            b.rect(c, SIW - 8, 8 + (bh - 16) * 0.4 * (1 - bh / nat), 3, (bh - 16) * bh / nat, t["dim"], 1.5, opacity=0.7, name="scroll thumb")
    if bh: yy += bh + 16
    xs = [SM] if len(btns) == 1 else [SM, SM + SSPLIT + 8]
    for bt, x in zip(btns, xs):
        st, vn, lab = bt[:3]; fill = bt[3] if len(bt) > 3 else None
        b.n += 1; ref = f"n{b.n}"; b.parent[ref] = par["$ref"]
        b.steps.append({"as": ref, "command": "instance.create", "params": {"component": btn[st][vn], "parent": par, "x": x, "y": yy}})
        b.steps.append({"command": "instance.setProperties", "params": {"ids": [{"$ref": ref}], "properties": {"Label": lab}}})
        if fill:   # the Fill override is applied after the batch (polish.fill_overrides): mark the instance
            b.steps.append({"command": "node.set", "params": {"ids": [{"$ref": ref}], "name": f"Button · fill {fill}"}})
    return h


SHEET_VARIANTS = ([("Confirm", "Apply theme", "Default"), ("Confirm", "Apply theme", "Pressed")]
                  + [("Danger confirm", u, "Default") for u in ("Clear articles", "Reset learning", "Start over", "Remove calendar", "Remove folder", "Remove widget", "Remove page")]
                  + [("Danger confirm", "Clear articles", "Pressed"),
                     ("Diff", "Import settings", "Default"), ("Diff", "Import settings", "Pressed"), ("Diff", "Import settings", "Long/scrolled"),
                     ("Diff", "Import settings", "No changes"), ("Info/error", "Import settings", "Bad file / error")])


def vname(kind, use, state): return f"Kind={kind}, Use={use}, State={state}"


def sheet_spec(t, btn):
    PEEK = 56
    V = []
    for kind, use, state in SHEET_VARIANTS:
        V.append((vname(kind, use, state), (lambda k_, u_, s_: lambda b, f: draw_sheet(b, f, 0, t, btn, k_, u_, s_))(kind, use, state), W, sheet_height(kind, use, state)))

    def scene(kind, use, state, vis=1.0, scrim=0.4, toast=None):
        """Backdrop peek + scrim + the sheet risen to `vis` of its height (0 = off the bottom edge)."""
        sh = sheet_height(kind, use, state)
        def fn(b, f):
            c = b.frame("clip", 0, 0, W, PEEK + sh, "#00000000", parent=f, clip=True)
            b.rect(c, 0, 0, W, PEEK + sh, t["bg"])
            for i, ww in enumerate((0.7, 0.45, 0.6)): b.rect(c, 24, 16 + i * 20, (W - 48) * ww, 8, t["muted"], 4)
            if scrim > 0: b.rect(c, 0, 0, W, PEEK + sh, SCRIM, opacity=scrim, name="scrim")
            if vis > 0: draw_sheet(b, c, PEEK + (1 - vis) * sh, t, btn, kind, use, state)
            if toast is not None:
                tw = 240; dy, o = toast
                g = b.frame("toast", (W - tw) / 2, PEEK + sh - GESTURE - 48 + dy, tw, 32, "#00000000", parent=c, clip=False)
                setop(b, g, o)
                b.rect(g, 0, 0, tw, 32, t["text"], 16)
                b.text(g, "Settings hung on. Bang!", 0, 8, K.BODY, 12, t["bg"], w=tw, align="center")
        return fn, W, PEEK + sh
    DC = ("Danger confirm", "Clear articles", "Default"); IM = ("Diff", "Import settings", "Default")
    def fr(lab, *a, **k): fn, w, h = scene(*a, **k); return (lab, fn, w, h)
    caps = {
        vname("Confirm", "Apply theme", "Default"): "Filled primary, outlined Cancel. Nothing deletes.",
        vname("Confirm", "Apply theme", "Pressed"): "Primary pressed: 8 % veil.",
        vname("Danger confirm", "Clear articles", "Default"): "Feed settings → Clear articles.",
        vname("Danger confirm", "Reset learning", "Default"): "Feed settings → Reset learning.",
        vname("Danger confirm", "Start over", "Default"): "Feed settings → Start over; 2-line title.",
        vname("Danger confirm", "Remove calendar", "Default"): "Calendars → edit link → Remove (no double tap).",
        vname("Danger confirm", "Remove folder", "Default"): "Folder menu → Remove folder…",
        vname("Danger confirm", "Remove widget", "Default"): "Widget menu → Remove.",
        vname("Danger confirm", "Remove page", "Default"): "Edit pages → ✕ on a page with pins.",
        vname("Danger confirm", "Clear articles", "Pressed"): "Button (fill danger) Pressed: 0.98, 8 % darker.",
        vname("Diff", "Import settings", "Default"): "Grouped rows; + accent, − danger.",
        vname("Diff", "Import settings", "Pressed"): "Import pressed: 8 % veil.",
        vname("Diff", "Import settings", "Long/scrolled"): "Capped; scrolls with fades and a thumb.",
        vname("Diff", "Import settings", "No changes"): "Plain text, one OK: nothing to apply.",
        vname("Info/error", "Import settings", "Bad file / error"): "Literal reason in the danger box, one OK.",
    }
    return dict(name="Sheet", status="In app, design differs",
        purpose="The one bottom sheet: grabber, a title that keeps the voice, a body slot, then a row of literal buttons. Confirm, Danger confirm (everything that deletes), Diff (Import settings) and Info / error. Tap the scrim or Back = Cancel. Nothing deletes on a single tap or a double tap. Not the app drawer.",
        props=["Kind: Confirm, Danger confirm, Diff (import), Info/error",
               "Use: Clear articles, Reset learning, Start over, Remove calendar, Remove folder, Remove widget, Remove page, Apply theme, Import settings",
               "State: Default, Pressed, Long/scrolled, No changes, Bad file / error",
               "Body slot: text, what-gets-deleted box, diff list (grouped; scrolls past 216 dp in the mock, 360 dp cap in spec)",
               "Buttons: Button · Outlined Split (Cancel) + Button · Filled Split (fill danger for deletes); one Button · Filled Full (OK)"],
        tokens=["surface (sheet), text (2 dp edge, title, body)", "dim (grabber, section heads)", "danger / on_danger (Button fill on deletes, box, − rows, error)",
                "accent (+ rows)", "muted 45 % (diff well)", "black 40 % scrim"],
        code="Shipped: feed_sheet_confirm_reset (feed_view.rs:2798, stacked), pages_remove_confirm and edit_view.rs confirm_sheet (side by side), backup_view.rs:136-187 (centred card, Nah / Hang it on). Calendars use a double tap ('Tap again: kick it out'). Planned: this one component for all of them; buttons literal.",
        motion_doc=["Scrim fades 0 → 40 % over 160 ms", "Sheet rises from the bottom edge on the sheet spring (400/28/1), no overshoot",
                    "Confirm: presses (Form button press), then the sheet drops (100 ms) and the item goes", "Cancel, scrim, Back: sheet drops in 100 ms, scrim fades",
                    "Import: the sheet drops, then the toast rises 6 dp and fades in, holds 2 s", "Long diff scrolls inside the cap with top and bottom fades", "Reduce motion: cross-fade only"],
        notes=["Folder and widget Remove rows (Context menu) and the Edit pages ✕ open Danger confirm.", "Confirm (Apply theme) is a new use: themes are presets, applying copies values."],
        variants=V, captions=caps,
        themes=[vname(*DC), vname(*IM)],
        motion=[("Enter · scrim fades, sheet rises (sheet spring)", [fr("0 ms", *DC, vis=0.06, scrim=0.04), fr("80 ms", *DC, vis=0.55, scrim=0.2), fr("160 ms", *DC, vis=0.9, scrim=0.36), fr("~300 ms · settled", *DC)]),
                ("Exit · Cancel, scrim or Back: drops 100 ms", [fr("0 ms", *DC), fr("60 ms", *DC, vis=0.45, scrim=0.2), fr("100 ms", *DC, vis=0, scrim=0)]),
                ("Import · sheet drops, toast rises 6 dp", [fr("0 ms · Import", "Diff", "Import settings", "Pressed"), fr("100 ms", *IM, vis=0, scrim=0, toast=(6, 0.3)), fr("250 ms · holds 2 s", *IM, vis=0, scrim=0, toast=(0, 1))])])


def folder_spec(t):
    """Folder: the closed tile (home / dock) and the radial open folder, as one component board."""
    A8, A12 = K.RF_APPS[:8], K.RF_APPS[:12]
    R8 = 2 * (96 + 24) + 16                     # inner ring + half icon + shadow
    V = [("State=Closed, Size=Large", lambda b, f: K.folder_tile(b, f, t, 34, 6, 54, "Social", K.SOCIAL, label=True), 70, 96),
         ("State=Closed, Size=Small", lambda b, f: K.folder_tile(b, f, t, 20, 10, 26, "Social", K.SOCIAL, label=False), 44, 44),
         ("State=Open, Size=Ring", lambda b, f: K.rf_ring(b, f, t, R8 / 2, R8 / 2, A8, "Social"), R8, R8),
         ("State=Editing name, Size=Ring", lambda b, f: K.rf_ring(b, f, t, R8 / 2, R8 / 2, A8, "Social", editing=True), R8, R8)]
    def sc(lab, slot, apps, fname, **kw):
        return (lab, lambda b, f: K.rf_scene(b, "Tang Light", 0, 0, slot, apps, fname, lab, parent=f, **kw), K.W, K.H)
    extras = [sc("Centre tile · 8", 1, A8, "Social"),
              sc("Left edge · 8", 4, A8, "Social"),
              sc("Right edge · 12", 7, A12, "Social"),
              sc("Dock folder · 6", 0, ["Spotify", "YouTube Music", "Music", "Photos", "Gallery", "Camera"], "Media", over_dock=True),
              sc("22 apps · page 1 of 2", 1, K.RF_APPS[:22], "Everything"),
              sc("3 apps", 1, K.RF_APPS[:3], "Trio"),
              sc("Name editing · keyboard", 1, A8, "Social", editing=True)]
    caps = {
        "State=Closed, Size=Large": "Home grid: 2×2 preview of its apps, label below. Same corner-shape as app icons.",
        "State=Closed, Size=Small": "Dock size, no label.",
        "State=Open, Size=Ring": "Name pill at the centre (tap to edit), icons on rings, no labels, no copy of the tile.",
        "State=Editing name, Size=Ring": "The pill becomes a field: accent ring, caret, ✓ submit.",
        "Centre tile · 8": "One inner ring, centred on the tile.",
        "Left edge · 8": "Centre clamped to the safe area, then rings turn into arcs; tether back to the tile.",
        "Right edge · 12": "Arcs face away from the edge.",
        "Dock folder · 6": "Ring stays above the command bar.",
        "22 apps · page 1 of 2": "More than fits: pages with dots; 'Swipe for the rest of the gang'.",
        "3 apps": "Left / top / right; never a slot over the tile.",
        "Name editing · keyboard": "Ring re-runs above the keyboard; ✓ key submits too; Back or scrim cancels.",
    }
    def mf(lab, p):
        return (lab, lambda b, f: K.rf_scene(b, "Tang Light", 0, 0, 1, A12, "Social", lab, p=max(p, 0.001), parent=f), K.W, K.H)
    return dict(name="Folder", status="In app, design differs",
        purpose="A folder of apps. Closed it is a tile on Home or in the dock (2×2 preview). Tap opens it as a radial folder around the tile: a name pill at the centre and the apps on one or two rings. Tap an app to launch; drag one out past the ring to place it.",
        props=["State: Closed, Open, Editing name",
               "Size: Large (home, labelled), Small (dock), Ring (open)",
               "Rings: inner r 96 (≤ 8 apps), outer r 160 (≤ 13) at 48 dp icons; 128 / 256 at 64 dp; slots ≥ 64 dp apart",
               "Edges: centre slides up to 64 dp (96 from the dock), then rings become arcs facing away; tether when moved ≥ 32 dp",
               "Pages: capacity = what fits; more apps → dots and a swipe"],
        tokens=["surface, text (tile, pill, 1.5 dp edge)", "accent (editing ring, caret, ✓, tether)", "bg 55 % (scrim)", "app colours (icons)"],
        code="crates/app folder open view (radial, motion-polish 3R). Name edit and no-labels rules from 2026-12-03.",
        motion_doc=["Open: scrim FADE; apps bloom from the centre along their radius on LAUNCH (≈14 % overshoot), 24 ms stagger by angle within a ring (cap 8), outer ring after inner",
                    "Close: reverse on CLOSE into the tile; icons fade and shrink over the last 30 %; the tile catches them with one SETTLE bounce + CLOCK_TICK",
                    "Back, scrim tap, Home, launch, drag-out and Paused all close the same way",
                    "Reduce motion: rings fade in place, no flight"],
        notes=["No Rename button: tap the name pill. No app labels inside. TalkBack order = inner ring clockwise from 10:30, then outer. RTL mirrors the angles.",
               "Long-press a closed folder → Context menu (Folder); Remove folder… → Sheet (Danger confirm)."],
        variants=V, captions=caps, extras=extras,
        themes=["State=Closed, Size=Large", "State=Open, Size=Ring"],
        motion=[("Open · bloom (LAUNCH, 24 ms stagger by angle)", [mf("0 ms · scrim starts", 0.0), mf("~90 ms · inner ring leaves", 0.3), mf("~180 ms · overshoot", 0.6), mf("settled", 1.0)]),
                ("Close · back into the tile (CLOSE)", [mf("0 ms", 1.0), mf("~120 ms", 0.35), mf("caught · SETTLE", 0.0)])])
