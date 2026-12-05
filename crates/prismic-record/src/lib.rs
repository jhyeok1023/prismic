#![forbid(unsafe_code)]

mod db;
mod store;

use std::collections::HashMap;

pub use db::{RecordDb, RecordError};
pub use store::RecordStore;

/// 차트 파일 바이트의 SHA-256(`prismic_bms::ChartMeta::sha256`).
pub type ChartSha256 = [u8; 32];

/// 판정 종류 수. 배열 순서는 PGREAT, GREAT, GOOD, BAD, POOR, 空POOR다(`prismic_judge::Judgment` 선언 순서).
pub const JUDGMENT_KIND_COUNT: usize = 6;
const BAD_INDEX: usize = 3;
const POOR_INDEX: usize = 4;

/// NORMAL 게이지만 있으므로 IIDX 램프 중 이 네 단계만 나온다. 순서가 램프의 높낮이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClearLamp {
    NoPlay,
    Failed,
    Clear,
    FullCombo,
}

impl ClearLamp {
    /// 플레이 한 번의 램프. `aborted`(플레이 중 ESC)면 게이지와 상관없이 FAILED다.
    ///
    /// FULL COMBO는 콤보를 끝까지 이은 것이다. 空POOR는 콤보를 끊지 않으므로 BAD·POOR만 본다.
    /// 게이지가 클리어 기준에 못 미쳐도 FULL COMBO다(사용자 결정).
    /// 근거: https://wikiwiki.jp/iidx/ゲームシステム (クリア: 「コンボを最後まで繋ぐと「F-COMBO」」,
    /// 判定: 空POORは「失敗判定ではあるがコンボが継続する」)
    pub fn of_play(
        aborted: bool,
        gauge_cleared: bool,
        counts: &[u32; JUDGMENT_KIND_COUNT],
    ) -> Self {
        let combo_breaks = counts[BAD_INDEX] + counts[POOR_INDEX];
        if aborted {
            Self::Failed
        } else if combo_breaks == 0 {
            Self::FullCombo
        } else if gauge_cleared {
            Self::Clear
        } else {
            Self::Failed
        }
    }

    pub fn is_clear(self) -> bool {
        self >= Self::Clear
    }

    /// DB에 저장하는 번호. 순서를 바꿔도 이 값은 바꾸지 않는다.
    const fn code(self) -> i64 {
        match self {
            Self::NoPlay => 0,
            Self::Failed => 1,
            Self::Clear => 2,
            Self::FullCombo => 3,
        }
    }

    fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::NoPlay,
            1 => Self::Failed,
            2 => Self::Clear,
            3 => Self::FullCombo,
            _ => return None,
        })
    }
}

/// 판정별 수. 인덱스는 `JUDGMENT_KIND_COUNT` 설명의 순서다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JudgmentCounts {
    pub total: [u32; JUDGMENT_KIND_COUNT],
    /// 입력이 노트보다 이르거나 같았던(FAST) 수.
    pub early: [u32; JUDGMENT_KIND_COUNT],
    /// 입력이 노트보다 늦었던(SLOW) 수.
    pub late: [u32; JUDGMENT_KIND_COUNT],
}

/// 플레이 한 번의 기록.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayRecord {
    pub chart_sha256: ChartSha256,
    /// 플레이가 끝난 UNIX 시각(ms).
    pub played_at_unix_ms: i64,
    /// `#RANDOM` 시드(`prismic_bms::Chart::random_seed`).
    pub random_seed: u64,
    pub lamp: ClearLamp,
    /// 플레이 중 ESC로 끝냈다.
    pub aborted: bool,
    pub ex_score: u32,
    pub max_combo: u32,
    /// BAD + POOR + 空POOR.
    pub miss_count: u32,
    /// 판정 대상 노트 수(`prismic_judge::judged_note_count`).
    pub note_count: u32,
    pub judgments: JudgmentCounts,
    pub gauge_percent: f64,
}

/// 차트 하나의 최고 기록. 램프, EX 점수, 콤보, 미스 카운트는 서로 다른 플레이에서 왔을 수 있다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BestRecord {
    pub lamp: ClearLamp,
    pub ex_score: u32,
    /// `ex_score`를 낸 플레이의 판정별 수.
    pub ex_score_counts: [u32; JUDGMENT_KIND_COUNT],
    pub max_combo: u32,
    /// 마지막 플레이의 판정 대상 노트 수. 점수율과 랭크의 분모다.
    pub note_count: u32,
    /// ESC로 끝낸 플레이만 있으면 `None`이다.
    pub miss_count: Option<u32>,
    pub play_count: u32,
    pub clear_count: u32,
}

impl BestRecord {
    /// `play`를 더한 최고 기록.
    ///
    /// IIDX는 램프, EX 점수, 미스 카운트를 따로 갱신하고 FAILED 플레이도 점수와 미스 카운트를 남긴다(사용자 결정).
    /// ESC로 끝낸 플레이는 중간까지만 친 점수이므로 FAILED 램프와 플레이 횟수만 남긴다(사용자 결정, IIDX에는 같은 기능이 없다).
    pub fn merged(previous: Option<&Self>, play: &PlayRecord) -> Self {
        let mut best = previous.copied().unwrap_or(Self {
            lamp: ClearLamp::NoPlay,
            ex_score: 0,
            ex_score_counts: [0; JUDGMENT_KIND_COUNT],
            max_combo: 0,
            note_count: 0,
            miss_count: None,
            play_count: 0,
            clear_count: 0,
        });
        best.lamp = best.lamp.max(play.lamp);
        best.play_count += 1;
        best.note_count = play.note_count;
        if play.lamp.is_clear() {
            best.clear_count += 1;
        }
        if play.aborted {
            return best;
        }
        let first_finished_play = best.miss_count.is_none();
        if first_finished_play || play.ex_score > best.ex_score {
            best.ex_score = play.ex_score;
            best.ex_score_counts = play.judgments.total;
        }
        best.max_combo = best.max_combo.max(play.max_combo);
        best.miss_count = Some(
            best.miss_count
                .map_or(play.miss_count, |miss| miss.min(play.miss_count)),
        );
        best
    }
}

/// 차트별 최고 기록.
pub type BestRecords = HashMap<ChartSha256, BestRecord>;

#[cfg(test)]
mod tests;
