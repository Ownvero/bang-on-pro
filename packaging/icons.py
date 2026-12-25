#!/usr/bin/env python3
"""Draws the app icons and the wordmark from assets/brand/bang-on-pro.png, the 1024 px master.

    python3 packaging/icons.py        (needs Pillow and NumPy; on a Mac it writes the .icns too)

Up to 48 px the name can't be read, so those sizes show only its red power sign.
"""

import pathlib
import shutil
import subprocess
import tempfile

import numpy as np
from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
BRAND, ICONS = ROOT / "assets/brand", ROOT / "assets/app-icon"
APP_ID = "ai.storyteller.filmcraft"
TILE = (100, 100, 924, 924)

master = Image.open(BRAND / "bang-on-pro.png").convert("RGBA")
px = np.asarray(master).astype(float)
inside = np.zeros(px.shape[:2], bool)
inside[400:620, 150:880] = True
r, g, b = px[..., 0], px[..., 1], px[..., 2]
# ink over the near-black tile: white is bright in every channel, the sign only in red
white = np.clip((np.minimum(np.minimum(r, g), b) - 30) / 215, 0, 1) * inside
red = np.clip((r - g - 12) / 185, 0, 1) * inside
RED = np.array([232, 37, 47])


def crop(a, pad=0):
    ys, xs = np.where(a > 0.5)
    return xs.min() - pad, ys.min() - pad, xs.max() + 1 + pad, ys.max() + 1 + pad


def wordmark(ink):
    alpha = np.maximum(white, red)
    share = (red / np.maximum(white + red, 1e-6))[..., None]
    rgb = RED * share + np.array(ink) * (1 - share)
    out = np.dstack([rgb, alpha * 255]).round().astype(np.uint8)
    return Image.fromarray(out, "RGBA").crop(tuple(int(v) for v in crop(alpha, 2)))


wordmark((255, 255, 255)).save(BRAND / "wordmark-white.png")
wordmark((20, 20, 22)).save(BRAND / "wordmark-dark.png")


def small(size):
    """The power sign on the tile, drawn large and scaled down."""
    n = 1024
    im = Image.new("RGBA", (n, n))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, n - 1, n - 1), n * 0.22, fill=(17, 18, 21, 255))
    c, red_r, ring, w = n / 2, n * 0.40, n * 0.215, n * 0.075
    d.ellipse((c - red_r, c - red_r, c + red_r, c + red_r), fill=(*RED, 255))
    d.arc((c - ring, c - ring, c + ring, c + ring), -58, 238, fill=(17, 18, 21, 255), width=int(w))
    d.rounded_rectangle((c - w / 2, c - ring * 1.25, c + w / 2, c + ring * 0.05), w / 2, fill=(17, 18, 21, 255))
    return im.resize((size, size), Image.LANCZOS)


full = master.crop(TILE)


def tile(size):
    return small(size) if size <= 48 else full.resize((size, size), Image.LANCZOS)


def mac(size):
    """On Apple's grid: the tile is 824 of 1024."""
    body = round(size * 824 / 1024)
    im = Image.new("RGBA", (size, size))
    im.alpha_composite(tile(body) if size > 48 else small(body), ((size - body) // 2, (size - body) // 2))
    return im


tile(1024).save(ICONS / "filmcraft-1024.png")
mac(512).save(ICONS / "filmcraft-macos-512.png")
for s in (16, 24, 32, 48, 64, 128, 256, 512):
    tile(s).save(ICONS / f"hicolor/{s}x{s}/apps/{APP_ID}.png")
tile(128).save(ROOT / "apps/filmcraft-web/web/favicon.png")
with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    parts = []
    for s in (16, 20, 24, 32, 40, 48, 64, 128, 256):
        tile(s).save(tmp / f"{s}.png")
        parts.append(str(tmp / f"{s}.png"))
    subprocess.run(["cargo", "run", "-q", "-p", "xtask", "--", "ico", str(ICONS / "filmcraft.ico"), *parts], cwd=ROOT, check=True)
    if shutil.which("iconutil"):
        folder = tmp / "a.iconset"
        folder.mkdir()
        for s in (16, 32, 128, 256, 512):
            mac(s).save(folder / f"icon_{s}x{s}.png")
            mac(s * 2).save(folder / f"icon_{s}x{s}@2x.png")
        subprocess.run(["iconutil", "-c", "icns", "-o", str(ICONS / "filmcraft.icns"), str(folder)], check=True)
