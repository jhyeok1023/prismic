//! LR2 곡 선택 스킨을 그린다. 타이머·op·DST 해석은 플레이 스킨과 같은 `skin_draw`를 쓰고,
//! 숫자·글자·곡 바는 beatoraja `SkinNumber`, `SkinTextImage`, `BarRenderer`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNumber.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinTextImage.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/BarRenderer.java

use prismic_skin::{
    BAR_BODY_FOLDER, BAR_BODY_KIND_COUNT, BAR_BODY_SONG, BAR_LAMP_KIND_COUNT, BAR_LEVEL_KIND_COUNT,
    BAR_TITLE_FOLDER, BAR_TITLE_NORMAL, BAR_TITLE_SONG, BpmChart, Element, GaugeChart, ImageIndex,
    Lr2Font, NoteChart, NoteChartKind, NumberElement, SelectObject, SelectSkin, StretchType, Track,
};

use crate::layout::{ImageSize, SpriteList, image_sizes};
use crate::result_graph::{
    BpmChartDraw, BpmGraph, GaugeChartDraw, GaugeHistory, ImageIndexDraw, NoteChartDraw,
    NoteColumn, StretchedImageDraw,
};
use crate::skin_draw::{Animated, Motion, Placement, SliderDraw};
use crate::skin_parts::{BarGraphDraw, NumberDraw, SystemFont, TextContext, TextDraw, motion_of};
use crate::skin_state::SkinClock;

/// beatoraja `SkinProperty` 타이머 번호.
const TIMER_STARTINPUT: usize = 1;
const TIMER_FADEOUT: usize = 2;
const TIMER_SONGBAR_CHANGE: usize = 11;
const TIMER_SLOT_COUNT: usize = 64;
const NANOS_PER_MILLI: i64 = 1_000_000;
/// `#SRC_BAR_LABEL` 번호. beatoraja `BarRenderer`는 CN이면 3을, 없으면 0(LN)을 그린다.
const BAR_LABEL_LONG_NOTE: usize = 0;
const BAR_LABEL_RANDOM: usize = 1;
const BAR_LABEL_MINE: usize = 2;
const BAR_LABEL_CHARGE_NOTE: usize = 3;

/// 곡 선택 화면의 바 하나.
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
    pub labels: BarLabels,
    /// 폴더 바 안 차트의 LR2 램프 번호별 수. 곡 바는 모두 0이고, 합이 0이면 램프 분포를 그리지 않는다.
    pub lamp_distribution: [u32; BAR_LAMP_KIND_COUNT],
}

/// 곡 바에 붙이는 라벨. 롱노트는 모두 CN이다(CLAUDE.md).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BarLabels {
    pub charge_note: bool,
    pub mine: bool,
    pub random: bool,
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
    /// 게이지 그래프(결과 화면). `None`이면 그리지 않는다.
    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        None
    }
    /// 노트 분포 그래프. 1초에 한 열이다. 비어 있으면 그리지 않는다.
    fn note_distribution(&self, _kind: NoteChartKind) -> &[NoteColumn] {
        &[]
    }
    /// 곡 선택 BPM 그래프. `None`이면 그리지 않는다.
    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        None
    }
    /// 바가 아직 움직이는 중이면 남은 비율. 양수면 다음 칸(+1) 쪽에서, 음수면 앞 칸(−1) 쪽에서 온다.
    /// 절댓값은 1 이하이고 0이면 멈춰 있다.
    fn bar_scroll(&self) -> f32 {
        0.0
    }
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
enum DrawObject {
    Image(Animated),
    StretchedImage(StretchedImageDraw),
    Number(NumberDraw),
    BarGraph(BarGraphDraw),
    Text(TextDraw),
    GaugeChart(GaugeChartDraw),
    NoteChart(NoteChartDraw),
    ImageIndex(ImageIndexDraw),
    BpmChart(BpmChartDraw),
    Slider(SliderDraw),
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
    labels: Vec<Option<Animated>>,
    graph: Option<Animated>,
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
            // 라이벌이 없으므로 beatoraja `BarRenderer.getPlayerLamp(rivalSelected = false)`처럼
            // `#SRC_BAR_LAMP`를 먼저 쓰고 없을 때 `#SRC_BAR_MY_LAMP`를 쓴다.
            lamps: bar
                .lamps
                .iter()
                .zip(&bar.player_lamps)
                .map(|(lamp, player_lamp)| {
                    lamp.as_ref()
                        .or(player_lamp.as_ref())
                        .and_then(|l| Animated::new(&map.element(l), sizes))
                })
                .collect(),
            labels: bar
                .labels
                .iter()
                .map(|label| {
                    label
                        .as_ref()
                        .and_then(|l| Animated::new(&map.element(l), sizes))
                })
                .collect(),
            graph: bar
                .graph
                .as_ref()
                .and_then(|graph| Animated::new(&map.element(graph), sizes)),
        }
    }

    fn slot_bodies(&self, slot: usize) -> Option<&SlotBodies> {
        let slot_draw = self.slots.get(slot)?;
        if slot == self.center_slot {
            slot_draw.on.as_ref()
        } else {
            slot_draw.off.as_ref()
        }
    }

    /// 칸의 본문 자리. 바가 움직이는 중이면 beatoraja `BarRenderer.prepare`처럼 이웃 칸 쪽으로
    /// 남은 비율만큼 옮긴다. 이웃 칸이 없거나 그려지지 않으면 옮기지 않는다.
    fn place_slot(
        &self,
        slot: usize,
        clock: &Clock<'_>,
        now_ns: i64,
        scroll: f32,
    ) -> Option<(Placement, &SlotBodies)> {
        let bodies = self.slot_bodies(slot)?;
        let mut body = bodies.motion.place(clock, now_ns)?;
        if scroll != 0.0 {
            let neighbor = if scroll > 0.0 {
                slot.checked_add(1)
            } else {
                slot.checked_sub(1)
            };
            if let Some(next) = neighbor
                .and_then(|next| self.slot_bodies(next))
                .and_then(|next| next.motion.place(clock, now_ns))
            {
                let remaining = scroll.abs().min(1.0);
                body.rect_px[0] += (next.rect_px[0] - body.rect_px[0]) * remaining;
                body.rect_px[1] += (next.rect_px[1] - body.rect_px[1]) * remaining;
            }
        }
        Some((body, bodies))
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

    /// beatoraja `BarRenderer`처럼 CN 라벨(없으면 LN 라벨), 지뢰, 랜덤 순서로 그린다.
    fn draw_labels(
        &self,
        labels: BarLabels,
        clock: &Clock<'_>,
        now_ns: i64,
        anchor: [f32; 2],
        out: &mut SpriteList,
    ) {
        let label = |index: usize| self.labels.get(index).and_then(Option::as_ref);
        if labels.charge_note
            && let Some(part) = label(BAR_LABEL_CHARGE_NOTE).or(label(BAR_LABEL_LONG_NOTE))
        {
            draw_part(part, clock, now_ns, anchor, out);
        }
        for (shown, index) in [
            (labels.mine, BAR_LABEL_MINE),
            (labels.random, BAR_LABEL_RANDOM),
        ] {
            if shown && let Some(part) = label(index) {
                draw_part(part, clock, now_ns, anchor, out);
            }
        }
    }

    /// beatoraja `SkinDistributionGraph.draw`(종류 0). 칸 수가 램프 수보다 적으면 그리지 않는다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/SkinDistributionGraph.java
    fn draw_lamp_graph(
        &self,
        counts: &[u32; BAR_LAMP_KIND_COUNT],
        clock: &Clock<'_>,
        now_ns: i64,
        anchor: [f32; 2],
        out: &mut SpriteList,
    ) {
        let Some(graph) = &self.graph else {
            return;
        };
        let frame_count = graph.sprite.cell_count() / BAR_LAMP_KIND_COUNT as i64;
        if frame_count == 0 {
            return;
        }
        let Some(placement) = graph.place(clock, now_ns) else {
            return;
        };
        let [x, y, w, h] = placement.rect_px;
        let first_cell =
            graph.source_frame(clock, now_ns, frame_count) * BAR_LAMP_KIND_COUNT as i64;
        for segment in lamp_graph_segments(counts, w) {
            graph.push(
                &placement,
                [anchor[0] + x + segment.x_px, anchor[1] + y, segment.w_px, h],
                first_cell + segment.lamp as i64,
                out,
            );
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
        let scroll = clock.source.bar_scroll();
        for pass in [
            Pass::Body,
            Pass::Graph,
            Pass::Lamp,
            Pass::Title,
            Pass::Level,
            Pass::Label,
        ] {
            for slot in 0..self.slots.len() {
                let Some((body, slot_bodies)) = self.place_slot(slot, clock, now_ns, scroll) else {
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
                    Pass::Graph => {
                        self.draw_lamp_graph(&info.lamp_distribution, clock, now_ns, anchor, out)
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
                    Pass::Label => self.draw_labels(info.labels, clock, now_ns, anchor, out),
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Body,
    Graph,
    Lamp,
    Title,
    Level,
    Label,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LampSegment {
    pub(crate) lamp: usize,
    pub(crate) x_px: f32,
    pub(crate) w_px: f32,
}

/// 램프 분포 막대의 칸. beatoraja처럼 높은 램프 번호(10)부터 왼쪽에 놓고, 폭은 수에 비례한다.
/// 수가 0인 램프는 내지 않는다.
pub(crate) fn lamp_graph_segments(
    counts: &[u32; BAR_LAMP_KIND_COUNT],
    width_px: f32,
) -> impl Iterator<Item = LampSegment> + '_ {
    let total: u64 = counts.iter().map(|&count| u64::from(count)).sum();
    let mut before: u64 = 0;
    (0..BAR_LAMP_KIND_COUNT)
        .rev()
        .filter(move |_| total > 0)
        .filter_map(move |lamp| {
            let count = u64::from(counts[lamp]);
            if count == 0 {
                return None;
            }
            let segment = LampSegment {
                lamp,
                x_px: (before as f64 * f64::from(width_px) / total as f64) as f32,
                w_px: (count as f64 * f64::from(width_px) / total as f64) as f32,
            };
            before += count;
            Some(segment)
        })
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
                    let animated = Animated::new(&map.element(element), &sizes)?;
                    Some(match element.stretch {
                        StretchType::Stretch => DrawObject::Image(animated),
                        stretch => {
                            DrawObject::StretchedImage(StretchedImageDraw::new(animated, stretch))
                        }
                    })
                }
                SelectObject::Number(number) => {
                    NumberDraw::new(&map.number(number), &sizes).map(DrawObject::Number)
                }
                SelectObject::BarGraph(graph) => BarGraphDraw::new(
                    &map.element(&graph.element),
                    graph.value_id,
                    graph.direction,
                    &sizes,
                )
                .map(DrawObject::BarGraph),
                SelectObject::Text(text) => TextDraw::new(text, &skin.fonts).map(DrawObject::Text),
                SelectObject::GaugeChart(chart) => GaugeChartDraw::new(
                    &GaugeChart {
                        element: map.element(&chart.element),
                        ..chart.clone()
                    },
                    &sizes,
                )
                .map(DrawObject::GaugeChart),
                SelectObject::NoteChart(chart) => NoteChartDraw::new(
                    &NoteChart {
                        element: map.element(&chart.element),
                        ..chart.clone()
                    },
                    &sizes,
                )
                .map(DrawObject::NoteChart),
                SelectObject::ImageIndex(index) => ImageIndexDraw::new(
                    &ImageIndex {
                        element: map.element(&index.element),
                        ..index.clone()
                    },
                    &sizes,
                )
                .map(DrawObject::ImageIndex),
                SelectObject::BpmChart(chart) => BpmChartDraw::new(
                    &BpmChart {
                        element: map.element(&chart.element),
                        ..chart.clone()
                    },
                    &sizes,
                )
                .map(DrawObject::BpmChart),
                SelectObject::Slider(slider) => SliderDraw::new(
                    &prismic_skin::Slider {
                        element: map.element(&slider.element),
                        ..slider.clone()
                    },
                    &sizes,
                )
                .map(DrawObject::Slider),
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
                DrawObject::StretchedImage(image) => image.draw(&clock, now_ns, out),
                DrawObject::GaugeChart(chart) => {
                    chart.draw(&clock, now_ns, source.gauge_history(), out);
                }
                DrawObject::NoteChart(chart) => {
                    chart.draw(&clock, now_ns, source.note_distribution(chart.kind()), out)
                }
                DrawObject::ImageIndex(index) => {
                    index.draw(&clock, now_ns, source.number(index.value_id()), out);
                }
                DrawObject::BpmChart(chart) => {
                    chart.draw(&clock, now_ns, source.bpm_graph(), out);
                }
                DrawObject::Slider(slider) => {
                    slider.draw(&clock, now_ns, source.rate(slider.value_id()), out);
                }
                DrawObject::Number(number) => {
                    number.draw(
                        &clock,
                        now_ns,
                        source.number(number.value_id()),
                        [0.0; 2],
                        out,
                    );
                }
                DrawObject::BarGraph(graph) => {
                    graph.draw(&clock, now_ns, source.rate(graph.value_id()), out);
                }
                DrawObject::Text(text) => text.draw_text(
                    &clock,
                    now_ns,
                    source.text(text.text_id),
                    &text_context,
                    system,
                    out,
                ),
                DrawObject::Bars => self.bar.draw(&clock, now_ns, &text_context, system, out),
            }
        }
    }
}
