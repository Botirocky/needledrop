from math import cos, sin
from pathlib import Path
from PIL import Image, ImageDraw

S = 1024
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle((32, 32, S - 32, S - 32), 212, fill=(27, 27, 28))
d.rounded_rectangle((120, 208, S - 120, S - 208), 72, fill=(232, 221, 196))
cx, cy, r = S / 2, 800, 440


def at(a, rr):
    return cx + sin(a) * rr, cy - cos(a) * rr


def arc(a0, a1, rr, color, w):
    pts = [at(a0 + (a1 - a0) * i / 80, rr) for i in range(81)]
    d.line(pts, fill=color, width=w, joint="curve")


arc(-0.72, 0.36, r, (40, 35, 30), 18)
arc(0.36, 0.72, r - 10, (178, 58, 40), 40)
for i in range(7):
    a = -0.72 + 1.44 * i / 6
    d.line([at(a, r), at(a, r + 48)], fill=(178, 58, 40) if a > 0.36 else (40, 35, 30), width=18)
d.line([at(0.2, 60), at(0.2, r + 20)], fill=(40, 35, 30), width=24)
d.rounded_rectangle((120, 736, S - 120, S - 208), 72, fill=(236, 164, 62))
d.rectangle((120, 736, S - 120, 760), fill=(236, 164, 62))
here = Path(__file__).parent
img.resize((256, 256), Image.LANCZOS).save(here / "needledrop.png")
img.save(here / "needledrop.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
