//! 자체 스킨 형식(`.pskin`)의 렌더러 경로(docs/adr/0040-native-skin-format.md). `prismic_pskin::CompiledSkin`을
//! 읽어 옛 경로(`SkinRenderer`)와 같은 `SpriteList`를 만든다. 시험 기간에는 두 경로가 함께 있다.
//!
//! 프레임 사이 상태(사용자 타이머, 물리)는 `NativeRenderer::new`에서 컴파일된 스킨의 크기대로 잡아 두고
//! `reset`으로 처음으로 돌린다. `draw`는 할당하지 않는다.

mod bars;
mod charts;
mod legacy;
mod parts;
mod place;
mod play;
mod text;
mod timeline;

use prismic_bms::Note;
use prismic_pskin::expr::Values;
use prismic_pskin::model::{
    BarScroll, CompiledSkin, GroupPart, NoteChartKind, OffsetId, Part, Span,
};
use prismic_pskin::names::{PropId, TimerId};

use crate::affine::Affine;
use crate::bga::BgaState;
use crate::layout::{ImageSize, NoteProgress};
use crate::result_graph::{BpmGraph, GaugeHistory, NoteColumn, TimingHistory};
use crate::select_draw::StreamedImage;
use crate::skin_parts::SystemFont;
use crate::skin_state::GaugeScale;
use crate::sprites::SpriteList;

use bars::{BarView, SpringScroll};
pub use bars::{NativeBar, NativeBarList};
pub use legacy::{LegacyPlaySource, LegacyScreenSource};
use place::Ctx;
use play::PlayState;
use timeline::Timeline;

/// 오프셋 하나의 값(docs/skin-format.md 7.4절). 모두 px 또는 도이고 `up_px`는 위쪽이 양수다.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OffsetValue {
    pub x_px: f32,
    pub up_px: f32,
    pub w_px: f32,
    pub h_px: f32,
    pub alpha: f32,
    pub angle_deg: f32,
}

/// 켜져 있는 타이머 하나.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunningTimer {
    /// 켜진 뒤 지난 시간. 음수면 아직 켜질 시각이 되지 않은 것이라 렌더러는 꺼진 것으로 본다.
    pub elapsed_ms: f32,
    /// 다시 켜질 때마다 달라지는 번호. 경과 시간만으로는 두 프레임 사이에 다시 켜진 것을 알 수 없다.
    pub run_id: i64,
}

impl RunningTimer {
    /// `start_ns`에 켜진 타이머의 `now_ns` 시점 상태.
    pub fn since(start_ns: i64, now_ns: i64) -> Self {
        Self {
            elapsed_ms: ((now_ns - start_ns) as f64 / NS_PER_MS) as f32,
            run_id: start_ns,
        }
    }
}

const NS_PER_MS: f64 = 1e6;

/// 화면이 스킨에 보여 줄 값. 식이 읽는 값(`Values`)에 더해 시간·오프셋·글자를 준다.
pub trait NativeSource: Values {
    /// 게임 타이머(`names::TIMERS`). 꺼져 있으면 `None`.
    /// 사용자 타이머(`my.*`)는 렌더러가 돌리므로 묻지 않는다.
    fn timer(&self, id: TimerId) -> Option<RunningTimer>;

    /// 오프셋의 지금 값. `OffsetId`는 `names::SYSTEM_OFFSETS`, 그다음 `CompiledSkin::offsets` 순서다.
    fn offset(&self, _id: OffsetId) -> OffsetValue {
        OffsetValue::default()
    }

    /// 문자열 값. 모르면 빈 문자열(그리지 않는다).
    fn text(&self, _id: PropId) -> &str {
        ""
    }

    /// 그루브 게이지를 칸으로 나눌 기준(%). `None`이면 게이지를 그리지 않는다.
    fn gauge_scale(&self) -> Option<GaugeScale> {
        None
    }

    /// 타이밍 그래프. `None`이면 그리지 않는다.
    fn timing_history(&self) -> Option<TimingHistory<'_>> {
        None
    }

    /// 게이지 그래프. `None`이면 그리지 않는다.
    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        None
    }

    /// 노트 분포 그래프. 1초에 한 열이다. 비어 있으면 그리지 않는다.
    fn note_distribution(&self, _kind: NoteChartKind) -> &[NoteColumn] {
        &[]
    }

    /// BPM 그래프. `None`이면 그리지 않는다.
    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        None
    }

    /// 곡 바 목록. `None`이면 그리지 않는다.
    fn bar_list(&self) -> Option<&dyn NativeBarList> {
        None
    }
}

/// 플레이 화면에서 노트·마디선을 그릴 때 필요한, 스킨 밖에서 바뀌는 상태.
/// `notes`·`progress`는 `NoteLayout::layout`과 같은 약속을 따른다.
#[derive(Clone, Copy)]
pub struct NativePlayFrame<'a> {
    pub notes: &'a [Note],
    pub progress: &'a [NoteProgress],
    pub current_beat: f64,
    /// 레인 전체 길이에 해당하는 beat 수(`lane_beats`). 양수여야 한다.
    pub visible_beats: f64,
    /// 오름차순 beat.
    pub bar_line_beats: &'a [f64],
    pub bpm_line_beats: &'a [f64],
    pub stop_line_beats: &'a [f64],
    /// 있으면 BGA 영역에 그린다. `NativeRenderer::draw`와 같은 `now_ns`로 `BgaState::update`를 먼저 불러 둬야 한다.
    pub bga: Option<&'a BgaState>,
}

/// 스킨 이미지 하나.
#[derive(Debug, Clone, Copy)]
struct ImageSlot {
    /// 모르면 그 그림은 그리지 않는다.
    size_px: ImageSize,
    /// 스프라이트에 쓸 텍스처 번호. `stream_image`로 옮기지 않으면 이미지 번호와 같다.
    texture: usize,
}

/// 컴파일된 스킨 하나를 그리는 렌더러.
#[derive(Debug)]
pub struct NativeRenderer {
    skin: CompiledSkin,
    /// 이미지, 동영상 순서(`Media::Video(i)`는 `images.len() + i`번).
    images: Vec<ImageSlot>,
    timeline: Timeline,
    play: PlayState,
    spring_scroll: SpringScroll,
    /// 처음에는 스킨의 `bar-list` 값이다. `bar-list`가 없으면 쓰지 않는다.
    bar_scroll: BarScroll,
    /// 글리프를 미리 만들어 둔 화면 배율.
    prewarmed_screen_scale: Option<f32>,
}

impl NativeRenderer {
    /// `image_sizes`는 `skin.images`, `skin.videos` 순서의 픽셀 크기다. 모자라면 그 그림은 그리지 않는다.
    /// 스프라이트 번호(`SpriteList::push`의 `image`)도 같은 순서다.
    pub fn new(skin: CompiledSkin, image_sizes: &[ImageSize]) -> Self {
        let images = (0..skin.images.len() + skin.videos.len())
            .map(|image| ImageSlot {
                size_px: image_sizes.get(image).copied().flatten(),
                texture: image,
            })
            .collect();
        let timeline = Timeline::new(&skin);
        let bar_scroll = skin
            .walk_parts()
            .find_map(|part| match part {
                Part::BarList(bars) => Some(bars.scroll),
                _ => None,
            })
            .unwrap_or(BarScroll::Classic);
        Self {
            skin,
            images,
            timeline,
            play: PlayState::new(),
            spring_scroll: SpringScroll::default(),
            bar_scroll,
            prewarmed_screen_scale: None,
        }
    }

    pub fn skin(&self) -> &CompiledSkin {
        &self.skin
    }

    /// 이미지 번호와 다른 텍스처에 올린 그림(동영상, 곡마다 바뀌는 이미지)을 그 텍스처로 그린다.
    /// 스킨에 없는 이미지 번호는 무시한다.
    pub fn stream_image(&mut self, streamed: StreamedImage) {
        if let Some(slot) = self.images.get_mut(streamed.skin_image) {
            *slot = ImageSlot {
                size_px: Some(streamed.size_px),
                texture: streamed.gpu_image,
            };
        }
    }

    pub fn bar_scroll(&self) -> BarScroll {
        self.bar_scroll
    }

    /// 스킨의 `bar-list` 스크롤 방식을 덮어쓴다.
    pub fn set_bar_scroll(&mut self, scroll: BarScroll) {
        self.bar_scroll = scroll;
        self.spring_scroll.reset();
    }

    /// 장면이 시작될 때 부른다. 물리·사용자 타이머·노트 진행 위치·곡 바 스크롤을 처음으로 돌린다.
    pub fn reset(&mut self) {
        self.timeline.reset();
        self.play.reset();
        self.spring_scroll.reset();
    }

    /// `text` 부품의 글리프를 미리 만들어 플레이 중 처음 래스터화하며 할당하지 않게 한다.
    /// 글자 값은 장면 동안 바뀌지 않아야 한다. `screen_scale`은 `draw`에 줄 값과 같아야 한다.
    /// 곡 바 제목은 목록이 바뀌므로 만들지 않는다.
    pub fn prewarm_text(
        &mut self,
        source: &dyn NativeSource,
        system: &mut dyn SystemFont,
        screen_scale: f32,
    ) {
        self.prewarmed_screen_scale = Some(screen_scale);
        Ctx::new(
            &self.skin,
            &self.images,
            &self.timeline,
            source,
            screen_scale,
        )
        .prewarm_text(system);
    }

    /// `now_ns`는 장면 시각(단조 증가)이다. 사용자 타이머와 물리를 이 시각까지 진행한 뒤 부품을 문서 순서로 그린다.
    /// `play`가 없으면 노트·마디선은 그리지 않는다. `screen_scale`은 스킨 1px이 차지하는 화면 px 수(양수)이고,
    /// 바뀐 프레임에는 `prewarm_text`를 다시 하느라 할당한다.
    pub fn draw(
        &mut self,
        now_ns: i64,
        source: &dyn NativeSource,
        play: Option<&NativePlayFrame<'_>>,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
        screen_scale: f32,
    ) {
        if self.prewarmed_screen_scale != Some(screen_scale) {
            self.prewarm_text(source, system, screen_scale);
        }
        self.timeline.advance(&self.skin, now_ns, source);
        // 숨은 그룹 안에 있어도 스크롤은 계속 진행한다.
        if let (BarScroll::Spring(spring), Some(list)) = (self.bar_scroll, source.bar_list()) {
            self.spring_scroll
                .advance(spring, list, self.timeline.dt_sec);
        }
        PartDrawer {
            ctx: Ctx::new(
                &self.skin,
                &self.images,
                &self.timeline,
                source,
                screen_scale,
            ),
            play,
            state: &mut self.play,
            bar_view: BarView {
                scroll: self.bar_scroll,
                spring: &self.spring_scroll,
            },
            system,
            out,
        }
        .draw_all(&self.skin.parts);
    }
}

/// 한 프레임 동안 부품을 그리는 데 필요한 것들.
struct PartDrawer<'a> {
    ctx: Ctx<'a>,
    play: Option<&'a NativePlayFrame<'a>>,
    state: &'a mut PlayState,
    bar_view: BarView<'a>,
    system: &'a mut dyn SystemFont,
    out: &'a mut SpriteList,
}

impl PartDrawer<'_> {
    fn draw_all(&mut self, parts: &[Part]) {
        for part in parts {
            self.draw(part);
        }
    }

    fn draw(&mut self, part: &Part) {
        let ctx = &self.ctx;
        let out = &mut *self.out;
        match part {
            Part::Group(group) => self.draw_group(group),
            Part::Rect(rect) => ctx.draw_rect(rect, out),
            Part::Sprite { motion, source } => {
                ctx.draw_sprite(motion, source, Span::default(), out);
            }
            Part::Number(number) => ctx.draw_number(number, out),
            Part::Text(text) => ctx.draw_text(text, self.system, out),
            Part::Bar {
                motion,
                source,
                value,
                direction,
            } => ctx.draw_bar(motion, source, *value, *direction, out),
            Part::Slider {
                motion,
                source,
                value,
                direction,
                range,
            } => ctx.draw_slider(motion, source, *value, *direction, *range, out),
            Part::ImageIndex {
                motion,
                source,
                value,
                cells_per_value,
            } => ctx.draw_image_index(motion, source, *value, *cells_per_value, out),
            Part::ImageSet {
                motion,
                sources,
                value,
            } => ctx.draw_image_set(motion, *sources, *value, out),
            Part::JudgeLine(sprite) => {
                ctx.draw_sprite(&sprite.motion, &sprite.source, Span::default(), out);
            }
            Part::Notes(notes) => {
                if let Some(play) = self.play {
                    ctx.draw_notes(notes, play, self.state, out);
                }
            }
            Part::NowJudge(now) => ctx.draw_now_judge(now, out),
            Part::Gauge(gauge) => ctx.draw_gauge(gauge, self.state, out),
            Part::Bga(motion) => {
                if let Some(bga) = self.play.and_then(|play| play.bga)
                    && let Some(placed) = ctx.place(motion, Span::default())
                {
                    bga.draw(placed.rect, placed.color, out);
                }
            }
            Part::HiddenCover(cover) => ctx.draw_hidden_cover(cover, out),
            Part::TimingChart(chart) => ctx.draw_timing_chart(chart, out),
            Part::GaugeChart(chart) => ctx.draw_gauge_chart(chart, out),
            Part::NoteChart(chart) => ctx.draw_note_chart(chart, self.play.is_some(), out),
            Part::BpmChart(chart) => ctx.draw_bpm_chart(chart, out),
            Part::BarList(bars) => ctx.draw_bar_list(bars, self.bar_view, self.system, out),
        }
    }

    fn draw_group(&mut self, group: &GroupPart) {
        let Some(placed) = self.ctx.place(&group.motion, Span::default()) else {
            return;
        };
        if placed.color[3] <= 0.0 {
            return;
        }
        let [x, y, w, h] = placed.rect;
        let to_parent = Affine::translation([x, y]).then(&placed.transform_of(placed.rect));
        let outer = self.out.enter_group(&to_parent, placed.color);
        if let Some(radius_px) = group.clip_radius {
            self.out.clip_group([0.0, 0.0, w, h], radius_px);
        }
        self.draw_all(&group.children);
        self.out.leave_group(outer);
    }
}

#[cfg(test)]
mod tests;
