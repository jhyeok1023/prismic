//! 화면(플레이, 곡 선택)과 상관없이 쓰는 LR2 스킨 부품: 숫자, 글자, 막대 그래프.
//! 해석은 beatoraja `SkinNumber`, `SkinTextImage`, `SkinGraph`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNumber.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinTextImage.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinGraph.java

use prismic_skin::{
    BarGraphDirection, Destination, Element, Lr2Font, NumberAlign, NumberElement, NumberPadding,
    TextAlign, TextElement, Track,
};

use crate::layout::ImageSize;
use crate::skin_draw::{Animated, DrawGate, Motion, Placement, normalized};
use crate::skin_state::SkinClock;
use crate::sprites::{SpriteList, SpriteQuad};

/// 공백에 그림이 없으면 글자 높이의 이 비율만큼 띄운다(beatoraja `SkinTextImage`).
const SPACE_WIDTH_RATIO: f32 = 0.35;
const MAX_NUMBER_DIGITS: usize = 16;
/// 부호 있는 숫자(24칸): 11번 칸이 부호 칸, 12번 칸부터 음수 그림.
const SIGN_CELL: i64 = 11;
const NEGATIVE_CELL_OFFSET: i64 = 12;
const FILLER_CELL: i64 = 10;

/// LR2 폰트가 없거나 폰트에 없는 글자를 그리는 시스템 폰트.
pub trait SystemFont {
    /// 글자 하나를 `px_size`로 그렸을 때 폭(px).
    fn advance_px(&mut self, ch: char, px_size: u16) -> f32;
    /// 글자 하나를 줄 상자 왼쪽 위 `top_left_px`에 그린다. 가로만 `x_scale`배 한다.
    fn draw_char(
        &mut self,
        ch: char,
        top_left_px: [f32; 2],
        px_size: u16,
        x_scale: f32,
        color: [f32; 4],
        out: &mut SpriteList,
    );
}

#[derive(Debug, Clone)]
pub(crate) struct NumberDraw {
    animated: Animated,
    value_id: i32,
    align: NumberAlign,
    digits: usize,
    padding: NumberPadding,
    signed: bool,
    cells_per_frame: i64,
    space_px: f32,
}

impl NumberDraw {
    pub(crate) fn new(number: &NumberElement, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&number.element, sizes)?,
            value_id: number.value_id,
            align: number.align,
            digits: (number.digits as usize).min(MAX_NUMBER_DIGITS),
            padding: number.padding,
            signed: number.signed,
            cells_per_frame: i64::from(number.cells_per_frame),
            space_px: number.space_px as f32,
        })
    }

    pub(crate) fn value_id(&self) -> i32 {
        self.value_id
    }

    /// `offset_px`는 DST 좌표에 더할 값(바 부품이면 바 본문의 왼쪽 위).
    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        value: Option<i32>,
        offset_px: [f32; 2],
        out: &mut SpriteList,
    ) {
        let Some(value) = value.filter(|value| *value != i32::MIN && *value != i32::MAX) else {
            return;
        };
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let mut cells = [None::<i64>; MAX_NUMBER_DIGITS];
        let cells = &mut cells[..self.digits];
        number_cells(value, self.signed, self.padding, cells);
        let blank_count = cells.iter().filter(|cell| cell.is_none()).count() as f32;
        let [x, y, w, h] = placement.rect_px;
        let step_px = w + self.space_px;
        let shift_px = match self.align {
            NumberAlign::Right => 0.0,
            NumberAlign::Left => step_px * blank_count,
            NumberAlign::Center => step_px * blank_count / 2.0,
        };
        let source = &self.animated.sprite.source;
        let frame_count = (self.animated.sprite.cell_count() / self.cells_per_frame).max(1);
        let frame = self.animated.source_frame(clock, now_ns, frame_count);
        let left_px = offset_px[0] + x - shift_px;
        let top_px = offset_px[1] + y;
        for (position, cell) in cells.iter().enumerate() {
            if let Some(cell) = cell {
                let rect = [left_px + step_px * position as f32, top_px, w, h];
                let index = frame * self.cells_per_frame + cell;
                if index < i64::from(source.div_x) * i64::from(source.div_y) {
                    self.animated.push(&placement, rect, index, out);
                }
            }
        }
    }
}

/// 왼쪽 칸부터 그릴 칸 번호를 채운다. `None`은 비운 칸이다.
pub(crate) fn number_cells(
    value: i32,
    signed: bool,
    padding: NumberPadding,
    cells: &mut [Option<i64>],
) {
    let negative_offset = if signed && value < 0 {
        NEGATIVE_CELL_OFFSET
    } else {
        0
    };
    let mut remaining = i64::from(value).abs();
    let mut leading_blank = None;
    let last = cells.len().saturating_sub(1);
    for (position, cell) in cells.iter_mut().enumerate().rev() {
        if remaining > 0 || position == last {
            *cell = Some(remaining % 10 + negative_offset);
            remaining /= 10;
        } else {
            *cell = match padding {
                NumberPadding::Blank => None,
                NumberPadding::Zero => Some(negative_offset),
                NumberPadding::FillerCell => Some(FILLER_CELL + negative_offset),
            };
            leading_blank.get_or_insert(position);
        }
    }
    if !signed {
        return;
    }
    match padding {
        NumberPadding::Blank => {
            if let Some(position) = leading_blank {
                cells[position] = Some(SIGN_CELL + negative_offset);
            }
        }
        NumberPadding::Zero | NumberPadding::FillerCell => {
            if let Some(first) = cells.first_mut() {
                *first = Some(SIGN_CELL + negative_offset);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TextDraw {
    pub(crate) motion: Motion,
    pub(crate) font: Option<usize>,
    pub(crate) text_id: i32,
    pub(crate) align: TextAlign,
}

impl TextDraw {
    pub(crate) fn new(text: &TextElement, fonts: &[Option<Lr2Font>]) -> Option<Self> {
        Some(Self {
            motion: motion_of(&text.track)?,
            font: text
                .font
                .filter(|index| fonts.get(*index).is_some_and(Option::is_some)),
            text_id: text.text_id,
            align: text.align,
        })
    }
}

pub(crate) fn motion_of(track: &Track) -> Option<Motion> {
    let keyframes = track
        .keyframes
        .iter()
        .map(|keyframe| normalized(*keyframe))
        .collect();
    Motion::new(
        keyframes,
        DrawGate::new(&track.draw_ops, track.draw_table),
        &track.offset_ids,
    )
}

/// 글자를 그리는 데 필요한, 화면과 상관없는 것들.
pub(crate) struct TextContext<'a> {
    pub(crate) fonts: &'a [Option<Lr2Font>],
    pub(crate) sizes: &'a [ImageSize],
}

impl TextContext<'_> {
    fn char_width(
        font: Option<&Lr2Font>,
        system: &mut dyn SystemFont,
        ch: char,
        height_px: f32,
    ) -> f32 {
        if let Some(font) = font {
            if let Some(glyph) = font.glyphs.get(&ch) {
                return glyph.w as f32 * height_px / font.size_px.max(1) as f32;
            }
            if ch == ' ' {
                return height_px * SPACE_WIDTH_RATIO;
            }
        }
        system.advance_px(ch, system_px_size(height_px))
    }

    /// DST 폭을 넘으면 가로만 줄인다(beatoraja `SkinTextImage`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        text: &str,
        font: Option<usize>,
        align: TextAlign,
        motion: &Motion,
        placement: &Placement,
        offset_px: [f32; 2],
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        if text.is_empty() || placement.color[3] <= 0.0 {
            return;
        }
        let font = font.and_then(|index| self.fonts.get(index)?.as_ref());
        let [x, y, width_px, height_px] = placement.rect_px;
        let margin_px = font.map_or(0.0, |font| font.margin_px as f32);
        let mut total_px = 0.0;
        for (index, ch) in text.chars().enumerate() {
            if index > 0 {
                total_px += margin_px;
            }
            total_px += Self::char_width(font, system, ch, height_px);
        }
        if total_px <= 0.0 {
            return;
        }
        let scale = if total_px > width_px {
            (width_px / total_px).max(0.0)
        } else {
            1.0
        };
        let drawn_px = total_px * scale;
        let mut pen_x = offset_px[0]
            + match align {
                TextAlign::Left => x,
                TextAlign::Center => x - drawn_px / 2.0,
                TextAlign::Right => x - drawn_px,
            };
        let top_px = offset_px[1] + y;
        for ch in text.chars() {
            let advance = Self::char_width(font, system, ch, height_px) * scale;
            match font.and_then(|font| font.glyphs.get(&ch)) {
                Some(glyph) => {
                    if let Some([image_w, image_h]) = self.sizes.get(glyph.image).copied().flatten()
                    {
                        let [u0, v0] = [
                            glyph.x as f32 / image_w as f32,
                            glyph.y as f32 / image_h as f32,
                        ];
                        let [u1, v1] = [
                            (glyph.x + glyph.w) as f32 / image_w as f32,
                            (glyph.y + glyph.h) as f32 / image_h as f32,
                        ];
                        out.push(
                            glyph.image,
                            motion.blend(),
                            SpriteQuad {
                                color: placement.color,
                                ..SpriteQuad::plain(
                                    [pen_x, top_px, advance, height_px],
                                    [u0, v0, u1, v1],
                                )
                            },
                        );
                    }
                }
                None if font.is_some() && ch == ' ' => {}
                None => system.draw_char(
                    ch,
                    [pen_x, top_px],
                    system_px_size(height_px),
                    scale,
                    placement.color,
                    out,
                ),
            }
            pen_x += advance + margin_px * scale;
        }
    }
}

fn system_px_size(height_px: f32) -> u16 {
    height_px.round().clamp(1.0, f32::from(u16::MAX)) as u16
}

#[derive(Debug, Clone)]
pub(crate) struct BarGraphDraw {
    animated: Animated,
    value_id: i32,
    direction: BarGraphDirection,
}

impl BarGraphDraw {
    /// `element`는 그릴 이미지 번호로 바꾼 `BarGraph::element`다.
    pub(crate) fn new(
        element: &Element,
        value_id: i32,
        direction: BarGraphDirection,
        sizes: &[ImageSize],
    ) -> Option<Self> {
        // 세로 막대는 DST 높이의 부호가 자라는 방향이므로 높이를 양수로 바꾸지 않는다.
        let animated = match direction {
            BarGraphDirection::Right => Animated::new(element, sizes)?,
            BarGraphDirection::Down => {
                let keyframes = element
                    .keyframes
                    .iter()
                    .map(|keyframe| {
                        let flipped = normalized(*keyframe);
                        Destination {
                            y: keyframe.y,
                            h: keyframe.h,
                            ..flipped
                        }
                    })
                    .collect();
                Animated::with_keyframes(element, keyframes, sizes)?
            }
        };
        Some(Self {
            animated,
            value_id,
            direction,
        })
    }

    /// beatoraja `SkinGraph.draw`처럼 SRC 칸과 DST를 값만큼 잘라 그린다.
    /// 세로 막대는 beatoraja `LR2SkinCSVLoader` DST_BARGRAPH가 y·높이를 뒤집은 결과를 따른다: DST y에서 높이 부호
    /// 방향으로 자라고, SRC 칸의 아래쪽이 DST y에 붙는다. 높이가 양수면 아래로 자라며 그림이 위아래로 뒤집히고,
    /// 음수면(LITONE5 스코어 그래프) 위로 자라며 그림이 바로 선다.
    pub(crate) fn value_id(&self) -> i32 {
        self.value_id
    }

    pub(crate) fn draw(&self, clock: &dyn SkinClock, now_ns: i64, rate: f32, out: &mut SpriteList) {
        let rate = rate.clamp(0.0, 1.0);
        if rate <= 0.0 {
            return;
        }
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let cell = self
            .animated
            .source_frame(clock, now_ns, self.animated.sprite.cell_count());
        let [u0, v0, u1, v1] = self.animated.sprite.cell_uv(cell);
        let [x, y, w, h] = placement.rect_px;
        let (rect_px, uv) = match self.direction {
            BarGraphDirection::Right => ([x, y, w * rate, h], [u0, v0, u0 + (u1 - u0) * rate, v1]),
            BarGraphDirection::Down => {
                let filled_h = h * rate;
                let cut_v = v1 - (v1 - v0) * rate;
                if filled_h >= 0.0 {
                    ([x, y, w, filled_h], [u0, v1, u1, cut_v])
                } else {
                    ([x, y + filled_h, w, -filled_h], [u0, cut_v, u1, v1])
                }
            }
        };
        self.animated
            .push_uv(&placement, rect_px, uv, placement.color[3], out);
    }
}

impl TextDraw {
    /// 글자 오브젝트 하나를 그린다. 빈 문자열은 그리지 않는다.
    pub(crate) fn draw_text(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        text: &str,
        context: &TextContext<'_>,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        if let Some(placement) = self.motion.place(clock, now_ns) {
            context.draw(
                text,
                self.font,
                self.align,
                &self.motion,
                &placement,
                [0.0; 2],
                system,
                out,
            );
        }
    }
}
