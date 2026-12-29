"""Рисует значок программы: assets/icon.png и assets/icon.ico. Нужен Pillow."""
import math
from pathlib import Path
from PIL import Image, ImageDraw

# Точки края белка на поле 64x64, между ними плавная кривая. Те же точки в assets/editor/icons.js.
EDGE = [(12, 14), (24, 8), (35, 11), (46, 7), (56, 15), (54, 26), (58, 38), (53, 52), (40, 53), (29, 57), (18, 52), (8, 45), (11, 33), (6, 24)]


def curve(p, steps=24):
    out = []
    for i in range(len(p)):
        a, b, c, d = p[i - 1], p[i], p[(i + 1) % len(p)], p[(i + 2) % len(p)]
        for s in range(steps):
            t = s / steps
            out.append(tuple(0.5 * (2 * b[k] + (c[k] - a[k]) * t + (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * t * t + (3 * b[k] - a[k] - 3 * c[k] + d[k]) * t ** 3) for k in (0, 1)))
    return out


def path(p):
    s = f"M{p[0][0]} {p[0][1]}"
    for i in range(len(p)):
        a, b, c, d = p[i - 1], p[i], p[(i + 1) % len(p)], p[(i + 2) % len(p)]
        n = [round(v, 1) for v in (b[0] + (c[0] - a[0]) / 6, b[1] + (c[1] - a[1]) / 6, c[0] - (d[0] - b[0]) / 6, c[1] - (d[1] - b[1]) / 6, *c)]
        s += "C" + " ".join(map(str, n))
    return s + "z"


def draw(size, small):
    k = 1024 / 64
    im = Image.new("RGBA", (1024, 1024))
    d = ImageDraw.Draw(im)
    box = lambda x, y, w, h, r, c: d.rounded_rectangle([x * k, y * k, (x + w) * k - 1, (y + h) * k - 1], r * k, fill=c)
    dot = lambda x, y, r, c: d.ellipse([(x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k], fill=c)
    box(0, 0, 64, 64, 15, "#FFD43B")
    d.polygon([(x * k, (y + 1.8) * k) for x, y in curve(EDGE)], fill="#D9A900")
    d.polygon([(x * k, y * k) for x, y in curve(EDGE)], fill="#FFFDF6")
    if small:
        dot(41, 39, 13, "#FF9A1F")
        box(15, 17, 20, 7, 2, "#2B2300")
        box(15, 31, 8, 7, 2, "#2B2300")
    else:
        dot(41, 39, 11, "#FF9A1F")
        dot(37.5, 35, 2.6, "#FFD9A0")
        for x, y, w, h in ((15, 17, 20, 5), (15, 27, 11, 5), (15, 37, 9, 5), (41, 13, 4, 13)):
            box(x, y, w, h, 1.6, "#2B2300")
    return im.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    to = Path(__file__).parent.parent / "assets"
    draw(256, False).save(to / "icon.png")
    all = [draw(s, s < 32) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
    all[-1].save(to / "icon.ico", sizes=[(i.width, i.width) for i in all], append_images=all[:-1])
    print(path(EDGE))
