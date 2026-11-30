#!/usr/bin/env python3
"""Contact sheet of a --shots dir: scripts/desktop/sheet.py SHOTS_DIR [out.png]
Labels each frame with its file name; 5 per row, half size."""
import os, sys
from PIL import Image, ImageDraw

d = sys.argv[1]
out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(d, "sheet.png")
files = sorted(f for f in os.listdir(d) if f.endswith(".png") and f != os.path.basename(out))
ims = [Image.open(os.path.join(d, f)).convert("RGB") for f in files]
if not ims:
    sys.exit("no shots")
w, h = ims[0].width // 2, ims[0].height // 2
cols = min(5, len(ims)); rows = (len(ims) + cols - 1) // cols
sheet = Image.new("RGB", (cols * (w + 8) + 8, rows * (h + 28) + 8), (24, 24, 28))
dr = ImageDraw.Draw(sheet)
for i, (f, im) in enumerate(zip(files, ims)):
    x, y = 8 + (i % cols) * (w + 8), 8 + (i // cols) * (h + 28)
    sheet.paste(im.resize((w, h)), (x, y + 20))
    dr.text((x, y + 4), f[:-4], fill=(230, 230, 230))
sheet.save(out)
print(out)
