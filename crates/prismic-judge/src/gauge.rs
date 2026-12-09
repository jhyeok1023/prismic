use prismic_bms::{Chart, ChartTotal, NoteKind};

use crate::{JudgeEvent, Judgment};

// IIDX NORMAL 게이지(%). 근거: https://iidx.org/compendium/gauges_and_timing (Gauges 표의 NORMAL 행:
// 시작 22%, 클리어 80%, PGREAT·GREAT +a, GOOD +a/2, BAD −2, POOR −6, 空POOR −2)
const START_PERCENT: f64 = 22.0;
const CLEAR_PERCENT: f64 = 80.0;
const MAX_PERCENT: f64 = 100.0;
// IIDX 하한 자료를 찾지 못해 사용자 결정으로 2%를 쓴다(LR2·beatoraja NORMAL 게이지 하한과 같다).
const MIN_PERCENT: f64 = 2.0;
const GOOD_GAIN_RATIO: f64 = 0.5;
const BAD_LOSS_PERCENT: f64 = 2.0;
const POOR_LOSS_PERCENT: f64 = 6.0;
const EMPTY_POOR_LOSS_PERCENT: f64 = 2.0;

// `#TOTAL`이 없을 때 쓰는 IIDX 식 TOTAL = 7.605 × N ÷ (0.01 × N + 6.5).
// 근거: https://hitkey.bms.ms/cmds.htm#TOTAL
const DEFAULT_TOTAL_SCALE: f64 = 7.605;
const DEFAULT_TOTAL_NOTE_WEIGHT: f64 = 0.01;
const DEFAULT_TOTAL_OFFSET: f64 = 6.5;

/// 판정 대상 노트 수. CN은 시작과 끝을 따로 판정하므로 2개로 센다. 지뢰는 세지 않는다.
/// 최대 EX 점수는 이 값의 2배다.
pub fn judged_note_count(chart: &Chart) -> u32 {
    chart
        .notes
        .iter()
        .map(|note| match note.kind {
            NoteKind::Normal => 1,
            NoteKind::Long { .. } => 2,
            NoteKind::Mine { .. } => 0,
        })
        .sum()
}

/// 게이지 회복량을 정하는 TOTAL. `#TOTAL`이 없으면 IIDX 식으로 노트 수에서 계산한다.
/// bmson `total`은 그 IIDX 식 값에 대한 백분율이다.
pub fn chart_total(chart: &Chart) -> f64 {
    let default = || default_total(judged_note_count(chart));
    match chart.meta.total {
        Some(ChartTotal::Absolute(total)) => total,
        // https://bmson-spec.readthedocs.io/en/master/doc/index.html#bmsoninfo : total 100이
        // IIDX 식 회복량이다. beatoraja는 #TOTAL과 같은 절댓값으로 쓰지만 명세를 따른다(ADR 0035).
        Some(ChartTotal::PercentOfDefault(percent)) => percent / 100.0 * default(),
        None => default(),
    }
}

/// IIDX NORMAL 그루브 게이지. 회복량은 `#TOTAL`로 정한다: PGREAT 하나가 `TOTAL ÷ 노트 수`(%)를 올린다.
/// 노트 수는 `judged_note_count`다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrooveGauge {
    value_percent: f64,
    gain_percent: f64,
}

impl GrooveGauge {
    pub fn new(chart: &Chart) -> Self {
        let note_count = judged_note_count(chart);
        let total = chart_total(chart);
        let gain_percent = if note_count == 0 {
            0.0
        } else {
            total / f64::from(note_count)
        };
        Self {
            value_percent: START_PERCENT,
            gain_percent,
        }
    }

    pub fn apply(&mut self, event: &JudgeEvent) {
        let change_percent = match event.judgment {
            Judgment::PGreat | Judgment::Great => self.gain_percent,
            Judgment::Good => self.gain_percent * GOOD_GAIN_RATIO,
            Judgment::Bad => -BAD_LOSS_PERCENT,
            Judgment::Poor => -POOR_LOSS_PERCENT,
            Judgment::EmptyPoor => -EMPTY_POOR_LOSS_PERCENT,
        };
        self.value_percent = (self.value_percent + change_percent).clamp(MIN_PERCENT, MAX_PERCENT);
    }

    /// 현재 게이지(%). 2 이상 100 이하다.
    pub fn value_percent(&self) -> f64 {
        self.value_percent
    }

    /// PGREAT·GREAT 하나의 회복량(%).
    pub fn gain_percent(&self) -> f64 {
        self.gain_percent
    }

    /// 지금 곡이 끝나면 클리어인지.
    pub fn is_clear(&self) -> bool {
        self.value_percent >= CLEAR_PERCENT
    }

    /// 게이지 표시에서 클리어 구간이 시작하는 값(%).
    pub const CLEAR_PERCENT: f64 = CLEAR_PERCENT;
    /// 게이지 최댓값(%).
    pub const MAX_PERCENT: f64 = MAX_PERCENT;
}

fn default_total(note_count: u32) -> f64 {
    let notes = f64::from(note_count);
    DEFAULT_TOTAL_SCALE * notes / (DEFAULT_TOTAL_NOTE_WEIGHT * notes + DEFAULT_TOTAL_OFFSET)
}
