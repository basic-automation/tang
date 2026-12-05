#!/usr/bin/env python3
"""Fire every settings_catalog.toml entry's intent on the phone (as Tang would:
action + component + string extras), falling back along `fallback`, and report
entries that resolve to nothing. ROADMAP Phase 8: 'all 100 entries open their
page or a known parent, 0 ActivityNotFound / SecurityException'.
  python3 scripts/regress/settings-catalog.py"""
import subprocess, tomllib, time, sys
cat = {s["id"]: s for s in tomllib.load(open("crates/core/data/settings_catalog.toml", "rb"))["setting"]}
def fire(s):
    cmd = ["adb", "shell", "am", "start", "-W"]
    if s.get("action"): cmd += ["-a", s["action"]]
    if s.get("component"): cmd += ["-n", "'" + s["component"] + "'"]
    for k, v in (s.get("extras") or {}).items():
        cmd += ["--es", "'" + k + "'", "'" + str(v) + "'"]
    if s.get("data"): cmd += ["-d", "'" + s["data"] + "'"]
    out = subprocess.run(cmd, capture_output=True, text=True).stdout + subprocess.run(["true"]).__str__()
    return not any(e in out for e in ("Error", "Exception", "unable to resolve", "does not exist"))
bad = []; parent = 0
for sid, s in cat.items():
    seen, cur, ok = set(), s, False
    while cur and cur["id"] not in seen:
        seen.add(cur["id"])
        if fire(cur): ok = True; break
        cur = cat.get(cur.get("fallback") or "")
    if ok and cur is not s: parent += 1
    if not ok: bad.append(sid)
    subprocess.run(["adb", "shell", "input", "keyevent", "KEYCODE_HOME"]); time.sleep(0.3)
print(f"{len(cat)} entries: {len(cat)-len(bad)} open ({parent} via fallback), {len(bad)} fail: {bad}")
sys.exit(1 if bad else 0)
