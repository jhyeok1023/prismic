use crate::chart::{Chart, Lane, NoteKind};
use crate::rng::SplitMix64;

const KEYS: [Lane; KEY_COUNT] = [
    Lane::Key1,
    Lane::Key2,
    Lane::Key3,
    Lane::Key4,
    Lane::Key5,
    Lane::Key6,
    Lane::Key7,
];
const KEY_COUNT: usize = 7;

/// beatoraja `Randomizer.SRAN_THRESHOLD`(40ms). IIDX S-RANDOM의 연타 처리 자료가 없어 beatoraja를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/pattern/Randomizer.java
const S_RANDOM_JACK_THRESHOLD_NS: i64 = 40_000_000;

/// 7K SP 배치 옵션. 스크래치는 어느 옵션에서도 움직이지 않는다.
/// https://p.eagate.573.jp/game/2dx/31/howto/play/option.html
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LaneOption {
    #[default]
    Off,
    Random,
    RRandom,
    SRandom,
    Mirror,
}

impl LaneOption {
    /// IIDX 옵션 화면의 위에서 아래 순서다(OFF가 맨 위).
    /// https://remywiki.com/Beatmania_IIDX (STYLE MODIFIERS)
    pub const ALL: [LaneOption; 5] = [
        LaneOption::Off,
        LaneOption::Random,
        LaneOption::RRandom,
        LaneOption::SRandom,
        LaneOption::Mirror,
    ];

    /// `ALL`에서 다음 옵션. 마지막 다음은 처음이다.
    pub fn next(self) -> Self {
        Self::ALL[(self.position() + 1) % Self::ALL.len()]
    }

    /// `ALL`에서 이전 옵션. 처음 이전은 마지막이다.
    pub fn previous(self) -> Self {
        Self::ALL[(self.position() + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    fn position(self) -> usize {
        Self::ALL
            .iter()
            .position(|&option| option == self)
            .unwrap_or(0)
    }

    /// 설정 파일에 쓰는 이름.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Random => "random",
            Self::RRandom => "r-random",
            Self::SRandom => "s-random",
            Self::Mirror => "mirror",
        }
    }

    /// `name`의 반대. 모르는 이름이면 `None`이다.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|option| option.name() == name)
    }

    /// 스킨 버튼 42(beatoraja `option_1p`)의 값. beatoraja `Random` 열거 순서다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/pattern/Random.java
    pub fn skin_index(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Mirror => 1,
            Self::Random => 2,
            Self::RRandom => 3,
            Self::SRandom => 4,
        }
    }
}

/// `chart`의 노트와 보이지 않는 노트 레인을 `option`대로 바꾼다. 무작위 옵션은 `seed`로 뽑는다.
/// 같은 차트·옵션·시드면 같은 배치가 나온다. 바꾼 뒤에도 두 목록은 `(time_ns, lane)` 순서다.
pub fn apply_lane_option(chart: &mut Chart, option: LaneOption, seed: u64) {
    let mut rng = SplitMix64::new(seed);
    match option {
        LaneOption::Off => return,
        LaneOption::Mirror => remap_whole_chart(chart, mirror()),
        LaneOption::Random => remap_whole_chart(chart, random_permutation(&mut rng)),
        LaneOption::RRandom => remap_whole_chart(chart, rotation(&mut rng)),
        LaneOption::SRandom => apply_s_random(chart, &mut rng),
    }
    chart.notes.sort_by_key(|note| (note.time_ns, note.lane));
    chart
        .invisible_notes
        .sort_by_key(|note| (note.time_ns, note.lane));
}

/// 원래 건반 위치(0 = 1번 건반) → 새 건반 위치.
type KeyMap = [usize; KEY_COUNT];

fn key_position(lane: Lane) -> Option<usize> {
    lane.index().checked_sub(Lane::Key1.index())
}

fn mapped(lane: Lane, map: &KeyMap) -> Lane {
    key_position(lane).map_or(lane, |position| KEYS[map[position]])
}

fn remap_whole_chart(chart: &mut Chart, map: KeyMap) {
    for note in &mut chart.notes {
        note.lane = mapped(note.lane, &map);
    }
    for note in &mut chart.invisible_notes {
        note.lane = mapped(note.lane, &map);
    }
}

fn mirror() -> KeyMap {
    std::array::from_fn(|position| KEY_COUNT - 1 - position)
}

fn random_permutation(rng: &mut SplitMix64) -> KeyMap {
    let mut map: KeyMap = std::array::from_fn(|position| position);
    for last in (1..KEY_COUNT).rev() {
        map.swap(last, rng.next_below(last + 1));
    }
    map
}

/// IIDX R-RANDOM은 정규 배치와 미러 배치를 한 칸씩 돌린 12가지다(돌리지 않은 두 배치는 없다).
/// http://sion-lab.net/glossary/bm2dx , https://www.nicovideo.jp/watch/sm25594341
fn rotation(rng: &mut SplitMix64) -> KeyMap {
    let rotations = KEY_COUNT - 1;
    let pick = rng.next_below(2 * rotations);
    let mirrored = pick >= rotations;
    let shift = pick % rotations + 1;
    std::array::from_fn(|position| {
        let base = if mirrored {
            KEY_COUNT - 1 - position
        } else {
            position
        };
        (base + shift) % KEY_COUNT
    })
}

/// S-RANDOM은 같은 시각의 노트 묶음마다 레인을 새로 뽑는다. IIDX에 CN·연타 처리 자료가 없어
/// beatoraja `SRandomizer`(`TimeBasedRandomizer.timeBasedShuffle`, `Randomizer.permutate`)와 같게 한다.
/// - 롱노트는 끝날 때까지(끝 시각 포함) 원래 레인과 새 레인을 묶어 두고 다른 노트에 주지 않는다.
/// - 노트는 마지막 노트가 40ms보다 오래 전인 레인에 먼저 놓고, 모자라면 가장 오래 쉰 레인에 놓는다.
/// - 지뢰와 보이지 않는 노트는 연타 계산에 넣지 않고 남은 레인을 받는다.
///
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/pattern/Randomizer.java
fn apply_s_random(chart: &mut Chart, rng: &mut SplitMix64) {
    let mut shuffler = SRandomShuffler::default();
    let (mut note_start, mut invisible_start) = (0, 0);
    loop {
        let note_time = chart.notes.get(note_start).map(|note| note.time_ns);
        let invisible_time = chart
            .invisible_notes
            .get(invisible_start)
            .map(|note| note.time_ns);
        let time_ns = match (note_time, invisible_time) {
            (Some(a), Some(b)) => a.min(b),
            (Some(time_ns), None) | (None, Some(time_ns)) => time_ns,
            (None, None) => break,
        };
        let note_end = note_start
            + chart.notes[note_start..]
                .iter()
                .take_while(|note| note.time_ns == time_ns)
                .count();
        let invisible_end = invisible_start
            + chart.invisible_notes[invisible_start..]
                .iter()
                .take_while(|note| note.time_ns == time_ns)
                .count();

        let mut timeline = Timeline::default();
        for note in &chart.notes[note_start..note_end] {
            let Some(position) = key_position(note.lane) else {
                continue;
            };
            match note.kind {
                NoteKind::Normal => timeline.has_note[position] = true,
                NoteKind::Long { end_time_ns, .. } => {
                    timeline.has_note[position] = true;
                    timeline.long_end_ns[position] = Some(end_time_ns);
                }
                NoteKind::Mine { .. } => {}
            }
        }
        let map = shuffler.shuffle(time_ns, &timeline, rng);
        for note in &mut chart.notes[note_start..note_end] {
            note.lane = mapped(note.lane, &map);
        }
        for note in &mut chart.invisible_notes[invisible_start..invisible_end] {
            note.lane = mapped(note.lane, &map);
        }
        note_start = note_end;
        invisible_start = invisible_end;
    }
}

/// 한 시각의 원래 건반 위치별 내용.
#[derive(Default)]
struct Timeline {
    /// 일반 노트나 롱노트 시작이 있다(지뢰는 뺀다).
    has_note: [bool; KEY_COUNT],
    long_end_ns: [Option<i64>; KEY_COUNT],
}

#[derive(Clone, Copy)]
struct LongNoteLock {
    target: usize,
    end_ns: i64,
}

#[derive(Default)]
struct SRandomShuffler {
    /// 원래 건반 위치별로 지금 진행 중인 롱노트.
    locks: [Option<LongNoteLock>; KEY_COUNT],
    /// 새 건반 위치별로 마지막에 노트를 놓은 시각.
    last_note_ns: [Option<i64>; KEY_COUNT],
}

impl SRandomShuffler {
    fn shuffle(&mut self, time_ns: i64, timeline: &Timeline, rng: &mut SplitMix64) -> KeyMap {
        for lock in &mut self.locks {
            if lock.is_some_and(|held| held.end_ns < time_ns) {
                *lock = None;
            }
        }
        let mut map: KeyMap = std::array::from_fn(|position| position);
        let mut target_taken = [false; KEY_COUNT];
        for (source, lock) in self.locks.iter().enumerate() {
            if let Some(held) = lock {
                map[source] = held.target;
                target_taken[held.target] = true;
            }
        }
        let free_source: [bool; KEY_COUNT] =
            std::array::from_fn(|source| self.locks[source].is_none());

        // 원래 차트의 동시 노트 수는 최대 7개라 버퍼가 작다. 로드 때 한 번만 도는 코드다.
        let mut rested = Vec::with_capacity(KEY_COUNT);
        let mut recent = Vec::with_capacity(KEY_COUNT);
        for target in (0..KEY_COUNT).filter(|&target| !target_taken[target]) {
            let rested_enough = self.last_note_ns[target]
                .is_none_or(|last_ns| time_ns - last_ns > S_RANDOM_JACK_THRESHOLD_NS);
            if rested_enough {
                rested.push(target);
            } else {
                recent.push(target);
            }
        }

        for source in (0..KEY_COUNT).filter(|&source| free_source[source]) {
            if !timeline.has_note[source] {
                continue;
            }
            let target = if rested.is_empty() {
                let oldest_ns = recent
                    .iter()
                    .filter_map(|&target| self.last_note_ns[target])
                    .min();
                let oldest_count = recent
                    .iter()
                    .filter(|&&target| self.last_note_ns[target] == oldest_ns)
                    .count();
                let pick = rng.next_below(oldest_count);
                let index = recent
                    .iter()
                    .enumerate()
                    .filter(|&(_, &target)| self.last_note_ns[target] == oldest_ns)
                    .nth(pick)
                    .map_or(0, |(index, _)| index);
                recent.remove(index)
            } else {
                rested.remove(rng.next_below(rested.len()))
            };
            map[source] = target;
            self.last_note_ns[target] = Some(time_ns);
            if let Some(end_ns) = timeline.long_end_ns[source] {
                self.locks[source] = Some(LongNoteLock { target, end_ns });
            }
        }

        rested.append(&mut recent);
        for source in (0..KEY_COUNT).filter(|&source| free_source[source]) {
            if timeline.has_note[source] {
                continue;
            }
            map[source] = rested.remove(rng.next_below(rested.len()));
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::chart::{ChartMeta, InvisibleNote, Note};

    const MS: i64 = 1_000_000;

    fn note(lane: Lane, time_ns: i64, kind: NoteKind) -> Note {
        Note {
            lane,
            time_ns,
            beat: 0.0,
            keysound: None,
            kind,
        }
    }

    fn long(lane: Lane, time_ns: i64, end_time_ns: i64) -> Note {
        note(
            lane,
            time_ns,
            NoteKind::Long {
                end_time_ns,
                end_beat: 0.0,
                end_keysound: None,
            },
        )
    }

    fn chart(mut notes: Vec<Note>, invisible_notes: Vec<InvisibleNote>) -> Chart {
        notes.sort_by_key(|note| (note.time_ns, note.lane));
        Chart {
            meta: ChartMeta::default(),
            notes,
            invisible_notes,
            bgm_events: Vec::new(),
            bga_events: Vec::new(),
            bar_lines_ns: Vec::new(),
            timing: Vec::new(),
            stops: Vec::new(),
            keysound_paths: Vec::new(),
            keysounds: Vec::new(),
            bga_paths: Vec::new(),
            random_seed: 0,
        }
    }

    /// 레인마다 한 번씩, 시각이 레인 순서인 차트. 원래 레인을 시각으로 알 수 있다.
    fn staircase() -> Chart {
        chart(
            Lane::ALL
                .iter()
                .map(|&lane| note(lane, lane.index() as i64 * 1000 * MS, NoteKind::Normal))
                .collect(),
            Vec::new(),
        )
    }

    fn lanes_by_time(chart: &Chart) -> Vec<Lane> {
        chart.notes.iter().map(|note| note.lane).collect()
    }

    fn whole_chart_map(option: LaneOption, seed: u64) -> Vec<Lane> {
        let mut chart = staircase();
        apply_lane_option(&mut chart, option, seed);
        lanes_by_time(&chart)
    }

    #[test]
    fn options_cycle_in_iidx_order_and_round_trip_names() {
        assert_eq!(LaneOption::Off.next(), LaneOption::Random);
        assert_eq!(LaneOption::Mirror.next(), LaneOption::Off);
        assert_eq!(LaneOption::Off.previous(), LaneOption::Mirror);
        assert_eq!(LaneOption::SRandom.previous(), LaneOption::RRandom);
        for option in LaneOption::ALL {
            assert_eq!(LaneOption::from_name(option.name()), Some(option));
        }
        assert_eq!(LaneOption::from_name("RANDOM"), None);
    }

    #[test]
    fn off_keeps_chart() {
        let mut changed = staircase();
        apply_lane_option(&mut changed, LaneOption::Off, 1);
        assert_eq!(changed, staircase());
    }

    #[test]
    fn mirror_reverses_keys_and_keeps_scratch() {
        assert_eq!(
            whole_chart_map(LaneOption::Mirror, 0),
            vec![
                Lane::Scratch,
                Lane::Key7,
                Lane::Key6,
                Lane::Key5,
                Lane::Key4,
                Lane::Key3,
                Lane::Key2,
                Lane::Key1,
            ]
        );
    }

    #[test]
    fn random_is_a_permutation_fixed_by_seed() {
        for seed in 0..100 {
            let lanes = whole_chart_map(LaneOption::Random, seed);
            assert_eq!(lanes[0], Lane::Scratch);
            assert_eq!(lanes.iter().collect::<HashSet<_>>().len(), Lane::COUNT);
            assert_eq!(lanes, whole_chart_map(LaneOption::Random, seed));
        }
    }

    #[test]
    fn r_random_has_twelve_patterns_without_plain_or_mirror() {
        let plain: Vec<Lane> = Lane::ALL.to_vec();
        let mirror = whole_chart_map(LaneOption::Mirror, 0);
        let patterns: HashSet<Vec<Lane>> = (0..1000)
            .map(|seed| whole_chart_map(LaneOption::RRandom, seed))
            .collect();
        assert_eq!(patterns.len(), 12);
        assert!(!patterns.contains(&plain));
        assert!(!patterns.contains(&mirror));
        assert!(patterns.iter().all(|lanes| lanes[0] == Lane::Scratch));
    }

    #[test]
    fn s_random_keeps_chords_apart_and_scratch_fixed() {
        for seed in 0..100 {
            let mut chord = chart(
                Lane::ALL
                    .iter()
                    .map(|&lane| note(lane, 0, NoteKind::Normal))
                    .collect(),
                Vec::new(),
            );
            apply_lane_option(&mut chord, LaneOption::SRandom, seed);
            let lanes = lanes_by_time(&chord);
            assert_eq!(lanes.iter().collect::<HashSet<_>>().len(), Lane::COUNT);
            assert_eq!(lanes, Lane::ALL.to_vec(), "정렬은 (시각, 레인) 순서다");
            assert!(chord.notes.iter().any(|note| note.lane == Lane::Scratch));
        }
    }

    #[test]
    fn s_random_keeps_long_note_lane_free_until_its_end() {
        for seed in 0..200 {
            let mut notes = vec![long(Lane::Key1, 0, 500 * MS)];
            for step in 1..=10 {
                for &lane in &KEYS[1..] {
                    notes.push(note(lane, step * 50 * MS, NoteKind::Normal));
                }
            }
            let mut changed = chart(notes, Vec::new());
            apply_lane_option(&mut changed, LaneOption::SRandom, seed);
            let long_lane = changed
                .notes
                .iter()
                .find(|note| matches!(note.kind, NoteKind::Long { .. }))
                .map(|note| note.lane)
                .unwrap();
            assert!(
                changed
                    .notes
                    .iter()
                    .filter(|note| note.time_ns > 0)
                    .all(|note| note.lane != long_lane),
                "seed {seed}: 롱노트 끝(끝 시각 포함)까지 다른 노트가 그 레인에 오면 안 된다"
            );
        }
    }

    #[test]
    fn s_random_avoids_jacks_within_threshold_when_possible() {
        for seed in 0..200 {
            let notes = (0..50)
                .map(|step| note(Lane::Key4, step * 20 * MS, NoteKind::Normal))
                .collect();
            let mut changed = chart(notes, Vec::new());
            apply_lane_option(&mut changed, LaneOption::SRandom, seed);
            for pair in changed.notes.windows(2) {
                assert_ne!(pair[0].lane, pair[1].lane, "seed {seed}: 20ms 간격 연타");
            }
        }
    }

    #[test]
    fn s_random_moves_invisible_notes_and_mines_with_the_timeline() {
        for seed in 0..100 {
            let notes = vec![
                note(Lane::Key1, 0, NoteKind::Normal),
                note(Lane::Key2, 0, NoteKind::Mine { damage_raw: 1 }),
            ];
            let invisible = vec![InvisibleNote {
                lane: Lane::Key3,
                time_ns: 0,
                keysound: None,
            }];
            let mut changed = chart(notes, invisible);
            apply_lane_option(&mut changed, LaneOption::SRandom, seed);
            let mut lanes: Vec<Lane> = changed.notes.iter().map(|note| note.lane).collect();
            lanes.push(changed.invisible_notes[0].lane);
            assert_eq!(lanes.iter().collect::<HashSet<_>>().len(), 3);
            assert!(lanes.iter().all(|&lane| lane != Lane::Scratch));
        }
    }

    #[test]
    fn s_random_is_fixed_by_seed() {
        let notes: Vec<Note> = (0..30)
            .map(|step| {
                note(
                    KEYS[step % KEY_COUNT],
                    step as i64 * 30 * MS,
                    NoteKind::Normal,
                )
            })
            .collect();
        let shuffled = |seed| {
            let mut changed = chart(notes.clone(), Vec::new());
            apply_lane_option(&mut changed, LaneOption::SRandom, seed);
            changed
        };
        assert_eq!(shuffled(7), shuffled(7));
    }
}
