#!/usr/bin/env python3
"""select.pskin, decide.pskin, result.pskin이 쓰는 그림을 모두 img/에 만든다.

사용법: tools/make_screen_images.py <글꼴 폴더> [이름…]

글꼴과 라이브러리는 make_images.py와 같다. 재질과 수묵 그림도 거기 것을 쓴다.
"""

import math
import random

import numpy as np
from make_images import (
    AMBER, CYAN, MAGENTA, MINT, RED, circle, digit_strip, fractal_noise, heavy, ink_scene, label_sheet, main, petal, plum_branch, save, small, wide,
)
from metal import DARK, GOLD, GUNMETAL, K, NEON, STEEL, VIOLET, Canvas, additive, as_color, cut, mirrored, to_image
from PIL import Image, ImageDraw
from scipy.ndimage import distance_transform_edt, gaussian_filter

GREY_TEXT = (168, 168, 184)
DIFFICULTIES = [("BEGINNER", (70, 235, 110)), ("NORMAL", (70, 150, 255)), ("HYPER", (255, 178, 40)), ("ANOTHER", (255, 60, 84)), ("INSANE", (190, 80, 255))]


# ---- 배경 ----


def graded(gray, stops):
    """밝기를 색으로 바꾼다. `stops`는 (밝기, 색)이다."""
    levels = [level for level, _ in stops]
    return np.stack([np.interp(gray, levels, [color[c] / 255 for _, color in stops]) for c in range(3)], -1).astype(np.float32)


def pattern_lines(width, height, kind, step):
    """전통 문양의 선: 청해파(seigaiha), 귀갑(kikko), 바둑판(ichimatsu)."""
    scale = 2
    image = Image.new("L", (width * scale, height * scale), 0)
    draw = ImageDraw.Draw(image)
    s = step * scale
    if kind == "seigaiha":
        for row in range(int(height * scale / (s / 2)) + 3):
            for col in range(-1, int(width * scale / (s * 2)) + 2):
                cx, cy = col * s * 2 + (row % 2) * s, row * s / 2
                draw.ellipse([cx - s, cy - s, cx + s, cy + s], fill=0)
                for radius in (1.0, 0.7, 0.4):
                    r = s * radius
                    draw.ellipse([cx - r, cy - r, cx + r, cy + r], outline=255, width=2)
    elif kind == "kikko":
        dx, dy = s * math.sqrt(3), s * 1.5
        for row in range(int(height * scale / dy) + 2):
            for col in range(int(width * scale / dx) + 2):
                cx, cy = col * dx + (row % 2) * dx / 2, row * dy
                for radius in (1.0, 0.62):
                    points = [(cx + s * radius * math.sin(i * math.pi / 3), cy + s * radius * math.cos(i * math.pi / 3)) for i in range(7)]
                    draw.line(points, fill=255, width=2)
    else:
        for row in range(int(height * scale / s) + 1):
            for col in range(row % 2, int(width * scale / s) + 1, 2):
                draw.rectangle([col * s, row * s, (col + 1) * s, (row + 1) * s], fill=150)
    return np.asarray(image.resize((width, height), Image.LANCZOS), np.float32) / 255


def cloud_mask(width, height, clouds):
    """겐지구름: 끝이 둥근 가로 띠를 엇갈려 쌓은 구름. `clouds`는 (x, y, 폭, 띠 높이, 씨앗)이다."""
    scale = 3
    image = Image.new("L", (width * scale, height * scale), 0)
    draw = ImageDraw.Draw(image)
    for x, y, w, band, seed in clouds:
        rng = random.Random(seed)
        for row in range(4):
            inset = abs(row - 1.4) * w * 0.13 + rng.uniform(0, w * 0.12)
            shift = rng.uniform(-0.10, 0.10) * w
            top = y + row * band * 0.94
            draw.rounded_rectangle([v * scale for v in (x + inset + shift, top, x + w - inset + shift, top + band)], radius=band * scale / 2, fill=255)
    return np.asarray(image.resize((width, height), Image.LANCZOS), np.float32) / 255


def lay_clouds(rgb, clouds, kind, step, fill, line, strength=1.0):
    height, width = rgb.shape[:2]
    mask = cloud_mask(width, height, clouds)
    lines = pattern_lines(width, height, kind, step)
    edge = np.clip(gaussian_filter(mask, 0.8) - gaussian_filter(mask, 2.0), 0, 1) * 5
    face = as_color(fill) + as_color(line) * (lines * 0.42)[..., None]
    alpha = (mask * 0.86 * strength)[..., None]
    rgb = rgb * (1 - alpha) + face * alpha
    return rgb + as_color(line) * np.clip(edge, 0, 1)[..., None] * strength


def ink_backdrop(name, stops, seed, flip, clouds, bloom_gain=1.0):
    """수묵 풍경에 색을 입히고 구름과 매화를 얹은 배경. 1.5배로 늘려 그린다."""
    width, height = 1280, 720
    gray = ink_scene(width, height, seed)
    branch, bloom = plum_branch(width, height, seed + 8)
    if flip:
        gray, branch, bloom = gray[:, ::-1], branch[:, ::-1], bloom[:, ::-1]
    rgb = graded(gray, stops)
    for group in clouds:
        rgb = lay_clouds(rgb, *group)
    ink_alpha = np.clip(gaussian_filter(branch, 0.7), 0, 1)[..., None] * 0.9
    rgb = rgb * (1 - ink_alpha) + 0.02 * ink_alpha
    petals = bloom[..., 3:]
    rgb = rgb * (1 - petals) + bloom[..., :3] * bloom_gain * petals
    rgb = rgb + (fractal_noise((height, width), seed + 3, 8, (6, 6))[..., None] - 0.5) * 0.05
    ys, xs = np.mgrid[0:height, 0:width].astype(np.float32)
    vignette = 1 - 0.55 * np.clip(np.hypot((xs / width - 0.5) * 1.25, (ys / height - 0.5) * 1.25) - 0.25, 0, 1)
    save(Image.fromarray((np.clip(rgb * vignette[..., None], 0, 1) * 255 + 0.5).astype(np.uint8), "RGB"), name)


def back_select():
    stops = [(0, (4, 3, 12)), (0.22, (28, 12, 66)), (0.42, (92, 26, 140)), (0.62, (226, 64, 170)), (0.85, (255, 214, 240))]
    clouds = [
        ([(-120, 40, 520, 26, 1), (760, 470, 700, 28, 2)], "seigaiha", 13, (20, 10, 52), (128, 70, 255), 0.9),
        ([(520, 90, 420, 20, 3), (-60, 560, 460, 24, 4)], "kikko", 10, (50, 8, 60), (255, 70, 190), 0.8),
    ]
    ink_backdrop("back-select", stops, 5, True, clouds)


def back_decide():
    stops = [(0, (2, 2, 6)), (0.3, (16, 9, 34)), (0.6, (58, 26, 96)), (0.9, (150, 90, 210))]
    clouds = [
        ([(-140, 60, 620, 24, 5), (820, 540, 640, 28, 6)], "seigaiha", 13, (12, 8, 26), (110, 74, 200), 0.75),
        ([(720, 40, 460, 20, 7), (-60, 560, 500, 24, 8)], "ichimatsu", 9, (14, 8, 26), (150, 70, 170), 0.65),
    ]
    ink_backdrop("back-decide", stops, 33, False, clouds, 0.8)


def back_clear():
    stops = [(0, (24, 4, 26)), (0.2, (110, 16, 66)), (0.42, (226, 62, 70)), (0.62, (255, 164, 70)), (0.85, (255, 246, 210))]
    clouds = [
        ([(-120, 70, 520, 26, 11), (820, 480, 640, 28, 12)], "seigaiha", 13, (96, 12, 70), (255, 190, 110), 0.8),
        ([(420, 30, 460, 20, 13), (120, 600, 520, 24, 14)], "kikko", 10, (140, 26, 60), (255, 220, 130), 0.7),
    ]
    ink_backdrop("back-clear", stops, 45, True, clouds)


def back_failed():
    stops = [(0, (3, 4, 9)), (0.3, (16, 20, 34)), (0.6, (48, 58, 84)), (0.9, (128, 142, 172))]
    clouds = [
        ([(-120, 70, 520, 26, 11), (820, 480, 640, 28, 12)], "seigaiha", 13, (12, 15, 26), (84, 100, 140), 0.8),
        ([(420, 30, 460, 20, 13), (120, 600, 520, 24, 14)], "kikko", 10, (12, 14, 24), (90, 96, 124), 0.7),
    ]
    ink_backdrop("back-failed", stops, 45, True, clouds, 0.45)


# ---- 번개, 문장, 꽃잎 ----


def stripe_bolt(name, width, height, points, widths):
    """여러 줄로 된 번개. 꺾인 곳은 뾰족하게 뻗고, 폭은 `widths`를 따라 줄어든다."""
    scale = 3
    points = np.array(points, np.float32)
    normals = []
    for i in range(len(points)):
        before = points[i] - points[i - 1] if i > 0 else points[1] - points[0]
        after = points[i + 1] - points[i] if i + 1 < len(points) else before
        n0, n1 = (np.array([-d[1], d[0]]) / np.hypot(*d) for d in (before, after))
        miter = n0 + n1
        miter = miter / max(np.hypot(*miter), 1e-3)
        normals.append(miter / max(float(miter @ n0), 0.36))
    normals = np.array(normals)
    half = np.array(widths, np.float32)[:, None] / 2

    def band(start, end):
        image = Image.new("L", (width * scale, height * scale), 0)
        left, right = points + normals * half * start, points + normals * half * end
        # 꺾인 구간마다 따로 칠한다. 한 다각형으로 칠하면 겹친 곳이 비어 버린다.
        draw = ImageDraw.Draw(image)
        for i in range(len(points) - 1):
            quad = [left[i], left[i + 1], right[i + 1], right[i]]
            draw.polygon([(float(x) * scale, float(y) * scale) for x, y in quad], fill=255)
        return np.asarray(image.resize((width, height), Image.LANCZOS), np.float32) / 255

    body = band(-1, 1)
    stripes = np.zeros_like(body)
    for start, end, power in ((-1, -0.86, 1), (-0.70, -0.60, 0.8), (-0.46, -0.10, 1), (0.02, 0.12, 0.7), (0.26, 0.62, 0.9), (0.72, 0.78, 0.7), (0.90, 1, 1)):
        stripes = np.maximum(stripes, band(start, end) * power)
    ys, xs = np.mgrid[0:height, 0:width].astype(np.float32)
    phase = (xs * 0.9 + ys * 1.3) / 150
    tint = 0.5 + 0.5 * np.sin(phase)[..., None]
    pink = np.clip(np.sin(phase * 0.6 + 1.0), 0, 1)[..., None] ** 2
    color = as_color((110, 206, 255)) * (1 - tint) + as_color((160, 120, 255)) * tint
    color = color * (1 - pink * 0.6) + as_color((255, 170, 240)) * pink * 0.6
    color = color + 0.30 * (np.sin(phase * 7)[..., None] > 0.86)
    glow = gaussian_filter(body, 12) * 0.55 * (1 - body)
    rgb = as_color((14, 8, 40)) * (1 - stripes[..., None]) + color * stripes[..., None]
    rgb = rgb * body[..., None] + as_color(NEON) * (1 - body[..., None])
    save(to_image(np.concatenate([rgb, np.maximum(body * np.maximum(stripes, 0.72), glow)[..., None]], -1)), name)


def bolts():
    stripe_bolt("bolt-a", 1000, 640, [(990, 20), (640, 230), (700, 268), (300, 440), (352, 474), (20, 620)], [150, 104, 100, 56, 50, 2])
    stripe_bolt("bolt-b", 760, 520, [(20, 500), (300, 210), (262, 186), (520, 90), (490, 66), (744, 14)], [110, 80, 76, 44, 40, 2])
    stripe_bolt("bolt-c", 420, 560, [(330, 10), (190, 250), (268, 262), (120, 420), (176, 432), (60, 552)], [130, 84, 80, 42, 38, 2])


def crest_ring():
    """턴테이블처럼 도는 바깥 고리. 눈금과 삼잎 문양을 새긴다."""
    size = 640
    c = Canvas(size, size)
    m = size / 2

    def at(radius, turns):
        return (m + math.cos(turns * math.tau) * radius, m + math.sin(turns * math.tau) * radius)

    c.plate(circle(m, m, 306), GUNMETAL, bevel=6, shadow=6, sheen=0.2)
    c.plate(circle(m, m, 288), VIOLET, bevel=4, shadow=3)
    c.window(circle(m, m, 270), bevel=3, top=(24, 14, 46), bottom=(8, 5, 16), gloss=0)
    for i in range(120):
        long = i % 10 == 0
        c.stroke([at(300, i / 120), at(291 if long else 295, i / 120)], (230, 210, 255) if long else (120, 110, 150), 2.2 if long else 1.0)
    for i in range(24):
        a = i / 24
        c.stroke([at(262, a), at(222, a + 1 / 48), at(262, a + 1 / 24)], (150, 104, 240), 1.3)
        c.stroke([at(222, a + 1 / 48), at(262, a + 1 / 48)], (110, 74, 190), 1.0)
        c.stroke([at(222, a - 1 / 48), at(222, a + 1 / 48)], (150, 104, 240), 1.3)
    c.neon([*circle(m, m, 214), at(214, 0)], width=2.2, glow=9)
    c.neon([*circle(m, m, 276), at(276, 0)], (255, 70, 190), width=1.4, glow=6)
    save(c.image(scale=1), "crest-ring")


def crest_core():
    """고리 안에서 거꾸로 도는 삼잎 별."""
    size = 420
    c = Canvas(size, size)
    m = size / 2

    def at(radius, turns):
        return (m + math.cos(turns * math.tau) * radius, m + math.sin(turns * math.tau) * radius)

    for i in range(6):
        a = i / 6
        blade = [at(24, a), at(110, a - 1 / 12), at(196, a), at(110, a + 1 / 12)]
        c.plate(blade, STEEL if i % 2 else VIOLET, bevel=7, relief=0.8, shadow=4, sheen=0.25)
        c.stroke([at(30, a), at(188, a)], (240, 226, 255), 1.6, 0.9)
        c.neon([at(110, a + 1 / 12), at(152, a + 1 / 12)], (90, 200, 255), width=2, glow=7)
    c.plate(circle(m, m, 46), GUNMETAL, bevel=6, shadow=4)
    c.window(circle(m, m, 34), bevel=3, top=(70, 30, 130), bottom=(14, 8, 30), gloss=0.2)
    c.neon([*circle(m, m, 40), at(40, 0)], width=1.8, glow=7)
    save(c.image(scale=1), "crest-core")


def crest_small():
    """곡 선택 머리글의 작은 문장."""
    c = Canvas(112, 112)
    c.plate(circle(56, 56, 50), GUNMETAL, bevel=4, shadow=4)
    c.window(circle(56, 56, 42), bevel=2, top=(46, 24, 90), bottom=(10, 6, 20), gloss=0)
    for i in range(6):
        def at(radius, turns):
            return (56 + math.cos(turns * math.tau) * radius, 56 + math.sin(turns * math.tau) * radius)

        a = i / 6
        c.plate([at(6, a), at(20, a - 1 / 12), at(38, a), at(20, a + 1 / 12)], STEEL if i % 2 else VIOLET, bevel=2.5, relief=0.8, shadow=1)
    c.neon([*circle(56, 56, 45), (101, 56)], width=1.5, glow=5)
    save(c.image(), "crest-small")


def petals():
    """바람에 날리는 꽃잎 한 장."""
    size = 48 * 4
    image = Image.new("L", (size, size), 0)
    ImageDraw.Draw(image).polygon(petal(size / 2, size / 2, size * 0.42, 0.5), fill=255)
    mask = np.asarray(image, np.float32) / 255
    ys, xs = np.mgrid[0:size, 0:size].astype(np.float32)
    shade = np.clip(1.1 - ys / size * 0.6 + 0.15 * np.sin(xs / 14), 0, 1)[..., None]
    rgba = np.concatenate([as_color((255, 150, 216)) * shade + 0.12, gaussian_filter(mask, 3)[..., None]], -1)
    save(to_image(rgba).resize((48, 48), Image.LANCZOS), "petal")


def flare():
    """큰 글자 뒤를 가로지르는 빛."""
    w, h = 1024, 160
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    x, y = (xs - w / 2) / (w / 2), (ys - h / 2) / (h / 2)
    rgb = np.exp(-((y / 0.035) ** 2))[..., None] * np.exp(-((x / 0.5) ** 2))[..., None] * 1.0
    rgb = rgb + (np.exp(-((y / 0.28) ** 2)) * np.exp(-((x / 0.36) ** 2)))[..., None] * as_color((90, 120, 255)) * 0.6
    fade = np.clip((1 - np.abs(x)) * 4, 0, 1) * np.clip((1 - np.abs(y)) * 3, 0, 1)
    save(additive(rgb * fade[..., None]), "flare")


# ---- 큰 글자 ----


def chrome_word(name, text, size, stops, line, slant=0.22, tracking=3, outline=3.2, glow=12):
    """기울인 크롬 글자. `stops`는 위에서 아래로 (자리, 색)이고 가운데 지평선에서 어두워진다."""
    font = heavy(size)
    pad = glow * 2.2 + outline
    _, cap_top, _, cap_bottom = font.getbbox("H")
    boxes = [font.getbbox(char) for char in text]
    widths = [font.getlength(" ") if char == " " else box[2] - box[0] for char, box in zip(text, boxes)]
    cap = (cap_bottom - cap_top) / K
    width = sum(widths) / K + tracking * (len(text) - 1) + cap * slant + pad * 2
    height = cap + pad * 2
    image = Image.new("L", (round(width * K), round(height * K)), 0)
    draw = ImageDraw.Draw(image)
    x = pad * K
    for char, box, w in zip(text, boxes, widths):
        draw.text((x - box[0], pad * K - cap_top), char, font=font, fill=255)
        x += w + tracking * K
    # 아래 변을 붙들고 위를 오른쪽으로 민다.
    image = image.transform(image.size, Image.AFFINE, (1, slant, -slant * (pad + cap) * K, 0, 1, 0), Image.BICUBIC)
    solid = np.asarray(image, np.float32) / 255
    outside = distance_transform_edt(solid < 0.5) / K
    inside = distance_transform_edt(solid >= 0.5) / K
    rows = np.clip((np.arange(solid.shape[0]) / K - pad) / cap, 0, 1)
    face = np.stack([np.interp(rows, [s for s, _ in stops], [c[i] / 255 for _, c in stops]) for i in range(3)], -1)[:, None].astype(np.float32)
    rim = np.clip((1.6 - inside) * K, 0, 1)[..., None]
    face = face * (1 - rim * 0.75) + rim * 0.75
    ring = np.clip((outline - outside) * K, 0, 1) * (1 - solid)
    halo = np.exp(-((outside / glow) ** 1.3)) * 0.75
    rgb = as_color(line) * (1 - ring[..., None]) + as_color(line) * 0.16 * ring[..., None]
    rgb = rgb * (1 - solid[..., None]) + face * solid[..., None]
    alpha = np.maximum(np.maximum(halo, ring), solid)
    n = K // 2
    h, w = solid.shape[0] // n * n, solid.shape[1] // n * n
    packed = np.concatenate([rgb * alpha[..., None], alpha[..., None]], -1)[:h, :w].reshape(h // n, n, w // n, n, 4).mean((1, 3))
    save(to_image(np.concatenate([packed[..., :3] / np.maximum(packed[..., 3:], 1e-4), packed[..., 3:]], -1)), name)


ICE = [(0, (236, 255, 255)), (0.46, (120, 226, 255)), (0.52, (20, 120, 220)), (1, (120, 250, 255))]
FIRE = [(0, (255, 236, 236)), (0.46, (255, 110, 120)), (0.52, (150, 6, 30)), (1, (255, 90, 100))]
SUN = [(0, (255, 255, 236)), (0.46, (255, 226, 110)), (0.52, (240, 110, 20)), (1, (255, 236, 130))]
SILVER = [(0, (255, 255, 255)), (0.46, (208, 204, 226)), (0.52, (120, 104, 160)), (1, (236, 226, 255))]


def words():
    chrome_word("word-select", "MUSIC SELECT", 34, SILVER, NEON, glow=7, outline=2)
    chrome_word("word-result", "STAGE RESULT", 34, SILVER, NEON, glow=7, outline=2)
    chrome_word("word-start", "GAME START", 40, SILVER, NEON, glow=8, outline=2.4)
    chrome_word("word-clear", "CLEAR", 150, ICE, (40, 130, 255), tracking=8, outline=6, glow=16)
    chrome_word("word-failed", "FAILED", 140, FIRE, (255, 20, 60), tracking=8, outline=6, glow=16)
    chrome_word("word-full-combo", "FULL COMBO", 116, SUN, (255, 120, 30), tracking=6, outline=6, glow=16)


LED_CELL = 6


def led_ranks():
    """DJ LEVEL을 전광판 칸으로 그린다. 세로로 AAA~F 순서다(`result.rank` 값과 같다)."""
    w, h = 456, 156
    font = heavy(150)
    colors = [((255, 250, 200), (255, 190, 40)), ((210, 255, 255), (50, 210, 250)), ((220, 255, 220), (70, 230, 130))] + [((236, 226, 255), (150, 120, 230))] * 5
    sheet = Image.new("RGBA", (w * 2, h * 2 * 8))
    for index, text in enumerate(("AAA", "AA", "A", "B", "C", "D", "E", "F")):
        image = Image.new("L", (w * K, h * K), 0)
        left, top, right, bottom = font.getbbox(text)
        ImageDraw.Draw(image).text(((w * K - right + left) / 2 - left, (h * K - bottom + top) / 2 - top), text, font=font, fill=255)
        cells = np.asarray(image.resize((w // LED_CELL, h // LED_CELL), Image.BOX), np.float32) / 255
        lit = (cells > 0.5).repeat(LED_CELL * 2, 0).repeat(LED_CELL * 2, 1).astype(np.float32)
        ys, xs = np.mgrid[0 : h * 2, 0 : w * 2].astype(np.float32)
        gap = ((xs % (LED_CELL * 2)) < 2) | ((ys % (LED_CELL * 2)) < 2)
        light, dark = (as_color(c) for c in colors[index])
        face = light + (dark - light) * (ys / (h * 2))[..., None]
        glow = gaussian_filter(lit, 9) * 0.8
        lamp = lit * np.where(gap, 0.28, 1.0)
        rgb = face * lamp[..., None] + dark * (1 - lamp[..., None])
        alpha = np.maximum(lit * np.where(gap, 0.65, 1.0), glow * 0.7)
        sheet.paste(to_image(np.concatenate([rgb, alpha[..., None]], -1)), (0, index * h * 2))
    save(sheet, "led-rank")


def level_digits():
    """난이도 칩과 문장에 쓰는 기울인 큰 숫자."""
    w, h = 62, 76
    font = heavy(76)
    strip = Canvas(w * 10, h)
    for index in range(10):
        strip.text(str(index), (index + 0.5) * w, h / 2, font, top=(255, 255, 255), bottom=(214, 214, 236))
    save(strip.image(light=0), "digits-level")


# ---- 곡 선택 ----


def select_head():
    c = Canvas(1920, 130)
    c.plate([(-20, -20), (1940, -20), (1940, 108), (1906, 122), (1200, 122), (1168, 90), (1140, 76), (860, 76), (838, 58), (560, 58), (540, 76), (-20, 76)], GUNMETAL, bevel=4, sheen=0.18)
    c.neon([(-20, 84), (546, 84), (566, 66), (832, 66), (854, 84), (1136, 84), (1162, 98), (1196, 130)], width=2.2, glow=9)
    c.plate([(566, -20), (832, -20), (818, 40), (800, 52), (598, 52), (580, 40)], VIOLET, bevel=4)
    c.window([(588, -20), (810, -20), (800, 34), (792, 42), (606, 42), (598, 34)], bevel=2.5)
    c.text("SINGLE PLAY  7 KEYS", 699, 20, small(17))
    c.window(cut(866, 10, 274, 48, 8))
    c.text("GREEN No.", 882, 34, small(15), align="left", top=(120, 255, 170), bottom=(80, 220, 130))
    c.window(cut(1214, 18, 680, 90, 12))
    c.text("CATEGORY", 1234, 38, wide(9.5), align="left", weight=0.25, top=(206, 176, 255), bottom=(150, 110, 230))
    c.vents(1160, 14, 34, 46, 5, slant=6)
    for x in (18, 530):
        c.bolt(x, 14, 2.8)
    save(c.image(), "select-head")


def select_foot():
    c = Canvas(1920, 84, (0, 996))
    c.plate([(-20, 1026), (1150, 1026), (1176, 1006), (1940, 1006), (1940, 1100), (-20, 1100)], GUNMETAL, bevel=4, sheen=0.18)
    c.neon([(-20, 1017), (1146, 1017), (1172, 998), (1940, 998)], width=2, glow=8)
    x = 40
    for keys, label in (("ENTER", "DECIDE"), ("ESC", "BACK"), ("UP / DOWN", "MUSIC"), ("LEFT / RIGHT", "DIFFICULTY"), ("START", "OPTION"), ("START + SELECT", "SETTING")):
        width = 26 + len(keys) * 10
        c.plate(cut(x, 1036, width, 30, 5), STEEL, bevel=3, relief=0.6, shadow=3)
        c.text(keys, x + width / 2, 1051, small(15), top=(20, 18, 28), bottom=(20, 18, 28))
        c.text(label, x + width + 12, 1051, small(16), align="left", top=(230, 226, 244), bottom=(230, 226, 244))
        x += width + 34 + len(label) * 11
    c.vents(1730, 1032, 160, 26, 14, slant=10)
    save(c.image(), "select-foot")


def select_rail():
    """곡 목록 양옆. 오른쪽은 목록에서 고른 자리를 보여 주는 홈이다."""
    c = Canvas(40, 900, (1880, 114))
    c.plate([(1886, 100), (1940, 100), (1940, 1040), (1886, 1040)], GUNMETAL, bevel=3)
    c.window(cut(1892, 130, 16, 860, 6), bevel=2)
    c.neon([(1914, 140), (1914, 980)], width=1.4, glow=5)
    save(c.image(), "select-rail")


def select_labels():
    label_sheet("select-label", (120, 22), [(name, None, "center") for name in ("LEVEL", "BPM", "CHARTS")])


def rail_knob():
    c = Canvas(40, 76)
    c.plate(cut(9, 8, 22, 60, 5), STEEL, bevel=4, shadow=3)
    c.window(cut(14, 24, 12, 28, 3), bevel=1.5, top=(40, 150, 190), bottom=(16, 60, 110), gloss=0.2)
    c.neon([(20, 28), (20, 48)], (70, 236, 255), width=2.4, glow=6)
    save(c.image(), "rail-knob")


def title_plate():
    """장르, 제목, 아티스트, BPM 자리. 그림이 비치도록 유리만 둔다."""
    c = Canvas(800, 236, (36, 104))
    c.neon([(60, 118), (260, 118)], width=2, glow=8)
    c.neon([(816, 324), (610, 324)], width=2, glow=8)
    image = c.image()
    w, h = image.size
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    u, v = xs / w, ys / h
    alpha = np.clip(u * 8, 0, 1) * np.clip((1 - u) * 5, 0, 1) * np.clip(v * 9, 0, 1) * np.clip((1 - v) * 9, 0, 1) * 0.82
    glass = to_image(np.concatenate([np.broadcast_to(as_color((10, 6, 24)), (h, w, 3)), alpha[..., None]], -1))
    glow = c.light_image(scale=2)
    save(Image.alpha_composite(glass, glow), "select-title")


CHIP_W, CHIP_H = 156, 168


def chip_shape(dx=0.0, dy=0.0):
    points = [(46, 14), (128, 14), (142, 30), (118, 142), (102, 154), (20, 154), (12, 138), (34, 26)]
    return [(x + dx, y + dy) for x, y in points]


def difficulty_chips():
    """난이도 칩 다섯. 윗줄은 꺼진 칩, 아랫줄은 켜진 칩이다."""
    c = Canvas(CHIP_W * 5, CHIP_H * 2)
    for index, (label, color) in enumerate(DIFFICULTIES):
        for lit in (False, True):
            dx, dy = index * CHIP_W, CHIP_H * lit
            side = tuple(int(v * (0.42 if lit else 0.16)) for v in color)
            c.plate(chip_shape(dx + 7, dy + 7), (side, tuple(v // 2 for v in side)), bevel=2, shadow=4)
            c.plate(chip_shape(dx, dy), (tuple(min(255, int(v * 0.75) + 60) for v in color), tuple(v // 2 for v in color)) if lit else DARK, bevel=5, relief=0.7, shadow=2, sheen=0.12)
            inner = [(dx + 78 + (x - 78) * 0.80, dy + 82 + (y - 84) * 0.80) for x, y in chip_shape()]
            c.window(inner, bevel=3, top=tuple(v // 3 for v in color) if lit else (22, 22, 28), bottom=tuple(v // 9 for v in color) if lit else (8, 8, 11), gloss=0.08)
            outline = [*chip_shape(dx, dy), chip_shape(dx, dy)[0]]
            c.neon(outline, color, width=2.0 if lit else 0.8, glow=9 if lit else 2, power=1.0 if lit else 0.35)
            text_color = (255, 255, 255) if lit else tuple(int(v * 0.55) for v in color)
            c.text(label, dx + 70, dy + 122, small(14), top=text_color, bottom=text_color)
    save(c.image(), "chips")


def panel(c, x, y, w, h, title, material=GUNMETAL, title_width=170):
    """이름표가 왼쪽 위에 걸린 계기판."""
    c.plate([(x + 16, y + 12), (x + w - 18, y + 12), (x + w, y + 30), (x + w, y + h - 18), (x + w - 18, y + h), (x + 18, y + h), (x, y + h - 18), (x, y + 28)], material, bevel=5, sheen=0.14)
    c.window(cut(x + 11, y + 32, w - 22, h - 44, 10), top=(24, 18, 38))
    c.plate([(x + 14, y), (x + title_width, y), (x + title_width + 14, y + 14), (x + title_width - 2, y + 28), (x + 14, y + 28), (x + 2, y + 14)], VIOLET, bevel=3.5)
    c.text(title, x + 26, y + 14, wide(10.5), align="left", weight=0.3)
    c.neon([(x + title_width + 26, y + 22), (x + w - 30, y + 22)], width=1.5, glow=6)
    c.bolt(x + w - 16, y + 24, 2.6)


def row_label(c, text, x, y, color=(206, 200, 226), size=16):
    c.text(text, x, y, small(size), align="left", top=color, bottom=color)


def select_jacket():
    c = Canvas(316, 252, (848, 102))
    c.plate([(870, 112), (1138, 112), (1154, 128), (1154, 326), (1138, 342), (870, 342), (854, 326), (854, 128)], GUNMETAL, bevel=6, sheen=0.16)
    c.window(cut(866, 124, 276, 207, 4), bevel=3, gloss=0)
    c.neon([(858, 200), (858, 124), (874, 108), (960, 108)], width=2, glow=8)
    c.neon([(1150, 250), (1150, 330), (1134, 346), (1050, 346)], width=2, glow=8)
    save(c.image(), "select-jacket")


def select_notes():
    c = Canvas(316, 300, (848, 352))
    panel(c, 854, 360, 300, 280, "CHART DATA", title_width=160)
    for index, label in enumerate(("NOTES", "SCRATCH", "CHARGE", "TIME")):
        row_label(c, label, 878, 412 + index * 27)
        if index:
            c.stroke([(874, 398 + index * 27), (1134, 398 + index * 27)], (70, 52, 120), 0.8, 0.8)
    c.text(":", 1088, 412 + 3 * 27, small(18))
    save(c.image(), "select-notes")


GRAPH_X, GRAPH_W = 74, 480


def select_record():
    c = Canvas(808, 432, (36, 566))
    panel(c, 42, 572, 796, 418, "MY RECORD", title_width=170)
    c.window(cut(66, 616, 310, 124, 8), bevel=3, top=(12, 26, 22), bottom=(4, 10, 9))
    c.text("DJ LEVEL", 78, 630, small(13), align="left", top=(110, 220, 180), bottom=(110, 220, 180))
    for index, label in enumerate(("EX SCORE", "MISS COUNT", "MAX COMBO")):
        c.window(cut(392, 616 + index * 43, 206, 38, 6), bevel=2.5)
        row_label(c, label, 402, 635 + index * 43, size=13)
    c.plate(cut(66, 752, 532, 40, 8), STEEL, bevel=3, relief=0.6, shadow=3)
    c.window(cut(72, 757, 520, 30, 6), bevel=2)
    row_label(c, "CLEAR TYPE", 86, 772, size=14)
    c.window(cut(66, 806, 532, 90, 8), bevel=3)
    for ninths, label in enumerate(("F", "E", "D", "C", "B", "A", "AA", "AAA")):
        start = (0, 2, 3, 4, 5, 6, 7, 8)[ninths]
        x = GRAPH_X + GRAPH_W * start / 9 + 12
        c.stroke([(x, 842), (x, 880)], (120, 96, 210), 1.2, 0.9)
        c.text(label, x + 5, 826, wide(9), align="left", weight=0.3, top=(206, 190, 255), bottom=(140, 116, 236))
    c.window(cut(82, 846, 490, 28, 4), bevel=2, top=(18, 14, 28))
    c.text("NEXT DJ LEVEL", 78, 920, small(14), align="left", top=GREY_TEXT, bottom=GREY_TEXT)
    c.text("SCORE RATE", 340, 920, small(14), align="left", top=GREY_TEXT, bottom=GREY_TEXT)
    c.text("%", 586, 920, small(16))
    c.vents(80, 946, 500, 14, 40, slant=8)
    judge_rows(c, 622, 622, 34, 192)
    c.stroke([(616, 838), (814, 838)], NEON, 1.0, 0.8)
    row_label(c, "PLAY", 622, 862)
    row_label(c, "CLEAR", 622, 896)
    c.kumiko([(614, 920), (816, 920), (816, 972), (614, 972)], side=15, seed=3, strength=0.8)
    save(c.image(), "select-record")
    save(c.light_image(), "light-record")


JUDGE_ROWS = [("PGREAT", (170, 240, 255)), ("GREAT", (255, 208, 80)), ("GOOD", (110, 235, 140)), ("BAD", (190, 140, 255)), ("POOR", (255, 96, 112))]


def judge_rows(c, x, y, pitch, width):
    for index, (label, color) in enumerate(JUDGE_ROWS):
        row_label(c, label, x, y + 12 + index * pitch, color, 17)
        c.stroke([(x - 6, y + 28 + index * pitch), (x + width, y + 28 + index * pitch)], (70, 52, 120), 0.8, 0.8)


def select_option():
    c = Canvas(316, 344, (848, 654))
    panel(c, 854, 660, 300, 330, "PLAY OPTION", title_width=170)
    for index, label in enumerate(("ARRANGE", "TARGET", "JUDGE TIMING", "BGA")):
        y = 702 + index * 70
        row_label(c, label, 878, y + 8, (206, 176, 255), 14)
        c.window(cut(874, y + 20, 260, 36, 7), bevel=2.5, top=(38, 30, 58))
    c.text("ms", 1118, 702 + 2 * 70 + 38, small(15), align="right")
    save(c.image(), "select-option")


def bars_for_list():
    """곡 바와 폴더 바, 고른 바를 두르는 틀."""
    c = Canvas(700, 52)
    c.plate(cut(3, 3, 692, 46, (4, 14, 4, 14)), DARK, bevel=3, relief=0.7, shadow=2, sheen=0.22)
    c.window(cut(20, 7, 668, 38, (2, 10, 2, 8)), bevel=2, top=(34, 28, 52), bottom=(12, 10, 20), gloss=0.08)
    c.window(cut(7, 7, 11, 38, 2), bevel=1.5, gloss=0)
    save(c.image(), "bar-song")

    c = Canvas(700, 52)
    c.plate(cut(3, 3, 692, 46, (4, 14, 4, 14)), VIOLET, bevel=3.5, relief=0.8, shadow=2, sheen=0.2)
    c.kumiko(cut(420, 7, 268, 38, (0, 10, 2, 0)), side=15, seed=6, strength=0.7)
    c.window(cut(10, 7, 420, 38, (2, 0, 24, 6)), bevel=2, top=(58, 34, 104), bottom=(18, 10, 38), gloss=0.10)
    c.fill([(10, 7), (16, 7), (16, 45), (10, 45)], GOLD[0], bottom=GOLD[1])
    save(c.image(), "bar-folder")

    c = Canvas(800, 124, (-20, -20))
    edge = cut(16, 14, 716, 56, (6, 16, 6, 16))
    c.neon([*edge, edge[0]], (70, 236, 255), width=3.2, glow=9)
    c.neon([(4, 42), (13, 34), (13, 50), (4, 42)], (70, 236, 255), width=2.4, glow=5)
    save(c.light_image(scale=2), "bar-cursor")


LAMP_COLORS = [[(170, 20, 30), (60, 6, 12)], [(110, 226, 255), (30, 140, 255)], [(255, 90, 130), (255, 220, 90), (110, 255, 170), (110, 170, 255)]]


def lamps():
    """클리어 램프. 한 줄에 네 칸이고 FAILED, CLEAR, FULL COMBO 순서로 쌓는다. 칸을 돌려 깜빡인다."""
    w, h = 11 * 4, 38 * 4
    sheet = np.zeros((h * 3, w * 4, 4), np.float32)
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    tube = 0.45 + 0.55 * np.cos((xs / w - 0.42) * 2.6)
    for row, colors in enumerate(LAMP_COLORS):
        for col in range(4):
            color = as_color(colors[col % len(colors)])
            cell = color * tube[..., None] + 0.45 * np.exp(-(((xs / w - 0.35) / 0.14) ** 2))[..., None]
            sheet[row * h : (row + 1) * h, col * w : (col + 1) * w] = np.concatenate([cell, np.ones((h, w, 1), np.float32)], -1)
    save(to_image(sheet).resize((w * 2, h * 3 // 2), Image.LANCZOS), "lamps")
    # 폴더 바의 램프 분포: NO PLAY, FAILED, CLEAR, FULL COMBO
    cells = np.zeros((8, 32, 4), np.float32)
    for index, color in enumerate(((44, 40, 60), (170, 24, 40), (60, 190, 255), (255, 214, 80))):
        cells[:, index * 8 : index * 8 + 8] = [*as_color(color), 1]
    save(to_image(cells), "lamp-graph")


def tags():
    """곡 바 오른쪽 끝의 작은 표식: CN, 지뢰, #RANDOM."""
    c = Canvas(52 * 3, 22)
    for index, (text, color) in enumerate((("CN", MINT), ("MINE", RED), ("RND", AMBER))):
        dark = tuple(v // 3 for v in color)
        c.plate(cut(index * 52 + 2, 2, 48, 18, 4), (dark, tuple(v // 2 for v in dark)), bevel=2, shadow=0, sheen=0)
        c.text(text, index * 52 + 26, 11, small(13), top=color, bottom=color)
    save(c.image(light=0), "tags")


TARGETS = ["A-", "A", "A+", "AA-", "AA", "AA+", "AAA-", "AAA", "AAA+", "MAX", "NEXT"]
ARRANGES = ["OFF", "RANDOM", "R-RANDOM", "S-RANDOM", "MIRROR"]


def option_overlays():
    """START와 START+SELECT를 누르는 동안 왼쪽 아래를 덮는 옵션 판."""
    c = Canvas(1124, 432, (36, 566))
    panel(c, 42, 572, 1112, 418, "PLAY OPTION", VIOLET, 190)
    row_label(c, "ARRANGE", 76, 640, (206, 176, 255), 20)
    for index, name in enumerate(ARRANGES):
        c.plate(cut(76 + index * 212, 660, 200, 64, 12), DARK, bevel=4, relief=0.7)
        c.window(cut(83 + index * 212, 667, 186, 50, 9), bevel=2.5)
        c.text(name, 176 + index * 212, 692, wide(13), weight=0.35, top=(130, 126, 150), bottom=(96, 92, 116))
    row_label(c, "TARGET", 76, 764, (206, 176, 255), 20)
    for index, name in enumerate(TARGETS):
        c.plate(cut(76 + index * 96, 784, 88, 54, 10), DARK, bevel=4, relief=0.7)
        c.window(cut(82 + index * 96, 790, 76, 42, 8), bevel=2.5)
        c.text(name, 120 + index * 96, 811, wide(11), weight=0.3, top=(130, 126, 150), bottom=(96, 92, 116))
    key_guide(c, 76, 880, (("KEY 1 / 2", "ARRANGE"), ("SCRATCH", "TARGET")))
    save(c.image(), "overlay-start")

    c = Canvas(1124, 432, (36, 566))
    panel(c, 42, 572, 1112, 418, "SETTING", VIOLET, 150)
    row_label(c, "BGA", 76, 640, (206, 176, 255), 20)
    for index, name in enumerate(("ON", "OFF")):
        c.plate(cut(76 + index * 212, 660, 200, 64, 12), DARK, bevel=4, relief=0.7)
        c.window(cut(83 + index * 212, 667, 186, 50, 9), bevel=2.5)
        c.text(name, 176 + index * 212, 692, wide(13), weight=0.35, top=(130, 126, 150), bottom=(96, 92, 116))
    row_label(c, "JUDGE TIMING", 76, 764, (206, 176, 255), 20)
    c.window(cut(76, 784, 412, 60, 10))
    c.text("ms", 470, 814, small(20), align="right")
    key_guide(c, 76, 880, (("KEY 1", "BGA"), ("KEY 3", "TIMING -1"), ("KEY 5", "TIMING +1")))
    save(c.image(), "overlay-setting")

    for name, (w, h) in (("select-lit", (200, 64)), ("target-lit", (88, 54))):
        # 후광이 그림 가장자리에서 네모로 잘리지 않을 만큼 여백을 둔다.
        margin = 30
        c = Canvas(w + margin * 2, h + margin * 2)
        edge = cut(margin, margin, w, h, 11)
        c.neon([*edge, edge[0]], (70, 236, 255), width=3, glow=7)
        c.fill(cut(margin + 6, margin + 6, w - 12, h - 12, 8), (40, 190, 230), 0.22)
        c.light[...] += (c.rgb * 1.0)
        save(c.light_image(scale=2), name)


def key_guide(c, x, y, entries):
    for keys, label in entries:
        width = 34 + len(keys) * 12
        c.plate(cut(x, y, width, 38, 6), STEEL, bevel=3, relief=0.6, shadow=3)
        c.text(keys, x + width / 2, y + 19, small(18), top=(20, 18, 28), bottom=(20, 18, 28))
        c.text(label, x + width + 14, y + 19, small(19), align="left")
        x += width + 50 + len(label) * 13


def option_names():
    label_sheet("target-name", (156, 28), [(name, None, "center") for name in TARGETS])
    label_sheet("bga-name", (156, 28), [("ON", None, "center"), ("OFF", None, "center")])


CLEAR_TYPES = [("NO PLAY", (120, 120, 136), (80, 80, 96)), ("FAILED", (255, 110, 120), (190, 20, 40)), ("CLEAR", (190, 244, 255), (50, 160, 255)), ("FULL COMBO", (255, 250, 190), (255, 170, 30))]


def clear_types():
    c = Canvas(200, 30 * 4)
    for index, (text, top, bottom) in enumerate(CLEAR_TYPES):
        c.text(text, 100, index * 30 + 15, wide(14), top=top, bottom=bottom, weight=0.6)
    save(c.image(light=0), "clear-type")


# ---- 결정 ----


def emblem():
    """레벨을 담는 문장. 희게 만들고 스킨이 난이도 색을 곱한다."""
    size = 340
    c = Canvas(size, size)
    m = size / 2
    white = ((255, 255, 255), (96, 96, 112))
    for i in range(8):
        a = i * math.pi / 4 + math.pi / 8
        c.plate(circle(m + math.cos(a) * 92, m + math.sin(a) * 92, 50, 40), white, bevel=9, relief=0.9, shadow=3, sheen=0.2)
    for i in range(8):
        a = i * math.pi / 4 + math.pi / 8
        c.stroke([(m + math.cos(a) * 100, m + math.sin(a) * 100), (m + math.cos(a) * 134, m + math.sin(a) * 134)], (40, 40, 50), 2.0, 0.7)
    c.plate(circle(m, m, 112), white, bevel=6, relief=0.8, shadow=5, sheen=0.2)
    c.stroke([*circle(m, m, 103), (m + 103, m)], (40, 40, 50), 1.6, 0.8)
    c.plate(cut(m - 92, m - 84, 184, 168, 34), ((70, 70, 78), (30, 30, 36)), bevel=5, shadow=5)
    c.window(cut(m - 82, m - 74, 164, 148, 28), bevel=4, top=(60, 60, 68), bottom=(16, 16, 20), gloss=0.1)
    for sx in (-1, 1):
        for sy in (-1, 1):
            c.bolt(m + sx * 92, m + sy * 92, 5)
    c.neon([*circle(m, m, 146), (m + 146, m)], (255, 255, 255), width=1.5, glow=9)
    save(c.image(), "emblem")


def difficulty_plates():
    c = Canvas(360, 62 * 5)
    for index, (label, color) in enumerate(DIFFICULTIES):
        y = index * 62
        c.plate([(34, y + 8), (344, y + 8), (326, y + 54), (16, y + 54)], (tuple(min(255, v + 40) for v in color), tuple(v // 2 for v in color)), bevel=4, relief=0.6, shadow=2)
        c.window([(44, y + 14), (332, y + 14), (318, y + 48), (30, y + 48)], bevel=2.5, top=tuple(v // 4 for v in color), bottom=tuple(v // 10 for v in color))
        c.text(label, 180, y + 31, wide(18), weight=0.8, glow=color)
    save(c.image(), "difficulty-plate")


def decide_jacket():
    """스테이지파일을 거는 큰 틀. 그림 창은 (40, 40) 600x450이다."""
    c = Canvas(680, 540)
    c.plate([(40, 14), (640, 14), (666, 40), (666, 486), (636, 516), (430, 516), (410, 526), (44, 526), (14, 496), (14, 40)], GUNMETAL, bevel=8, shadow=10, sheen=0.18)
    c.plate(cut(28, 28, 624, 474, 10), VIOLET, bevel=5, shadow=3)
    c.window(cut(38, 38, 604, 454, 4), bevel=4, gloss=0)
    c.neon([(20, 200), (20, 44), (46, 18), (220, 18)], width=2.4, glow=9)
    c.neon([(660, 330), (660, 482), (634, 510), (470, 510)], width=2.4, glow=9)
    c.vents(60, 508, 220, 10, 24, slant=5)
    for x, y in ((24, 24), (656, 24), (24, 516), (656, 498)):
        c.bolt(x + (6 if x < 100 else -6), y + (6 if y < 100 else -8), 3.4)
    save(c.image(), "decide-jacket")


# ---- 결과 ----


def result_monitor():
    """게이지 기록과 DJ LEVEL이 나오는 화면."""
    c = Canvas(560, 324, (1352, 52))
    c.plate([(1378, 60), (1882, 60), (1902, 80), (1902, 350), (1882, 370), (1378, 370), (1360, 352), (1360, 78)], GUNMETAL, bevel=7, sheen=0.18)
    c.window(cut(1376, 76, 494, 252, 6), bevel=5, top=(10, 12, 10), bottom=(3, 4, 3), gloss=0)
    c.window(cut(1376, 334, 236, 28, 6), bevel=2)
    row_label(c, "GROOVE GAUGE", 1386, 348, size=14)
    c.text("%", 1602, 348, small(15), align="right")
    c.window(cut(1622, 334, 248, 28, 6), bevel=2)
    row_label(c, "ARRANGE", 1632, 348, size=14)
    c.neon([(1886, 120), (1886, 330)], width=2, glow=7)
    c.neon([(1366, 110), (1366, 80), (1382, 65), (1470, 65)], width=2, glow=7)
    save(c.image(), "result-monitor")


TABLE_ROWS = ["CLEAR TYPE", "DJ LEVEL", "EX SCORE", "MISS COUNT", "TARGET"]


def result_table():
    c = Canvas(560, 372, (1352, 376))
    c.plate(cut(1564, 382, 156, 24, (8, 0, 0, 0)), ((150, 236, 90), (40, 130, 20)), bevel=3, shadow=2)
    c.text("MY BEST", 1642, 394, small(14), top=(10, 30, 6), bottom=(10, 30, 6))
    c.plate(cut(1724, 382, 160, 24, (0, 8, 0, 0)), ((110, 206, 255), (16, 96, 210)), bevel=3, shadow=2)
    c.text("THIS PLAY", 1804, 394, small(14), top=(4, 16, 40), bottom=(4, 16, 40))
    for index, label in enumerate(TABLE_ROWS):
        y = 410 + index * 66
        c.plate([(1384, y), (1886, y), (1904, y + 18), (1904, y + 40), (1886, y + 58), (1384, y + 58), (1362, y + 36), (1362, y + 22)], GUNMETAL, bevel=5, sheen=0.16)
        c.window([(1390, y + 7), (1880, y + 7), (1895, y + 22), (1895, y + 36), (1880, y + 51), (1390, y + 51), (1373, y + 34), (1373, y + 24)], bevel=3, top=(38, 30, 58) if index != 4 else (60, 40, 16))
        # TARGET 행은 이름표 아래에 타깃 이름이 들어간다.
        row_label(c, label, 1392, y + (21 if label == "TARGET" else 29), size=16)
        c.stroke([(1720, y + 12), (1720, y + 46)], (120, 90, 200), 1.0, 0.7)
    save(c.image(), "result-table")


def result_judge():
    c = Canvas(560, 300, (1352, 746))
    c.plate([(1384, 752), (1886, 752), (1904, 770), (1904, 1012), (1886, 1030), (1384, 1030), (1364, 1010), (1364, 772)], GUNMETAL, bevel=5, sheen=0.16)
    c.window(cut(1376, 764, 230, 200, 10), top=(24, 18, 38))
    c.window(cut(1614, 764, 280, 200, 10), top=(24, 18, 38))
    judge_rows(c, 1630, 772, 37, 256)
    c.window(cut(1376, 972, 250, 48, 8), bevel=3)
    c.text("FAST", 1390, 996, small(15), align="left", top=CYAN, bottom=CYAN)
    c.text("SLOW", 1508, 996, small(15), align="left", top=AMBER, bottom=AMBER)
    c.plate(cut(1636, 972, 258, 48, 8), ((150, 30, 20), (70, 8, 6)), bevel=3)
    c.hatch(cut(1766, 978, 120, 36, 5), (220, 70, 40), (110, 18, 10), 12)
    c.text("COMBO BREAK", 1650, 996, small(16), align="left")
    save(c.image(), "result-judge")


def pie():
    """원그래프의 오른쪽 반. 희게 만들고 스킨이 판정 색을 곱해 돌린다. 유리 덮개는 따로 얹는다."""
    size = 400
    ys, xs = np.mgrid[0:size, 0:size].astype(np.float32)
    x, y = (xs + 0.5 - size / 2) / (size / 2), (ys + 0.5 - size / 2) / (size / 2)
    r = np.hypot(x, y)
    # 두 반쪽이 만나는 줄에 틈이 보이지 않게 1px 넘겨 칠한다.
    half = np.clip((0.96 - r) * size / 2, 0, 1) * np.clip(x * size / 2 + 1.5, 0, 1)
    save(to_image(np.concatenate([np.ones((size, size, 3), np.float32), half[..., None]], -1)), "pie-half")
    c = Canvas(200, 200)
    c.neon([*circle(100, 100, 92), (192, 100)], (150, 130, 255), width=2.0, glow=2.4)
    glow = c.light_image(scale=2)
    shine = np.exp(-(((y + 0.55) / 0.34) ** 2)) * np.clip((0.9 - r) * 8, 0, 1) * 0.42
    shade = np.clip((r - 0.62) / 0.36, 0, 1) ** 2 * (r < 0.98) * 0.55
    alpha = np.clip(shine + shade, 0, 1)
    rgb = np.broadcast_to((shine / np.maximum(alpha, 1e-3))[..., None], (size, size, 3))
    save(Image.alpha_composite(to_image(np.concatenate([rgb, alpha[..., None]], -1)), glow), "pie-glass")


def result_song():
    """왼쪽 위: 스테이지파일, 난이도, 곡 정보."""
    c = Canvas(560, 324, (8, 52))
    c.plate([(38, 60), (542, 60), (560, 78), (560, 352), (542, 370), (38, 370), (18, 350), (18, 80)], GUNMETAL, bevel=7, sheen=0.18)
    c.window(cut(34, 76, 360, 270, 5), bevel=4, gloss=0)
    c.window(cut(406, 76, 138, 120, 8), bevel=3)
    c.text("LEVEL", 475, 92, wide(9.5), weight=0.3, top=(206, 176, 255), bottom=(150, 110, 230))
    for index, label in enumerate(("NOTES", "MAX COMBO")):
        c.window(cut(406, 210 + index * 70, 138, 62, 6), bevel=2.5)
        row_label(c, label, 416, 224 + index * 70, (206, 176, 255), 13)
    c.neon([(24, 110), (24, 82), (42, 65), (130, 65)], width=2, glow=7)
    c.vents(60, 354, 300, 8, 30, slant=4)
    save(c.image(), "result-song")


def result_timeline():
    c = Canvas(560, 340, (8, 380))
    panel(c, 18, 384, 542, 326, "TIMELINE", title_width=150)
    c.text("JUDGE", 44, 432, small(14), align="left", top=(206, 176, 255), bottom=(206, 176, 255))
    c.text("FAST / SLOW", 44, 572, small(14), align="left", top=(206, 176, 255), bottom=(206, 176, 255))
    c.window(cut(40, 442, 498, 114, 4), bevel=2, gloss=0)
    c.window(cut(40, 582, 498, 104, 4), bevel=2, gloss=0)
    save(c.image(), "result-timeline")


def result_timing():
    c = Canvas(560, 330, (8, 716))
    panel(c, 18, 720, 542, 310, "TIMING", title_width=130)
    c.text("FAST", 330, 772, small(17), align="right", top=CYAN, bottom=CYAN)
    c.text("SLOW", 500, 772, small(17), align="right", top=AMBER, bottom=AMBER)
    for index, (label, color) in enumerate(JUDGE_ROWS):
        y = 800 + index * 32
        row_label(c, label, 46, y, color, 18)
        c.stroke([(38, y + 16), (536, y + 16)], (70, 52, 120), 0.8, 0.8)
    for x, label in ((46, "AVERAGE"), (300, "DEVIATION")):
        c.window(cut(x - 6, 962, 246, 44, 7), bevel=2.5, top=(38, 30, 58))
        row_label(c, label, x + 6, 984, size=15)
        c.text("ms", x + 228, 984, small(15), align="right")
    save(c.image(), "result-timing")


def result_title():
    c = Canvas(760, 150, (580, 920))
    c.plate([(630, 934), (1290, 934), (1318, 962), (1300, 1040), (1270, 1056), (650, 1056), (620, 1040), (602, 962)], GUNMETAL, bevel=6, sheen=0.18)
    c.window([(642, 946), (1278, 946), (1302, 968), (1288, 1032), (1264, 1044), (656, 1044), (632, 1032), (618, 968)], top=(44, 30, 74), bottom=(6, 5, 12))
    c.neon([(596, 1000), (590, 960), (624, 926), (760, 926)], width=2.2, glow=9)
    c.neon(mirrored([(596, 1000), (590, 960), (624, 926), (760, 926)], 960), width=2.2, glow=9)
    save(c.image(), "result-title")


def result_badges():
    c = Canvas(96, 30)
    c.plate([(10, 3), (92, 3), (84, 27), (2, 27)], ((255, 130, 210), (200, 10, 110)), bevel=3, relief=0.6, shadow=0)
    c.text("UPDATE", 47, 15, small(17), top=(255, 255, 255), bottom=(255, 232, 246))
    save(c.image(), "badge-update")
    digit_strip("digits-wide", "0123456789", 24, 22, wide(22), 0.7)


PIECES = [
    back_select, back_decide, back_clear, back_failed, bolts, crest_ring, crest_core, crest_small, petals, flare, words, led_ranks, level_digits,
    select_head, select_foot, select_rail, rail_knob, select_labels, title_plate, difficulty_chips, select_jacket, select_notes, select_record, select_option, bars_for_list, lamps, tags,
    option_overlays, option_names, clear_types, emblem, difficulty_plates, decide_jacket, result_monitor, result_table, result_judge, pie, result_song,
    result_timeline, result_timing, result_title, result_badges,
]

if __name__ == "__main__":
    main(PIECES, __doc__)
