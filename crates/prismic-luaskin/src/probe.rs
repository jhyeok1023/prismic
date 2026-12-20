//! 로드 때 쓰는 가짜 `main_state`. 플레이 중 값은 없으므로 "가정"을 돌려주고, 어떤 값을 읽었는지 기록한다.
//! `bake`가 이 기록으로 `draw`·`value`·`timer` 함수를 정적인 조건과 번호로 바꾼다.
//! 함수 목록은 beatoraja `MainStateAccessor`와 그 exporter들을 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/MainStateAccessor.java

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mlua::{Lua, MultiValue, Table, Value};

use crate::sandbox::SkinRoot;

/// beatoraja `main_state.timer_off_value`(Java `Long.MIN_VALUE`). Lua 5.2 수는 double이라 그 근삿값이다.
const GAUGE_TYPE_NORMAL: i32 = 2;

pub(crate) const TIMER_OFF_VALUE: f64 = i64::MIN as f64;
/// 탐침 모드에서 `number(id)`가 돌려주는 값의 바탕. 스킨 계산이 우연히 같은 값을 만들 가능성이 낮은 큰 수다.
const PROBE_NUMBER_BASE: [i64; 2] = [1_000_000_007, 2_000_000_011];
const PROBE_TIMER_BASE_US: [i64; 2] = [3_000_000_000_000, 5_000_000_000_000];

/// 로드 때 값이 정해지는 op와 플레이 중 바뀌는 op를 나눈다.
pub(crate) struct OpContext {
    /// 로드 때 값이 정해진 op(커스텀 옵션과 시스템 op).
    pub(crate) fixed: BTreeMap<i32, bool>,
    /// 플레이 중(그릴 때) 평가할 op면 참.
    pub(crate) is_runtime: Box<dyn Fn(i32) -> bool>,
}

impl OpContext {
    /// 로드 때 값. 플레이 중 op면 `None`. 모르는 op는 거짓이다(LR2 경로와 같은 규칙).
    pub(crate) fn fixed_value(&self, op: i32) -> Option<bool> {
        let id = op.saturating_abs();
        if (self.is_runtime)(id) && !self.fixed.contains_key(&id) {
            return None;
        }
        let on = self.fixed.get(&id).copied().unwrap_or(false);
        Some(if op > 0 { on } else { !on })
    }
}

/// `main_state`가 돌려줄 값과 읽은 기록.
#[derive(Default)]
pub(crate) struct ProbeState {
    /// 조합을 돌릴 때 플레이 중 op에 줄 값. 없으면 거짓.
    pub(crate) assumed_ops: BTreeMap<i32, bool>,
    /// 기록한 플레이 중 op 번호(양수).
    pub(crate) runtime_ops_read: BTreeSet<i32>,
    /// 0이면 숫자·타이머는 기본값(0, 꺼짐), 1·2면 서로 다른 탐침값을 준다.
    pub(crate) probe_round: usize,
    pub(crate) numbers_read: BTreeSet<i32>,
    pub(crate) floats_read: BTreeSet<i32>,
    pub(crate) timers_read: BTreeSet<i32>,
    /// 플레이 중 값(숫자, 타이머, 시각 등)을 읽었다. 이런 함수는 굽기가 근사다.
    pub(crate) read_dynamic: bool,
}

impl ProbeState {
    pub(crate) fn clear_record(&mut self) {
        self.runtime_ops_read.clear();
        self.numbers_read.clear();
        self.floats_read.clear();
        self.timers_read.clear();
        self.read_dynamic = false;
    }

    pub(crate) fn probe_number(&self, id: i32) -> Option<i64> {
        probe_number(self.probe_round, id)
    }

    pub(crate) fn probe_timer_us(&self, id: i32) -> Option<i64> {
        probe_timer_us(self.probe_round, id)
    }
}

/// 탐침 라운드 `round`(1, 2)에서 `number(id)`가 돌려주는 값. 0이면 탐침하지 않는다(`None`).
pub(crate) fn probe_number(round: usize, id: i32) -> Option<i64> {
    let base = PROBE_NUMBER_BASE.get(round.checked_sub(1)?)?;
    Some(base + i64::from(id))
}

/// `probe_number`와 같고 `timer(id)` 값(μs).
pub(crate) fn probe_timer_us(round: usize, id: i32) -> Option<i64> {
    let base = PROBE_TIMER_BASE_US.get(round.checked_sub(1)?)?;
    Some(base + i64::from(id) * 1000)
}

/// 가짜 `main_state`가 참고하는 것.
pub(crate) struct Probe {
    pub(crate) ops: OpContext,
    pub(crate) state: RefCell<ProbeState>,
    /// `timer_util.timer_observe_boolean`이 돌려준 타이머 함수(포인터) → 관찰하는 조건 함수.
    pub(crate) observed_timers: RefCell<Vec<(usize, mlua::Function)>>,
    pub(crate) offsets: BTreeMap<i32, prismic_skin::SkinOffset>,
    pub(crate) screen_size: [u32; 2],
}

impl Probe {
    fn option(&self, id: i32) -> bool {
        if let Some(value) = self.ops.fixed_value(id) {
            return value;
        }
        let positive = id.saturating_abs();
        let mut state = self.state.borrow_mut();
        state.runtime_ops_read.insert(positive);
        let on = state.assumed_ops.get(&positive).copied().unwrap_or(false);
        if id > 0 { on } else { !on }
    }
}

/// `main_state` 모듈 테이블을 만든다. `require("main_state")`와 전역 `main_state`로 쓴다.
pub(crate) fn main_state_table(
    lua: &Lua,
    probe: &Rc<Probe>,
    root: &Rc<SkinRoot>,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("timer_off_value", TIMER_OFF_VALUE)?;

    let p = Rc::clone(probe);
    table.set(
        "option",
        lua.create_function(move |_, id: Value| {
            Ok(match id_of(&id) {
                Some(id) => p.option(id),
                None => false,
            })
        })?,
    )?;
    let p = Rc::clone(probe);
    table.set(
        "number",
        lua.create_function(move |_, id: Value| {
            let Some(id) = id_of(&id) else { return Ok(0) };
            let mut state = p.state.borrow_mut();
            state.numbers_read.insert(id);
            state.read_dynamic = true;
            Ok(state.probe_number(id).unwrap_or(0))
        })?,
    )?;
    let p = Rc::clone(probe);
    table.set(
        "float_number",
        lua.create_function(move |_, id: Value| {
            let Some(id) = id_of(&id) else { return Ok(0.0) };
            let mut state = p.state.borrow_mut();
            state.floats_read.insert(id);
            state.read_dynamic = true;
            Ok(state.probe_number(id).map_or(0.0, |value| value as f64))
        })?,
    )?;
    let p = Rc::clone(probe);
    table.set(
        "timer",
        lua.create_function(move |_, id: Value| {
            let Some(id) = id_of(&id) else {
                return Ok(TIMER_OFF_VALUE);
            };
            let mut state = p.state.borrow_mut();
            state.timers_read.insert(id);
            state.read_dynamic = true;
            Ok(state
                .probe_timer_us(id)
                .map_or(TIMER_OFF_VALUE, |value| value as f64))
        })?,
    )?;
    let dynamic_zero = |lua: &Lua, probe: &Rc<Probe>, value: f64| {
        let p = Rc::clone(probe);
        lua.create_function(move |_, _: MultiValue| {
            p.state.borrow_mut().read_dynamic = true;
            Ok(value)
        })
    };
    for name in [
        "time",
        "judge",
        "gauge",
        "rate",
        "exscore",
        "rate_best",
        "exscore_best",
        "event_index",
        "mouse_x",
        "mouse_y",
    ] {
        table.set(name, dynamic_zero(lua, probe, 0.0)?)?;
    }
    for name in ["timer_elapsed", "timer_elapsed_ms", "timer_elapsed_seconds"] {
        table.set(name, dynamic_zero(lua, probe, -1.0)?)?;
    }
    // prismic 게이지는 IIDX NORMAL 하나다. beatoraja 게이지 번호는 ASSIST EASY가 0, NORMAL이 2다.
    // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/GrooveGauge.java
    table.set(
        "gauge_type",
        lua.create_function(|_, _: MultiValue| Ok(GAUGE_TYPE_NORMAL))?,
    )?;
    for name in ["rate_rival", "exscore_rival"] {
        table.set(
            name,
            lua.create_function(|_, _: MultiValue| Ok(Value::Nil))?,
        )?;
    }
    for name in ["volume_sys", "volume_key", "volume_bg"] {
        table.set(name, lua.create_function(|_, _: MultiValue| Ok(1.0))?)?;
    }
    for name in [
        "timer_is_on",
        "key_pressed",
        "key_just_pressed",
        "input_pressed",
        "start_pressed",
        "select_pressed",
        "mouse_pressed",
        "mouse_just_pressed",
    ] {
        let p = Rc::clone(probe);
        table.set(
            name,
            lua.create_function(move |_, _: MultiValue| {
                p.state.borrow_mut().read_dynamic = true;
                Ok(false)
            })?,
        )?;
    }
    let p = Rc::clone(probe);
    table.set(
        "timer_is_off",
        lua.create_function(move |_, _: MultiValue| {
            p.state.borrow_mut().read_dynamic = true;
            Ok(true)
        })?,
    )?;
    // 상태를 바꾸는 함수는 로드 때 아무것도 하지 않는다(beatoraja도 스킨 미리보기에서 막는 것들이다).
    for name in [
        "set_timer",
        "event_exec",
        "set_volume_sys",
        "set_volume_key",
        "set_volume_bg",
        "audio_play",
        "audio_loop",
        "audio_preload",
        "audio_stop",
        "audio_dispose",
        "open_url",
    ] {
        table.set(name, lua.create_function(|_, _: MultiValue| Ok(true))?)?;
    }
    table.set(
        "text",
        lua.create_function(|_, _: MultiValue| Ok(String::new()))?,
    )?;
    let p = Rc::clone(probe);
    table.set(
        "offset",
        lua.create_function(move |lua, id: Value| {
            let offset = id_of(&id)
                .and_then(|id| p.offsets.get(&id).copied())
                .unwrap_or_default();
            let table = lua.create_table()?;
            table.set("x", offset.x)?;
            table.set("y", offset.y)?;
            table.set("w", offset.w)?;
            table.set("h", offset.h)?;
            table.set("r", offset.r)?;
            table.set("a", offset.a)?;
            Ok(table)
        })?,
    )?;
    let size = probe.screen_size;
    table.set(
        "screen_width",
        lua.create_function(move |_, ()| Ok(size[0]))?,
    )?;
    table.set(
        "screen_height",
        lua.create_function(move |_, ()| Ok(size[1]))?,
    )?;
    // HTTP는 막는다(사용자 결정). beatoraja 실패 반환과 같은 모양(nil, 메시지)이다.
    for name in ["http_get_lines", "http_get", "http_get_async"] {
        table.set(
            name,
            lua.create_function(|_, _: MultiValue| Ok((Value::Nil, "http is disabled")))?,
        )?;
    }
    add_file_functions(lua, &table, root)?;
    Ok(table)
}

/// beatoraja가 `timer_util`·`event_util`로 미리 올려 두는 모듈. 원본은 Java(`TimerUtility`, `EventUtility`)다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/TimerUtility.java
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/EventUtility.java
///
/// 로드 때는 시간이 흐르지 않으므로 상태를 가진 타이머는 굽기용 표식만 남긴다. `timer_observe_boolean(f)`는
/// "f가 참인 동안 켜진 타이머"라서 `bake`가 씬 타이머 + 그리기 조건 f로 바꾼다. 스킨 이벤트로만 켜는
/// `new_passive_timer`는 켜지지 않는다.
const UTILITY_MODULES: &str = r#"
local OFF = main_state.timer_off_value
local timer_util = {}
function timer_util.now_timer(t)
    if t == OFF then return 0 end
    return main_state.time() - t
end
function timer_util.is_timer_on(t) return t ~= OFF end
function timer_util.is_timer_off(t) return t == OFF end
function timer_util.timer_function(id)
    return function() return main_state.timer(id) end
end
timer_util.timer_observe_boolean = ...
function timer_util.new_passive_timer()
    local passive = {}
    passive.timer = function() return OFF end
    passive.turn_on = function() return true end
    passive.turn_on_reset = function() return true end
    passive.turn_off = function() return true end
    return passive
end
local event_util = {}
local function no_event() return function() return true end end
event_util.event_observe_turn_true = no_event
event_util.event_observe_timer = no_event
event_util.event_observe_timer_on = no_event
event_util.event_observe_timer_off = no_event
event_util.event_min_interval = no_event
package.loaded["timer_util"] = timer_util
package.loaded["event_util"] = event_util
"#;

pub(crate) fn install_utility_modules(lua: &Lua, probe: &Rc<Probe>) -> mlua::Result<()> {
    let p = Rc::clone(probe);
    let observe = lua.create_function(move |lua, condition: mlua::Function| {
        let timer = lua.create_function(|_, ()| Ok(TIMER_OFF_VALUE))?;
        p.observed_timers
            .borrow_mut()
            .push((timer.to_pointer() as usize, condition));
        Ok(timer)
    })?;
    lua.load(UTILITY_MODULES)
        .set_name("=prismic utility modules")
        .call::<()>(observe)
}

/// beatoraja `SkinFileLuaApiExporter`의 파일 함수. 모두 스킨 폴더 안으로 막는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/SkinFileLuaApiExporter.java
fn add_file_functions(lua: &Lua, table: &Table, root: &Rc<SkinRoot>) -> mlua::Result<()> {
    let r = Rc::clone(root);
    table.set(
        "file_exists",
        lua.create_function(move |_, path: String| {
            Ok(r.confine(&path).is_some_and(|path| path.exists()))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_mkdir",
        lua.create_function(move |_, path: String| {
            Ok(r.confine(&path)
                .is_some_and(|path| std::fs::create_dir_all(path).is_ok()))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_delete",
        lua.create_function(move |_, path: String| {
            Ok(r.confine(&path)
                .filter(|path| path.is_file())
                .is_some_and(|path| std::fs::remove_file(path).is_ok()))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_clear",
        lua.create_function(move |_, path: String| {
            Ok(r.confine(&path)
                .is_some_and(|path| std::fs::write(path, b"").is_ok()))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_write",
        lua.create_function(move |_, (path, text): (String, mlua::LuaString)| {
            Ok(r.confine(&path)
                .is_some_and(|path| std::fs::write(path, text.as_bytes()).is_ok()))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_append",
        lua.create_function(move |_, (path, text): (String, mlua::LuaString)| {
            use std::io::Write;
            Ok(r.confine(&path).is_some_and(|path| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .and_then(|mut file| file.write_all(&text.as_bytes()))
                    .is_ok()
            }))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_read_lines",
        lua.create_function(move |lua, path: String| {
            let lines = lua.create_table()?;
            if let Some(bytes) = r.read(&path) {
                for line in String::from_utf8_lossy(&bytes).lines() {
                    lines.raw_push(line)?;
                }
            }
            Ok(lines)
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_count_lines",
        lua.create_function(move |_, path: String| {
            Ok(r.read(&path)
                .map_or(0, |bytes| String::from_utf8_lossy(&bytes).lines().count()))
        })?,
    )?;
    let r = Rc::clone(root);
    table.set(
        "file_list",
        lua.create_function(move |_, (path, pattern): (String, Option<String>)| {
            let Some(dir) = r.confine(&path) else {
                return Ok((String::new(), 0));
            };
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .map(|entries| {
                    entries
                        .filter_map(|entry| entry.ok())
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .filter(|name| {
                            pattern
                                .as_deref()
                                .is_none_or(|pattern| simple_pattern_match(name, pattern))
                        })
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            let count = names.len();
            Ok((names.join("\n"), count))
        })?,
    )?;
    Ok(())
}

/// beatoraja는 Lua 패턴의 `%` 이스케이프만 정규식으로 바꾼다. 여기서는 `.`·`*`·`%.`만 다룬다.
fn simple_pattern_match(name: &str, pattern: &str) -> bool {
    let literal = pattern.replace("%.", ".").replace(".*", "*");
    match literal.split_once('*') {
        Some((prefix, suffix)) => name.starts_with(prefix) && name.ends_with(suffix),
        None => name.contains(&literal),
    }
}

/// beatoraja는 이름(`"lanecover"` 등)도 받지만 prismic은 번호만 안다. 이름은 `None`이다.
fn id_of(value: &Value) -> Option<i32> {
    match value {
        Value::Integer(id) => i32::try_from(*id).ok(),
        Value::Number(id) => Some(*id as i32),
        _ => None,
    }
}
