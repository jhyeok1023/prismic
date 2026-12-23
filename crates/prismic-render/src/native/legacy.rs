//! 옛 경로가 쓰는 값(플레이는 `SkinState`·`PlaySource`·로드 때 op, 다른 화면은 `SelectState`·`SelectSource`)을 새 렌더러에 보여 준다. 이름과 번호의 대응은
//! `prismic_skin::pskin_map`에 있다. 시험 기간에 두 경로가 같은 값을 보게 하려는 것이고, 옛 경로를 지울 때
//! 앱이 이름으로 직접 값을 주도록 바꾼다(docs/adr/0040-native-skin-format.md).

use prismic_pskin::expr::{Slot, Values};
use prismic_pskin::model::{NoteChartKind, OffsetId};
use prismic_pskin::names::{PropId, SYSTEM_OFFSETS, TimerId};
use prismic_skin::pskin_map::{self, LegacyValues};
use prismic_skin::{
    OFFSET_HIDDEN_COVER, OFFSET_JUDGE_1P, OFFSET_LANECOVER, OFFSET_LIFT, OFFSET_NOTES_1P,
    OFFSET_SCRATCHANGLE_1P, SystemOps,
};

use super::charts::legacy_note_chart_kind;
use super::{NativeBar, NativeBarList, NativeSource, OffsetValue, RunningTimer};
use crate::result_graph::{BpmGraph, GaugeHistory, NoteColumn, TIMING_WINDOW_COUNT, TimingHistory};
use crate::select_draw::{SelectSource, SelectState};
use crate::skin_draw::{DstOffset, PlaySource};
use crate::skin_state::{GaugeScale, SkinClock, SkinState};

/// `names::SYSTEM_OFFSETS` 순서의 LR2 오프셋 번호(docs/skin-format.md 4.3절).
const SYSTEM_OFFSET_NUMBERS: [i32; SYSTEM_OFFSETS.len()] = [
    OFFSET_SCRATCHANGLE_1P,
    OFFSET_LIFT,
    OFFSET_LANECOVER,
    OFFSET_HIDDEN_COVER,
    OFFSET_NOTES_1P,
    OFFSET_JUDGE_1P,
];

/// 장면 시작 타이머의 번호.
const LR2_TIMER_SCENE: i32 = 0;

/// 플레이 화면의 옛 경로 값을 `NativeSource`로 보여 준다.
pub struct LegacyPlaySource<'a> {
    /// `SkinState::update`를 `now_ns`로 불러 둔 상태.
    pub state: &'a SkinState,
    pub values: &'a dyn PlaySource,
    /// 로드 때 정해지는 op(차트 특성, 설정).
    pub system_ops: &'a SystemOps,
    /// `CompiledSkin::offsets` 순서의 사용자 오프셋 값.
    pub custom_offsets: &'a [OffsetValue],
    /// `TimingHistory::windows_ms`.
    pub timing_windows_ms: [[i64; 2]; TIMING_WINDOW_COUNT],
    pub now_ns: i64,
}

impl LegacyValues for LegacyPlaySource<'_> {
    fn number(&self, id: i32) -> Option<i32> {
        self.state.number(id).or_else(|| self.values.number(id))
    }

    fn button(&self, id: i32) -> Option<i32> {
        self.state.number(id).or_else(|| self.values.button(id))
    }

    fn rate(&self, id: i32) -> f32 {
        self.values.rate(id)
    }

    fn text(&self, id: i32) -> &str {
        self.values.text(id)
    }

    fn op(&self, id: i32) -> bool {
        self.system_ops.enabled.contains(&id) || self.state.op(id)
    }
}

impl Values for LegacyPlaySource<'_> {
    fn value(&self, id: PropId) -> Slot {
        pskin_map::value(id, self)
    }

    fn timer_on(&self, id: TimerId) -> bool {
        NativeSource::timer(self, id).is_some()
    }
}

impl NativeSource for LegacyPlaySource<'_> {
    fn timer(&self, id: TimerId) -> Option<RunningTimer> {
        let number = pskin_map::timer_number(id)?;
        self.state.running_timer(number, self.now_ns)
    }

    fn offset(&self, id: OffsetId) -> OffsetValue {
        match SYSTEM_OFFSET_NUMBERS.get(usize::from(id.0)) {
            Some(&number) => offset_value(self.state.offset(number)),
            None => custom_offset(self.custom_offsets, id),
        }
    }

    fn text(&self, id: PropId) -> &str {
        pskin_map::text(id, self)
    }

    fn gauge_scale(&self) -> Option<GaugeScale> {
        Some(self.state.gauge().1)
    }

    fn timing_history(&self) -> Option<TimingHistory<'_>> {
        Some(TimingHistory {
            recent: self.state.recent_offsets(),
            windows_ms: self.timing_windows_ms,
        })
    }

    fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
        self.values.note_distribution(legacy_note_chart_kind(kind))
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        self.values.bpm_graph()
    }
}

/// 곡 선택·결정·결과 화면의 옛 경로 값을 `NativeSource`로 보여 준다.
pub struct LegacyScreenSource<'a> {
    /// `SelectState::update`를 `now_ns`로 불러 둔 상태.
    pub state: &'a SelectState,
    pub values: &'a dyn SelectSource,
    /// `CompiledSkin::offsets` 순서의 사용자 오프셋 값.
    pub custom_offsets: &'a [OffsetValue],
    pub now_ns: i64,
}

impl LegacyValues for LegacyScreenSource<'_> {
    fn number(&self, id: i32) -> Option<i32> {
        self.values.number(id)
    }

    fn button(&self, id: i32) -> Option<i32> {
        self.values.button(id)
    }

    fn rate(&self, id: i32) -> f32 {
        self.values.rate(id)
    }

    fn text(&self, id: i32) -> &str {
        self.values.text(id)
    }

    fn op(&self, id: i32) -> bool {
        self.values.op(id)
    }
}

impl Values for LegacyScreenSource<'_> {
    fn value(&self, id: PropId) -> Slot {
        pskin_map::value(id, self)
    }

    fn timer_on(&self, id: TimerId) -> bool {
        NativeSource::timer(self, id).is_some()
    }
}

impl NativeSource for LegacyScreenSource<'_> {
    fn timer(&self, id: TimerId) -> Option<RunningTimer> {
        let started_ns = match pskin_map::timer_number(id)? {
            LR2_TIMER_SCENE => self.state.scene_start_ns(),
            number => self.state.timer_started_ns(usize::try_from(number).ok()?)?,
        };
        Some(RunningTimer::since(started_ns, self.now_ns))
    }

    /// 게임이 정하는 오프셋(LIFT 등)은 플레이 화면에만 있다.
    fn offset(&self, id: OffsetId) -> OffsetValue {
        custom_offset(self.custom_offsets, id)
    }

    fn text(&self, id: PropId) -> &str {
        pskin_map::text(id, self)
    }

    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        self.values.gauge_history()
    }

    fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
        self.values.note_distribution(legacy_note_chart_kind(kind))
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        self.values.bpm_graph()
    }

    fn bar_list(&self) -> Option<&dyn NativeBarList> {
        (self.values.bar_count() > 0).then_some(self as &dyn NativeBarList)
    }
}

impl NativeBarList for LegacyScreenSource<'_> {
    fn list_id(&self) -> u64 {
        self.values.bar_list_id()
    }

    fn bar_count(&self) -> usize {
        self.values.bar_count()
    }

    fn bar(&self, index: usize) -> NativeBar<'_> {
        let bar = self.values.bar(index);
        NativeBar {
            kind: bar.kind,
            title: bar.title,
            level: bar.level,
            difficulty: bar.difficulty,
            lamp: native_lamp(bar.lamp),
            labels: bar.labels,
            lamp_distribution: LAMP_NUMBERS.map(|number| bar.lamp_distribution[number]),
            rank_distribution: bar.rank_distribution,
        }
    }

    fn selected_bar(&self) -> usize {
        self.values.selected_bar()
    }

    fn classic_scroll(&self) -> f32 {
        self.values.bar_scroll()
    }
}

/// `bar.lamp` 열거형 순서(no-play, failed, clear, full-combo)의 LR2 램프 번호. 게임은 이 네 램프만 쓴다.
const LAMP_NUMBERS: [usize; prismic_pskin::model::BAR_LAMP_KIND_COUNT] = [0, 1, 3, 6];

fn native_lamp(lr2_lamp: usize) -> usize {
    LAMP_NUMBERS
        .iter()
        .position(|&number| number == lr2_lamp)
        .unwrap_or(0)
}

/// 시스템 오프셋이거나 앱이 값을 주지 않은 오프셋은 0이다.
fn custom_offset(custom_offsets: &[OffsetValue], id: OffsetId) -> OffsetValue {
    usize::from(id.0)
        .checked_sub(SYSTEM_OFFSET_NUMBERS.len())
        .and_then(|index| custom_offsets.get(index))
        .copied()
        .unwrap_or_default()
}

fn offset_value(offset: DstOffset) -> OffsetValue {
    OffsetValue {
        x_px: offset.x_px,
        up_px: offset.up_px,
        w_px: offset.w_px,
        h_px: offset.h_px,
        alpha: offset.alpha,
        angle_deg: offset.angle_deg,
    }
}
