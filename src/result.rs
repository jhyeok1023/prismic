//! 플레이 결과. 결과 화면 스킨에 보여줄 값을 만든다.

use std::path::PathBuf;

use prismic_bms::{Chart, NoteKind};
use prismic_judge::{GrooveGauge, Judgment, ScoreBoard, judged_note_count};
use prismic_library::Difficulty;
use prismic_skin::SystemOps;

use crate::select_skin::{ScreenValues, SystemImagePaths, SystemPresence, difficulty_number};

/// beatoraja `SkinProperty`의 번호들. 결과 화면 스킨(LITONE5)이 쓰는 것만 둔다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
mod property {
    pub const OPTION_RESULT_CLEAR: i32 = 90;
    pub const OPTION_RESULT_FAIL: i32 = 91;
    /// 150 = 난이도 없음, 151~155 = BEGINNER~INSANE.
    pub const OPTION_DIFFICULTY0: i32 = 150;
    pub const OPTION_DIFFICULTY5: i32 = 155;
    pub const OPTION_7KEYSONG: i32 = 160;
    pub const OPTION_NO_LN: i32 = 172;
    pub const OPTION_LN: i32 = 173;
    pub const OPTION_NO_STAGEFILE: i32 = 190;
    pub const OPTION_STAGEFILE: i32 = 191;
    pub const OPTION_NO_REPLAYDATA: i32 = 196;
    /// 300~307 = 이번 점수의 AAA~F.
    pub const OPTION_RESULT_AAA_1P: i32 = 300;
    pub const OPTION_RESULT_F_1P: i32 = 307;
    /// 340~347 = 지금까지 친 노트 기준 AAA~F. 결과 화면에서는 이번 점수와 같다.
    pub const OPTION_NOW_AAA_1P: i32 = 340;
    pub const OPTION_NOW_F_1P: i32 = 347;
    pub const OPTION_NO_REPLAYDATA2: i32 = 1196;
    pub const OPTION_NO_REPLAYDATA3: i32 = 1199;
    pub const OPTION_NO_REPLAYDATA4: i32 = 1202;
    pub const OPTION_BAD_EXIST: i32 = 2244;
    pub const OPTION_POOR_EXIST: i32 = 2245;

    pub const NUMBER_SCORE: i32 = 71;
    pub const NUMBER_MAXCOMBO: i32 = 75;
    pub const NUMBER_MISSCOUNT: i32 = 76;
    pub const NUMBER_PLAYLEVEL: i32 = 96;
    pub const NUMBER_SCORE_RATE: i32 = 102;
    pub const NUMBER_SCORE_RATE_AFTERDOT: i32 = 103;
    pub const NUMBER_TOTALNOTES2: i32 = 106;
    pub const NUMBER_GROOVEGAUGE: i32 = 107;
    /// 110~114 = PGREAT, GREAT, GOOD, BAD, POOR.
    pub const NUMBER_PERFECT: i32 = 110;
    pub const NUMBER_POOR: i32 = 114;
    pub const NUMBER_GROOVEGAUGE_AFTERDOT: i32 = 407;
    /// 410~419 = PGREAT~POOR의 FAST, SLOW가 번갈아 온다.
    pub const NUMBER_EARLY_PERFECT: i32 = 410;
    pub const NUMBER_LATE_POOR: i32 = 419;
    /// 空POOR.
    pub const NUMBER_MISS: i32 = 420;
    pub const NUMBER_EARLY_MISS: i32 = 421;
    pub const NUMBER_LATE_MISS: i32 = 422;
    pub const NUMBER_TOTALEARLY: i32 = 423;
    pub const NUMBER_TOTALLATE: i32 = 424;

    pub const STRING_TITLE: i32 = 10;
    pub const STRING_SUBTITLE: i32 = 11;
    pub const STRING_FULLTITLE: i32 = 12;
    pub const STRING_GENRE: i32 = 13;
    pub const STRING_ARTIST: i32 = 14;
    pub const STRING_SUBARTIST: i32 = 15;
    pub const STRING_FULLARTIST: i32 = 16;
}

/// 결과 스킨의 `#IF`는 클리어 여부로 평가한다. LR2 결과 스킨은 로드 때 CLEAR/FAILED로 배경과 연출을 고른다.
pub(crate) fn result_skin_ops(clear: bool) -> SystemOps {
    let (on, off) = if clear {
        (property::OPTION_RESULT_CLEAR, property::OPTION_RESULT_FAIL)
    } else {
        (property::OPTION_RESULT_FAIL, property::OPTION_RESULT_CLEAR)
    };
    SystemOps {
        enabled: [on].into_iter().collect(),
        disabled: [off].into_iter().collect(),
    }
}

/// beatoraja 판정 번호 순서(PGREAT, GREAT, GOOD, BAD, POOR, 空POOR). 스킨 숫자 번호가 이 순서를 따른다.
const SKIN_JUDGMENT_ORDER: [Judgment; Judgment::COUNT] = [
    Judgment::PGreat,
    Judgment::Great,
    Judgment::Good,
    Judgment::Bad,
    Judgment::Poor,
    Judgment::EmptyPoor,
];
/// DJ LEVEL 단계 수. 0 = AAA … 7 = F.
const DJ_LEVEL_COUNT: i32 = 8;
const RATE_BASIS_POINTS: u64 = 10_000;
const BASIS_POINTS_PER_PERCENT: u64 = 100;
const GAUGE_TENTHS_PER_PERCENT: f64 = 10.0;

/// 곡 하나의 플레이 결과.
#[derive(Debug, Clone)]
pub(crate) struct PlayResult {
    score: ScoreBoard,
    /// 판정 대상 노트 수(`judged_note_count`).
    note_count: u32,
    gauge_percent: f64,
    clear: bool,
    has_long_notes: bool,
    title: String,
    subtitle: String,
    full_title: String,
    genre: String,
    artist: String,
    sub_artist: String,
    full_artist: String,
    play_level: Option<u8>,
    difficulty: Difficulty,
    stage_file: Option<PathBuf>,
    banner: Option<PathBuf>,
}

impl PlayResult {
    /// `aborted`면 게이지와 상관없이 FAILED다(플레이 중 ESC).
    pub(crate) fn new(
        chart: &Chart,
        score: &ScoreBoard,
        gauge: &GrooveGauge,
        aborted: bool,
    ) -> Self {
        let meta = &chart.meta;
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let title = text(&meta.title);
        let subtitle = text(&meta.subtitle);
        let artist = text(&meta.artist);
        let sub_artist = text(&meta.sub_artist);
        Self {
            score: *score,
            note_count: judged_note_count(chart),
            gauge_percent: gauge.value_percent(),
            clear: !aborted && gauge.is_clear(),
            has_long_notes: chart
                .notes
                .iter()
                .any(|note| matches!(note.kind, NoteKind::Long { .. })),
            full_title: join_nonempty(&title, &subtitle),
            full_artist: join_nonempty(&artist, &sub_artist),
            title,
            subtitle,
            genre: text(&meta.genre),
            artist,
            sub_artist,
            play_level: meta.play_level,
            difficulty: Difficulty::from_bms(meta.difficulty),
            stage_file: meta.stage_file.clone(),
            banner: meta.banner.clone(),
        }
    }

    pub(crate) fn is_clear(&self) -> bool {
        self.clear
    }

    pub(crate) fn system_images(&self) -> SystemImagePaths<'_> {
        SystemImagePaths {
            stage_file: self.stage_file.as_deref(),
            banner: self.banner.as_deref(),
        }
    }

    fn max_ex_score(&self) -> u32 {
        self.note_count * 2
    }

    fn count_of_skin_index(&self, index: usize, early: Option<bool>) -> Option<u32> {
        let judgment = *SKIN_JUDGMENT_ORDER.get(index)?;
        Some(match early {
            None => self.score.count(judgment),
            Some(true) => self.score.early_count(judgment),
            Some(false) => self.score.late_count(judgment),
        })
    }

    /// GREAT부터 空POOR까지의 FAST(또는 SLOW) 합. PGREAT는 빼는 beatoraja `NUMBER_TOTALEARLY`를 따른다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/IntegerPropertyFactory.java
    fn total_early_or_late(&self, early: bool) -> u32 {
        SKIN_JUDGMENT_ORDER[1..]
            .iter()
            .map(|&judgment| {
                if early {
                    self.score.early_count(judgment)
                } else {
                    self.score.late_count(judgment)
                }
            })
            .sum()
    }

    /// 점수율(EX 점수 ÷ 최대 EX 점수)의 1/10000 단위, 버림.
    fn rate_basis_points(&self) -> u64 {
        let max = u64::from(self.max_ex_score());
        if max == 0 {
            return 0;
        }
        u64::from(self.score.ex_score()) * RATE_BASIS_POINTS / max
    }

    /// beatoraja는 0보다 크고 0.1 미만이면 소수점 아래를 1로 보여준다(0.0%로 보이지 않게).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/IntegerPropertyFactory.java
    fn gauge_after_dot(&self) -> i32 {
        let tenths = self.gauge_percent * GAUGE_TENTHS_PER_PERCENT;
        let tenths = if tenths > 0.0 && tenths < 1.0 {
            1.0
        } else {
            tenths
        };
        (tenths as i32) % 10
    }
}

fn join_nonempty(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (_, true) => first.to_owned(),
        (true, false) => second.to_owned(),
        (false, false) => format!("{first} {second}"),
    }
}

/// IIDX DJ LEVEL: 0 = AAA … 7 = F. AAA는 최대 EX 점수의 8/9 이상, AA는 7/9 이상 … E는 2/9 이상, 그 아래는 F다.
/// 근거: https://iidx.org/compendium/exscore (DJ LEVEL 표)
pub(crate) fn dj_level(ex_score: u32, max_ex_score: u32) -> i32 {
    let ex = u64::from(ex_score) * 9;
    let max = u64::from(max_ex_score);
    (0..DJ_LEVEL_COUNT - 1)
        .find(|&level| ex >= max * (8 - level) as u64)
        .unwrap_or(DJ_LEVEL_COUNT - 1)
}

/// 이전 기록이 없으므로 기록 비교(갱신, 이전 랭크, 타깃)는 모르는 op·숫자로 두어 그리지 않는다.
impl ScreenValues for PlayResult {
    fn op(&self, id: i32, presence: SystemPresence) -> bool {
        use property::*;
        let rank = dj_level(self.score.ex_score(), self.max_ex_score());
        match id {
            OPTION_RESULT_CLEAR => self.clear,
            OPTION_RESULT_FAIL => !self.clear,
            OPTION_DIFFICULTY0..=OPTION_DIFFICULTY5 => {
                id - OPTION_DIFFICULTY0 == difficulty_number(self.difficulty) as i32
            }
            OPTION_7KEYSONG => true,
            OPTION_NO_LN => !self.has_long_notes,
            OPTION_LN => self.has_long_notes,
            OPTION_NO_STAGEFILE => !presence.stage_file,
            OPTION_STAGEFILE => presence.stage_file,
            OPTION_RESULT_AAA_1P..=OPTION_RESULT_F_1P => id - OPTION_RESULT_AAA_1P == rank,
            OPTION_NOW_AAA_1P..=OPTION_NOW_F_1P => id - OPTION_NOW_AAA_1P == rank,
            OPTION_NO_REPLAYDATA
            | OPTION_NO_REPLAYDATA2
            | OPTION_NO_REPLAYDATA3
            | OPTION_NO_REPLAYDATA4 => true,
            OPTION_BAD_EXIST => self.score.count(Judgment::Bad) > 0,
            OPTION_POOR_EXIST => self.score.count(Judgment::Poor) > 0,
            _ => false,
        }
    }

    fn number(&self, id: i32) -> Option<i32> {
        use property::*;
        let value = match id {
            NUMBER_SCORE => self.score.ex_score(),
            NUMBER_MAXCOMBO => self.score.max_combo(),
            // beatoraja `ScoreData.minbp`처럼 BAD, POOR, 空POOR를 더한다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/ScoreData.java
            NUMBER_MISSCOUNT => {
                self.score.count(Judgment::Bad)
                    + self.score.count(Judgment::Poor)
                    + self.score.count(Judgment::EmptyPoor)
            }
            NUMBER_PLAYLEVEL => u32::from(self.play_level?),
            NUMBER_SCORE_RATE => (self.rate_basis_points() / BASIS_POINTS_PER_PERCENT) as u32,
            NUMBER_SCORE_RATE_AFTERDOT => {
                (self.rate_basis_points() % BASIS_POINTS_PER_PERCENT) as u32
            }
            NUMBER_TOTALNOTES2 => self.note_count,
            NUMBER_GROOVEGAUGE => return Some(self.gauge_percent as i32),
            NUMBER_GROOVEGAUGE_AFTERDOT => return Some(self.gauge_after_dot()),
            NUMBER_PERFECT..=NUMBER_POOR => {
                self.count_of_skin_index((id - NUMBER_PERFECT) as usize, None)?
            }
            NUMBER_EARLY_PERFECT..=NUMBER_LATE_POOR => {
                let offset = id - NUMBER_EARLY_PERFECT;
                self.count_of_skin_index((offset / 2) as usize, Some(offset % 2 == 0))?
            }
            NUMBER_MISS => self.score.count(Judgment::EmptyPoor),
            NUMBER_EARLY_MISS => self.score.early_count(Judgment::EmptyPoor),
            NUMBER_LATE_MISS => self.score.late_count(Judgment::EmptyPoor),
            NUMBER_TOTALEARLY => self.total_early_or_late(true),
            NUMBER_TOTALLATE => self.total_early_or_late(false),
            _ => return None,
        };
        i32::try_from(value).ok()
    }

    fn text(&self, id: i32) -> &str {
        use property::*;
        match id {
            STRING_TITLE => &self.title,
            STRING_SUBTITLE => &self.subtitle,
            STRING_FULLTITLE => &self.full_title,
            STRING_GENRE => &self.genre,
            STRING_ARTIST => &self.artist,
            STRING_SUBARTIST => &self.sub_artist,
            STRING_FULLARTIST => &self.full_artist,
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use prismic_bms::{Lane, Note};
    use prismic_judge::{JudgeEvent, NotePart};

    use super::*;

    #[test]
    fn dj_level_thresholds_are_ninths_of_max() {
        assert_eq!(dj_level(1600, 1800), 0);
        assert_eq!(dj_level(1599, 1800), 1);
        assert_eq!(dj_level(1400, 1800), 1);
        assert_eq!(dj_level(1399, 1800), 2);
        assert_eq!(dj_level(400, 1800), 6);
        assert_eq!(dj_level(399, 1800), 7);
        assert_eq!(dj_level(0, 1800), 7);
    }

    fn chart_with_notes(kinds: &[NoteKind]) -> Chart {
        let mut chart =
            prismic_bms::load_chart(b"#TITLE Song\n#SUBTITLE [A]\n#PLAYLEVEL 12\n#00111:01\n")
                .expect("chart");
        chart.notes = kinds
            .iter()
            .enumerate()
            .map(|(index, &kind)| Note {
                lane: Lane::Key1,
                time_ns: index as i64,
                beat: index as f64,
                keysound: None,
                kind,
            })
            .collect();
        chart
    }

    fn apply(score: &mut ScoreBoard, judgment: Judgment, offset_ns: i64) {
        score.apply(&JudgeEvent {
            note_index: 0,
            part: NotePart::Head,
            judgment,
            offset_ns,
        });
    }

    #[test]
    fn values_follow_beatoraja_numbers() {
        let chart = chart_with_notes(&[NoteKind::Normal, NoteKind::Normal, NoteKind::Normal]);
        let mut score = ScoreBoard::default();
        apply(&mut score, Judgment::PGreat, -1);
        apply(&mut score, Judgment::Great, 5);
        apply(&mut score, Judgment::Poor, 100);
        apply(&mut score, Judgment::EmptyPoor, -50);
        let gauge = GrooveGauge::new(&chart);
        let result = PlayResult::new(&chart, &score, &gauge, false);

        assert_eq!(result.number(property::NUMBER_SCORE), Some(3));
        assert_eq!(result.number(property::NUMBER_TOTALNOTES2), Some(3));
        assert_eq!(result.number(property::NUMBER_SCORE_RATE), Some(50));
        assert_eq!(result.number(property::NUMBER_SCORE_RATE_AFTERDOT), Some(0));
        assert_eq!(result.number(property::NUMBER_PERFECT), Some(1));
        assert_eq!(result.number(property::NUMBER_POOR), Some(1));
        assert_eq!(result.number(property::NUMBER_EARLY_PERFECT), Some(1));
        assert_eq!(result.number(property::NUMBER_EARLY_PERFECT + 3), Some(1));
        assert_eq!(result.number(property::NUMBER_MISS), Some(1));
        assert_eq!(result.number(property::NUMBER_MISSCOUNT), Some(2));
        assert_eq!(result.number(property::NUMBER_TOTALEARLY), Some(1));
        assert_eq!(result.number(property::NUMBER_TOTALLATE), Some(2));
        assert_eq!(result.number(property::NUMBER_PLAYLEVEL), Some(12));
        assert_eq!(result.number(170), None);
        assert_eq!(result.text(property::STRING_FULLTITLE), "Song [A]");

        let presence = SystemPresence::default();
        assert!(result.op(property::OPTION_RESULT_FAIL, presence));
        assert!(result.op(property::OPTION_RESULT_AAA_1P + 4, presence));
        assert!(result.op(property::OPTION_POOR_EXIST, presence));
        assert!(!result.op(property::OPTION_BAD_EXIST, presence));
        assert!(result.op(property::OPTION_NO_LN, presence));
        assert!(result.op(property::OPTION_NO_STAGEFILE, presence));
    }

    #[test]
    fn aborted_play_is_a_failure_even_with_a_full_gauge() {
        let chart = chart_with_notes(&[NoteKind::Normal]);
        let mut gauge = GrooveGauge::new(&chart);
        for _ in 0..100 {
            gauge.apply(&JudgeEvent {
                note_index: 0,
                part: NotePart::Head,
                judgment: Judgment::PGreat,
                offset_ns: 0,
            });
        }
        assert!(gauge.is_clear());
        let presence = SystemPresence::default();
        let finished = PlayResult::new(&chart, &ScoreBoard::default(), &gauge, false);
        assert!(finished.op(property::OPTION_RESULT_CLEAR, presence));
        let aborted = PlayResult::new(&chart, &ScoreBoard::default(), &gauge, true);
        assert!(aborted.op(property::OPTION_RESULT_FAIL, presence));
    }
}
