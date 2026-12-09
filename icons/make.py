"""Draws the app icons.

Official: the Oval shape with its X and the download arrow.
Alternative (chosen in Settings): the round X emblem.

Run from the repository root: python icons/make.py
"""
from PIL import Image, ImageChops, ImageDraw

S = 2048  # drawn large, then downsampled for clean edges
OVAL = (60, 260, S - 60, S - 260)


def gradient(top, bottom):
    ramp = Image.new("RGBA", (1, S))
    for y in range(S):
        t = y / (S - 1)
        ramp.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)) + (255,))
    return ramp.resize((S, S))


def ellipse(box, grow=0):
    m = Image.new("L", (S, S), 0)
    x0, y0, x1, y1 = box
    ImageDraw.Draw(m).ellipse((x0 - grow, y0 - grow, x1 + grow, y1 + grow), fill=255)
    return m


def strokes(width, *lines):
    """Round-ended polylines."""
    m = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(m)
    r = width // 2
    for points in lines:
        d.line(points, fill=255, width=width, joint="curve")
        for x, y in points:
            d.ellipse((x - r, y - r, x + r, y + r), fill=255)
    return m


def official():
    icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    icon.paste(gradient((126, 130, 142), (62, 64, 74)), mask=ellipse(OVAL))  # rim
    face = ellipse(OVAL, -34)
    icon.paste(gradient((44, 45, 56), (14, 15, 20)), mask=face)
    # the X of the edition, quiet, running into the rim
    x = strokes(150, [(300, 300), (S - 300, S - 300)], [(S - 300, 300), (300, S - 300)])
    icon.paste(gradient((52, 112, 96), (30, 82, 72)), mask=ImageChops.multiply(x, face))
    # the download symbol on top, with a dark gap so it reads at 16 px
    c = S // 2
    arrow = [[(c, 620), (c, 1220)], [(c - 270, 960), (c, 1230), (c + 270, 960)]]
    base = [(c - 300, 1440), (c + 300, 1440)]
    icon.paste((18, 19, 26, 255), mask=ImageChops.multiply(strokes(300, *arrow, base), face))
    icon.paste(gradient((110, 245, 190), (45, 205, 150)), mask=strokes(168, *arrow))
    icon.paste((47, 150, 112, 255), mask=strokes(112, base))
    return icon


def circle():
    full = (32, 32, S - 32, S - 32)
    icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    icon.paste(gradient((110, 240, 190), (38, 160, 150)), mask=ellipse(full))
    icon.paste(gradient((34, 42, 44), (13, 15, 19)), mask=ellipse(full, -96))
    x = strokes(230, [(448, 448), (S - 448, S - 448)], [(S - 448, 448), (448, S - 448)])
    x = ImageChops.lighter(x, strokes(230, [(0, 0), (S, S)], [(S, 0), (0, S)]))
    icon.paste(gradient((140, 255, 208), (42, 175, 158)), mask=ImageChops.multiply(x, ellipse(full, -8)))
    return icon


def save(image, path, size):
    image.resize((size, size), Image.LANCZOS).save(path)


if __name__ == "__main__":
    oval, round_ = official(), circle()
    for name, size in (("icon.png", 512), ("128x128.png", 128), ("32x32.png", 32)):
        save(oval, f"icons/{name}", size)
    save(round_, "icons/circle.png", 512)
    oval.resize((256, 256), Image.LANCZOS).save("icons/icon.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
