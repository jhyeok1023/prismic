//! 부품 하나의 한 시점 위치 계산(docs/skin-format.md 7.8절 순서)과 그림 소스 → 텍스처 좌표.

use prismic_pskin::expr::{self, Slot};
use prismic_pskin::model::{
    AfterEnd, Blend, Channel, CompiledSkin, ExprRef, Fit, Keyframe, Media, Motion, Source, Span,
    Track, TrackAxis, TrackKey, Transform,
};
use prismic_pskin::names::TimerId;
use prismic_skin::StretchType;

use super::timeline::{FrameValues, Timeline};
use super::{ImageSlot, NativeSource, OffsetValue};
use crate::affine::Affine;
use crate::result_graph::stretch_rect;
use crate::sprites::{SpriteBlend, SpriteList, SpriteQuad};

/// 그릴 준비가 끝난 부품. `rect`는 변형(7.5절)을 걸기 전이다.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placed {
    pub(super) rect: [f32; 4],
    pub(super) color: [f32; 4],
    angle_deg: f32,
    transform: Transform,
    pivot: [f32; 2],
    pub(super) blend: SpriteBlend,
    pub(super) fit: Fit,
}

impl Placed {
    pub(super) fn with_rect(self, rect: [f32; 4]) -> Self {
        Self { rect, ..self }
    }

    /// `move-x`·`move-y`를 `rect`에 합친다. 그려지는 자리는 같다.
    pub(super) fn with_move_in_rect(mut self) -> Self {
        self.rect[0] += std::mem::take(&mut self.transform.move_x);
        self.rect[1] += std::mem::take(&mut self.transform.move_y);
        self
    }

    /// 자리(x, y)만 `other` 쪽으로 `rate`만큼 옮긴다.
    pub(super) fn moved_toward(mut self, other: &Self, rate: f32) -> Self {
        for axis in 0..2 {
            self.rect[axis] = lerp(self.rect[axis], other.rect[axis], rate);
        }
        self
    }

    /// 자리·크기·색·각도·배율을 `other`와 `rate`만큼 섞는다. `pivot`·`blend`·`fit`은 그대로다.
    pub(super) fn mixed_with(mut self, other: &Self, rate: f32) -> Self {
        self.rect = lerp4(self.rect, other.rect, rate);
        self.color = lerp4(self.color, other.color, rate);
        self.angle_deg = lerp(self.angle_deg, other.angle_deg, rate);
        let (from, to) = (self.transform, other.transform);
        self.transform = Transform {
            scale: lerp(from.scale, to.scale, rate),
            scale_x: lerp(from.scale_x, to.scale_x, rate),
            scale_y: lerp(from.scale_y, to.scale_y, rate),
            rotate_deg: lerp(from.rotate_deg, to.rotate_deg, rate),
            move_x: lerp(from.move_x, to.move_x, rate),
            move_y: lerp(from.move_y, to.move_y, rate),
            shear_x: lerp(from.shear_x, to.shear_x, rate),
            shear_y: lerp(from.shear_y, to.shear_y, rate),
        };
        self
    }

    /// 7.5절 변형. `block`의 `pivot` 지점이 중심이다.
    /// 숫자·글자처럼 스프라이트 여럿이 한 부품일 때 `block`은 부품 전체를 감싸는 사각형이다.
    pub(super) fn transform_of(&self, block: [f32; 4]) -> Affine {
        let transform = &self.transform;
        let pivot = [
            block[0] + block[2] * self.pivot[0],
            block[1] + block[3] * self.pivot[1],
        ];
        Affine::scale(
            transform.scale * transform.scale_x,
            transform.scale * transform.scale_y,
        )
        .then(&Affine::shear(transform.shear_x, transform.shear_y))
        .then(&Affine::rotation_deg(self.angle_deg + transform.rotate_deg))
        .around(pivot)
        .then(&Affine::translation([transform.move_x, transform.move_y]))
    }
}

/// 한 프레임을 그리는 동안 읽기만 하는 것들.
pub(super) struct Ctx<'a> {
    pub(super) skin: &'a CompiledSkin,
    images: &'a [ImageSlot],
    timeline: &'a Timeline,
    pub(super) source: &'a dyn NativeSource,
    /// 스킨 1px이 차지하는 화면 px 수.
    pub(super) screen_scale: f32,
}

/// 소스 칸 하나를 그릴 때 필요한 값.
#[derive(Debug, Clone, Copy)]
pub(super) struct Cell {
    /// 스프라이트에 쓸 텍스처 번호.
    pub(super) image: usize,
    pub(super) uv: [f32; 4],
    pub(super) size_px: [f32; 2],
}

impl<'a> Ctx<'a> {
    pub(super) fn new(
        skin: &'a CompiledSkin,
        images: &'a [ImageSlot],
        timeline: &'a Timeline,
        source: &'a dyn NativeSource,
        screen_scale: f32,
    ) -> Self {
        Self {
            skin,
            images,
            timeline,
            source,
            screen_scale,
        }
    }

    pub(super) fn eval(&self, expr: ExprRef) -> Slot {
        let values = FrameValues {
            source: self.source,
            timers: &self.timeline.timers,
        };
        expr::eval(self.skin.expr(expr), &values)
    }

    pub(super) fn now_ns(&self) -> i64 {
        self.timeline.now_ns()
    }

    pub(super) fn timer_ms(&self, id: TimerId) -> Option<f32> {
        self.timeline.elapsed_ms(id)
    }

    pub(super) fn offset_sum(&self, spans: [Span; 2]) -> OffsetValue {
        let mut sum = OffsetValue::default();
        for span in spans {
            for id in span.get(&self.skin.offset_refs) {
                let value = self.source.offset(*id);
                sum.x_px += value.x_px;
                sum.up_px += value.up_px;
                sum.w_px += value.w_px;
                sum.h_px += value.h_px;
                sum.alpha += value.alpha;
                sum.angle_deg += value.angle_deg;
            }
        }
        sum
    }

    /// 그리지 않을 때(조건 거짓, 타이머 꺼짐, 첫 키프레임 전, `hide`가 끝남)는 `None`.
    /// `extra_offsets`는 부품 자신의 오프셋에 더 얹을 오프셋이다(판정 문자 묶음 오프셋).
    pub(super) fn place(&self, motion: &Motion, extra_offsets: Span) -> Option<Placed> {
        if let Some(condition) = motion.show_when
            && !self.eval(condition).is_true()
        {
            return None;
        }
        let elapsed_ms = self.timer_ms(motion.timer)?;
        let keys = motion.keys.get(&self.skin.keys);
        let (first, last) = (keys.first()?, keys.last()?);
        if elapsed_ms < first.at_ms as f32 {
            return None;
        }
        let time_ms = wrap_time(
            elapsed_ms,
            first.at_ms as f32,
            last.at_ms as f32,
            motion.after_end,
        )?;
        let (rect, color, angle_deg) = sample_keys(keys, time_ms);
        let mut placed = Placed {
            rect,
            color,
            angle_deg,
            transform: motion.transform,
            pivot: motion.pivot,
            blend: match motion.blend {
                Blend::Alpha => SpriteBlend::Alpha,
                Blend::Add => SpriteBlend::Additive,
            },
            fit: motion.fit,
        };
        for track in motion.tracks.get(&self.skin.tracks) {
            let (channel, value) = self.sample_track(track)?;
            placed.set(channel, value);
        }
        for physics in motion.physics.get(&self.skin.physics) {
            let value = self.timeline.physics[usize::from(physics.slot)].value;
            placed.set(physics.channel, [value, 0.0, 0.0, 0.0]);
        }
        if !motion.offsets.get(&self.skin.offset_refs).is_empty()
            || !extra_offsets.get(&self.skin.offset_refs).is_empty()
        {
            let offset = self.offset_sum([motion.offsets, extra_offsets]);
            placed.rect[0] += offset.x_px - offset.w_px / 2.0;
            placed.rect[1] -= offset.up_px + offset.h_px / 2.0;
            placed.rect[2] += offset.w_px;
            placed.rect[3] += offset.h_px;
            placed.angle_deg += offset.angle_deg;
            placed.color[3] = (placed.color[3] + offset.alpha).clamp(0.0, 1.0);
        }
        Some(placed)
    }

    /// 트랙 값. 트랙이 `hide`로 끝나 부품을 숨겨야 하면 `None`.
    fn sample_track(&self, track: &Track) -> Option<(Channel, [f32; 4])> {
        let keys = track.keys.get(&self.skin.track_keys);
        let first = keys.first()?;
        let last = keys.last()?;
        let axis = match track.axis {
            TrackAxis::Timer(timer) => match self.timer_ms(timer) {
                Some(elapsed_ms) if elapsed_ms >= first.at => {
                    wrap_time(elapsed_ms, first.at, last.at, track.after_end)?
                }
                _ => first.at,
            },
            TrackAxis::Input(expr) => self.eval(expr).as_f32().unwrap_or(first.at),
        };
        Some((track.channel, sample_track_keys(keys, axis)))
    }

    /// 소스의 칸 수. `cells`가 있으면 그 목록의 길이다.
    pub(super) fn logical_count(&self, source: &Source) -> usize {
        match source.cells.len {
            0 => usize::from(source.cols) * usize::from(source.rows),
            len => len as usize,
        }
    }

    /// `cycle_ms` 동안 `count`개를 한 바퀴 도는 지금의 번호. 타이머가 꺼져 있으면 0이다.
    pub(super) fn cycle_index(&self, source: &Source, count: usize) -> usize {
        if source.cycle_ms <= 0 || count <= 1 {
            return 0;
        }
        let Some(elapsed_ms) = self.timer_ms(source.cycle_timer) else {
            return 0;
        };
        let cycle_ms = i64::from(source.cycle_ms);
        (((elapsed_ms as i64).rem_euclid(cycle_ms) * count as i64) / cycle_ms) as usize
    }

    /// `logical`번째 칸(`cells`가 있으면 그 목록 기준)의 텍스처 좌표. 이미지 크기를 모르거나 범위 밖이면 `None`.
    pub(super) fn cell(&self, source: &Source, logical: usize) -> Option<Cell> {
        let grid = match source.cells.len {
            0 => logical,
            _ => usize::from(*source.cells.get(&self.skin.cells).get(logical)?),
        };
        let (cols, rows) = (usize::from(source.cols), usize::from(source.rows));
        if grid >= cols * rows {
            return None;
        }
        let image = match source.media {
            Media::Image(index) => usize::from(index),
            Media::Video(index) => self.skin.images.len() + usize::from(index),
        };
        let ImageSlot { size_px, texture } = *self.images.get(image)?;
        let [image_w, image_h] = size_px?;
        let [image_w, image_h] = [image_w as f32, image_h as f32];
        let [rect_x, rect_y, rect_w, rect_h] = source.rect.unwrap_or([0.0, 0.0, image_w, image_h]);
        let (cell_w, cell_h) = (rect_w / cols as f32, rect_h / rows as f32);
        let x = rect_x + (grid % cols) as f32 * cell_w;
        let y = rect_y + (grid / cols) as f32 * cell_h;
        Some(Cell {
            image: texture,
            uv: [
                x / image_w,
                y / image_h,
                (x + cell_w) / image_w,
                (y + cell_h) / image_h,
            ],
            size_px: [cell_w, cell_h],
        })
    }

    /// 지금 프레임의 칸(애니메이션 반영).
    pub(super) fn current_cell(&self, source: &Source) -> Option<Cell> {
        self.cell(source, self.cycle_index(source, self.logical_count(source)))
    }

    /// 스프라이트 하나를 낸다. 알파가 0 이하면 내지 않는다.
    pub(super) fn push(
        &self,
        out: &mut SpriteList,
        image: usize,
        placed: &Placed,
        block: [f32; 4],
        rect: [f32; 4],
        uv: [f32; 4],
    ) {
        if placed.color[3] <= 0.0 {
            return;
        }
        out.push(
            image,
            placed.blend,
            SpriteQuad {
                rect_px: rect,
                transform: placed.transform_of(block),
                uv,
                color: placed.color,
            },
        );
    }

    /// 칸 하나를 `placed.rect`에 `fit`대로 맞춰 낸다.
    pub(super) fn push_cell(&self, out: &mut SpriteList, placed: &Placed, cell: &Cell) {
        let (rect, uv) = stretch_rect(stretch_of(placed.fit), placed.rect, cell.size_px, cell.uv);
        self.push(out, cell.image, placed, placed.rect, rect, uv);
    }
}

impl Placed {
    fn set(&mut self, channel: Channel, value: [f32; 4]) {
        let first = value[0];
        match channel {
            Channel::X => self.rect[0] = first,
            Channel::Y => self.rect[1] = first,
            Channel::W => self.rect[2] = first,
            Channel::H => self.rect[3] = first,
            Channel::Alpha => self.color[3] = first,
            Channel::Angle => self.angle_deg = first,
            // 색 트랙의 알파는 `alpha` 속성이 맡는다.
            Channel::Color => self.color[..3].copy_from_slice(&value[..3]),
            Channel::Scale => self.transform.scale = first,
            Channel::ScaleX => self.transform.scale_x = first,
            Channel::ScaleY => self.transform.scale_y = first,
            Channel::MoveX => self.transform.move_x = first,
            Channel::MoveY => self.transform.move_y = first,
            Channel::Rotate => self.transform.rotate_deg = first,
            Channel::ShearX => self.transform.shear_x = first,
            Channel::ShearY => self.transform.shear_y = first,
        }
    }
}

fn stretch_of(fit: Fit) -> StretchType {
    match fit {
        Fit::Stretch => StretchType::Stretch,
        Fit::Inner => StretchType::FitInner,
        Fit::Outer => StretchType::FitOuter,
        Fit::OuterTrim => StretchType::FitOuterTrimmed,
        Fit::Width => StretchType::FitWidth,
        Fit::WidthTrim => StretchType::FitWidthTrimmed,
        Fit::Height => StretchType::FitHeight,
        Fit::HeightTrim => StretchType::FitHeightTrimmed,
        Fit::NoExpand => StretchType::NoExpanding,
        Fit::NoResize => StretchType::NoResize,
        Fit::NoResizeTrim => StretchType::NoResizeTrimmed,
    }
}

/// 마지막 키프레임 뒤의 시각을 `after_end`대로 바꾼다. `None`이면 숨긴다. 첫 키프레임 전은 부르는 쪽이 거른다.
fn wrap_time(elapsed_ms: f32, first_ms: f32, last_ms: f32, after_end: AfterEnd) -> Option<f32> {
    match after_end {
        AfterEnd::Hold => Some(elapsed_ms.min(last_ms)),
        AfterEnd::Hide => (elapsed_ms <= last_ms).then_some(elapsed_ms),
        AfterEnd::Loop { from_ms } => {
            let from_ms = (from_ms as f32).max(first_ms);
            if last_ms > from_ms && elapsed_ms > from_ms {
                Some((elapsed_ms - from_ms) % (last_ms - from_ms) + from_ms)
            } else {
                Some(elapsed_ms)
            }
        }
    }
}

fn sample_keys(keys: &[Keyframe], time_ms: f32) -> ([f32; 4], [f32; 4], f32) {
    let index = keys
        .partition_point(|key| key.at_ms as f32 <= time_ms)
        .saturating_sub(1);
    let from = &keys[index];
    match keys.get(index + 1) {
        Some(to) if to.at_ms > from.at_ms => {
            let span_ms = (to.at_ms - from.at_ms) as f32;
            let rate = from.ease.apply((time_ms - from.at_ms as f32) / span_ms);
            (
                lerp4(from.rect, to.rect, rate),
                lerp4(from.color, to.color, rate),
                lerp(from.angle_deg, to.angle_deg, rate),
            )
        }
        _ => (from.rect, from.color, from.angle_deg),
    }
}

fn sample_track_keys(keys: &[TrackKey], axis: f32) -> [f32; 4] {
    let index = keys.partition_point(|key| key.at <= axis).saturating_sub(1);
    let from = &keys[index];
    match keys.get(index + 1) {
        Some(to) if to.at > from.at => {
            let rate = from.ease.apply((axis - from.at) / (to.at - from.at));
            lerp4(from.value, to.value, rate)
        }
        _ => from.value,
    }
}

fn lerp(from: f32, to: f32, rate: f32) -> f32 {
    from + (to - from) * rate
}

fn lerp4(from: [f32; 4], to: [f32; 4], rate: f32) -> [f32; 4] {
    std::array::from_fn(|index| lerp(from[index], to[index], rate))
}
