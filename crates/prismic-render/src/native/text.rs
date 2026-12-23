//! 글자 부품. 글리프는 화면 픽셀 크기로 만들고 스킨 좌표로 줄여 놓는다
//! (docs/adr/0041-native-skin-groups-shapes-and-events.md).

use prismic_pskin::model::{Align, Channel, Motion, Part, Span, TextPart, TextValue};

use super::place::{Ctx, Placed};
use crate::affine::Affine;
use crate::skin_parts::SystemFont;
use crate::sprites::{SpriteList, WHITE};

impl Ctx<'_> {
    /// 시스템 폰트로 그린다. 스킨 글꼴(`FontDef`)의 글리프 표는 아직 읽지 않는다.
    pub(super) fn draw_text(
        &self,
        text: &TextPart,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        let content = self.text_content(text);
        if content.is_empty() {
            return;
        }
        if let Some(placed) = self.place(&text.motion, Span::default()) {
            let tallest_px = self.tallest_px(&text.motion);
            self.draw_placed_text(content, text.align, &placed, tallest_px, system, out);
        }
    }

    /// `tallest_px`는 글리프를 만들 높이다(`Ctx::tallest_px`).
    pub(super) fn draw_placed_text(
        &self,
        content: &str,
        align: Align,
        placed: &Placed,
        tallest_px: f32,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        let [x, y, width_px, height_px] = placed.rect;
        if placed.color[3] <= 0.0 || height_px <= 0.0 || tallest_px <= 0.0 {
            return;
        }
        let glyph_px = self.glyph_px(tallest_px);
        // 아래 `*_glyph_px` 길이에 곱하면 스킨 px이 된다.
        let glyph_to_skin = height_px / tallest_px / self.screen_scale;
        let mut total_glyph_px = 0.0;
        for ch in content.chars() {
            total_glyph_px += system.advance_px(ch, glyph_px);
        }
        if total_glyph_px <= 0.0 {
            return;
        }
        let total_px = total_glyph_px * glyph_to_skin;
        let x_scale = if total_px > width_px {
            (width_px / total_px).max(0.0)
        } else {
            1.0
        };
        let drawn_px = total_px * x_scale;
        let left_px = match align {
            Align::Left => x,
            Align::Center => x - drawn_px / 2.0,
            Align::Right => x - drawn_px,
        };
        let to_parent = Affine::scale(glyph_to_skin, glyph_to_skin)
            .then(&Affine::translation([left_px, y]))
            .then(&placed.transform_of([left_px, y, drawn_px, height_px]));
        // 시스템 폰트가 글자 스프라이트를 직접 넣으므로 크기와 변형은 그룹으로 건다.
        let outer = out.enter_group(&to_parent, WHITE);
        out.snap_group_to_screen(self.screen_scale);
        let mut pen_glyph_px = 0.0;
        for ch in content.chars() {
            system.draw_char(
                ch,
                [pen_glyph_px, 0.0],
                glyph_px,
                x_scale,
                placed.color,
                out,
            );
            pen_glyph_px += system.advance_px(ch, glyph_px) * x_scale;
        }
        out.leave_group(outer);
    }

    /// 움직이는 동안 글자가 가장 높을 때의 높이. 이 높이로 글리프를 한 번만 만들어, 높이가 애니메이션해도
    /// 지나가는 크기마다 만들지 않는다. `spring`·`follow`·`tween`이 어디까지 갈지는 알 수 없어 `key`의 높이만 본다.
    pub(super) fn tallest_px(&self, motion: &Motion) -> f32 {
        let height_track = motion
            .tracks
            .get(&self.skin.tracks)
            .iter()
            .find(|track| track.channel == Channel::H);
        let tallest_key_px = match height_track {
            Some(track) => track
                .keys
                .get(&self.skin.track_keys)
                .iter()
                .map(|key| key.value[0])
                .fold(0.0, f32::max),
            None => motion
                .keys
                .get(&self.skin.keys)
                .iter()
                .map(|key| key.rect[3])
                .fold(0.0, f32::max),
        };
        tallest_key_px + self.offset_sum([motion.offsets, Span::default()]).h_px
    }

    pub(super) fn prewarm_text(&self, system: &mut dyn SystemFont) {
        let mut discarded = SpriteList::with_capacity(1);
        for part in self.skin.walk_parts() {
            let Part::Text(text) = part else {
                continue;
            };
            let glyph_px = self.glyph_px(self.tallest_px(&text.motion));
            for ch in self.text_content(text).chars() {
                discarded.clear();
                system.draw_char(ch, [0.0; 2], glyph_px, 1.0, WHITE, &mut discarded);
            }
        }
    }

    fn text_content<'t>(&'t self, text: &'t TextPart) -> &'t str {
        match &text.value {
            TextValue::Prop(id) => self.source.text(*id),
            TextValue::Literal(literal) => literal,
        }
    }

    /// 스킨 좌표 높이에 맞는 글리프 크기(화면 px).
    fn glyph_px(&self, height_px: f32) -> u16 {
        (height_px * self.screen_scale)
            .round()
            .clamp(1.0, f32::from(u16::MAX)) as u16
    }
}
