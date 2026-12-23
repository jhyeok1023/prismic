use prismic_skin::{
    JUDGMENT_KIND_COUNT, LANE_COUNT, LaneSprites, OFFSET_HIDDEN_COVER, OFFSET_LANECOVER,
    OFFSET_LIFT, OFFSET_SCRATCHANGLE_1P, OffsetTable, PlaySkin, ops,
};

use crate::native::RunningTimer;
use crate::scroll::LaneCover;
use crate::skin_draw::DstOffset;

// LR2 타이머 번호. beatoraja `SkinProperty`의 TIMER_* 상수와 같다.
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
const TIMER_FADEOUT: usize = 2;
const TIMER_FAILED: usize = 3;
const TIMER_READY: usize = 40;
const TIMER_PLAY: usize = 41;
const TIMER_JUDGE_1P: usize = 46;
const TIMER_FULLCOMBO_1P: usize = 48;
const TIMER_BOMB_1P_SCRATCH: usize = 50;
const TIMER_HOLD_1P_SCRATCH: usize = 70;
const TIMER_KEY_ON_1P_SCRATCH: usize = 100;
const TIMER_KEY_OFF_1P_SCRATCH: usize = 120;
/// 마디선마다 다시 시작하고 1 beat에 1000ms씩 흐른다(beatoraja `RhythmTimerProcessor`). 시각이 아니라 beat로 재므로
/// `timers_ns`에 두지 않는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/RhythmTimerProcessor.java
const TIMER_RHYTHM: i32 = 140;
const RHYTHM_MS_PER_BEAT: f64 = 1000.0;
const TIMER_END_OF_NOTE_1P: usize = 143;
const TIMER_COMBO_1P: usize = 446;
/// 위 번호를 모두 담는 크기. 이보다 큰 번호는 켜지지 않는 타이머로 본다.
const TIMER_SLOT_COUNT: usize = TIMER_COMBO_1P + 1;

/// 봄(50~57)을 켜는 가장 낮은 판정의 기본값. 스킨이 `#JUDGETIMER`로 바꿀 수 있다.
/// beatoraja `PlaySkin.judgetimer` 기본값 1(GREAT 이상)과 같다. IIDX 봄 조건 자료를 찾지 못해 beatoraja를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/AbstractJudgeManager.java (updateMicro)
const DEFAULT_BOMB_WORST_KIND: usize = 1;
/// 타이밍 그래프가 기억하는 최근 판정 수(beatoraja `JudgeManager.recentJudges` 길이).
pub(crate) const RECENT_OFFSET_COUNT: usize = 100;
/// 판정 종류 인덱스(`JUDGMENT_KIND_COUNT` 순서).
const GOOD_KIND: usize = 2;
const BAD_KIND: usize = 3;
const POOR_KIND: usize = 4;
/// 콤보가 이어지는 가장 낮은 판정(GOOD).
const COMBO_WORST_KIND: usize = GOOD_KIND;

const NANOS_PER_MILLI: i64 = 1_000_000;

/// 턴테이블 회전 속도(도/ms, 음수가 1P 기본 방향). beatoraja는 매 갱신 `scratch`(0~2159, 각도 = `scratch / 6`)에서
/// 지난 ms를 빼고, `scratchKeyAssign[0][0]`(기본 LShift)을 누르면 2배를 더 빼고 `[0][1]`(기본 LCtrl)이면 2배를 더한다.
/// 첫째 스크래치 키는 같은 방향으로 3배, 둘째는 반대 방향으로 1배다(가만히 둔 속도에 2배를 더한다). 둘 다 누르면
/// 첫째가 이긴다. IIDX 회전 속도 자료가 없어 beatoraja를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/KeyInputProccessor.java (input)
const SCRATCH_IDLE_DEG_PER_MS: f64 = -1.0 / 6.0;
const SCRATCH_FIRST_KEY_DEG_PER_MS: f64 = -3.0 / 6.0;
const SCRATCH_SECOND_KEY_DEG_PER_MS: f64 = 1.0 / 6.0;
const FULL_TURN_DEG: f64 = 360.0;

// 숫자 값 번호. beatoraja `SkinProperty`의 NUMBER_* 상수와 같다.
const NUMBER_GROOVEGAUGE: i32 = 107;
const NUMBER_GROOVEGAUGE_AFTERDOT: i32 = 407;
const VALUE_JUDGE_1P_DURATION: i32 = 525;
/// DJ LEVEL 단계 수. 0 = AAA … 7 = F.
const DJ_LEVEL_COUNT: i32 = 8;
/// 게이지 구간 op 하나가 맡는 폭(최댓값에 대한 비율).
const GAUGE_RANGE_STEP: f64 = 0.1;
const GAUGE_TENTHS_PER_PERCENT: f64 = 10.0;

/// 게이지(%)의 소수 첫째 자리. 0보다 크고 0.1 미만이면 1이다(0.0%로 보이지 않게).
/// beatoraja `IntegerPropertyFactory`의 `createGrooveGaugeAfterDotProperty`를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/IntegerPropertyFactory.java
pub fn gauge_after_dot(gauge_percent: f64) -> i32 {
    let tenths = gauge_percent * GAUGE_TENTHS_PER_PERCENT;
    let tenths = if tenths > 0.0 && tenths < 1.0 {
        1.0
    } else {
        tenths
    };
    (tenths as i32) % 10
}

/// 마지막 판정. `kind`는 `JUDGMENT_KIND_COUNT` 순서(0 = PGREAT … 5 = 空POOR)다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentJudge {
    pub kind: usize,
    /// 이 판정을 반영한 뒤의 콤보.
    pub combo: u32,
    /// 입력 시각 − 노트 시각(ns). 음수면 FAST다.
    pub offset_ns: i64,
}

/// 게이지를 칸으로 나눌 때 쓰는 기준값(%).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeScale {
    /// 이 값 이상인 칸을 클리어 색으로 그린다.
    pub clear_percent: f64,
    /// 게이지가 꽉 찬 값. 양수여야 한다.
    pub max_percent: f64,
}

/// 최근 판정 어긋남(ms, FAST가 양수) `RECENT_OFFSET_COUNT`개의 고리 버퍼.
#[derive(Debug, Clone)]
pub struct RecentOffsets {
    values_ms: [i64; RECENT_OFFSET_COUNT],
    next: usize,
    count: usize,
}

impl Default for RecentOffsets {
    fn default() -> Self {
        Self {
            values_ms: [0; RECENT_OFFSET_COUNT],
            next: 0,
            count: 0,
        }
    }
}

impl RecentOffsets {
    pub fn push(&mut self, offset_ms: i64) {
        self.values_ms[self.next] = offset_ms;
        self.next = (self.next + 1) % RECENT_OFFSET_COUNT;
        self.count = (self.count + 1).min(RECENT_OFFSET_COUNT);
    }

    /// 오래된 것부터 `(나이 순번, 값)`으로 돌려준다. 순번 0이 가장 오래된 칸이고
    /// `RECENT_OFFSET_COUNT - 1`이 가장 최근이다. 아직 채우지 않은 칸은 건너뛴다.
    pub(crate) fn iter_ms(&self) -> impl Iterator<Item = (usize, i64)> + '_ {
        (0..RECENT_OFFSET_COUNT).filter_map(move |age| {
            let index = (self.next + age) % RECENT_OFFSET_COUNT;
            let filled = age >= RECENT_OFFSET_COUNT - self.count;
            filled.then(|| (age, self.values_ms[index]))
        })
    }
}

/// 스킨이 읽는 플레이 상태(LR2 타이머와 플레이 중 op). 시각은 모두 디스플레이 시각과 같은 축의 차트 시각(ns)이다.
/// 메인 스레드에서 판정 결과와 키 입력을 받아 갱신한다. 할당하지 않는다.
#[derive(Debug, Clone)]
pub struct SkinState {
    timers_ns: [Option<i64>; TIMER_SLOT_COUNT],
    scene_start_ns: i64,
    last_note_end_ns: i64,
    recent_judge: Option<RecentJudge>,
    judgment_counts: [u32; JUDGMENT_KIND_COUNT],
    gauge_percent: f64,
    gauge_scale: GaugeScale,
    /// START를 누르고 있다(레인 커버 조작 중).
    start_held: bool,
    sudden_plus: bool,
    lift_on: bool,
    /// 지금까지 판정한 노트 기준 DJ LEVEL(0 = AAA … 7 = F).
    now_dj_level: i32,
    /// 마디선 위치(beat, 오름차순).
    bar_line_beats: Vec<f64>,
    next_bar_line: usize,
    rhythm_elapsed_ms: Option<f64>,
    bomb_worst_kind: usize,
    /// `#CUSTOMOFFSET` 사용자 값.
    offsets: OffsetTable,
    /// 스킨 레인 전체 길이(첫 `#DST_NOTE` 바닥). LIFT·레인 커버 오프셋을 px로 바꿀 때 쓴다.
    lane_length_px: f32,
    lift_px: f32,
    lane_cover_px: f32,
    /// 최근 PGREAT~BAD 판정의 어긋남.
    recent_offsets: RecentOffsets,
    scratch_angle_deg: f64,
    /// 스크래치 첫째·둘째 키를 누르고 있는지. 턴테이블 회전 방향을 정한다.
    scratch_keys_held: [bool; 2],
    /// 직전 `update`의 `now_ns`. 턴테이블 각도를 그 사이 시간만큼 돌린다.
    last_update_ns: Option<i64>,
}

impl SkinState {
    /// `ready_ns`는 씬이 시작하는(READY 타이머가 켜지는) 차트 시각으로 0 이하여야 한다. 차트 시각 0에 PLAY 타이머가 켜진다.
    /// `last_note_end_ns`가 지나면 마지막 노트 타이머(143)가 켜진다.
    /// `bar_line_beats`는 마디선 위치(beat, 오름차순)이고 리듬 타이머(140)가 쓴다.
    pub fn new(
        ready_ns: i64,
        last_note_end_ns: i64,
        gauge_percent: f64,
        gauge_scale: GaugeScale,
        bar_line_beats: Vec<f64>,
    ) -> Self {
        let mut timers_ns = [None; TIMER_SLOT_COUNT];
        timers_ns[TIMER_READY] = Some(ready_ns);
        timers_ns[TIMER_PLAY] = Some(0);
        Self {
            timers_ns,
            scene_start_ns: ready_ns,
            last_note_end_ns,
            recent_judge: None,
            judgment_counts: [0; JUDGMENT_KIND_COUNT],
            gauge_percent,
            gauge_scale,
            start_held: false,
            sudden_plus: false,
            lift_on: false,
            now_dj_level: 0,
            bar_line_beats,
            next_bar_line: 0,
            rhythm_elapsed_ms: None,
            bomb_worst_kind: DEFAULT_BOMB_WORST_KIND,
            offsets: OffsetTable::default(),
            lane_length_px: 0.0,
            lift_px: 0.0,
            lane_cover_px: 0.0,
            recent_offsets: RecentOffsets::default(),
            scratch_angle_deg: 0.0,
            scratch_keys_held: [false; 2],
            last_update_ns: None,
        }
    }

    /// 스킨이 정하는 규칙(`#JUDGETIMER`, `#CUSTOMOFFSET` 값, 레인 길이)을 받는다. 곡 시작 전에 한 번 부른다.
    pub fn set_skin(&mut self, skin: &PlaySkin) {
        self.bomb_worst_kind = usize::try_from(skin.judge_timer).unwrap_or(0);
        self.offsets = skin.offsets.clone();
        self.lane_length_px = skin
            .lanes
            .iter()
            .find_map(LaneSprites::lane_length_px)
            .map_or(0.0, |length_px| length_px as f32);
    }

    /// 자체 형식 스킨의 레인 길이(`CompiledSkin::lane_length_px`)를 받는다. LIFT·SUD+ 오프셋이 이 길이에 비례한다.
    /// `set_lane_cover`보다 먼저 부른다.
    pub fn set_lane_length_px(&mut self, length_px: f32) {
        self.lane_length_px = length_px;
    }

    /// 키를 누르면 키빔 ON 타이머를 켜고 OFF 타이머를 끈다. 떼면 반대다.
    /// 이미 누른 키를 다시 눌러도 ON 타이머는 다시 시작하지 않는다(beatoraja `KeyInputProccessor`와 같음).
    /// `lane`은 0 = 스크래치, 1~7 = 건반이다.
    pub fn on_key(&mut self, lane: usize, pressed: bool, time_ns: i64) {
        if lane >= LANE_COUNT {
            return;
        }
        let on = TIMER_KEY_ON_1P_SCRATCH + lane;
        let off = TIMER_KEY_OFF_1P_SCRATCH + lane;
        if pressed {
            if self.timers_ns[on].is_none() {
                self.timers_ns[on] = Some(time_ns);
                self.timers_ns[off] = None;
            }
        } else if self.timers_ns[on].is_some() {
            self.timers_ns[off] = Some(time_ns);
            self.timers_ns[on] = None;
        }
    }

    /// 스크래치 첫째·둘째 키의 눌림 상태를 반영한다. 턴테이블이 돌 방향과 속도가 바뀐다.
    pub fn set_scratch_keys(&mut self, held: [bool; 2]) {
        self.scratch_keys_held = held;
    }

    /// 판정 하나를 반영한다. 판정 타이머(46)는 판정마다 다시 시작한다.
    pub fn on_judge(&mut self, lane: usize, judge: RecentJudge, time_ns: i64) {
        if judge.kind >= JUDGMENT_KIND_COUNT {
            return;
        }
        self.judgment_counts[judge.kind] += 1;
        self.recent_judge = Some(judge);
        self.timers_ns[TIMER_JUDGE_1P] = Some(time_ns);
        if judge.kind <= COMBO_WORST_KIND {
            self.timers_ns[TIMER_COMBO_1P] = Some(time_ns);
        }
        if judge.kind <= self.bomb_worst_kind && lane < LANE_COUNT {
            self.timers_ns[TIMER_BOMB_1P_SCRATCH + lane] = Some(time_ns);
        }
        // beatoraja `AbstractJudgeManager.updateMicro`처럼 POOR 이하는 타이밍 그래프에 넣지 않는다.
        if judge.kind < POOR_KIND {
            self.recent_offsets.push(-judge.offset_ns / NANOS_PER_MILLI);
        }
    }

    pub(crate) fn recent_offsets(&self) -> &RecentOffsets {
        &self.recent_offsets
    }

    /// CN을 누르고 있는 동안 켜진다. 켜진 채로 다시 켜도 시작 시각은 그대로다.
    pub fn on_hold(&mut self, lane: usize, holding: bool, time_ns: i64) {
        if lane >= LANE_COUNT {
            return;
        }
        let timer = &mut self.timers_ns[TIMER_HOLD_1P_SCRATCH + lane];
        match (holding, *timer) {
            (true, None) => *timer = Some(time_ns),
            (false, Some(_)) => *timer = None,
            _ => {}
        }
    }

    pub fn set_gauge_percent(&mut self, gauge_percent: f64) {
        self.gauge_percent = gauge_percent;
    }

    /// 지금까지 판정한 노트 기준 DJ LEVEL(0 = AAA … 7 = F). 범위 밖이면 자른다.
    pub fn set_now_dj_level(&mut self, level: i32) {
        self.now_dj_level = level.clamp(0, DJ_LEVEL_COUNT - 1);
    }

    /// 곡이 끝나 페이드아웃을 시작한다(타이머 2). 이미 켜져 있으면 그대로 둔다.
    pub fn start_fadeout(&mut self, time_ns: i64) {
        self.timers_ns[TIMER_FADEOUT].get_or_insert(time_ns);
    }

    /// 플레이를 중단해 FAILED 연출을 시작한다(타이머 3). 이미 켜져 있으면 그대로 둔다.
    pub fn start_failed(&mut self, time_ns: i64) {
        self.timers_ns[TIMER_FAILED].get_or_insert(time_ns);
    }

    /// 모든 노트를 콤보를 끊지 않고 판정했다(타이머 48). `time_ns`는 마지막 판정 시각이다.
    pub fn on_full_combo(&mut self, time_ns: i64) {
        self.timers_ns[TIMER_FULLCOMBO_1P].get_or_insert(time_ns);
    }

    /// 매 프레임 그리기 전에 부른다. 시각에 따라 켜지는 타이머를 갱신한다.
    /// `current_beat`는 `now_ns`의 스크롤 위치다.
    pub fn update(&mut self, now_ns: i64, current_beat: f64) {
        self.turn_scratch(now_ns);
        if now_ns >= self.last_note_end_ns && self.timers_ns[TIMER_END_OF_NOTE_1P].is_none() {
            self.timers_ns[TIMER_END_OF_NOTE_1P] = Some(self.last_note_end_ns);
        }
        while self
            .bar_line_beats
            .get(self.next_bar_line)
            .is_some_and(|&beat| beat <= current_beat)
        {
            self.next_bar_line += 1;
        }
        // PLAY 타이머가 켜질 때 함께 켜진다(beatoraja `BMSPlayer`의 READY → PLAY).
        self.rhythm_elapsed_ms = (now_ns >= 0).then(|| {
            let section_beat = self
                .next_bar_line
                .checked_sub(1)
                .and_then(|index| self.bar_line_beats.get(index))
                .copied()
                .unwrap_or(0.0);
            (current_beat - section_beat).max(0.0) * RHYTHM_MS_PER_BEAT
        });
    }

    fn turn_scratch(&mut self, now_ns: i64) {
        if let Some(last_ns) = self.last_update_ns {
            let elapsed_ms = (now_ns - last_ns).max(0) as f64 / NANOS_PER_MILLI as f64;
            let deg_per_ms = match self.scratch_keys_held {
                [true, _] => SCRATCH_FIRST_KEY_DEG_PER_MS,
                [false, true] => SCRATCH_SECOND_KEY_DEG_PER_MS,
                [false, false] => SCRATCH_IDLE_DEG_PER_MS,
            };
            self.scratch_angle_deg =
                (self.scratch_angle_deg + deg_per_ms * elapsed_ms).rem_euclid(FULL_TURN_DEG);
        }
        self.last_update_ns = Some(now_ns);
    }

    pub(crate) fn recent_judge(&self) -> Option<RecentJudge> {
        self.recent_judge
    }

    /// 레인 커버 op(270~272)의 상태. `start_held`는 START를 누르고 있는지다.
    /// LIFT·레인 커버 오프셋(3·4)도 여기서 정한다.
    pub fn set_lane_cover(&mut self, start_held: bool, cover: LaneCover) {
        self.start_held = start_held;
        self.sudden_plus = cover.sudden_plus;
        self.lift_on = cover.lift_white > 0;
        self.lift_px = self.lane_length_px * cover.lift_fraction() as f32;
        self.lane_cover_px = self.lane_length_px * cover.sudden_fraction() as f32;
    }

    /// beatoraja `LaneRenderer`가 매 프레임 정하는 LIFT(판정선을 올린 높이)와 LANECOVER(덮개가 내려온 길이)는
    /// 런타임 값이고, 나머지 번호는 스킨 사용자 값이다. HIDDEN+는 구현하지 않아 HIDDEN 덮개 오프셋은 0이다.
    /// 턴테이블 회전각은 beatoraja `KeyInputProccessor`처럼 r만 덮어쓰고 나머지 축은 사용자 값을 둔다.
    /// beatoraja는 각도를 정수 도로 자르지만 부드럽게 돌도록 자르지 않는다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/LaneRenderer.java
    fn play_offset(&self, id: i32) -> DstOffset {
        match id {
            OFFSET_SCRATCHANGLE_1P => DstOffset {
                angle_deg: self.scratch_angle_deg as f32,
                ..DstOffset::from_skin(self.offsets.get(id))
            },
            OFFSET_LIFT => DstOffset {
                up_px: self.lift_px,
                ..DstOffset::default()
            },
            OFFSET_LANECOVER => DstOffset {
                up_px: -self.lane_cover_px,
                ..DstOffset::default()
            },
            OFFSET_HIDDEN_COVER => DstOffset::default(),
            _ => DstOffset::from_skin(self.offsets.get(id)),
        }
    }

    pub(crate) fn gauge(&self) -> (f64, GaugeScale) {
        (self.gauge_percent, self.gauge_scale)
    }

    /// 판정·게이지에서 나오는 숫자 값(게이지 107·407, 판정 타이밍 525). 나머지는 `None`이다.
    pub(crate) fn number(&self, id: i32) -> Option<i32> {
        match id {
            NUMBER_GROOVEGAUGE => Some(self.gauge_percent as i32),
            NUMBER_GROOVEGAUGE_AFTERDOT => Some(gauge_after_dot(self.gauge_percent)),
            // beatoraja는 FAST를 양수로 그린다(`BooleanPropertyFactory.createNowJudge`의 `> 0`이 FAST).
            VALUE_JUDGE_1P_DURATION => self
                .recent_judge
                .map(|judge| i32::try_from(-judge.offset_ns / NANOS_PER_MILLI).unwrap_or(0)),
            _ => None,
        }
    }

    /// 씬 시작부터 지난 시간(ms).
    pub(crate) fn scene_ms(&self, now_ns: i64) -> i64 {
        (now_ns - self.scene_start_ns).div_euclid(NANOS_PER_MILLI)
    }

    /// 타이머 `timer`가 켜진 뒤 지난 시간(ms). 0 이하 번호는 씬 시작 기준이다. 꺼진 타이머는 `None`.
    fn play_timer_ms(&self, timer: i32, now_ns: i64) -> Option<i64> {
        if timer <= 0 {
            return Some(self.scene_ms(now_ns));
        }
        if timer == TIMER_RHYTHM {
            return self.rhythm_elapsed_ms.map(|elapsed_ms| elapsed_ms as i64);
        }
        Some((now_ns - self.timer_start_ns(timer)?).div_euclid(NANOS_PER_MILLI))
    }

    fn timer_start_ns(&self, timer: i32) -> Option<i64> {
        usize::try_from(timer)
            .ok()
            .and_then(|index| self.timers_ns.get(index).copied().flatten())
    }

    /// `play_timer_ms`와 같은 타이머를 ms로 자르지 않고 준다(자체 형식 렌더러용).
    pub(crate) fn running_timer(&self, timer: i32, now_ns: i64) -> Option<RunningTimer> {
        if timer <= 0 {
            return Some(RunningTimer::since(self.scene_start_ns, now_ns));
        }
        if timer == TIMER_RHYTHM {
            // 시각이 아니라 beat로 재고 마디마다 0으로 돌아간다.
            return self.rhythm_elapsed_ms.map(|elapsed_ms| RunningTimer {
                elapsed_ms: elapsed_ms as f32,
                run_id: self.next_bar_line as i64,
            });
        }
        self.timer_start_ns(timer)
            .map(|start_ns| RunningTimer::since(start_ns, now_ns))
    }

    /// 플레이 중 op(`prismic_skin::ops`). 음수는 부정이다. 모르는 op는 거짓이다.
    fn play_op(&self, op: i32) -> bool {
        let id = op.saturating_abs();
        let recent = self.recent_judge;
        let not_pgreat_with = |sign: i64| {
            recent.is_some_and(|judge| judge.kind > 0 && judge.offset_ns.signum() == sign)
        };
        let on = match id {
            ops::NOW_JUDGE_1P_PGREAT..=ops::NOW_JUDGE_1P_EMPTY_POOR => {
                recent.is_some_and(|judge| judge.kind == (id - ops::NOW_JUDGE_1P_PGREAT) as usize)
            }
            ops::NOW_JUDGE_1P_FAST => not_pgreat_with(-1),
            ops::NOW_JUDGE_1P_SLOW => not_pgreat_with(1),
            ops::GOOD_EXISTS => self.judgment_counts[GOOD_KIND] > 0,
            ops::BAD_EXISTS => self.judgment_counts[BAD_KIND] > 0,
            ops::POOR_EXISTS => self.judgment_counts[POOR_KIND] > 0,
            ops::GAUGE_1P_100 => self.gauge_percent >= self.gauge_scale.max_percent,
            ops::LANECOVER_CHANGING => self.start_held,
            ops::LANECOVER_ON => self.sudden_plus,
            ops::LIFT_ON => self.lift_on,
            ops::NOW_RANK_1P_AAA..=ops::NOW_RANK_1P_F => {
                id - ops::NOW_RANK_1P_AAA == self.now_dj_level
            }
            // beatoraja `GaugeDrawCondition`: 최댓값의 [k/10, (k+1)/10) 구간.
            ops::GAUGE_1P_RANGE_FIRST..=ops::GAUGE_1P_RANGE_LAST => {
                let step = f64::from(id - ops::GAUGE_1P_RANGE_FIRST);
                let max = self.gauge_scale.max_percent;
                self.gauge_percent >= step * GAUGE_RANGE_STEP * max
                    && self.gauge_percent < (step + 1.0) * GAUGE_RANGE_STEP * max
            }
            _ => false,
        };
        if op > 0 { on } else { !on }
    }
}

/// 스킨 오브젝트가 그릴지와 어디에 그릴지를 정할 때 묻는 화면 상태. 화면(플레이, 곡 선택)마다 구현한다.
pub(crate) trait SkinClock {
    /// 타이머 `timer`가 켜진 뒤 지난 시간(ms). 0 이하 번호는 씬 시작 기준이다. 꺼진 타이머는 `None`.
    fn timer_ms(&self, timer: i32, now_ns: i64) -> Option<i64>;
    /// 그리는 중에 값이 바뀌는 op. 음수는 부정이다. 모르는 op는 거짓이다.
    fn op(&self, op: i32) -> bool;
    /// 오프셋 번호 `id`의 값. 모르는 번호는 0이다.
    fn offset(&self, _id: i32) -> DstOffset {
        DstOffset::default()
    }
}

impl SkinClock for SkinState {
    fn timer_ms(&self, timer: i32, now_ns: i64) -> Option<i64> {
        self.play_timer_ms(timer, now_ns)
    }

    fn op(&self, op: i32) -> bool {
        self.play_op(op)
    }

    fn offset(&self, id: i32) -> DstOffset {
        self.play_offset(id)
    }
}
