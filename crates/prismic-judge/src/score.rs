use crate::{JudgeEvent, Judgment};

/// 판정 결과 집계. IIDX 규칙을 따른다.
/// 근거: https://iidx.org/compendium/exscore (EX SCORE: PGREAT 2점, GREAT 1점)
/// https://iidx.org/compendium/gauges_and_timing (BAD·POOR는 콤보를 끊고 空POOR는 끊지 않는다)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScoreBoard {
    counts: [u32; Judgment::COUNT],
    early_counts: [u32; Judgment::COUNT],
    late_counts: [u32; Judgment::COUNT],
    combo: u32,
    max_combo: u32,
    ex_score: u32,
}

impl ScoreBoard {
    pub fn apply(&mut self, event: &JudgeEvent) {
        self.counts[event.judgment.index()] += 1;
        // offset 0은 FAST로 센다. beatoraja는 `노트 시각 − 입력 시각 >= 0`을 fast로 본다(`JudgeManager`의 dmtime).
        // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/JudgeManager.java
        if event.offset_ns <= 0 {
            self.early_counts[event.judgment.index()] += 1;
        } else {
            self.late_counts[event.judgment.index()] += 1;
        }
        match event.judgment {
            Judgment::PGreat | Judgment::Great | Judgment::Good => {
                self.combo += 1;
                self.max_combo = self.max_combo.max(self.combo);
            }
            Judgment::Bad | Judgment::Poor => self.combo = 0,
            Judgment::EmptyPoor => {}
        }
        self.ex_score += match event.judgment {
            Judgment::PGreat => 2,
            Judgment::Great => 1,
            _ => 0,
        };
    }

    pub fn count(&self, judgment: Judgment) -> u32 {
        self.counts[judgment.index()]
    }

    /// 입력이 노트보다 이르거나 같았던(FAST) 판정 수.
    pub fn early_count(&self, judgment: Judgment) -> u32 {
        self.early_counts[judgment.index()]
    }

    /// 입력이 노트보다 늦었던(SLOW) 판정 수. 놓친 노트(POOR)는 모두 여기에 든다.
    pub fn late_count(&self, judgment: Judgment) -> u32 {
        self.late_counts[judgment.index()]
    }

    pub fn combo(&self) -> u32 {
        self.combo
    }

    pub fn max_combo(&self) -> u32 {
        self.max_combo
    }

    pub fn ex_score(&self) -> u32 {
        self.ex_score
    }
}
