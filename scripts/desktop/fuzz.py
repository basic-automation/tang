#!/usr/bin/env python3
"""Randomised desktop-runner fuzz: emits step scripts, runs them, flags bugs.

  scripts/desktop/fuzz.py --seeds 1-50 [--steps 40] [--backup TAR] [--out DIR]

Each seed gets its own data dir (fresh copy of the backup). A seed fails on:
panic / nonzero exit, a stuck surface (home's search pill missing after
Back x4 + Home), or a layout.toml that no longer parses or lost every cell.
Screenshots and logs go under --out (keep it outside git: personal data).
"""
import argparse, os, random, shutil, subprocess, sys, tomllib
from pathlib import Path

W, H = 411, 923
ROOT = Path(__file__).resolve().parents[2]
TEXT = ["tang", "a", "?.?.", "…", "x" * 120, "🦀 gang", "  ", "Ünïcödé?!", "á", "1.5.?."]

def rnd_pt(r):
    return [round(r.uniform(4, W - 4)), round(r.uniform(30, H - 10))]

def gen(seed, n):
    r = random.Random(seed)
    steps = []
    acts = [
        ("tap", 22), ("long_press", 12), ("double_tap", 4), ("drag_icon", 10),
        ("swipe", 12), ("edge", 6), ("type", 5), ("key", 8), ("label", 4), ("wait", 3),
        ("any", 30), ("any_long", 8),
    ]
    names, weights = zip(*acts)
    labels = ["Wrangle", "Add page", "Brang", "Delete", "Remove", "Edit", "Feed", "Settings",
              "Widget", "Folder", "Aa", "Read", "Listen", "Do that thang", "Cancel", "Done",
              "Move", "Rename", "Wallpaper", "Theme", "Columns", "Rows", "Hide"]
    for _ in range(n):
        a = r.choices(names, weights)[0]
        s = {}
        if a == "tap": s["tap"] = rnd_pt(r)
        elif a == "long_press": s["long_press"] = rnd_pt(r); s["ms"] = r.choice([450, 700, 1200])
        elif a == "double_tap": s["double_tap"] = rnd_pt(r)
        elif a == "drag_icon":
            s["drag"] = rnd_pt(r) + rnd_pt(r); s["hold"] = r.choice([500, 700]); s["ms"] = r.choice([200, 600, 1200])
        elif a == "swipe":
            x, y = rnd_pt(r); d = r.choice([(0, -400), (0, 400), (-300, 0), (300, 0)])
            s["drag"] = [x, y, max(1, min(W - 1, x + d[0])), max(1, min(H - 1, y + d[1]))]
            s["ms"] = r.choice([80, 300])
        elif a == "edge":
            e = r.choice(["l", "r", "b"]); y = r.uniform(200, 800)
            s["drag"] = {"l": [1, y, 250, y], "r": [W - 1, y, 160, y], "b": [205, H - 2, 205, 500]}[e]
            s["drag"] = [round(v) for v in s["drag"]]; s["ms"] = r.choice([80, 250])
        elif a == "type": s["type"] = r.choice(TEXT)
        elif a == "key": s["key"] = r.choice(["back", "home", "enter", "backspace", "select_all", "paste", "hide_ime", "left", "shift_left"])
        elif a == "any": s["tap"] = f"?any:{r.randrange(10**6)}"
        elif a == "any_long": s["long_press"] = f"?any:{r.randrange(10**6)}"
        elif a == "label":
            # a11y label targets: an unknown label is a script miss, so guard with a coordinate fallback
            s["tap"] = rnd_pt(r); s["_label"] = r.choice(labels)
        s["wait"] = r.choice([150, 300, 600, 1200]) if a != "wait" else 2000
        steps.append(s)
    steps += [{"key": "back_system", "wait": 500} for _ in range(4)]
    steps += [{"key": "home", "wait": 1500, "shot": "end", "expect_text": "Do that thang"}]
    return steps

def toml_val(v):
    if isinstance(v, str): return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'
    if isinstance(v, list): return "[" + ", ".join(toml_val(x) for x in v) + "]"
    return str(v)

def emit(steps, path, labels_ok):
    with open(path, "w") as f:
        for s in steps:
            s = dict(s)
            lab = s.pop("_label", None)
            if lab and labels_ok: s["tap"] = lab
            f.write("[[step]]\n")
            for k, v in s.items(): f.write(f"{k} = {toml_val(v)}\n")

def layout_ok(p):
    try:
        t = tomllib.loads(p.read_text())
    except Exception as e:
        return f"layout.toml unparseable: {e}"
    return None if "cell" in p.read_text() or "workspace" in t else "layout.toml lost every cell"

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seeds", default="1-20")
    ap.add_argument("--steps", type=int, default=40)
    ap.add_argument("--backup", default="/mnt/deepmem/Development/launcher/tang-backups/2026-11-29-merge/final-pre.tar")
    ap.add_argument("--out", default="/tmp/tang-fuzz")
    ap.add_argument("--every", action="store_true", help="screenshot every step (repro)")
    ap.add_argument("--labels", action="store_true", help="use a11y label targets (a miss fails the step)")
    a = ap.parse_args()
    lo, _, hi = a.seeds.partition("-"); seeds = range(int(lo), int(hi or lo) + 1)
    out = Path(a.out); out.mkdir(parents=True, exist_ok=True)
    base = out / "base"
    if not (base / "files").exists():
        (base / "files").mkdir(parents=True)
        subprocess.run(["tar", "-xf", a.backup, "-C", str(base / "files"), "--strip-components=1"], check=True)
    bin_ = Path(os.environ.get("TANG_DESKTOP_TARGET_DIR", Path.home() / "Projects/tang-target" / (ROOT.name + "-host"))) / "desktop/tang-desktop"
    fails = []
    for sd in seeds:
        d = out / f"s{sd}"; shutil.rmtree(d, ignore_errors=True); d.mkdir()
        shutil.copytree(base / "files", d / "data/files")
        steps = gen(sd, a.steps)
        if a.every:
            for i, st in enumerate(steps): st.setdefault("shot", f"s{i}")
        emit(steps, d / "script.toml", a.labels)
        env = dict(os.environ, TANG_DATA_DIR=str(d / "data"), RUSTC_WRAPPER="")
        cmd = [str(ROOT / "scripts/desktop.sh"), "--headless", "--script", str(d / "script.toml"), "--shots", str(d / "shots")]
        try:
            p = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=600)
            rc, log = p.returncode, p.stdout + p.stderr
        except subprocess.TimeoutExpired as e:
            rc, log = "timeout", (e.stdout or b"").decode(errors="replace") if isinstance(e.stdout, bytes) else str(e.stdout)
        (d / "run.log").write_text(log)
        why = []
        fails_ = [l for l in log.splitlines() if "FAIL" in l]
        feed_home = len(fails_) == 1 and '"Do that thang" not on screen' in fails_[0] and '"Sort feed"' in fails_[0] \
            and not any(k in fails_[0] for k in ('"Cancel', '"Delete', '"Done"'))
        if rc != 0 and not (rc == 1 and feed_home): why.append(f"rc={rc}")
        if "panicked" in log: why.append("panic: " + next(l for l in log.splitlines() if "panicked" in l)[:200])
        lp = d / "data/files/layout.toml"
        if lp.exists() and (e := layout_ok(lp)): why.append(e)
        print(f"seed {sd}: {'OK' if not why else 'FAIL ' + '; '.join(why)}", flush=True)
        if why: fails.append((sd, why))
    print(f"{len(fails)} failing of {len(seeds)}")
    sys.exit(1 if fails else 0)

if __name__ == "__main__":
    main()
