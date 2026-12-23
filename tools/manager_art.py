"""Writes manager/art.txt: the logos and icons of the project manager, as boxes that Noira can draw.

    python tools/manager_art.py path/to/Noice/assets/logo/noice_logo.png

Needs Pillow. Each line is `number width boxes`. A box is four characters: its left, top, width and height, each plus 35.
"""
import sys
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent.parent
CREAM, SLATE = (244, 240, 228), (140, 149, 163)


def boxes(dots):
    """Covers the dots with boxes: rows first, and equal rows below each other become one."""
    done, open_rows = [], {}
    rows = {}
    for x, y in dots:
        rows.setdefault(y, set()).add(x)
    for y in range(min(rows, default=0), max(rows, default=-1) + 2):
        now, row = set(), rows.get(y, set())
        for x in sorted(row):
            if x - 1 not in row:
                w = 1
                while x + w in row:
                    w += 1
                now.add((x, w))
        for key in [k for k in open_rows if k not in now]:
            top = open_rows.pop(key)
            done.append((key[0], top, key[1], y - top))
        for key in now:
            open_rows.setdefault(key, y)
    for box in done:
        assert all(33 <= n + 35 <= 126 for n in box), box
    return "".join(chr(n + 35) for box in sorted(done, key=lambda b: (b[1], b[0])) for n in box)


def dots_of(image, color=None):
    p = image.load()
    return [(x, y) for y in range(image.height) for x in range(image.width) if (p[x, y] == color if color else p[x, y])]


ICONS = [
    "....##.... ....##.... ....##.... ....##.... ########## ########## ....##.... ....##.... ....##.... ....##....",
    "....##.... ....##.... ....##.... .########. ..######.. ...####... ....##.... ##......## ##......## ##########",
    "##........ ####...... ######.... ########.. ########## ########## ########.. ######.... ####...... ##........",
    "####...... #####..... ########## ########## #........# ########## ########## ########## ########## ##########",
    "##......## ###....### .###..###. ..######.. ...####... ...####... ..######.. .###..###. ###....### ##......##",
]


def art(logo_file, cat_file):
    # 1 and 2 are the cream and the slate part of NoirEngine's logo, 3 is Noice's cat, then the icons.
    logo = Image.open(logo_file).convert("RGB")
    logo = logo.resize((logo.width // 8, logo.height // 8), 0)
    logo = logo.crop(logo.convert("L").point(lambda v: 255 if v > 40 else 0).getbbox())
    cat = Image.open(cat_file).convert("RGB").resize((112, 112), 0).crop((38, 18, 80, 70))
    out = []
    for n, (image, color) in enumerate([(logo, CREAM), (logo, SLATE), (cat, CREAM)], 1):
        out.append(f"{n} {image.width} {boxes(dots_of(image, color))}")
    for n, icon in enumerate(ICONS, 4):
        out.append(f"{n} 10 " + boxes([(x, y) for y, r in enumerate(icon.split()) for x, c in enumerate(r) if c == "#"]))
    return out


lines = art(HERE / "assets/logo/noirengine_logo.png", sys.argv[1])
(HERE / "manager/art.txt").write_text("\n".join(lines) + "\n", encoding="ascii", newline="\n")
