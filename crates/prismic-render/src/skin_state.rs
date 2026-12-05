use prismic_skin::{JUDGMENT_KIND_COUNT, LANE_COUNT, ops};

// LR2 타이머 번호. beatoraja `SkinProperty`의 TIMER_* 상수와 같다.
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
const TIMER_READY: usize = 40;
const TIMER_PLAY: usize = 41;
const TIMER_JUDGE_1P: usize = 46;
const TIMER_BOMB_1P_SCRATCH: usize = 50;
const TIMER_HOLD_1P_SCRATCH: usize = 70;
const TIMER_KEY_ON_1P_SCRATCH: usize = 100;
const TIMER_KEY_OFF_1P_SCRATCH: usize = 120;
const TIMER_END_OF_NOTE_1P: usize = 143;
/// 위 번호를 모두 담는 크기. 이보다 큰 번호(콤보 타이머 446 등)는 켜지지 않는 타이머로 본다.
const TIMER_SLOT_COUNT: usize = TIMER_END_OF_NOTE_1P + 1;

/// 봄(50~57)을 켜는 가장 낮은 판정. beatoraja `PlaySkin.judgetimer` 기본값 1(GREAT 이상)과 같다.
/// IIDX 봄 조건 자료를 찾지 못해 beatoraja를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/AbstractJudgeManager.java (updateMicro)
const BOMB_WORST_KIND: usize = 1;
/// 판정 종류 인덱스(`JUDGMENT_KIND_COUNT` 순서).
const GOOD_KIND: usize = 2;
const BAD_KIND: usize = 3;
const POOR_KIND: usize = 4;

const NANOS_PER_MILLI: i64 = 1_000_000;

// 숫자 값 번호. beatoraja `SkinProperty`의 NUMBER_* 상수와 같다.
const NUMBER_GROOVEGAUGE: i32 = 107;
const NUMBER_GROOVEGAUGE_AFTERDOT: i32 = 407;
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
}

impl SkinState {
    /// `ready_ns`는 씬이 시작하는(READY 타이머가 켜지는) 차트 시각으로 0 이하여야 한다. 차트 시각 0에 PLAY 타이머가 켜진다.
    /// `last_note_end_ns`가 지나면 마지막 노트 타이머(143)가 켜진다.
    pub fn new(
        ready_ns: i64,
        last_note_end_ns: i64,
        gauge_percent: f64,
        gauge_scale: GaugeScale,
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
        }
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

    /// 판정 하나를 반영한다. 판정 타이머(46)는 판정마다 다시 시작한다.
    pub fn on_judge(&mut self, lane: usize, judge: RecentJudge, time_ns: i64) {
        if judge.kind >= JUDGMENT_KIND_COUNT {
            return;
        }
        self.judgment_counts[judge.kind] += 1;
        self.recent_judge = Some(judge);
        self.timers_ns[TIMER_JUDGE_1P] = Some(time_ns);
        if judge.kind <= BOMB_WORST_KIND && lane < LANE_COUNT {
            self.timers_ns[TIMER_BOMB_1P_SCRATCH + lane] = Some(time_ns);
        }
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

    /// 매 프레임 그리기 전에 부른다. 시각에 따라 켜지는 타이머를 갱신한다.
    pub fn update(&mut self, now_ns: i64) {
        if now_ns >= self.last_note_end_ns && self.timers_ns[TIMER_END_OF_NOTE_1P].is_none() {
            self.timers_ns[TIMER_END_OF_NOTE_1P] = Some(self.last_note_end_ns);
        }
    }

    pub(crate) fn recent_judge(&self) -> Option<RecentJudge> {
        self.recent_judge
    }

    pub(crate) fn gauge(&self) -> (f64, GaugeScale) {
        (self.gauge_percent, self.gauge_scale)
    }

    /// 플레이 스킨 숫자 값. 게이지(107, 407)만 있고 나머지는 `None`이다.
    pub(crate) fn number(&self, id: i32) -> Option<i32> {
        match id {
            NUMBER_GROOVEGAUGE => Some(self.gauge_percent as i32),
            NUMBER_GROOVEGAUGE_AFTERDOT => Some(gauge_after_dot(self.gauge_percent)),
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
        let started_ns = usize::try_from(timer)
            .ok()
            .and_then(|index| self.timers_ns.get(index).copied().flatten())?;
        Some((now_ns - started_ns).div_euclid(NANOS_PER_MILLI))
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
}

impl SkinClock for SkinState {
    fn timer_ms(&self, timer: i32, now_ns: i64) -> Option<i64> {
        self.play_timer_ms(timer, now_ns)
    }

    fn op(&self, op: i32) -> bool {
        self.play_op(op)
    }
}
