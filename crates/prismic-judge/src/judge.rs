use prismic_bms::{Chart, KeysoundId, Lane, NoteKind};

use crate::windows::{
    BAD_WINDOW_NS, EMPTY_POOR_EARLY_NS, EMPTY_POOR_LATE_NS, GOOD_WINDOW_NS, GREAT_WINDOW_NS,
    PGREAT_WINDOW_NS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Judgment {
    PGreat,
    Great,
    Good,
    Bad,
    /// 노트를 놓쳤거나 CN을 너무 일찍 뗐다.
    Poor,
    /// 노트를 지우지 않는 헛누름(空POOR).
    EmptyPoor,
}

impl Judgment {
    pub const COUNT: usize = 6;

    /// `0..Judgment::COUNT`. 선언 순서다.
    pub const fn index(self) -> usize {
        self as usize
    }

    const fn is_hit(self) -> bool {
        matches!(self, Self::PGreat | Self::Great | Self::Good | Self::Bad)
    }
}

/// CN은 시작(`Head`)과 끝(`Tail`)을 따로 판정한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotePart {
    Head,
    Tail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JudgeEvent {
    /// `Chart::notes`의 인덱스.
    pub note_index: u32,
    pub part: NotePart,
    pub judgment: Judgment,
    /// 입력 시각 − 노트 시각(ns). 음수면 FAST, 양수면 SLOW다.
    /// 놓친 노트는 놓쳤다고 확정한 시각을 입력 시각으로 본다.
    pub offset_ns: i64,
}

#[derive(Debug, Clone, Copy)]
struct Hold {
    note_index: u32,
    end_time_ns: i64,
    end_keysound: Option<KeysoundId>,
}

#[derive(Debug, Clone, Copy)]
struct LaneSound {
    time_ns: i64,
    keysound: Option<KeysoundId>,
}

#[derive(Debug, Clone, Default)]
struct LaneState {
    /// 판정 대상 노트(`Chart::notes` 인덱스). 시각순이고 지뢰는 없다.
    heads: Vec<u32>,
    /// 빈 곳을 누를 때 고를 키음 후보. 보이는 노트와 보이지 않는 노트를 합쳐 시각순으로 둔다.
    sounds: Vec<LaneSound>,
    /// `heads`에서 아직 놓침 여부를 확정하지 않은 첫 위치.
    miss_cursor: usize,
    hold: Option<Hold>,
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    note_index: u32,
    judgment: Judgment,
    offset_ns: i64,
}

/// 한 곡의 판정 상태. 시각 인자는 모두 판정 오프셋을 더한 차트 시각(ns)이고, 호출마다 줄어들면 안 된다.
/// 생성할 때만 할당하고 플레이 중에는 할당하지 않는다.
#[derive(Debug, Clone)]
pub struct Judge {
    note_times_ns: Vec<i64>,
    note_keysounds: Vec<Option<KeysoundId>>,
    long_ends: Vec<Option<(i64, Option<KeysoundId>)>>,
    judged: Vec<bool>,
    lanes: [LaneState; Lane::COUNT],
}

impl Judge {
    pub fn new(chart: &Chart) -> Self {
        let mut lanes: [LaneState; Lane::COUNT] = Default::default();
        let mut long_ends = Vec::with_capacity(chart.notes.len());
        for (index, note) in chart.notes.iter().enumerate() {
            match note.kind {
                NoteKind::Normal | NoteKind::Mine { .. } => long_ends.push(None),
                NoteKind::Long {
                    end_time_ns,
                    end_keysound,
                    ..
                } => long_ends.push(Some((end_time_ns, end_keysound))),
            }
            if matches!(note.kind, NoteKind::Mine { .. }) {
                continue;
            }
            let lane = &mut lanes[note.lane.index()];
            lane.heads.push(index_u32(index));
            lane.sounds.push(LaneSound {
                time_ns: note.time_ns,
                keysound: note.keysound,
            });
        }
        for note in &chart.invisible_notes {
            lanes[note.lane.index()].sounds.push(LaneSound {
                time_ns: note.time_ns,
                keysound: note.keysound,
            });
        }
        for lane in &mut lanes {
            lane.sounds.sort_by_key(|sound| sound.time_ns);
        }
        Self {
            note_times_ns: chart.notes.iter().map(|note| note.time_ns).collect(),
            note_keysounds: chart.notes.iter().map(|note| note.keysound).collect(),
            long_ends,
            judged: vec![false; chart.notes.len()],
            lanes,
        }
    }

    /// `lane`을 `time_ns`에 눌렀다. 판정 결과는 `emit`으로 보내고, 재생할 키음을 돌려준다.
    /// 그 전에 `advance(time_ns)`를 먼저 처리하므로 놓친 노트의 POOR가 먼저 나올 수 있다.
    pub fn press(
        &mut self,
        lane: Lane,
        time_ns: i64,
        emit: &mut impl FnMut(JudgeEvent),
    ) -> Option<KeysoundId> {
        self.advance(time_ns, emit);
        if self.lanes[lane.index()].hold.is_some() {
            // 같은 레인에 키가 여럿이면 CN을 누른 채 다른 키를 누를 수 있다. 이미 누르고 있는 레인이므로 무시한다.
            return None;
        }
        let Some(target) = self.find_target(lane, time_ns) else {
            return self.empty_press_keysound(lane, time_ns);
        };
        let note = target.note_index as usize;
        emit(JudgeEvent {
            note_index: target.note_index,
            part: NotePart::Head,
            judgment: target.judgment,
            offset_ns: target.offset_ns,
        });
        if target.judgment.is_hit() {
            self.judged[note] = true;
            let lane_state = &mut self.lanes[lane.index()];
            while let Some(&head) = lane_state.heads.get(lane_state.miss_cursor)
                && self.judged[head as usize]
            {
                lane_state.miss_cursor += 1;
            }
            // IIDX: CN 시작이 BAD면 끝 판정이 없다.
            // 근거: https://iidx.org/compendium/gauges_and_timing (Charge Notes)
            if let Some((end_time_ns, end_keysound)) = self.long_ends[note]
                && target.judgment != Judgment::Bad
            {
                self.lanes[lane.index()].hold = Some(Hold {
                    note_index: target.note_index,
                    end_time_ns,
                    end_keysound,
                });
            }
        }
        self.note_keysounds[note]
    }

    /// `lane`을 `time_ns`에 뗐다. CN을 누르고 있었으면 끝 판정을 `emit`으로 보내고 끝 키음을 돌려준다.
    pub fn release(
        &mut self,
        lane: Lane,
        time_ns: i64,
        emit: &mut impl FnMut(JudgeEvent),
    ) -> Option<KeysoundId> {
        self.advance(time_ns, emit);
        let hold = self.lanes[lane.index()].hold.take()?;
        let offset_ns = time_ns - hold.end_time_ns;
        let judgment = release_judgment(offset_ns);
        emit(JudgeEvent {
            note_index: hold.note_index,
            part: NotePart::Tail,
            judgment,
            offset_ns,
        });
        if judgment == Judgment::Poor {
            None
        } else {
            hold.end_keysound
        }
    }

    /// `time_ns`까지 늦은 BAD 경계를 넘긴 노트와, 끝을 넘겨서도 누르고 있는 CN을 POOR로 확정한다.
    pub fn advance(&mut self, time_ns: i64, emit: &mut impl FnMut(JudgeEvent)) {
        for lane in &mut self.lanes {
            while let Some(&note_index) = lane.heads.get(lane.miss_cursor) {
                let note = note_index as usize;
                let offset_ns = time_ns - self.note_times_ns[note];
                if offset_ns <= BAD_WINDOW_NS {
                    break;
                }
                lane.miss_cursor += 1;
                if self.judged[note] {
                    continue;
                }
                self.judged[note] = true;
                // 시작을 놓친 CN은 끝 판정이 없다(press의 CN 근거와 같다).
                emit(JudgeEvent {
                    note_index,
                    part: NotePart::Head,
                    judgment: Judgment::Poor,
                    offset_ns,
                });
            }
            // CN 끝을 넘겨 계속 누르는 경우는 IIDX 자료가 없어 beatoraja를 따른다: 늦은 BAD 경계를 넘기면 POOR.
            // 근거: beatoraja JudgeManager.update의 롱노트 끝 처리
            // https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/play/JudgeManager.java
            if let Some(hold) = lane.hold
                && time_ns - hold.end_time_ns > BAD_WINDOW_NS
            {
                lane.hold = None;
                emit(JudgeEvent {
                    note_index: hold.note_index,
                    part: NotePart::Tail,
                    judgment: Judgment::Poor,
                    offset_ns: time_ns - hold.end_time_ns,
                });
            }
        }
    }

    /// 다음에 `advance`가 POOR를 낼 수 있는 가장 이른 시각. 남은 노트가 없으면 `None`.
    pub fn next_deadline_ns(&self) -> Option<i64> {
        self.lanes
            .iter()
            .flat_map(|lane| {
                let head = lane
                    .heads
                    .get(lane.miss_cursor)
                    .map(|&note| self.note_times_ns[note as usize]);
                let hold = lane.hold.map(|hold| hold.end_time_ns);
                head.into_iter().chain(hold)
            })
            .min()
            .map(|time_ns| time_ns + BAD_WINDOW_NS + 1)
    }

    /// 모든 노트의 판정이 끝났으면 `true`.
    pub fn is_complete(&self) -> bool {
        self.lanes
            .iter()
            .all(|lane| lane.miss_cursor == lane.heads.len() && lane.hold.is_none())
    }

    /// 누른 시각 근처 노트 중 판정 대상을 고른다. 공POOR 범위와 고르는 규칙은 IIDX 자료가 없어 beatoraja를 따른다.
    /// 앞 노트를 기본으로 고르고, 앞 노트를 GOOD 이상으로 칠 수 없을 때만 GOOD 창 안의 뒤 노트로 넘어간다(Combo 알고리즘).
    /// 근거: beatoraja JudgeManager.processKeyEvent,
    /// https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/play/JudgeAlgorithm.java#L17
    /// (기본값은 PlayConfig.judgetype = Combo)
    fn find_target(&self, lane: Lane, time_ns: i64) -> Option<Candidate> {
        let heads = &self.lanes[lane.index()].heads;
        let earliest_time_ns = time_ns - BAD_WINDOW_NS.max(EMPTY_POOR_LATE_NS);
        let first =
            heads.partition_point(|&note| self.note_times_ns[note as usize] < earliest_time_ns);
        let mut best: Option<Candidate> = None;
        for &note_index in &heads[first..] {
            let note = note_index as usize;
            let offset_ns = time_ns - self.note_times_ns[note];
            if offset_ns < -EMPTY_POOR_EARLY_NS {
                break;
            }
            let Some(judgment) = press_judgment(offset_ns, self.judged[note]) else {
                continue;
            };
            let candidate = Candidate {
                note_index,
                judgment,
                offset_ns,
            };
            best = Some(match best {
                None => candidate,
                Some(current) if replaces(current, candidate) => candidate,
                Some(current) => current,
            });
        }
        best
    }

    /// 판정 대상이 없을 때는 누른 시각 이전의 마지막 노트(보이지 않는 노트 포함) 키음을 낸다.
    /// 아직 지나간 노트가 없으면 레인의 첫 노트 키음이다.
    /// 근거: beatoraja JudgeManager.processKeyEvent의 대상 없음 분기
    /// https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/play/JudgeManager.java
    fn empty_press_keysound(&self, lane: Lane, time_ns: i64) -> Option<KeysoundId> {
        let sounds = &self.lanes[lane.index()].sounds;
        let passed = sounds.partition_point(|sound| sound.time_ns <= time_ns);
        let sound = if passed == 0 {
            sounds.first()
        } else {
            sounds.get(passed - 1)
        };
        sound.and_then(|sound| sound.keysound)
    }
}

fn index_u32(index: usize) -> u32 {
    u32::try_from(index).expect("note count fits in u32")
}

fn press_judgment(offset_ns: i64, already_judged: bool) -> Option<Judgment> {
    let distance_ns = offset_ns.abs();
    if !already_judged && distance_ns <= BAD_WINDOW_NS {
        return Some(if distance_ns <= PGREAT_WINDOW_NS {
            Judgment::PGreat
        } else if distance_ns <= GREAT_WINDOW_NS {
            Judgment::Great
        } else if distance_ns <= GOOD_WINDOW_NS {
            Judgment::Good
        } else {
            Judgment::Bad
        });
    }
    (-EMPTY_POOR_EARLY_NS..=EMPTY_POOR_LATE_NS)
        .contains(&offset_ns)
        .then_some(Judgment::EmptyPoor)
}

/// `current`보다 시각이 늦은 `candidate`로 대상을 바꿀지 정한다.
fn replaces(current: Candidate, candidate: Candidate) -> bool {
    if current.judgment.is_hit() {
        // 공POOR 후보는 이미 판정했거나 BAD 창 밖이므로 hit인 앞 노트를 대신하지 않는다.
        return candidate.judgment.is_hit()
            && current.offset_ns > GOOD_WINDOW_NS
            && candidate.offset_ns >= -GOOD_WINDOW_NS;
    }
    candidate.judgment.is_hit() || candidate.offset_ns.abs() < current.offset_ns.abs()
}

/// IIDX CN 끝 판정은 PGREAT만 있다. GREAT·GOOD 범위는 PGREAT로 올린다.
/// 근거: https://iidx.org/compendium/gauges_and_timing (Charge Notes)
/// BAD 창보다 일찍 떼면 POOR다(창 밖 처리는 IIDX 자료가 없어 일반 노트 놓침과 같게 둔다).
fn release_judgment(offset_ns: i64) -> Judgment {
    let distance_ns = offset_ns.abs();
    if distance_ns <= GOOD_WINDOW_NS {
        Judgment::PGreat
    } else if distance_ns <= BAD_WINDOW_NS {
        Judgment::Bad
    } else {
        Judgment::Poor
    }
}
