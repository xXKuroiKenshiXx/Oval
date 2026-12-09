"""Draws the Oval X icon: a mint ring whose X reaches the edge, on a dark disc.

Run from the repository root: python icons/make.py
"""
from PIL import Image, ImageChops, ImageDraw

S = 2048  # drawn large, then downsampled for clean edges


def gradient(top, bottom):
    ramp = Image.new("RGBA", (1, S))
    for y in range(S):
        t = y / (S - 1)
        ramp.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)) + (255,))
    return ramp.resize((S, S))


def disc(inset):
    m = Image.new("L", (S, S), 0)
    ImageDraw.Draw(m).ellipse((inset, inset, S - inset, S - inset), fill=255)
    return m


def cross(width, reach):
    """Two round-ended strokes meeting in the middle."""
    m = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(m)
    a, b, r = S // 2 - reach, S // 2 + reach, width // 2
    for p, q in (((a, a), (b, b)), ((b, a), (a, b))):
        d.line((p, q), fill=255, width=width)
        for x, y in (p, q):
            d.ellipse((x - r, y - r, x + r, y + r), fill=255)
    return m


def render():
    icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    icon.paste(gradient((110, 240, 190), (38, 160, 150)), mask=disc(32))  # rim
    icon.paste(gradient((34, 42, 44), (13, 15, 19)), mask=disc(128))  # face
    # The X runs into the ring, so it reads as an emblem, not a close button.
    x = ImageChops.multiply(cross(230, S // 2), disc(40))
    icon.paste(gradient((140, 255, 208), (42, 175, 158)), mask=x)
    return icon


if __name__ == "__main__":
    big = render()
    for name, size in (("icon.png", 512), ("128x128.png", 128), ("32x32.png", 32)):
        big.resize((size, size), Image.LANCZOS).save(f"icons/{name}")
    big.resize((256, 256), Image.LANCZOS).save("icons/icon.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
