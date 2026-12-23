//! 곡 바 목록 부품(docs/skin-format.md 10.3절). 부품을 겹치는 순서와 `classic` 스크롤은 beatoraja `BarRenderer`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/BarRenderer.java

use prismic_pskin::model::{
    BAR_LAMP_KIND_COUNT, BAR_RANK_KIND_COUNT, BAR_SLOT_COUNT, BarGraphKind, BarGraphPart,
    BarListPart, BarScroll, Motion, Span, SpritePart,
};
use prismic_pskin::spring::Spring;

use super::place::{Ctx, Placed};
use crate::select_draw::{BarKind, BarLabels, distribution_segments};
use crate::skin_parts::SystemFont;
use crate::sprites::SpriteList;

/// `BAR_BODY_KINDS` 순서.
const BODY_SONG: usize = 0;
const BODY_FOLDER: usize = 1;
/// `BAR_TITLE_KINDS` 순서.
const TITLE_SONG: usize = 0;
const TITLE_FOLDER: usize = 1;
const TITLE_NORMAL: usize = 2;
/// `BAR_LABEL_KINDS` 순서.
const LABEL_LONG_NOTE: usize = 0;
const LABEL_CHARGE_NOTE: usize = 1;
const LABEL_MINE: usize = 2;
const LABEL_RANDOM: usize = 3;

/// 스프링이 이보다 가깝고 느리면 멈춘 것으로 본다. 끝없이 다가가기만 하면 글자가 소수 px 자리에 남아 흐려진다.
const REST_OFFSET_BARS: f32 = 1e-3;
const REST_VELOCITY_BARS_PER_SEC: f32 = 1e-2;

/// 곡 바 하나에 보여 줄 값.
#[derive(Debug, Clone, Copy)]
pub struct NativeBar<'a> {
    pub kind: BarKind,
    pub title: &'a str,
    /// 곡 바의 레벨. `None`이면 그리지 않는다.
    pub level: Option<i32>,
    /// `chart.difficulty` 열거형 번호(`EnumKind::Difficulty` 순서).
    pub difficulty: usize,
    /// `bar.lamp` 열거형 번호(`EnumKind::BarLamp` 순서).
    pub lamp: usize,
    pub labels: BarLabels,
    /// 폴더 바 안 차트의 램프별 수. 합이 0이면 분포를 그리지 않는다.
    pub lamp_distribution: [u32; BAR_LAMP_KIND_COUNT],
    /// 폴더 바 안 차트의 스코어 랭크 칸별 수. 합이 0이면 분포를 그리지 않는다.
    pub rank_distribution: [u32; BAR_RANK_KIND_COUNT],
}

/// 곡 선택 화면이 `bar-list`에 주는 목록.
pub trait NativeBarList {
    /// 목록이 바뀌면(폴더를 열거나 닫으면) 달라지는 번호. 달라진 프레임에는 스프링 없이 바로 옮긴다.
    fn list_id(&self) -> u64;
    fn bar_count(&self) -> usize;
    /// `index < bar_count()`.
    fn bar(&self, index: usize) -> NativeBar<'_>;
    /// 목록이 비어 있지 않으면 `bar_count()`보다 작다.
    fn selected_bar(&self) -> usize;
    /// `SelectSource::bar_scroll`과 같은 약속이다.
    fn classic_scroll(&self) -> f32;
}

/// 스프링이 따라가던 선택.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Followed {
    list_id: u64,
    count: usize,
    selected: usize,
}

/// `scroll="spring"`의 프레임 사이 상태.
#[derive(Debug, Default)]
pub(super) struct SpringScroll {
    followed: Option<Followed>,
    /// 화면 가운데 위치 − 선택한 바(칸). 절대 위치 대신 차이를 두어 긴 목록에서도 정밀도를 잃지 않는다.
    offset_bars: f32,
    velocity_bars_per_sec: f32,
}

impl SpringScroll {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn offset_bars(&self) -> f32 {
        self.offset_bars
    }

    pub(super) fn advance(&mut self, spring: Spring, list: &dyn NativeBarList, dt_sec: f32) {
        let current = Followed {
            list_id: list.list_id(),
            count: list.bar_count(),
            selected: list.selected_bar(),
        };
        match self.followed.replace(current) {
            Some(before) if (before.list_id, before.count) == (current.list_id, current.count) => {
                let moved = shortest_move(&before, &current, list.classic_scroll());
                self.offset_bars -= moved as f32;
            }
            _ => {
                self.offset_bars = 0.0;
                self.velocity_bars_per_sec = 0.0;
            }
        }
        spring.step(
            &mut self.offset_bars,
            &mut self.velocity_bars_per_sec,
            0.0,
            dt_sec,
        );
        if self.offset_bars.abs() < REST_OFFSET_BARS
            && self.velocity_bars_per_sec.abs() < REST_VELOCITY_BARS_PER_SEC
        {
            self.offset_bars = 0.0;
            self.velocity_bars_per_sec = 0.0;
        }
    }
}

/// 목록은 고리로 이어지므로 가까운 쪽으로 옮긴 칸 수. 양쪽 거리가 같으면(바가 둘일 때 등) 입력 방향을 따른다.
fn shortest_move(before: &Followed, current: &Followed, classic_scroll: f32) -> i64 {
    let count = current.count.max(1) as i64;
    let forward = (current.selected as i64 - before.selected as i64).rem_euclid(count);
    let backward = count - forward;
    if forward < backward || (forward == backward && classic_scroll >= 0.0) {
        forward
    } else {
        -backward
    }
}

/// 지금 쓰는 스크롤 방식과 그 상태.
#[derive(Clone, Copy)]
pub(super) struct BarView<'a> {
    pub(super) scroll: BarScroll,
    pub(super) spring: &'a SpringScroll,
}

/// 이번 프레임에 칸들을 어떻게 놓을지.
#[derive(Debug, Clone, Copy)]
struct ScrollView {
    /// 가운데 칸에 놓을 바 − 선택한 바.
    center_offset: i64,
    /// 이웃 칸 쪽으로 옮길 비율. 양수면 다음 칸, 음수면 앞 칸 쪽이다.
    toward_neighbor: f32,
    /// 이웃 칸과 크기·색·각도까지 섞는다. 가운데 칸의 바가 중간에서 바뀌는 스프링에서 모양이 튀지 않게 한다.
    blend_look: bool,
}

impl ScrollView {
    fn classic(scroll: f32) -> Self {
        Self {
            center_offset: 0,
            toward_neighbor: scroll.clamp(-1.0, 1.0),
            blend_look: false,
        }
    }

    fn spring(offset_bars: f32) -> Self {
        let nearest = offset_bars.round();
        Self {
            center_offset: nearest as i64,
            toward_neighbor: nearest - offset_bars,
            blend_look: true,
        }
    }
}

/// 자리를 정한 바 하나.
struct PlacedBar<'a> {
    body: Placed,
    info: NativeBar<'a>,
}

impl PlacedBar<'_> {
    fn anchor(&self) -> [f32; 2] {
        [self.body.rect[0], self.body.rect[1]]
    }
}

impl Ctx<'_> {
    /// 모든 칸의 본문을 먼저 그리고 그 위에 부품을 종류별로 그린다.
    pub(super) fn draw_bar_list(
        &self,
        bars: &BarListPart,
        bar_view: BarView<'_>,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        let Some(list) = self.source.bar_list() else {
            return;
        };
        let view = match bar_view.scroll {
            BarScroll::Classic => ScrollView::classic(list.classic_scroll()),
            BarScroll::Spring(_) => ScrollView::spring(bar_view.spring.offset_bars()),
        };
        if list.bar_count() == 0 {
            return;
        }
        let slots: [Option<PlacedBar<'_>>; BAR_SLOT_COUNT] =
            std::array::from_fn(|slot| self.place_bar(bars, slot, view, list));
        let placed_bars = || slots.iter().flatten();

        for bar in placed_bars() {
            if let Some(source) = &bars.bodies[body_kind(bar.info.kind)]
                && let Some(cell) = self.current_cell(source)
            {
                self.push_cell(out, &bar.body, &cell);
            }
        }
        if let Some(graph) = &bars.graph {
            for bar in placed_bars() {
                self.draw_bar_graph(graph, bar, out);
            }
        }
        for bar in placed_bars() {
            let lamp = bar.info.lamp;
            let part = |lamps: &[Option<SpritePart>]| lamps.get(lamp).copied().flatten();
            // 라이벌이 없으므로 beatoraja `BarRenderer.getPlayerLamp(rivalSelected = false)`처럼 `lamp`를 먼저 쓴다.
            if let Some(part) = part(&bars.lamps).or(part(&bars.player_lamps)) {
                self.draw_bar_sprite(&part, bar, out);
            }
        }
        for bar in placed_bars() {
            self.draw_bar_title(bars, bar, system, out);
        }
        for bar in placed_bars() {
            self.draw_bar_level(bars, bar, out);
        }
        for bar in placed_bars() {
            self.draw_bar_labels(bars, bar, out);
        }
    }

    fn place_bar<'b>(
        &self,
        bars: &BarListPart,
        slot: usize,
        view: ScrollView,
        list: &'b dyn NativeBarList,
    ) -> Option<PlacedBar<'b>> {
        let mut body = self.place_slot(bars, slot)?;
        let neighbor = if view.toward_neighbor > 0.0 {
            slot.checked_add(1)
        } else if view.toward_neighbor < 0.0 {
            slot.checked_sub(1)
        } else {
            None
        };
        if let Some(neighbor) = neighbor.and_then(|neighbor| self.place_slot(bars, neighbor)) {
            let rate = view.toward_neighbor.abs();
            body = if view.blend_look {
                body.mixed_with(&neighbor, rate)
            } else {
                body.moved_toward(&neighbor, rate)
            };
        }
        let from_selected = slot as i64 - i64::from(bars.center) + view.center_offset;
        let index =
            (list.selected_bar() as i64 + from_selected).rem_euclid(list.bar_count() as i64);
        let info = list.bar(index as usize);
        bars.bodies[body_kind(info.kind)].as_ref()?;
        Some(PlacedBar { body, info })
    }

    fn place_slot(&self, bars: &BarListPart, slot: usize) -> Option<Placed> {
        let motions = bars.slots.get(slot)?;
        let motion = if slot == usize::from(bars.center) {
            motions.on.or(motions.off)
        } else {
            motions.off
        };
        // 칸이 `move-x`·`move-y`로 움직일 때 바 부품도 함께 움직이도록 자리에 합친다.
        Some(self.place(&motion?, Span::default())?.with_move_in_rect())
    }

    fn place_on_bar(&self, motion: &Motion, bar: &PlacedBar<'_>) -> Option<Placed> {
        let placed = self.place(motion, Span::default())?;
        let [x, y, w, h] = placed.rect;
        let [anchor_x, anchor_y] = bar.anchor();
        Some(placed.with_rect([anchor_x + x, anchor_y + y, w, h]))
    }

    fn draw_bar_sprite(&self, part: &SpritePart, bar: &PlacedBar<'_>, out: &mut SpriteList) {
        if let Some(placed) = self.place_on_bar(&part.motion, bar)
            && let Some(cell) = self.current_cell(&part.source)
        {
            self.push_cell(out, &placed, &cell);
        }
    }

    /// beatoraja `SkinDistributionGraph.draw`.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/SkinDistributionGraph.java
    fn draw_bar_graph(&self, graph: &BarGraphPart, bar: &PlacedBar<'_>, out: &mut SpriteList) {
        let counts: &[u32] = match graph.kind {
            BarGraphKind::Lamp => &bar.info.lamp_distribution,
            BarGraphKind::Rank => &bar.info.rank_distribution,
        };
        let Some(placed) = self.place_on_bar(&graph.motion, bar) else {
            return;
        };
        let [x, y, w, h] = placed.rect;
        let frame_count = self.logical_count(&graph.source) / counts.len();
        let first_cell = self.cycle_index(&graph.source, frame_count) * counts.len();
        for segment in distribution_segments(counts, w) {
            if let Some(cell) = self.cell(&graph.source, first_cell + segment.cell) {
                let rect = [x + segment.x_px, y, segment.w_px, h];
                self.push(out, cell.image, &placed, placed.rect, rect, cell.uv);
            }
        }
    }

    fn draw_bar_title(
        &self,
        bars: &BarListPart,
        bar: &PlacedBar<'_>,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        let kind = match bar.info.kind {
            BarKind::Song => TITLE_SONG,
            BarKind::Folder => TITLE_FOLDER,
        };
        if let Some(title) = bars.titles[kind].or(bars.titles[TITLE_NORMAL])
            && let Some(placed) = self.place_on_bar(&title.motion, bar)
        {
            let tallest_px = self.tallest_px(&title.motion);
            self.draw_placed_text(
                bar.info.title,
                title.align,
                &placed,
                tallest_px,
                system,
                out,
            );
        }
    }

    fn draw_bar_level(&self, bars: &BarListPart, bar: &PlacedBar<'_>, out: &mut SpriteList) {
        if bar.info.kind != BarKind::Song {
            return;
        }
        if let Some(value) = bar.info.level
            && let Some(Some(level)) = bars.levels.get(bar.info.difficulty)
            && let Some(placed) = self.place_on_bar(&level.motion, bar)
        {
            let anchor = [placed.rect[0], placed.rect[1]];
            self.draw_digits(&placed, &level.digits, value, anchor, out);
        }
    }

    fn draw_bar_labels(&self, bars: &BarListPart, bar: &PlacedBar<'_>, out: &mut SpriteList) {
        let labels = bar.info.labels;
        let charge_note = bars.labels[LABEL_CHARGE_NOTE].or(bars.labels[LABEL_LONG_NOTE]);
        for (shown, part) in [
            (labels.charge_note, charge_note),
            (labels.mine, bars.labels[LABEL_MINE]),
            (labels.random, bars.labels[LABEL_RANDOM]),
        ] {
            if shown && let Some(part) = part {
                self.draw_bar_sprite(&part, bar, out);
            }
        }
    }
}

fn body_kind(kind: BarKind) -> usize {
    match kind {
        BarKind::Song => BODY_SONG,
        BarKind::Folder => BODY_FOLDER,
    }
}
