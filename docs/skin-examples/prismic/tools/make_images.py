#!/usr/bin/env python3
"""play.pskin이 쓰는 그림을 모두 img/에 만든다.

사용법: tools/make_images.py <글꼴 폴더> [이름…]

numpy, scipy, Pillow가 필요하다. 글꼴은 저장소에 넣지 않고 그림에만 쓴다(모두 SIL OFL 1.1, https://github.com/google/fonts):
Michroma-Regular.ttf(라벨, 숫자), Tektur[wdth,wght].ttf(판정 문자), ChakraPetch-Bold.ttf(작은 글자).
"""

import math
import random
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from metal import DARK, GUNMETAL, K, NEON, STEEL, VIOLET, Canvas, additive, as_color, cut, load_font, mirrored, to_image
from PIL import Image, ImageDraw, ImageFilter
from scipy.ndimage import distance_transform_edt, gaussian_filter, zoom

IMG_DIR = Path(__file__).resolve().parent.parent / "img"
FONTS = Path(sys.argv[1]) if len(sys.argv) > 1 else Path()

CENTER_X = 1024
MINT = (70, 255, 190)
AMBER = (255, 168, 40)
CYAN = (40, 214, 255)
MAGENTA = (255, 60, 190)
RED = (255, 48, 72)
LANES = [("scratch", 76, 88), ("white", 164, 54), ("black", 218, 42), ("white", 260, 54), ("black", 314, 42), ("white", 356, 54), ("black", 410, 42), ("white", 452, 54)]


def wide(size):
    return load_font(FONTS / "Michroma-Regular.ttf", size)


def small(size):
    return load_font(FONTS / "ChakraPetch-Bold.ttf", size)


def heavy(size):
    return load_font(FONTS / "Tektur[wdth,wght].ttf", size, [100, 900])


def save(image, name):
    image.save(IMG_DIR / f"{name}.png", optimize=True)
    print(f"{name}.png {image.width}x{image.height}")


def circle(x, y, r, count=96):
    return [(x + r * math.cos(a), y + r * math.sin(a)) for a in np.linspace(0, math.tau, count, endpoint=False)]


# ---- 프레임 ----


def frame_left():
    c = Canvas(546, 1080)
    c.plate(cut(-20, -20, 580, 1120, 0), DARK, shadow=0, sheen=0.16)

    # 레인 양옆 레일
    c.plate([(-20, -20), (18, -20), (18, 700), (4, 716), (-20, 716)], VIOLET, bevel=3)
    c.neon([(11, -20), (11, 690)], width=1.4, glow=7)
    c.plate([(24, -20), (71, -20), (71, 736), (40, 736), (24, 720)], STEEL, bevel=3, sheen=0.14)
    c.window(cut(39, 12, 22, 706, 5), bevel=2)
    c.plate([(511, -20), (530, -20), (530, 720), (522, 736), (511, 736)], STEEL, bevel=3, sheen=0.14)
    c.plate([(534, -20), (560, -20), (560, 1100), (534, 1100)], GUNMETAL, bevel=2)
    c.neon([(540, 60), (540, 330), (543, 340), (543, 700)], width=1.2, glow=6, power=0.8)
    for y in (180, 420, 660):
        c.seam([(24, y), (38, y)])
        c.seam([(62, y), (71, y)])
        c.seam([(511, y), (530, y)])
        c.bolt(31, y + 14, 3)
        c.bolt(520.5, y + 14, 3)
    c.text("S", 50, 22, small(11))
    c.text("E", 50, 708, small(11))

    # 건반 받침
    c.plate([(150, 736), (530, 736), (530, 852), (518, 864), (168, 864), (150, 846)], GUNMETAL, bevel=3, sheen=0.12)
    for kind, x, w in LANES[1:]:
        tall = kind == "white"
        top, h = 742, 104 if tall else 88
        c.window(cut(x + 2, top, w - 4, h, 5), bevel=2.5, top=(24, 24, 30), bottom=(8, 8, 11), gloss=0)
        foot = top + h - 13
        c.plate(cut(x + 9, foot, w - 18, 8, 2), DARK, bevel=1.5, shadow=1)
        c.stroke([(x + 13, foot + 4), (x + w - 13, foot + 4)], (110, 110, 126), 0.8, 0.6)

    # 턴테이블 받침
    c.plate(circle(87, 801, 80, 8), GUNMETAL, bevel=4)
    c.plate(circle(87, 801, 71), STEEL, bevel=6, relief=0.9, sheen=0.3)
    c.neon([*circle(87, 801, 71), (158, 801)], width=1.5, glow=7)
    c.window(circle(87, 801, 62), bevel=2, gloss=0)
    for r in range(28, 60, 4):
        c.stroke([*circle(87, 801, r), (87 + r, 801)], (62, 62, 74), 0.6, 0.55)

    # 게이지
    lower_left(c)
    c.plate(
        [(28, 884), (362, 884), (376, 866), (512, 866), (526, 880), (526, 942), (514, 954), (28, 954), (16, 942), (16, 896)],
        VIOLET,
        bevel=5,
    )
    c.window(cut(28, 906, 486, 38, 6))
    c.window(cut(386, 873, 128, 31, 6), bevel=2.5)
    c.text("GROOVE GAUGE", 34, 896, wide(9.5), align="left", weight=0.25)
    c.text("%", 501, 893, small(13), bottom=(238, 238, 246))
    c.bolt(352, 895, 2.6)

    for x, label in ((30, "SCORE"), (286, "HI-SPEED")):
        c.plate(cut(x, 966, 230, 88, 13), VIOLET, bevel=5)
        c.window(cut(x + 11, 990, 208, 54, 8))
        c.text(label, x + 115, 979, wide(9.5), weight=0.25)
    save(c.image(), "frame-left")
    save(c.light_image(), "light-left")


def lower_left(c):
    """게이지와 점수판 뒤의 문양 판과 꺾인 네온."""
    c.kumiko([(-5, 955), (130, 955), (250, 1085), (-5, 1085)], side=19, seed=4)
    c.neon([(-5, 1044), (32, 1068), (80, 1068), (96, 1080)], (90, 170, 255), width=1.2, glow=5)
    c.plate([(118, 950), (420, 950), (330, 1090), (240, 1090)], GUNMETAL, bevel=3)
    for i in range(3):
        d = i * 11
        c.neon([(248 + d * 0.2, 988 + d), (273, 1013 + d), (298 - d * 0.2, 988 + d)], width=2.2, glow=7, power=1 - i * 0.25)
    c.kumiko([(430, 950), (560, 950), (560, 1085), (345, 1085)], side=19, seed=9)
    c.neon([(345, 1080), (430, 958)], width=1.2, glow=6)


def frame_center():
    c = Canvas(960, 1080, (545, 0))
    c.plate(cut(520, -20, 1010, 1120, 0), DARK, shadow=0, sheen=0.16)

    # 제목
    for side in (1, -1):
        def flip(points):
            return points if side == 1 else mirrored(points, CENTER_X)

        c.plate(flip([(530, -20), (632, -20), (632, 44), (662, 74), (662, 118), (530, 118)]), GUNMETAL, bevel=3)
        c.seam(flip([(530, 58), (600, 58), (640, 98), (640, 118)]))
        c.neon(flip([(520, 147), (682, 147)]), width=1.8, glow=8)
        c.neon(flip([(898, 147), (930, 176)]), width=1.8, glow=8)
    c.vents(556, 20, 58, 22, 6, slant=8)
    c.vents(1434, 20, 58, 22, 6, slant=8)
    c.plate([(640, -20), (1408, -20), (1408, 40), (1378, 70), (1378, 124), (670, 124), (670, 70), (640, 40)], GUNMETAL, bevel=4)
    c.window([(652, -20), (1396, -20), (1396, 36), (1366, 66), (1366, 114), (682, 114), (682, 66), (652, 36)], top=(38, 30, 58), bottom=(5, 4, 9))
    c.text("SINGLE PLAY  7 KEYS", 678, 159, small(11), align="right", top=(168, 168, 184), bottom=(168, 168, 184))
    c.text("DJ LEVEL", 1370, 159, small(11), align="left", top=(168, 168, 184), bottom=(168, 168, 184))
    c.text("TIME LEFT", 1012, 147, wide(10), align="right", top=(190, 255, 228), bottom=(120, 235, 190), glow=(20, 150, 100), weight=0.2)

    # BGA 틀
    c.plate(cut(564, 172, 920, 682, 16), GUNMETAL, bevel=5, sheen=0.14)
    c.window(cut(576, 178, 896, 668, 6), bevel=5, gloss=0)
    for x in (570, 1478):
        for y in (210, 512, 814):
            c.bolt(x, y, 2.8)
    for x in (549, 1488):
        c.vents(x, 300, 12, 60, 1)
        c.vents(x, 370, 12, 60, 1)
        c.vents(x, 440, 12, 60, 1)

    # 아래쪽 판
    c.kumiko([(870, 862), (1178, 862), (1178, 1085), (870, 1085)], side=22, seed=12, strength=0.9)
    c.plate([(868, 1006), (940, 1006), (960, 990), (1088, 990), (1108, 1006), (1180, 1006), (1180, 1100), (868, 1100)], GUNMETAL, bevel=4)
    c.neon([(866, 900), (884, 918), (884, 978), (872, 990)], width=1.8, glow=8)
    c.neon(mirrored([(866, 900), (884, 918), (884, 978), (872, 990)], CENTER_X), width=1.8, glow=8)
    c.plate(cut(940, 1010, 168, 40, 12), DARK, bevel=3)
    c.window(cut(946, 1016, 156, 28, 9), bevel=2, top=(52, 52, 62), bottom=(30, 30, 38), gloss=0.03)
    c.vents(888, 1030, 40, 14, 5, slant=6)
    c.vents(1118, 1030, 40, 14, 5, slant=6)
    judge_panel(c)
    timing_panel(c)
    save(c.image(), "frame-center")
    save(c.light_image(), "light-center")


JUDGE_ROWS = [("PGREAT", (170, 240, 255)), ("GREAT", (255, 208, 80)), ("GOOD", (110, 235, 140)), ("BAD", (190, 140, 255)), ("POOR", (255, 96, 112)), ("COMBO BREAK", (180, 180, 196))]


def judge_panel(c):
    c.plate([(562, 862), (852, 862), (866, 876), (866, 1050), (852, 1064), (562, 1064)], GUNMETAL, bevel=4)
    c.window(cut(574, 872, 280, 182, 8))
    c.text("JUDGE", 588, 887, wide(9.5), align="left", weight=0.25)
    c.text("FAST", 798, 887, small(12), align="right", top=CYAN, bottom=CYAN)
    c.text("SLOW", 844, 887, small(12), align="right", top=AMBER, bottom=AMBER)
    c.stroke([(584, 899), (844, 899)], NEON, 1.0, 0.8)
    for index, (label, color) in enumerate(JUDGE_ROWS):
        c.text(label, 588, 914 + index * 25, small(15), align="left", top=color, bottom=color)


def timing_panel(c):
    c.plate(mirrored([(562, 862), (852, 862), (866, 876), (866, 1050), (852, 1064), (562, 1064)], CENTER_X), GUNMETAL, bevel=4)
    c.window(cut(1194, 872, 280, 182, 8))
    c.text("TIMING", 1206, 887, wide(9.5), align="left", weight=0.25)
    c.stroke([(1204, 899), (1464, 899)], NEON, 1.0, 0.8)
    c.text("FAST", 1206, 1004, small(12), align="left", top=CYAN, bottom=CYAN)
    c.text("SLOW", 1462, 1004, small(12), align="right", top=AMBER, bottom=AMBER)
    c.text("AVG", 1206, 1034, small(14), align="left")
    c.text("SD", 1346, 1034, small(14), align="left")
    c.text("ms", 1462, 1034, small(14), align="right")


GRAPH_TOP, GRAPH_BOTTOM = 372, 908


def frame_right():
    c = Canvas(416, 1080, (1504, 0))
    c.plate(cut(1480, -20, 460, 1120, 0), DARK, shadow=0, sheen=0.16)
    c.plate([(1504, -20), (1510, -20), (1510, 1100), (1504, 1100)], VIOLET, bevel=2, shadow=2)

    c.plate(cut(1514, 6, 400, 24, 6), ((255, 176, 62), (206, 96, 8)), bevel=2.5, relief=0.4)
    c.text("GRAPH INFORMATION", 1714, 18, wide(9.5), top=(40, 18, 0), bottom=(40, 18, 0), weight=0.3)
    c.window(cut(1514, 34, 400, 114, 8), top=(22, 18, 30))
    c.text("YOU", 1530, 62, wide(13), align="left", weight=0.35)
    c.stroke([(1524, 90), (1904, 90)], AMBER, 1.2, 0.9)
    c.stroke([(1524, 142), (1904, 142)], AMBER, 1.2, 0.9)

    c.plate(cut(1514, 154, 400, 194, 10), GUNMETAL, bevel=4)
    c.window(cut(1524, 162, 380, 178, 4), bevel=3)

    c.window(cut(1514, 354, 400, 560, 6), bevel=3)
    ink(c, 1518, 370, 392, 538)
    c.fill([(1516, 366), (1912, 366), (1912, 369), (1516, 369)], (255, 222, 40))
    c.fill([(1516, 354), (1622, 354), (1634, 366), (1516, 366)], (255, 222, 40), bottom=(224, 176, 0))
    c.text("MAX SCORE", 1522, 361, wide(7.5), align="left", top=(20, 16, 0), bottom=(20, 16, 0), weight=0.3)
    for ninths, label in ((8, "AAA"), (7, "AA"), (6, "A")):
        y = GRAPH_BOTTOM - (GRAPH_BOTTOM - GRAPH_TOP) * ninths / 9
        c.stroke([(1518, y), (1910, y)], (20, 14, 40), 3.2, 0.7)
        c.stroke([(1518, y), (1910, y)], (134, 116, 232), 1.4)
        c.text(label, 1524, y - 10, wide(10), align="left", top=(196, 184, 255), bottom=(130, 112, 226), weight=0.35)

    c.window(cut(1514, 918, 400, 42, 8))
    c.text("TARGET", 1530, 939, wide(11), align="left", weight=0.3)
    ribbon(c, 1514, 966, ((120, 226, 255), (10, 104, 214)), "SCORE")
    ribbon(c, 1718, 966, ((206, 255, 110), (58, 160, 16)), "MY BEST")
    ribbon(c, 1514, 1010, ((255, 140, 150), (186, 8, 40)), None)
    c.vents(1732, 1020, 160, 14, 14, slant=8)
    save(c.image(), "frame-right")
    save(c.light_image(), "light-right")


def ribbon(c, x, y, material, label):
    points = cut(x, y, 196, 36, (8, 2, 8, 2))
    c.plate(points, material, bevel=3, relief=0.5, sheen=0.05)
    # 위쪽 절반이 더 밝은 유리 광택
    c.fill([(x + 9, y + 4), (x + 192, y + 4), (x + 192, y + 16), (x + 4, y + 18)], (255, 255, 255), 0.26)
    if label:
        c.text(label, x + 98, y + 18, wide(11.5), weight=0.55, top=(255, 255, 255), bottom=(255, 255, 255), engraved=True)


# ---- 수묵 ----


def fractal_noise(shape, seed, octaves=6, stretch=(1, 1)):
    rng = np.random.default_rng(seed)
    total = np.zeros(shape, np.float32)
    for octave in range(octaves):
        grid = (int(3 * 2**octave * stretch[0]) + 3, int(3 * 2**octave * stretch[1]) + 3)
        layer = zoom(rng.random(grid).astype(np.float32), (shape[0] / (grid[0] - 1) + 0.01, shape[1] / (grid[1] - 1) + 0.01), order=1)
        total += layer[: shape[0], : shape[1]] * 0.5**octave
    return (total - total.min()) / (total.max() - total.min())


def ink_scene(width, height, seed=3):
    """달과 겹겹의 산, 매화 가지. 0~1 회색과 꽃잎 색을 준다."""
    ys, xs = np.mgrid[0:height, 0:width].astype(np.float32)
    u, v = xs / width, ys / height
    aspect = height / width
    paper = 0.30 + 0.10 * fractal_noise((height, width), seed)
    gray = paper * (0.75 + 0.35 * (1 - v))
    moon = np.sqrt((u - 0.62) ** 2 + ((v - 0.27) * aspect) ** 2)
    disc = np.clip((0.27 - moon) * width / 3, 0, 1)
    craters = fractal_noise((height, width), seed + 1, 5)
    gray = gray * (1 - disc) + (0.74 - 0.22 * craters) * disc
    gray += 0.22 * np.exp(-np.maximum(moon - 0.27, 0) * 9) * (1 - disc)

    brush = fractal_noise((height, width), seed + 2, 7, (0.5, 5))
    for layer in range(5):
        rng = np.random.default_rng(seed * 10 + layer)
        x_line = np.linspace(0, 1, width)
        ridge = np.zeros(width)
        for octave in range(7):
            knots = rng.random(3 * 2**octave + 2)
            ridge += np.interp(x_line, np.linspace(0, 1, len(knots)), knots) * 0.52**octave
        ridge = (ridge - ridge.min()) / (ridge.max() - ridge.min())
        crest = 0.40 + layer * 0.115 - ridge * (0.17 - layer * 0.012)
        depth = (v - crest[None, :]) * height
        body = np.clip(depth / 2, 0, 1)
        # 능선에서 진하고 아래로 갈수록 안개에 묻힌다.
        tone = 0.36 - layer * 0.062
        mist = np.clip(depth / (height * (0.17 - layer * 0.01)), 0, 1) ** 0.7
        dry = 0.13 * (brush - 0.5) * (1 - mist)
        shade = tone * (1 - mist) + (0.40 - layer * 0.055) * mist + dry
        gray = gray * (1 - body) + shade * body
    return np.clip(gray, 0, 1)


def plum_branch(width, height, seed=11):
    """먹 가지와 매화. 가지의 진하기와 꽃 그림을 준다."""
    rng = random.Random(seed)
    branch = Image.new("L", (width, height), 0)
    bloom = np.zeros((height, width, 4), np.float32)
    draw = ImageDraw.Draw(branch)
    tips = []

    def grow(x, y, angle, thick, length):
        for _ in range(int(length)):
            angle += rng.uniform(-0.20, 0.20)
            nx, ny = x + math.cos(angle) * width * 0.024, y + math.sin(angle) * width * 0.024
            # 붓이 눌리고 들리는 굵기 변화
            press = thick * rng.uniform(0.75, 1.2)
            draw.line([(x, y), (nx, ny)], fill=255, width=max(2, int(press)))
            draw.ellipse([nx - press / 2, ny - press / 2, nx + press / 2, ny + press / 2], fill=255)
            x, y, thick = nx, ny, thick * 0.955
            if rng.random() < 0.20 and thick > width * 0.004:
                grow(x, y, angle + rng.choice([-1, 1]) * rng.uniform(0.5, 1.1), thick * 0.55, length * 0.5)
            if rng.random() < 0.13 and thick < width * 0.018:
                tips.append((x, y))

    grow(width * 1.02, height * 0.66, math.pi + 0.34, width * 0.036, 27)
    for x, y in tips:
        flower(bloom, x, y, width * rng.uniform(0.018, 0.030), rng.uniform(0, 1.2), 5)
    for _ in range(14):
        flower(bloom, rng.uniform(0, width), rng.uniform(height * 0.25, height), width * rng.uniform(0.007, 0.012), rng.uniform(0, 6), 1)
    return np.asarray(branch, np.float32) / 255, bloom


def flower(layer, x, y, size, turn, petals):
    """가장자리로 갈수록 묽어지는 붉은 먹 꽃잎."""
    reach = int(size * 1.6)
    x0, x1 = max(0, int(x) - reach), min(layer.shape[1], int(x) + reach)
    y0, y1 = max(0, int(y) - reach), min(layer.shape[0], int(y) + reach)
    if x0 >= x1 or y0 >= y1:
        return
    ys, xs = np.mgrid[y0:y1, x0:x1].astype(np.float32)
    ink_depth = np.zeros_like(xs)
    for i in range(petals):
        a = turn + i * math.tau / 5
        d = np.hypot(xs - x - math.cos(a) * size * 0.60, ys - y - math.sin(a) * size * 0.60) / (size * 0.52)
        wet = np.clip((1 - d) * 5, 0, 1) * (0.55 + 0.45 * d)
        ink_depth = np.maximum(ink_depth, wet)
    color = as_color((214, 26, 54)) * (1.1 - 0.35 * ink_depth[..., None])
    if petals == 5:
        heart = np.exp(-((np.hypot(xs - x, ys - y) / (size * 0.22)) ** 2))[..., None]
        color = color * (1 - heart) + as_color((255, 220, 150)) * heart
    patch = layer[y0:y1, x0:x1]
    alpha = ink_depth[..., None]
    patch[..., :3] = patch[..., :3] * (1 - alpha) + color * alpha
    patch[..., 3:] = np.maximum(patch[..., 3:], alpha)


def ink_image(width, height, seed=3, dim=1.0):
    gray = ink_scene(width, height, seed)
    branch, bloom = plum_branch(width, height, seed + 8)
    texture = fractal_noise((height, width), seed + 5, 7, (3, 3))
    ink_alpha = np.clip(gaussian_filter(branch, 0.8) * (0.55 + 0.75 * texture), 0, 1)
    gray = gray * (1 - ink_alpha) + 0.045 * ink_alpha
    rgb = gray[..., None] * np.array([1.0, 0.97, 1.05], np.float32)
    petals = bloom[..., 3:] * (0.70 + 0.30 * texture[..., None])
    rgb = (rgb * (1 - petals) + bloom[..., :3] * petals) * dim
    return to_image(np.concatenate([rgb, np.ones_like(gray)[..., None]], -1))


def ink(c, x, y, w, h):
    art = ink_image(w * 2, h * 2, dim=0.72).resize((w * K, h * K), Image.BICUBIC)
    left, top = (x - c.origin[0]) * K, (y - c.origin[1]) * K
    region = (slice(top, top + h * K), slice(left, left + w * K))
    c.over(region, np.asarray(art, np.float32)[..., :3] / 255, np.ones((h * K, w * K), np.float32))


# ---- 레인 ----


def lane_cover():
    """SUD+ 덮개. 아래 80px은 흰 숫자와 녹색 숫자 자리다."""
    c = Canvas(430, 723)
    art = np.asarray(ink_image(860, 1446, seed=21, dim=0.62).resize((430 * K, 723 * K), Image.BICUBIC), np.float32)[..., :3] / 255
    tint = np.array([0.86, 0.72, 1.12], np.float32)
    c.over((slice(None), slice(None)), art * tint, np.ones((723 * K, 430 * K), np.float32))
    c.plate([(-10, 668), (60, 668), (76, 652), (354, 652), (370, 668), (440, 668), (440, 730), (-10, 730)], GUNMETAL, bevel=4)
    number_windows(c, 674)
    c.neon([(0, 720), (430, 720)], CYAN, width=2.4, glow=7)
    save(c.image(), "cover")


def number_windows(c, y):
    for x, label, color in ((24, "WHITE", (220, 220, 232)), (226, "GREEN", (90, 255, 150))):
        c.window(cut(x, y, 180, 36, 6), bevel=2.5)
        c.text(label, x + 14, y + 18, small(13), align="left", top=color, bottom=color)


def lift_shutter():
    """판정선 아래 LIFT 자리. 위에서 14~50px이 숫자 자리다."""
    c = Canvas(430, 723)
    c.plate(cut(-10, -10, 450, 750, 0), DARK, shadow=0, sheen=0.14)
    c.plate([(-10, 6), (440, 6), (440, 58), (300, 58), (284, 74), (146, 74), (130, 58), (-10, 58)], GUNMETAL, bevel=3)
    number_windows(c, 13)
    for row, y in enumerate(range(92, 723, 76)):
        c.plate(cut(8, y, 414, 64, (14, 14, 4, 4)), GUNMETAL, bevel=3, sheen=0.16)
        c.vents(40, y + 22, 90, 20, 8, slant=8)
        c.vents(300, y + 22, 90, 20, 8, slant=8)
        c.text(f"{row + 1:02}", 215, y + 32, wide(14), top=(30, 30, 36), bottom=(30, 30, 36))
    save(c.image(), "lift")


def shutters():
    """시작할 때 레인을 닫고 있다가 위아래로 열리는 문."""
    for name, top in (("shutter-top", True), ("shutter-bottom", False)):
        c = Canvas(430, 390)
        flip = (lambda pts: pts) if top else (lambda pts: [(x, 390 - y) for x, y in reversed(pts)])
        edge = [(-10, -10), (440, -10), (440, 340), (300, 340), (270, 366), (160, 366), (130, 340), (-10, 340)]
        c.plate(flip(edge), GUNMETAL, bevel=5, shadow=10, sheen=0.18)
        c.plate(flip([(20, -10), (410, -10), (410, 250), (330, 300), (100, 300), (20, 250)]), DARK, bevel=4, sheen=0.16)
        c.kumiko(flip([(34, -10), (396, -10), (396, 242), (326, 288), (104, 288), (34, 242)]), side=30, seed=7 if top else 8, strength=0.8)
        c.hatch(flip([(-10, 318), (124, 318), (140, 332), (-10, 332)]), (236, 176, 20), (20, 18, 16), 18)
        c.hatch(flip([(290, 332), (306, 318), (440, 318), (440, 332)]), (236, 176, 20), (20, 18, 16), 18)
        c.neon(flip([(-10, 341), (130, 341), (160, 367), (270, 367), (300, 341), (440, 341)]), width=2.4, glow=9)
        save(c.image(), name)


def notes():
    """원통 광택과 가로 반사 띠가 있는 막대."""
    kinds = {
        "white": (54, (244, 244, 250), (120, 120, 134), 0.30),
        "black": (42, (60, 110, 255), (0, 8, 170), 0.34),
        "scratch": (88, (255, 70, 70), (150, 0, 10), 0.24),
        "mine": (54, (120, 40, 60), (30, 4, 12), 0.5),
    }
    for kind, (width, light, dark, shine_x) in kinds.items():
        save(cylinder_note(width, 14, light, dark, shine_x, kind == "mine"), "mine" if kind == "mine" else f"note-{kind}")
        if kind == "mine":
            continue
        for state, alpha, boost in (("body", 0.55, 0.7), ("active", 0.9, 0.95)):
            save(long_note_body(width, light, dark, alpha, boost), f"{state}-{kind}")


def cylinder_note(width, height, light, dark, shine_x, hazard):
    w, h = width * K, height * K
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    v, u = ys / h, xs / w
    round_light = np.clip(1 - ((v - 0.34) / 0.62) ** 2, 0, 1)
    color = as_color(dark) + (as_color(light) - as_color(dark)) * round_light[..., None]
    shine = np.exp(-(((u - shine_x) / 0.10) ** 2)) + 0.45 * np.exp(-(((u - 0.80) / 0.05) ** 2))
    color = color + (shine * round_light * (0.25 if hazard else 0.85))[..., None]
    if hazard:
        stripe = ((xs + ys) / K) % 12 < 5
        color = np.where(stripe[..., None], as_color((255, 60, 40)) * round_light[..., None], color)
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).polygon([(x * K, y * K) for x, y in cut(0.5, 0, width - 1, height, 2)], fill=255)
    inside = distance_transform_edt(np.asarray(mask) > 0) / K
    color = color * np.clip(0.18 + inside / 1.1, 0.18, 1)[..., None]
    rgba = np.concatenate([color, (np.asarray(mask, np.float32) / 255)[..., None]], -1)
    return shrink(rgba, 2)


def long_note_body(width, light, dark, alpha, boost):
    w = width * K
    u = np.arange(w, dtype=np.float32) / w
    round_light = np.clip(1 - ((u - 0.38) / 0.66) ** 2, 0, 1)
    color = (as_color(dark) + (as_color(light) - as_color(dark)) * round_light[:, None]) * boost
    edge = np.minimum(np.arange(w), w - 1 - np.arange(w)) / K
    rim = np.clip(1.6 - edge, 0, 1)[:, None]
    color = color * (1 - rim) + (as_color(light) * 1.1 + 0.1) * rim
    a = np.where(edge < 0.7, 0, alpha + (1 - alpha) * rim[:, 0])
    row = np.concatenate([color, a[:, None]], -1)
    return shrink(np.broadcast_to(row, (4 * K, w, 4)), 2)


def shrink(rgba, scale):
    n = K // scale
    h, w = rgba.shape[0] // n, rgba.shape[1] // n
    alpha = rgba[..., 3:]
    packed = np.concatenate([np.clip(rgba[..., :3], 0, 1) * alpha, alpha], -1)[: h * n, : w * n]
    packed = packed.reshape(h, n, w, n, 4).mean((1, 3))
    return to_image(np.concatenate([packed[..., :3] / np.maximum(packed[..., 3:], 1e-4), packed[..., 3:]], -1))


# ---- 조작부 ----


def keys():
    caps = {
        "white": (44, 78, ((236, 236, 244), (150, 150, 166)), ((250, 252, 255), (120, 200, 255))),
        "black": (32, 62, ((104, 104, 118), (44, 44, 54)), ((180, 130, 255), (92, 30, 230))),
    }
    for kind, (w, h, off, on) in caps.items():
        for state, material in (("", off), ("-on", on)):
            c = Canvas(w + 8, h + 8)
            c.plate(cut(4, 4, w, h, 3), material, bevel=4, relief=0.5, sheen=0.05, shadow=2)
            band = 4 + h * 0.52
            c.fill([(8, band), (w, band), (w, band + h * 0.16), (8, band + h * 0.16)], (112, 88, 190) if not state else (255, 255, 255), 0.35)
            save(c.image(light=0), f"key-{kind}{state}")


def turntable_label():
    """돌아가는 가운데 라벨: 삼잎 문양 별과, 도는 것이 보이게 하는 표시."""
    size = 124
    c = Canvas(size, size)
    center = size / 2

    def at(radius, turns):
        return (center + math.cos(turns * math.tau) * radius, center + math.sin(turns * math.tau) * radius)

    c.plate(circle(center, center, 27), VIOLET, bevel=3, shadow=2)
    c.window(circle(center, center, 22), bevel=1.5, top=(30, 20, 56), bottom=(12, 8, 24), gloss=0)
    line = (206, 176, 255)
    for i in range(6):
        tip, left, right = at(19, i / 6), at(11, (i - 0.5) / 6), at(11, (i + 0.5) / 6)
        c.stroke([(center, center), tip], line, 1.1)
        c.stroke([left, tip, right], line, 1.1)
        c.stroke([(center, center), right], line, 0.8, 0.7)
        c.stroke([at(19, i / 6), at(19, (i + 1) / 6)], line, 1.1)
    for turns, length in ((-0.25, 24), (0.25, 12)):
        c.stroke([at(57, turns), at(57 - length, turns)], (214, 166, 255), 3.2)
    save(c.image(light=0), "turntable")


def gauge():
    """칸 뜻은 docs/skin-format.md 10.2절 gauge와 같다: 켜진 빨강·파랑, 꺼진 빨강·파랑."""
    w, h = 9 * K, 28 * K
    cells = [((255, 210, 190), (255, 20, 40), 1), ((220, 255, 245), (0, 206, 170), 1), ((120, 20, 34), (60, 8, 16), 0), ((24, 70, 66), (8, 30, 30), 0)]
    strip = np.zeros((h, w * 4, 4), np.float32)
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    for index, (hot, base, lit) in enumerate(cells):
        u, v = (xs / w - 0.5) * 2, (ys / h - 0.42) * 2
        core = np.exp(-((u / 0.55) ** 2)) * np.exp(-((v / 0.75) ** 2)) if lit else np.exp(-((u / 0.8) ** 2)) * 0.6
        color = as_color(base) + (as_color(hot) - as_color(base)) * core[..., None]
        color *= np.clip(1.15 - ys / h * 0.45, 0, 1)[..., None]
        inside = (np.abs(xs - w / 2) < w * 0.40).astype(np.float32)
        strip[:, index * w : (index + 1) * w] = np.concatenate([color, inside[..., None]], -1)
    save(shrink(strip, 2), "gauge")


def bars():
    """스코어 그래프 막대. 유리관처럼 왼쪽에 반사가 있다."""
    for name, light, dark in (("bar-score", (130, 246, 255), (0, 150, 190)), ("bar-best", (226, 255, 160), (96, 160, 40)), ("bar-target", (255, 196, 206), (196, 60, 92))):
        w, h = 94 * 2, 536 * 2
        ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
        u, v = xs / w, ys / h
        body = 0.55 + 0.45 * np.cos((u - 0.42) * 2.6)
        color = as_color(dark) + (as_color(light) - as_color(dark)) * body[..., None]
        color += (0.34 * np.exp(-(((u - 0.24) / 0.07) ** 2)) + 0.12 * np.exp(-(((u - 0.80) / 0.04) ** 2)))[..., None]
        color *= (1.08 - 0.38 * v)[..., None]
        edge = np.minimum(np.minimum(xs, w - 1 - xs), ys)
        color = np.where((edge < 2)[..., None], as_color(light) * 1.1, color)
        color = np.where(((ys > 3) & (ys < 14))[..., None], color * 0.4 + 0.6, color)
        save(to_image(np.concatenate([color, np.full((h, w, 1), 0.93, np.float32)], -1)), name)


def goal_bar():
    """타깃의 최종 점수까지 서 있는 빈 유리관. 점수가 오르면 `bar-target`이 안을 채운다."""
    w, h = 94 * 2, 536 * 2
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    u, v = xs / w, ys / h
    shine = 0.55 * np.exp(-(((u - 0.24) / 0.09) ** 2)) + 0.25 * np.exp(-(((u - 0.80) / 0.05) ** 2))
    glass = as_color((150, 146, 170)) + shine[..., None] * 0.5
    alpha = 0.30 + 0.22 * shine - 0.10 * v
    edge = np.minimum(np.minimum(xs, w - 1 - xs), ys)
    outline = edge < 2
    glass = np.where(outline[..., None], as_color((255, 214, 224)), glass)
    alpha = np.where(outline, 0.85, alpha)
    save(to_image(np.concatenate([glass, alpha[..., None]], -1)), "bar-goal")


def bpm_housing():
    """START를 누르면 좌우로 갈라지는 BPM 창. 가운데 x=150이고 closed 폭은 252다."""
    c = Canvas(300, 128)
    shape = [(24, 36), (38, 22), (74, 22), (90, 6), (210, 6), (226, 22), (262, 22), (276, 36), (276, 92), (260, 108), (40, 108), (24, 92)]
    glass = [(36, 42), (46, 34), (80, 34), (96, 18), (204, 18), (220, 34), (254, 34), (264, 42), (264, 86), (252, 97), (48, 97), (36, 86)]
    c.plate(shape, VIOLET, bevel=6, shadow=8)
    c.window(glass, bevel=3)
    c.bolt(32, 66, 2.6)
    c.bolt(268, 66, 2.6)
    image = c.image()
    save(image.crop((0, 0, 300, 256)), "bpm-left")
    save(image.crop((300, 0, 600, 256)), "bpm-right")
    save(image.crop((296, 0, 304, 256)), "bpm-middle")


# ---- 글자 ----


SIGNED_CELLS = list("0123456789") + [" ", "+"] + list("0123456789") + [" ", "-"]


def digits():
    strips = {"digits-large": (38, 34, 36, 1.1), "digits-medium": (29, 25, 27, 0.9), "digits-small": (19, 18, 17.5, 0.6)}
    for name, (w, h, size, weight) in strips.items():
        digit_strip(name, "0123456789", w, h, wide(size), weight)
    digit_strip("digits-signed", SIGNED_CELLS, 29, 25, wide(27), 0.9)
    digit_strip("digits-tiny", "0123456789", 11, 18, small(18), 0)


def digit_strip(name, chars, w, h, font, weight):
    c = Canvas(w * len(chars), h)
    for index, char in enumerate(chars):
        if char == "-":
            x = (index + 0.5) * w
            c.fill([(x - w * 0.26, h * 0.45), (x + w * 0.26, h * 0.45), (x + w * 0.26, h * 0.57), (x - w * 0.26, h * 0.57)], (255, 255, 255))
        elif char != " ":
            c.text(char, (index + 0.5) * w, h / 2, font, top=(255, 255, 255), bottom=(196, 196, 214), weight=weight)
    save(c.image(light=0), name)


def tracked_mask(text, font, tracking, size, top):
    """글자 사이를 `tracking`px 벌려 가운데에 쓴 마스크."""
    widths = [font.getbbox(char)[2] - font.getbbox(char)[0] if char != " " else font.getlength(" ") for char in text]
    gap = tracking * K
    x = (size[0] - sum(widths) - gap * (len(text) - 1)) / 2
    image = Image.new("L", size, 0)
    draw = ImageDraw.Draw(image)
    for char, width in zip(text, widths):
        draw.text((x - font.getbbox(char)[0], top), char, font=font, fill=255)
        x += width + gap
    return image


def tracked_width(text, font, tracking):
    widths = [font.getbbox(char)[2] - font.getbbox(char)[0] if char != " " else font.getlength(" ") for char in text]
    return sum(widths) / K + tracking * (len(text) - 1)


def neon_word(text, cell, font, light, dark, line, stretch, padding=16, tracking=4.5):
    """판정 문자: 어두운 테두리 안에 밝은 선, 그 안에 채운 글자, 밖으로 번지는 빛."""
    _, cap_top, _, cap_bottom = font.getbbox("H")
    width = cell or tracked_width(text, font, tracking) + padding * 2
    height = (cap_bottom - cap_top) / K * stretch + padding * 2
    raw_h = round((cap_bottom - cap_top) + padding * 2 * K / stretch)
    raw = tracked_mask(text, font, tracking, (round(width * K), raw_h), padding * K / stretch - cap_top)
    solid = np.asarray(raw.resize((raw.width, round(height * K)), Image.BICUBIC), np.float32) / 255
    outside = distance_transform_edt(solid < 0.5) / K
    inside = distance_transform_edt(solid >= 0.5) / K

    def ring(start, end):
        return np.clip((outside - start) * K, 0, 1) * np.clip((end - outside) * K, 0, 1)

    rows = np.linspace(0, 1, solid.shape[0], dtype=np.float32)[:, None, None]
    ramp = np.clip((rows - padding / height) / (1 - 2 * padding / height), 0, 1)
    face = as_color(light) + (as_color(dark) - as_color(light)) * ramp
    face = face * (0.80 + 0.35 * np.clip((inside - 1.4) * K, 0, 1))[..., None]
    halo = np.exp(-((outside / 5.0) ** 1.4)) * (outside > 0)
    rgb = as_color(line)[None, None] * np.ones((*solid.shape, 1), np.float32)
    alpha = halo * 0.55
    for color, mask in ((as_color(line) * 0.12, ring(0, 2.0)), (as_color(line) * 0.55 + 0.4, ring(2.0, 3.3)), (as_color(line) * 0.2, ring(3.3, 4.6))):
        rgb = rgb * (1 - mask[..., None]) + color * mask[..., None]
        alpha = np.maximum(alpha, mask)
    rgb = rgb * (1 - solid[..., None]) + face * solid[..., None]
    alpha = np.maximum(alpha, solid)
    return shrink(np.concatenate([rgb, alpha[..., None]], -1), 2)


# 채움 위쪽, 채움 아래쪽, 빛나는 선
PGREAT_COLORS = [((240, 255, 255), (90, 206, 255), (0, 150, 255)), ((255, 226, 250), (255, 86, 196), (255, 0, 150)), ((236, 255, 244), (96, 255, 190), (0, 200, 130)), ((250, 240, 255), (176, 130, 255), (120, 40, 255))]
WORDS = {
    "great": ("GREAT", ((255, 250, 200), (255, 176, 30), (255, 110, 0))),
    "good": ("GOOD", ((230, 255, 200), (100, 214, 60), (30, 150, 0))),
    "bad": ("BAD", ((236, 214, 255), (150, 80, 240), (90, 0, 200))),
    "poor": ("POOR", ((255, 214, 214), (240, 40, 60), (190, 0, 20))),
}
JUDGE_STRETCH = 1.36


def stack(images):
    sheet = Image.new("RGBA", (images[0].width, sum(i.height for i in images)))
    y = 0
    for image in images:
        sheet.paste(image, (0, y))
        y += image.height
    return sheet


def judge_words():
    font = heavy(49)
    save(stack([neon_word("GREAT", None, font, *color, JUDGE_STRETCH) for color in PGREAT_COLORS]), "judge-pgreat")
    for name, (text, color) in WORDS.items():
        save(neon_word(text, None, font, *color, JUDGE_STRETCH), f"judge-{name}")


def combo_digits():
    """숫자 칸은 40px인데 빛이 옆 칸까지 번진다. 칸 밖은 잘리므로 칸을 넉넉히 두고 겹쳐 그린다."""
    font = heavy(49)
    rows = []
    for color in [*PGREAT_COLORS, WORDS["great"][1], WORDS["good"][1]]:
        cells = [neon_word(d, 64, font, *color, JUDGE_STRETCH) for d in "0123456789"]
        row = Image.new("RGBA", (cells[0].width * 10, cells[0].height))
        for index, cell in enumerate(cells):
            row.paste(cell, (index * cell.width, 0))
        rows.append(row)
    save(stack(rows), "combo")


def big_words():
    font = heavy(58)
    save(neon_word("FULL COMBO", None, font, (255, 255, 230), (255, 180, 30), (255, 60, 160), 1.3, 20), "full-combo")
    save(neon_word("FAILED", None, font, (255, 200, 200), (200, 10, 30), (255, 0, 40), 1.3, 20), "failed")


def label_sheet(name, size, entries):
    """글자를 넣은 육각 이름표를 세로로 쌓는다. 순서는 `image-index`의 값과 같다."""
    w, h = size
    c = Canvas(w, h * len(entries))
    for index, (text, material, align) in enumerate(entries):
        y = index * h
        if material:
            c.plate(cut(2, y + 2, w - 4, h - 4, h / 2 - 2), material, bevel=3, relief=0.6, shadow=0, sheen=0)
            c.window(cut(5, y + 5, w - 10, h - 10, h / 2 - 5), bevel=1, top=tuple(v // 2 for v in material[1]), bottom=tuple(v // 5 for v in material[1]), gloss=0.05)
        x = {"left": 22, "center": w / 2}[align]
        c.text(text, x, y + h / 2, wide(11.5), align=align, weight=0.4)
    save(c.image(light=0), name)


def labels():
    difficulty = [("LEVEL", ((170, 170, 186), (84, 84, 98))), ("BEGINNER", ((130, 255, 150), (20, 140, 50))), ("NORMAL", ((130, 190, 255), (20, 80, 210))), ("HYPER", ((255, 220, 120), (190, 110, 0))), ("ANOTHER", ((255, 140, 140), (190, 14, 30))), ("INSANE", ((226, 160, 255), (120, 20, 200)))]
    label_sheet("difficulty", (212, 38), [(t, m, "left") for t, m in difficulty])
    label_sheet("lane-option", (156, 28), [(t, None, "center") for t in ("OFF", "RANDOM", "R-RANDOM", "S-RANDOM", "MIRROR")])
    ranks = [((255, 250, 190), (230, 150, 20)), ((250, 250, 255), (150, 160, 190)), ((255, 210, 170), (196, 104, 50))] + [((200, 200, 216), (120, 120, 140))] * 5
    c = Canvas(84, 32 * len(ranks))
    for index, (text, (top, bottom)) in enumerate(zip(["AAA", "AA", "A", "B", "C", "D", "E", "F"], ranks)):
        c.text(text, 42, index * 32 + 16, wide(16), top=top, bottom=bottom, weight=0.9)
    save(c.image(light=0), "rank")
    c = Canvas(212, 38)
    c.plate(cut(2, 2, 208, 34, 17), STEEL, bevel=3, relief=0.6, shadow=0, sheen=0)
    c.window(cut(5, 5, 202, 28, 14), bevel=1)
    save(c.image(light=0), "rank-plate")
    for name, words in (("label-bpm", ((64, "MIN"), (150, "BPM"), (236, "MAX"))), ("label-lane", ((56, "SUD+"), (150, "GREEN"), (244, "LIFT")))):
        c = Canvas(300, 18)
        for x, word in words:
            c.text(word, x, 9, wide(8.5), weight=0.3, top=(120, 255, 170) if word == "GREEN" else (238, 238, 246), bottom=(80, 220, 130) if word == "GREEN" else (176, 176, 194))
        save(c.image(light=0), name)
    for name, color in (("fast", CYAN), ("slow", AMBER)):
        save(neon_word(name.upper(), None, heavy(19), (255, 255, 255), color, color, 1, 7, 2.5), name)


# ---- 빛 ----


def bomb():
    """봄 16장: 흰 심지, 가로로 번지는 섬광, 튀는 꽃잎."""
    side, frames = 320, 16
    ys, xs = np.mgrid[0:side, 0:side].astype(np.float32)
    x, y = (xs - side / 2) / (side / 2), (ys - side / 2) / (side / 2)
    r, angle = np.hypot(x, y), np.arctan2(y, x)
    rng = random.Random(5)
    petals = [(rng.uniform(0, math.tau), rng.uniform(0.45, 0.95), rng.uniform(0, math.tau), rng.uniform(-3, 3), rng.uniform(0.05, 0.10)) for _ in range(14)]
    spikes = [(rng.uniform(0, math.tau), rng.uniform(0.5, 1.0), rng.uniform(14, 40)) for _ in range(12)]
    sheet = Image.new("RGBA", (side * 4, side * 4))
    violet, pink = as_color((150, 50, 255)), as_color((255, 60, 210))
    for frame in range(frames):
        t = frame / (frames - 1)
        fade = (1 - t) ** 1.5
        core = np.exp(-((r / (0.26 * (1 - 0.55 * t))) ** 2)) * fade
        flare = np.exp(-((y / (0.045 * (1 - 0.6 * t))) ** 2)) * np.exp(-((x / 0.62) ** 2)) * fade
        halo = np.exp(-((r / 0.42) ** 2)) * fade
        ray = sum(np.clip(np.cos(angle - a), 0, 1) ** (n * 8) * np.clip(1 - r / (length * (0.5 + 0.5 * t)), 0, 1) for a, length, n in spikes) * fade
        ring_r = 0.22 + 0.36 * (1 - (1 - t) ** 3)
        # 고리는 모서리를 깎은 팔각형이다.
        octagon = r * np.cos((angle + math.pi / 8) % (math.pi / 4) - math.pi / 8)
        ring = np.exp(-(((octagon - ring_r) / 0.014) ** 2)) * fade**1.6 * 0.7
        shards = Image.new("L", (side, side), 0)
        draw = ImageDraw.Draw(shards)
        for a, speed, turn, spin, size in petals:
            distance = speed * (1 - (1 - t) ** 2.2)
            cx, cy = (1 + math.cos(a) * distance) * side / 2, (1 + math.sin(a) * distance + 0.12 * t * t) * side / 2
            draw.polygon(petal(cx, cy, size * side / 2 * (1 - 0.4 * t), turn + spin * t * 3), fill=int(255 * (1 - t) ** 0.7))
        shard = np.asarray(shards.filter(ImageFilter.GaussianBlur(0.8)), np.float32) / 255
        rgb = core[..., None] * 1.1 + flare[..., None] * (violet * 0.6 + 0.5) + halo[..., None] * violet * 0.75 + ray[..., None] * (pink * 0.5 + 0.35)
        rgb = rgb + ring[..., None] * (violet * 0.6 + 0.3) + shard[..., None] * (pink * 0.7 + 0.3)
        rgb = rgb * np.clip((1 - r) * 8, 0, 1)[..., None]
        sheet.paste(additive(rgb), ((frame % 4) * side, (frame // 4) * side))
    save(sheet, "bomb")


def petal(x, y, size, turn):
    """끝이 갈라진 벚꽃잎."""
    outline = [(0, 1), (0.5, 0.45), (0.55, -0.2), (0.28, -0.85), (0, -0.55), (-0.28, -0.85), (-0.55, -0.2), (-0.5, 0.45)]
    c, s = math.cos(turn), math.sin(turn)
    return [(x + (px * c - py * s) * size, y + (px * s + py * c) * size) for px, py in outline]


def hold_loop():
    """CN을 누르는 동안 도는 빛 8장."""
    side, frames = 256, 8
    ys, xs = np.mgrid[0:side, 0:side].astype(np.float32)
    x, y = (xs - side / 2) / (side / 2), (ys - side / 2) / (side / 2)
    r, angle = np.hypot(x, y), np.arctan2(y, x)
    sheet = Image.new("RGBA", (side * 4, side * 2))
    violet = as_color((120, 60, 255))
    for frame in range(frames):
        t = frame / frames
        spin = angle + t * math.tau / 6
        blades = np.clip(np.cos(spin * 6), 0, 1) ** 6 * np.exp(-((r / 0.5) ** 2))
        pulse = 0.85 + 0.15 * math.cos(t * math.tau)
        rgb = np.exp(-((r / 0.20) ** 2))[..., None] * 1.0 * pulse + np.exp(-((r / 0.42) ** 2))[..., None] * violet * 0.8
        rgb = rgb + blades[..., None] * (violet * 0.7 + 0.3) * 0.8 + (np.exp(-((y / 0.05) ** 2)) * np.exp(-((x / 0.7) ** 2)))[..., None] * 0.5
        rgb = rgb * np.clip((1 - r) * 6, 0, 1)[..., None]
        sheet.paste(additive(rgb), ((frame % 4) * side, (frame // 4) * side))
    save(sheet, "hold")


def beam():
    """키빔: 가운데가 밝고 위로 갈수록 가늘게 사라진다. 흰 그림에 스킨이 색을 곱한다."""
    w, h = 64, 512
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    u, v = np.abs(xs / (w - 1) - 0.5) * 2, ys / h
    column = 0.35 + 0.65 * np.exp(-((u / 0.45) ** 2))
    alpha = column * v**1.7
    save(to_image(np.concatenate([np.ones((h, w, 3), np.float32), alpha[..., None]], -1)), "beam")


# ---- 배경 ----


def bga_back():
    """BGA가 없는 곡에서 보이는 그림."""
    art = ink_image(1320, 990, seed=33, dim=0.55)
    save(art.convert("RGB").convert("RGBA"), "bga-back")


def song_card():
    """시작할 때 BGA 자리에 떠오르는 곡 소개 판. 그림 창은 (36, 36) 688x230, 글자 창은 그 아래다."""
    c = Canvas(780, 440, (0, 0))
    c.plate([(50, 14), (730, 14), (766, 50), (766, 300), (740, 326), (740, 396), (710, 426), (70, 426), (40, 396), (40, 326), (14, 300), (14, 50)], GUNMETAL, bevel=6, shadow=10, sheen=0.16)
    c.plate(cut(36, 34, 708, 246, 14), VIOLET, bevel=4, shadow=4)
    c.window(cut(44, 42, 692, 230, 10), bevel=4, gloss=0)
    c.window(cut(62, 294, 656, 112, 16), top=(40, 30, 64), bottom=(6, 5, 12))
    c.neon([(26, 120), (26, 60), (54, 28), (200, 28)], width=2, glow=8)
    c.neon([(754, 200), (754, 260), (728, 286), (580, 286)], width=2, glow=8)
    c.vents(660, 20, 60, 8, 9, slant=4)
    save(c.image(), "song-card")


PIECES = [frame_left, frame_center, frame_right, lane_cover, lift_shutter, shutters, notes, keys, turntable_label, gauge, bars, goal_bar, bpm_housing, digits, judge_words, combo_digits, big_words, labels, bomb, hold_loop, beam, bga_back, song_card]


def run(piece):
    piece()


def main(pieces, usage):
    """명령줄에 이름을 주면 그 그림만, 없으면 모두 만든다."""
    if len(sys.argv) < 2:
        sys.exit(usage)
    IMG_DIR.mkdir(exist_ok=True)
    names = sys.argv[2:]
    chosen = [piece for piece in pieces if not names or piece.__name__ in names]
    with ProcessPoolExecutor(max_workers=3) as pool:
        list(pool.map(run, chosen))


if __name__ == "__main__":
    main(PIECES, __doc__)
