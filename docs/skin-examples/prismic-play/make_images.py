#!/usr/bin/env python3
"""play.pskin이 쓰는 그림을 img/에 만든다.

사용법: make_images.py <Inter 글꼴(.otf) 폴더>

Pillow가 필요하다. Inter(SIL OFL 1.1, https://rsms.me/inter/)는 저장소에 넣지 않고 그림에만 쓴다.
"""

import colorsys
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

# 스킨은 FHD 좌표다. 4K 화면에서도 흐리지 않게 두 배로 그린다.
SCALE = 2
# 도형 가장자리를 다듬으려고 더 크게 그린 뒤 줄인다.
SUPERSAMPLE = 4

IMG_DIR = Path(__file__).resolve().parent / "img"

WHITE = (255, 255, 255)
YELLOW = (255, 214, 92)
GREEN = (120, 226, 146)
VIOLET = (190, 150, 255)
RED = (255, 105, 120)

PRISM_FRAMES = 8
# LR2 24칸 숫자: 0~9, 채움, 부호(+), 음수 0~9, 음수 채움, 부호(-).
SIGNED_CELLS = list("0123456789") + [" ", "+"] + list("0123456789") + [" ", "\u2212"]


def save(image, name):
    image.save(IMG_DIR / f"{name}.png", optimize=True)
    print(f"{name}.png {image.width}x{image.height}")


def tinted(mask, color):
    image = Image.new("RGBA", mask.size, color + (0,))
    image.putalpha(mask)
    return image


def vertical_gradient(size, top, bottom):
    column = Image.new("RGB", (1, size[1]))
    for y in range(size[1]):
        t = y / max(size[1] - 1, 1)
        column.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
    return column.resize(size)


def prism_gradient(size, phase):
    """옅은 무지개색이 가로로 흐르는 그라데이션. `phase`는 0~1이다."""
    row = Image.new("RGB", (size[0], 1))
    for x in range(size[0]):
        hue = (x / size[0] * 0.55 + phase) % 1.0
        row.putpixel((x, 0), tuple(round(c * 255) for c in colorsys.hsv_to_rgb(hue, 0.42, 1.0)))
    return row.resize(size)


def text_mask(text, font, padding):
    left, top, right, bottom = font.getbbox(text)
    size = (right - left + padding * 2, bottom - top + padding * 2)
    mask = Image.new("L", size, 0)
    ImageDraw.Draw(mask).text((padding - left, padding - top), text, font=font, fill=255)
    return mask


def with_shadow(face, mask, blur_px, strength):
    """노트 위에서도 읽히게 글자 뒤에 검은 그림자를 깐다."""
    shadow = mask.filter(ImageFilter.GaussianBlur(blur_px)).point(lambda a: min(255, round(a * strength)))
    return Image.alpha_composite(tinted(shadow, (6, 7, 12)), face)


def faced(mask, fill):
    face = fill.convert("RGBA")
    face.putalpha(mask)
    return with_shadow(face, mask, 5 * SCALE, 0.9)


def digit_mask(char, font, cell):
    mask = Image.new("L", cell, 0)
    draw = ImageDraw.Draw(mask)
    cap_top, cap_bottom = font.getbbox("0")[1::2]
    left, _, right, _ = font.getbbox(char)
    x = (cell[0] - (right - left)) / 2 - left
    y = (cell[1] - (cap_bottom - cap_top)) / 2 - cap_top
    draw.text((x, y), char, font=font, fill=255)
    return mask


def digit_strip(name, chars, font, cell_px):
    cell = tuple(v * SCALE for v in cell_px)
    strip = Image.new("RGBA", (cell[0] * len(chars), cell[1]), WHITE + (0,))
    for index, char in enumerate(chars):
        strip.paste(tinted(digit_mask(char, font, cell), WHITE), (cell[0] * index, 0))
    save(strip, name)


def combo_sheet(name, fills, font, cell_px):
    """`fills`마다 숫자 10칸 한 줄."""
    cell = tuple(v * SCALE for v in cell_px)
    sheet = Image.new("RGBA", (cell[0] * 10, cell[1] * len(fills)))
    for row, fill in enumerate(fills):
        for digit in range(10):
            mask = digit_mask(str(digit), font, cell)
            sheet.paste(faced(mask, fill(cell)), (cell[0] * digit, cell[1] * row))
    save(sheet, name)


def judge_sheet(name, text, fills, font):
    mask = text_mask(text, font, 14 * SCALE)
    sheet = Image.new("RGBA", (mask.width, mask.height * len(fills)))
    for row, fill in enumerate(fills):
        sheet.paste(faced(mask, fill(mask.size)), (0, mask.height * row))
    save(sheet, name)


def flat(color):
    def fill(size):
        return vertical_gradient(size, tuple(min(255, c + 40) for c in color), color)

    return fill


def prism(phase):
    return lambda size: prism_gradient(size, phase)


def rounded_mask(size, box, radius):
    big = Image.new("L", tuple(v * SUPERSAMPLE for v in size), 0)
    ImageDraw.Draw(big).rounded_rectangle(
        [v * SUPERSAMPLE for v in box[:2]] + [v * SUPERSAMPLE - 1 for v in box[2:]],
        radius * SUPERSAMPLE,
        fill=255,
    )
    return big.resize(size, Image.LANCZOS)


def note(name, width_px, height_px, top, bottom):
    """위쪽에 밝은 선이 있는 둥근 막대."""
    size = (width_px * SCALE, height_px * SCALE)
    inset = SCALE
    mask = rounded_mask(size, (inset, 0, size[0] - inset, size[1]), 4 * SCALE)
    face = vertical_gradient(size, top, bottom)
    ImageDraw.Draw(face).rectangle((0, 0, size[0], SCALE), fill=WHITE)
    save(tinted_face(face, mask), name)


def tinted_face(face, mask):
    image = face.convert("RGBA")
    image.putalpha(mask)
    return image


def long_note_body(name, width_px, color, alpha):
    """세로로 늘려 그리므로 위아래가 같은 그림이어야 한다."""
    size = (width_px * SCALE, 4)
    image = Image.new("RGBA", size, color + (0,))
    draw = ImageDraw.Draw(image)
    edge = 2 * SCALE
    draw.rectangle((edge, 0, size[0] - edge - 1, size[1]), fill=color + (alpha,))
    for x in (edge, size[0] - edge - SCALE):
        draw.rectangle((x, 0, x + SCALE - 1, size[1]), fill=color + (min(255, alpha + 90),))
    save(image, name)


def mine(name, width_px, height_px):
    size = (width_px * SCALE, height_px * SCALE)
    mask = rounded_mask(size, (SCALE, 0, size[0] - SCALE, size[1]), 4 * SCALE)
    face = Image.new("RGB", size, (62, 12, 22))
    draw = ImageDraw.Draw(face)
    for x in range(-size[1], size[0], 8 * SCALE):
        draw.line((x, size[1], x + size[1], 0), fill=(255, 69, 88), width=2 * SCALE)
    save(tinted_face(face, mask), name)


def radial(name, side, alpha_at):
    """가운데에서 가장자리까지 거리(0~1)로 알파를 정한 흰 그림."""
    mask = Image.new("L", (side, side))
    center = (side - 1) / 2
    mask.putdata(
        [
            round(255 * max(0.0, min(1.0, alpha_at((((x - center) ** 2 + (y - center) ** 2) ** 0.5) / center))))
            for y in range(side)
            for x in range(side)
        ]
    )
    save(tinted(mask, WHITE), name)


def turntable(name, side_px):
    side = side_px * SCALE * SUPERSAMPLE
    image = Image.new("RGBA", (side, side))
    draw = ImageDraw.Draw(image)

    def disc(radius, fill):
        edge = side * (0.5 - radius / 2)
        draw.ellipse((edge, edge, side - edge, side - edge), fill=fill)

    disc(0.98, (214, 218, 228, 255))
    disc(0.93, (44, 47, 57, 255))
    disc(0.90, (22, 24, 30, 255))
    for radius in (0.78, 0.66, 0.54):
        disc(radius, (34, 37, 45, 255))
        disc(radius - 0.012, (22, 24, 30, 255))
    disc(0.36, (52, 56, 68, 255))
    disc(0.34, (30, 33, 41, 255))
    # 돌아가는 것이 보이게 가장자리에 표시를 하나만 둔다.
    mark_w, mark_h = side * 0.030, side * 0.15
    draw.rounded_rectangle(
        (side / 2 - mark_w, side * 0.075, side / 2 + mark_w, side * 0.075 + mark_h),
        mark_w,
        fill=(120, 210, 255, 255),
    )
    save(image.resize((side_px * SCALE, side_px * SCALE), Image.LANCZOS), name)


def gauge(name):
    """칸 뜻은 docs/skin-format.md 10.2절 gauge와 같다: 켜진 빨강·파랑, 꺼진 빨강·파랑."""
    cell = (8 * SCALE, 22 * SCALE)
    colors = [
        ((255, 138, 150), (255, 69, 96), 255),
        ((150, 226, 255), (74, 178, 255), 255),
        ((255, 105, 125), (255, 105, 125), 46),
        ((255, 255, 255), (255, 255, 255), 30),
    ]
    sheet = Image.new("RGBA", (cell[0] * len(colors), cell[1]))
    pill = rounded_mask(cell, (SCALE, 0, cell[0] - SCALE, cell[1]), 3 * SCALE)
    for index, (top, bottom, alpha) in enumerate(colors):
        mask = pill.point(lambda a, alpha=alpha: a * alpha // 255)
        sheet.paste(tinted_face(vertical_gradient(cell, top, bottom), mask), (cell[0] * index, 0))
    save(sheet, name)


def full_combo(name, font):
    mask = text_mask("FULL COMBO", font, 10 * SCALE)
    save(faced(mask, prism_gradient(mask.size, 0.5)), name)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    fonts = Path(sys.argv[1])

    def font(face, size_px):
        return ImageFont.truetype(str(fonts / f"InterDisplay-{face}.otf"), size_px * SCALE)

    IMG_DIR.mkdir(exist_ok=True)
    digits = list("0123456789")
    digit_strip("digits-small", digits, font("SemiBold", 20), (13, 20))
    digit_strip("digits-medium", digits, font("SemiBold", 34), (22, 32))
    digit_strip("digits-large", digits, font("SemiBold", 50), (32, 44))
    digit_strip("digits-signed", SIGNED_CELLS, font("SemiBold", 28), (18, 28))

    judge_font = font("Bold", 62)
    rainbow = [prism(frame / PRISM_FRAMES) for frame in range(PRISM_FRAMES)]
    judge_sheet("judge-pgreat", "GREAT", rainbow, judge_font)
    judge_sheet("judge-great", "GREAT", [flat(YELLOW)], judge_font)
    judge_sheet("judge-good", "GOOD", [flat(GREEN)], judge_font)
    judge_sheet("judge-bad", "BAD", [flat(VIOLET)], judge_font)
    judge_sheet("judge-poor", "POOR", [flat(RED)], judge_font)
    combo_sheet("combo", rainbow + [flat(YELLOW), flat(GREEN)], judge_font, (40, 72))
    full_combo("full-combo", font("Bold", 56))

    note("note-white", 54, 14, (250, 251, 255), (190, 198, 216))
    note("note-black", 42, 14, (128, 190, 255), (52, 124, 246))
    note("note-scratch", 88, 14, (255, 138, 150), (240, 58, 88))
    for state, alpha in (("body", 90), ("active", 190)):
        long_note_body(f"{state}-white", 54, (206, 216, 240), alpha)
        long_note_body(f"{state}-black", 42, (84, 156, 255), alpha)
        long_note_body(f"{state}-scratch", 88, (255, 92, 116), alpha)
    mine("mine", 54, 14)

    radial("glow", 256, lambda r: (1 - r) ** 2.4 if r < 1 else 0)
    radial("ring", 256, lambda r: 1 - abs(r - 0.88) / 0.05)
    turntable("turntable", 136)
    gauge("gauge")


if __name__ == "__main__":
    main()
