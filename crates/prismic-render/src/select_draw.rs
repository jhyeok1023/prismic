//! LR2 곡 선택 스킨을 그린다. 타이머·op·DST 해석은 플레이 스킨과 같은 `skin_draw`를 쓰고,
//! 숫자·글자·곡 바는 beatoraja `SkinNumber`, `SkinTextImage`, `BarRenderer`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNumber.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinTextImage.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/BarRenderer.java

use prismic_skin::{
    BAR_BODY_FOLDER, BAR_BODY_KIND_COUNT, BAR_BODY_SONG, BAR_LEVEL_KIND_COUNT, BAR_TITLE_FOLDER,
    BAR_TITLE_NORMAL, BAR_TITLE_SONG, BarGraph, BarGraphDirection, Element, Lr2Font, NumberAlign,
    NumberElement, NumberPadding, SelectObject, SelectSkin, TextAlign, TextElement, Track,
};

use crate::layout::{ImageSize, SpriteInstance, SpriteList, image_sizes};
use crate::skin_draw::{Animated, Motion, Placement, normalized};
use crate::skin_state::SkinClock;

/// beatoraja `SkinProperty` 타이머 번호.
const TIMER_STARTINPUT: usize = 1;
const TIMER_FADEOUT: usize = 2;
const TIMER_SONGBAR_CHANGE: usize = 11;
const TIMER_SLOT_COUNT: usize = 64;
const NANOS_PER_MILLI: i64 = 1_000_000;

/// 공백에 그림이 없으면 글자 높이의 이 비율만큼 띄운다(beatoraja `SkinTextImage`).
const SPACE_WIDTH_RATIO: f32 = 0.35;
const MAX_NUMBER_DIGITS: usize = 16;
/// 부호 있는 숫자(24칸): 11번 칸이 부호 칸, 12번 칸부터 음수 그림.
const SIGN_CELL: i64 = 11;
const NEGATIVE_CELL_OFFSET: i64 = 12;
const FILLER_CELL: i64 = 10;

/// 곡 선택 화면의 바 하나. 지금은 곡 바만 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarKind {
    Song,
    Folder,
}

#[derive(Debug, Clone, Copy)]
pub struct BarInfo<'a> {
    pub kind: BarKind,
    pub title: &'a str,
    /// 곡 바의 레벨. `None`이면 그리지 않는다.
    pub level: Option<i32>,
    /// 레벨 숫자를 고르는 난이도 번호(0 = 없음, 1 = BEGINNER … 5 = INSANE).
    pub difficulty: usize,
    /// LR2 클리어 램프 번호(`prismic_skin::BAR_LAMP_NO_PLAY` 등).
    pub lamp: usize,
}

/// 곡 선택 화면이 스킨에 보여 줄 값. 번호는 beatoraja `SkinProperty`의 OPTION_*, NUMBER_*, STRING_*다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
pub trait SelectSource {
    fn bar_count(&self) -> usize;
    /// `index < bar_count()`.
    fn bar(&self, index: usize) -> BarInfo<'_>;
    fn selected_bar(&self) -> usize;
    /// `id`는 양수. 모르는 op는 거짓이다.
    fn op(&self, id: i32) -> bool;
    /// 값이 없으면 `None`(그리지 않는다).
    fn number(&self, id: i32) -> Option<i32>;
    /// 값이 없으면 빈 문자열(그리지 않는다).
    fn text(&self, id: i32) -> &str;
    /// 막대 그래프 값(beatoraja `SkinProperty.RATE_*`). 0~1이고 모르는 값은 0이다.
    fn rate(&self, id: i32) -> f32;
}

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

/// 곡 선택 화면 타이머. 시각은 모두 CLOCK_MONOTONIC ns다.
#[derive(Debug, Clone)]
pub struct SelectState {
    scene_start_ns: i64,
    start_input_ms: i64,
    timers_ns: [Option<i64>; TIMER_SLOT_COUNT],
}

impl SelectState {
    /// `start_input_ms`는 스킨 `#STARTINPUT`(`SelectSkin::scene_times`)이다.
    pub fn new(scene_start_ns: i64, start_input_ms: i32) -> Self {
        let mut timers_ns = [None; TIMER_SLOT_COUNT];
        timers_ns[TIMER_SONGBAR_CHANGE] = Some(scene_start_ns);
        Self {
            scene_start_ns,
            start_input_ms: i64::from(start_input_ms.max(0)),
            timers_ns,
        }
    }

    pub fn update(&mut self, now_ns: i64) {
        let start_input_ns = self.scene_start_ns + self.start_input_ms * NANOS_PER_MILLI;
        if self.timers_ns[TIMER_STARTINPUT].is_none() && now_ns >= start_input_ns {
            self.timers_ns[TIMER_STARTINPUT] = Some(start_input_ns);
        }
    }

    /// 선택한 바가 바뀌었을 때 부른다.
    pub fn on_selection_changed(&mut self, now_ns: i64) {
        self.timers_ns[TIMER_SONGBAR_CHANGE] = Some(now_ns);
    }

    /// 스킨이 입력을 받기 시작했는지(`#STARTINPUT`이 지났는지).
    pub fn accepts_input(&self) -> bool {
        self.timers_ns[TIMER_STARTINPUT].is_some()
    }

    /// 씬이 시작한 뒤 지난 시간(ms).
    pub fn scene_elapsed_ms(&self, now_ns: i64) -> i64 {
        (now_ns - self.scene_start_ns).div_euclid(NANOS_PER_MILLI)
    }

    /// 페이드아웃 타이머(2)를 켠다. 이미 켜져 있으면 시작 시각을 바꾸지 않는다.
    pub fn start_fadeout(&mut self, now_ns: i64) {
        self.timers_ns[TIMER_FADEOUT].get_or_insert(now_ns);
    }

    /// 페이드아웃을 시작한 뒤 지난 시간(ms). 시작하지 않았으면 `None`.
    pub fn fadeout_elapsed_ms(&self, now_ns: i64) -> Option<i64> {
        self.timers_ns[TIMER_FADEOUT]
            .map(|started_ns| (now_ns - started_ns).div_euclid(NANOS_PER_MILLI))
    }
}

struct Clock<'a> {
    state: &'a SelectState,
    source: &'a dyn SelectSource,
}

impl SkinClock for Clock<'_> {
    fn timer_ms(&self, timer: i32, now_ns: i64) -> Option<i64> {
        let started_ns = if timer <= 0 {
            self.state.scene_start_ns
        } else {
            usize::try_from(timer)
                .ok()
                .and_then(|index| self.state.timers_ns.get(index).copied().flatten())?
        };
        Some((now_ns - started_ns).div_euclid(NANOS_PER_MILLI))
    }

    fn op(&self, op: i32) -> bool {
        let on = self.source.op(op.saturating_abs());
        if op > 0 { on } else { !on }
    }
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
struct TextDraw {
    motion: Motion,
    font: Option<usize>,
    text_id: i32,
    align: TextAlign,
}

impl TextDraw {
    fn new(text: &TextElement, fonts: &[Option<Lr2Font>]) -> Option<Self> {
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

fn motion_of(track: &Track) -> Option<Motion> {
    let keyframes = track
        .keyframes
        .iter()
        .map(|keyframe| normalized(*keyframe))
        .collect();
    Motion::new(keyframes, &track.draw_ops)
}

/// 글자를 그리는 데 필요한, 화면과 상관없는 것들.
struct TextContext<'a> {
    fonts: &'a [Option<Lr2Font>],
    sizes: &'a [ImageSize],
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
    fn draw(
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
                            SpriteInstance {
                                color: placement.color,
                                ..SpriteInstance::plain(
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
struct BarGraphDraw {
    animated: Animated,
    value_id: i32,
    direction: BarGraphDirection,
}

impl BarGraphDraw {
    fn new(graph: &BarGraph, map: &ImageMap, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&map.element(&graph.element), sizes)?,
            value_id: graph.value_id,
            direction: graph.direction,
        })
    }

    /// beatoraja `SkinGraph.draw`처럼 SRC 칸과 DST를 값만큼 잘라 그린다. 아래 방향은 beatoraja가 DST 높이를
    /// 음수로 바꿔 그리므로 SRC 칸의 아래쪽이 위아래가 뒤집혀 DST 위쪽부터 붙는다. 그 결과를 그대로 따른다.
    fn draw(&self, clock: &dyn SkinClock, now_ns: i64, rate: f32, out: &mut SpriteList) {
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
            BarGraphDirection::Down => ([x, y, w, h * rate], [u0, v1, u1, v1 - (v1 - v0) * rate]),
        };
        self.animated
            .push_uv(&placement, rect_px, uv, placement.color[3], out);
    }
}

#[derive(Debug, Clone)]
enum DrawObject {
    Image(Animated),
    Number(NumberDraw),
    BarGraph(BarGraphDraw),
    Text(TextDraw),
    Bars,
}

/// 칸 하나의 본문. 본문 종류마다 그 칸의 움직임을 붙인 그림을 미리 만들어 둔다.
#[derive(Debug, Clone, Default)]
struct SlotDraw {
    on: Option<SlotBodies>,
    off: Option<SlotBodies>,
}

#[derive(Debug, Clone)]
struct SlotBodies {
    motion: Motion,
    bodies: [Option<Animated>; BAR_BODY_KIND_COUNT],
}

impl SlotBodies {
    fn new(
        track: &Track,
        bodies: &[Option<Element>; BAR_BODY_KIND_COUNT],
        sizes: &[ImageSize],
    ) -> Option<Self> {
        Some(Self {
            motion: motion_of(track)?,
            bodies: std::array::from_fn(|kind| {
                let element = bodies[kind].as_ref()?;
                Animated::new(
                    &Element {
                        keyframes: track.keyframes.clone(),
                        draw_ops: track.draw_ops.clone(),
                        ..element.clone()
                    },
                    sizes,
                )
            }),
        })
    }
}

#[derive(Debug, Clone)]
struct BarDraw {
    center_slot: usize,
    slots: Vec<SlotDraw>,
    titles: Vec<Option<TextDraw>>,
    levels: Vec<Option<NumberDraw>>,
    lamps: Vec<Option<Animated>>,
}

impl BarDraw {
    fn new(skin: &SelectSkin, map: &ImageMap, sizes: &[ImageSize]) -> Self {
        let bar = &skin.bar;
        let bodies: [Option<Element>; BAR_BODY_KIND_COUNT] = std::array::from_fn(|kind| {
            bar.bodies[kind].map(|source| {
                map.element(&Element {
                    source,
                    ..Element::default()
                })
            })
        });
        Self {
            center_slot: bar.center_slot,
            slots: bar
                .slots
                .iter()
                .map(|slot| SlotDraw {
                    on: slot
                        .on
                        .as_ref()
                        .and_then(|track| SlotBodies::new(track, &bodies, sizes)),
                    off: slot
                        .off
                        .as_ref()
                        .and_then(|track| SlotBodies::new(track, &bodies, sizes)),
                })
                .collect(),
            titles: bar
                .titles
                .iter()
                .map(|title| title.as_ref().and_then(|t| TextDraw::new(t, &skin.fonts)))
                .collect(),
            levels: bar
                .levels
                .iter()
                .map(|level| {
                    level
                        .as_ref()
                        .and_then(|l| NumberDraw::new(&map.number(l), sizes))
                })
                .collect(),
            lamps: bar
                .lamps
                .iter()
                .map(|lamp| {
                    lamp.as_ref()
                        .and_then(|l| Animated::new(&map.element(l), sizes))
                })
                .collect(),
        }
    }

    /// 칸 `slot`에 놓일 바 번호. 선택한 바가 `center_slot`에 온다.
    fn bar_index(&self, slot: usize, selected: usize, count: usize) -> usize {
        let offset = slot as i64 - self.center_slot as i64;
        (selected as i64 + offset).rem_euclid(count as i64) as usize
    }

    fn title_kind(&self, kind: BarKind) -> usize {
        let wanted = match kind {
            BarKind::Song => BAR_TITLE_SONG,
            BarKind::Folder => BAR_TITLE_FOLDER,
        };
        if self.titles.get(wanted).is_some_and(Option::is_some) {
            wanted
        } else {
            BAR_TITLE_NORMAL
        }
    }

    /// 모든 칸의 본문을 먼저 그리고 그 위에 부품을 그린다.
    fn draw(
        &self,
        clock: &Clock<'_>,
        now_ns: i64,
        text: &TextContext<'_>,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        let count = clock.source.bar_count();
        if count == 0 {
            return;
        }
        let selected = clock.source.selected_bar();
        for pass in [Pass::Body, Pass::Lamp, Pass::Title, Pass::Level] {
            for (slot, slot_draw) in self.slots.iter().enumerate() {
                let slot_bodies = if slot == self.center_slot {
                    slot_draw.on.as_ref()
                } else {
                    slot_draw.off.as_ref()
                };
                let Some(slot_bodies) = slot_bodies else {
                    continue;
                };
                let Some(body) = slot_bodies.motion.place(clock, now_ns) else {
                    continue;
                };
                let info = clock.source.bar(self.bar_index(slot, selected, count));
                let body_kind = match info.kind {
                    BarKind::Song => BAR_BODY_SONG,
                    BarKind::Folder => BAR_BODY_FOLDER,
                };
                let Some(body_sprite) = &slot_bodies.bodies[body_kind] else {
                    continue;
                };
                let anchor = [body.rect_px[0], body.rect_px[1]];
                match pass {
                    Pass::Body => {
                        let cell = body_sprite.source_frame(
                            clock,
                            now_ns,
                            body_sprite.sprite.cell_count(),
                        );
                        body_sprite.push(&body, body.rect_px, cell, out);
                    }
                    Pass::Lamp => {
                        if let Some(Some(lamp)) = self.lamps.get(info.lamp) {
                            draw_part(lamp, clock, now_ns, anchor, out);
                        }
                    }
                    Pass::Title => {
                        if let Some(Some(title)) = self.titles.get(self.title_kind(info.kind))
                            && let Some(placement) = title.motion.place(clock, now_ns)
                        {
                            text.draw(
                                info.title,
                                title.font,
                                title.align,
                                &title.motion,
                                &placement,
                                anchor,
                                system,
                                out,
                            );
                        }
                    }
                    Pass::Level => {
                        if info.kind != BarKind::Song {
                            continue;
                        }
                        let difficulty = if info.difficulty < BAR_LEVEL_KIND_COUNT {
                            info.difficulty
                        } else {
                            0
                        };
                        if let Some(Some(level)) = self.levels.get(difficulty) {
                            level.draw(clock, now_ns, info.level, anchor, out);
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Body,
    Lamp,
    Title,
    Level,
}

fn draw_part(
    part: &Animated,
    clock: &dyn SkinClock,
    now_ns: i64,
    anchor: [f32; 2],
    out: &mut SpriteList,
) {
    let Some(placement) = part.place(clock, now_ns) else {
        return;
    };
    let [x, y, w, h] = placement.rect_px;
    let cell = part.source_frame(clock, now_ns, part.sprite.cell_count());
    part.push(&placement, [anchor[0] + x, anchor[1] + y, w, h], cell, out);
}

/// 곡 선택 스킨 오브젝트를 CSV 순서대로 그린다.
#[derive(Debug, Clone)]
pub struct SelectRenderer {
    objects: Vec<DrawObject>,
    bar: BarDraw,
    fonts: Vec<Option<Lr2Font>>,
    sizes: Vec<ImageSize>,
}

/// 스킨이 크기를 모르는 이미지(동영상, `SelectSkin::system_images`)를 올린 스트리밍 텍스처.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamedImage {
    /// 스킨 이미지 번호(`Source::image`).
    pub skin_image: usize,
    /// 실제로 그릴 GPU 이미지 번호.
    pub gpu_image: usize,
    pub size_px: [u32; 2],
}

/// 스킨 이미지 번호 → GPU 이미지 번호. 스트리밍 이미지가 아니면 그대로다.
struct ImageMap {
    gpu_images: Vec<usize>,
}

impl ImageMap {
    fn element(&self, element: &Element) -> Element {
        let mut element = element.clone();
        if let Some(&gpu_image) = self.gpu_images.get(element.source.image) {
            element.source.image = gpu_image;
        }
        element
    }

    fn number(&self, number: &NumberElement) -> NumberElement {
        NumberElement {
            element: self.element(&number.element),
            ..number.clone()
        }
    }
}

impl SelectRenderer {
    /// 스킨 이미지는 같은 번호의 GPU 이미지로 그린다. `streamed`에 있는 이미지만 그 GPU 이미지로 바꾼다.
    pub fn new(skin: &SelectSkin, streamed: &[StreamedImage]) -> Self {
        let mut sizes = image_sizes(&skin.images);
        let mut map = ImageMap {
            gpu_images: (0..skin.images.len()).collect(),
        };
        for image in streamed {
            if image.gpu_image >= sizes.len() {
                sizes.resize(image.gpu_image + 1, None);
            }
            sizes[image.gpu_image] = Some(image.size_px);
            if let Some(slot) = map.gpu_images.get_mut(image.skin_image) {
                *slot = image.gpu_image;
            }
        }
        let objects = skin
            .objects
            .iter()
            .filter_map(|object| match object {
                SelectObject::Image(element) => {
                    Animated::new(&map.element(element), &sizes).map(DrawObject::Image)
                }
                SelectObject::Number(number) => {
                    NumberDraw::new(&map.number(number), &sizes).map(DrawObject::Number)
                }
                SelectObject::BarGraph(graph) => {
                    BarGraphDraw::new(graph, &map, &sizes).map(DrawObject::BarGraph)
                }
                SelectObject::Text(text) => TextDraw::new(text, &skin.fonts).map(DrawObject::Text),
                SelectObject::Bars => Some(DrawObject::Bars),
            })
            .collect();
        Self {
            objects,
            bar: BarDraw::new(skin, &map, &sizes),
            fonts: skin.fonts.clone(),
            sizes,
        }
    }

    pub fn draw(
        &self,
        state: &SelectState,
        source: &dyn SelectSource,
        system: &mut dyn SystemFont,
        now_ns: i64,
        out: &mut SpriteList,
    ) {
        let clock = Clock { state, source };
        let text_context = TextContext {
            fonts: &self.fonts,
            sizes: &self.sizes,
        };
        for object in &self.objects {
            match object {
                DrawObject::Image(animated) => animated.draw_image(&clock, now_ns, out),
                DrawObject::Number(number) => {
                    number.draw(
                        &clock,
                        now_ns,
                        source.number(number.value_id),
                        [0.0; 2],
                        out,
                    );
                }
                DrawObject::BarGraph(graph) => {
                    graph.draw(&clock, now_ns, source.rate(graph.value_id), out);
                }
                DrawObject::Text(text) => {
                    if let Some(placement) = text.motion.place(&clock, now_ns) {
                        text_context.draw(
                            source.text(text.text_id),
                            text.font,
                            text.align,
                            &text.motion,
                            &placement,
                            [0.0; 2],
                            system,
                            out,
                        );
                    }
                }
                DrawObject::Bars => self.bar.draw(&clock, now_ns, &text_context, system, out),
            }
        }
    }
}
