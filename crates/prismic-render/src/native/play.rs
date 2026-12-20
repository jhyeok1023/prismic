//! 플레이 화면 부품: 노트 레이어, 판정 문자와 콤보, 그루브 게이지, HIDDEN+ 덮개(docs/skin-format.md 10.2절).

use prismic_bms::{Note, NoteKind};
use prismic_pskin::model::{
    GaugeAnimation, GaugePart, HiddenCoverPart, JUDGMENT_COUNT, LANE_COUNT, Lane, NotesPart,
    NowJudgePart, OffsetId, Source, Span, SpritePart,
};
use prismic_pskin::names::{prop, timer};

use super::place::Ctx;
use super::{NativePlayFrame, OffsetValue};
use crate::layout::{NoteProgress, SpriteBlend, SpriteInstance, SpriteList};

/// 시스템 오프셋 번호(`names::SYSTEM_OFFSETS` 순서).
const LIFT_OFFSET: OffsetId = OffsetId(1);
const HIDDEN_COVER_OFFSET: OffsetId = OffsetId(3);

/// 콤보는 PGREAT·GREAT·GOOD일 때만 그린다(beatoraja `SkinJudge.prepare`).
const COMBO_JUDGMENT_COUNT: usize = 3;

/// 한 프레임의 칸: 켜진 빨강, 켜진 파랑, 꺼진 빨강, 꺼진 파랑(깜빡임은 빛나는 빨강·파랑이 더 붙는다).
/// 배치는 기존 `#SRC_GROOVEGAUGE`와 같다.
const GAUGE_CELLS: usize = 4;
const GAUGE_EX_CELLS: usize = 8;
const GAUGE_FLICKER_CELLS: usize = 6;
const GAUGE_EX_FLICKER_CELLS: usize = 12;
const GAUGE_LIT_CELL: usize = 0;
const GAUGE_UNLIT_CELL: usize = 2;
const GAUGE_FLICKER_GLOW_CELL: usize = 4;
const GAUGE_EX_FLICKER_GLOW_CELL: usize = 8;
const GAUGE_RANDOM_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

/// 장면 안에서 앞으로만 가는 위치와 애니메이션 상태.
#[derive(Debug)]
pub(super) struct PlayState {
    first_unfinished: usize,
    bar_line_next: usize,
    bpm_line_next: usize,
    stop_line_next: usize,
    gauge_animation: i64,
    gauge_next_ms: i64,
    gauge_random: u64,
    pub(super) bga_area_px: Option<[f32; 4]>,
}

impl PlayState {
    pub(super) fn new() -> Self {
        Self {
            first_unfinished: 0,
            bar_line_next: 0,
            bpm_line_next: 0,
            stop_line_next: 0,
            gauge_animation: 0,
            gauge_next_ms: i64::MIN,
            gauge_random: GAUGE_RANDOM_SEED,
            bga_area_px: None,
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::new();
    }

    fn next_random(&mut self) -> u64 {
        // xorshift64. 화면 효과용이라 재현성이 필요 없다.
        let mut x = self.gauge_random;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.gauge_random = x;
        x
    }

    fn advance_gauge_animation(&mut self, gauge: &GaugePart, scene_ms: i64) {
        let cycle_ms = i64::from(gauge.anim_cycle_ms.max(1));
        let range = i64::from(gauge.anim_range);
        if gauge.animation == GaugeAnimation::Flicker {
            self.gauge_animation = scene_ms.rem_euclid(cycle_ms);
            return;
        }
        if self.gauge_next_ms >= scene_ms {
            return;
        }
        let span = range + 1;
        self.gauge_animation = match gauge.animation {
            GaugeAnimation::Random => (self.next_random() % span as u64) as i64,
            GaugeAnimation::Increase => (self.gauge_animation + range) % span,
            GaugeAnimation::Decrease | GaugeAnimation::Flicker => (self.gauge_animation + 1) % span,
        };
        self.gauge_next_ms = scene_ms + cycle_ms;
    }
}

/// 레인 하나를 오프셋과 함께 풀어 둔 자리.
struct LaneGeometry<'a> {
    lane: &'a Lane,
    x_px: f32,
    width_px: f32,
    note_height_px: f32,
    judge_y_px: f32,
    length_px: f32,
}

impl<'a> LaneGeometry<'a> {
    /// beatoraja `LaneRenderer.drawLane`처럼 오프셋 x·y는 노트를 옮기고, w는 노트 폭에, h는 노트 높이에 더한다
    /// (가운데 기준으로 키우지 않는다). 판정선도 y만큼 옮겨 노트를 자르는 자리가 같이 움직인다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/LaneRenderer.java
    fn new(lane: &'a Lane, offset: &OffsetValue) -> Self {
        Self {
            lane,
            x_px: lane.x + offset.x_px,
            width_px: lane.w + offset.w_px,
            note_height_px: lane.note_h + offset.h_px,
            judge_y_px: lane.judge_y - offset.up_px,
            length_px: lane.length_px(),
        }
    }

    fn bottom_y_px(&self, beats_ahead: f64, visible_beats: f64) -> f32 {
        self.judge_y_px - (beats_ahead / visible_beats) as f32 * self.length_px
    }
}

fn is_finished(note: &Note, progress: NoteProgress, now_ns: i64) -> bool {
    match note.kind {
        NoteKind::Mine { .. } => note.time_ns <= now_ns,
        NoteKind::Normal | NoteKind::Long { .. } => progress == NoteProgress::Done,
    }
}

impl Ctx<'_> {
    /// 마디선·BPM 변화선·STOP선을 먼저, 그 위에 노트를 그린다.
    pub(super) fn draw_notes(
        &self,
        notes: &NotesPart,
        play: &NativePlayFrame<'_>,
        state: &mut PlayState,
        out: &mut SpriteList,
    ) {
        let offset = self.offset_sum([notes.offsets, Span::default()]);
        let lanes: [Option<LaneGeometry<'_>>; LANE_COUNT] = std::array::from_fn(|index| {
            notes.lanes[index]
                .as_ref()
                .map(|lane| LaneGeometry::new(lane, &offset))
        });
        let Some(first_lane) = lanes.iter().flatten().next() else {
            return;
        };
        let lines = [
            (
                &notes.bar_line,
                play.bar_line_beats,
                &mut state.bar_line_next,
            ),
            (
                &notes.bpm_line,
                play.bpm_line_beats,
                &mut state.bpm_line_next,
            ),
            (
                &notes.stop_line,
                play.stop_line_beats,
                &mut state.stop_line_next,
            ),
        ];
        for (sprite, beats, next) in lines {
            if let Some(sprite) = sprite {
                self.draw_change_lines(sprite, beats, next, play, first_lane.length_px, out);
            }
        }

        let now_ns = self.now_ns();
        while let Some(note) = play.notes.get(state.first_unfinished)
            && is_finished(note, progress_at(play, state.first_unfinished), now_ns)
        {
            state.first_unfinished += 1;
        }
        for (index, note) in play.notes.iter().enumerate().skip(state.first_unfinished) {
            let beats_ahead = note.beat - play.current_beat;
            if beats_ahead > play.visible_beats {
                // 노트는 시각순이고 시각이 늦을수록 beat도 크므로 이 뒤도 모두 레인 위쪽 밖이다.
                break;
            }
            let progress = progress_at(play, index);
            if is_finished(note, progress, now_ns) {
                continue;
            }
            let Some(lane) = &lanes[note.lane.index()] else {
                continue;
            };
            let bottom_y_px = lane.bottom_y_px(beats_ahead, play.visible_beats);
            match note.kind {
                NoteKind::Normal => self.push_note(lane, lane.lane.note.as_ref(), bottom_y_px, out),
                NoteKind::Mine { .. } => {
                    self.push_note(lane, lane.lane.mine.as_ref(), bottom_y_px, out);
                }
                NoteKind::Long { end_beat, .. } => {
                    let holding = progress == NoteProgress::Holding;
                    let start_bottom_y_px = if holding {
                        lane.judge_y_px
                    } else {
                        bottom_y_px
                    };
                    let end_bottom_y_px =
                        lane.bottom_y_px(end_beat - play.current_beat, play.visible_beats);
                    let body = if holding {
                        lane.lane
                            .ln_body_active
                            .as_ref()
                            .or(lane.lane.ln_body.as_ref())
                    } else {
                        lane.lane.ln_body.as_ref()
                    };
                    self.push_long_note(lane, body, start_bottom_y_px, end_bottom_y_px, out);
                }
            }
        }
    }

    /// 선 DST는 판정선 위치의 선 하나이고, 선마다 판정선까지 남은 거리만큼 위로 옮긴다
    /// (beatoraja `LaneRenderer`의 section line 처리). 지나간 선은 그리지 않는다.
    fn draw_change_lines(
        &self,
        sprite: &SpritePart,
        beats: &[f64],
        next: &mut usize,
        play: &NativePlayFrame<'_>,
        lane_length_px: f32,
        out: &mut SpriteList,
    ) {
        *next = (*next).min(beats.len());
        while beats
            .get(*next)
            .is_some_and(|&beat| beat < play.current_beat)
        {
            *next += 1;
        }
        let Some(placed) = self.place(&sprite.motion, Span::default()) else {
            return;
        };
        let Some(cell) = self.current_cell(&sprite.source) else {
            return;
        };
        for &beat in &beats[*next..] {
            let beats_ahead = beat - play.current_beat;
            if beats_ahead > play.visible_beats {
                break;
            }
            let distance_px = -(beats_ahead / play.visible_beats) as f32 * lane_length_px;
            let [x, y, w, h] = placed.rect;
            let rect = [x, y + distance_px, w, h];
            self.push(out, cell.image, &placed, rect, rect, cell.uv);
        }
    }

    fn push_note(
        &self,
        lane: &LaneGeometry<'_>,
        source: Option<&Source>,
        bottom_y_px: f32,
        out: &mut SpriteList,
    ) {
        if let Some(source) = source {
            self.push_lane_rect(
                lane,
                source,
                bottom_y_px - lane.note_height_px,
                lane.note_height_px,
                out,
            );
        }
    }

    /// 판정선 아래로 나간 부분은 잘라 낸다. LR2 스킨은 판정선 아래에 레인 공간이 없고
    /// 기어를 노트보다 먼저 그려서, 놓친 노트를 그대로 그리면 기어 위에 겹친다.
    fn push_lane_rect(
        &self,
        lane: &LaneGeometry<'_>,
        source: &Source,
        top_y_px: f32,
        height_px: f32,
        out: &mut SpriteList,
    ) {
        let visible_height_px = (top_y_px + height_px).min(lane.judge_y_px) - top_y_px;
        if visible_height_px <= 0.0 {
            return;
        }
        let Some(cell) = self.current_cell(source) else {
            return;
        };
        let mut uv = cell.uv;
        if visible_height_px < height_px {
            uv[3] = uv[1] + (uv[3] - uv[1]) * (visible_height_px / height_px);
        }
        out.push(
            cell.image,
            SpriteBlend::Alpha,
            SpriteInstance::plain([lane.x_px, top_y_px, lane.width_px, visible_height_px], uv),
        );
    }

    /// 몸통은 끝 노트 바닥부터 시작 노트 윗변까지 늘려 그리고, 그 위에 시작·끝 노트를 그린다.
    fn push_long_note(
        &self,
        lane: &LaneGeometry<'_>,
        body: Option<&Source>,
        start_bottom_y_px: f32,
        end_bottom_y_px: f32,
        out: &mut SpriteList,
    ) {
        let body_top_y_px = end_bottom_y_px.max(0.0);
        let body_bottom_y_px = start_bottom_y_px - lane.note_height_px;
        if let Some(body) = body
            && body_bottom_y_px > body_top_y_px
        {
            self.push_lane_rect(
                lane,
                body,
                body_top_y_px,
                body_bottom_y_px - body_top_y_px,
                out,
            );
        }
        self.push_note(lane, lane.lane.ln_start.as_ref(), start_bottom_y_px, out);
        if end_bottom_y_px > 0.0 {
            self.push_note(lane, lane.lane.ln_end.as_ref(), end_bottom_y_px, out);
        }
    }

    /// 콤보 숫자를 먼저 그리고 판정 문자를 그 위에 그린다(beatoraja `SkinJudge.draw`).
    pub(super) fn draw_now_judge(&self, now: &NowJudgePart, out: &mut SpriteList) {
        let Some(kind) = self
            .source
            .value(prop::JUDGE_LAST)
            .as_i32()
            .and_then(|kind| usize::try_from(kind).ok())
            .filter(|kind| *kind < JUDGMENT_COUNT)
        else {
            return;
        };
        let Some(sprite) = &now.judges[kind] else {
            return;
        };
        let Some(judge) = self.place(&sprite.motion, now.offsets) else {
            return;
        };
        let mut judge_rect = judge.rect;
        if kind < COMBO_JUDGMENT_COUNT
            && let Some(combo) = &now.combos[kind]
            && let Some(placed) = self.place(&combo.motion, Span::default())
            && let Some(value) = self.source.value(prop::SCORE_COMBO).as_i32()
        {
            let [judge_x, judge_y, _, judge_h] = judge_rect;
            let [x, y, _, h] = placed.rect;
            let anchor = [judge_x + x, judge_y + judge_h + y - h];
            let length_px = self.draw_digits(&placed, &combo.digits, value, anchor, out);
            if now.shift_by_combo {
                judge_rect[0] -= length_px / 2.0;
            }
        }
        let Some(cell) = self.current_cell(&sprite.source) else {
            return;
        };
        self.push_cell(out, &judge.with_rect(judge_rect), &cell);
    }

    /// 칸 구성과 켜짐 판정은 기존 `GaugeDraw`와 같다. 게이지는 IIDX NORMAL 하나라 `GaugeScale`이 클리어 선을 준다.
    pub(super) fn draw_gauge(
        &self,
        gauge: &GaugePart,
        state: &mut PlayState,
        out: &mut SpriteList,
    ) {
        let Some(placed) = self.place(&gauge.motion, Span::default()) else {
            return;
        };
        let scene_ms = self.timer_ms(timer::SCENE).unwrap_or(0.0) as i64;
        state.advance_gauge_animation(gauge, scene_ms);
        let cell_total = self.logical_count(&gauge.source);
        let flicker_cells = if gauge.ex {
            GAUGE_EX_FLICKER_CELLS
        } else {
            GAUGE_FLICKER_CELLS
        };
        let flicker_layout =
            gauge.animation == GaugeAnimation::Flicker && cell_total.is_multiple_of(flicker_cells);
        let (cells_per_frame, glow_cell) = match (flicker_layout, gauge.ex) {
            (true, false) => (GAUGE_FLICKER_CELLS, GAUGE_FLICKER_GLOW_CELL),
            (true, true) => (GAUGE_EX_FLICKER_CELLS, GAUGE_EX_FLICKER_GLOW_CELL),
            (false, false) => (GAUGE_CELLS, GAUGE_LIT_CELL),
            (false, true) => (GAUGE_EX_CELLS, GAUGE_LIT_CELL),
        };
        if cell_total < cells_per_frame {
            return;
        }
        let scale = self.source.gauge_scale();
        let value = self.source.value(prop::GAUGE_VALUE).as_f32().unwrap_or(0.0) as f64;
        let parts = i64::from(gauge.cells);
        let lit_parts = if value > 0.0 {
            ((value * parts as f64 / scale.max_percent) as i64).max(1)
        } else {
            0
        };
        let frame = self.cycle_index(&gauge.source, cell_total / cells_per_frame);
        let base_cell = frame * cells_per_frame;
        let [x, y, w, h] = placed.rect;
        let [step_x, step_y] = gauge.step;
        let last = (gauge.cells - 1) as f32;
        let block = [x, y, w + step_x.abs() * last, h + step_y.abs() * last];
        for part in 1..=parts {
            let part_top_percent = part as f64 * scale.max_percent / parts as f64;
            let below_clear = usize::from(part_top_percent < scale.clear_percent);
            let state_cell = match gauge.animation {
                GaugeAnimation::Flicker if lit_parts >= part => GAUGE_LIT_CELL,
                GaugeAnimation::Flicker => GAUGE_UNLIT_CELL,
                _ if lit_parts == part => GAUGE_LIT_CELL,
                _ if lit_parts - state.gauge_animation > part => GAUGE_LIT_CELL,
                _ => GAUGE_UNLIT_CELL,
            };
            let offset = (part - 1) as f32;
            let rect = [x + step_x * offset, y + step_y * offset, w, h];
            if let Some(cell) = self.cell(&gauge.source, base_cell + state_cell + below_clear) {
                self.push(out, cell.image, &placed, block, rect, cell.uv);
            }
            if gauge.animation == GaugeAnimation::Flicker
                && part == lit_parts
                && let Some(cell) = self.cell(&gauge.source, base_cell + glow_cell + below_clear)
            {
                let cycle_ms = i64::from(gauge.anim_cycle_ms.max(1)) as f32;
                let half_cycle = (cycle_ms / 2.0 - 1.0).max(f32::EPSILON);
                let phase = state.gauge_animation as f32;
                let glow = if phase < cycle_ms / 2.0 {
                    phase / half_cycle
                } else {
                    (cycle_ms - 1.0 - phase) / half_cycle
                };
                let mut glowing = placed;
                glowing.color[3] *= glow;
                self.push(out, cell.image, &glowing, block, rect, cell.uv);
            }
        }
    }

    /// beatoraja `SkinHidden.draw`처럼 사라지는 선 아래 부분을 잘라 낸다. 덮개는 오프셋으로 이미 움직였고,
    /// 사라지는 선은 `line_follows_lift`면 LIFT 높이만큼, `follows_hidden_cover`면 HIDDEN+ 높이만큼 따라 올린다.
    pub(super) fn draw_hidden_cover(&self, cover: &HiddenCoverPart, out: &mut SpriteList) {
        let Some(placed) = self.place(&cover.motion, Span::default()) else {
            return;
        };
        let [x, top_px, w, h] = placed.rect;
        let line_px = cover.disappear_line_y.map(|line| {
            let mut line = line;
            if cover.line_follows_lift {
                line -= self.source.offset(LIFT_OFFSET).up_px;
            }
            if cover.follows_hidden_cover {
                line -= self.source.offset(HIDDEN_COVER_OFFSET).up_px;
            }
            line
        });
        let visible_h = line_px.map_or(h, |line| (line - top_px).min(h));
        if visible_h <= 0.0 {
            return;
        }
        let Some(cell) = self.current_cell(&cover.source) else {
            return;
        };
        let [u0, v0, u1, v1] = cell.uv;
        let uv = [u0, v0, u1, v0 + (v1 - v0) * (visible_h / h)];
        self.push(
            out,
            cell.image,
            &placed,
            placed.rect,
            [x, top_px, w, visible_h],
            uv,
        );
    }
}

fn progress_at(play: &NativePlayFrame<'_>, index: usize) -> NoteProgress {
    play.progress.get(index).copied().unwrap_or_default()
}
