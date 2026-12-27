"""Draws assets/mach9.ico: the pointer of the show, on a dark tile.

Only to change the picture: python tools/icon.py (needs Pillow)."""
from pathlib import Path
from PIL import Image, ImageDraw

ARROW = [(0, 0), (0, 21), (5.2, 16.4), (8.8, 24.4), (12.6, 22.7), (9.1, 15), (15.8, 14.6)]
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def draw(size):
    n = size * 8
    im = Image.new("RGBA", (n, n))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, n - 1, n - 1), n * 0.22, fill=(20, 23, 31, 255))
    # Three lines behind the pointer, as if it had come from there.
    for y, left, right in ((0.36, 0.12, 0.30), (0.52, 0.17, 0.33), (0.68, 0.12, 0.36)):
        if size >= 32:
            t = n * 0.022
            d.rounded_rectangle((n * left, n * y - t, n * right, n * y + t), t, fill=(255, 138, 61, 150))
    k = n / (31 if size >= 32 else 27)
    x0 = n * (0.44 if size >= 32 else 0.27)
    d.polygon([(x0 + x * k, n * 0.13 + y * k) for x, y in ARROW], fill=(255, 138, 61, 255))
    return im.resize((size, size), Image.LANCZOS)


out = Path(__file__).parent.parent / "assets" / "mach9.ico"
images = [draw(s) for s in SIZES]
images[-1].save(out, append_images=images[:-1], sizes=[(s, s) for s in SIZES])
images[-1].save(out.with_suffix(".png"))
