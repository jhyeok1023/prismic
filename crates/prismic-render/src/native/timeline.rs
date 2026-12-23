//! 프레임 사이 상태: 타이머 스냅샷, 사용자 타이머, 물리와 전환(spring·follow·tween). 배열 크기는 스킨을 읽을 때 정하고 이후 늘지 않는다.

use prismic_pskin::expr::{self, Slot, Values};
use prismic_pskin::model::{CompiledSkin, CustomTrigger, Impulse, PhysicsKind};
use prismic_pskin::names::{GAME_TIMER_COUNT, PropId, TimerId};
use prismic_pskin::spring;
use prismic_pskin::tween::TweenRun;

use super::{NS_PER_MS, NativeSource, RunningTimer};

const NS_PER_SEC: f64 = 1e9;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PhysicsState {
    pub(super) value: f32,
    pub(super) velocity: f32,
    tween: TweenRun,
    /// 목표를 처음 알게 되어 시작값을 정했는지.
    started: bool,
}

#[derive(Debug)]
pub(super) struct Timeline {
    /// 지금 프레임의 타이머. 꺼져 있으면 `None`. 게임 타이머 뒤에 사용자 타이머가 온다.
    pub(super) timers: Vec<Option<RunningTimer>>,
    prev_timers: Vec<Option<RunningTimer>>,
    custom_start_ns: Vec<Option<i64>>,
    custom_condition: Vec<bool>,
    custom_value: Vec<Slot>,
    pub(super) physics: Vec<PhysicsState>,
    last_now_ns: Option<i64>,
    /// 앞 프레임부터 지난 시간. 첫 프레임은 0이다.
    pub(super) dt_sec: f32,
}

/// 식이 읽는 값. 게임 값은 앱에서, 타이머는 이 프레임의 스냅샷에서 읽는다(사용자 타이머도 식에서 보이게).
pub(super) struct FrameValues<'a> {
    pub(super) source: &'a dyn NativeSource,
    pub(super) timers: &'a [Option<RunningTimer>],
}

impl Values for FrameValues<'_> {
    fn value(&self, id: PropId) -> Slot {
        self.source.value(id)
    }

    fn timer_on(&self, id: TimerId) -> bool {
        self.timers
            .get(usize::from(id.0))
            .is_some_and(Option::is_some)
    }
}

impl Timeline {
    pub(super) fn new(skin: &CompiledSkin) -> Self {
        let timer_count = skin.timer_count();
        let custom_count = skin.custom_timers.len();
        Self {
            timers: vec![None; timer_count],
            prev_timers: vec![None; timer_count],
            custom_start_ns: vec![None; custom_count],
            custom_condition: vec![false; custom_count],
            custom_value: vec![Slot::None; custom_count],
            physics: vec![PhysicsState::default(); usize::from(skin.physics_count)],
            last_now_ns: None,
            dt_sec: 0.0,
        }
    }

    pub(super) fn reset(&mut self) {
        self.timers.fill(None);
        self.prev_timers.fill(None);
        self.custom_start_ns.fill(None);
        self.custom_condition.fill(false);
        self.custom_value.fill(Slot::None);
        self.physics.fill(PhysicsState::default());
        self.last_now_ns = None;
        self.dt_sec = 0.0;
    }

    pub(super) fn now_ns(&self) -> i64 {
        self.last_now_ns.unwrap_or(0)
    }

    fn timer(&self, id: TimerId) -> Option<RunningTimer> {
        self.timers.get(usize::from(id.0)).copied().flatten()
    }

    pub(super) fn elapsed_ms(&self, id: TimerId) -> Option<f32> {
        self.timer(id).map(|timer| timer.elapsed_ms)
    }

    /// 켜지거나 다시 켜진 프레임이면 참. 이미 켜진 채 장면이 시작된 타이머는 사건으로 치지 않는다.
    fn fired(&self, id: TimerId, first_frame: bool) -> bool {
        let before = self.prev_timers.get(usize::from(id.0)).copied().flatten();
        !first_frame
            && self
                .timer(id)
                .is_some_and(|now| before.is_none_or(|before| before.run_id != now.run_id))
    }

    pub(super) fn advance(&mut self, skin: &CompiledSkin, now_ns: i64, source: &dyn NativeSource) {
        let first_frame = self.last_now_ns.is_none();
        let dt_sec = self.last_now_ns.map_or(0.0, |last| {
            ((now_ns - last).max(0) as f64 / NS_PER_SEC) as f32
        });
        self.last_now_ns = Some(now_ns);
        self.dt_sec = dt_sec;

        self.prev_timers.copy_from_slice(&self.timers);
        for (index, slot) in self
            .timers
            .iter_mut()
            .take(usize::from(GAME_TIMER_COUNT))
            .enumerate()
        {
            *slot = source
                .timer(TimerId(index as u16))
                .filter(|timer| timer.elapsed_ms >= 0.0);
        }
        self.advance_custom_timers(skin, now_ns, first_frame, source);
        self.advance_physics(skin, first_frame, dt_sec, source);
    }

    fn eval(
        &self,
        skin: &CompiledSkin,
        source: &dyn NativeSource,
        expr: prismic_pskin::model::ExprRef,
    ) -> Slot {
        let values = FrameValues {
            source,
            timers: &self.timers,
        };
        expr::eval(skin.expr(expr), &values)
    }

    fn advance_custom_timers(
        &mut self,
        skin: &CompiledSkin,
        now_ns: i64,
        first_frame: bool,
        source: &dyn NativeSource,
    ) {
        for (index, custom) in skin.custom_timers.iter().enumerate() {
            match custom.trigger {
                CustomTrigger::Rising {
                    condition,
                    off_when_false,
                } => {
                    let holds = self.eval(skin, source, condition).is_true();
                    if holds && !self.custom_condition[index] {
                        self.custom_start_ns[index] = Some(now_ns);
                    } else if !holds && off_when_false {
                        self.custom_start_ns[index] = None;
                    }
                    self.custom_condition[index] = holds;
                }
                CustomTrigger::Change { value } => {
                    let current = self.eval(skin, source, value);
                    if !first_frame && current != self.custom_value[index] {
                        self.custom_start_ns[index] = Some(now_ns);
                    }
                    self.custom_value[index] = current;
                }
                CustomTrigger::Event {
                    timer,
                    condition,
                    off_when_false,
                } => {
                    if self.fired(timer, first_frame) {
                        let holds = condition
                            .is_none_or(|condition| self.eval(skin, source, condition).is_true());
                        if holds {
                            let since_event_ms = self.elapsed_ms(timer).unwrap_or(0.0);
                            self.custom_start_ns[index] =
                                Some(now_ns - (f64::from(since_event_ms) * NS_PER_MS) as i64);
                        } else if off_when_false {
                            self.custom_start_ns[index] = None;
                        }
                    }
                }
            }
            if let Some(slot) = self.timers.get_mut(usize::from(custom.id.0)) {
                *slot = self.custom_start_ns[index]
                    .map(|start_ns| RunningTimer::since(start_ns, now_ns));
            }
        }
    }

    fn advance_physics(
        &mut self,
        skin: &CompiledSkin,
        first_frame: bool,
        dt_sec: f32,
        source: &dyn NativeSource,
    ) {
        for physics in &skin.physics {
            let Some(target) = self.eval(skin, source, physics.target).as_f32() else {
                continue;
            };
            let slot = usize::from(physics.slot);
            if !self.physics[slot].started {
                let value = physics.initial.unwrap_or(target);
                self.physics[slot] = PhysicsState {
                    value,
                    velocity: 0.0,
                    tween: TweenRun::new(value, target),
                    started: true,
                };
            }
            match physics.kind {
                PhysicsKind::Spring { spring, impulses } => {
                    for impulse in impulses.get(&skin.impulses) {
                        match *impulse {
                            Impulse::Kick { timer, velocity } if self.fired(timer, first_frame) => {
                                self.physics[slot].velocity += velocity;
                            }
                            Impulse::Snap { timer } if self.fired(timer, first_frame) => {
                                self.physics[slot].value = target;
                                self.physics[slot].velocity = 0.0;
                            }
                            Impulse::Kick { .. } | Impulse::Snap { .. } => {}
                        }
                    }
                    let state = &mut self.physics[slot];
                    spring.step(&mut state.value, &mut state.velocity, target, dt_sec);
                }
                PhysicsKind::Follow { half_life_sec } => {
                    spring::follow(&mut self.physics[slot].value, target, half_life_sec, dt_sec);
                }
                PhysicsKind::Tween(tween) => {
                    let state = &mut self.physics[slot];
                    tween.step(&mut state.tween, &mut state.value, target, dt_sec);
                }
            }
        }
    }
}
