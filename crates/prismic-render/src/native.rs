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
mod timeline;

use prismic_bms::Note;
use prismic_pskin::expr::Values;
use prismic_pskin::model::{CompiledSkin, NoteChartKind, OffsetId, Part};
use prismic_pskin::names::{PropId, TimerId};

use crate::bga::BgaState;
use crate::layout::{ImageSize, NoteProgress, SpriteList};
use crate::result_graph::{BpmGraph, GaugeHistory, NoteColumn, TimingHistory};
use crate::skin_parts::SystemFont;
use crate::skin_state::GaugeScale;

use bars::SpringScroll;
pub use bars::{NativeBar, NativeBarList};
pub use legacy::LegacyPlaySource;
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

    /// 그루브 게이지를 칸으로 나눌 기준(%).
    fn gauge_scale(&self) -> GaugeScale;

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

/// 컴파일된 스킨 하나를 그리는 렌더러.
#[derive(Debug)]
pub struct NativeRenderer {
    skin: CompiledSkin,
    /// 이미지, 동영상, 흰 칸 순서(`Media::Video(i)`는 `images.len() + i`번, 흰 칸은 `CompiledSkin::white_image`).
    /// 모르는 크기는 `None`이다.
    sizes: Vec<ImageSize>,
    timeline: Timeline,
    play: PlayState,
    bar_scroll: SpringScroll,
}

impl NativeRenderer {
    /// `image_sizes`는 `skin.images`, `skin.videos`, 흰 1×1(`CompiledSkin::white_image`) 순서의 픽셀 크기다.
    /// 모자라면 그 그림은 그리지 않는다. 차트 그래프는 흰 칸을 칠해 그린다.
    /// 스프라이트 번호(`SpriteList::push`의 `image`)도 같은 순서다.
    pub fn new(skin: CompiledSkin, image_sizes: &[ImageSize]) -> Self {
        let mut sizes = vec![None; skin.white_image() + 1];
        for (slot, size) in sizes.iter_mut().zip(image_sizes) {
            *slot = *size;
        }
        let timeline = Timeline::new(&skin);
        Self {
            skin,
            sizes,
            timeline,
            play: PlayState::new(),
            bar_scroll: SpringScroll::default(),
        }
    }

    pub fn skin(&self) -> &CompiledSkin {
        &self.skin
    }

    /// 장면이 시작될 때 부른다. 물리·사용자 타이머·노트 진행 위치·곡 바 스크롤을 처음으로 돌린다.
    pub fn reset(&mut self) {
        self.timeline.reset();
        self.play.reset();
        self.bar_scroll.reset();
    }

    /// 마지막 `draw`에서 BGA 영역이 그려질 사각형 `[x, y, w, h]`(스킨 px). 그려지지 않았으면 `None`.
    /// 영역 안의 그림은 앱이 `BgaState`로 그린다.
    pub fn bga_area_px(&self) -> Option<[f32; 4]> {
        self.play.bga_area_px
    }

    /// `now_ns`는 장면 시각(단조 증가)이다. 사용자 타이머와 물리를 이 시각까지 진행한 뒤 부품을 문서 순서로 그린다.
    /// `play`가 없으면 노트·마디선은 그리지 않는다.
    pub fn draw(
        &mut self,
        now_ns: i64,
        source: &dyn NativeSource,
        play: Option<&NativePlayFrame<'_>>,
        system: &mut dyn SystemFont,
        out: &mut SpriteList,
    ) {
        self.timeline.advance(&self.skin, now_ns, source);
        self.play.bga_area_px = None;
        let ctx = Ctx::new(&self.skin, &self.sizes, &self.timeline, source);
        for part in &self.skin.parts {
            draw_part(
                &ctx,
                part,
                play,
                &mut self.play,
                &mut self.bar_scroll,
                system,
                out,
            );
        }
    }
}

fn draw_part(
    ctx: &Ctx<'_>,
    part: &Part,
    play: Option<&NativePlayFrame<'_>>,
    state: &mut PlayState,
    bar_scroll: &mut SpringScroll,
    system: &mut dyn SystemFont,
    out: &mut SpriteList,
) {
    match part {
        Part::Sprite { motion, source } => ctx.draw_sprite(motion, source, Default::default(), out),
        Part::Number(number) => ctx.draw_number(number, out),
        Part::Text(text) => ctx.draw_text(text, system, out),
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
            ctx.draw_sprite(&sprite.motion, &sprite.source, Default::default(), out)
        }
        Part::Notes(notes) => {
            if let Some(play) = play {
                ctx.draw_notes(notes, play, state, out);
            }
        }
        Part::NowJudge(now) => ctx.draw_now_judge(now, out),
        Part::Gauge(gauge) => ctx.draw_gauge(gauge, state, out),
        Part::Bga(motion) => {
            let placed = ctx.place(motion, Default::default());
            state.bga_area_px = placed.as_ref().map(|placed| placed.rect);
            if let (Some(placed), Some(bga)) = (placed, play.and_then(|play| play.bga)) {
                bga.draw(placed.rect, placed.color, out);
            }
        }
        Part::HiddenCover(cover) => ctx.draw_hidden_cover(cover, out),
        Part::TimingChart(chart) => ctx.draw_timing_chart(chart, out),
        Part::GaugeChart(chart) => ctx.draw_gauge_chart(chart, out),
        Part::NoteChart(chart) => ctx.draw_note_chart(chart, play.is_some(), out),
        Part::BpmChart(chart) => ctx.draw_bpm_chart(chart, out),
        Part::BarList(bars) => ctx.draw_bar_list(bars, bar_scroll, system, out),
    }
}

#[cfg(test)]
mod tests;
