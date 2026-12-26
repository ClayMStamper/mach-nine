"""Made-up screens, busy and ready, for teaching and testing "is it done yet?".

Each example is what the pilot can know: the screen before it acted, the screen
now, and how the last third of a second moved. Everything is drawn here, so no
one's real screen is needed.
"""
import numpy as np
from PIL import Image, ImageDraw

W, H, SCALE = 160, 90, 3  # drawn larger, then shrunk, as a real capture is
FRAMES, STEP = 8, 0.045   # frames looked at, seconds apart


def shade(rng, dark):
    base = rng.integers(10, 60) if dark else rng.integers(215, 256)
    return tuple(int(np.clip(base + rng.integers(-8, 9), 0, 255)) for _ in range(3))


def ink(rng, dark):
    return tuple(int(v) for v in (rng.integers(150, 256, 3) if dark else rng.integers(0, 120, 3)))


class Screen:
    """One window: a frame, a theme, and some content."""

    def __init__(self, rng, dark=None):
        self.rng, self.dark = rng, rng.random() < .5 if dark is None else dark
        self.back = shade(rng, self.dark)
        self.bar = shade(rng, rng.random() < .5) if rng.random() < .7 else None
        self.side = rng.integers(20, 45) * SCALE if rng.random() < .35 else 0

    def base(self):
        image = Image.new("RGB", (W * SCALE, H * SCALE), self.back)
        draw = ImageDraw.Draw(image)
        if self.side:
            draw.rectangle([0, 0, self.side, H * SCALE], fill=tuple(max(0, c - 12) for c in self.back))
            for i in range(6):
                draw.rectangle([8, 40 + i * 26, self.side - 14, 44 + i * 26], fill=(128, 128, 128))
        if self.bar:
            draw.rectangle([0, 0, W * SCALE, 7 * SCALE], fill=self.bar)
        return image

    def content(self, image, seed, fill=1.0, blocks_only=False):
        rng = np.random.default_rng(seed)
        draw = ImageDraw.Draw(image)
        x0, y = self.side + 12, 10 * SCALE + int(rng.integers(0, 20))
        kind = rng.choice(["text", "cards", "form", "table", "picture", "short"])
        limit = H * SCALE * fill - 14
        if kind == "short":  # a finished page can be nearly empty
            for i in range(rng.integers(1, 4)):
                draw.rectangle([x0, y, x0 + int(rng.integers(60, 220)), y + 5 + 4 * (i == 0)], fill=ink(rng, self.dark))
                y += 18
            return
        while y < limit:
            if kind == "cards":
                h = int(rng.integers(30, 70))
                for i in range(4):
                    x = x0 + i * 112
                    draw.rectangle([x, y, x + 100, y + h], fill=tuple(int(v) for v in rng.integers(40, 220, 3)))
                y += h + 14
            elif kind == "picture":
                noise = rng.integers(0, 256, (6, 10, 3), dtype=np.uint8)
                big = Image.fromarray(noise).resize((min(400, W * SCALE - x0 - 10), 150), Image.BICUBIC)
                image.paste(big, (x0, int(y)))
                kind, y = "text", y + 164
            elif kind == "form":
                draw.rectangle([x0, y, x0 + 60, y + 4], fill=ink(rng, self.dark))
                draw.rectangle([x0, y + 9, x0 + 300, y + 25], outline=(128, 128, 128))
                y += 38
            elif kind == "table":
                for i in range(5):
                    draw.rectangle([x0 + i * 85, y, x0 + i * 85 + int(rng.integers(20, 70)), y + 4], fill=ink(rng, self.dark))
                y += 15
            else:
                draw.rectangle([x0, y, x0 + int(rng.integers(120, 420)), y + 4], fill=ink(rng, self.dark))
                y += 11 if rng.random() < .85 else 26


BUSY = ["blank", "ring", "arc", "dots", "bar", "stripe", "skeleton", "dimmed", "hourglass"]
MOVING = ["advert", "video", "caret", "clock", "ticker", "pointer"]


def loader(kind, image, screen, t, seed):
    rng = np.random.default_rng(seed)
    draw = ImageDraw.Draw(image)
    cx = int(W * SCALE * rng.uniform(.4, .65)) if rng.random() < .8 else int(W * SCALE * rng.uniform(.2, .85))
    cy = int(H * SCALE * rng.uniform(.3, .65))
    r, colour = int(rng.integers(7, 30)), ink(rng, screen.dark)
    speed, wide = rng.uniform(1, 2), max(2, r // int(rng.integers(3, 6)))
    box = [cx - r, cy - r, cx + r, cy + r]
    if kind in ("ring", "dimmed"):
        draw.ellipse(box, outline=(150, 150, 150), width=wide)
        draw.arc(box, t * 360 * speed, t * 360 * speed + 90, fill=colour, width=wide)
    elif kind == "arc":
        draw.arc(box, t * 360 * speed, t * 360 * speed + 60 + 200 * abs(np.sin(t * 2.4)), fill=colour, width=wide)
    elif kind == "hourglass":
        for i in range(8):
            a, fade = i * np.pi / 4, ((i - int(t * 12)) % 8) / 8
            x, y, s = cx + r * np.cos(a), cy + r * np.sin(a), max(2, r // 5)
            tone = tuple(int(c * fade + b * (1 - fade)) for c, b in zip(colour, screen.back))
            draw.ellipse([x - s, y - s, x + s, y + s], fill=tone)
    elif kind == "dots":
        for i in range(3):
            s = max(2, r / 3) * (.6 + .4 * np.sin(t * 7 - i))
            draw.ellipse([cx + i * r - s, cy - s, cx + i * r + s, cy + s], fill=colour)
    elif kind in ("bar", "stripe"):
        half = int(rng.integers(40, 130))
        draw.rectangle([cx - half, cy, cx + half, cy + 6], fill=(140, 140, 140))
        done = min(1, .1 + t * rng.uniform(.1, .5)) if kind == "bar" else None
        left = cx - half if done else cx - half + (t * 160 * speed) % (half * 1.5)
        draw.rectangle([left, cy, left + (2 * half * done if done else half / 2), cy + 6], fill=colour)
    elif kind == "skeleton":
        tone = 205 if not screen.dark else 70
        for i in range(int(rng.integers(3, 8))):
            y = 14 * SCALE + i * 30
            draw.rectangle([screen.side + 14, y, screen.side + 14 + int(rng.integers(150, 380)), y + 14], fill=(tone,) * 3)
        shine = Image.new("L", image.size, 0)
        x = (t * 420 * speed) % (W * SCALE * 1.4) - 60
        ImageDraw.Draw(shine).rectangle([x, 0, x + 60, H * SCALE], fill=int(rng.integers(18, 60)))
        image.paste(Image.new("RGB", image.size, (255, 255, 255)), (0, 0), shine)


def mover(kind, image, screen, t, seed):
    rng = np.random.default_rng(seed)
    draw = ImageDraw.Draw(image)
    if kind == "advert":
        w, h = (int(rng.integers(200, 480)), int(rng.integers(24, 60))) if rng.random() < .6 else (90, 200)
        x, y = int(rng.integers(0, W * SCALE - w + 1)), int(rng.choice([22, H * SCALE - h - 2]))
        hue = np.linspace(0, 6, w) + t * rng.uniform(2, 6)
        strip = np.stack([np.sin(hue + k * 2.1) * 110 + 128 for k in range(3)], -1).astype(np.uint8)
        image.paste(Image.fromarray(np.repeat(strip[None], h, 0)), (x, max(0, y)))
    elif kind == "video":
        w = int(rng.integers(110, 300))
        x, y = int(rng.integers(0, W * SCALE - w)), int(rng.integers(24, H * SCALE - w * 9 // 16))
        cells = np.random.default_rng(int(seed + t * 24)).integers(-30, 30, (9, 16, 3)) + rng.integers(40, 200, (9, 16, 3))
        image.paste(Image.fromarray(np.clip(cells, 0, 255).astype(np.uint8)).resize((w, w * 9 // 16), Image.BICUBIC), (x, y))
    elif kind == "caret" and t % 1.06 < .53:
        x, y = int(rng.integers(30, 430)), int(rng.integers(40, 240))
        draw.rectangle([x, y, x + 1, y + 9], fill=ink(rng, screen.dark))
    elif kind == "clock":
        x, y = int(rng.integers(300, 440)), int(rng.choice([4, H * SCALE - 12]))
        r2 = np.random.default_rng(int(seed + t * 10))
        for i in range(4):
            draw.rectangle([x + i * 7, y, x + i * 7 + int(r2.integers(1, 6)), y + 7], fill=ink(rng, screen.dark))
    elif kind == "ticker":
        y, r2 = int(rng.choice([24, H * SCALE - 14])), np.random.default_rng(seed)
        for i in range(20):
            x = (i * 45 - t * 90) % 900 - 60
            draw.rectangle([x, y, x + int(r2.integers(10, 38)), y + 6], fill=ink(rng, screen.dark))
    elif kind == "pointer":  # something fading in place after a click
        x, y = int(rng.integers(20, 420)), int(rng.integers(30, 240))
        k = max(0, 1 - t % 1.5)
        draw.rectangle([x, y, x + 60, y + 16], fill=tuple(int(b * (1 - .3 * k)) for b in screen.back))


def small(image):
    return np.asarray(image.convert("L").resize((W, H), Image.BOX), np.float32) / 255


def example(seed, busy_kinds=BUSY, moving_kinds=MOVING):
    """Returns (before, frames, busy, what it was)."""
    rng = np.random.default_rng(seed)
    screen = Screen(rng)
    a, b, s1, s2 = (int(v) for v in rng.integers(1, 2**31, 4))
    others = list(rng.choice(moving_kinds, rng.choice([0, 1, 2], p=[.45, .4, .15]), replace=False))
    busy = bool(rng.random() < .5)
    kind = str(rng.choice(busy_kinds)) if busy else "ready"
    start = rng.uniform(0, 5)

    def draw(state, t):
        image = screen.base()
        if state == "before" or state == "dimmed":
            screen.content(image, a)
        if state == "dimmed":
            image = Image.blend(image, Image.new("RGB", image.size, (0, 0, 0) if s1 % 2 else (255, 255, 255)), .5)
        if state == "ready":
            # After an act, the page may be new or only slightly different.
            screen.content(image, a if s1 % 3 == 0 else b)
            # Or the same page in other colours: a selection, a theme, a dialog
            # behind glass. Darker is not the same as loading.
            if s2 % 4 == 0:
                tint = tuple(int(v) for v in np.random.default_rng(s2).integers(0, 256, 3))
                tint = (0, 0, 0) if s2 % 8 == 0 else tint
                image = Image.blend(image, Image.new("RGB", image.size, tint), .1 + (s2 % 97) / 97 * .5)
        if state not in ("before", "ready", "blank"):
            loader(state, image, screen, t, s1)
        for i, other in enumerate(others):
            mover(other, image, screen, t, s2 + i)
        return small(image)

    before = draw("before", start - 1)
    if not busy and s2 % 4 == 0 and s1 % 2:
        b = a  # same layout, only the colours differ
    frames = np.stack([draw(kind, start + i * STEP) for i in range(FRAMES)])
    noise = np.random.default_rng(s2).normal(0, .003, frames.shape).astype(np.float32)
    return before, frames + noise, busy, kind if busy else "+".join(others) or "still"


def features(before, frames):
    """Four pictures: before, now, typical motion, largest motion."""
    motion = np.abs(np.diff(frames, axis=0))
    return np.stack([before, frames[-1], motion.mean(0) * 4, motion.max(0)]).astype(np.float32)


if __name__ == "__main__":
    rows = []
    for i in range(6):
        before, frames, busy, what = example(i + 40)
        f = features(before, frames)
        rows.append(np.concatenate(list(f), 1))
        print(i, busy, what)
    Image.fromarray((np.clip(np.concatenate(rows), 0, 1) * 255).astype(np.uint8)).save("sample.png")
