"""Draws the glass pills and buttons of the README.

    python docs/badges/make.py

Brand marks come from Simple Icons (CC0), fetched once per run.
"""
import re
import urllib.request
from pathlib import Path
from xml.sax.saxutils import escape

OUT = Path(__file__).resolve().parent
ICONS = "https://cdn.jsdelivr.net/npm/simple-icons@13/icons/{}.svg"
FONT = "'Segoe UI',system-ui,-apple-system,Helvetica,Arial,sans-serif"

# 24x24 line drawings (stroked) for what is not a brand
LINES = {
    "channel": "M4 5h16v11H4z M9 20h6 M10 8.5l5 2.5-5 2.5z",
    "spark": "M11 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z M19 15v6 M16 18h6",
    "globe": "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M3 12h18 M12 3a13 13 0 0 1 0 18 M12 3a13 13 0 0 0 0 18",
    "download": "M12 4v11 M7 10.5l5 5 5-5 M5 20h14",
    "web": "M4 5h16v14H4z M4 9h16 M7 7h.01",
    "puzzle": "M9 4h4v3a2 2 0 1 0 4 0h3v5h-3a2 2 0 1 0 0 4h3v4H4v-5h3a2 2 0 1 0 0-4H4V4z",
}


def mark(name, x, y, size, color="#fff"):
    place = f'transform="translate({x} {y}) scale({size / 24})"'
    if name == "windows":
        return f'<path {place} fill="{color}" d="M2 2h9.5v9.5H2zM12.5 2H22v9.5h-9.5zM2 12.5h9.5V22H2zM12.5 12.5H22V22h-9.5z"/>'
    if name in LINES:
        return f'<path {place} fill="none" stroke="{color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="{LINES[name]}"/>'
    svg = urllib.request.urlopen(ICONS.format(name), timeout=30).read().decode("utf-8")
    return f'<path {place} fill="{color}" d="{re.search(r"<path d=.([^\"]+)", svg).group(1)}"/>'


def width_of(text, size, spacing=0.0):
    narrow, wide = "iIl.,:;·' |!1", "mwMW"
    units = sum(0.3 if c in narrow else 0.85 if c in wide else 0.68 if c.isupper() else 0.56 for c in text)
    return round(units * size + spacing * len(text))


def shade(top, bottom, name):
    return f'<linearGradient id="{name}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>'


GLOSS = '<linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".30"/><stop offset=".5" stop-color="#fff" stop-opacity=".06"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>'


def svg(w, h, body, label):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img" aria-label="{escape(label)}">'
            f'<title>{escape(label)}</title>{body}</svg>\n')


def text(x, y, value, size, width, weight=600, spacing=0.0):
    # textLength keeps the layout whatever font the reader has
    return (f'<text x="{x}" y="{y}" font-family="{FONT}" font-size="{size}" font-weight="{weight}" fill="#fff" '
            f'letter-spacing="{spacing}" textLength="{width}" lengthAdjust="spacingAndGlyphs">{escape(value)}</text>')


def pill(name, icon, label, top, bottom):
    tw = width_of(label, 14)
    w = 46 + tw + 18
    body = (f'<defs>{shade("#4a4d55", "#26282e", "b")}{shade(top, bottom, "c")}{GLOSS}</defs>'
            f'<rect x="1" y="1" width="{w - 2}" height="42" rx="21" fill="url(#b)" stroke="#6b6f7a" stroke-opacity=".7"/>'
            f'<rect x="4" y="3" width="{w - 8}" height="18" rx="9" fill="url(#g)"/>'
            f'<circle cx="23" cy="22" r="15" fill="url(#c)"/>{mark(icon, 15, 14, 16)}'
            f'{text(46, 27, label, 14, tw)}')
    (OUT / f"pill-{name}.svg").write_text(svg(w, 44, body, label), encoding="utf-8")


def button(name, icon, left, right, top, bottom):
    left, right = left.upper(), right.upper()
    lw, rw = width_of(left, 12, 1.4), width_of(right, 12, 1.6)
    split, w = 46 + lw + 18, 46 + lw + 18 + rw + 40
    shape = f'<rect x="1" y="1" width="{w - 2}" height="46" rx="14"'
    body = (f'<defs>{shade("#45474f", "#1f2126", "b")}{shade(top, bottom, "c")}{GLOSS}<clipPath id="s">{shape}/></clipPath></defs>'
            f'<g clip-path="url(#s)"><rect width="{split}" height="48" fill="url(#b)"/>'
            f'<rect x="{split}" width="{w - split}" height="48" fill="url(#c)"/>'
            f'<rect x="{split}" width="1" height="48" fill="#000" fill-opacity=".35"/>'
            f'<rect x="3" y="2" width="{w - 6}" height="20" rx="11" fill="url(#g)"/></g>'
            f'{shape} fill="none" stroke="#7b7f8a" stroke-opacity=".65"/>'
            f'{mark(icon, 18, 15, 18)}{text(46, 29, left, 12, lw, 700, 1.4)}'
            f'{text(split + 20, 29, right, 12, rw, 800, 1.6)}')
    (OUT / f"btn-{name}.svg").write_text(svg(w, 48, body, f"{left} {right}"), encoding="utf-8")


BLUE, INDIGO, PURPLE = ("#2b9bff", "#0a5fd1"), ("#6b6ef5", "#3d3fc4"), ("#b25cf0", "#7a2cc0")
GREEN, TEAL, PINK = ("#35d07f", "#149455"), ("#2fc3d8", "#117f95"), ("#f0549a", "#b8245f")
ORANGE, RED = ("#ff9a3c", "#d96a08"), ("#ff6b6b", "#d83a3a")

pill("windows", "windows", "Windows · Linux · FreeBSD", *BLUE)
pill("rust", "rust", "Nativa en Rust", *INDIGO)
pill("channels", "channel", "Canales y directos", *PURPLE)
pill("sites", "download", "Más de 1000 sitios", *GREEN)
pill("ai", "spark", "IA opcional", *PINK)
pill("languages", "globe", "Español · English", *ORANGE)

button("source", "github", "Código", "Oval X", *BLUE)
button("web", "web", "Página", "Ver demo", *TEAL)
button("windows", "windows", "Descargar", "Windows", *GREEN)
button("linux", "linux", "Descargar", "Linux", *ORANGE)
button("freebsd", "freebsd", "Descargar", "FreeBSD", *RED)
button("android", "android", "Descargar", "Android", *INDIGO)
button("extension", "puzzle", "Extensión", "Navegador", *PURPLE)
