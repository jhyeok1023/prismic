"""깎은 금속 판, 유리 창, 네온을 그리는 도구.

다각형 가장자리까지 거리를 재서 모따기 면의 높이와 법선을 만들고, 왼쪽 위에서 오는 빛으로 칠한다.
좌표는 모두 스킨 px(FHD)다.
"""

import math
import random

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt, gaussian_filter

# 스킨 1px을 안에서는 4px로 그리고, 저장할 때 줄여서 가장자리를 다듬는다.
K = 4
LIGHT = np.array([-0.42, -0.91], dtype=np.float32)

STEEL = ((150, 151, 160), (84, 85, 94))
GUNMETAL = ((66, 67, 76), (38, 39, 46))
DARK = ((38, 39, 46), (20, 20, 25))
VIOLET = ((92, 66, 138), (44, 31, 76))
GOLD = ((236, 176, 72), (128, 74, 18))
NEON = (150, 72, 255)


def cut(x, y, w, h, corner):
    """모서리를 비스듬히 자른 사각형. `corner`는 하나 또는 (왼위, 오위, 오아래, 왼아래)다."""
    tl, tr, br, bl = corner if isinstance(corner, tuple) else (corner,) * 4
    points = [(x + tl, y), (x + w - tr, y), (x + w, y + tr), (x + w, y + h - br)]
    points += [(x + w - br, y + h), (x + bl, y + h), (x, y + h - bl), (x, y + tl)]
    return [p for i, p in enumerate(points) if p != points[i - 1]]


def mirrored(points, axis_x):
    return [(2 * axis_x - x, y) for x, y in reversed(points)]


def as_color(color):
    return np.array(color, dtype=np.float32) / 255.0


class Canvas:
    def __init__(self, w, h, origin=(0, 0)):
        self.w, self.h, self.origin = w, h, origin
        self.rgb = np.zeros((h * K, w * K, 3), np.float32)
        self.alpha = np.zeros((h * K, w * K), np.float32)
        self.light = np.zeros((h * K, w * K, 3), np.float32)

    # 좌표와 영역

    def region(self, points, margin):
        xs = [p[0] - self.origin[0] for p in points]
        ys = [p[1] - self.origin[1] for p in points]
        x0 = max(0, math.floor((min(xs) - margin) * K))
        y0 = max(0, math.floor((min(ys) - margin) * K))
        x1 = min(self.w * K, math.ceil((max(xs) + margin) * K))
        y1 = min(self.h * K, math.ceil((max(ys) + margin) * K))
        return slice(y0, y1), slice(x0, x1)

    def local(self, points, region, scale=1):
        rows, cols = region
        return [
            (((x - self.origin[0]) * K - cols.start) * scale, ((y - self.origin[1]) * K - rows.start) * scale)
            for x, y in points
        ]

    def mask(self, points, region):
        size = (region[1].stop - region[1].start, region[0].stop - region[0].start)
        image = Image.new("L", (size[0] * 2, size[1] * 2), 0)
        ImageDraw.Draw(image).polygon(self.local(points, region, 2), fill=255)
        return np.asarray(image.reduce(2), dtype=np.float32) / 255.0

    def over(self, region, color, alpha):
        alpha = np.clip(alpha, 0, 1)
        self.rgb[region] = self.rgb[region] * (1 - alpha[..., None]) + color * alpha[..., None]
        self.alpha[region] = self.alpha[region] * (1 - alpha) + alpha
        # 위에 얹은 판은 밑의 빛을 가린다.
        self.light[region] *= (1 - alpha)[..., None]

    # 재질

    def plate(self, points, material, bevel=3.0, relief=0.55, outline=1.4, shadow=7.0, sheen=0.10):
        """튀어나온 금속 판. `bevel`은 모따기 폭, `relief`는 모따기 면의 밝기 차이다."""
        region = self.region(points, shadow * 2 + outline + 2)
        mask = self.mask(points, region)
        if shadow:
            blurred = gaussian_filter(mask, shadow * K * 0.5)
            drop = np.roll(blurred, int(shadow * 0.5 * K), axis=0)
            self.over(region, 0.0, drop * 0.75)
        solid = mask > 0.5
        if outline:
            outside = distance_transform_edt(~solid) / K
            self.over(region, 0.012, np.clip((outline - outside) * K, 0, 1))
        self.over(region, self.metal(mask, solid, region, material, bevel, relief, sheen), mask)

    def metal(self, mask, solid, region, material, bevel, relief, sheen):
        inside = distance_transform_edt(solid).astype(np.float32) / K
        smooth = gaussian_filter(inside, 1.2)
        grad_y, grad_x = np.gradient(smooth)
        length = np.sqrt(grad_x**2 + grad_y**2) + 1e-6
        # 모따기 면은 바깥으로 기울어 있다. 안쪽으로 가는 방향이 빛을 등질수록 밝다.
        facing_away = (grad_x * LIGHT[0] + grad_y * LIGHT[1]) / length
        height, width = mask.shape
        rows = np.linspace(0, 1, height, dtype=np.float32)[:, None, None]
        top, bottom = as_color(material[0]), as_color(material[1])
        color = np.broadcast_to(top + (bottom - top) * rows, (height, width, 3)).copy()
        if sheen:
            # 비스듬한 반사 띠. 넓은 판이 한 색으로 보이지 않게 한다.
            ys, xs = np.mgrid[0:height, 0:width].astype(np.float32)
            u = (xs + region[1].start + (ys + region[0].start) * 0.55) / K
            band = 0.5 + 0.5 * np.sin(u / 47.0) * np.sin(u / 19.0 + 1.3)
            color *= (1 - sheen + 2 * sheen * band**2)[..., None]
        on_bevel = np.clip((bevel - inside) * K, 0, 1) * (inside < bevel + 1)
        shade = -facing_away * relief * on_bevel
        color = color * (1 + shade[..., None] * 1.35) + np.clip(shade, 0, 1)[..., None] ** 2 * 0.55
        ridge = np.exp(-(((inside - bevel) * K / 1.6) ** 2)) * np.clip(-facing_away, 0, 1)
        return np.clip(color + ridge[..., None] * 0.20 * relief, 0, 1)

    def window(self, points, bevel=3.0, top=(10, 9, 15), bottom=(2, 2, 4), gloss=0.05):
        """판에 파인 검은 유리 창."""
        region = self.region(points, 3)
        mask = self.mask(points, region)
        solid = mask > 0.5
        rim = self.metal(mask, solid, region, DARK, bevel, -0.75, 0)
        self.over(region, rim * 0.8, mask)
        inside = distance_transform_edt(solid) / K
        glass = np.clip((inside - bevel) * K, 0, 1)
        height, width = mask.shape
        rows = np.linspace(0, 1, height, dtype=np.float32)[:, None, None]
        color = np.broadcast_to(as_color(top) + (as_color(bottom) - as_color(top)) * rows, (height, width, 3)).copy()
        if gloss:
            ys, xs = np.mgrid[0:height, 0:width].astype(np.float32)
            color += (gloss * ((xs + ys * 1.6) < (width + height * 0.4) * 0.45) * (1 - ys / height))[..., None]
        self.over(region, color, glass)

    def fill(self, points, color, alpha=1.0, bottom=None):
        region = self.region(points, 1)
        mask = self.mask(points, region)
        rows = np.linspace(0, 1, mask.shape[0], dtype=np.float32)[:, None, None]
        top = as_color(color)
        end = as_color(bottom) if bottom else top
        self.over(region, np.broadcast_to(top + (end - top) * rows, (*mask.shape, 3)), mask * alpha)

    def seam(self, points):
        """판과 판 사이 틈: 검은 선과, 빛을 받는 아래쪽 모서리."""
        self.stroke([(x + 0.7, y + 0.9) for x, y in points], (150, 150, 165), 0.6, 0.45)
        self.stroke(points, (4, 4, 6), 1.4, 1.0)

    def stroke(self, points, color, width, alpha=1.0):
        region = self.region(points, width + 2)
        line = self.line_mask(points, region, width)
        self.over(region, as_color(color), line * alpha)

    def line_mask(self, points, region, width):
        size = (region[1].stop - region[1].start, region[0].stop - region[0].start)
        image = Image.new("L", (size[0] * 2, size[1] * 2), 0)
        ImageDraw.Draw(image).line(self.local(points, region, 2), fill=255, width=max(1, round(width * K * 2)), joint="curve")
        return np.asarray(image.reduce(2), dtype=np.float32) / 255.0

    def neon(self, points, color=NEON, width=1.8, glow=9.0, power=1.0):
        """빛나는 선. 빛은 따로 모아 두고, 스킨이 박자에 맞춰 그 층만 밝힌다."""
        region = self.region(points, glow * 3)
        line = self.line_mask(points, region, width)
        tint = as_color(color)
        halo = gaussian_filter(line, glow * K * 0.33) * 2.2 + gaussian_filter(line, glow * K) * 2.6
        core = gaussian_filter(line, 0.35 * K)
        self.light[region] += (halo[..., None] * tint + core[..., None] * (tint * 0.5 + 0.5)) * power

    def bolt(self, x, y, r=3.2):
        circle = [(x + r * math.cos(a), y + r * math.sin(a)) for a in np.linspace(0, math.tau, 24, endpoint=False)]
        self.plate(circle, STEEL, bevel=r * 0.45, relief=0.8, outline=0.9, shadow=1.5, sheen=0)
        self.stroke([(x - r * 0.45, y + r * 0.3), (x + r * 0.45, y - r * 0.3)], (16, 16, 20), 0.9)

    def vents(self, x, y, w, h, count, slant=0):
        """비스듬한 방열 홈."""
        pitch = w / count
        for i in range(count):
            left = x + i * pitch
            slot = [(left + slant, y), (left + slant + pitch * 0.55, y), (left + pitch * 0.55, y + h), (left, y + h)]
            self.fill(slot, (4, 4, 6), 1.0)
            self.stroke([slot[1], slot[2]], (140, 140, 156), 0.6, 0.5)

    def hatch(self, points, color_a, color_b, pitch=9.0):
        """경고 띠."""
        region = self.region(points, 1)
        mask = self.mask(points, region)
        ys, xs = np.mgrid[0 : mask.shape[0], 0 : mask.shape[1]].astype(np.float32)
        stripe = np.clip((((xs + region[1].start - ys - region[0].start) / K) % pitch - pitch / 2) * K, 0, 1)
        self.over(region, as_color(color_a) + (as_color(color_b) - as_color(color_a)) * stripe[..., None], mask)

    def kumiko(self, points, side=26.0, seed=1, strength=1.0, palette=None):
        """삼잎 문양(아사노하) 격자. 군데군데 칸에 불이 들어와 있다."""
        palette = palette or [(120, 60, 255), (214, 60, 200), (60, 150, 255)]
        rng = random.Random(seed)
        region = self.region(points, 1)
        mask = self.mask(points, region)
        size = (mask.shape[1], mask.shape[0])
        lines = Image.new("L", size, 0)
        cells = Image.new("RGB", size, 0)
        draw_lines, draw_cells = ImageDraw.Draw(lines), ImageDraw.Draw(cells)
        s, row_h = side * K, side * K * math.sqrt(3) / 2
        for row in range(-1, int(size[1] / row_h) + 2):
            for col in range(-1, int(size[0] / s) + 2):
                x, y = (col + (row % 2) * 0.5) * s, row * row_h
                for tri in (
                    [(x, y), (x + s, y), (x + s / 2, y + row_h)],
                    [(x + s / 2, y + row_h), (x + s * 1.5, y + row_h), (x + s, y)],
                ):
                    center = (sum(p[0] for p in tri) / 3, sum(p[1] for p in tri) / 3)
                    for i in range(3):
                        a, b = tri[i], tri[(i + 1) % 3]
                        draw_lines.line([a, b], fill=190, width=3)
                        draw_lines.line([a, center], fill=120, width=2)
                        if rng.random() < 0.10:
                            shade = rng.uniform(0.25, 1.0)
                            draw_cells.polygon([a, b, center], fill=tuple(int(c * shade) for c in rng.choice(palette)))
        ys, xs = np.mgrid[0 : size[1], 0 : size[0]].astype(np.float32)
        hue = 0.5 + 0.5 * np.sin((xs + ys * 0.7) / (90 * K) * math.tau)
        a, b = as_color(palette[0]), as_color(palette[1])
        tint = a + (b - a) * hue[..., None]
        line = np.asarray(lines, np.float32)[..., None] / 255
        glow = np.asarray(cells, np.float32) / 255
        color = tint * line * 0.55 * strength + glow * 0.75 * strength
        self.over(region, as_color((9, 7, 15)) + color, mask)
        bloom = np.stack([gaussian_filter(glow[..., c], 3 * K) for c in range(3)], -1)
        self.light[region] += bloom * mask[..., None] * 0.35 * strength

    def text(self, text, x, y, font, align="center", top=(238, 238, 246), bottom=(176, 176, 194), glow=None, weight=0.0, engraved=False):
        """`x`는 정렬 기준점, `y`는 대문자 가운데다."""
        left, cap_top, right, cap_bottom = font.getbbox(text)
        _, h_top, _, h_bottom = font.getbbox("H")
        px, py = (x - self.origin[0]) * K, (y - self.origin[1]) * K
        start = {"left": px, "center": px - (right - left) / 2, "right": px - (right - left)}[align] - left
        margin = 14 * K
        x0, y0 = int(start + left - margin), int(py - (h_bottom - h_top) / 2 - margin)
        size = (int(right - left + margin * 2), int(cap_bottom - h_top + margin * 2))
        image = Image.new("L", size, 0)
        ImageDraw.Draw(image).text((start - x0, margin - h_top), text, font=font, fill=255, stroke_width=round(weight * K), stroke_fill=255)
        ox, oy = max(0, -x0), max(0, -y0)
        mask = np.asarray(image, np.float32) / 255
        mask = mask[oy : oy + self.h * K - max(0, y0), ox : ox + self.w * K - max(0, x0)]
        region = (slice(max(0, y0), max(0, y0) + mask.shape[0]), slice(max(0, x0), max(0, x0) + mask.shape[1]))
        if engraved:
            self.over(region, 0.0, np.roll(mask, -K // 2, axis=0) * 0.8)
        ramp = np.clip((np.arange(mask.shape[0]) + oy - margin) / max(1, h_bottom - h_top), 0, 1)[:, None, None]
        if glow:
            self.light[region] += gaussian_filter(mask, 3.2 * K)[..., None] * as_color(glow) * 1.5
        color = as_color(top) + (as_color(bottom) - as_color(top)) * ramp.astype(np.float32)
        self.over(region, np.broadcast_to(color, (*mask.shape, 3)), mask)

    # 저장

    def shrink(self, array, scale):
        n = K // scale
        h, w = array.shape[0] // n, array.shape[1] // n
        return array[: h * n, : w * n].reshape(h, n, w, n, -1).mean((1, 3))

    def image(self, scale=2, light=0.8):
        alpha = self.shrink(self.alpha[..., None], scale)
        rgb = self.shrink(self.rgb, scale) + self.shrink(self.light, scale) * light * np.clip(alpha, 0, 1)
        rgb = np.where(alpha > 1e-4, rgb / np.maximum(alpha, 1e-4), 0)
        return to_image(np.concatenate([rgb, alpha], -1))

    def light_image(self, scale=1):
        return additive(self.shrink(self.light, scale))


def to_image(array):
    return Image.fromarray((np.clip(array, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA")


def additive(rgb):
    """`blend="add"`로 그릴 그림. 색 × 알파가 `rgb`가 된다."""
    rgb = np.clip(rgb, 0, 1)
    alpha = rgb.max(-1, keepdims=True)
    return to_image(np.concatenate([np.where(alpha > 0, rgb / np.maximum(alpha, 1e-4), 0), alpha], -1))


def load_font(path, size, axes=None):
    font = ImageFont.truetype(str(path), round(size * K))
    if axes:
        font.set_variation_by_axes(axes)
    return font
