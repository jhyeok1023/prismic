//! 결과 화면의 게이지 그래프, 노트 분포 그래프, 곡 선택의 BPM 그래프, 값으로 칸을 고르는 그림(`#SRC_BUTTON`), `#STRETCH`.
//! 그래프는 흰 1x1 이미지를 색으로 칠한 사각형으로 그린다. 그래프 모양(`*_rects`)은 자체 형식 경로(`native`)와 함께 쓴다.

use prismic_bms::SpeedChange;
use prismic_skin::{
    BPM_CHART_COLOR_COUNT, BPM_CHART_COLOR_MAIN, BPM_CHART_COLOR_MAX, BPM_CHART_COLOR_MIN,
    BPM_CHART_COLOR_OTHER, BPM_CHART_COLOR_STOP, BPM_CHART_COLOR_TRANSITION, BpmChart, Element,
    GaugeChart, ImageIndex, NoteChart, NoteChartKind, StretchType, TIMING_COLOR_CENTER,
    TIMING_COLOR_LINE, TIMING_COLOR_PGREAT, TimingChart,
};

use crate::layout::ImageSize;
use crate::skin_draw::{Animated, Placement};
use crate::skin_state::{RECENT_OFFSET_COUNT, RecentOffsets, SkinClock};
use crate::sprites::{SpriteList, SpriteQuad};

/// 노트 분포 그래프 한 열(1초)의 분류별 노트 수. 분류 번호는 `NoteChartKind`마다 다르고
/// beatoraja `SkinNoteDistributionGraph`와 같다(종류 7개, 판정 6개, FAST/SLOW 10개).
pub const NOTE_CHART_CATEGORY_COUNT: usize = 10;
pub type NoteColumn = [u16; NOTE_CHART_CATEGORY_COUNT];

/// 게이지 변화. `samples_percent[i]`는 곡 시작 `i × sample_interval_ms` 뒤의 게이지다.
/// 곡 끝 전에 끝나면(중단) 그 뒤는 그리지 않는다.
#[derive(Debug, Clone, Copy)]
pub struct GaugeHistory<'a> {
    pub samples_percent: &'a [f32],
    pub sample_interval_ms: i64,
    /// 그래프 가로 전체에 해당하는 곡 길이. 양수여야 그린다.
    pub duration_ms: i64,
    pub border_percent: f32,
    pub max_percent: f32,
}

/// 곡 선택 BPM 그래프의 데이터. `changes`는 시각순이고 첫 항목이 시작 BPM이다.
#[derive(Debug, Clone, Copy)]
pub struct BpmGraph<'a> {
    pub changes: &'a [SpeedChange],
    pub main_bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub length_ns: i64,
}

pub(crate) type Rgba = [f32; 4];

const fn rgb(hex: u32) -> Rgba {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        1.0,
    ]
}

const fn gray(level: f32) -> Rgba {
    [level, level, level, 1.0]
}

/// beatoraja `SkinGaugeGraphObject` 기본 색 중 NORMAL 게이지(그룹 2)의 색.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/result/SkinGaugeGraphObject.java
const GAUGE_BORDER_LINE: Rgba = rgb(0xff0000);
const GAUGE_BORDER_AREA: Rgba = rgb(0x440000);
const GAUGE_LINE: Rgba = rgb(0x00ff00);
const GAUGE_AREA: Rgba = rgb(0x004400);

/// beatoraja `SkinNoteDistributionGraph.JGRAPH`.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNoteDistributionGraph.java
const NOTE_COLORS: [Rgba; 7] = [
    rgb(0x44ff44),
    rgb(0x228822),
    rgb(0xff4444),
    rgb(0x4444ff),
    rgb(0x222288),
    rgb(0xcccccc),
    rgb(0x880000),
];
const JUDGE_COLORS: [Rgba; 6] = [
    rgb(0x555555),
    rgb(0x0088ff),
    rgb(0x00ff88),
    rgb(0xffff00),
    rgb(0xff8800),
    rgb(0xff0000),
];
const EARLY_LATE_COLORS: [Rgba; 10] = [
    rgb(0x555555),
    rgb(0x44ff44),
    rgb(0x0088ff),
    rgb(0x0066cc),
    rgb(0x004488),
    rgb(0x002244),
    rgb(0xff8800),
    rgb(0xcc6600),
    rgb(0x884400),
    rgb(0x442200),
];
/// beatoraja 노트 분포 그래프는 1초를 5px, 노트 하나를 5px 칸(그림 4px + 간격 1px)으로 그린 텍스처를 DST에 늘린다.
const NOTE_CELL_PITCH: f32 = 5.0;
const NOTE_CELL_SIZE: f32 = 4.0;
const NOTE_CHART_MIN_ROWS: u32 = 20;
const NOTE_CHART_MAX_ROWS: u32 = 100;
const NOTE_CHART_ROW_STEP: u32 = 10;
const NOTE_CHART_BACKGROUND: Rgba = [0.0, 0.0, 0.0, 0.8];
const NOTE_CHART_BAND_ROWS: u32 = 10;
const NOTE_CHART_BAND_COLOR_STEP: f32 = 0.007;
const NOTE_CHART_MINOR_GRID_SECONDS: usize = 10;
const NOTE_CHART_MAJOR_GRID_SECONDS: usize = 60;
const NOTE_CHART_MINOR_GRID_GRAY: f32 = 0.125;
const NOTE_CHART_MAJOR_GRID_GRAY: f32 = 0.25;
pub(crate) const WHITE_UV: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// beatoraja `SkinNoteDistributionGraph`가 플레이 중 현재 위치에 긋는 선의 폭(그래프 텍스처 px).
const NOTE_CHART_CURSOR_WIDTH: f32 = 3.0;
const MILLIS_PER_SECOND: f32 = 1000.0;
/// beatoraja `SkinBPMGraph`: 세로축은 main BPM 대비 1/8~8배의 log10이고, 가로축은 곡 길이 + 1초다.
const BPM_GRAPH_MIN_RATIO: f64 = 1.0 / 8.0;
const BPM_GRAPH_MAX_RATIO: f64 = 8.0;
const BPM_GRAPH_TAIL_NS: i64 = 1_000_000_000;

/// 흰 1x1로 단색 사각형을 칠한다. DST 색과 알파를 곱한다.
struct Painter<'a> {
    animated: &'a Animated,
    placement: &'a Placement,
}

impl Painter<'_> {
    fn fill(&self, rect_px: [f32; 4], color: Rgba, out: &mut SpriteList) {
        let tint = self.placement.color;
        out.push(
            self.animated.sprite.image,
            self.animated.motion.blend(),
            SpriteQuad {
                color: std::array::from_fn(|channel| color[channel] * tint[channel]),
                ..SpriteQuad::plain(rect_px, WHITE_UV)
            },
        );
    }
}

/// 폭이나 높이가 없는 사각형을 거른다. 그래프 모양 함수는 잘린 사각형을 음수 크기로 낼 수 있다.
fn skip_empty(mut fill: impl FnMut([f32; 4], Rgba)) -> impl FnMut([f32; 4], Rgba) {
    move |rect_px, color| {
        if rect_px[2] > 0.0 && rect_px[3] > 0.0 {
            fill(rect_px, color);
        }
    }
}

/// 그래프가 왼쪽부터 드러난 비율. beatoraja 그래프들의 `render = min(1, time / delay)`.
fn reveal_rate(animated: &Animated, delay_ms: i32, clock: &dyn SkinClock, now_ns: i64) -> f32 {
    let elapsed_ms = clock.timer_ms(animated.motion.timer(), now_ns).unwrap_or(0);
    reveal_rate_at(elapsed_ms as f32, delay_ms)
}

pub(crate) fn reveal_rate_at(elapsed_ms: f32, delay_ms: i32) -> f32 {
    if delay_ms <= 0 {
        return 1.0;
    }
    (elapsed_ms / delay_ms as f32).clamp(0.0, 1.0)
}

#[derive(Debug, Clone)]
pub(crate) struct GaugeChartDraw {
    animated: Animated,
    line_width_px: f32,
    delay_ms: i32,
}

impl GaugeChartDraw {
    /// `chart.element`는 그릴 이미지 번호로 바꾼 것이다.
    pub(crate) fn new(chart: &GaugeChart, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&chart.element, sizes)?,
            line_width_px: chart.line_width_px.max(1) as f32,
            delay_ms: chart.delay_ms,
        })
    }

    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        history: Option<GaugeHistory<'_>>,
        out: &mut SpriteList,
    ) {
        let Some(history) = history else {
            return;
        };
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let painter = Painter {
            animated: &self.animated,
            placement: &placement,
        };
        gauge_chart_rects(
            placement.rect_px,
            self.line_width_px,
            true,
            reveal_rate(&self.animated, self.delay_ms, clock, now_ns),
            &history,
            |rect_px, color| painter.fill(rect_px, color, out),
        );
    }
}

/// beatoraja `SkinGaugeGraphObject`처럼 경계 위·아래 바탕을 칠하고, 샘플마다 가로선과 다음 샘플로 잇는
/// 세로선을 그린다. 선 색은 경계(클리어 기준) 아래와 위가 다르다. `reveal`은 왼쪽부터 드러난 비율이다.
pub(crate) fn gauge_chart_rects(
    [x, y, w, h]: [f32; 4],
    line: f32,
    background: bool,
    reveal: f32,
    history: &GaugeHistory<'_>,
    fill: impl FnMut([f32; 4], Rgba),
) {
    if history.duration_ms <= 0 || history.max_percent <= 0.0 || history.sample_interval_ms <= 0 {
        return;
    }
    let mut fill = skip_empty(fill);
    let bottom = y + h;
    let border_rate = (history.border_percent / history.max_percent).clamp(0.0, 1.0);
    if background {
        fill([x, y, w, h], GAUGE_AREA);
        fill([x, y, w, h * (1.0 - border_rate)], GAUGE_BORDER_AREA);
    }

    let line_span = (h - line).max(0.0);
    let reveal_right = x + w * reveal;
    let x_at = |index: usize| {
        let time_ms = index as i64 * history.sample_interval_ms;
        x + (time_ms as f32 / history.duration_ms as f32).min(1.0) * (w - 1.0)
    };
    // 선 위쪽 y(아래 변에서 값만큼 올라간 자리).
    let top_at =
        |percent: f32| bottom - (percent / history.max_percent).clamp(0.0, 1.0) * line_span - line;
    let border_top = top_at(history.border_percent);
    let line_color = |percent: f32| {
        if percent < history.border_percent {
            GAUGE_LINE
        } else {
            GAUGE_BORDER_LINE
        }
    };
    for (index, pair) in history.samples_percent.windows(2).enumerate() {
        let [from, to] = [pair[0], pair[1]];
        let left = x_at(index);
        if left >= reveal_right {
            break;
        }
        let right = x_at(index + 1).min(reveal_right);
        let from_top = top_at(from);
        fill(
            [left, from_top, right - left + line, line],
            line_color(from),
        );
        if right < x_at(index + 1) {
            break;
        }
        let to_top = top_at(to);
        let (upper, lower) = (from_top.min(to_top), from_top.max(to_top));
        // 경계를 가로지르는 세로선은 경계에서 나눠 아래는 경계 아래 색, 위는 경계 위 색으로 칠한다.
        let split = border_top.clamp(upper, lower);
        fill([right, upper, line, split - upper], GAUGE_BORDER_LINE);
        fill([right, split, line, lower - split], GAUGE_LINE);
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct NoteChartStyle {
    pub(crate) kind: NoteChartKind,
    pub(crate) background: bool,
    pub(crate) order_reverse: bool,
    pub(crate) no_gap: bool,
    pub(crate) no_gap_x: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct NoteChartDraw {
    animated: Animated,
    delay_ms: i32,
    style: NoteChartStyle,
}

impl NoteChartDraw {
    pub(crate) fn new(chart: &NoteChart, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&chart.element, sizes)?,
            delay_ms: chart.delay_ms,
            style: NoteChartStyle {
                kind: chart.kind,
                background: !chart.background_off,
                order_reverse: chart.order_reverse,
                no_gap: chart.no_gap,
                no_gap_x: chart.no_gap_x,
            },
        })
    }

    pub(crate) fn kind(&self) -> NoteChartKind {
        self.style.kind
    }

    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        columns: &[NoteColumn],
        cursor_ms: Option<i64>,
        out: &mut SpriteList,
    ) {
        if columns.is_empty() {
            return;
        }
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let painter = Painter {
            animated: &self.animated,
            placement: &placement,
        };
        note_chart_rects(
            placement.rect_px,
            &self.style,
            reveal_rate(&self.animated, self.delay_ms, clock, now_ns),
            columns,
            cursor_ms,
            |rect_px, color| painter.fill(rect_px, color, out),
        );
    }
}

/// beatoraja `SkinNoteDistributionGraph`처럼 1초 한 열, 노트 하나 한 칸으로 아래부터 분류 순서대로 쌓는다.
/// 세로 칸 수는 20부터 10 단위로 늘리고 100에서 멈춘다. `cursor_ms`(플레이 중 곡 시각)가 있으면 그 자리에
/// 흰 세로선을 긋는다. `reveal`은 왼쪽부터 드러난 비율이다. `columns`가 비어 있으면 그리지 않는다.
pub(crate) fn note_chart_rects(
    [x, y, w, h]: [f32; 4],
    style: &NoteChartStyle,
    reveal: f32,
    columns: &[NoteColumn],
    cursor_ms: Option<i64>,
    fill: impl FnMut([f32; 4], Rgba),
) {
    if columns.is_empty() {
        return;
    }
    let mut fill = skip_empty(fill);
    let colors: &[Rgba] = match style.kind {
        NoteChartKind::Notes => &NOTE_COLORS,
        NoteChartKind::Judge => &JUDGE_COLORS,
        NoteChartKind::EarlyLate => &EARLY_LATE_COLORS,
    };
    let rows = note_chart_rows(columns, colors.len());
    let bottom = y + h;
    let scale_x = w / (columns.len() as f32 * NOTE_CELL_PITCH);
    let scale_y = h / (rows as f32 * NOTE_CELL_PITCH);

    if style.background {
        fill([x, y, w, h], NOTE_CHART_BACKGROUND);
        let mut row = NOTE_CHART_BAND_ROWS;
        while row < rows {
            let level = NOTE_CHART_BAND_COLOR_STEP * row as f32;
            let band_bottom = bottom - row as f32 * NOTE_CELL_PITCH * scale_y;
            let band_h =
                (NOTE_CHART_BAND_ROWS as f32 * NOTE_CELL_PITCH * scale_y).min(band_bottom - y);
            fill(
                [x, band_bottom - band_h, w, band_h],
                [level, level, 0.0, 1.0],
            );
            row += NOTE_CHART_BAND_ROWS;
        }
        for second in (0..columns.len()).step_by(NOTE_CHART_MINOR_GRID_SECONDS) {
            let level = if second % NOTE_CHART_MAJOR_GRID_SECONDS == 0 {
                NOTE_CHART_MAJOR_GRID_GRAY
            } else {
                NOTE_CHART_MINOR_GRID_GRAY
            };
            let line_x = x + second as f32 * NOTE_CELL_PITCH * scale_x;
            fill([line_x, y, scale_x, h], gray(level));
        }
    }

    let reveal_right = x + w * reveal;
    let cell_px = |no_gap: bool| {
        if no_gap {
            NOTE_CELL_PITCH
        } else {
            NOTE_CELL_SIZE
        }
    };
    let cell_w = cell_px(style.no_gap_x) * scale_x;
    let cell_h = cell_px(style.no_gap) * scale_y;
    let pitch_y = NOTE_CELL_PITCH * scale_y;
    for (second, column) in columns.iter().enumerate() {
        let left = x + second as f32 * NOTE_CELL_PITCH * scale_x;
        if left >= reveal_right {
            break;
        }
        let width = cell_w.min(reveal_right - left);
        let mut stacked = 0u32;
        for step in 0..colors.len() {
            let category = if style.order_reverse {
                colors.len() - 1 - step
            } else {
                step
            };
            let count = u32::from(column[category]).min(rows.saturating_sub(stacked));
            if count == 0 {
                continue;
            }
            let color = colors[category];
            if style.no_gap {
                let top = bottom - (stacked + count) as f32 * pitch_y;
                fill([left, top, width, count as f32 * pitch_y], color);
            } else {
                for row in stacked..stacked + count {
                    let top = bottom - row as f32 * pitch_y - cell_h;
                    fill([left, top, width, cell_h], color);
                }
            }
            stacked += count;
        }
    }
    if let Some(cursor_ms) = cursor_ms {
        let seconds = cursor_ms as f32 / MILLIS_PER_SECOND;
        let cursor_x = x + seconds * NOTE_CELL_PITCH * scale_x;
        if cursor_x < x + w {
            fill(
                [cursor_x, y, NOTE_CHART_CURSOR_WIDTH * scale_x, h],
                gray(1.0),
            );
        }
    }
}

/// 노트 분포 그래프 하나가 열 `column_count`개로 한 프레임에 낼 수 있는 최대 스프라이트 수.
pub fn note_chart_sprite_budget(column_count: usize) -> usize {
    let background = 1
        + (NOTE_CHART_MAX_ROWS / NOTE_CHART_BAND_ROWS) as usize
        + column_count.div_ceil(NOTE_CHART_MINOR_GRID_SECONDS);
    let cells = column_count * NOTE_CHART_MAX_ROWS as usize;
    let cursor = 1;
    background + cells + cursor
}

/// BPM 그래프 하나가 속도 변화 `change_count`개로 낼 수 있는 최대 스프라이트 수(변화마다 가로선·세로선).
pub fn bpm_chart_sprite_budget(change_count: usize) -> usize {
    change_count * 2 + 1
}

fn note_chart_rows(columns: &[NoteColumn], category_count: usize) -> u32 {
    let mut rows = NOTE_CHART_MIN_ROWS;
    for column in columns {
        let count: u32 = column[..category_count].iter().map(|&n| u32::from(n)).sum();
        if count > rows {
            rows = (count / NOTE_CHART_ROW_STEP * NOTE_CHART_ROW_STEP + NOTE_CHART_ROW_STEP)
                .min(NOTE_CHART_MAX_ROWS);
        }
    }
    rows
}

#[derive(Debug, Clone)]
pub(crate) struct ImageIndexDraw {
    animated: Animated,
    value_id: i32,
    cells_per_value: i64,
}

impl ImageIndexDraw {
    pub(crate) fn new(index: &ImageIndex, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&index.element, sizes)?,
            value_id: index.value_id,
            cells_per_value: i64::from(index.cells_per_value.max(1)),
        })
    }

    pub(crate) fn value_id(&self) -> i32 {
        self.value_id
    }

    /// 값이 없거나 칸 밖이면 그리지 않는다.
    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        value: Option<i32>,
        out: &mut SpriteList,
    ) {
        let Some(value) = value.filter(|&value| value >= 0) else {
            return;
        };
        let cell = i64::from(value) * self.cells_per_value
            + self
                .animated
                .source_frame(clock, now_ns, self.cells_per_value);
        if cell >= self.animated.sprite.cell_count() {
            return;
        }
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        self.animated.push(&placement, placement.rect_px, cell, out);
    }
}

/// `#SRC_IMAGESET`. 소스마다 그림을 하나씩 만들어 두고 값으로 고른다.
#[derive(Debug, Clone)]
pub(crate) struct ImageSetDraw {
    sets: Vec<Animated>,
    value_id: i32,
}

impl ImageSetDraw {
    /// `elements`는 `ImageSet::sources` 순서로 소스만 다른 요소들이다. 하나라도 그릴 수 없으면 `None`이다
    /// (값마다 다른 세트를 그리므로 일부만 남기면 칸이 어긋난다).
    pub(crate) fn new(elements: &[Element], value_id: i32, sizes: &[ImageSize]) -> Option<Self> {
        let sets = elements
            .iter()
            .map(|element| Animated::new(element, sizes))
            .collect::<Option<Vec<_>>>()?;
        if sets.is_empty() {
            return None;
        }
        Some(Self { sets, value_id })
    }

    pub(crate) fn value_id(&self) -> i32 {
        self.value_id
    }

    /// beatoraja `SkinSourceImage.getImageIndex`처럼 값이 없거나 음수면 그리지 않고, 세트 수 이상이면 첫 세트를 쓴다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinSourceImage.java
    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        value: Option<i32>,
        out: &mut SpriteList,
    ) {
        let Some(set) = self.set_for(value) else {
            return;
        };
        let Some(placement) = set.place(clock, now_ns) else {
            return;
        };
        let cell = set.source_frame(clock, now_ns, set.sprite.cell_count());
        set.push(&placement, placement.rect_px, cell, out);
    }

    fn set_for(&self, value: Option<i32>) -> Option<&Animated> {
        let index = usize::try_from(value?).ok()?;
        self.sets.get(index).or(self.sets.first())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StretchedImageDraw {
    animated: Animated,
    stretch: StretchType,
}

impl StretchedImageDraw {
    pub(crate) fn new(animated: Animated, stretch: StretchType) -> Self {
        Self { animated, stretch }
    }

    pub(crate) fn draw(&self, clock: &dyn SkinClock, now_ns: i64, out: &mut SpriteList) {
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let sprite = &self.animated.sprite;
        let cell = self
            .animated
            .source_frame(clock, now_ns, sprite.cell_count());
        let cell_size_px = [
            sprite.source.w as f32 / sprite.source.div_x as f32,
            sprite.source.h as f32 / sprite.source.div_y as f32,
        ];
        let (rect_px, uv) = stretch_rect(
            self.stretch,
            placement.rect_px,
            cell_size_px,
            sprite.cell_uv(cell),
        );
        self.animated
            .push_uv(&placement, rect_px, uv, placement.color[3], out);
    }
}

/// beatoraja `StretchType`처럼 SRC 크기 `image_px`를 DST `rect_px` 안에 맞춘다. 결과는 DST 가운데에 놓는다.
/// Trimmed 종류는 DST를 넘는 부분을 늘리지 않고 SRC 가운데를 잘라낸다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/StretchType.java
pub(crate) fn stretch_rect(
    stretch: StretchType,
    rect_px: [f32; 4],
    image_px: [f32; 2],
    uv: [f32; 4],
) -> ([f32; 4], [f32; 4]) {
    let [_, _, w, h] = rect_px;
    let [image_w, image_h] = image_px;
    if image_w <= 0.0 || image_h <= 0.0 {
        return (rect_px, uv);
    }
    let scale_x = w / image_w;
    let scale_y = h / image_h;
    let (scale, trimmed) = match stretch {
        StretchType::Stretch => return (rect_px, uv),
        StretchType::FitInner => (scale_x.min(scale_y), false),
        StretchType::FitOuter => (scale_x.max(scale_y), false),
        StretchType::FitOuterTrimmed => (scale_x.max(scale_y), true),
        StretchType::FitWidth => (scale_x, false),
        StretchType::FitWidthTrimmed => (scale_x, true),
        StretchType::FitHeight => (scale_y, false),
        StretchType::FitHeightTrimmed => (scale_y, true),
        StretchType::NoExpanding => (scale_x.min(scale_y).min(1.0), false),
        StretchType::NoResize => (1.0, false),
        StretchType::NoResizeTrimmed => (1.0, true),
    };
    let fit_axis = |pos: f32, size: f32, image: f32, uv0: f32, uv1: f32| {
        let scaled = image * scale;
        if trimmed && scaled > size {
            let keep = size / scaled;
            let mid = (uv0 + uv1) / 2.0;
            let half = (uv1 - uv0) * keep / 2.0;
            (pos, size, mid - half, mid + half)
        } else {
            (pos + (size - scaled) / 2.0, scaled, uv0, uv1)
        }
    };
    let (x, w, u0, u1) = fit_axis(rect_px[0], w, image_w, uv[0], uv[2]);
    let (y, h, v0, v1) = fit_axis(rect_px[1], h, image_h, uv[1], uv[3]);
    ([x, y, w, h], [u0, v0, u1, v1])
}

#[derive(Debug, Clone)]
pub(crate) struct BpmChartDraw {
    animated: Animated,
    delay_ms: i32,
    line_width_px: f32,
    colors: [Rgba; BPM_CHART_COLOR_COUNT],
}

impl BpmChartDraw {
    pub(crate) fn new(chart: &BpmChart, sizes: &[ImageSize]) -> Option<Self> {
        Some(Self {
            animated: Animated::new(&chart.element, sizes)?,
            delay_ms: chart.delay_ms,
            line_width_px: chart.line_width_px.max(1) as f32,
            colors: chart
                .colors
                .map(|[r, g, b]| [r, g, b, u8::MAX].map(|channel| f32::from(channel) / 255.0)),
        })
    }

    /// 그래프를 텍스처로 구워 두지 않고 매 프레임 구간마다 사각형을 바로 낸다. 할당이 없고 구간 수도 적다.
    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        graph: Option<BpmGraph<'_>>,
        out: &mut SpriteList,
    ) {
        let Some(graph) = graph else {
            return;
        };
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let painter = Painter {
            animated: &self.animated,
            placement: &placement,
        };
        bpm_chart_rects(
            placement.rect_px,
            self.line_width_px,
            reveal_rate(&self.animated, self.delay_ms, clock, now_ns),
            &graph,
            &self.colors,
            |rect_px, color| painter.fill(rect_px, color, out),
        );
    }
}

/// `bpm_graph_rects`를 화면 좌표로 옮기고 드러난 폭(`reveal` 비율)까지만 낸다. `colors`는 `BPM_CHART_COLOR_*` 순서다.
pub(crate) fn bpm_chart_rects(
    [x, y, w, h]: [f32; 4],
    line: f32,
    reveal: f32,
    graph: &BpmGraph<'_>,
    colors: &[Rgba; BPM_CHART_COLOR_COUNT],
    fill: impl FnMut([f32; 4], Rgba),
) {
    let mut fill = skip_empty(fill);
    let bottom = y + h;
    let reveal_w = w * reveal;
    bpm_graph_rects(graph, [w, h], line, |[left, up, width, height], color| {
        let width = width.min(reveal_w - left);
        fill(
            [x + left, bottom - up - height, width, height],
            colors[color],
        );
    });
}

/// beatoraja `SkinBPMGraph.updateTexture`의 사각형들. 좌표는 그래프 왼쪽 아래 원점, 위가 +y다.
/// `emit`은 `[x, y, w, h]`와 `BPM_CHART_COLOR_*`를 받는다. 구간이 둘 미만이거나 main BPM이 없으면 그리지 않는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinBPMGraph.java
pub(crate) fn bpm_graph_rects(
    graph: &BpmGraph<'_>,
    [width, height]: [f32; 2],
    line: f32,
    mut emit: impl FnMut([f32; 4], usize),
) {
    let changes = graph.changes;
    if changes.len() < 2 || graph.main_bpm <= 0.0 {
        return;
    }
    let last_ns = changes[changes.len() - 1].time_ns.min(graph.length_ns) + BPM_GRAPH_TAIL_NS;
    // beatoraja는 픽셀 정수로 계산한다.
    let x_at = |time_ns: i64| (f64::from(width) * time_ns as f64 / last_ns as f64).floor() as f32;
    let (min_log, max_log) = (BPM_GRAPH_MIN_RATIO.log10(), BPM_GRAPH_MAX_RATIO.log10());
    let y_at = |bpm: f64| {
        let ratio = (bpm / graph.main_bpm).clamp(BPM_GRAPH_MIN_RATIO, BPM_GRAPH_MAX_RATIO);
        ((ratio.log10() - min_log) / (max_log - min_log) * f64::from(height - line)).floor() as f32
    };
    let color_of = |bpm: f64| {
        if bpm == graph.main_bpm {
            BPM_CHART_COLOR_MAIN
        } else if bpm == graph.min_bpm {
            BPM_CHART_COLOR_MIN
        } else if bpm == graph.max_bpm {
            BPM_CHART_COLOR_MAX
        } else if bpm <= 0.0 {
            BPM_CHART_COLOR_STOP
        } else {
            BPM_CHART_COLOR_OTHER
        }
    };
    for pair in changes.windows(2) {
        let [from, to] = [pair[0], pair[1]];
        let x = x_at(to.time_ns);
        let (from_y, to_y) = (y_at(from.bpm), y_at(to.bpm));
        let rise = (to_y - from_y).abs() - line;
        if rise > 0.0 {
            emit(
                [x, from_y.min(to_y) + line, line, rise],
                BPM_CHART_COLOR_TRANSITION,
            );
        }
        let left = x_at(from.time_ns);
        emit([left, from_y, x - left + line, line], color_of(from.bpm));
    }
    let last = changes[changes.len() - 1];
    let left = x_at(last.time_ns);
    emit(
        [left, y_at(last.bpm), width - left + line, line],
        color_of(last.bpm),
    );
}

/// 타이밍 그래프 판정 창 띠 수(PGREAT, GREAT, GOOD, BAD, POOR).
pub const TIMING_WINDOW_COUNT: usize = 5;
/// beatoraja `SkinTimingVisualizer`가 배경에 10ms마다 긋는 눈금(검정, 알파 0.25).
const TIMING_GRID_STEP_MS: i64 = 10;
const TIMING_GRID_COLOR: Rgba = [0.0, 0.0, 0.0, 0.25];
/// beatoraja는 최근 판정 선 알파를 `선 색 알파 / 100 × (순번 + 1)`로 준다(가장 최근이 순번 99).
const TIMING_LINE_ALPHA_STEPS: f32 = 100.0;

/// 타이밍 그래프 하나가 낼 수 있는 최대 스프라이트 수. `judge_width_ms`는 스킨 값(음수는 0)이다.
pub fn timing_chart_sprite_budget(judge_width_ms: i32) -> usize {
    let cells = usize::try_from(judge_width_ms).unwrap_or(0) * 2 + 1;
    let center_and_bands = 1 + TIMING_WINDOW_COUNT * 2;
    let grid = cells / TIMING_GRID_STEP_MS as usize + 1;
    center_and_bands + grid + RECENT_OFFSET_COUNT
}

/// 타이밍 그래프에 그릴 데이터.
#[derive(Debug, Clone, Copy)]
pub struct TimingHistory<'a> {
    pub recent: &'a RecentOffsets,
    /// 판정 창 띠. PGREAT, GREAT, GOOD, BAD, POOR 순서이고 칸마다 `[늦은 쪽 끝, 이른 쪽 끝]`(ms, FAST가 양수)이다.
    pub windows_ms: [[i64; 2]; TIMING_WINDOW_COUNT],
}

/// 색 순서는 스킨 형식마다 다르므로 이름으로 받는다.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TimingChartStyle {
    pub(crate) judge_width_ms: i64,
    pub(crate) line_width_px: f32,
    pub(crate) line_color: Rgba,
    pub(crate) center_color: Rgba,
    pub(crate) window_colors: [Rgba; TIMING_WINDOW_COUNT],
    pub(crate) decay: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct TimingChartDraw {
    animated: Animated,
    style: TimingChartStyle,
}

impl TimingChartDraw {
    pub(crate) fn new(chart: &TimingChart, sizes: &[ImageSize]) -> Option<Self> {
        let color = |index: usize| chart.colors[index].map(|channel| f32::from(channel) / 255.0);
        Some(Self {
            animated: Animated::new(&chart.element, sizes)?,
            style: TimingChartStyle {
                judge_width_ms: i64::from(chart.judge_width_ms),
                line_width_px: chart.line_width_px as f32,
                line_color: color(TIMING_COLOR_LINE),
                center_color: color(TIMING_COLOR_CENTER),
                window_colors: std::array::from_fn(|window| color(TIMING_COLOR_PGREAT + window)),
                decay: chart.draw_decay,
            },
        })
    }

    pub(crate) fn draw(
        &self,
        clock: &dyn SkinClock,
        now_ns: i64,
        history: &TimingHistory<'_>,
        out: &mut SpriteList,
    ) {
        let Some(placement) = self.animated.place(clock, now_ns) else {
            return;
        };
        let painter = Painter {
            animated: &self.animated,
            placement: &placement,
        };
        timing_chart_rects(placement.rect_px, &self.style, history, |rect_px, color| {
            painter.fill(rect_px, color, out);
        });
    }
}

/// beatoraja `SkinTimingVisualizer`처럼 ±`judge_width_ms`를 `2 × judge_width_ms + 1`칸으로 나눈 배경(판정 창 띠,
/// 가운데 선, 10ms 눈금) 위에 최근 판정 선을 그린다. FAST가 오른쪽이다.
pub(crate) fn timing_chart_rects(
    [x, y, w, h]: [f32; 4],
    style: &TimingChartStyle,
    history: &TimingHistory<'_>,
    fill: impl FnMut([f32; 4], Rgba),
) {
    let mut fill = skip_empty(fill);
    let center = style.judge_width_ms;
    let cell_w = w / (center * 2 + 1) as f32;
    let cells_rect =
        |from: i64, to: i64| [x + from as f32 * cell_w, y, (to - from) as f32 * cell_w, h];
    // 안쪽 창부터 바깥으로, 앞 창이 칠하지 않은 부분만 칠한다.
    fill(cells_rect(center, center + 1), style.center_color);
    let (mut left_edge, mut right_edge) = (center, center + 1);
    for (window, color) in history.windows_ms.iter().zip(&style.window_colors) {
        let left = center + window[0].clamp(-center, center);
        let right = center + window[1].clamp(-center, center) + 1;
        if left < left_edge {
            fill(cells_rect(left, left_edge), *color);
            left_edge = left;
        }
        if right > right_edge {
            fill(cells_rect(right_edge, right), *color);
            right_edge = right;
        }
    }
    let mut grid = center % TIMING_GRID_STEP_MS;
    while grid < center * 2 + 1 {
        fill(cells_rect(grid, grid + 1), TIMING_GRID_COLOR);
        grid += TIMING_GRID_STEP_MS;
    }

    let line_w = style.line_width_px;
    for (age, offset_ms) in history.recent.iter_ms() {
        if offset_ms.abs() > center {
            continue;
        }
        let mut color = style.line_color;
        color[3] = color[3] / TIMING_LINE_ALPHA_STEPS * (age + 1) as f32;
        let left = x + (w - line_w) / 2.0 + offset_ms as f32 * cell_w;
        let rect_px = if style.decay {
            // beatoraja는 오래된 선일수록 짧게 그리고 세로 가운데를 맞춘다.
            let line_h = h * age as f32 / RECENT_OFFSET_COUNT as f32;
            [left, y + (h - line_h) / 2.0, line_w, line_h]
        } else {
            [left, y, line_w, h]
        };
        fill(rect_px, color);
    }
}
