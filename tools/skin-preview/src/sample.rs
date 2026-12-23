//! 가짜 차트, 점수, 스킨 값. 숫자 번호는 `prismic_skin::pskin_map`이 쓰는 LR2·beatoraja 번호다.

use prismic_bms::{Lane, Note, NoteKind, SpeedChange};
use prismic_render::{BpmGraph, LaneCover, NOTE_CHART_CATEGORY_COUNT, NoteColumn, PlaySource};
use prismic_skin::NoteChartKind;

pub const NS_PER_MS: i64 = 1_000_000;
pub const BPM: f64 = 156.0;
pub const PICTURE_SIDE_PX: u32 = 512;
pub const TIMING_WINDOWS_MS: [[i64; 2]; 5] =
    [[-16, 16], [-33, 33], [-116, 116], [-250, 250], [-250, 250]];

pub struct Xorshift(pub u32);

impl Xorshift {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}

pub struct Judge {
    pub kind: usize,
    pub offset_ms: i64,
    pub gauge_change: f64,
}

#[derive(Default)]
pub struct Score {
    counts: [i32; 6],
    fast_by_kind: [i32; 6],
    pub combo: i32,
    max_combo: i32,
    pub judged: i32,
}

impl Score {
    /// 판정 번호는 PGREAT 0, GREAT 1, GOOD 2, BAD 3, POOR 4다.
    pub fn judge(&mut self, random: &mut Xorshift, forced_kind: Option<i64>) -> Judge {
        let roll = random.next() % 100;
        let kind = match (forced_kind, roll) {
            (Some(kind), _) => kind as usize,
            (None, 0..=69) => 0,
            (None, 70..=91) => 1,
            (None, 92..=96) => 2,
            (None, 97) => 3,
            (None, _) => 4,
        };
        let is_fast = roll % 5 < 2;
        let offset_ms = match kind {
            0 => i64::from(random.next() % 30) - 15,
            1 if is_fast => -25,
            1 => 28,
            _ if is_fast => -80,
            _ => 90,
        };
        self.counts[kind] += 1;
        self.fast_by_kind[kind] += i32::from(is_fast);
        self.judged += 1;
        self.combo = if kind < 3 { self.combo + 1 } else { 0 };
        self.max_combo = self.max_combo.max(self.combo);
        let gauge_change = match kind {
            0 | 1 => 1.1,
            2 => 0.5,
            _ => -4.0,
        };
        Judge {
            kind,
            offset_ms,
            gauge_change,
        }
    }

    fn ex(&self) -> i32 {
        self.counts[0] * 2 + self.counts[1]
    }

    fn timing_count(&self, is_fast: bool) -> i32 {
        let kinds = 1..=2;
        kinds.map(|kind| self.count_on_side(kind, is_fast)).sum()
    }

    fn count_on_side(&self, kind: usize, is_fast: bool) -> i32 {
        if is_fast {
            self.fast_by_kind[kind]
        } else {
            self.counts[kind] - self.fast_by_kind[kind]
        }
    }
}

pub struct SampleValues<'a> {
    pub score: &'a Score,
    pub note_count: i32,
    pub now_ms: i64,
    pub end_ms: i64,
    pub distribution: &'a [NoteColumn],
    pub speed_changes: &'a [SpeedChange],
    pub cover: LaneCover,
    pub has_best: bool,
}

impl SampleValues<'_> {
    fn max_ex(&self) -> i32 {
        self.note_count * 2
    }

    fn best_ex(&self) -> i32 {
        self.max_ex() * 82 / 100
    }

    fn target_ex(&self) -> i32 {
        self.max_ex() * 8 / 9
    }

    fn so_far(&self, final_ex: i32) -> i32 {
        final_ex * self.score.judged / self.note_count.max(1)
    }
}

impl PlaySource for SampleValues<'_> {
    fn number(&self, id: i32) -> Option<i32> {
        let score = self.score;
        let ex = score.ex();
        let judged_max = (score.judged * 2).max(1);
        let elapsed_sec = (self.now_ms.max(0) / 1000) as i32;
        let left_sec = ((self.end_ms - self.now_ms.max(0) + 1000) / 1000) as i32;
        Some(match id {
            150 | 152 | 170 | 172 if !self.has_best => return None,
            14 => self.cover.active_sudden_white() as i32,
            314 => self.cover.lift_white as i32,
            71 | 100 | 101 => ex,
            72 => self.max_ex(),
            74 | 106 => self.note_count,
            90 => 312,
            91 => 78,
            92 | 160 => 156,
            96 => 12,
            102 => ex * 100 / judged_max,
            103 => ex * 10_000 / judged_max % 100,
            104 => score.combo,
            105 => score.max_combo,
            110..=114 => score.counts[(id - 110) as usize],
            115 => ex * 100 / self.max_ex(),
            116 => ex * 10_000 / self.max_ex() % 100,
            121 | 151 => self.target_ex(),
            150 | 170 => self.best_ex(),
            152 | 172 => ex - self.so_far(self.best_ex()),
            153 => ex - self.so_far(self.target_ex()),
            154 => ex - self.max_ex() * 7 / 9,
            161 => elapsed_sec / 60,
            162 => elapsed_sec % 60,
            163 => left_sec / 60,
            164 => left_sec % 60,
            310 => 3,
            311 => 25,
            312 | 1312 => 500,
            313 | 1313 => 300,
            368 => 320,
            372 | 374 => -3,
            373 | 375 | 377 => 20,
            376 => 11,
            410..=419 => score.count_on_side(((id - 410) / 2) as usize, id % 2 == 0),
            420 => score.counts[5],
            423 => score.timing_count(true),
            424 => score.timing_count(false),
            425 => score.counts[3] + score.counts[4],
            1163 => 2,
            1164 => 4,
            _ => return None,
        })
    }

    fn text(&self, id: i32) -> &str {
        match id {
            1 => "AAA",
            10 => "月光リフレクション",
            11 => "[ANOTHER]",
            12 => "月光リフレクション [ANOTHER]",
            13 => "FUTURE BASS",
            14 | 16 => "프리즘 feat. prismic",
            _ => "",
        }
    }

    fn rate(&self, id: i32) -> f32 {
        let max_ex = self.max_ex() as f32;
        let best_ex = if self.has_best { self.best_ex() } else { 0 };
        match id {
            4 | 5 => self.cover.sudden_fraction() as f32,
            6 | 101 => (self.now_ms.max(0) as f32 / self.end_ms as f32).min(1.0),
            110 | 147 => self.score.ex() as f32 / max_ex,
            111 => self.score.ex() as f32 / (self.score.judged * 2).max(1) as f32,
            112 => self.so_far(best_ex) as f32 / max_ex,
            114 => self.so_far(self.target_ex()) as f32 / max_ex,
            140..=144 => self.score.counts[(id - 140) as usize] as f32 / self.note_count as f32,
            145 => self.score.max_combo as f32 / self.note_count as f32,
            _ => 0.0,
        }
    }

    fn button(&self, id: i32) -> Option<i32> {
        match id {
            42 => Some(2),
            77 => Some(1),
            _ => self.number(id),
        }
    }

    fn note_distribution(&self, _: NoteChartKind) -> &[NoteColumn] {
        self.distribution
    }

    fn bpm_graph(&self) -> Option<BpmGraph<'_>> {
        Some(BpmGraph {
            changes: self.speed_changes,
            main_bpm: BPM,
            min_bpm: 78.0,
            max_bpm: 312.0,
            length_ns: self.end_ms * NS_PER_MS,
        })
    }
}

/// 켜 둘 LR2 op 번호: BGA 설정, 난이도 ANOTHER, 7K, 롱노트, BPM 변화.
pub fn system_ops(has_stagefile: bool) -> impl Iterator<Item = i32> {
    let stagefile_op = if has_stagefile { 191 } else { 190 };
    [30, 31, 154, 160, 173, 177, stagefile_op].into_iter()
}

pub fn notes(random: &mut Xorshift, end_ms: i64) -> Vec<Note> {
    const LONG_NOTE_MS: i64 = 600;
    let sixteenth_ms = 60_000.0 / BPM / 4.0;
    let beat_at = |ms: i64| ms as f64 / 60_000.0 * BPM;
    let mut notes = Vec::new();
    let mut busy_until_ms = [0; 8];
    for step in 0.. {
        let ms = (f64::from(step) * sixteenth_ms) as i64 + 800;
        if ms > end_ms - 1500 {
            break;
        }
        for _ in 0..1 + random.next() % 2 {
            let lane = (random.next() % 8) as usize;
            let is_scratch_off_beat = lane == 0 && step % 4 != 0;
            if busy_until_ms[lane] > ms || is_scratch_off_beat {
                continue;
            }
            let is_long = random.next().is_multiple_of(17);
            let end = ms + LONG_NOTE_MS;
            busy_until_ms[lane] = if is_long { end + 100 } else { ms + 1 };
            notes.push(Note {
                lane: Lane::ALL[lane],
                time_ns: ms * NS_PER_MS,
                beat: beat_at(ms),
                keysound: None,
                kind: if is_long {
                    NoteKind::Long {
                        end_time_ns: end * NS_PER_MS,
                        end_beat: beat_at(end),
                        end_keysound: None,
                    }
                } else {
                    NoteKind::Normal
                },
            });
        }
    }
    notes
}

pub fn distribution(notes: &[Note], end_ms: i64) -> Vec<NoteColumn> {
    let mut columns = vec![[0; NOTE_CHART_CATEGORY_COUNT]; (end_ms / 1000) as usize + 1];
    for note in notes {
        let category = match note.lane.index() {
            0 => 0,
            lane => lane % 2 + 2,
        };
        let second = (note.time_ns / NS_PER_MS / 1000) as usize;
        columns[second][category.min(NOTE_CHART_CATEGORY_COUNT - 1)] += 1;
    }
    columns
}

pub fn speed_changes(end_ms: i64) -> [SpeedChange; 4] {
    let at = |thirds_of_half: i64, bpm| SpeedChange {
        time_ns: end_ms * NS_PER_MS * thirds_of_half / 6,
        bpm,
    };
    [at(0, BPM), at(2, 312.0), at(3, 78.0), at(4, BPM)]
}

/// BGA와 스테이지파일 자리에 쓰는 그림.
pub fn picture() -> Vec<u8> {
    let side = PICTURE_SIDE_PX as f32;
    let mut rgba = Vec::with_capacity((PICTURE_SIDE_PX * PICTURE_SIDE_PX * 4) as usize);
    for y in 0..PICTURE_SIDE_PX {
        for x in 0..PICTURE_SIDE_PX {
            let (u, v) = (x as f32 / side, y as f32 / side);
            let radius = (u - 0.5).hypot(v - 0.45);
            let ring = ((radius * 40.0).sin() * 0.5 + 0.5) * 0.25;
            let color = [
                0.10 + 0.5 * u * v + ring * 0.6,
                0.12 + 0.25 * v + ring * 0.4,
                0.30 + 0.4 * (1.0 - u) + ring,
            ];
            rgba.extend(color.map(|channel| (channel.min(1.0) * 255.0) as u8));
            rgba.push(255);
        }
    }
    rgba
}
