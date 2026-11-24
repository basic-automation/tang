"""Polished build: token-bound screens on organised pages, annotations as captions, status bars, and the Components library."""
import sys, os, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build as K
import lib as L          # reuses lib's MCP client (rpc/tool/cmd/batch)

W, H = K.W, K.H
ROLE = {"bg": "bg", "surface": "surface", "text": "text", "dim": "text_dim", "accent": "accent", "accent2": "accent2", "muted": "muted", "hl": "highlight"}

# ---------- theme dicts become variable-aware ----------
VT, MODE_OF = {}, {}
for src in (K.THEMES, K.OMARCHY):
    for name, th in list(src.items()):
        vt = {}
        for k, v in th.items():
            if k in ROLE: vt[k] = K.Var(v, ROLE[k]); vt[k].theme = name
            else: vt[k] = v
        src[name] = vt; VT[name] = vt; MODE_OF[id(vt)] = name
OUTRUN = L.THEMES_ALL["Outrun"]

# ---------- annotations ----------
ANN = {}        # top frame ref -> list of notes
TITLE = {}      # top frame ref -> caption title
MODE = {}       # top frame ref -> theme mode name
CUR = {"b": None}
REAL_HINTS = ("Drop to add", "Dock full", "lands here", "Home is full", "Hold over", "scroll for more", "Drawer slides away", "FREQUENT")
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


LIB = {}   # component name -> id on the Components page (filled before screens are built)


def lib_ids():
    pl = {q["name"]: q["id"] for q in L.cmd("page.list")}
    L.cmd("page.select", {"id": pl["Components"]})
    doc = L.tool("inspect_document", {"depth": 1, "fields": ["name", "type"]})
    pg = [q for q in doc["pages"] if "children" in q][0]
    for c in pg["children"]:
        if c.get("type") in ("COMPONENT", "COMPONENT_SET"): LIB[c["name"]] = c["id"]


def lib_instance(b, f, name, x, y):
    """Place an instance of a library component; it inherits the frame's Theme mode."""
    b.steps.append({"command": "instance.create", "params": {"component": LIB[name], "parent": f, "x": x, "y": y}})


def theme_tag(b, f, t, name):
    top = b.top(f)
    if "Status bar" in LIB and b.parent.get(f["$ref"] if isinstance(f, dict) else f) is None: lib_instance(b, f, "Status bar", 0, 0)
    else: status_bar(b, f, t)
    TITLE[top] = name
    m = MODE_OF.get(id(t))
    if m: MODE[top] = m


def gbar(b, f, t):
    if "Gesture bar" in LIB: lib_instance(b, f, "Gesture bar", 0, H - 22)
    else: b.rect(f, W / 2 - 54, H - 14, 108, 4, t["text"], 2, opacity=0.7)


for nm, fn in (("hint", hint), ("haptic", haptic), ("note", note), ("theme_tag", theme_tag), ("gbar", gbar)):
    setattr(K, nm, fn)


# ---------- page builds ----------
PAGES = {
    "Search & popup": ["tabs2"],
    "Home, dock & drawer": ["phase4v2"],
    "Density": ["density", "desktop"],
    "Folders": ["folders"],
    "Workspaces & themes": ["phase5", "bundles"],
    "Glance & icons": ["phase6"],
    "Feed": ["phase7", "ranking"],
    "GrapheneOS": ["recordings"],
    "Cover": ["wallpapers"],
}


def build_section(sec):
    """Run build.py's __main__ branch for `sec` into a fresh B and return it."""
    b = K.B(); CUR["b"] = b
    src = open(K.__file__).read()
    main = src[src.index('if __name__ == "__main__":'):]
    body = main.replace('if __name__ == "__main__":', 'if True:').replace('sec = sys.argv[1]; b = B(); X0, GAP = 0, W + 80', f'sec = {sec!r}; X0, GAP = 0, W + 80')
    body = body.replace('    b.dump(f"{sec}.json", sec)\n    print(sec, len(b.steps), "steps")', '')
    g = dict(vars(K)); g["b"] = b
    exec(body, g)
    return b


def captions(b):
    for ref, (nm, x, y, w, h) in b.frames.items():
        if ref not in TITLE and ref not in ANN: continue
        yy = y + h + 18
        if ref in TITLE:
            b._add({"type": "text", "x": x, "y": yy, "text": TITLE[ref], "name": "caption", "props": dict(K.SUBF, fontSize=16, fill="#13304A")}); yy += 26
        for n_ in ANN.get(ref, []):
            b._add({"type": "text", "x": x, "y": yy, "width": w, "text": "• " + n_, "name": "note",
                    "props": dict(K.BODY, fontSize=11.5, fill="#2F6E99", textAutoResize="height")})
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


def finish(b):
    """Captions, mode binding, then shift the section so it starts at the page origin."""
    resolve_vars(b)
    captions(b)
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


def clear_page(pid):
    L.cmd("page.select", {"id": pid})
    doc = L.tool("inspect_document", {"depth": 1, "fields": ["name"]})
    pg = [p for p in doc["pages"] if p.get("id") == pid or "children" in p]
    kids = [c["id"] for p in pg if "children" in p for c in p["children"]]
    if kids: L.cmd("edit.delete", {"ids": kids})


def run_page(page, secs, pl):
    clear_page(pl[page])
    off = 0
    for sec in secs:
        ANN.clear(); TITLE.clear(); MODE.clear()
        b = build_section(sec)
        finish(b)
        for s_ in b.steps:
            if s_["command"] == "node.create" and "parent" not in s_["params"]: s_["params"]["y"] += off
        L.cmd("page.select", {"id": pl[page]})
        L.batch(b.steps, f"{page}: {sec}")
        tops = [s_["params"] for s_ in b.steps if s_["command"] == "node.create" and "parent" not in s_["params"]]
        off = max(p.get("y", 0) + p.get("height", 60) for p in tops) + 260
        print(page, sec, len(b.steps), "steps")


# ---------- Components ----------
def components(pid):
    clear_page(pid)
    L.cmd("page.select", {"id": pid})
    t = VT["Chevron"]
    groups = []           # (set name, [(variant name, builder fn, w, h)])

    def comp(fn, w, h):
        return (fn, w, h)

    groups.append(("Search pill", [(f"State={st}, Keyboard={kb}", (lambda st=st, kb=kb: lambda b, f: K.pill(b, f, t, 0, q=(None if st == "Empty" else ("744" if kb == "ABC" else "sig")), kb=kb))(), W, 60)
                                    for st in ("Empty", "Typing") for kb in ("T9", "ABC")]))
    groups.append(("Letter tile", [(f"Size={s}", (lambda s=s: lambda b, f: K.tile(b, f, 4, 4, s, "S", t, t["accent"]))(), s + 10, s + 10) for s in (54, 30, 22)]))
    groups.append(("Tinted icon", [(f"Size={s}", (lambda s=s: lambda b, f: K.tinted_icon(b, f, t, s / 2 + 4, 4, s, "S"))(), s + 10, s + 10) for s in (54, 30)]))
    groups.append(("Label chip", [("Default", lambda b, f: K.label_chip(b, f, t, 48, 4, "Calendar"), 96, 26)]))
    groups.append(("Result row", [(f"State={st}", (lambda st=st: lambda b, f: K.results_v2(b, f, t, [("Signal", "app · 42 opens")], 0 if st == "Pressed" else None, 0, 56,
                                                                                         offline=(("Signal",) if st == "Offline" else ())))(), W, 60)
                                  for st in ("Default", "Pressed", "Offline")]))
    groups.append(("Round button", [(f"Icon={ic}", (lambda ic=ic: lambda b, f: (b.ell(f, 22, 22, 16, t["muted"]), K.ICONS[ic](b, f, 10, 10, t["text"])))(), 44, 44)
                                    for ic in ("info", "hide", "trash", "open")]))
    groups.append(("Toggle", [(f"Value={'On' if on else 'Off'}", (lambda on=on: lambda b, f: K.toggle(b, f, t, 4, 4, on))(), 44, 28) for on in (True, False)]))
    groups.append(("Chip", [(f"Selected={sel}", (lambda sel=sel: lambda b, f: (b.rect(f, 0, 0, 90, 30, t["text"] if sel else t["surface"], 15, stroke=t["text"], sw=1.5),
                                                                              b.text(f, "Tech", 0, 7, K.BODY, 12.5, t["bg"] if sel else t["text"], w=90, align="center")))(), 92, 32)
                            for sel in (True, False)]))
    groups.append(("Hint pill", [("Default", lambda b, f: _orig_hint(b, f, t, 120, 0, "Dock full · swap with Camera"), 240, 26)]))
    groups.append(("Status bar", [("Default", lambda b, f: status_bar(b, f, t), W, 40)]))
    groups.append(("Workspace bar", [(f"Current={w}", (lambda i=i: lambda b, f: K.ws_chips(b, f, t, 8, i))(), W, 44) for i, w in enumerate(K.WS)]))
    groups.append(("Glance", [("Kind=Date", lambda b, f: K.glance(b, f, t, 10, K.GL_FULL, weather="14°"), W, 76),
                              ("Kind=Event", lambda b, f: K.glance(b, f, t, 10, [(K.g_cal, "13:00 – 13:30 · Room 3", None)], headline="Standup in 25 min", weather="14°"), W, 76)]))
    groups.append(("Folder tile", [("Size=Large", lambda b, f: K.folder_tile(b, f, t, 34, 6, 54, "Social", K.SOCIAL, label=True), 70, 96),
                                   ("Size=Small", lambda b, f: K.folder_tile(b, f, t, 20, 10, 26, "Social", K.SOCIAL, label=False), 44, 44)]))
    groups.append(("Feed card", [("Type=Hero", lambda b, f: K.hero_card(b, f, t, 4, 4, W - 32, K.ARTICLES[0], 3), W - 20, 300),
                                 ("Type=Compact", lambda b, f: K.compact_card(b, f, t, 4, 4, W - 32, K.ARTICLES[2], 8), W - 20, 108)]))
    groups.append(("Recording row", [(f"State={st}", (lambda st=st: lambda b, f: K.rec_row(b, f, t, 4, 4, W - 32, K.RECS[0][1][0], expanded=(st == "Playing"),
                                                                                        selected=(True if st == "Selected" else None)))(), W - 20, 212 if st == "Playing" else 74)
                                     for st in ("Default", "Playing", "Selected")]))
    groups.append(("Gesture bar", [("Default", lambda b, f: b.rect(f, W / 2 - 54, 8, 108, 4, t["text"], 2, opacity=0.7), W, 20)]))

    b = K.B(); CUR["b"] = b
    roots = []              # (group index, variant name, ref)
    b._add({"type": "text", "x": 0, "y": 0, "text": "Components · tang-ui", "props": dict(K.SUBF, fontSize=34, fill="#13304A")})
    b._add({"type": "text", "x": 0, "y": 50, "width": 1500, "text": "Main components bound to the Theme variables (default mode Chevron). The previews on the right are instances set to other modes.",
            "props": dict(K.BODY, fontSize=13, fill="#2F6E99", textAutoResize="height")})
    y = 120
    for gi, (gname, variants) in enumerate(groups):
        b._add({"type": "text", "x": 0, "y": y, "text": gname, "props": dict(K.SUBF, fontSize=18, fill="#13304A")})
        x = 0; rowh = 0; y += 34
        for vname, fn, w, h in variants:
            f = b.frame(vname, x, y, w, h, "#00000000", clip=False)
            fn(b, f)
            roots.append((gi, vname, f))
            x += w + 40; rowh = max(rowh, h)
        y += rowh + 60
    b.steps.insert(0, {"as": "board", "command": "node.create", "params": {"type": "rectangle", "name": "board", "x": -60, "y": -60, "width": 4100, "height": y + 160,
                       "props": {"fill": "#F4EDE1", "cornerRadius": 40, "locked": True}}})
    for s_ in b.steps:   # library components always bind (default mode Chevron)
        s_.pop("_th", None)
        pr = s_.get("params", {}).get("props") or {}
        for k in ("fill", "stroke"):
            if isinstance(pr.get(k), dict) and "$var" in pr[k]: pr[k] = {"$var": pr[k]["$var"]}
    out = L.batch(b.steps, "Components")
    idmap = {}
    for st, res in zip(b.steps, out):
        if st.get("as") and isinstance(res, dict) and "id" in res: idmap[st["as"]] = res["id"]
    sets = []
    for gi, (gname, variants) in enumerate(groups):
        ids = [idmap[r["$ref"]] for g, vn, r in roots if g == gi]
        made = L.cmd("component.createMultiple", {"ids": ids})
        cids = [m["id"] if isinstance(m, dict) else m for m in (made if isinstance(made, list) else made.get("ids", made.get("components", [])))] or ids
        if len(variants) > 1:
            res = L.cmd("component.combineVariants", {"ids": cids})
            sid = res.get("id") if isinstance(res, dict) else None
            if sid: L.tool("set_properties", {"ids": [sid], "props": {"name": gname, "stroke": "none"}})
            sets.append((gname, sid or cids[0]))
        else:
            L.tool("set_properties", {"ids": cids, "props": {"name": gname}})
            sets.append((gname, cids[0]))
    print("components:", len(sets))
    return sets


def themed_previews(sets, pid):
    """Instances of a few components in other Theme modes, to show the tokens at work."""
    L.cmd("page.select", {"id": pid})
    show = [s for s in sets if s[0] in ("Search pill", "Result row", "Glance", "Feed card", "Recording row", "Workspace bar", "Chip", "Toggle")]
    x0 = 2000
    for j, mode in enumerate(("Topo", "Tokyo Night", "Gruvbox", "Rosé Pine Dawn")):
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
        themed_previews(sets, pl["Components"])
    if any(pg in what or "all" in what for pg in PAGES): lib_ids(); print("library:", sorted(LIB))
    for page, secs in PAGES.items():
        if page in what or "all" in what:
            run_page(page, secs, pl)
    L.P_.stdin.close(); L.P_.wait(timeout=10)
