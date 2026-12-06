use std::io;
use std::time::Duration;

use prismic_windows::{RawKeyEvent, RawKeyboard, is_scancode_down};

use crate::key::Key;
use crate::mapper::{KeyBinding, LaneEvent, LaneMapper};

/// Raw Input은 키를 누른 장치와 뗀 장치를 열 때의 상태와 맞출 방법이 없어서, 모든 키보드를 한 장치로 센다.
const KEYBOARD_SLOT: usize = 0;

/// Raw Input 키보드 입력의 바인딩. 창과 등록은 `listen`을 부른 입력 스레드에서 만든다.
/// WM_INPUT은 창을 만든 스레드로만 오기 때문이다.
#[derive(Debug, Clone)]
pub struct RawInput {
    bindings: Vec<KeyBinding>,
}

impl RawInput {
    /// # Errors
    ///
    /// 바인딩이 비었으면 `InvalidInput`.
    pub fn open(bindings: &[KeyBinding]) -> io::Result<Self> {
        if bindings.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no keyboard bindings",
            ));
        }
        Ok(Self {
            bindings: bindings.to_vec(),
        })
    }

    /// 이 스레드에서 Raw Input을 받기 시작한다. 돌려받은 값은 이 스레드에서만 쓴다.
    ///
    /// # Errors
    ///
    /// 메시지 전용 창이나 Raw Input 등록을 만들지 못하면 OS 에러를 돌려준다.
    pub fn listen(self) -> io::Result<RawInputListener> {
        let keyboard = RawKeyboard::open()?;
        let mut mapper = LaneMapper::new(&self.bindings, 1);
        // 이미 누르고 있는 키를 누름으로 보지 않도록 열 때의 상태를 기준으로 삼는다.
        for binding in 0..mapper.bindings().len() {
            let pressed = is_scancode_down(mapper.bindings()[binding].key.scancode());
            let _ = mapper.set(KEYBOARD_SLOT, binding, pressed, 0);
        }
        Ok(RawInputListener { keyboard, mapper })
    }
}

/// 입력 스레드에 묶인 Raw Input 키보드. 창 포커스와 상관없이 입력을 받는다.
pub struct RawInputListener {
    keyboard: RawKeyboard,
    mapper: LaneMapper,
}

impl RawInputListener {
    /// 입력이 오거나 `timeout`이 지날 때까지 기다리고, 받은 레인 입력을 순서대로 `emit`에 넘긴다.
    /// `None`이면 입력이 올 때까지 기다린다. 할당하지 않는다.
    ///
    /// # Errors
    ///
    /// 대기가 실패하면 OS 에러를 돌려준다.
    pub fn wait(
        &mut self,
        timeout: Option<Duration>,
        emit: &mut impl FnMut(LaneEvent),
    ) -> io::Result<()> {
        let Self { keyboard, mapper } = self;
        keyboard.wait(timeout, &mut |event: RawKeyEvent| {
            let Some(key) = Key::ALL
                .iter()
                .copied()
                .find(|key| key.scancode() == event.scancode)
            else {
                return;
            };
            if let Some(lane_event) = mapper.key(KEYBOARD_SLOT, key, event.pressed, event.time_ns) {
                emit(lane_event);
            }
        })
    }
}
