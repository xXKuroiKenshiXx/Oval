"""Assembles the GitHub Pages site into _site/: one page, the promo video
and the icon. The download button picks the right release file in the
browser, so nothing here needs updating per release.
"""
import shutil
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent
out = root / "_site"
shutil.rmtree(out, ignore_errors=True)
out.mkdir(parents=True)

shutil.copy(root / "site" / "index.html", out / "index.html")
shutil.copy(root / "icons" / "icon.png", out / "icon.png")

promo = root / "docs" / "promo.mp4"
if promo.exists():
    shutil.copy(promo, out / "promo.mp4")
    if shutil.which("ffmpeg"):
        subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-y", "-ss", "1", "-i", str(promo),
             "-frames:v", "1", "-q:v", "3", str(out / "poster.jpg")],
            check=False,
        )
(out / ".nojekyll").write_text("")
print("site ->", out)
