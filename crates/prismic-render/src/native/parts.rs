//! 모든 화면에서 쓰는 부품: 스프라이트, 숫자, 글자, 막대, 슬라이더, 이미지 고르기(docs/skin-format.md 10.1절).

use prismic_pskin::model::{
    Align, Digits, Direction, ExprRef, Motion, NumberPart, Pad, RectPart, Source, Span, TextPart,
    TextValue,
};
use prismic_skin::NumberPadding;

use super::place::{Ctx, Placed};
use crate::skin_parts::{SystemFont, number_cells};
use crate::sprites::{BoxShadow, BoxStyle, SpriteList, SpriteQuad, WHITE};

const MAX_NUMBER_DIGITS: usize = 16;
/// 24칸 숫자 그림은 부호 있는 숫자다(LR2 `#SRC_NUMBER`).
const SIGNED_CELLS_PER_FRAME: u16 = 24;

impl Ctx<'_> {
    /// `extra_offsets`는 이 부품에만 더 얹는 오프셋이다.
    pub(super) fn draw_sprite(
        &self,
        motion: &Motion,
        source: &Source,
        extra_offsets: Span,
        out: &mut SpriteList,
    ) {
        let Some(placed) = self.place(motion, extra_offsets) else {
            return;
        };
        if let Some(cell) = self.current_cell(source) {
            self.push_cell(out, &placed, &cell);
        }
    }

    pub(super) fn draw_rect(&self, part: &RectPart, out: &mut SpriteList) {
        let Some(placed) = self.place(&part.motion, Span::default()) else {
            return;
        };
        if placed.color[3] <= 0.0 {
            return;
        }
        let quad = SpriteQuad {
            transform: placed.transform_of(placed.rect),
            ..SpriteQuad::solid(placed.rect, placed.color)
        };
        let style = BoxStyle {
            fill: part.fill,
            fill_to: part.fill_to,
            fill_angle_deg: part.fill_angle_deg,
            radius_px: part.radius,
            border_width_px: part.border_width,
            border_color: part.border_color,
            shadow: part.shadow.map(|shadow| BoxShadow {
                color: shadow.color,
                size_px: shadow.size,
                offset_px: shadow.offset,
            }),
        };
        out.push_box(placed.blend, quad, &style);
    }

    pub(super) fn draw_number(&self, number: &NumberPart, out: &mut SpriteList) {
        let Some(value) = self.eval(number.value).as_i32() else {
            return;
        };
        let Some(placed) = self.place(&number.motion, Span::default()) else {
            return;
        };
        let anchor = [placed.rect[0], placed.rect[1]];
        self.draw_digits(&placed, &number.digits, value, anchor, out);
    }

    /// `anchor`(첫 칸 자리의 왼쪽 위)를 기준으로 숫자를 그리고, 그린 숫자 전체 길이(px)를 돌려준다.
    /// 칸 크기는 `placed.rect`의 폭·높이다.
    pub(super) fn draw_digits(
        &self,
        placed: &Placed,
        digits: &Digits,
        value: i32,
        anchor: [f32; 2],
        out: &mut SpriteList,
    ) -> f32 {
        let count = usize::from(digits.digits).min(MAX_NUMBER_DIGITS);
        if count == 0 {
            return 0.0;
        }
        let mut cells = [None::<i64>; MAX_NUMBER_DIGITS];
        let cells = &mut cells[..count];
        let signed = digits.cells_per_frame == SIGNED_CELLS_PER_FRAME;
        let padding = match digits.pad {
            Pad::Blank => NumberPadding::Blank,
            Pad::Zero => NumberPadding::Zero,
            Pad::Filler => NumberPadding::FillerCell,
        };
        number_cells(value, signed, padding, cells);
        let blank_count = cells.iter().filter(|cell| cell.is_none()).count() as f32;
        let [_, _, cell_w, cell_h] = placed.rect;
        let step_px = cell_w + digits.spacing;
        let shift_px = match digits.align {
            Align::Right => 0.0,
            Align::Left => step_px * blank_count,
            Align::Center => step_px * blank_count / 2.0,
        };
        let cells_per_frame = usize::from(digits.cells_per_frame.max(1));
        let frame_count = (self.logical_count(&digits.source) / cells_per_frame).max(1);
        let frame = self.cycle_index(&digits.source, frame_count);
        let left_px = anchor[0] - shift_px;
        let block = [left_px, anchor[1], step_px * count as f32, cell_h];
        for (position, cell) in cells.iter().enumerate() {
            let Some(cell) = cell else {
                continue;
            };
            let logical = frame * cells_per_frame + *cell as usize;
            if let Some(source_cell) = self.cell(&digits.source, logical) {
                let rect = [
                    left_px + step_px * position as f32,
                    anchor[1],
                    cell_w,
                    cell_h,
                ];
                self.push(out, source_cell.image, placed, block, rect, source_cell.uv);
            }
        }
        step_px * (count as f32 - blank_count)
    }

    /// 시스템 폰트로 그린다. 스킨 글꼴(`FontDef`)의 글리프 표는 아직 읽지 않는다.
    pub(super) fn draw_text(
        &self,
        text: &TextPart,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        let content = match &text.value {
            TextValue::Prop(id) => self.source.text(*id),
            TextValue::Literal(literal) => literal.as_str(),
        };
        if content.is_empty() {
            return;
        }
        if let Some(placed) = self.place(&text.motion, Span::default()) {
            self.draw_placed_text(content, text.align, &placed, system, out);
        }
    }

    pub(super) fn draw_placed_text(
        &self,
        content: &str,
        align: Align,
        placed: &Placed,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        if placed.color[3] <= 0.0 {
            return;
        }
        let [x, y, width_px, height_px] = placed.rect;
        let px_size = height_px.round().clamp(1.0, f32::from(u16::MAX)) as u16;
        let mut total_px = 0.0;
        for ch in content.chars() {
            total_px += system.advance_px(ch, px_size);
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
        let mut pen_x = match align {
            Align::Left => x,
            Align::Center => x - drawn_px / 2.0,
            Align::Right => x - drawn_px,
        };
        let block = [pen_x, y, drawn_px, height_px];
        // 시스템 폰트가 글자 스프라이트를 직접 넣으므로 변형은 그룹으로 건다.
        let outer = out.enter_group(&placed.transform_of(block), WHITE);
        for ch in content.chars() {
            system.draw_char(ch, [pen_x, y], px_size, scale, placed.color, out);
            pen_x += system.advance_px(ch, px_size) * scale;
        }
        out.leave_group(outer);
    }

    pub(super) fn draw_bar(
        &self,
        motion: &Motion,
        source: &Source,
        value: ExprRef,
        direction: Direction,
        out: &mut SpriteList,
    ) {
        let rate = self.eval(value).as_f32().unwrap_or(0.0).clamp(0.0, 1.0);
        if rate <= 0.0 {
            return;
        }
        let Some(placed) = self.place(motion, Span::default()) else {
            return;
        };
        let Some(cell) = self.current_cell(source) else {
            return;
        };
        let [x, y, w, h] = placed.rect;
        let [u0, v0, u1, v1] = cell.uv;
        // 채워진 쪽은 `direction`의 반대 모서리에 붙는다.
        let (rect, uv) = match direction {
            Direction::Right => ([x, y, w * rate, h], [u0, v0, u0 + (u1 - u0) * rate, v1]),
            Direction::Left => (
                [x + w * (1.0 - rate), y, w * rate, h],
                [u1 - (u1 - u0) * rate, v0, u1, v1],
            ),
            Direction::Up => (
                [x, y + h * (1.0 - rate), w, h * rate],
                [u0, v1 - (v1 - v0) * rate, u1, v1],
            ),
            Direction::Down => ([x, y, w, h * rate], [u0, v0, u1, v0 + (v1 - v0) * rate]),
        };
        self.push(out, cell.image, &placed, placed.rect, rect, uv);
    }

    pub(super) fn draw_slider(
        &self,
        motion: &Motion,
        source: &Source,
        value: ExprRef,
        direction: Direction,
        range_px: f32,
        out: &mut SpriteList,
    ) {
        let rate = self.eval(value).as_f32().unwrap_or(0.0).clamp(0.0, 1.0);
        let Some(placed) = self.place(motion, Span::default()) else {
            return;
        };
        let Some(cell) = self.current_cell(source) else {
            return;
        };
        let travel_px = range_px * rate;
        let [x, y, w, h] = placed.rect;
        let rect = match direction {
            Direction::Right => [x + travel_px, y, w, h],
            Direction::Left => [x - travel_px, y, w, h],
            Direction::Up => [x, y - travel_px, w, h],
            Direction::Down => [x, y + travel_px, w, h],
        };
        self.push(out, cell.image, &placed, placed.rect, rect, cell.uv);
    }

    pub(super) fn draw_image_index(
        &self,
        motion: &Motion,
        source: &Source,
        value: ExprRef,
        cells_per_value: u16,
        out: &mut SpriteList,
    ) {
        let Some(value) = self.eval(value).as_i32().filter(|value| *value >= 0) else {
            return;
        };
        let Some(placed) = self.place(motion, Span::default()) else {
            return;
        };
        let per_value = usize::from(cells_per_value.max(1));
        let logical = value as usize * per_value + self.cycle_index(source, per_value);
        if let Some(cell) = self.cell(source, logical) {
            self.push_cell(out, &placed, &cell);
        }
    }

    pub(super) fn draw_image_set(
        &self,
        motion: &Motion,
        sources: Span,
        value: ExprRef,
        out: &mut SpriteList,
    ) {
        let Some(choice) = self.eval(value).as_i32().filter(|value| *value >= 0) else {
            return;
        };
        let Some(source) = sources.get(&self.skin.sources).get(choice as usize) else {
            return;
        };
        self.draw_sprite(motion, source, Span::default(), out);
    }
}
