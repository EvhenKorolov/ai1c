"""Рисует значок программы: assets/icon.png и assets/icon.ico. Нужен Pillow."""
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter

# Точки края белка на поле 64x64, между ними плавная кривая. Те же точки в assets/editor/icons.js.
EDGE = [(12, 14), (24, 8), (35, 11), (46, 7), (56, 15), (54, 26), (58, 38), (53, 52), (40, 53), (29, 57), (18, 52), (8, 45), (11, 33), (6, 24)]
# Сковородка: центр, радиус края и дна, конец ручки, её толщина. Белок внутри: сдвиг и масштаб.
PAN, RIM, BASE, GRIP, GRIPW, EGG = (28, 28), 24.5, 21, (55, 55), 9, (8.2, 8.2, .62)
SIDE = 1024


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


def draw(size):
    """Чем мельче значок, тем меньше в нём деталей: до 24 точек только сковородка, белок и желток."""
    k, small, middle = SIDE / 64, size < 32, size < 64
    im = Image.new("RGBA", (SIDE, SIDE))
    # Плитка с плавным переходом, как на баннере.
    a, b = (255, 224, 115), (255, 190, 38)
    ramp = Image.linear_gradient("L").resize((SIDE, SIDE))
    ramp = Image.blend(ramp, ramp.rotate(90), .5)
    tile = Image.composite(Image.new("RGB", (SIDE, SIDE), b), Image.new("RGB", (SIDE, SIDE), a), ramp)
    mask = Image.new("L", (SIDE, SIDE))
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, SIDE - 1, SIDE - 1], 15 * k, fill=255)
    im.paste(tile, (0, 0), mask)

    def disc(d, x, y, r, c):
        d.ellipse([(x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k], fill=c)

    def grip(d, c, w=GRIPW, shift=0):
        (x, y), (u, v) = PAN, GRIP
        d.line([x * k, (y + shift) * k, u * k, (v + shift) * k], fill=c, width=round(w * k))
        disc(d, u, v + shift, w / 2, c)

    if not small:
        shade = Image.new("L", (SIDE, SIDE))
        d = ImageDraw.Draw(shade)
        disc(d, PAN[0] + 1, PAN[1] + 3, RIM, 120)
        grip(d, 120, shift=3)
        shade = ImageChops.multiply(shade.filter(ImageFilter.GaussianBlur(1.3 * k)), mask)
        im.paste(Image.new("RGB", (SIDE, SIDE), "#8a5f00"), (0, 0), shade)
    d = ImageDraw.Draw(im)
    grip(d, "#34312c", GRIPW + 2 * small)
    disc(d, *PAN, RIM, "#34312c")
    if not small:
        disc(d, *PAN, BASE, "#211f1c")
        disc(d, *GRIP, 1.7, "#ffcf45")
    x0, y0, z = EGG
    if small:
        x0, y0, z = 4.6, 4.6, .73
    at = lambda x, y: ((x0 + x * z) * k, (y0 + y * z) * k)
    if not middle:
        d.polygon([at(x, y + 2) for x, y in curve(EDGE)], fill="#d9b25a")
    d.polygon([at(x, y) for x, y in curve(EDGE)], fill="#fffdf6")
    yolk = lambda x, y, r, c: disc(d, x0 + x * z, y0 + y * z, r * z, c)
    if small:
        yolk(35, 35, 15, "#ff961a")
        return im.resize((size, size), Image.LANCZOS)
    yolk(40, 39, 13, "#ff961a")
    yolk(35.8, 34.4, 3.2, "#ffd9a0")
    bars = ((14, 17, 21, 7), (14, 30, 10, 7)) if middle else ((15, 16, 20, 5.4), (15, 26, 10, 5.4), (15, 36, 8, 5.4), (42, 11, 4.4, 12))
    for x, y, w, h in bars:
        d.rounded_rectangle([*at(x, y), *at(x + w, y + h)], 1.7 * z * k, fill="#2b2300")
    return im.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    to = Path(__file__).parent.parent / "assets"
    draw(256).save(to / "icon.png")
    all = [draw(s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
    all[-1].save(to / "icon.ico", sizes=[(i.width, i.width) for i in all], append_images=all[:-1])
    print(path(EDGE))
