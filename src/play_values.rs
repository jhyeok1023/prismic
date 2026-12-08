//! 플레이 화면 스킨에 보여줄 값(점수, 판정 수, BPM, 시간, 곡 정보). 번호는 beatoraja `SkinProperty`다.
//! 값의 정의는 beatoraja `IntegerPropertyFactory`·`RateType`을 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/IntegerPropertyFactory.java

use std::collections::BTreeSet;

use prismic_bms::{Chart, LaneOption, SpeedChange};
use prismic_judge::{Judgment, ScoreBoard, judged_note_count};
use prismic_library::ChartDetails;
use prismic_record::BestRecord;
use prismic_render::{
    BpmGraph, GreenNumber, LaneCover, NoteColumn, PlaySource, ScrollMap, lane_beats,
};
use prismic_skin::NoteChartKind;

use crate::pacemaker::{Target, TargetScore, all_target_names};
use crate::result::{
    BASIS_POINTS_PER_PERCENT, NoteDistribution, SKIN_JUDGMENT_ORDER, dj_level, join_nonempty,
    points_to_next_dj_level, rate_basis_points, signed,
};
use crate::skin_budget::ChartSizes;
use crate::skin_property::*;

const NANOS_PER_MILLI: i64 = 1_000_000;
const MILLIS_PER_SECOND: i64 = 1000;
const SECONDS_PER_MINUTE: i64 = 60;
const MILLIS_PER_MINUTE: f64 = 60_000.0;
/// beatoraja `PlayConfig`의 HS 고정 번호 1(FIX_HISPEED_STARTBPM). IIDX FHS는 곡 시작 BPM으로 녹색 숫자를 맞춘다(ADR 0012).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/PlayConfig.java
const HSFIX_START_BPM: i32 = 1;
/// beatoraja `NUMBER_TIMELEFT_*`는 남은 시간에 1초를 더해 0초가 되는 순간이 곡 끝이 되게 한다.
const TIME_LEFT_ROUND_UP_MS: i64 = 1000;
/// HS 소수 둘째 자리까지(beatoraja `NUMBER_HISPEED_AFTERDOT`).
const HI_SPEED_HUNDREDTHS: f64 = 100.0;
/// 녹색 숫자 1 = 60fps 0.1프레임 = 1/600초. beatoraja `NUMBER_DURATION`(ms)은 녹색 × 5 / 3이다.
const DURATION_MS_PER_GREEN_NUMERATOR: u32 = 5;
const DURATION_MS_PER_GREEN_DENOMINATOR: u32 = 3;
/// 판정 종류(PGREAT~POOR) 수. 空POOR는 빈 곳을 친 것이라 노트 판정 수에 넣지 않는다.
const NOTE_JUDGMENT_COUNT: usize = 5;
const EMPTY_POOR_INDEX: usize = 5;

/// 곡을 읽을 때 정해지는 값. 플레이 중에는 바뀌지 않는다.
pub(crate) struct PlayInfo {
    title: String,
    subtitle: String,
    full_title: String,
    genre: String,
    artist: String,
    sub_artist: String,
    full_artist: String,
    play_level: Option<u8>,
    min_bpm: f64,
    max_bpm: f64,
    initial_bpm: f64,
    /// 판정 대상 노트 수(CN은 시작과 끝 2개).
    note_count: u32,
    /// 곡 진행과 남은 시간의 기준. 마지막 노트(CN은 끝)의 차트 시각이다.
    song_length_ns: i64,
    /// BPM 그래프(`#SRC_BPMCHART`).
    main_bpm: f64,
    speed_changes: Vec<SpeedChange>,
    /// 이 플레이 전 최고 기록.
    best: Option<BestRecord>,
    lane_option: LaneOption,
    target: TargetScore,
    /// 버튼 77(`Target::skin_index`).
    target_skin_index: i32,
}

impl PlayInfo {
    pub(crate) fn new(chart: &Chart, best: Option<BestRecord>) -> Self {
        let meta = &chart.meta;
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let title = text(&meta.title);
        let subtitle = text(&meta.subtitle);
        let artist = text(&meta.artist);
        let sub_artist = text(&meta.sub_artist);
        let details = ChartDetails::of(chart, false);
        let note_count = judged_note_count(chart);
        Self {
            full_title: join_nonempty(&title, &subtitle),
            full_artist: join_nonempty(&artist, &sub_artist),
            title,
            subtitle,
            genre: text(&meta.genre),
            artist,
            sub_artist,
            play_level: meta.play_level,
            min_bpm: details.min_bpm,
            max_bpm: details.max_bpm,
            initial_bpm: meta.initial_bpm,
            note_count,
            song_length_ns: details.length_ns,
            main_bpm: details.main_bpm,
            speed_changes: details.speed_changes,
            best,
            lane_option: LaneOption::Off,
            target: Target::default().score(best.map(|best| best.ex_score), note_count * 2),
            target_skin_index: Target::default().skin_index() as i32,
        }
    }

    pub(crate) fn song_length_ns(&self) -> i64 {
        self.song_length_ns
    }

    pub(crate) fn with_lane_option(mut self, lane_option: LaneOption) -> Self {
        self.lane_option = lane_option;
        self
    }

    pub(crate) fn lane_option(&self) -> LaneOption {
        self.lane_option
    }

    /// 타깃 점수는 이 플레이 전 최고 기록으로 정한다.
    pub(crate) fn with_target(mut self, target: Target) -> Self {
        self.target = target.score(self.best.map(|best| best.ex_score), self.max_ex_score());
        self.target_skin_index = target.skin_index() as i32;
        self
    }

    pub(crate) fn target(&self) -> TargetScore {
        self.target
    }

    /// 플레이 스킨 글자(`text`가 내는 문자열)에 나오는 문자. 이 곡의 글자는 플레이 중에 바뀌지 않으므로
    /// LR2 폰트 텍스처를 이 문자가 든 것만 읽는다. 스킨은 최고 기록을 읽기 전에 읽으므로 타깃 이름은 모두 넣는다.
    pub(crate) fn skin_text_chars(&self) -> BTreeSet<char> {
        [
            &self.title,
            &self.subtitle,
            &self.full_title,
            &self.genre,
            &self.artist,
            &self.sub_artist,
            &self.full_artist,
        ]
        .into_iter()
        .flat_map(|text| text.chars())
        .chain(all_target_names().flat_map(str::chars))
        .collect()
    }

    pub(crate) fn chart_sizes(&self) -> ChartSizes {
        ChartSizes {
            note_columns: (self.song_length_ns.max(0) / NANOS_PER_MILLI / MILLIS_PER_SECOND)
                as usize
                + 1,
            speed_changes: self.speed_changes.len(),
        }
    }

    fn max_ex_score(&self) -> u32 {
        self.note_count * 2
    }

    /// 모든 노트를 판정했고 콤보를 끊는 판정(BAD, POOR)이 없다. 空POOR는 콤보를 끊지 않는다.
    pub(crate) fn is_full_combo(&self, score: &ScoreBoard) -> bool {
        self.note_count > 0
            && judged_notes(score) == self.note_count
            && score.count(Judgment::Bad) == 0
            && score.count(Judgment::Poor) == 0
    }
}

/// 지금까지 판정한 노트 수(CN은 시작과 끝을 따로 센다).
fn judged_notes(score: &ScoreBoard) -> u32 {
    SKIN_JUDGMENT_ORDER[..NOTE_JUDGMENT_COUNT]
        .iter()
        .map(|&judgment| score.count(judgment))
        .sum()
}

/// 한 프레임의 플레이 값. 매 프레임 만들고 버린다(할당하지 않는다).
pub(crate) struct PlayView<'a> {
    pub info: &'a PlayInfo,
    pub score: &'a ScoreBoard,
    pub scroll: &'a ScrollMap,
    pub green_number: GreenNumber,
    pub lane_cover: LaneCover,
    /// 노트 분포 그래프(`#SRC_NOTECHART_1P`). 판정할 때마다 칸을 옮긴다.
    pub distribution: &'a NoteDistribution,
    /// 화면 차트 시각(ns).
    pub now_ns: i64,
}

impl PlayView<'_> {
    fn judged_notes(&self) -> u32 {
        judged_notes(self.score)
    }

    /// 지금까지 판정한 노트 기준 최고 기록 EX 점수(beatoraja `getNowBestScore`). 기록이 없으면 0이다.
    fn best_ex_score_now(&self) -> u32 {
        self.pro_rated(self.best_ex_score())
    }

    /// 지금까지 판정한 노트 기준 타깃 EX 점수. IIDX 자료가 없어 beatoraja `nowrivalscore`(내림)를 따른다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/ScoreDataProperty.java
    fn target_ex_score_now(&self) -> u32 {
        self.pro_rated(self.info.target.ex_score)
    }

    /// 곡 전체 점수 `ex_score`를 판정한 노트 비율만큼 줄인다.
    fn pro_rated(&self, ex_score: u32) -> u32 {
        if self.info.note_count == 0 {
            return 0;
        }
        (u64::from(ex_score) * u64::from(self.judged_notes()) / u64::from(self.info.note_count))
            as u32
    }

    fn target_rate_basis_points(&self) -> u64 {
        rate_basis_points(self.info.target.ex_score, self.info.max_ex_score())
    }

    fn best_ex_score(&self) -> u32 {
        self.info.best.map_or(0, |best| best.ex_score)
    }

    /// 지금까지 판정한 노트 기준 DJ LEVEL(0 = AAA … 7 = F).
    pub(crate) fn now_dj_level(&self) -> i32 {
        dj_level(self.score.ex_score(), self.judged_notes() * 2)
    }

    fn now_rate_basis_points(&self) -> u64 {
        rate_basis_points(self.score.ex_score(), self.judged_notes() * 2)
    }

    fn total_rate_basis_points(&self) -> u64 {
        rate_basis_points(self.score.ex_score(), self.info.max_ex_score())
    }

    fn elapsed_ms(&self) -> i64 {
        self.now_ns.max(0) / NANOS_PER_MILLI
    }

    fn time_left_ms(&self) -> i64 {
        ((self.info.song_length_ns - self.now_ns.max(0)) / NANOS_PER_MILLI + TIME_LEFT_ROUND_UP_MS)
            .max(0)
    }

    fn count(&self, index: usize, early: Option<bool>) -> Option<u32> {
        let judgment = *SKIN_JUDGMENT_ORDER.get(index)?;
        Some(match early {
            None => self.score.count(judgment),
            Some(true) => self.score.early_count(judgment),
            Some(false) => self.score.late_count(judgment),
        })
    }

    /// GREAT~空POOR의 FAST(또는 SLOW) 합. PGREAT는 뺀다(beatoraja `NUMBER_TOTALEARLY`).
    fn total_early_or_late(&self, early: bool) -> u32 {
        (1..=EMPTY_POOR_INDEX)
            .filter_map(|index| self.count(index, Some(early)))
            .sum()
    }

    fn rate_of(basis_points: u64) -> f32 {
        basis_points as f32 / (BASIS_POINTS_PER_PERCENT * 100) as f32
    }
}

/// 타깃(라이벌) 점수는 없으므로 타깃 숫자(108, 121, 151, 153)는 그리지 않는다(결과 화면과 같다).
impl PlayView<'_> {
    /// beatoraja `IntegerPropertyFactory.createDurationLanecoverProperty`(1312~1327): 번호 차이 `offset`의
    /// 0번 비트가 녹색 숫자(ms × 0.6), 1번 비트가 SUD+를 뺀 값, 그 위가 BPM(지금, main, 최소, 최대)이다.
    /// 가리지 않은 구간은 녹색 숫자와 같게 LIFT를 뺀다. BPM이 0(STOP)이면 그리지 않는다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/IntegerPropertyFactory.java
    fn duration_by_bpm(&self, offset: i32) -> Option<i32> {
        let green = offset % 2 == 1;
        let without_cover = offset % 4 >= 2;
        let bpm = match offset / 4 {
            0 => self.scroll.bpm_at(self.now_ns),
            1 => self.info.main_bpm,
            2 => self.info.min_bpm,
            _ => self.info.max_bpm,
        };
        let base_bpm = self.info.initial_bpm;
        if bpm <= 0.0 || base_bpm <= 0.0 {
            return None;
        }
        let lane_ms =
            lane_beats(self.green_number, base_bpm, self.lane_cover) * MILLIS_PER_MINUTE / bpm;
        let cover = if without_cover {
            0.0
        } else {
            self.lane_cover.sudden_fraction()
        };
        let visible_ms = lane_ms * (1.0 - cover - self.lane_cover.lift_fraction());
        let value = if green {
            visible_ms * f64::from(DURATION_MS_PER_GREEN_DENOMINATOR)
                / f64::from(DURATION_MS_PER_GREEN_NUMERATOR)
        } else {
            visible_ms
        };
        Some(value.round() as i32)
    }
}

impl PlaySource for PlayView<'_> {
    fn button(&self, id: i32) -> Option<i32> {
        match id {
            BUTTON_HSFIX => Some(HSFIX_START_BPM),
            BUTTON_RANDOM_1P => Some(self.info.lane_option.skin_index()),
            BUTTON_TARGET => Some(self.info.target_skin_index),
            _ => self.number(id),
        }
    }

    fn number(&self, id: i32) -> Option<i32> {
        let to_i32 = |value: u32| i32::try_from(value).ok();
        match id {
            NUMBER_MAXBPM => Some(self.info.max_bpm as i32),
            NUMBER_MINBPM => Some(self.info.min_bpm as i32),
            NUMBER_PLAYLEVEL => self.info.play_level.map(i32::from),
            // IIDX에는 EX 점수만 있으므로 점수(100)도 EX 점수로 보여준다.
            NUMBER_POINT | NUMBER_SCORE2 => to_i32(self.score.ex_score()),
            NUMBER_SCORE_RATE => {
                Some((self.now_rate_basis_points() / BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_SCORE_RATE_AFTERDOT => {
                Some((self.now_rate_basis_points() % BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_TOTAL_RATE => {
                Some((self.total_rate_basis_points() / BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_TOTAL_RATE_AFTERDOT => {
                Some((self.total_rate_basis_points() % BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_COMBO => to_i32(self.score.combo()),
            NUMBER_MAXCOMBO2 => to_i32(self.score.max_combo()),
            NUMBER_TOTALNOTES2 => to_i32(self.info.note_count),
            NUMBER_PERFECT..=NUMBER_POOR => {
                to_i32(self.count((id - NUMBER_PERFECT) as usize, None)?)
            }
            NUMBER_HIGHSCORE => to_i32(self.best_ex_score()),
            NUMBER_DIFF_HIGHSCORE => {
                signed(i64::from(self.score.ex_score()) - i64::from(self.best_ex_score_now()))
            }
            NUMBER_TARGET_SCORE | NUMBER_TARGET_SCORE2 => to_i32(self.info.target.ex_score),
            NUMBER_DIFF_TARGETSCORE => {
                signed(i64::from(self.score.ex_score()) - i64::from(self.target_ex_score_now()))
            }
            NUMBER_TARGET_SCORE_RATE | NUMBER_TARGET_SCORE_RATE2 => {
                Some((self.target_rate_basis_points() / BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_TARGET_SCORE_RATE_AFTERDOT | NUMBER_TARGET_SCORE_RATE_AFTERDOT2 => {
                Some((self.target_rate_basis_points() % BASIS_POINTS_PER_PERCENT) as i32)
            }
            NUMBER_DIFF_NEXTRANK => signed(points_to_next_dj_level(
                self.score.ex_score(),
                self.info.max_ex_score(),
            )),
            NUMBER_NOWBPM => Some(self.scroll.bpm_at(self.now_ns) as i32),
            NUMBER_PLAYTIME_MINUTE => {
                Some((self.elapsed_ms() / MILLIS_PER_SECOND / SECONDS_PER_MINUTE) as i32)
            }
            NUMBER_PLAYTIME_SECOND => {
                Some((self.elapsed_ms() / MILLIS_PER_SECOND % SECONDS_PER_MINUTE) as i32)
            }
            NUMBER_TIMELEFT_MINUTE => {
                Some((self.time_left_ms() / MILLIS_PER_SECOND / SECONDS_PER_MINUTE) as i32)
            }
            NUMBER_TIMELEFT_SECOND => {
                Some((self.time_left_ms() / MILLIS_PER_SECOND % SECONDS_PER_MINUTE) as i32)
            }
            NUMBER_HISPEED | NUMBER_HISPEED_AFTERDOT => {
                let hundredths = (self
                    .green_number
                    .hi_speed(self.info.initial_bpm, self.lane_cover)
                    * HI_SPEED_HUNDREDTHS) as i32;
                Some(if id == NUMBER_HISPEED {
                    hundredths / HI_SPEED_HUNDREDTHS as i32
                } else {
                    hundredths % HI_SPEED_HUNDREDTHS as i32
                })
            }
            NUMBER_DURATION => to_i32(
                self.green_number.0 * DURATION_MS_PER_GREEN_NUMERATOR
                    / DURATION_MS_PER_GREEN_DENOMINATOR,
            ),
            NUMBER_DURATION_GREEN => to_i32(self.green_number.0),
            NUMBER_DURATION_LANECOVER_ON..=NUMBER_MAXBPM_DURATION_GREEN_LANECOVER_OFF => {
                self.duration_by_bpm(id - NUMBER_DURATION_LANECOVER_ON)
            }
            NUMBER_LANECOVER1 => to_i32(self.lane_cover.active_sudden_white()),
            NUMBER_LIFT1 => to_i32(self.lane_cover.lift_white),
            NUMBER_EARLY_PERFECT..=NUMBER_LATE_POOR => {
                let offset = id - NUMBER_EARLY_PERFECT;
                to_i32(self.count((offset / 2) as usize, Some(offset % 2 == 0))?)
            }
            NUMBER_MISS => to_i32(self.count(EMPTY_POOR_INDEX, None)?),
            NUMBER_EARLY_MISS => to_i32(self.count(EMPTY_POOR_INDEX, Some(true))?),
            NUMBER_LATE_MISS => to_i32(self.count(EMPTY_POOR_INDEX, Some(false))?),
            NUMBER_TOTALEARLY => to_i32(self.total_early_or_late(true)),
            NUMBER_TOTALLATE => to_i32(self.total_early_or_late(false)),
            NUMBER_COMBOBREAK => {
                to_i32(self.score.count(Judgment::Bad) + self.score.count(Judgment::Poor))
            }
            _ => None,
        }
    }

    fn text(&self, id: i32) -> &str {
        let info = self.info;
        match id {
            STRING_TITLE => &info.title,
            STRING_SUBTITLE => &info.subtitle,
            STRING_FULLTITLE => &info.full_title,
            STRING_GENRE => &info.genre,
            STRING_ARTIST => &info.artist,
            STRING_SUBARTIST => &info.sub_artist,
            STRING_FULLARTIST => &info.full_artist,
            STRING_RIVAL => info.target.name,
            _ => "",
        }
    }

    fn rate(&self, id: i32) -> f32 {
        match id {
            RATE_LANECOVER | RATE_LANECOVER2 => self.lane_cover.sudden_fraction() as f32,
            RATE_MUSIC_PROGRESS | RATE_MUSIC_PROGRESS_BAR => {
                if self.info.song_length_ns <= 0 {
                    return 0.0;
                }
                (self.now_ns.max(0) as f64 / self.info.song_length_ns as f64).min(1.0) as f32
            }
            // beatoraja `RateType`는 110이 곡 전체 최대 EX 기준(`getRate`), 111이 판정한 노트 기준(`getNowRate`)이다.
            // 이름과 반대라서 헷갈리기 쉽다. 110을 판정한 노트 기준으로 주면 첫 PGREAT에서 스코어 그래프가 천장까지 찬다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/FloatPropertyFactory.java
            RATE_SCORE | RATE_EXSCORE => Self::rate_of(self.total_rate_basis_points()),
            RATE_SCORE_FINAL => Self::rate_of(self.now_rate_basis_points()),
            RATE_BESTSCORE_NOW => Self::rate_of(rate_basis_points(
                self.best_ex_score_now(),
                self.info.max_ex_score(),
            )),
            RATE_TARGETSCORE_NOW => Self::rate_of(rate_basis_points(
                self.target_ex_score_now(),
                self.info.max_ex_score(),
            )),
            // IIDX 스코어 그래프는 판정한 만큼만 올라가므로, 곡 끝 값을 처음부터 그리는 최종값 막대는 그리지 않는다
            // (사용자 결정, ADR 0034). beatoraja는 최고 기록·타깃 최종 비율을 준다.
            RATE_BESTSCORE | RATE_TARGETSCORE => 0.0,
            RATE_PGREAT..=RATE_POOR => {
                let count = self.count((id - RATE_PGREAT) as usize, None).unwrap_or(0);
                ratio(count, self.info.note_count)
            }
            RATE_MAXCOMBO => ratio(self.score.max_combo(), self.info.note_count),
            _ => 0.0,
        }
    }

    fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
        self.distribution.columns(kind)
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        Some(BpmGraph {
            changes: &self.info.speed_changes,
            main_bpm: self.info.main_bpm,
            min_bpm: self.info.min_bpm,
            max_bpm: self.info.max_bpm,
            length_ns: self.info.song_length_ns,
        })
    }
}

fn ratio(value: u32, total: u32) -> f32 {
    if total == 0 {
        0.0
    } else {
        (value as f32 / total as f32).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use prismic_bms::{Lane, Note, NoteKind};
    use prismic_judge::{JudgeEvent, NotePart};
    use prismic_record::ClearLamp;

    use super::*;

    const NANOS_PER_SECOND: i64 = 1_000_000_000;

    /// 1초 간격 노트 `count`개. 마지막 노트가 `(count - 1)`초다.
    fn chart(count: usize) -> Chart {
        let mut chart = prismic_bms::load_chart(
            b"#TITLE Song\n#SUBTITLE [A]\n#ARTIST Me\n#BPM 150\n#00111:01\n",
        )
        .expect("chart");
        chart.notes = (0..count)
            .map(|index| Note {
                lane: Lane::Key1,
                time_ns: index as i64 * NANOS_PER_SECOND,
                beat: index as f64,
                keysound: None,
                kind: NoteKind::Normal,
            })
            .collect();
        chart
    }

    fn apply(score: &mut ScoreBoard, judgment: Judgment) {
        score.apply(&JudgeEvent {
            note_index: 0,
            part: NotePart::Head,
            judgment,
            offset_ns: -1,
        });
    }

    fn best(ex_score: u32) -> BestRecord {
        BestRecord {
            lamp: ClearLamp::Clear,
            ex_score,
            ex_score_counts: [0; 6],
            max_combo: 0,
            note_count: 4,
            miss_count: Some(0),
            play_count: 1,
            clear_count: 1,
        }
    }

    #[test]
    fn rates_count_only_judged_notes_and_best_is_paced() {
        let chart = chart(4);
        let info = PlayInfo::new(&chart, Some(best(6)));
        let scroll = ScrollMap::new(&chart.timing);
        let mut score = ScoreBoard::default();
        apply(&mut score, Judgment::PGreat);
        apply(&mut score, Judgment::Good);
        let view = PlayView {
            info: &info,
            score: &score,
            scroll: &scroll,
            green_number: GreenNumber(300),
            lane_cover: LaneCover::default(),
            distribution: &NoteDistribution::default(),
            now_ns: NANOS_PER_SECOND,
        };
        assert_eq!(view.number(NUMBER_SCORE2), Some(2));
        // 판정한 2노트 기준 2/4 = 50%, 전체 4노트 기준 2/8 = 25%.
        assert_eq!(view.number(NUMBER_SCORE_RATE), Some(50));
        assert_eq!(view.number(NUMBER_TOTAL_RATE), Some(25));
        // 최고 기록 6점을 판정한 노트 비율(2/4)만큼 → 3점, 차이 −1.
        assert_eq!(view.number(NUMBER_DIFF_HIGHSCORE), Some(-1));
        assert_eq!(view.number(NUMBER_HIGHSCORE), Some(6));
        assert_eq!(view.number(NUMBER_TOTALNOTES2), Some(4));
        // 내 점수 막대는 곡 전체 최대 EX 기준(2/8), 111은 판정한 노트 기준(2/4)이다.
        assert_eq!(view.rate(RATE_SCORE), 0.25);
        assert_eq!(view.rate(RATE_SCORE_FINAL), 0.5);
        // 최고 기록 막대는 판정한 만큼만 그린다: 6점 × 2/4 = 3점 → 3/8. 최종값 막대는 그리지 않는다.
        assert_eq!(view.rate(RATE_BESTSCORE_NOW), 0.375);
        assert_eq!(view.rate(RATE_BESTSCORE), 0.0);
        assert_eq!(view.now_dj_level(), dj_level(2, 4));
        // 기본 타깃 NEXT: 최대 8점에서 A·A+는 6점이라 최고 6점보다 높은 첫 단계는 AA(7/9 올림 = 7점)다.
        // 2/4노트를 판정했으므로 진행 중 타깃은 3점이다.
        assert_eq!(view.number(NUMBER_TARGET_SCORE), Some(7));
        assert_eq!(view.number(NUMBER_DIFF_TARGETSCORE), Some(-1));
        assert_eq!(view.text(STRING_RIVAL), "PACEMAKER NEXT AA");
        assert_eq!(view.button(BUTTON_TARGET), Some(10));
    }

    #[test]
    fn target_is_paced_by_judged_notes() {
        let chart = chart(4);
        let info = PlayInfo::new(&chart, None).with_target(Target::Aaa);
        let scroll = ScrollMap::new(&chart.timing);
        let mut score = ScoreBoard::default();
        apply(&mut score, Judgment::PGreat);
        apply(&mut score, Judgment::Good);
        let view = PlayView {
            info: &info,
            score: &score,
            scroll: &scroll,
            green_number: GreenNumber(300),
            lane_cover: LaneCover::default(),
            distribution: &NoteDistribution::default(),
            now_ns: NANOS_PER_SECOND,
        };
        // 최대 8점의 AAA = ceil(8 × 8/9) = 8점. 2/4노트를 판정했으므로 진행 중 타깃은 4점이다.
        assert_eq!(view.number(NUMBER_TARGET_SCORE), Some(8));
        assert_eq!(view.number(NUMBER_TARGET_SCORE2), Some(8));
        assert_eq!(view.number(NUMBER_DIFF_TARGETSCORE), Some(-2));
        assert_eq!(view.number(NUMBER_TARGET_SCORE_RATE), Some(100));
        assert_eq!(view.number(NUMBER_TARGET_SCORE_RATE_AFTERDOT), Some(0));
        assert_eq!(view.rate(RATE_TARGETSCORE), 0.0);
        assert_eq!(view.rate(RATE_TARGETSCORE_NOW), 0.5);
        assert_eq!(view.text(STRING_RIVAL), "PACEMAKER AAA");
    }

    #[test]
    fn skin_text_chars_cover_every_target_name() {
        let chars = PlayInfo::new(&chart(1), None).skin_text_chars();
        assert!(
            all_target_names()
                .flat_map(str::chars)
                .all(|c| chars.contains(&c))
        );
    }

    #[test]
    fn time_progress_bpm_and_texts() {
        let chart = chart(4);
        let info = PlayInfo::new(&chart, None);
        let scroll = ScrollMap::new(&chart.timing);
        let score = ScoreBoard::default();
        let view = PlayView {
            info: &info,
            score: &score,
            scroll: &scroll,
            green_number: GreenNumber(300),
            lane_cover: LaneCover::default(),
            distribution: &NoteDistribution::default(),
            now_ns: NANOS_PER_SECOND + NANOS_PER_SECOND / 2,
        };
        assert_eq!(view.rate(RATE_MUSIC_PROGRESS), 0.5);
        assert_eq!(view.number(NUMBER_PLAYTIME_SECOND), Some(1));
        // 남은 1.5초 + 1초 → 2초.
        assert_eq!(view.number(NUMBER_TIMELEFT_SECOND), Some(2));
        assert_eq!(view.number(NUMBER_NOWBPM), Some(150));
        assert_eq!(view.number(NUMBER_MAXBPM), Some(150));
        assert_eq!(view.number(NUMBER_DURATION_GREEN), Some(300));
        assert_eq!(view.number(NUMBER_DURATION), Some(500));
        // 174800 ÷ (150 × 300) = 3.884…
        assert_eq!(view.number(NUMBER_HISPEED), Some(3));
        assert_eq!(view.number(NUMBER_HISPEED_AFTERDOT), Some(88));
        let covered = PlayView {
            lane_cover: LaneCover::new(true, 500, 100),
            ..view
        };
        // 녹색 300 그대로 가린 비율 600/1000 → HS 3.884 × 0.4 = 1.553….
        assert_eq!(covered.number(NUMBER_HISPEED_AFTERDOT), Some(55));
        assert_eq!(covered.number(NUMBER_LANECOVER1), Some(500));
        assert_eq!(covered.number(NUMBER_LIFT1), Some(100));
        // 가리지 않은 구간은 녹색 숫자 그대로다. SUD+를 빼면 레인 길이(녹색 ÷ 0.4)의 0.9(LIFT만 뺌)다.
        let duration = |offset| covered.number(NUMBER_DURATION_LANECOVER_ON + offset);
        assert_eq!(duration(1), Some(300));
        assert_eq!(duration(0), Some(500));
        assert_eq!(duration(3), Some(675));
        // 최대 BPM(150 = 시작 BPM) 줄도 같다.
        assert_eq!(duration(13), Some(300));
        assert_eq!(covered.button(BUTTON_HSFIX), Some(HSFIX_START_BPM));
        assert_eq!(covered.rate(RATE_LANECOVER), 0.5);
        assert_eq!(view.text(STRING_FULLTITLE), "Song [A]");
        assert_eq!(view.text(STRING_ARTIST), "Me");
        assert_eq!(view.number(NUMBER_HIGHSCORE), Some(0));
    }
}
