use prismic_bms::Lane;

use crate::key::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBinding {
    pub key: Key,
    pub lane: Lane,
}

/// `[keys]` 기본값과 같다(`prismic_config::KeysConfig::default`).
pub const DEFAULT_KEYBOARD_BINDINGS: &[KeyBinding] = &[
    KeyBinding {
        key: Key::ShiftLeft,
        lane: Lane::Scratch,
    },
    KeyBinding {
        key: Key::ControlLeft,
        lane: Lane::Scratch,
    },
    KeyBinding {
        key: Key::KeyS,
        lane: Lane::Key1,
    },
    KeyBinding {
        key: Key::KeyD,
        lane: Lane::Key2,
    },
    KeyBinding {
        key: Key::KeyF,
        lane: Lane::Key3,
    },
    KeyBinding {
        key: Key::Space,
        lane: Lane::Key4,
    },
    KeyBinding {
        key: Key::KeyJ,
        lane: Lane::Key5,
    },
    KeyBinding {
        key: Key::KeyK,
        lane: Lane::Key6,
    },
    KeyBinding {
        key: Key::KeyL,
        lane: Lane::Key7,
    },
];

/// `DEFAULT_KEYBOARD_BINDINGS`와 같은 순서(스크래치 둘, 1~7번 건반)로 둔 키 이름으로 바인딩을 만든다.
/// 모르는 이름은 그 자리의 기본 키를 쓴다.
pub fn bindings_from_names(names: [&str; DEFAULT_KEYBOARD_BINDINGS.len()]) -> Vec<KeyBinding> {
    DEFAULT_KEYBOARD_BINDINGS
        .iter()
        .zip(names)
        .map(|(default, name)| {
            let key = Key::from_name(name).unwrap_or_else(|| {
                log::warn!(
                    "unknown key {name:?} for {:?}; using {}",
                    default.lane,
                    default.key.name()
                );
                default.key
            });
            KeyBinding {
                key,
                lane: default.lane,
            }
        })
        .collect()
}

/// 레인 입력. `time_ns`는 믹서 시계와 같은 단조 시계다(Linux CLOCK_MONOTONIC, Windows QPC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneEvent {
    pub lane: Lane,
    pub pressed: bool,
    pub time_ns: i64,
    /// 거짓이면 레인 상태는 그대로이고 `scratch_held`만 바뀌었다(스크래치 키 둘 중 하나를 뗐지만 다른 키가 눌려 있음).
    /// 판정은 이 이벤트를 무시해야 한다.
    pub lane_changed: bool,
    /// 스크래치 첫째·둘째 키를 지금 누르고 있는지(장치 상관없이). 턴테이블 회전 방향에 쓴다.
    pub scratch_held: [bool; SCRATCH_KEY_COUNT],
}

pub const SCRATCH_KEY_COUNT: usize = 2;

/// 장치별 키 상태를 레인 누름·뗌으로 바꾼다.
/// 한 레인에 키가 여럿이면 키를 누를 때마다 누름을 내고, 모든 키를 뗐을 때만 뗌을 낸다.
#[derive(Debug, Clone)]
pub(crate) struct LaneMapper {
    bindings: Vec<KeyBinding>,
    /// `device * bindings.len() + binding` 위치에 그 키가 눌려 있는지 둔다.
    key_down: Vec<bool>,
    held_keys: [u32; Lane::COUNT],
}

impl LaneMapper {
    pub(crate) fn new(bindings: &[KeyBinding], device_count: usize) -> Self {
        Self {
            bindings: bindings.to_vec(),
            key_down: vec![false; bindings.len() * device_count],
            held_keys: [0; Lane::COUNT],
        }
    }

    pub(crate) fn bindings(&self) -> &[KeyBinding] {
        &self.bindings
    }

    /// `pressed`는 키의 새 상태다. 상태가 바뀌지 않으면(키 반복, 중복) 아무것도 내지 않는다.
    pub(crate) fn key(
        &mut self,
        device: usize,
        key: Key,
        pressed: bool,
        time_ns: i64,
    ) -> Option<LaneEvent> {
        let binding = self
            .bindings
            .iter()
            .position(|binding| binding.key == key)?;
        self.set(device, binding, pressed, time_ns)
    }

    pub(crate) fn set(
        &mut self,
        device: usize,
        binding: usize,
        pressed: bool,
        time_ns: i64,
    ) -> Option<LaneEvent> {
        let slot = &mut self.key_down[device * self.bindings.len() + binding];
        if *slot == pressed {
            return None;
        }
        *slot = pressed;
        let lane = self.bindings[binding].lane;
        let held = &mut self.held_keys[lane.index()];
        if pressed {
            *held += 1;
        } else {
            *held -= 1;
            if *held > 0 {
                // 턴테이블 방향은 키마다 달라서 레인이 계속 눌려 있어도 알려야 한다.
                return (lane == Lane::Scratch).then(|| LaneEvent {
                    lane,
                    pressed: true,
                    time_ns,
                    lane_changed: false,
                    scratch_held: self.scratch_held(),
                });
            }
        }
        Some(LaneEvent {
            lane,
            pressed,
            time_ns,
            lane_changed: true,
            scratch_held: self.scratch_held(),
        })
    }

    fn scratch_held(&self) -> [bool; SCRATCH_KEY_COUNT] {
        let mut held = [false; SCRATCH_KEY_COUNT];
        let scratch_bindings = (0..self.bindings.len())
            .filter(|&binding| self.bindings[binding].lane == Lane::Scratch);
        for (slot, binding) in held.iter_mut().zip(scratch_bindings) {
            *slot = self
                .key_down
                .chunks_exact(self.bindings.len())
                .any(|device| device[binding]);
        }
        held
    }
}
