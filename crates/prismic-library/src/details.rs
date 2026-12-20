//! 차트를 전부 읽어야 아는 곡 선택 표시 정보. 정의는 beatoraja `SongInformation`을 따르고,
//! 노트 수와 TOTAL은 플레이와 같은 `prismic-judge` 정의를 쓴다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/song/SongInformation.java

use prismic_bms::{Chart, Lane, NoteKind, SpeedChange};

/// 노트 분포 한 열(1초)의 분류 수. 분류 번호는 `NOTE_TYPE_*`다.
pub const NOTE_TYPE_COUNT: usize = 7;
/// 분류 번호. beatoraja `SkinNoteDistributionGraph`의 노트 종류 순서다(아래부터 쌓는다).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNoteDistributionGraph.java
pub const NOTE_TYPE_SCRATCH_LN_END: usize = 0;
pub const NOTE_TYPE_SCRATCH_LN_BODY: usize = 1;
pub const NOTE_TYPE_SCRATCH: usize = 2;
pub const NOTE_TYPE_KEY_LN_END: usize = 3;
pub const NOTE_TYPE_KEY_LN_BODY: usize = 4;
pub const NOTE_TYPE_KEY: usize = 5;
pub const NOTE_TYPE_MINE: usize = 6;

pub type NoteTypeColumn = [u16; NOTE_TYPE_COUNT];

const NANOS_PER_SECOND: i64 = 1_000_000_000;
// 그래프 스프라이트 예산이 열 수 × 100이고 목록의 차트마다 분포를 들고 있어서, 24시간 차트도 1시간 분량만 잡는다.
// 정상 차트는 1시간보다 짧다. 넘는 차트는 1시간 뒤 노트가 모두 마지막 열에 쌓인다.
const MAX_NOTE_DISTRIBUTION_COLUMNS: usize = 3600;
/// beatoraja `SongInformation`: 평균 밀도는 (전체 노트 ÷ 열 수 ÷ 4)보다 적은 열을 빼고 낸다.
const DENSITY_SPARSE_COLUMN_DIVISOR: u32 = 4;
/// 밀도에 넣는 분류. 지뢰는 세지 않는다.
const DENSITY_NOTE_TYPES: usize = NOTE_TYPE_MINE;

/// 판정 대상 노트의 종류별 수. CN은 시작과 끝 2개로 센다. 합이 `ChartDetails::note_count`다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoteCounts {
    pub key: u32,
    pub key_long: u32,
    pub scratch: u32,
    pub scratch_long: u32,
    pub mine: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartDetails {
    /// 판정 대상 노트 수(`prismic_judge::judged_note_count`).
    pub note_count: u32,
    pub note_counts: NoteCounts,
    pub min_bpm: f64,
    pub max_bpm: f64,
    /// 판정 대상 노트가 가장 많은 BPM. 같으면 먼저 나온 BPM이다.
    pub main_bpm: f64,
    /// 마지막 노트(CN은 끝)의 차트 시각. 노트가 없으면 0이다.
    pub length_ns: i64,
    pub has_long_notes: bool,
    pub has_mines: bool,
    pub has_random: bool,
    /// BPM 변화나 STOP이 있다.
    pub has_bpm_change: bool,
    /// `prismic_judge::chart_total`.
    pub total: f64,
    /// 1초당 노트 수의 평균(beatoraja `SongInformation.density`).
    pub density_average: f64,
    /// 시각순. 첫 항목은 0ns의 시작 BPM이고, 마지막 항목은 `length_ns`의 끝이다.
    pub speed_changes: Vec<SpeedChange>,
    /// 1초에 한 열. 길이는 `note_distribution_column_count(length_ns)`다.
    pub note_types_per_second: Vec<NoteTypeColumn>,
}

impl ChartDetails {
    pub fn of(chart: &Chart, has_random: bool) -> Self {
        let (min_bpm, max_bpm) = bpm_range(chart);
        let length_ns = song_length_ns(chart);
        let note_types_per_second = note_types_per_second(chart, length_ns);
        let note_count = prismic_judge::judged_note_count(chart);
        let speed_changes = speed_changes(chart, length_ns);
        Self {
            note_count,
            note_counts: note_counts(chart),
            min_bpm,
            max_bpm,
            main_bpm: main_bpm(chart),
            length_ns,
            has_long_notes: chart
                .notes
                .iter()
                .any(|note| matches!(note.kind, NoteKind::Long { .. })),
            has_mines: chart
                .notes
                .iter()
                .any(|note| matches!(note.kind, NoteKind::Mine { .. })),
            has_random,
            has_bpm_change: min_bpm != max_bpm || !chart.stops.is_empty(),
            total: prismic_judge::chart_total(chart),
            density_average: density_average(&note_types_per_second, note_count),
            speed_changes,
            note_types_per_second,
        }
    }
}

/// 곡 길이. 마지막 노트(CN은 끝)의 차트 시각이고, 노트가 없으면 0이다.
pub fn song_length_ns(chart: &Chart) -> i64 {
    chart
        .notes
        .iter()
        .map(|note| match note.kind {
            NoteKind::Long { end_time_ns, .. } => end_time_ns,
            NoteKind::Normal | NoteKind::Mine { .. } => note.time_ns,
        })
        .max()
        .unwrap_or(0)
}

/// 0보다 큰 BPM의 (최소, 최대). 그런 구간이 없으면 시작 BPM이다.
pub fn bpm_range(chart: &Chart) -> (f64, f64) {
    let bpms = chart
        .timing
        .iter()
        .map(|segment| segment.bpm)
        .filter(|bpm| *bpm > 0.0);
    let min_bpm = bpms.clone().fold(f64::INFINITY, f64::min);
    let max_bpm = bpms.fold(0.0, f64::max);
    let initial_bpm = chart.meta.initial_bpm;
    (
        if min_bpm.is_finite() {
            min_bpm
        } else {
            initial_bpm
        },
        if max_bpm > 0.0 { max_bpm } else { initial_bpm },
    )
}

/// 곡 길이 `length_ns`의 노트 분포 그래프 열 수(1초 한 열). `length_ns / 1초 + 1`이되 3600을 넘지 않는다.
/// 그보다 뒤 노트는 마지막 열에 센다. 노트 분포를 만드는 곳은 모두 이 열 수를 쓴다.
pub fn note_distribution_column_count(length_ns: i64) -> usize {
    ((length_ns.max(0) / NANOS_PER_SECOND) as usize + 1).min(MAX_NOTE_DISTRIBUTION_COLUMNS)
}

/// 노트 종류별 초당 분포. 열 수는 `note_distribution_column_count(length_ns)`다.
pub fn note_types_per_second(chart: &Chart, length_ns: i64) -> Vec<NoteTypeColumn> {
    let column_count = note_distribution_column_count(length_ns);
    let mut columns = vec![[0; NOTE_TYPE_COUNT]; column_count];
    let second =
        |time_ns: i64| ((time_ns.max(0) / NANOS_PER_SECOND) as usize).min(column_count - 1);
    for note in &chart.notes {
        let scratch = note.lane == Lane::Scratch;
        let start = second(note.time_ns);
        match note.kind {
            NoteKind::Normal => {
                let category = if scratch {
                    NOTE_TYPE_SCRATCH
                } else {
                    NOTE_TYPE_KEY
                };
                add(&mut columns[start][category]);
            }
            // CN 몸통은 시작부터 끝 초까지 칸마다 세고, 끝 초에서는 몸통 대신 끝으로 센다
            // (CN 끝도 판정하므로 beatoraja의 `ignoreLNEnd`가 참인 경우와 같다).
            NoteKind::Long { end_time_ns, .. } => {
                let (body, end) = if scratch {
                    (NOTE_TYPE_SCRATCH_LN_BODY, NOTE_TYPE_SCRATCH_LN_END)
                } else {
                    (NOTE_TYPE_KEY_LN_BODY, NOTE_TYPE_KEY_LN_END)
                };
                let end_second = second(end_time_ns);
                for column in &mut columns[start..=end_second.max(start)] {
                    add(&mut column[body]);
                }
                let end_column = &mut columns[end_second];
                end_column[body] = end_column[body].saturating_sub(1);
                add(&mut end_column[end]);
            }
            NoteKind::Mine { .. } => add(&mut columns[start][NOTE_TYPE_MINE]),
        }
    }
    columns
}

fn add(count: &mut u16) {
    *count = count.saturating_add(1);
}

fn note_counts(chart: &Chart) -> NoteCounts {
    let mut counts = NoteCounts::default();
    for note in &chart.notes {
        let scratch = note.lane == Lane::Scratch;
        match (note.kind, scratch) {
            (NoteKind::Normal, false) => counts.key += 1,
            (NoteKind::Normal, true) => counts.scratch += 1,
            (NoteKind::Long { .. }, false) => counts.key_long += 2,
            (NoteKind::Long { .. }, true) => counts.scratch_long += 2,
            (NoteKind::Mine { .. }, _) => counts.mine += 1,
        }
    }
    counts
}

/// `time_ns`에 스크롤하는 BPM. STOP 동안은 STOP 전 구간의 BPM이다.
fn bpm_at(chart: &Chart, time_ns: i64) -> f64 {
    let index = chart
        .timing
        .partition_point(|segment| segment.time_ns <= time_ns);
    index
        .checked_sub(1)
        .and_then(|index| chart.timing.get(index))
        .map_or(chart.meta.initial_bpm, |segment| segment.bpm)
}

/// beatoraja는 BPM마다 노트 수를 `HashMap`에 모아 가장 많은 BPM을 고르고, 같으면 순회 순서에 맡긴다.
/// 결과가 순회 순서에 따라 달라지지 않게 먼저 나온 BPM을 고른다.
fn main_bpm(chart: &Chart) -> f64 {
    let mut counts: Vec<(f64, u32)> = Vec::new();
    let mut count_at = |time_ns: i64| {
        let bpm = bpm_at(chart, time_ns);
        match counts.iter_mut().find(|(known, _)| *known == bpm) {
            Some((_, count)) => *count += 1,
            None => counts.push((bpm, 1)),
        }
    };
    for note in &chart.notes {
        match note.kind {
            NoteKind::Normal => count_at(note.time_ns),
            NoteKind::Long { end_time_ns, .. } => {
                count_at(note.time_ns);
                count_at(end_time_ns);
            }
            NoteKind::Mine { .. } => {}
        }
    }
    let mut best: Option<(f64, u32)> = None;
    for (bpm, count) in counts {
        if best.is_none_or(|(_, best_count)| count > best_count) {
            best = Some((bpm, count));
        }
    }
    best.map_or(chart.meta.initial_bpm, |(bpm, _)| bpm)
}

/// beatoraja `SongInformation`의 speedchange: 속도가 바뀌는 시각마다 한 항목, STOP은 0이다.
fn speed_changes(chart: &Chart, length_ns: i64) -> Vec<SpeedChange> {
    // 같은 시각이면 BPM 구간을 먼저, STOP을 뒤에 둔다. STOP 시작 시각에도 BPM 구간이 생기기 때문이다.
    let mut events: Vec<(i64, u8, f64)> = chart
        .timing
        .iter()
        .map(|segment| (segment.time_ns, 0, segment.bpm))
        .chain(chart.stops.iter().map(|stop| (stop.time_ns, 1, 0.0)))
        .collect();
    events.sort_by_key(|&(time_ns, order, _)| (time_ns, order));
    let mut changes = vec![SpeedChange {
        time_ns: 0,
        bpm: chart.meta.initial_bpm,
    }];
    for (time_ns, _, bpm) in events {
        let last = changes.last_mut().expect("changes starts non-empty");
        if last.bpm == bpm {
            continue;
        }
        if last.time_ns == time_ns {
            last.bpm = bpm;
        } else {
            changes.push(SpeedChange { time_ns, bpm });
        }
    }
    // 같은 시각에서 덮어써 앞 항목과 같아진 경우를 합친다.
    changes.dedup_by(|later, earlier| later.bpm == earlier.bpm);
    let last = *changes.last().expect("changes starts non-empty");
    if last.time_ns < length_ns {
        changes.push(SpeedChange {
            time_ns: length_ns,
            bpm: last.bpm,
        });
    }
    changes
}

fn density_average(columns: &[NoteTypeColumn], note_count: u32) -> f64 {
    let sparse_limit = note_count / columns.len().max(1) as u32 / DENSITY_SPARSE_COLUMN_DIVISOR;
    let mut sum = 0u32;
    let mut dense_columns = 0u32;
    for column in columns {
        let notes: u32 = column[..DENSITY_NOTE_TYPES]
            .iter()
            .map(|&count| u32::from(count))
            .sum();
        if notes >= sparse_limit {
            sum += notes;
            dense_columns += 1;
        }
    }
    if dense_columns == 0 {
        0.0
    } else {
        f64::from(sum) / f64::from(dense_columns)
    }
}
