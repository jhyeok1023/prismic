//! LR2 스킨 오브젝트를 시각에 맞춰 스프라이트로 바꾼다. DST 해석은 beatoraja `SkinObject`와 같다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinObject.java

use prismic_bms::Note;
use prismic_skin::{
    ComboNumber, Destination, DrawTable, Element, GrooveGauge, HiddenCover, JUDGMENT_KIND_COUNT,
    Lr2Font, NoteChartKind, NowJudge, NumberAlign, PlaySkin, SkinObject, SkinOffset, Slider,
    SliderDirection, StretchType,
};

use crate::bga::BgaState;
use crate::layout::{
    ImageSize, NoteLayout, NoteProgress, Sprite, SpriteBlend, SpriteInstance, SpriteList,
    image_sizes,
};
use crate::result_graph::{
    BpmChartDraw, BpmGraph, ImageIndexDraw, NoteChartDraw, NoteColumn, StretchedImageDraw,
    TIMING_WINDOW_COUNT, TimingChartDraw, TimingHistory,
};
use crate::skin_parts::{BarGraphDraw, NumberDraw, SystemFont, TextContext, TextDraw};
use crate::skin_state::{SkinClock, SkinState};

/// DST `center` 번호별 회전 중심(가로 비율, 위에서 잰 세로 비율). beatoraja `CENTERX`/`CENTERY`는
/// 아래에서 잰 값이라 세로를 뒤집었다.
const CENTER_X_RATIO: [f32; 10] = [0.5, 0.0, 0.5, 1.0, 0.0, 0.5, 1.0, 0.0, 0.5, 1.0];
const CENTER_Y_RATIO_FROM_TOP: [f32; 10] = [0.5, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.0, 0.0, 0.0];
const LR2_ADDITIVE_BLEND: i32 = 2;
/// DST `loop`가 이 값이면 마지막 키프레임 뒤에 숨긴다.
const LOOP_HIDE_AFTER_END: i32 = -1;
const ACCEL_EASE_IN: i32 = 1;
const ACCEL_EASE_OUT: i32 = 2;
/// 보간하지 않고 앞 키프레임 값을 그대로 쓴다.
const ACCEL_STEP: i32 = 3;
const COLOR_MAX: f32 = 255.0;
const NANOS_PER_MILLI: i64 = 1_000_000;
/// `prewarm_text`가 버리는 스프라이트를 담을 크기. 넘치면 버려질 뿐 글리프는 만들어진다.
const PREWARM_SPRITE_CAPACITY: usize = 256;

/// 콤보 숫자 칸 수의 상한. `u32` 콤보는 10자리면 충분하고, 스킨이 더 큰 자릿수를 주면 앞쪽은 빈칸이다.
const MAX_NUMBER_DIGITS: usize = 16;
const DIGIT_CELLS: i32 = 10;
/// 콤보 숫자는 PGREAT, GREAT, GOOD일 때만 그린다(beatoraja `SkinJudge.prepare`의 `judgenow < 3`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/SkinJudge.java
const COMBO_KIND_COUNT: usize = 3;

// 그루브 게이지 해석은 beatoraja `LR2SkinCSVLoader`(SRC/DST_GROOVEGAUGE)와 `SkinGauge`를 따른다.
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/SkinGauge.java
/// `add_x`·`add_y`는 칸 50개 기준 한 칸 크기다(칸 수와 상관없이 50을 곱한다).
const GAUGE_ADD_UNITS: i32 = 50;
const DEFAULT_GAUGE_PARTS: i32 = 50;
const DEFAULT_GAUGE_ANIMATION_RANGE: i32 = 3;
const DEFAULT_GAUGE_ANIMATION_CYCLE_MS: i32 = 33;
/// 한 프레임의 칸: 켜진 빨강, 켜진 파랑, 꺼진 빨강, 꺼진 파랑(+ 깜빡임 타입은 빛나는 빨강·파랑).
const GAUGE_CELLS: i64 = 4;
const GAUGE_EX_CELLS: i64 = 8;
const GAUGE_FLICKER_CELLS: i64 = 6;
const GAUGE_EX_FLICKER_CELLS: i64 = 12;
const GAUGE_LIT_CELL: i64 = 0;
const GAUGE_UNLIT_CELL: i64 = 2;
const GAUGE_FLICKER_GLOW_CELL: i64 = 4;
const GAUGE_EX_FLICKER_GLOW_CELL: i64 = 8;
const GAUGE_RANDOM_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GaugeAnimation {
    Random,
    Increase,
    Decrease,
    Flicker,
}

impl GaugeAnimation {
    fn from_lr2(value: i32) -> Self {
        match value {
            1 => Self::Increase,
            2 => Self::Decrease,
            3 => Self::Flicker,
            _ => Self::Random,
        }
    }
}

/// 한 시점의 DST 값.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub(crate) rect_px: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) angle_deg: f32,
}

/// DST에 더하는 값(beatoraja `SkinOffset`). `up_px`는 위쪽이 양수이고, `w_px`·`h_px`만큼 가운데를 기준으로 키운다.
/// `alpha`는 0~1 알파에 더한다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct DstOffset {
    pub(crate) x_px: f32,
    pub(crate) up_px: f32,
    pub(crate) w_px: f32,
    pub(crate) h_px: f32,
    pub(crate) angle_deg: f32,
    pub(crate) alpha: f32,
}

impl DstOffset {
    pub(crate) fn from_skin(offset: SkinOffset) -> Self {
        Self {
            x_px: offset.x as f32,
            up_px: offset.y as f32,
            w_px: offset.w as f32,
            h_px: offset.h as f32,
            angle_deg: offset.r as f32,
            alpha: offset.a as f32 / COLOR_MAX,
        }
    }

    pub(crate) fn plus(self, other: Self) -> Self {
        Self {
            x_px: self.x_px + other.x_px,
            up_px: self.up_px + other.up_px,
            w_px: self.w_px + other.w_px,
            h_px: self.h_px + other.h_px,
            angle_deg: self.angle_deg + other.angle_deg,
            alpha: self.alpha + other.alpha,
        }
    }
}

/// SRC 하나와 그 DST 움직임.
#[derive(Debug, Clone)]
pub(crate) struct Animated {
    pub(crate) sprite: Sprite,
    pub(crate) motion: Motion,
}

/// 오브젝트를 그릴 조건. `ops`가 모두 참이고 `table`이 있으면 그것도 참이어야 한다.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DrawGate<'a> {
    ops: &'a [i32],
    table: Option<DrawTable>,
}

impl<'a> DrawGate<'a> {
    pub(crate) fn new(ops: &'a [i32], table: Option<DrawTable>) -> Self {
        Self { ops, table }
    }
}

/// 정렬된 DST 키프레임. 대표값(타이머, loop 등)은 0이 아닌 첫 키프레임 값을 쓴다
/// (beatoraja `SkinObject.setDestination`).
#[derive(Debug, Clone)]
pub(crate) struct Motion {
    keyframes: Vec<Destination>,
    timer: i32,
    loop_ms: i32,
    accel: i32,
    blend: SpriteBlend,
    center_ratio: [f32; 2],
    draw_ops: Vec<i32>,
    draw_table: Option<DrawTable>,
    offset_ids: Vec<i32>,
    /// 참이면 오프셋의 위치(x, y)는 더하지 않고 크기만 더한다. 다른 오브젝트 기준으로 놓이는 오브젝트(콤보 숫자)가
    /// 기준 오브젝트의 오프셋 이동을 이미 물려받기 때문이다(beatoraja `SkinObject.applyOffsets`의 relative).
    relative: bool,
}

impl Animated {
    pub(crate) fn new(element: &Element, sizes: &[ImageSize]) -> Option<Self> {
        let keyframes = element
            .keyframes
            .iter()
            .map(|keyframe| normalized(*keyframe))
            .collect();
        Self::with_keyframes(element, keyframes, sizes)
    }

    pub(crate) fn with_keyframes(
        element: &Element,
        keyframes: Vec<Destination>,
        sizes: &[ImageSize],
    ) -> Option<Self> {
        let sprite = Sprite::resolve(Some(element.source), sizes)?;
        let motion = Motion::new(
            keyframes,
            DrawGate::new(&element.draw_ops, element.draw_table),
            &element.offset_ids,
        )?;
        Some(Self { sprite, motion })
    }

    pub(crate) fn place(&self, state: &dyn SkinClock, now_ns: i64) -> Option<Placement> {
        self.motion.place(state, now_ns)
    }
}

impl Motion {
    /// 키프레임이 없으면 `None`. 음수 폭·높이는 `normalized`로 미리 바꿔 둬야 한다.
    /// `offset_ids`는 그릴 때 `SkinClock::offset`으로 값을 물어 DST에 더할 오프셋 번호다.
    pub(crate) fn new(
        mut keyframes: Vec<Destination>,
        draw: DrawGate<'_>,
        offset_ids: &[i32],
    ) -> Option<Self> {
        if keyframes.is_empty() {
            return None;
        }
        // 같은 시각이면 먼저 나온 키프레임이 앞에 온다(안정 정렬).
        keyframes.sort_by_key(|keyframe| keyframe.time_ms);
        let first_nonzero = |value: fn(&Destination) -> i32| {
            keyframes.iter().map(value).find(|&v| v != 0).unwrap_or(0)
        };
        let center = keyframes
            .iter()
            .map(|keyframe| keyframe.center)
            .find(|&center| center != 0 && (0..CENTER_X_RATIO.len() as i32).contains(&center))
            .unwrap_or(0) as usize;
        let blend = match first_nonzero(|keyframe| keyframe.blend) {
            LR2_ADDITIVE_BLEND => SpriteBlend::Additive,
            _ => SpriteBlend::Alpha,
        };
        Some(Self {
            timer: keyframes
                .iter()
                .map(|keyframe| keyframe.timer)
                .find(|&timer| timer > 0)
                .unwrap_or(0),
            loop_ms: first_nonzero(|keyframe| keyframe.loop_ms),
            accel: first_nonzero(|keyframe| keyframe.accel),
            blend,
            center_ratio: [CENTER_X_RATIO[center], CENTER_Y_RATIO_FROM_TOP[center]],
            draw_ops: draw.ops.to_vec(),
            draw_table: draw.table,
            offset_ids: offset_ids.to_vec(),
            relative: false,
            keyframes,
        })
    }

    pub(crate) fn set_relative(&mut self) {
        self.relative = true;
    }

    /// `offset_ids` 값의 합.
    pub(crate) fn offset(&self, clock: &dyn SkinClock) -> DstOffset {
        self.offset_ids
            .iter()
            .fold(DstOffset::default(), |sum, &id| sum.plus(clock.offset(id)))
    }

    pub(crate) fn blend(&self) -> SpriteBlend {
        self.blend
    }

    pub(crate) fn timer(&self) -> i32 {
        self.timer
    }

    /// 키프레임마다의 DST 높이(px).
    pub(crate) fn heights_px(&self) -> impl Iterator<Item = f32> + '_ {
        self.keyframes.iter().map(|keyframe| keyframe.h as f32)
    }

    /// 그리지 않는 시점(조건이 거짓, 타이머가 꺼짐, 첫 키프레임 전, loop -1인데 끝난 뒤)이면 `None`.
    pub(crate) fn place(&self, state: &dyn SkinClock, now_ns: i64) -> Option<Placement> {
        if !self.draw_ops.iter().all(|&op| state.op(op)) {
            return None;
        }
        if let Some(table) = &self.draw_table
            && !table.eval(|op| state.op(op))
        {
            return None;
        }
        let mut time_ms = state.timer_ms(self.timer, now_ns)?;
        let first = self.keyframes.first()?;
        let last = self.keyframes.last()?;
        let start_ms = i64::from(first.time_ms);
        let end_ms = i64::from(last.time_ms);
        let loop_ms = i64::from(self.loop_ms);
        if self.loop_ms == LOOP_HIDE_AFTER_END {
            if time_ms > end_ms {
                return None;
            }
        } else if end_ms > 0 && time_ms > loop_ms && loop_ms < end_ms {
            time_ms = (time_ms - loop_ms) % (end_ms - loop_ms) + loop_ms;
        }
        if time_ms < start_ms {
            return None;
        }
        let index = self
            .keyframes
            .partition_point(|keyframe| i64::from(keyframe.time_ms) <= time_ms)
            .saturating_sub(1);
        let from = &self.keyframes[index];
        let rate = match self.keyframes.get(index + 1) {
            Some(to) if self.accel != ACCEL_STEP && to.time_ms > from.time_ms => {
                let linear =
                    (time_ms - i64::from(from.time_ms)) as f32 / (to.time_ms - from.time_ms) as f32;
                let rate = match self.accel {
                    ACCEL_EASE_IN => linear * linear,
                    ACCEL_EASE_OUT => 1.0 - (linear - 1.0) * (linear - 1.0),
                    _ => linear,
                };
                Some((to, rate))
            }
            _ => None,
        };
        let lerp = |a: i32, b: Option<(&Destination, f32)>, pick: fn(&Destination) -> i32| match b {
            Some((to, rate)) => a as f32 + (pick(to) - a) as f32 * rate,
            None => a as f32,
        };
        let mut rect_px = [
            lerp(from.x, rate, |k| k.x),
            lerp(from.y, rate, |k| k.y),
            lerp(from.w, rate, |k| k.w),
            lerp(from.h, rate, |k| k.h),
        ];
        let mut alpha = lerp(from.a, rate, |k| k.a) / COLOR_MAX;
        let mut angle_deg = lerp(from.angle, rate, |k| k.angle);
        if !self.offset_ids.is_empty() {
            // beatoraja `SkinObject.applyOffsets`(크기는 가운데 기준으로 키운다)와 `prepareColor`·`prepareAngle`.
            let offset = self.offset(state);
            if !self.relative {
                rect_px[0] += offset.x_px - offset.w_px / 2.0;
                rect_px[1] -= offset.up_px + offset.h_px / 2.0;
            }
            rect_px[2] += offset.w_px;
            rect_px[3] += offset.h_px;
            angle_deg += offset.angle_deg;
            alpha = (alpha + offset.alpha).clamp(0.0, 1.0);
        }
        Some(Placement {
            rect_px,
            color: [
                lerp(from.r, rate, |k| k.r) / COLOR_MAX,
                lerp(from.g, rate, |k| k.g) / COLOR_MAX,
                lerp(from.b, rate, |k| k.b) / COLOR_MAX,
                alpha,
            ],
            angle_deg,
        })
    }
}

impl Animated {
    /// SRC 애니메이션 프레임. `cycle_ms` 동안 `frame_count`개를 돈다. SRC 타이머가 꺼져 있으면 첫 프레임이다
    /// (beatoraja `SkinSourceImage.getImageIndex`).
    pub(crate) fn source_frame(&self, state: &dyn SkinClock, now_ns: i64, frame_count: i64) -> i64 {
        let cycle_ms = i64::from(self.sprite.source.cycle_ms);
        if cycle_ms <= 0 || frame_count <= 1 {
            return 0;
        }
        match state.timer_ms(self.sprite.source.timer, now_ns) {
            Some(elapsed_ms) if elapsed_ms >= 0 => {
                elapsed_ms * frame_count / cycle_ms % frame_count
            }
            _ => 0,
        }
    }

    pub(crate) fn push(
        &self,
        placement: &Placement,
        rect_px: [f32; 4],
        cell: i64,
        out: &mut SpriteList,
    ) {
        self.push_with_alpha(placement, rect_px, cell, placement.color[3], out);
    }

    pub(crate) fn push_with_alpha(
        &self,
        placement: &Placement,
        rect_px: [f32; 4],
        cell: i64,
        alpha: f32,
        out: &mut SpriteList,
    ) {
        self.push_uv(placement, rect_px, self.sprite.cell_uv(cell), alpha, out);
    }

    /// `uv`는 `[u0, v0, u1, v1]`이고 `v0`이 DST 위쪽에 붙는다. `v0 > v1`이면 위아래가 뒤집힌다.
    pub(crate) fn push_uv(
        &self,
        placement: &Placement,
        rect_px: [f32; 4],
        uv: [f32; 4],
        alpha: f32,
        out: &mut SpriteList,
    ) {
        if alpha <= 0.0 {
            return;
        }
        let [x, y, w, h] = rect_px;
        let pivot_x_px = x + w * self.motion.center_ratio[0];
        let pivot_y_px = y + h * self.motion.center_ratio[1];
        out.push(
            self.sprite.image,
            self.motion.blend,
            SpriteInstance {
                dst_px: rect_px,
                uv,
                color: [
                    placement.color[0],
                    placement.color[1],
                    placement.color[2],
                    alpha,
                ],
                rotation: [
                    placement.angle_deg.to_radians(),
                    pivot_x_px,
                    pivot_y_px,
                    0.0,
                ],
            },
        );
    }

    /// 이미지 하나: SRC 전체 칸을 애니메이션 프레임으로 돈다.
    pub(crate) fn draw_image(&self, state: &dyn SkinClock, now_ns: i64, out: &mut SpriteList) {
        let Some(placement) = self.place(state, now_ns) else {
            return;
        };
        let cell = self.source_frame(state, now_ns, self.sprite.cell_count());
        self.push(&placement, placement.rect_px, cell, out);
    }
}

/// 음수 폭·높이는 반대쪽 모서리 기준으로 바꾼다(beatoraja `LR2SkinCSVLoader` DST_IMAGE).
pub(crate) fn normalized(mut keyframe: Destination) -> Destination {
    if keyframe.w < 0 {
        keyframe.x += keyframe.w;
        keyframe.w = -keyframe.w;
    }
    if keyframe.h < 0 {
        keyframe.y += keyframe.h;
        keyframe.h = -keyframe.h;
    }
    keyframe
}

fn normalized_rect([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
    let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
    [x, y, w, h]
}

#[derive(Debug, Clone)]
struct ComboDraw {
    animated: Animated,
    digits: usize,
    align: NumberAlign,
    space_px: f32,
}

impl ComboDraw {
    /// 한 행이 숫자 0~9인 SRC만 그릴 수 있다.
    fn new(combo: &ComboNumber, sizes: &[ImageSize]) -> Option<Self> {
        if combo.element.source.div_x < DIGIT_CELLS {
            log::warn!("#SRC_NOWCOMBO_1P needs at least {DIGIT_CELLS} columns; combo not drawn");
            return None;
        }
        let mut animated = Animated::new(&combo.element, sizes)?;
        animated.motion.set_relative();
        Some(Self {
            animated,
            digits: (combo.digits as usize).min(MAX_NUMBER_DIGITS),
            align: combo.align,
            space_px: combo.space_px as f32,
        })
    }

    /// 판정 문자 자리 `judge_rect_px` 기준으로 숫자를 그리고, 그린 숫자 전체 길이(px)를 돌려준다.
    /// 자릿수 배치는 beatoraja `SkinNumber.prepare`(빈칸 채움 없음)와 `LR2PlaySkinLoader.setDstNowCombo`를 따른다.
    fn draw(
        &self,
        state: &SkinState,
        now_ns: i64,
        value: u32,
        judge_rect_px: [f32; 4],
        out: &mut SpriteList,
    ) -> f32 {
        let Some(placement) = self.animated.place(state, now_ns) else {
            return 0.0;
        };
        let mut cells = [None::<u32>; MAX_NUMBER_DIGITS];
        let cells = &mut cells[..self.digits];
        let mut remaining = value;
        let mut blank_count = 0;
        for (position, cell) in cells.iter_mut().enumerate().rev() {
            if remaining > 0 || position == self.digits - 1 {
                *cell = Some(remaining % 10);
            } else {
                blank_count += 1;
            }
            remaining /= 10;
        }
        let [x, y, w, h] = placement.rect_px;
        let step_px = w + self.space_px;
        let shift_px = match self.align {
            NumberAlign::Left => 0.0,
            NumberAlign::Right => step_px * blank_count as f32,
            NumberAlign::Center => step_px * 0.5 * blank_count as f32,
        };
        let centered_offset_px = match self.align {
            NumberAlign::Center => self.digits as f32 * w / 2.0,
            NumberAlign::Left | NumberAlign::Right => 0.0,
        };
        let [judge_x, judge_y, _, judge_h] = judge_rect_px;
        let left_px = judge_x + x - centered_offset_px - shift_px;
        let top_px = judge_y + judge_h + y - h;
        let source = &self.animated.sprite.source;
        let frame_count = i64::from(source.div_y);
        let frame = self.animated.source_frame(state, now_ns, frame_count);
        for (position, digit) in cells.iter().enumerate() {
            if let Some(digit) = digit {
                let cell = frame * i64::from(source.div_x) + i64::from(*digit);
                let rect = [left_px + step_px * position as f32, top_px, w, h];
                self.animated.push(&placement, rect, cell, out);
            }
        }
        step_px * (self.digits - blank_count) as f32
    }
}

#[derive(Debug, Clone)]
struct NowJudgeDraw {
    judgments: [Option<Animated>; JUDGMENT_KIND_COUNT],
    combos: [Option<ComboDraw>; JUDGMENT_KIND_COUNT],
    shift_by_combo: bool,
}

impl NowJudgeDraw {
    fn new(now_judge: &NowJudge, sizes: &[ImageSize]) -> Self {
        Self {
            judgments: std::array::from_fn(|kind| {
                now_judge.judgments[kind]
                    .as_ref()
                    .and_then(|element| Animated::new(element, sizes))
            }),
            combos: std::array::from_fn(|kind| {
                now_judge.combos[kind]
                    .as_ref()
                    .and_then(|combo| ComboDraw::new(combo, sizes))
            }),
            shift_by_combo: now_judge.shift_by_combo,
        }
    }

    /// 콤보 숫자를 먼저 그리고 판정 문자를 그 위에 그린다(beatoraja `SkinJudge.draw`).
    fn draw(&self, state: &SkinState, now_ns: i64, out: &mut SpriteList) {
        let Some(recent) = state.recent_judge() else {
            return;
        };
        let Some(judge) = self.judgments.get(recent.kind).and_then(Option::as_ref) else {
            return;
        };
        let Some(placement) = judge.place(state, now_ns) else {
            return;
        };
        let mut judge_rect_px = placement.rect_px;
        let combo = (recent.kind < COMBO_KIND_COUNT)
            .then(|| self.combos[recent.kind].as_ref())
            .flatten();
        if let Some(combo) = combo {
            let length_px = combo.draw(state, now_ns, recent.combo, judge_rect_px, out);
            if self.shift_by_combo {
                judge_rect_px[0] -= length_px / 2.0;
            }
        }
        let cell = judge.source_frame(state, now_ns, judge.sprite.cell_count());
        judge.push(&placement, judge_rect_px, cell, out);
    }
}

#[derive(Debug, Clone)]
struct GaugeDraw {
    animated: Animated,
    parts: i32,
    animation_kind: GaugeAnimation,
    animation_range: i64,
    animation_cycle_ms: i64,
    cells_per_frame: i64,
    glow_cell: i64,
    animation: i64,
    next_animation_ms: i64,
    random_state: u64,
}

impl GaugeDraw {
    fn new(gauge: &GrooveGauge, sizes: &[ImageSize]) -> Option<Self> {
        let (parts, animation_type, range, cycle_ms) = if gauge.parts == 0 {
            (
                DEFAULT_GAUGE_PARTS,
                0,
                DEFAULT_GAUGE_ANIMATION_RANGE,
                DEFAULT_GAUGE_ANIMATION_CYCLE_MS,
            )
        } else {
            (
                gauge.parts,
                gauge.anim_type,
                gauge.anim_range,
                gauge.anim_cycle_ms,
            )
        };
        if parts <= 0 {
            return None;
        }
        let keyframes = gauge
            .element
            .keyframes
            .iter()
            .map(|keyframe| {
                let mut keyframe = *keyframe;
                if gauge.add_x.abs() >= 1 {
                    keyframe.w = gauge.add_x * GAUGE_ADD_UNITS;
                }
                if gauge.add_y.abs() >= 1 {
                    keyframe.h = gauge.add_y * GAUGE_ADD_UNITS;
                }
                if gauge.add_x < 0 {
                    keyframe.x -= gauge.add_x;
                }
                keyframe
            })
            .collect();
        let animated = Animated::with_keyframes(&gauge.element, keyframes, sizes)?;
        let animation_kind = GaugeAnimation::from_lr2(animation_type);
        let cell_count = animated.sprite.cell_count();
        let flicker_cells = if gauge.ex {
            GAUGE_EX_FLICKER_CELLS
        } else {
            GAUGE_FLICKER_CELLS
        };
        let flicker_layout =
            animation_kind == GaugeAnimation::Flicker && cell_count % flicker_cells == 0;
        let (cells_per_frame, glow_cell) = match (flicker_layout, gauge.ex) {
            (true, false) => (GAUGE_FLICKER_CELLS, GAUGE_FLICKER_GLOW_CELL),
            (true, true) => (GAUGE_EX_FLICKER_CELLS, GAUGE_EX_FLICKER_GLOW_CELL),
            (false, false) => (GAUGE_CELLS, GAUGE_LIT_CELL),
            (false, true) => (GAUGE_EX_CELLS, GAUGE_LIT_CELL),
        };
        if cell_count < cells_per_frame {
            log::warn!("groove gauge source has {cell_count} cells, needs {cells_per_frame}");
            return None;
        }
        Some(Self {
            animated,
            parts,
            animation_kind,
            animation_range: i64::from(range.max(0)),
            animation_cycle_ms: i64::from(cycle_ms.max(1)),
            cells_per_frame,
            glow_cell,
            animation: 0,
            next_animation_ms: i64::MIN,
            random_state: GAUGE_RANDOM_SEED,
        })
    }

    fn next_random(&mut self) -> u64 {
        // xorshift64. 화면 효과용이라 재현성이 필요 없다.
        let mut x = self.random_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.random_state = x;
        x
    }

    fn advance_animation(&mut self, scene_ms: i64) {
        let span = self.animation_range + 1;
        if self.animation_kind == GaugeAnimation::Flicker {
            self.animation = scene_ms.rem_euclid(self.animation_cycle_ms);
            return;
        }
        if self.next_animation_ms >= scene_ms {
            return;
        }
        self.animation = match self.animation_kind {
            GaugeAnimation::Random => (self.next_random() % span as u64) as i64,
            GaugeAnimation::Increase => (self.animation + self.animation_range) % span,
            GaugeAnimation::Decrease | GaugeAnimation::Flicker => (self.animation + 1) % span,
        };
        self.next_animation_ms = scene_ms + self.animation_cycle_ms;
    }

    fn draw(&mut self, state: &SkinState, now_ns: i64, out: &mut SpriteList) {
        let Some(placement) = self.animated.place(state, now_ns) else {
            return;
        };
        self.advance_animation(state.scene_ms(now_ns));
        let (value, scale) = state.gauge();
        let max = scale.max_percent;
        let parts = i64::from(self.parts);
        let lit_parts = if value > 0.0 {
            ((value * parts as f64 / max) as i64).max(1)
        } else {
            0
        };
        let frame_count = self.animated.sprite.cell_count() / self.cells_per_frame;
        let frame = self.animated.source_frame(state, now_ns, frame_count);
        let base_cell = frame * self.cells_per_frame;
        let [x, y, w, h] = placement.rect_px;
        let part_w = w / self.parts as f32;
        for part in 1..=parts {
            let part_top_percent = part as f64 * max / parts as f64;
            let below_clear = i64::from(part_top_percent < scale.clear_percent);
            let state_cell = match self.animation_kind {
                GaugeAnimation::Flicker if lit_parts >= part => GAUGE_LIT_CELL,
                GaugeAnimation::Flicker => GAUGE_UNLIT_CELL,
                _ if lit_parts == part => GAUGE_LIT_CELL,
                _ if lit_parts - self.animation > part => GAUGE_LIT_CELL,
                _ => GAUGE_UNLIT_CELL,
            };
            let rect = normalized_rect([x + part_w * (part - 1) as f32, y, part_w, h]);
            self.animated
                .push(&placement, rect, base_cell + state_cell + below_clear, out);
            if self.animation_kind == GaugeAnimation::Flicker && part == lit_parts {
                let half_cycle = self.animation_cycle_ms as f32 / 2.0 - 1.0;
                let phase = self.animation as f32;
                let glow = if phase < self.animation_cycle_ms as f32 / 2.0 {
                    phase / half_cycle
                } else {
                    (self.animation_cycle_ms as f32 - 1.0 - phase) / half_cycle
                };
                self.animated.push_with_alpha(
                    &placement,
                    rect,
                    base_cell + self.glow_cell + below_clear,
                    placement.color[3] * glow,
                    out,
                );
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SliderDraw {
    animated: Animated,
    direction: SliderDirection,
    range_px: f32,
    value_id: i32,
    number_range: Option<[i32; 2]>,
}

impl SliderDraw {
    pub(crate) fn new(slider: &Slider, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&slider.element, sizes)?,
            direction: slider.direction,
            range_px: slider.range_px as f32,
            value_id: slider.value_id,
            number_range: slider.number_range,
        })
    }

    pub(crate) fn value_id(&self) -> i32 {
        self.value_id
    }

    /// 슬라이더 위치(0~1). `#SRC_SLIDER_REFNUMBER`면 `number`(값 번호의 숫자)를 min~max에서 0~1로 바꾸고,
    /// 아니면 `rate`를 쓴다. 숫자가 없으면 0이다. beatoraja `SkinObject.RateProperty`와 같다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinObject.java
    pub(crate) fn position(
        &self,
        rate: impl FnOnce() -> f32,
        number: impl FnOnce() -> Option<i32>,
    ) -> f32 {
        let Some([min, max]) = self.number_range else {
            return rate();
        };
        let Some(value) = number() else {
            return 0.0;
        };
        let (low, high) = if min <= max { (min, max) } else { (max, min) };
        if high == low {
            return 0.0;
        }
        let clamped = value.clamp(low, high);
        ((clamped - min) as f32 / (max - min) as f32).abs()
    }

    /// beatoraja `SkinSlider.draw`와 같다. beatoraja는 아래에서 잰 좌표라 위·아래 부호가 반대다.
    pub(crate) fn draw(&self, clock: &dyn SkinClock, now_ns: i64, rate: f32, out: &mut SpriteList) {
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let offset_px = rate.clamp(0.0, 1.0) * self.range_px;
        let [x, y, w, h] = placement.rect_px;
        let rect = match self.direction {
            SliderDirection::Up => [x, y - offset_px, w, h],
            SliderDirection::Right => [x + offset_px, y, w, h],
            SliderDirection::Down => [x, y + offset_px, w, h],
            SliderDirection::Left => [x - offset_px, y, w, h],
        };
        let cell = self
            .animated
            .source_frame(clock, now_ns, self.animated.sprite.cell_count());
        self.animated.push(&placement, rect, cell, out);
    }
}

#[derive(Debug, Clone)]
struct HiddenDraw {
    animated: Animated,
    disappear_line_y: Option<f32>,
    line_follows_lift: bool,
}

impl HiddenDraw {
    fn new(hidden: &HiddenCover, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&hidden.element, sizes)?,
            disappear_line_y: hidden.disappear_line_y.map(|y| y as f32),
            line_follows_lift: hidden.line_follows_lift,
        })
    }

    /// beatoraja `SkinHidden.draw`처럼 사라지는 선 아래 부분을 잘라 낸다. 덮개는 DST 오프셋(LIFT)으로 이미 올라가 있고,
    /// 사라지는 선은 `line_follows_lift`면 LIFT 높이만큼 따라 올린다.
    /// HIDDEN+는 구현하지 않으므로 HIDDEN+ 덮개 높이는 늘 0이다.
    fn draw(&self, state: &SkinState, now_ns: i64, lift_px: f32, out: &mut SpriteList) {
        let Some(placement) = self.animated.place(state, now_ns) else {
            return;
        };
        let [x, top_px, w, h] = placement.rect_px;
        let line_px = self.disappear_line_y.map(|line| {
            if self.line_follows_lift {
                line - lift_px
            } else {
                line
            }
        });
        let visible_h = match line_px {
            Some(line) => (line - top_px).min(h),
            None => h,
        };
        if visible_h <= 0.0 {
            return;
        }
        let cell = self
            .animated
            .source_frame(state, now_ns, self.animated.sprite.cell_count());
        let [u0, v0, u1, v1] = self.animated.sprite.cell_uv(cell);
        let v1 = v0 + (v1 - v0) * (visible_h / h);
        self.animated.push_uv(
            &placement,
            [x, top_px, w, visible_h],
            [u0, v0, u1, v1],
            placement.color[3],
            out,
        );
    }
}

#[derive(Debug, Clone)]
enum DrawObject {
    Image(Animated),
    StretchedImage(StretchedImageDraw),
    /// LIFT만큼 올려 그린다(DST 오프셋 LIFT. beatoraja `LR2PlaySkinLoader`의 DST_JUDGELINE).
    JudgeLine(Animated),
    Notes,
    Gauge(Box<GaugeDraw>),
    Number(NumberDraw),
    NowJudge(Box<NowJudgeDraw>),
    /// DST의 위치·크기·색만 쓴다. BGA에 회전이나 가산 합성을 거는 LR2 스킨은 찾지 못해서 지원하지 않는다.
    Bga(Motion),
    Text(TextDraw),
    BarGraph(BarGraphDraw),
    Slider(SliderDraw),
    Hidden(HiddenDraw),
    NoteChart(NoteChartDraw),
    BpmChart(BpmChartDraw),
    ImageIndex(ImageIndexDraw),
    TimingChart(TimingChartDraw),
}

/// 플레이 화면이 스킨에 보여 줄 값. 번호는 beatoraja `SkinProperty`의 NUMBER_*, STRING_*, `RateType`이다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
pub trait PlaySource {
    /// 값이 없으면 `None`(그리지 않는다).
    fn number(&self, id: i32) -> Option<i32>;
    /// 값이 없으면 빈 문자열(그리지 않는다).
    fn text(&self, id: i32) -> &str;
    /// 막대 그래프(`#SRC_BARGRAPH` 값 번호)와 슬라이더(`#SRC_SLIDER` type) 값. 0~1이고 모르는 값은 0이다.
    fn rate(&self, id: i32) -> f32;
    /// `#SRC_BUTTON` 그림 칸 번호(`SelectSource::button`과 같다). 기본은 `number`다.
    fn button(&self, id: i32) -> Option<i32> {
        self.number(id)
    }
    /// 노트 분포 그래프 열(1초 한 열). 없으면 그리지 않는다.
    fn note_distribution(&self, _kind: NoteChartKind) -> &[NoteColumn] {
        &[]
    }
    /// BPM 변화 그래프. 없으면 그리지 않는다.
    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        None
    }
}

/// 스킨 밖에서 상태가 바뀌는 그릴 거리.
#[derive(Clone, Copy)]
pub struct PlayObjects<'a> {
    /// `notes`·`progress`는 `NoteLayout::layout`과 같은 약속을 따른다.
    pub notes: &'a [Note],
    pub progress: &'a [NoteProgress],
    /// 없으면 BGA 영역을 그리지 않는다. 있으면 `SkinRenderer::draw`와 같은 `now_ns`로 `BgaState::update`를 먼저 불러 둬야 한다.
    pub bga: Option<&'a BgaState>,
    pub values: &'a dyn PlaySource,
}

/// 판정선 자리에 놓인 선 하나를 beat 위치마다 옮겨 그리는 마디선·BPM 변화선·STOP선.
#[derive(Debug, Clone)]
struct ChangeLines {
    animated: Option<Animated>,
    /// 오름차순.
    beats: Vec<f64>,
    /// 지나간 선을 건너뛴 첫 위치.
    next: usize,
}

impl ChangeLines {
    fn new(element: Option<&Element>, beats: Vec<f64>, sizes: &[ImageSize]) -> Self {
        Self {
            animated: element.and_then(|element| Animated::new(element, sizes)),
            beats,
            next: 0,
        }
    }

    /// 선 DST는 판정선 위치의 선 하나이고, 선마다 판정선까지 남은 거리만큼 위로 옮긴다
    /// (beatoraja `LaneRenderer`의 section line 처리). 지나간 선은 그리지 않는다. LIFT는 DST 오프셋으로 들어 있다.
    fn draw(
        &mut self,
        state: &SkinState,
        notes: &NoteLayout,
        now_ns: i64,
        current_beat: f64,
        out: &mut SpriteList,
    ) {
        while self
            .beats
            .get(self.next)
            .is_some_and(|&beat| beat < current_beat)
        {
            self.next += 1;
        }
        let Some(animated) = &self.animated else {
            return;
        };
        let Some(placement) = animated.place(state, now_ns) else {
            return;
        };
        let cell = animated.source_frame(state, now_ns, animated.sprite.cell_count());
        let visible_beats = notes.visible_beats();
        for &beat in &self.beats[self.next..] {
            let beats_ahead = beat - current_beat;
            if beats_ahead > visible_beats {
                break;
            }
            let Some(distance_px) = notes.scroll_distance_px(beats_ahead) else {
                return;
            };
            let [x, y, w, h] = placement.rect_px;
            animated.push(&placement, [x, y + distance_px, w, h], cell, out);
        }
    }
}

/// 플레이 스킨 전체를 CSV 순서대로 그린다. 생성할 때만 할당하고 `draw`는 할당하지 않는다.
#[derive(Debug, Clone)]
pub struct SkinRenderer {
    objects: Vec<DrawObject>,
    notes: NoteLayout,
    note_offset_ids: Vec<i32>,
    bar_lines: ChangeLines,
    bpm_lines: ChangeLines,
    stop_lines: ChangeLines,
    timing_windows_ms: [[i64; 2]; TIMING_WINDOW_COUNT],
    fonts: Vec<Option<Lr2Font>>,
    sizes: Vec<ImageSize>,
}

impl SkinRenderer {
    /// `visible_beats`는 레인 전체 길이에 해당하는 beat 수로 양수여야 한다.
    /// `bar_line_beats`는 마디선 위치(beat)를 오름차순으로 둔 것이다.
    pub fn new(skin: &PlaySkin, visible_beats: f64, bar_line_beats: Vec<f64>) -> Self {
        let sizes = image_sizes(&skin.images);
        let objects = skin
            .objects
            .iter()
            .filter_map(|object| match object {
                SkinObject::Image(element) => {
                    Animated::new(element, &sizes).map(|animated| match element.stretch {
                        StretchType::Stretch => DrawObject::Image(animated),
                        stretch => {
                            DrawObject::StretchedImage(StretchedImageDraw::new(animated, stretch))
                        }
                    })
                }
                SkinObject::JudgeLine(element) => {
                    Animated::new(element, &sizes).map(DrawObject::JudgeLine)
                }
                SkinObject::Notes => Some(DrawObject::Notes),
                SkinObject::GrooveGauge(gauge) => {
                    GaugeDraw::new(gauge, &sizes).map(|gauge| DrawObject::Gauge(Box::new(gauge)))
                }
                SkinObject::Number(number) => {
                    NumberDraw::new(number, &sizes).map(DrawObject::Number)
                }
                SkinObject::NowJudge(now_judge) => Some(DrawObject::NowJudge(Box::new(
                    NowJudgeDraw::new(now_judge, &sizes),
                ))),
                SkinObject::Bga(area) => Motion::new(
                    area.keyframes
                        .iter()
                        .map(|keyframe| normalized(*keyframe))
                        .collect(),
                    DrawGate::new(&area.draw_ops, area.draw_table),
                    &area.offset_ids,
                )
                .map(DrawObject::Bga),
                SkinObject::Text(text) => TextDraw::new(text, &skin.fonts).map(DrawObject::Text),
                SkinObject::BarGraph(graph) => {
                    BarGraphDraw::new(&graph.element, graph.value_id, graph.direction, &sizes)
                        .map(DrawObject::BarGraph)
                }
                SkinObject::Slider(slider) => {
                    SliderDraw::new(slider, &sizes).map(DrawObject::Slider)
                }
                SkinObject::Hidden(hidden) => {
                    HiddenDraw::new(hidden, &sizes).map(DrawObject::Hidden)
                }
                SkinObject::NoteChart(chart) => {
                    NoteChartDraw::new(chart, &sizes).map(DrawObject::NoteChart)
                }
                SkinObject::BpmChart(chart) => {
                    BpmChartDraw::new(chart, &sizes).map(DrawObject::BpmChart)
                }
                SkinObject::ImageIndex(index) => {
                    ImageIndexDraw::new(index, &sizes).map(DrawObject::ImageIndex)
                }
                SkinObject::TimingChart(chart) => {
                    TimingChartDraw::new(chart, &sizes).map(DrawObject::TimingChart)
                }
            })
            .collect();
        Self {
            objects,
            notes: NoteLayout::new(skin, visible_beats),
            note_offset_ids: skin.note_offset_ids.clone(),
            bar_lines: ChangeLines::new(skin.bar_line.as_ref(), bar_line_beats, &sizes),
            bpm_lines: ChangeLines::new(skin.bpm_line.as_ref(), Vec::new(), &sizes),
            stop_lines: ChangeLines::new(skin.stop_line.as_ref(), Vec::new(), &sizes),
            timing_windows_ms: [[0; 2]; TIMING_WINDOW_COUNT],
            fonts: skin.fonts.clone(),
            sizes,
        }
    }

    /// BPM 변화선과 STOP선 위치(beat, 오름차순). 스킨에 그 선이 없으면 그리지 않는다.
    pub fn set_change_line_beats(&mut self, bpm_line_beats: Vec<f64>, stop_line_beats: Vec<f64>) {
        self.bpm_lines.beats = bpm_line_beats;
        self.bpm_lines.next = 0;
        self.stop_lines.beats = stop_line_beats;
        self.stop_lines.next = 0;
    }

    /// 타이밍 그래프(`#SRC_TIMING_1P`)의 판정 창 띠. `TimingHistory::windows_ms`와 같다.
    pub fn set_timing_windows(&mut self, windows_ms: [[i64; 2]; TIMING_WINDOW_COUNT]) {
        self.timing_windows_ms = windows_ms;
    }

    /// 스킨 글자를 키프레임 높이마다 한 번씩 그려 시스템 폰트가 글리프를 미리 만들게 한다.
    /// 플레이 중 글리프를 처음 래스터화하며 할당하지 않게 하려는 것이다. 글자 값은 플레이 중에 바뀌지 않아야 한다.
    pub fn prewarm_text(&self, values: &dyn PlaySource, system: &mut dyn SystemFont) {
        let context = TextContext {
            fonts: &self.fonts,
            sizes: &self.sizes,
        };
        let mut scratch = SpriteList::with_capacity(PREWARM_SPRITE_CAPACITY);
        for object in &self.objects {
            let DrawObject::Text(text) = object else {
                continue;
            };
            let value = values.text(text.text_id);
            for height_px in text.motion.heights_px() {
                let placement = Placement {
                    rect_px: [0.0, 0.0, f32::MAX, height_px],
                    color: [1.0; 4],
                    angle_deg: 0.0,
                };
                scratch.clear();
                context.draw(
                    value,
                    text.font,
                    text.align,
                    &text.motion,
                    &placement,
                    [0.0; 2],
                    system,
                    &mut scratch,
                );
            }
        }
    }

    /// 플레이 중 하이스피드·레인 커버 변경. 다음 `draw`부터 쓴다. `visible_beats`는 레인 전체 길이에 해당하는
    /// beat 수(`lane_beats`)로 양수여야 한다.
    pub fn set_visible_beats(&mut self, visible_beats: f64) {
        self.notes.set_visible_beats(visible_beats);
    }

    /// 판정선·노트·마디선·LIFT 덮개를 레인 전체 길이의 `lift_fraction`(0 이상 1 미만)만큼 올린다.
    pub fn set_lift(&mut self, lift_fraction: f64) {
        self.notes.set_lift(lift_fraction);
    }

    /// `now_ns`는 디스플레이 오프셋을 더한 차트 시각이고 호출마다 줄어들면 안 된다.
    /// `current_beat`는 그 시각의 스크롤 위치다.
    pub fn draw(
        &mut self,
        state: &SkinState,
        objects: PlayObjects<'_>,
        system: &mut dyn SystemFont,
        now_ns: i64,
        current_beat: f64,
        out: &mut SpriteList,
    ) {
        let animation_ms = state.scene_ms(now_ns);
        let values = objects.values;
        let number = |id: i32| state.number(id).or_else(|| values.number(id));
        for index in 0..self.objects.len() {
            match &mut self.objects[index] {
                DrawObject::Text(text) => {
                    let text_context = TextContext {
                        fonts: &self.fonts,
                        sizes: &self.sizes,
                    };
                    text.draw_text(
                        state,
                        now_ns,
                        values.text(text.text_id),
                        &text_context,
                        system,
                        out,
                    );
                }
                DrawObject::BarGraph(graph) => {
                    graph.draw(state, now_ns, values.rate(graph.value_id()), out);
                }
                DrawObject::Slider(slider) => {
                    let id = slider.value_id();
                    let position = slider.position(|| values.rate(id), || number(id));
                    slider.draw(state, now_ns, position, out);
                }
                DrawObject::Hidden(hidden) => {
                    hidden.draw(state, now_ns, self.notes.lift_px(), out);
                }
                DrawObject::Image(animated) | DrawObject::JudgeLine(animated) => {
                    animated.draw_image(state, now_ns, out);
                }
                DrawObject::StretchedImage(image) => image.draw(state, now_ns, out),
                DrawObject::Gauge(gauge) => gauge.draw(state, now_ns, out),
                DrawObject::Number(number_draw) => {
                    let value = number(number_draw.value_id());
                    number_draw.draw(state, now_ns, value, [0.0; 2], out);
                }
                DrawObject::NowJudge(now_judge) => now_judge.draw(state, now_ns, out),
                DrawObject::Bga(motion) => {
                    if let (Some(bga), Some(placement)) = (objects.bga, motion.place(state, now_ns))
                    {
                        bga.draw(placement.rect_px, placement.color, out);
                    }
                }
                DrawObject::NoteChart(chart) => {
                    let columns = values.note_distribution(chart.kind());
                    let cursor_ms = (now_ns >= 0).then_some(now_ns / NANOS_PER_MILLI);
                    chart.draw(state, now_ns, columns, cursor_ms, out);
                }
                DrawObject::BpmChart(chart) => chart.draw(state, now_ns, values.bpm_graph(), out),
                DrawObject::ImageIndex(index) => {
                    let id = index.value_id();
                    let value = state.number(id).or_else(|| values.button(id));
                    index.draw(state, now_ns, value, out);
                }
                DrawObject::TimingChart(chart) => {
                    let history = TimingHistory {
                        recent: state.recent_offsets(),
                        windows_ms: self.timing_windows_ms,
                    };
                    chart.draw(state, now_ns, &history, out);
                }
                DrawObject::Notes => {
                    let note_offset = self
                        .note_offset_ids
                        .iter()
                        .fold(DstOffset::default(), |sum, &id| sum.plus(state.offset(id)));
                    self.notes.set_offset(note_offset);
                    self.bar_lines
                        .draw(state, &self.notes, now_ns, current_beat, out);
                    self.bpm_lines
                        .draw(state, &self.notes, now_ns, current_beat, out);
                    self.stop_lines
                        .draw(state, &self.notes, now_ns, current_beat, out);
                    self.notes.layout(
                        objects.notes,
                        objects.progress,
                        now_ns,
                        current_beat,
                        animation_ms,
                        out,
                    );
                }
            }
        }
    }
}
