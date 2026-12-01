#!/usr/bin/env python3
"""Check a uiautomator dump of Tang (Phase 8 a11y, 10a pass).

usage: a11y-dump-check.py DUMP.xml DENSITY_DPI [label]
Flags, for every clickable Tang node: hit area under 48 dp, no label
(text and content-desc empty), and overlap > 4 px with another clickable
(nodes that contain each other are a parent/child pair, not an overlap).
Exits 1 when anything is flagged.
"""
import re, sys, xml.etree.ElementTree as ET

path, dpi = sys.argv[1], int(sys.argv[2])
tag = sys.argv[3] if len(sys.argv) > 3 else path
px48 = 48 * dpi / 160 - 1  # 1 px rounding slack
nodes = []
for n in ET.parse(path).iter("node"):
    if n.get("package") != "dev.physics515.tang" or n.get("clickable") != "true":
        continue
    x1, y1, x2, y2 = map(int, re.findall(r"\d+", n.get("bounds")))
    if x2 <= x1 or y2 <= y1:
        continue
    label = (n.get("content-desc") or n.get("text") or "").strip()
    nodes.append((x1, y1, x2, y2, label))
bad = []
for (x1, y1, x2, y2, l) in nodes:
    if min(x2 - x1, y2 - y1) < px48:
        bad.append(f"small {x2-x1}x{y2-y1}px {l!r} @{x1},{y1}")
    if not l:
        bad.append(f"unlabelled @{x1},{y1} {x2-x1}x{y2-y1}")
def inside(a, b):
    return a[0] >= b[0] and a[1] >= b[1] and a[2] <= b[2] and a[3] <= b[3]
for i, a in enumerate(nodes):
    for b in nodes[i + 1:]:
        ox = min(a[2], b[2]) - max(a[0], b[0]); oy = min(a[3], b[3]) - max(a[1], b[1])
        if ox > 4 and oy > 4 and not inside(a, b) and not inside(b, a):
            bad.append(f"overlap {ox}x{oy}px {a[4]!r} / {b[4]!r}")
print(f"{tag}: {len(nodes)} clickables, {len(bad)} issues")
for b in bad:
    print("  " + b)
sys.exit(1 if bad else 0)
