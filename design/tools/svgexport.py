"""Write the Retro Stripe wallpapers as SVG from build.py's wp_* generators (same shapes
as the design frames). viewBox = the design frame (412 x 892); preserveAspectRatio
"xMidYMid slice" = cover: any screen size or orientation fills without distortion."""
import sys, os
sys.path.insert(0, os.path.dirname(__file__))
import build as K

def col(c): return "none" if c in (None, "none") else str(c)[:7]

def to_svg(name, out):
    bg, fn = next((bg, fn) for n, bg, fn in K.WALL if n == name)
    b = K.B(); f = b.frame(name, 0, 0, K.W, K.H, bg); fn(b, f)
    els = []
    for st in b.steps:
        if st.get("command") != "node.create": continue
        p = st["params"]; pr = p.get("props") or {}
        if p.get("type") == "frame": continue
        op = f' opacity="{pr["opacity"]}"' if pr.get("opacity") is not None else ""
        shadow = next((e for e in pr.get("effects", []) if e.get("type") == "dropShadow"), None)
        if p["type"] == "vector":
            tr = f' transform="translate({p["x"]:.1f} {p["y"]:.1f})"'
            stroke = col(pr.get("stroke")); sw = pr.get("strokeWeight", 0)
            fill = col(pr.get("fill"))
            els.append(f'<path d="{p["path"]}"{tr} fill="{fill}" stroke="{stroke}" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round"{op}/>')
        elif p["type"] == "ellipse":
            rx, ry = p["width"] / 2, p["height"] / 2; cx, cy = p["x"] + rx, p["y"] + ry
            if shadow:
                dx, dy = shadow["offset"]
                els.append(f'<ellipse cx="{cx + dx:.1f}" cy="{cy + dy:.1f}" rx="{rx:.1f}" ry="{ry:.1f}" fill="{col(shadow["color"])}"/>')
            stroke = f' stroke="{col(pr["stroke"])}" stroke-width="{pr.get("strokeWeight", 2)}"' if pr.get("stroke") else ""
            els.append(f'<ellipse cx="{cx:.1f}" cy="{cy:.1f}" rx="{rx:.1f}" ry="{ry:.1f}" fill="{col(pr.get("fill"))}"{stroke}{op}/>')
        elif p["type"] == "rectangle":
            r = pr.get("cornerRadius", 0) or 0
            els.append(f'<rect x="{p["x"]:.1f}" y="{p["y"]:.1f}" width="{p["width"]:.1f}" height="{p["height"]:.1f}" rx="{r}" fill="{col(pr.get("fill"))}"{op}/>')
        else:
            raise ValueError(f"unhandled node type {p['type']} in {name}")
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {K.W} {K.H}" preserveAspectRatio="xMidYMid slice">\n'
           f'<title>Tang · Retro Stripe · {name}</title>\n'
           f'<rect x="-{K.W}" y="-{K.H}" width="{3 * K.W}" height="{3 * K.H}" fill="{col(bg)}"/>\n' + "\n".join(els) + "\n</svg>\n")
    open(out, "w").write(svg)
    return len(els)

if __name__ == "__main__":
    d = sys.argv[1]
    for n, _, _ in K.WALL:
        print(n, to_svg(n, os.path.join(d, n.lower() + ".svg")))
