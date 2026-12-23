//! 차트 그래프 부품: 타이밍, 게이지, 노트 분포, BPM(docs/skin-format.md 10.2·10.3절).
//! 모양은 옛 경로와 같은 함수(`result_graph`의 `*_rects`)로 만들고, 여기서는 자리와 색만 정한다.

use prismic_pskin::model::{
    BpmChartPart, GaugeChartPart, Motion, NoteChartKind, NoteChartPart, Span, TIMING_COLOR_CENTER,
    TIMING_COLOR_LINE, TIMING_COLOR_PGREAT, TimingChartPart,
};

use super::place::{Ctx, Placed};
use crate::result_graph::{
    NoteChartStyle, Rgba, TimingChartStyle, bpm_chart_rects, gauge_chart_rects, note_chart_rects,
    reveal_rate_at, timing_chart_rects,
};
use crate::sprites::{SpriteList, SpriteQuad};

const NANOS_PER_MILLI: i64 = 1_000_000;

pub(super) fn legacy_note_chart_kind(kind: NoteChartKind) -> prismic_skin::NoteChartKind {
    match kind {
        NoteChartKind::Notes => prismic_skin::NoteChartKind::Notes,
        NoteChartKind::Judge => prismic_skin::NoteChartKind::Judge,
        NoteChartKind::EarlyLate => prismic_skin::NoteChartKind::EarlyLate,
    }
}

impl Ctx<'_> {
    pub(super) fn draw_timing_chart(&self, chart: &TimingChartPart, out: &mut SpriteList) {
        let Some(history) = self.source.timing_history() else {
            return;
        };
        let Some(placed) = self.place(&chart.motion, Span::default()) else {
            return;
        };
        let style = TimingChartStyle {
            judge_width_ms: i64::from(chart.judge_width_ms),
            line_width_px: chart.line_width,
            line_color: chart.colors[TIMING_COLOR_LINE],
            center_color: chart.colors[TIMING_COLOR_CENTER],
            window_colors: std::array::from_fn(|window| chart.colors[TIMING_COLOR_PGREAT + window]),
            decay: chart.decay,
        };
        timing_chart_rects(placed.rect, &style, &history, |rect, color| {
            self.fill(&placed, rect, color, out);
        });
    }

    pub(super) fn draw_gauge_chart(&self, chart: &GaugeChartPart, out: &mut SpriteList) {
        let Some(history) = self.source.gauge_history() else {
            return;
        };
        let Some(placed) = self.place(&chart.motion, Span::default()) else {
            return;
        };
        gauge_chart_rects(
            placed.rect,
            chart.line_width,
            chart.background,
            self.reveal_rate(&chart.motion, chart.delay_ms),
            &history,
            |rect, color| self.fill(&placed, rect, color, out),
        );
    }

    /// `playing`이면 지금 곡 위치에 세로선을 긋는다.
    pub(super) fn draw_note_chart(
        &self,
        chart: &NoteChartPart,
        playing: bool,
        out: &mut SpriteList,
    ) {
        let columns = self.source.note_distribution(chart.kind);
        if columns.is_empty() {
            return;
        }
        let Some(placed) = self.place(&chart.motion, Span::default()) else {
            return;
        };
        let style = NoteChartStyle {
            kind: legacy_note_chart_kind(chart.kind),
            background: chart.background,
            order_reverse: chart.order_reverse,
            no_gap: chart.no_gap,
            no_gap_x: chart.no_gap_x,
        };
        let now_ns = self.now_ns();
        let cursor_ms = (playing && now_ns >= 0).then_some(now_ns / NANOS_PER_MILLI);
        note_chart_rects(
            placed.rect,
            &style,
            self.reveal_rate(&chart.motion, chart.delay_ms),
            columns,
            cursor_ms,
            |rect, color| self.fill(&placed, rect, color, out),
        );
    }

    pub(super) fn draw_bpm_chart(&self, chart: &BpmChartPart, out: &mut SpriteList) {
        let Some(graph) = self.source.bpm_graph() else {
            return;
        };
        let Some(placed) = self.place(&chart.motion, Span::default()) else {
            return;
        };
        bpm_chart_rects(
            placed.rect,
            chart.line_width,
            self.reveal_rate(&chart.motion, chart.delay_ms),
            &graph,
            &chart.colors,
            |rect, color| self.fill(&placed, rect, color, out),
        );
    }

    fn reveal_rate(&self, motion: &Motion, delay_ms: i32) -> f32 {
        reveal_rate_at(self.timer_ms(motion.timer).unwrap_or(0.0), delay_ms)
    }

    /// `color`와 부품 색을 곱한 색으로 칠한다. 변형은 그래프 전체를 기준으로 건다.
    fn fill(&self, placed: &Placed, rect: [f32; 4], color: Rgba, out: &mut SpriteList) {
        let color = std::array::from_fn(|channel| placed.color[channel] * color[channel]);
        if color[3] <= 0.0 {
            return;
        }
        out.push_solid(
            placed.blend,
            SpriteQuad {
                transform: placed.transform_of(placed.rect),
                ..SpriteQuad::solid(rect, color)
            },
        );
    }
}
