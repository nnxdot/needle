"""Made-up artist pictures for the test library, drawn here: a figure seen from the side, lit
from behind on a stage of soft coloured lights. Singers get a microphone, some get headphones,
bands are two or three figures. No photo of anyone."""
import math, os, random, sys
import blake3
from PIL import Image, ImageDraw, ImageFilter

W, H = 1000, 1000
# python artists.py <data folder>: the pictures go where Needle keeps artist photos.
OUT = os.path.join(sys.argv[1], 'artwork', 'artists') + os.sep
os.makedirs(OUT, exist_ok=True)

# name: (background, light, rim, figures). A figure: (x, y, size, facing, hair, extra).
# hair: short, long, bun, curls; extra: mic, phones, or None.
artists = {
    'Mara Quinn': ((38, 18, 10), (242, 162, 94), (255, 222, 184),
                   [(470, 330, 300, 1, 'long', 'mic')]),
    'Pixel Choir': ((34, 10, 44), (236, 106, 170), (255, 200, 240),
                    [(330, 380, 210, 1, 'curls', 'phones'), (640, 330, 240, -1, 'short', 'phones')]),
    'The Pressings': ((22, 22, 30), (150, 160, 200), (245, 245, 255),
                      [(260, 420, 180, 1, 'short', None), (500, 340, 220, 1, 'curls', None),
                       (740, 420, 180, -1, 'bun', None)]),
    'Hana Mori': ((58, 20, 24), (242, 141, 118), (255, 222, 205),
                  [(520, 320, 300, -1, 'bun', None)]),
    'Juniper Bay': ((50, 12, 22), (232, 80, 104), (255, 212, 205),
                    [(470, 330, 300, 1, 'curls', 'mic')]),
    'Fern & Field': ((22, 34, 16), (196, 180, 96), (240, 234, 196),
                     [(340, 360, 230, 1, 'long', None), (650, 380, 210, -1, 'short', None)]),
    'Low Ceiling': ((14, 24, 36), (110, 160, 205), (220, 236, 248),
                    [(330, 400, 200, 1, 'short', None), (520, 330, 230, 1, 'long', None),
                     (730, 410, 190, -1, 'curls', None)]),
    'Darkroom': ((36, 12, 6), (226, 82, 52), (255, 200, 160),
                 [(360, 360, 230, 1, 'short', 'mic'), (660, 380, 210, -1, 'bun', None)]),
    'Oda Lind': ((18, 14, 46), (143, 120, 232), (222, 212, 255),
                 [(520, 330, 300, -1, 'long', 'phones')]),
    'Sol Arden': ((44, 20, 6), (226, 140, 70), (255, 218, 172),
                  [(480, 330, 300, 1, 'short', 'mic')]),
}

# A head and neck seen from the side, facing right, in head units (the head is about 1 tall).
PROFILE = [(-0.22, 1.05), (-0.27, 0.62), (-0.42, 0.22), (-0.40, -0.12), (-0.24, -0.40),
           (0.02, -0.50), (0.26, -0.40), (0.37, -0.16), (0.39, 0.02), (0.37, 0.10), (0.50, 0.27),
           (0.40, 0.32), (0.43, 0.39), (0.38, 0.43), (0.42, 0.48), (0.35, 0.55), (0.37, 0.63),
           (0.20, 0.70), (0.12, 0.82), (0.16, 1.05)]


def spline(points, steps=10, closed=False):
    """A smooth line through the points (Catmull-Rom)."""
    pts = points + points[:3] if closed else [points[0]] + points + [points[-1]]
    out = []
    for i in range(len(pts) - 3):
        p0, p1, p2, p3 = pts[i:i + 4]
        for s in range(steps):
            t = s / steps
            t2, t3 = t * t, t * t * t
            out.append(tuple(0.5 * ((2 * p1[k]) + (-p0[k] + p2[k]) * t
                                    + (2 * p0[k] - 5 * p1[k] + 4 * p2[k] - p3[k]) * t2
                                    + (-p0[k] + 3 * p1[k] - 3 * p2[k] + p3[k]) * t3)
                              for k in range(2)))
    return out


def place(points, x, y, size, facing):
    return [(x + px * size * facing, y + py * size) for px, py in points]


def figure_mask(x, y, size, facing, hair, extra, rng):
    """One figure, as a mask: the head in profile, its hair, shoulders, and a mic or phones."""
    mask = Image.new('L', (W, H), 0)
    d = ImageDraw.Draw(mask)
    d.polygon(place(spline(PROFILE), x, y, size, facing), fill=255)
    # Shoulders and chest, turned a little toward where the face looks.
    bottom = (H + 100 - y) / size
    body = [(-1.02, bottom), (-0.98, 1.75), (-0.80, 1.34), (-0.45, 1.12), (-0.18, 0.96),
            (0.16, 0.98), (0.45, 1.12), (0.76, 1.36), (0.92, 1.78), (0.95, bottom)]
    d.polygon(place(spline(body), x, y, size, facing), fill=255)
    if hair == 'long':
        d.polygon(place(spline([(0.10, -0.52), (-0.30, -0.48), (-0.52, -0.10), (-0.55, 0.45),
                                (-0.62, 0.95), (-0.70, 1.35), (-0.30, 1.20), (-0.18, 0.60),
                                (0.10, -0.20), (0.32, -0.30)]), x, y, size, facing), fill=255)
    elif hair == 'bun':
        cx, cy = x - 0.36 * size * facing, y - 0.42 * size
        r = 0.20 * size
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=255)
    elif hair == 'curls':
        for _ in range(26):
            a = rng.uniform(-2.6, 0.5)
            cx = x + (math.cos(a) * 0.40 - 0.08) * size * facing
            cy = y + (math.sin(a) * 0.48 - 0.02) * size
            r = rng.uniform(0.09, 0.15) * size
            d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=255)
    else:  # short: a little more on top
        d.polygon(place(spline([(0.30, -0.36), (0.05, -0.58), (-0.30, -0.50), (-0.46, -0.15),
                                (-0.40, 0.15), (0.00, -0.30)]), x, y, size, facing), fill=255)
    if extra == 'mic':
        mx, my = x + 0.78 * size * facing, y + 0.42 * size
        r = 0.11 * size
        d.ellipse((mx - r, my - r * 1.3, mx + r, my + r * 1.3), fill=255)
        d.line([(mx, my), (mx + 0.25 * size * facing, H + 50)], fill=255, width=max(4, int(size * 0.05)))
    elif extra == 'phones':
        cx, cy = x - 0.02 * size * facing, y + 0.12 * size
        d.arc((x - 0.52 * size, y - 0.68 * size, x + 0.44 * size, y + 0.35 * size), 190, 350,
              fill=255, width=max(6, int(size * 0.09)))
        d.rounded_rectangle((cx - 0.17 * size, cy - 0.23 * size, cx + 0.17 * size, cy + 0.23 * size),
                            radius=int(0.12 * size), fill=255)
    return mask.filter(ImageFilter.GaussianBlur(2))


def stage(bg, light, rim, rng):
    """The background: a dark gradient, a big soft light, and round lights out of focus."""
    img = Image.new('RGB', (W, H))
    d = ImageDraw.Draw(img)
    low = tuple(int(c * 0.45) for c in bg)
    for y in range(H):
        t = y / (H - 1)
        d.line([(0, y), (W, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(bg, low)))
    img = img.convert('RGBA')
    glow = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    gx, gy = rng.uniform(0.35, 0.65) * W, rng.uniform(0.18, 0.35) * H
    ImageDraw.Draw(glow).ellipse((gx - 380, gy - 330, gx + 380, gy + 330), fill=light + (210,))
    img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(140)))
    for blur, count, (lo, hi), alpha in [(18, 14, (30, 70), 120), (6, 10, (14, 34), 170)]:
        dots = Image.new('RGBA', (W, H), (0, 0, 0, 0))
        dd = ImageDraw.Draw(dots)
        for _ in range(count):
            r = rng.uniform(lo, hi)
            cx, cy = rng.uniform(0, W), rng.uniform(0, H * 0.62)
            colour = light if rng.random() < 0.6 else rim
            dd.ellipse((cx - r, cy - r, cx + r, cy + r), fill=colour + (int(alpha * rng.uniform(0.5, 1)),))
        img.alpha_composite(dots.filter(ImageFilter.GaussianBlur(blur)))
    return img


for name, (bg, light, rim, figures) in artists.items():
    rng = random.Random(name)
    img = stage(bg, light, rim, rng)
    # Back figures first (the higher ones stand behind).
    for x, y, size, facing, hair, extra in sorted(figures, key=lambda f: f[1]):
        m = figure_mask(x, y, size, facing, hair, extra, rng)
        # The edge lit from behind (a soft halo, then a thin bright line), then the figure.
        halo = Image.new('RGBA', (W, H), light + (0,))
        halo.putalpha(m.filter(ImageFilter.GaussianBlur(40)).point(lambda v: int(v * 0.55)))
        img.alpha_composite(halo)
        edge = Image.new('RGBA', (W, H), rim + (0,))
        edge.putalpha(m.filter(ImageFilter.GaussianBlur(7)))
        img.alpha_composite(edge)
        shade = tuple(int(c * 0.22) for c in bg)
        body = Image.new('RGBA', (W, H), shade + (0,))
        shift = (1, 0, -7 * (1 if x < W / 2 else -1), 0, 1, -5)
        body.putalpha(m.transform((W, H), Image.AFFINE, shift).filter(ImageFilter.GaussianBlur(1.5)))
        img.alpha_composite(body)
    grain = Image.effect_noise((W, H), 30).convert('L').point(lambda v: 16 if v > 150 else 0)
    g = Image.new('RGBA', (W, H), (255, 255, 255, 0))
    g.putalpha(grain)
    img.alpha_composite(g)
    file = blake3.blake3(name.lower().encode()).hexdigest() + '.img'
    img.convert('RGB').save(OUT + file, 'JPEG', quality=92)
    print(name, file)
