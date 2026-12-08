//! 플레이 결과. 결과 화면 스킨에 보여줄 값을 만든다.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Timelike};
use prismic_bms::{Chart, LaneOption, NoteKind};
use prismic_judge::{GrooveGauge, JudgeEvent, Judgment, NotePart, ScoreBoard, judged_note_count};
use prismic_library::{
    Difficulty, NOTE_TYPE_COUNT, NoteTypeColumn, note_types_per_second, song_length_ns,
};
use prismic_record::{
    BestRecord, ChartSha256, ClearLamp, JUDGMENT_KIND_COUNT, JudgmentCounts, PlayRecord,
};
use prismic_render::{GaugeHistory, NOTE_CHART_CATEGORY_COUNT, NoteColumn};
use prismic_skin::{NoteChartKind, SystemOps};

use crate::pacemaker::TargetScore;
use crate::select_skin::{ScreenValues, SystemImagePaths, SystemPresence, difficulty_number};
use crate::skin_property as property;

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
pub(crate) const SKIN_JUDGMENT_ORDER: [Judgment; Judgment::COUNT] = [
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
pub(crate) const BASIS_POINTS_PER_PERCENT: u64 = 100;

const NANOS_PER_MILLI: i64 = 1_000_000;
const MILLIS_PER_SECOND: i64 = 1_000;
/// beatoraja `BMSPlayer`가 게이지를 기록하는 간격.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/BMSPlayer.java
const GAUGE_LOG_INTERVAL_MS: i64 = 500;
/// beatoraja `TimingDistribution`은 ±150ms 밖의 판정 차이를 버린다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/result/AbstractResult.java
const TIMING_DISTRIBUTION_RANGE_MS: i64 = 150;
/// beatoraja `AbstractJudgeManager.completeScoreStatistics`는 POOR와 판정하지 않은 노트의 차이를 1초로 센다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/AbstractJudgeManager.java
const UNHIT_DEVIATION_MS: f64 = 1_000.0;
const HUNDREDTHS: f64 = 100.0;

/// 노트 하나(CN은 시작과 끝 따로)의 판정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoteJudgment {
    pub(crate) judgment: Judgment,
    /// 양수는 늦게(SLOW) 친 것이다(`JudgeEvent::offset_ns`).
    pub(crate) offset_ns: i64,
}

/// 결과 화면 그래프와 통계를 위해 플레이 중에 모으는 기록. 버퍼는 곡 시작 전에 다 잡아 두고 플레이 중에는 늘리지 않는다.
#[derive(Debug, Clone, Default)]
pub(crate) struct PlayLog {
    /// `GAUGE_LOG_INTERVAL_MS`마다의 게이지(%).
    gauge_percent: Vec<f32>,
    /// `note_index * 2`가 시작(일반 노트 포함), `+ 1`이 CN 끝이다.
    note_judgments: Vec<Option<NoteJudgment>>,
}

impl PlayLog {
    pub(crate) fn new(chart: &Chart) -> Self {
        let gauge_capacity =
            (song_length_ns(chart).max(0) / (GAUGE_LOG_INTERVAL_MS * NANOS_PER_MILLI)) as usize + 2;
        Self {
            gauge_percent: Vec::with_capacity(gauge_capacity),
            note_judgments: vec![None; chart.notes.len() * 2],
        }
    }

    /// 매 프레임 부른다. beatoraja `BMSPlayer.render`처럼 한 프레임에 많아야 하나 기록한다.
    /// 곡이 끝난 뒤(`song_length_ns` 너머)와 버퍼가 찬 뒤에는 기록하지 않는다.
    pub(crate) fn record_gauge(&mut self, chart_now_ns: i64, song_length_ns: i64, percent: f64) {
        if chart_now_ns < 0 || chart_now_ns > song_length_ns {
            return;
        }
        let due = (chart_now_ns / (GAUGE_LOG_INTERVAL_MS * NANOS_PER_MILLI)) as usize;
        if self.gauge_percent.len() <= due
            && self.gauge_percent.len() < self.gauge_percent.capacity()
        {
            self.gauge_percent.push(percent as f32);
        }
    }

    /// 空POOR는 노트에 붙지 않으므로 기록하지 않는다.
    pub(crate) fn record_judge(&mut self, event: &JudgeEvent) {
        if event.judgment == Judgment::EmptyPoor {
            return;
        }
        let part = match event.part {
            NotePart::Head => 0,
            NotePart::Tail => 1,
        };
        if let Some(slot) = self
            .note_judgments
            .get_mut(event.note_index as usize * 2 + part)
        {
            *slot = Some(NoteJudgment {
                judgment: event.judgment,
                offset_ns: event.offset_ns,
            });
        }
    }

    fn judgment(&self, note_index: usize, part: NotePart) -> Option<NoteJudgment> {
        let part = match part {
            NotePart::Head => 0,
            NotePart::Tail => 1,
        };
        self.note_judgments
            .get(note_index * 2 + part)
            .copied()
            .flatten()
    }
}

/// 노트 분포 그래프 세 종류. 분류 번호는 beatoraja `SkinNoteDistributionGraph.updateData`를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNoteDistributionGraph.java
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NoteDistribution {
    notes: Vec<NoteColumn>,
    judge: Vec<NoteColumn>,
    early_late: Vec<NoteColumn>,
}

/// 판정 분포의 판정하지 않은 노트(놓친 CN의 끝).
const JUDGE_NONE: usize = 0;
/// FAST/SLOW 분포에서 SLOW는 같은 판정의 FAST 칸 + 4다.
const EARLY_LATE_SLOW_SHIFT: usize = 4;

/// 노트 종류 분포 한 열을 그래프 열로 옮긴다. 분류 번호는 같고 남는 칸은 0이다.
pub(crate) fn note_column(types: &NoteTypeColumn) -> NoteColumn {
    let mut column = [0; NOTE_CHART_CATEGORY_COUNT];
    column[..NOTE_TYPE_COUNT].copy_from_slice(types);
    column
}

impl NoteDistribution {
    pub(crate) fn new(chart: &Chart, log: &PlayLog, song_length_ns: i64) -> Self {
        let column_count =
            (song_length_ns.max(0) / NANOS_PER_MILLI / MILLIS_PER_SECOND) as usize + 1;
        let mut distribution = Self {
            notes: vec![[0; NOTE_CHART_CATEGORY_COUNT]; column_count],
            judge: vec![[0; NOTE_CHART_CATEGORY_COUNT]; column_count],
            early_late: vec![[0; NOTE_CHART_CATEGORY_COUNT]; column_count],
        };
        let second = |time_ns: i64| {
            ((time_ns.max(0) / NANOS_PER_MILLI / MILLIS_PER_SECOND) as usize).min(column_count - 1)
        };
        let note_types = note_types_per_second(chart, song_length_ns);
        for (column, types) in distribution.notes.iter_mut().zip(&note_types) {
            *column = note_column(types);
        }
        for (index, note) in chart.notes.iter().enumerate() {
            if matches!(note.kind, NoteKind::Mine { .. }) {
                continue;
            }
            distribution.add_judgment(second(note.time_ns), log.judgment(index, NotePart::Head));
            if let NoteKind::Long { end_time_ns, .. } = note.kind {
                distribution.add_judgment(second(end_time_ns), log.judgment(index, NotePart::Tail));
            }
        }
        distribution
    }

    /// 판정 칸은 판정하지 않음 0, PGREAT 1 … POOR 5다. FAST/SLOW는 GREAT~POOR만 나누고 FAST를 앞 칸에 둔다.
    fn add_judgment(&mut self, column: usize, judgment: Option<NoteJudgment>) {
        let (state, early_late) = judgment_cells(judgment);
        add(&mut self.judge[column][state], 1);
        add(&mut self.early_late[column][early_late], 1);
    }

    /// 플레이 중 판정 하나를 반영한다. `new`가 판정하지 않음으로 센 노트 하나를 판정 칸으로 옮긴다.
    /// `note_time_ns`는 그 노트(CN 끝이면 끝)의 차트 시각이다. 할당하지 않는다.
    pub(crate) fn record(&mut self, note_time_ns: i64, judgment: NoteJudgment) {
        let Some(last) = self.judge.len().checked_sub(1) else {
            return;
        };
        let column =
            ((note_time_ns.max(0) / NANOS_PER_MILLI / MILLIS_PER_SECOND) as usize).min(last);
        let (state, early_late) = judgment_cells(Some(judgment));
        let judge = &mut self.judge[column];
        judge[JUDGE_NONE] = judge[JUDGE_NONE].saturating_sub(1);
        add(&mut judge[state], 1);
        let early_late_column = &mut self.early_late[column];
        early_late_column[JUDGE_NONE] = early_late_column[JUDGE_NONE].saturating_sub(1);
        add(&mut early_late_column[early_late], 1);
    }

    pub(crate) fn columns(&self, kind: NoteChartKind) -> &[NoteColumn] {
        match kind {
            NoteChartKind::Notes => &self.notes,
            NoteChartKind::Judge => &self.judge,
            NoteChartKind::EarlyLate => &self.early_late,
        }
    }
}

/// 판정 분포 칸과 FAST/SLOW 분포 칸.
fn judgment_cells(judgment: Option<NoteJudgment>) -> (usize, usize) {
    let state = judgment.map_or(JUDGE_NONE, |note| note.judgment.index() + 1);
    let early_late = match judgment {
        Some(note) if state > Judgment::PGreat.index() + 1 && !is_fast(note.offset_ns) => {
            state + EARLY_LATE_SLOW_SHIFT
        }
        _ => state,
    };
    (state, early_late)
}

fn add(count: &mut u16, amount: u16) {
    *count = count.saturating_add(amount);
}

/// beatoraja처럼 판정 차이 0은 FAST다(ADR 0009).
fn is_fast(offset_ns: i64) -> bool {
    offset_ns <= 0
}

/// 결과 화면의 판정 차이 통계(ms). 양수는 FAST다(beatoraja `AbstractJudgeManager.judgefast`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct TimingStats {
    average_ms: f64,
    std_dev_ms: f64,
}

/// beatoraja `TimingDistribution`: PGREAT~BAD의 판정 차이를 ms 정수(0 쪽으로 버림)로 모아, ±150ms 안의 값으로
/// 평균과 모표준편차를 구한다. 판정이 없으면 `None`.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/result/AbstractResult.java
fn timing_stats(log: &PlayLog) -> Option<TimingStats> {
    let fast_ms = |note: &NoteJudgment| -note.offset_ns / NANOS_PER_MILLI;
    let samples = || {
        log.note_judgments
            .iter()
            .flatten()
            .filter(|note| is_hit(note.judgment))
            .map(fast_ms)
            .filter(|ms| ms.abs() <= TIMING_DISTRIBUTION_RANGE_MS)
    };
    let count = samples().count();
    if count == 0 {
        return None;
    }
    let average_ms = samples().sum::<i64>() as f64 / count as f64;
    let variance = samples()
        .map(|ms| (ms as f64 - average_ms).powi(2))
        .sum::<f64>()
        / count as f64;
    Some(TimingStats {
        average_ms,
        std_dev_ms: variance.sqrt(),
    })
}

/// 모든 판정 대상 노트의 판정 차이 절댓값 평균(ms). POOR와 판정하지 않은 노트는 1초로 센다
/// (beatoraja `AbstractJudgeManager.completeScoreStatistics`). 노트가 없으면 `None`.
fn average_deviation_ms(chart: &Chart, log: &PlayLog) -> Option<f64> {
    let mut total_ms = 0.0;
    let mut count = 0u32;
    for (index, note) in chart.notes.iter().enumerate() {
        let parts: &[NotePart] = match note.kind {
            NoteKind::Normal => &[NotePart::Head],
            NoteKind::Long { .. } => &[NotePart::Head, NotePart::Tail],
            NoteKind::Mine { .. } => &[],
        };
        for &part in parts {
            count += 1;
            total_ms += match log.judgment(index, part) {
                Some(note) if is_hit(note.judgment) => {
                    note.offset_ns.abs() as f64 / NANOS_PER_MILLI as f64
                }
                _ => UNHIT_DEVIATION_MS,
            };
        }
    }
    (count > 0).then(|| total_ms / f64::from(count))
}

fn is_hit(judgment: Judgment) -> bool {
    matches!(
        judgment,
        Judgment::PGreat | Judgment::Great | Judgment::Good | Judgment::Bad
    )
}

/// 정수 부분과 소수 둘째 자리까지(beatoraja `IntegerPropertyFactory`의 `timing_average_afterdot` 등).
/// 소수 부분은 값의 부호를 따른다.
fn whole_and_hundredths(value: f64) -> (i32, i32) {
    let hundredths = ((value.abs() * HUNDREDTHS) as i64 % HUNDREDTHS as i64) as i32;
    (
        value as i32,
        if value < 0.0 { -hundredths } else { hundredths },
    )
}

/// 결과를 만든 순간의 로컬 시각(스킨 숫자 21~26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LocalDateTime {
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: i32,
}

impl LocalDateTime {
    fn now() -> Self {
        let now = chrono::Local::now();
        Self {
            year: now.year(),
            month: now.month() as i32,
            day: now.day() as i32,
            hour: now.hour() as i32,
            minute: now.minute() as i32,
            second: now.second() as i32,
        }
    }
}

/// beatoraja `ClearType` 번호(NUMBER 370/371과 그 버튼 그림). 램프는 IIDX NORMAL 게이지뿐이라 CLEAR는 NORMAL(5)이다.
fn clear_type_number(lamp: ClearLamp) -> i32 {
    match lamp {
        ClearLamp::NoPlay => 0,
        ClearLamp::Failed => 1,
        ClearLamp::Clear => 5,
        ClearLamp::FullCombo => 8,
    }
}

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
    chart_sha256: ChartSha256,
    random_seed: u64,
    aborted: bool,
    autoplay: bool,
    lane_option: LaneOption,
    /// 플레이를 시작할 때 정한 타깃(이 플레이 전 최고 기록 기준).
    target: TargetScore,
    lamp: ClearLamp,
    played_at_unix_ms: i64,
    /// 이 플레이를 더하기 전의 최고 기록. 기록이 없으면 `None`이다.
    previous_best: Option<BestRecord>,
    gauge_log_percent: Vec<f32>,
    song_length_ms: i64,
    distribution: NoteDistribution,
    timing: Option<TimingStats>,
    average_deviation_ms: Option<f64>,
    finished_at: LocalDateTime,
}

impl PlayResult {
    /// `aborted`면 게이지와 상관없이 FAILED다(플레이 중 ESC).
    pub(crate) fn new(
        chart: &Chart,
        score: &ScoreBoard,
        gauge: &GrooveGauge,
        aborted: bool,
        log: PlayLog,
    ) -> Self {
        let song_length_ns = song_length_ns(chart);
        let meta = &chart.meta;
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let title = text(&meta.title);
        let subtitle = text(&meta.subtitle);
        let artist = text(&meta.artist);
        let sub_artist = text(&meta.sub_artist);
        let gauge_cleared = gauge.is_clear();
        let mut counts = [0; JUDGMENT_KIND_COUNT];
        for judgment in SKIN_JUDGMENT_ORDER {
            counts[judgment.index()] = score.count(judgment);
        }
        let played_at_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as i64);
        Self {
            score: *score,
            note_count: judged_note_count(chart),
            gauge_percent: gauge.value_percent(),
            clear: !aborted && gauge_cleared,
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
            chart_sha256: meta.sha256,
            random_seed: chart.random_seed,
            aborted,
            autoplay: false,
            lane_option: LaneOption::Off,
            target: TargetScore::default(),
            lamp: ClearLamp::of_play(aborted, gauge_cleared, &counts),
            played_at_unix_ms,
            previous_best: None,
            distribution: NoteDistribution::new(chart, &log, song_length_ns),
            timing: timing_stats(&log),
            average_deviation_ms: average_deviation_ms(chart, &log),
            gauge_log_percent: log.gauge_percent,
            song_length_ms: song_length_ns / NANOS_PER_MILLI,
            finished_at: LocalDateTime::now(),
        }
    }

    /// 오토플레이 결과는 기록하지 않는다.
    pub(crate) fn with_autoplay(mut self, autoplay: bool) -> Self {
        self.autoplay = autoplay;
        self
    }

    pub(crate) fn with_lane_option(mut self, lane_option: LaneOption) -> Self {
        self.lane_option = lane_option;
        self
    }

    pub(crate) fn with_target(mut self, target: TargetScore) -> Self {
        self.target = target;
        self
    }

    pub(crate) fn is_autoplay(&self) -> bool {
        self.autoplay
    }

    pub(crate) fn chart_sha256(&self) -> &ChartSha256 {
        &self.chart_sha256
    }

    pub(crate) fn set_previous_best(&mut self, previous_best: Option<BestRecord>) {
        self.previous_best = previous_best;
    }

    pub(crate) fn record(&self) -> PlayRecord {
        let mut judgments = JudgmentCounts::default();
        for judgment in SKIN_JUDGMENT_ORDER {
            let index = judgment.index();
            judgments.total[index] = self.score.count(judgment);
            judgments.early[index] = self.score.early_count(judgment);
            judgments.late[index] = self.score.late_count(judgment);
        }
        PlayRecord {
            chart_sha256: self.chart_sha256,
            played_at_unix_ms: self.played_at_unix_ms,
            random_seed: self.random_seed,
            lamp: self.lamp,
            aborted: self.aborted,
            ex_score: self.score.ex_score(),
            max_combo: self.score.max_combo(),
            miss_count: self.miss_count(),
            note_count: self.note_count,
            judgments,
            gauge_percent: self.gauge_percent,
        }
    }

    /// beatoraja `ScoreData.minbp`처럼 BAD, POOR, 空POOR를 더한다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/ScoreData.java
    fn miss_count(&self) -> u32 {
        self.score.count(Judgment::Bad)
            + self.score.count(Judgment::Poor)
            + self.score.count(Judgment::EmptyPoor)
    }

    /// 기록이 없으면 beatoraja `MusicResult`의 빈 `ScoreData`처럼 0점, 0콤보로 본다.
    fn previous_ex_score(&self) -> u32 {
        self.previous_best.map_or(0, |best| best.ex_score)
    }

    fn previous_max_combo(&self) -> u32 {
        self.previous_best.map_or(0, |best| best.max_combo)
    }

    fn previous_miss_count(&self) -> Option<u32> {
        self.previous_best.and_then(|best| best.miss_count)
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

    fn rate_basis_points(&self) -> u64 {
        rate_basis_points(self.score.ex_score(), self.max_ex_score())
    }

    fn target_rate_basis_points(&self) -> u64 {
        rate_basis_points(self.target.ex_score, self.max_ex_score())
    }

    fn gauge_after_dot(&self) -> i32 {
        prismic_render::gauge_after_dot(self.gauge_percent)
    }
}

pub(crate) fn signed(value: i64) -> Option<i32> {
    i32::try_from(value).ok()
}

pub(crate) fn join_nonempty(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (_, true) => first.to_owned(),
        (true, false) => second.to_owned(),
        (false, false) => format!("{first} {second}"),
    }
}

/// 점수율(EX 점수 ÷ 최대 EX 점수)의 1/10000 단위, 버림.
pub(crate) fn rate_basis_points(ex_score: u32, max_ex_score: u32) -> u64 {
    let max = u64::from(max_ex_score);
    if max == 0 {
        return 0;
    }
    u64::from(ex_score) * RATE_BASIS_POINTS / max
}

/// 다음 DJ LEVEL까지 남은 EX 점수. AAA면 최대 EX 점수까지 남은 점수다(beatoraja `ScoreDataProperty.nextrank`).
/// beatoraja는 1/9 단위 경계를 모두 보지만 IIDX에는 1/9 경계(F→E 사이)가 없으므로 DJ LEVEL 경계만 본다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/ScoreDataProperty.java
pub(crate) fn points_to_next_dj_level(ex_score: u32, max_ex_score: u32) -> i64 {
    let level = dj_level(ex_score, max_ex_score);
    let max = i64::from(max_ex_score);
    if level == 0 {
        return max - i64::from(ex_score);
    }
    let next_ninths = i64::from(9 - level);
    (max * next_ninths + 8) / 9 - i64::from(ex_score)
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

/// 이전 기록은 이 플레이를 더하기 전의 최고 기록이다. 타깃은 플레이 화면의 페이스메이커 타깃이다.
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
            // 판정 폭은 IIDX 고정이므로 플레이 화면처럼 NORMAL로 둔다(ADR 0016).
            OPTION_JUDGE_NORMAL => true,
            OPTION_NO_LN => !self.has_long_notes,
            OPTION_LN => self.has_long_notes,
            OPTION_NO_STAGEFILE => !presence.stage_file,
            OPTION_STAGEFILE => presence.stage_file,
            OPTION_RESULT_AAA_1P..=OPTION_RESULT_F_1P => id - OPTION_RESULT_AAA_1P == rank,
            OPTION_NOW_AAA_1P..=OPTION_NOW_F_1P => id - OPTION_NOW_AAA_1P == rank,
            OPTION_BEST_AAA_1P..=OPTION_BEST_F_1P => {
                id - OPTION_BEST_AAA_1P == dj_level(self.previous_ex_score(), self.max_ex_score())
            }
            // 분모가 같으므로 점수율 비교(beatoraja `update_scorerank`)는 EX 점수 비교와 같다.
            OPTION_UPDATE_SCORE | OPTION_UPDATE_SCORERANK => {
                self.score.ex_score() > self.previous_ex_score()
            }
            OPTION_DRAW_SCORE | OPTION_DRAW_SCORERANK => {
                self.score.ex_score() == self.previous_ex_score()
            }
            OPTION_UPDATE_TARGET => self.score.ex_score() > self.target.ex_score,
            OPTION_DRAW_TARGET => self.score.ex_score() == self.target.ex_score,
            OPTION_UPDATE_MAXCOMBO => self.score.max_combo() > self.previous_max_combo(),
            OPTION_DRAW_MAXCOMBO => self.score.max_combo() == self.previous_max_combo(),
            // beatoraja는 기록이 없으면 이전 미스 카운트를 `Integer.MAX_VALUE`로 둔다.
            OPTION_UPDATE_MISSCOUNT => self
                .previous_miss_count()
                .is_none_or(|previous| self.miss_count() < previous),
            OPTION_DRAW_MISSCOUNT => self.previous_miss_count() == Some(self.miss_count()),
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
            NUMBER_MISSCOUNT => self.miss_count(),
            NUMBER_PLAYLEVEL => u32::from(self.play_level?),
            NUMBER_SCORE_RATE => (self.rate_basis_points() / BASIS_POINTS_PER_PERCENT) as u32,
            NUMBER_SCORE_RATE_AFTERDOT => {
                (self.rate_basis_points() % BASIS_POINTS_PER_PERCENT) as u32
            }
            NUMBER_TOTALNOTES2 => self.note_count,
            NUMBER_HIGHSCORE | NUMBER_HIGHSCORE2 => self.previous_ex_score(),
            NUMBER_DIFF_HIGHSCORE | NUMBER_DIFF_HIGHSCORE2 => {
                return signed(
                    i64::from(self.score.ex_score()) - i64::from(self.previous_ex_score()),
                );
            }
            NUMBER_TARGET_SCORE | NUMBER_TARGET_SCORE2 => self.target.ex_score,
            NUMBER_DIFF_TARGETSCORE => {
                return signed(i64::from(self.score.ex_score()) - i64::from(self.target.ex_score));
            }
            NUMBER_TARGET_SCORE_RATE | NUMBER_TARGET_SCORE_RATE2 => {
                (self.target_rate_basis_points() / BASIS_POINTS_PER_PERCENT) as u32
            }
            NUMBER_TARGET_SCORE_RATE_AFTERDOT | NUMBER_TARGET_SCORE_RATE_AFTERDOT2 => {
                (self.target_rate_basis_points() % BASIS_POINTS_PER_PERCENT) as u32
            }
            NUMBER_DIFF_NEXTRANK => {
                return signed(points_to_next_dj_level(
                    self.score.ex_score(),
                    self.max_ex_score(),
                ));
            }
            // beatoraja는 이전 콤보가 0이면 이전 콤보와 차이를 그리지 않는다(`createTargetMaxComboProperty`).
            NUMBER_TARGET_MAXCOMBO => Some(self.previous_max_combo()).filter(|&combo| combo > 0)?,
            NUMBER_DIFF_MAXCOMBO => {
                let previous = Some(self.previous_max_combo()).filter(|&combo| combo > 0)?;
                return signed(i64::from(self.score.max_combo()) - i64::from(previous));
            }
            NUMBER_TARGET_MISSCOUNT => self.previous_miss_count()?,
            NUMBER_DIFF_MISSCOUNT => {
                let previous = self.previous_miss_count()?;
                return signed(i64::from(self.miss_count()) - i64::from(previous));
            }
            NUMBER_BEST_RATE => {
                (rate_basis_points(self.previous_ex_score(), self.max_ex_score())
                    / BASIS_POINTS_PER_PERCENT) as u32
            }
            NUMBER_BEST_RATE_AFTERDOT => {
                (rate_basis_points(self.previous_ex_score(), self.max_ex_score())
                    % BASIS_POINTS_PER_PERCENT) as u32
            }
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
            NUMBER_CURRENT_YEAR => return Some(self.finished_at.year),
            NUMBER_CURRENT_MONTH => return Some(self.finished_at.month),
            NUMBER_CURRENT_DAY => return Some(self.finished_at.day),
            NUMBER_CURRENT_HOUR => return Some(self.finished_at.hour),
            NUMBER_CURRENT_MINUTE => return Some(self.finished_at.minute),
            NUMBER_CURRENT_SECOND => return Some(self.finished_at.second),
            NUMBER_CLEAR => return Some(clear_type_number(self.lamp)),
            NUMBER_TARGET_CLEAR => {
                return Some(clear_type_number(
                    self.previous_best
                        .map_or(ClearLamp::NoPlay, |best| best.lamp),
                ));
            }
            NUMBER_AVERAGE_DURATION => return Some(self.average_deviation_ms? as i32),
            NUMBER_AVERAGE_DURATION_AFTERDOT => {
                return Some(whole_and_hundredths(self.average_deviation_ms?).1);
            }
            NUMBER_TIMING_AVERAGE => return Some(self.timing?.average_ms as i32),
            NUMBER_TIMING_AVERAGE_AFTERDOT => {
                return Some(whole_and_hundredths(self.timing?.average_ms).1);
            }
            NUMBER_TIMING_STDDEV => return Some(self.timing?.std_dev_ms as i32),
            NUMBER_TIMING_STDDEV_AFTERDOT => {
                return Some(whole_and_hundredths(self.timing?.std_dev_ms).1);
            }
            BUTTON_RANDOM_1P => return Some(self.lane_option.skin_index()),
            // 7K SP라 2P 배치·DP 옵션은 늘 OFF(0번 칸)다.
            BUTTON_RANDOM_2P | BUTTON_DPOPTION => return Some(0),
            _ => return None,
        };
        i32::try_from(value).ok()
    }

    fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
        Some(GaugeHistory {
            samples_percent: &self.gauge_log_percent,
            sample_interval_ms: GAUGE_LOG_INTERVAL_MS,
            duration_ms: self.song_length_ms,
            border_percent: GrooveGauge::CLEAR_PERCENT as f32,
            max_percent: GrooveGauge::MAX_PERCENT as f32,
        })
    }

    fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
        self.distribution.columns(kind)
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
            STRING_RIVAL => self.target.name,
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use prismic_bms::{Lane, Note};
    use prismic_judge::{JudgeEvent, NotePart};
    use prismic_library::{
        NOTE_TYPE_KEY as NOTE_KEY, NOTE_TYPE_KEY_LN_BODY as NOTE_KEY_LN_BODY,
        NOTE_TYPE_KEY_LN_END as NOTE_KEY_LN_END, NOTE_TYPE_MINE as NOTE_MINE,
        NOTE_TYPE_SCRATCH as NOTE_SCRATCH,
    };

    use super::*;
    use crate::pacemaker::Target;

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
        let result = PlayResult::new(&chart, &score, &gauge, false, PlayLog::new(&chart));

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
        assert_eq!(result.number(property::NUMBER_HIGHSCORE2), Some(0));
        assert_eq!(result.number(property::NUMBER_TARGET_MISSCOUNT), None);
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
        let finished = PlayResult::new(
            &chart,
            &ScoreBoard::default(),
            &gauge,
            false,
            PlayLog::new(&chart),
        );
        assert!(finished.op(property::OPTION_RESULT_CLEAR, presence));
        let aborted = PlayResult::new(
            &chart,
            &ScoreBoard::default(),
            &gauge,
            true,
            PlayLog::new(&chart),
        );
        assert!(aborted.op(property::OPTION_RESULT_FAIL, presence));
    }

    #[test]
    fn previous_best_drives_update_ops_and_differences() {
        let chart = chart_with_notes(&[NoteKind::Normal; 9]);
        let mut score = ScoreBoard::default();
        for _ in 0..8 {
            apply(&mut score, Judgment::PGreat, 0);
        }
        apply(&mut score, Judgment::Bad, 10);
        let gauge = GrooveGauge::new(&chart);
        let mut result = PlayResult::new(&chart, &score, &gauge, false, PlayLog::new(&chart));
        let presence = SystemPresence::default();
        assert!(result.op(property::OPTION_UPDATE_MISSCOUNT, presence));
        assert!(result.op(property::OPTION_BEST_F_1P, presence));

        result.set_previous_best(Some(BestRecord {
            lamp: ClearLamp::Clear,
            ex_score: 16,
            ex_score_counts: [8, 0, 0, 1, 0, 0],
            max_combo: 9,
            note_count: 9,
            miss_count: Some(0),
            play_count: 3,
            clear_count: 1,
        }));
        assert!(result.op(property::OPTION_DRAW_SCORE, presence));
        assert!(!result.op(property::OPTION_UPDATE_SCORE, presence));
        assert!(!result.op(property::OPTION_UPDATE_MAXCOMBO, presence));
        assert!(!result.op(property::OPTION_UPDATE_MISSCOUNT, presence));
        assert!(result.op(property::OPTION_BEST_AAA_1P, presence));
        assert_eq!(result.number(property::NUMBER_HIGHSCORE), Some(16));
        assert_eq!(result.number(property::NUMBER_DIFF_HIGHSCORE), Some(0));
        assert_eq!(result.number(property::NUMBER_DIFF_MAXCOMBO), Some(-1));
        assert_eq!(result.number(property::NUMBER_DIFF_MISSCOUNT), Some(1));
        assert_eq!(result.number(property::NUMBER_BEST_RATE), Some(88));
        assert_eq!(result.number(property::NUMBER_BEST_RATE_AFTERDOT), Some(88));
    }

    #[test]
    fn target_drives_target_ops_numbers_and_name() {
        let chart = chart_with_notes(&[NoteKind::Normal; 9]);
        let mut score = ScoreBoard::default();
        for _ in 0..8 {
            apply(&mut score, Judgment::PGreat, 0);
        }
        apply(&mut score, Judgment::Bad, 10);
        let gauge = GrooveGauge::new(&chart);
        let result = PlayResult::new(&chart, &score, &gauge, false, PlayLog::new(&chart));
        let presence = SystemPresence::default();
        // 최대 18점의 AAA는 16점, AA는 14점이다. 이번 점수는 16점이다.
        let aaa = result.clone().with_target(Target::Aaa.score(None, 18));
        assert!(aaa.op(property::OPTION_DRAW_TARGET, presence));
        assert!(!aaa.op(property::OPTION_UPDATE_TARGET, presence));
        let aa = result.with_target(Target::Aa.score(None, 18));
        assert!(aa.op(property::OPTION_UPDATE_TARGET, presence));
        assert_eq!(aa.number(property::NUMBER_TARGET_SCORE2), Some(14));
        assert_eq!(aa.number(property::NUMBER_DIFF_TARGETSCORE), Some(2));
        // 14/18 = 77.77…%.
        assert_eq!(aa.number(property::NUMBER_TARGET_SCORE_RATE2), Some(77));
        assert_eq!(
            aa.number(property::NUMBER_TARGET_SCORE_RATE_AFTERDOT2),
            Some(77)
        );
        assert_eq!(aa.text(property::STRING_RIVAL), "PACEMAKER AA");
    }

    #[test]
    fn next_dj_level_uses_iidx_boundaries() {
        assert_eq!(points_to_next_dj_level(0, 1800), 400);
        assert_eq!(points_to_next_dj_level(400, 1800), 200);
        assert_eq!(points_to_next_dj_level(1599, 1800), 1);
        assert_eq!(points_to_next_dj_level(1600, 1800), 200);
        assert_eq!(points_to_next_dj_level(0, 10), 3);
    }

    #[test]
    fn record_keeps_the_chart_key_and_full_combo_lamp() {
        let chart = chart_with_notes(&[NoteKind::Normal, NoteKind::Normal]);
        let mut score = ScoreBoard::default();
        apply(&mut score, Judgment::PGreat, 0);
        apply(&mut score, Judgment::Good, 0);
        apply(&mut score, Judgment::EmptyPoor, 0);
        let gauge = GrooveGauge::new(&chart);
        let record = PlayResult::new(&chart, &score, &gauge, false, PlayLog::new(&chart)).record();
        assert_eq!(record.chart_sha256, chart.meta.sha256);
        assert_eq!(record.random_seed, chart.random_seed);
        assert_eq!(record.lamp, ClearLamp::FullCombo);
        assert_eq!(record.miss_count, 1);
        assert_eq!(record.judgments.total, [1, 0, 1, 0, 0, 1]);
    }

    fn event(note_index: u32, part: NotePart, judgment: Judgment, offset_ms: i64) -> JudgeEvent {
        JudgeEvent {
            note_index,
            part,
            judgment,
            offset_ns: offset_ms * NANOS_PER_MILLI,
        }
    }

    fn note_at(lane: Lane, time_ms: i64, kind: NoteKind) -> Note {
        Note {
            lane,
            time_ns: time_ms * NANOS_PER_MILLI,
            beat: 0.0,
            keysound: None,
            kind,
        }
    }

    fn long(end_ms: i64) -> NoteKind {
        NoteKind::Long {
            end_time_ns: end_ms * NANOS_PER_MILLI,
            end_beat: 0.0,
            end_keysound: None,
        }
    }

    /// 0.5초 건반, 1.2초 스크래치, 0.1~2.3초 건반 CN, 2.5초 지뢰.
    fn mixed_chart() -> Chart {
        let mut chart = chart_with_notes(&[]);
        chart.notes = vec![
            note_at(Lane::Key1, 500, NoteKind::Normal),
            note_at(Lane::Scratch, 1200, NoteKind::Normal),
            note_at(Lane::Key2, 100, long(2300)),
            note_at(Lane::Key3, 2500, NoteKind::Mine { damage_raw: 10 }),
        ];
        chart
    }

    #[test]
    fn note_distribution_counts_types_judgments_and_fast_slow_per_second() {
        let chart = mixed_chart();
        let mut log = PlayLog::new(&chart);
        log.record_judge(&event(0, NotePart::Head, Judgment::PGreat, 3));
        log.record_judge(&event(1, NotePart::Head, Judgment::Great, -20));
        log.record_judge(&event(2, NotePart::Head, Judgment::Good, 40));
        log.record_judge(&event(0, NotePart::Head, Judgment::EmptyPoor, 0));
        let result = PlayResult::new(
            &chart,
            &ScoreBoard::default(),
            &GrooveGauge::new(&chart),
            false,
            log,
        );
        let notes = result.note_distribution(NoteChartKind::Notes);
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0][NOTE_KEY], 1);
        assert_eq!(notes[0][NOTE_KEY_LN_BODY], 1);
        assert_eq!(notes[1][NOTE_SCRATCH], 1);
        assert_eq!(notes[1][NOTE_KEY_LN_BODY], 1);
        assert_eq!(
            (notes[2][NOTE_KEY_LN_BODY], notes[2][NOTE_KEY_LN_END]),
            (0, 1)
        );
        assert_eq!(notes[2][NOTE_MINE], 1);

        let judge = result.note_distribution(NoteChartKind::Judge);
        assert_eq!(judge[0][..4], [0, 1, 0, 1]);
        assert_eq!(judge[1][..3], [0, 0, 1]);
        // 판정하지 않은 CN 끝. 지뢰는 세지 않는다.
        assert_eq!(judge[2].iter().sum::<u16>(), 1);
        assert_eq!(judge[2][JUDGE_NONE], 1);

        let early_late = result.note_distribution(NoteChartKind::EarlyLate);
        assert_eq!(early_late[0][1], 1);
        assert_eq!(early_late[0][3 + EARLY_LATE_SLOW_SHIFT], 1);
        assert_eq!(early_late[1][2], 1);
    }

    #[test]
    fn live_distribution_matches_the_result_distribution() {
        let chart = mixed_chart();
        let length_ns = song_length_ns(&chart);
        let events = [
            event(0, NotePart::Head, Judgment::PGreat, 3),
            event(1, NotePart::Head, Judgment::Great, -20),
            event(2, NotePart::Head, Judgment::Good, 40),
        ];
        let mut live = NoteDistribution::new(&chart, &PlayLog::new(&chart), length_ns);
        let mut log = PlayLog::new(&chart);
        for event in &events {
            log.record_judge(event);
            live.record(
                chart.notes[event.note_index as usize].time_ns,
                NoteJudgment {
                    judgment: event.judgment,
                    offset_ns: event.offset_ns,
                },
            );
        }
        assert_eq!(live, NoteDistribution::new(&chart, &log, length_ns));
    }

    #[test]
    fn timing_numbers_follow_beatoraja_distribution() {
        let chart = mixed_chart();
        let mut log = PlayLog::new(&chart);
        // FAST가 양수다. POOR와 ±150ms 밖은 평균에 넣지 않는다.
        log.record_judge(&event(0, NotePart::Head, Judgment::PGreat, -10));
        log.record_judge(&event(1, NotePart::Head, Judgment::Great, 25));
        log.record_judge(&event(2, NotePart::Head, Judgment::Poor, 200));
        let result = PlayResult::new(
            &chart,
            &ScoreBoard::default(),
            &GrooveGauge::new(&chart),
            false,
            log,
        );
        // 평균 (10 − 25) / 2 = −7.5, 표준편차 17.5.
        assert_eq!(result.number(property::NUMBER_TIMING_AVERAGE), Some(-7));
        assert_eq!(
            result.number(property::NUMBER_TIMING_AVERAGE_AFTERDOT),
            Some(-50)
        );
        assert_eq!(result.number(property::NUMBER_TIMING_STDDEV), Some(17));
        assert_eq!(
            result.number(property::NUMBER_TIMING_STDDEV_AFTERDOT),
            Some(50)
        );
        // 노트 4개(CN 2개) 중 맞힌 둘은 10·25ms, POOR와 판정 없는 CN 끝은 1초: (10 + 25 + 2000) / 4.
        assert_eq!(result.number(property::NUMBER_AVERAGE_DURATION), Some(508));
        assert_eq!(
            result.number(property::NUMBER_AVERAGE_DURATION_AFTERDOT),
            Some(75)
        );
        // 빈 점수판은 BAD·POOR가 없어 FULL COMBO 램프다.
        assert_eq!(result.number(property::NUMBER_CLEAR), Some(8));
        assert_eq!(result.number(property::NUMBER_TARGET_CLEAR), Some(0));
        assert_eq!(result.number(property::BUTTON_RANDOM_1P), Some(0));
        let month = result.number(property::NUMBER_CURRENT_MONTH).unwrap();
        assert!((1..=12).contains(&month));
        let mirrored = result.with_lane_option(LaneOption::Mirror);
        assert_eq!(mirrored.number(property::BUTTON_RANDOM_1P), Some(1));
        assert_eq!(mirrored.number(property::BUTTON_RANDOM_2P), Some(0));

        let empty = PlayResult::new(
            &chart,
            &ScoreBoard::default(),
            &GrooveGauge::new(&chart),
            false,
            PlayLog::new(&chart),
        );
        assert_eq!(empty.number(property::NUMBER_TIMING_AVERAGE), None);
    }

    #[test]
    fn gauge_log_records_one_sample_per_interval_until_the_song_ends() {
        let chart = mixed_chart();
        let song_length_ns = song_length_ns(&chart);
        let mut log = PlayLog::new(&chart);
        let ms = |value: i64| value * NANOS_PER_MILLI;
        log.record_gauge(ms(-10), song_length_ns, 20.0);
        log.record_gauge(ms(0), song_length_ns, 22.0);
        log.record_gauge(ms(100), song_length_ns, 30.0);
        // 프레임이 밀려도 한 프레임에 하나만 더한다.
        log.record_gauge(ms(1600), song_length_ns, 40.0);
        log.record_gauge(ms(1610), song_length_ns, 41.0);
        log.record_gauge(ms(2600), song_length_ns, 50.0);
        let result = PlayResult::new(
            &chart,
            &ScoreBoard::default(),
            &GrooveGauge::new(&chart),
            false,
            log,
        );
        let history = result.gauge_history().unwrap();
        assert_eq!(history.samples_percent, [22.0, 40.0, 41.0]);
        assert_eq!(history.duration_ms, 2500);
        assert_eq!(history.border_percent, 80.0);
    }
}
