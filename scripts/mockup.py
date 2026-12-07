#!/usr/bin/env python3
"""Frame README screenshots in a drawn Pixel-style phone body.

Usage: scripts/mockup.py [SRC_DIR] [OUT_DIR]
Defaults: docs/screenshots -> docs/screenshots/framed

Every frame is drawn here with Pillow (no third-party frame assets): rounded
aluminium-look body, thin even black bezel, centred punch-hole camera and
power + volume keys on the right edge. Output is transparent WebP, all the
same size, with the keys mirrored by equal padding on the left so the phone
sits centred.
"""
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

SS = 3  # supersampling factor for smooth edges

# Geometry in output pixels, relative to a 540 px wide screen.
BEZEL = 13          # black glass border around the display
RIM = 5             # metal frame outside the glass
SCREEN_R = 46       # display corner radius
CAM_R = 10          # punch-hole radius
CAM_TOP = 24        # punch-hole centre from top of display
KEY_W = 4           # how far the keys stick out
PAD = 10            # transparent margin (room for keys + shadow)


def rr(draw, box, r, fill):
    draw.rounded_rectangle([int(v) for v in box], radius=int(r), fill=fill)


def frame(shot: Image.Image) -> Image.Image:
    sw, sh = shot.size
    scale = sw / 540
    b, rim, sr = BEZEL * scale, RIM * scale, SCREEN_R * scale
    kw, pad = KEY_W * scale, PAD * scale
    body_w, body_h = sw + 2 * (b + rim), sh + 2 * (b + rim)
    W, H = round(body_w + 2 * pad), round(body_h + 2 * pad)

    s = SS
    img = Image.new("RGBA", (W * s, H * s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    x0, y0 = pad * s, pad * s
    x1, y1 = x0 + body_w * s, y0 + body_h * s

    # Side keys (right edge): power, then a longer volume rocker.
    key = (58, 60, 64, 255)
    for top, length in ((0.20, 0.07), (0.30, 0.13)):
        ky = y0 + top * body_h * s
        rr(d, (x1 - 2 * s, ky, x1 + kw * s, ky + length * body_h * s), 2 * s * scale, key)

    # Metal rim: light edge, then darker band, so it reads on white and black.
    outer_r = (sr + b + rim) * s
    rr(d, (x0, y0, x1, y1), outer_r, (120, 124, 130, 255))
    rr(d, (x0 + 1.2 * s * scale, y0 + 1.2 * s * scale, x1 - 1.2 * s * scale, y1 - 1.2 * s * scale),
       outer_r - 1.2 * s * scale, (44, 46, 50, 255))
    # Glass / bezel.
    gx0, gy0 = x0 + rim * s, y0 + rim * s
    gx1, gy1 = x1 - rim * s, y1 - rim * s
    rr(d, (gx0, gy0, gx1, gy1), (sr + b) * s, (8, 8, 10, 255))

    # Display with rounded corners.
    sx0, sy0 = round(gx0 + b * s), round(gy0 + b * s)
    big = shot.convert("RGBA").resize((sw * s, sh * s), Image.LANCZOS)
    mask = Image.new("L", big.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, big.width - 1, big.height - 1],
                                           radius=int(sr * s), fill=255)
    img.paste(big, (sx0, sy0), mask)

    # Punch-hole camera, centred, with a faint lens ring.
    cx, cy = sx0 + big.width / 2, sy0 + CAM_TOP * scale * s
    cr = CAM_R * scale * s
    d.ellipse([cx - cr, cy - cr, cx + cr, cy + cr], fill=(4, 4, 6, 255))
    lr = cr * 0.45
    d.ellipse([cx - lr, cy - lr, cx + lr, cy + lr], fill=(22, 26, 36, 255))

    out = img.resize((W, H), Image.LANCZOS)

    # Soft drop shadow under the phone.
    alpha = out.getchannel("A").point(lambda a: a * 0.35)
    shadow = Image.new("RGBA", out.size, (0, 0, 0, 0))
    shadow.putalpha(alpha.filter(ImageFilter.GaussianBlur(4 * scale)))
    canvas = Image.new("RGBA", out.size, (0, 0, 0, 0))
    canvas.alpha_composite(shadow, (0, round(2 * scale)))
    canvas.alpha_composite(out)
    return canvas


def main():
    src = Path(sys.argv[1] if len(sys.argv) > 1 else "docs/screenshots")
    dst = Path(sys.argv[2] if len(sys.argv) > 2 else src / "framed")
    dst.mkdir(parents=True, exist_ok=True)
    for f in sorted(src.glob("*.webp")) + sorted(src.glob("*.png")):
        out = dst / (f.stem + ".webp")
        frame(Image.open(f)).save(out, "WEBP", quality=90, method=6)
        print(out)


if __name__ == "__main__":
    main()
