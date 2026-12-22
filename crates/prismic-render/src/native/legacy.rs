//! 옛 경로가 쓰는 값(`SkinState`, `PlaySource`, 로드 때 op)을 새 렌더러에 보여 준다. 이름과 번호의 대응은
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
use super::{NativeSource, OffsetValue};
use crate::result_graph::{BpmGraph, NoteColumn, TIMING_WINDOW_COUNT, TimingHistory};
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
        self.timer_elapsed_ms(id).is_some()
    }
}

impl NativeSource for LegacyPlaySource<'_> {
    fn timer_elapsed_ms(&self, id: TimerId) -> Option<f32> {
        let number = pskin_map::timer_number(id)?;
        self.state
            .timer_ms(number, self.now_ns)
            .map(|elapsed_ms| elapsed_ms as f32)
    }

    fn offset(&self, id: OffsetId) -> OffsetValue {
        let index = usize::from(id.0);
        match SYSTEM_OFFSET_NUMBERS.get(index) {
            Some(&number) => offset_value(self.state.offset(number)),
            None => self
                .custom_offsets
                .get(index - SYSTEM_OFFSET_NUMBERS.len())
                .copied()
                .unwrap_or_default(),
        }
    }

    fn text(&self, id: PropId) -> &str {
        pskin_map::text(id, self)
    }

    fn gauge_scale(&self) -> GaugeScale {
        self.state.gauge().1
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
