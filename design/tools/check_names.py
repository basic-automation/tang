"""Check a saved .figcraft: artboard names match the Theme mode they are drawn in, and no retired theme names remain.

    python3 check_names.py [design/Tang-design-system.figcraft]

1. Every top-level artboard on every page except Cover and 'Archive · early concepts' whose name carries a
   theme token ("Stone Light" ... "Tang Dark") must carry exactly its applied Theme variable mode.
   "Wallpaper (auto) Light/Dark" artboards (fixed hex, generated colours) must match the mode's Light/Dark.
2. No retired theme name (Chevron, Topo, ...) in any layer name or text outside the Archive page.
Prints every mismatch and exits 1 if there is any.
"""
import json, os, re, sys, zipfile

SKIP_ARTBOARDS = ("Cover", "Archive · early concepts")
SKIP_OLD = ("Archive · early concepts",)
THEME_TOKEN = re.compile(r"\b(Stone|Wood|Steel|Craft|Tang) (Light|Dark)\b")
AUTO_TOKEN = re.compile(r"Wallpaper \(auto\)(?: ·)? (Light|Dark)\b")
OLD = re.compile(r"\b(Chevron|Topo|Memphis|Tokyo Night|Gruvbox|Rosé|Nord|Outrun|Retro Stripe|Catppuccin|Everforest|Kanagawa|Waves|Band|Ribbon)\b")


def main(path):
    doc = json.loads(zipfile.ZipFile(path).read("document.json"))
    N = doc["nodes"]
    modes = {m["id"]: m["name"] for c in doc["variables"]["collections"] for m in c["modes"]}
    theme_col = next(c["id"] for c in doc["variables"]["collections"] if c["name"] == "Theme")
    bad = []
    for pid in doc["pages"]:
        page = N[str(pid)]; pname = page["name"]
        kids = [N[str(c)] for c in page.get("children", [])]
        if pname not in SKIP_ARTBOARDS:
            for n in kids:
                if n["type"] not in ("frame", "component", "component_set", "instance"): continue
                name = n.get("name", "")
                mode = modes.get((n.get("var_modes") or {}).get(theme_col))
                toks = [" ".join(m.groups()) for m in THEME_TOKEN.finditer(name)]
                auto = AUTO_TOKEN.findall(name)
                if not toks and not auto: continue
                if any(t != mode for t in toks):
                    bad.append(f"[name≠mode] {pname} · {name!r} drawn in {mode or 'no Theme mode'}")
                if auto and (toks or mode and any(not mode.endswith(a) for a in auto)):
                    bad.append(f"[name≠mode] {pname} · {name!r} drawn in {mode}")
        if pname in SKIP_OLD: continue
        stack = list(kids)
        while stack:
            n = stack.pop()
            stack += [N[str(c)] for c in n.get("children", []) if str(c) in N]
            for field in ("name", "characters"):
                v = n.get(field) or ""
                m = OLD.search(v)
                if m: bad.append(f"[old theme] {pname} · {field} {v[:90]!r} ({m.group(1)})")
    for line in bad: print(line)
    print(f"{len(bad)} problem(s) in {os.path.basename(path)}")
    return 1 if bad else 0


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "..", "Tang-design-system.figcraft")))
