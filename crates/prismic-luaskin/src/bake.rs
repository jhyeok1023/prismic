//! Lua 함수 필드(`draw`, `op` 원소, `value`, `timer`)를 로드 때 한 번 평가해 정적인 조건·번호로 바꾼다.
//! 플레이 중에는 Lua를 부르지 않는다(매 프레임 힙 할당 0 규칙). beatoraja는 이 함수들을 매 프레임 부른다
//! (`SkinLuaAccessor.loadBooleanProperty` 등)이므로 여기 결과는 근사이고, 근사인 곳은 경고를 남긴다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/SkinLuaAccessor.java

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mlua::{Function, Value};
use prismic_skin::{DRAW_TABLE_MAX_OPS, DrawTable};

use crate::model::{OpEntry, Prop};
use crate::probe::{Probe, TIMER_OFF_VALUE, probe_number, probe_timer_us};

/// 켜지지 않는 타이머 번호. 이 타이머를 쓰는 오브젝트는 그려지지 않는다(beatoraja에서 타이머가 꺼진 것과 같다).
pub(crate) const TIMER_NEVER: i32 = i32::MAX;

/// 그리기 조건. `ops`는 모두 참이어야 하고 `table`이 있으면 그것도 참이어야 한다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Condition {
    pub(crate) ops: Vec<i32>,
    pub(crate) table: Option<DrawTable>,
}

/// 숫자 값 필드를 구운 결과.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum NumberRef {
    /// beatoraja `SkinProperty` 번호. 그릴 때 그 번호의 값을 쓴다.
    Id(i32),
    /// 로드 때 정해진 값.
    Const(f64),
}

pub(crate) struct Baker {
    probe: Rc<Probe>,
    /// `customTimers` 번호 → 구운 타이머 번호.
    custom_timers: BTreeMap<i32, i32>,
    /// 같은 경고를 되풀이하지 않는다.
    warned: BTreeSet<String>,
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(value) => Some(*value as f64),
        Value::Number(value) => Some(*value),
        Value::Boolean(value) => Some(f64::from(u8::from(*value))),
        _ => None,
    }
}

/// 참인 조합(비트 i = i번째 op가 참)의 집합이 리터럴 AND로 나타나면 그 리터럴들.
fn as_conjunction(ops: &[i32], truth: u16) -> Option<Vec<i32>> {
    let combos = 1usize << ops.len();
    let true_set: Vec<usize> = (0..combos)
        .filter(|index| truth & (1 << index) != 0)
        .collect();
    let first = *true_set.first()?;
    let mut literals = Vec::new();
    let mut free_count = 0;
    for (bit, op) in ops.iter().enumerate() {
        let value = first & (1 << bit) != 0;
        if true_set
            .iter()
            .all(|index| (index & (1 << bit) != 0) == value)
        {
            literals.push(if value { *op } else { -op });
        } else {
            free_count += 1;
        }
    }
    (true_set.len() == 1 << free_count).then_some(literals)
}

impl Baker {
    pub(crate) fn new(probe: Rc<Probe>) -> Self {
        Self {
            probe,
            custom_timers: BTreeMap::new(),
            warned: BTreeSet::new(),
        }
    }

    fn warn_once(&mut self, message: String) {
        if self.warned.insert(message.clone()) {
            log::warn!("{message}");
        }
    }

    /// `function`을 지금 가정으로 부른다. 에러는 경고하고 nil로 본다.
    fn call(&mut self, function: &Function, what: &str) -> Value {
        match function.call::<Value>(()) {
            Ok(value) => value,
            Err(error) => {
                self.warn_once(format!("skin lua {what} function failed: {error}"));
                Value::Nil
            }
        }
    }

    /// `functions`를 모두 부른 결과의 AND.
    fn call_all(&mut self, functions: &[Function], what: &str) -> bool {
        let mut all = true;
        for function in functions {
            let value = self.call(function, what);
            all &= truthy(&value);
        }
        all
    }

    fn set_round(&self, round: usize, assumed: BTreeMap<i32, bool>) {
        let mut state = self.probe.state.borrow_mut();
        state.clear_record();
        state.probe_round = round;
        state.assumed_ops = assumed;
    }

    /// `op` 배열과 `draw`를 구운 조건. 로드 때 거짓으로 정해지면 `None`(오브젝트를 버린다).
    /// `extra`는 함께 참이어야 하는 조건 함수다(`timer_with_condition`의 조건).
    pub(crate) fn condition(
        &mut self,
        ops: &[OpEntry],
        draw: &Prop,
        extra: Option<Function>,
        what: &str,
    ) -> Option<Condition> {
        let mut condition = Condition::default();
        let mut functions: Vec<Function> = extra.into_iter().collect();
        for entry in ops {
            match entry {
                OpEntry::Id(0) => {}
                OpEntry::Id(op) => match self.probe.ops.fixed_value(*op) {
                    Some(false) => return None,
                    Some(true) => {}
                    None => {
                        if !condition.ops.contains(op) {
                            condition.ops.push(*op);
                        }
                    }
                },
                OpEntry::Func(function) => functions.push(function.clone()),
            }
        }
        match draw {
            Prop::Func(function) => functions.push(function.clone()),
            Prop::Id(op) if *op != 0 => match self.probe.ops.fixed_value(*op) {
                Some(false) => return None,
                Some(true) => {}
                None => condition.ops.push(*op),
            },
            Prop::Name(name) => {
                self.warn_once(format!(
                    "{what}: named draw condition \"{name}\" is not supported; drawn always"
                ));
            }
            _ => {}
        }
        if functions.is_empty() {
            return Some(condition);
        }

        self.set_round(0, BTreeMap::new());
        let default_result = self.call_all(&functions, what);
        let (read_ops, read_dynamic) = {
            let state = self.probe.state.borrow();
            (state.runtime_ops_read.clone(), state.read_dynamic)
        };
        if read_dynamic {
            self.warn_once(format!(
                "{what}: draw function reads play-time numbers or timers; evaluated once at load"
            ));
        }
        if read_ops.is_empty() {
            return default_result.then_some(condition);
        }

        // 조합마다 함수가 읽는 op가 달라질 수 있으므로 집합이 더 늘지 않을 때까지 다시 돈다.
        let mut ops: Vec<i32> = read_ops.into_iter().collect();
        let truth = loop {
            if ops.len() > DRAW_TABLE_MAX_OPS {
                self.warn_once(format!(
                    "{what}: draw function reads {} play-time ops (max {DRAW_TABLE_MAX_OPS}); evaluated once at load",
                    ops.len()
                ));
                return default_result.then_some(condition);
            }
            let mut truth = 0u16;
            let mut seen = BTreeSet::new();
            for index in 0..(1usize << ops.len()) {
                let assumed = ops
                    .iter()
                    .enumerate()
                    .map(|(bit, op)| (*op, index & (1 << bit) != 0))
                    .collect();
                self.set_round(0, assumed);
                if self.call_all(&functions, what) {
                    truth |= 1 << index;
                }
                seen.extend(self.probe.state.borrow().runtime_ops_read.iter().copied());
            }
            let before = ops.len();
            for op in seen {
                if !ops.contains(&op) {
                    ops.push(op);
                }
            }
            if ops.len() == before {
                break truth;
            }
        };
        self.set_round(0, BTreeMap::new());

        let combos = 1u32 << ops.len();
        let all = ((1u32 << combos) - 1) as u16;
        if truth == 0 {
            return None;
        }
        if truth & all == all {
            return Some(condition);
        }
        match as_conjunction(&ops, truth) {
            Some(literals) => {
                for literal in literals {
                    if !condition.ops.contains(&literal) {
                        condition.ops.push(literal);
                    }
                }
            }
            None => {
                let mut table_ops = [0; DRAW_TABLE_MAX_OPS];
                table_ops[..ops.len()].copy_from_slice(&ops);
                condition.table = Some(DrawTable {
                    ops: table_ops,
                    len: ops.len() as u8,
                    truth_bits: truth,
                });
            }
        }
        Some(condition)
    }

    /// 정수 값 필드(`value` 함수 또는 번호)를 굽는다. `prop`이 없으면 `ref_id`를 쓴다.
    pub(crate) fn number(&mut self, prop: &Prop, ref_id: i32, what: &str) -> NumberRef {
        match prop {
            Prop::Id(id) => NumberRef::Id(*id),
            Prop::Func(function) => self.number_function(function, what),
            Prop::Name(name) => {
                self.warn_once(format!("{what}: named value \"{name}\" is not supported"));
                NumberRef::Const(0.0)
            }
            Prop::None => NumberRef::Id(ref_id),
        }
    }

    fn number_function(&mut self, function: &Function, what: &str) -> NumberRef {
        let mut results = [None; 3];
        let mut read = BTreeSet::new();
        for (round, result) in results.iter_mut().enumerate() {
            self.set_round(round, BTreeMap::new());
            *result = as_number(&self.call(function, what));
            let state = self.probe.state.borrow();
            read.extend(state.numbers_read.iter().copied());
            read.extend(state.floats_read.iter().copied());
        }
        self.set_round(0, BTreeMap::new());
        let passthrough = read.iter().copied().find(|&id| {
            (1..=2).all(|round| results[round] == probe_number(round, id).map(|value| value as f64))
        });
        if let Some(id) = passthrough {
            return NumberRef::Id(id);
        }
        if !read.is_empty() {
            self.warn_once(format!(
                "{what}: value function computes from play-time numbers {read:?}; using load-time value"
            ));
        }
        NumberRef::Const(results[0].unwrap_or(0.0))
    }

    /// 타이머 필드를 굽는다. 없으면 0(씬 시작 기준). `timer_observe_boolean` 타이머는 그리기 조건이 필요하므로
    /// 조건을 버리고 씬 타이머로 본다(경고). 조건까지 쓰려면 `timer_with_condition`.
    pub(crate) fn timer(&mut self, prop: &Prop, what: &str) -> i32 {
        let (timer, condition) = self.timer_with_condition(prop, what);
        if condition.is_some() {
            self.warn_once(format!(
                "{what}: observed-boolean timer on a source; condition dropped"
            ));
        }
        timer
    }

    /// 타이머 번호와, 그 타이머가 켜져 있으려면 참이어야 하는 조건 함수(`timer_observe_boolean`의 f).
    /// 조건 함수가 있으면 "f가 참이 된 시각부터"를 "씬 시작부터"로 근사한다.
    pub(crate) fn timer_with_condition(
        &mut self,
        prop: &Prop,
        what: &str,
    ) -> (i32, Option<Function>) {
        if let Prop::Func(function) = prop {
            let pointer = function.to_pointer() as usize;
            let observed = self
                .probe
                .observed_timers
                .borrow()
                .iter()
                .find(|(timer, _)| *timer == pointer)
                .map(|(_, condition)| condition.clone());
            if let Some(condition) = observed {
                return (0, Some(condition));
            }
        }
        (self.timer_id(prop, what), None)
    }

    fn timer_id(&mut self, prop: &Prop, what: &str) -> i32 {
        let id = match prop {
            Prop::None => return 0,
            Prop::Id(id) => *id,
            Prop::Name(name) => {
                self.warn_once(format!("{what}: named timer \"{name}\" is not supported"));
                return TIMER_NEVER;
            }
            Prop::Func(function) => self.timer_function(function, what),
        };
        self.custom_timers.get(&id).copied().unwrap_or(id)
    }

    fn timer_function(&mut self, function: &Function, what: &str) -> i32 {
        let mut results = [None; 3];
        let mut read = BTreeSet::new();
        for (round, result) in results.iter_mut().enumerate() {
            self.set_round(round, BTreeMap::new());
            *result = as_number(&self.call(function, what));
            read.extend(self.probe.state.borrow().timers_read.iter().copied());
        }
        self.set_round(0, BTreeMap::new());
        let passthrough = read.iter().copied().find(|&id| {
            (1..=2)
                .all(|round| results[round] == probe_timer_us(round, id).map(|value| value as f64))
        });
        if let Some(id) = passthrough {
            return id;
        }
        if results[0].is_none_or(|value| value <= TIMER_OFF_VALUE / 2.0) {
            if !read.is_empty() {
                self.warn_once(format!(
                    "{what}: timer function derives from timers {read:?}; treated as never on"
                ));
            }
            return TIMER_NEVER;
        }
        self.warn_once(format!(
            "{what}: timer function is not a timer passthrough; treated as scene timer"
        ));
        0
    }

    /// `customTimers`를 등록한다. 함수가 다른 타이머를 그대로 돌려주면 그 번호로 바꾸고,
    /// 이벤트로만 켜지는 타이머(함수 없음)는 켜지지 않는다.
    pub(crate) fn register_custom_timer(&mut self, id: i32, timer: &Prop) {
        let what = format!("customTimers[{id}]");
        let baked = match timer {
            Prop::None => {
                self.warn_once(format!("{what}: timer set only by skin events; never on"));
                TIMER_NEVER
            }
            other => self.timer(other, &what),
        };
        self.custom_timers.insert(id, baked);
    }
}

#[cfg(test)]
mod tests {
    use super::as_conjunction;

    #[test]
    fn conjunction_detects_single_literal() {
        // ops [a, b], 참은 a=1일 때만(인덱스 1, 3).
        assert_eq!(as_conjunction(&[10, 20], 0b1010), Some(vec![10]));
        assert_eq!(as_conjunction(&[10, 20], 0b0001), Some(vec![-10, -20]));
    }

    #[test]
    fn disjunction_is_not_conjunction() {
        // a OR b: 인덱스 1, 2, 3.
        assert_eq!(as_conjunction(&[10, 20], 0b1110), None);
    }
}
