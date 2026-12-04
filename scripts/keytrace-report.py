#!/usr/bin/env python3
"""Report for scripts/keytrace.sh: per rep, the first keystroke's path from
input injection to present, and every late present with the timing points
that led up to it. All times CLOCK_MONOTONIC (KT lines, SurfaceFlinger
--latency, KeyEvent.getEventTime() in ms).

    scripts/keytrace-report.py kt.log sf.raw
"""
import re
import statistics
import sys

kt_path, sf_path = sys.argv[1], sys.argv[2]

ev = []  # (ns, point, detail)
for line in open(kt_path, errors="replace"):
    m = re.match(r"KT (\d+) (\S+) ?(.*)", line.strip())
    if m:
        ev.append((int(m.group(1)), m.group(2), m.group(3)))
ev.sort()

reps, cur, period = [], None, 8_333_333
for line in open(sf_path):
    line = line.strip()
    if line.startswith("# rep"):
        cur = []
        reps.append(cur)
        continue
    parts = line.split()
    if len(parts) == 1 and parts[0].isdigit():
        period = int(parts[0])
    elif len(parts) == 3 and cur is not None:
        actual = int(parts[1])
        if 0 < actual < 2**62:
            cur.append(actual)

ms = lambda ns: f"{ns / 1e6:8.2f}"
late_lim = 1.5 * period
firsts = {"inject→java": [], "java→query": [], "query→render": [], "render→prepaint": [], "prepaint→paint": [], "paint→present": [], "inject→present": []}

def first(after, point, pred=lambda d: True, before=None):
    for t, p, d in ev:
        if t >= after and p == point and pred(d) and (before is None or t <= before):
            return t, d
    return None

for i, pres in enumerate(reps, 1):
    pres = sorted(set(pres))
    if not pres:
        print(f"rep {i}: no presents")
        continue
    lo, hi = pres[0] - 1_500_000_000, pres[-1]
    print(f"\n== rep {i}: {len(pres)} presents, period {period / 1e6:.2f} ms")
    # First key of the rep: the first java-key ACTION_DOWN in the window.
    jk = first(lo, "java-key", lambda d: "action=0" in d, hi)
    if jk:
        t_java, d = jk
        inj = re.search(r"event=(\d+)", d)
        t_inj = int(inj.group(1)) * 1_000_000 if inj else None
        q = first(t_java, "query", before=hi)
        r = first(q[0], "render", lambda d: 'q="t"' in d, hi) if q else None
        pp = first(r[0], "prepaint", before=hi) if r else None
        pt = first(pp[0], "paint", before=hi) if pp else None
        pr = next((p for p in pres if pt and p >= pt[0]), None)
        steps = [("inject", t_inj), ("java-key", t_java), ("query", q and q[0]), ("render", r and r[0]), ("prepaint", pp and pp[0]), ("paint", pt and pt[0]), ("present", pr)]
        base = t_inj or t_java
        print("  first key:", "  ".join(f"{n}=+{(t - base) / 1e6:.1f}" for n, t in steps if t))
        pairs = [("inject→java", t_inj, t_java), ("java→query", t_java, q and q[0]), ("query→render", q and q[0], r and r[0]),
                 ("render→prepaint", r and r[0], pp and pp[0]), ("prepaint→paint", pp and pp[0], pt and pt[0]),
                 ("paint→present", pt and pt[0], pr), ("inject→present", t_inj, pr)]
        for k, a, b in pairs:
            if a and b:
                firsts[k].append((b - a) / 1e6)
    for a, b in zip(pres, pres[1:]):
        if late_lim < b - a < 100_000_000:
            print(f"  late present: gap {(b - a) / 1e6:.1f} ms at {ms(b)}; points since the previous present:")
            for t, p, d in ev:
                if a - 2_000_000 <= t <= b:
                    print(f"    {ms(t)}  +{(t - a) / 1e6:6.2f}  {p} {d[:80]}")

print("\n== first key, median ms over reps")
for k, v in firsts.items():
    if v:
        print(f"  {k:16s} {statistics.median(v):7.2f}  (min {min(v):.2f}, max {max(v):.2f}, n={len(v)})")
