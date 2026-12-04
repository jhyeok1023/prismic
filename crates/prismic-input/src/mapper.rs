use input_linux::Key;
use prismic_bms::Lane;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBinding {
    pub key: Key,
    pub lane: Lane,
}

/// 설정 파일 형식이 정해지기 전까지 쓰는 키보드 배치.
pub const DEFAULT_KEYBOARD_BINDINGS: &[KeyBinding] = &[
    KeyBinding {
        key: Key::LeftShift,
        lane: Lane::Scratch,
    },
    KeyBinding {
        key: Key::S,
        lane: Lane::Key1,
    },
    KeyBinding {
        key: Key::D,
        lane: Lane::Key2,
    },
    KeyBinding {
        key: Key::F,
        lane: Lane::Key3,
    },
    KeyBinding {
        key: Key::Space,
        lane: Lane::Key4,
    },
    KeyBinding {
        key: Key::J,
        lane: Lane::Key5,
    },
    KeyBinding {
        key: Key::K,
        lane: Lane::Key6,
    },
    KeyBinding {
        key: Key::L,
        lane: Lane::Key7,
    },
];

/// 레인 입력. `time_ns`는 CLOCK_MONOTONIC이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneEvent {
    pub lane: Lane,
    pub pressed: bool,
    pub time_ns: i64,
}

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
                return None;
            }
        }
        Some(LaneEvent {
            lane,
            pressed,
            time_ns,
        })
    }
}
