use crate::{JudgeEvent, Judgment};

/// 판정 결과 집계. IIDX 규칙을 따른다.
/// 근거: https://iidx.org/compendium/exscore (EX SCORE: PGREAT 2점, GREAT 1점)
/// https://iidx.org/compendium/gauges_and_timing (BAD·POOR는 콤보를 끊고 空POOR는 끊지 않는다)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScoreBoard {
    counts: [u32; Judgment::COUNT],
    combo: u32,
    max_combo: u32,
    ex_score: u32,
}

impl ScoreBoard {
    pub fn apply(&mut self, event: &JudgeEvent) {
        self.counts[event.judgment.index()] += 1;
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
