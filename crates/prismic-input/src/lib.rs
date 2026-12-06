#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod evdev;
mod key;
mod mapper;
#[cfg(windows)]
mod raw_input;

#[cfg(target_os = "linux")]
pub use evdev::{EvdevInput, OpenError};
pub use key::Key;
pub use mapper::{
    DEFAULT_KEYBOARD_BINDINGS, KeyBinding, LaneEvent, SCRATCH_KEY_COUNT, bindings_from_names,
};
#[cfg(windows)]
pub use raw_input::{RawInput, RawInputListener};

/// 곡을 읽을 때 여는 키보드 입력. 스레드 사이로 옮길 수 있고, `listen`으로 입력 스레드에 묶는다.
#[cfg(target_os = "linux")]
pub type KeyboardInput = EvdevInput;
/// 입력 스레드에서 `wait`로 레인 입력을 받는다.
#[cfg(target_os = "linux")]
pub type KeyboardListener = EvdevInput;
#[cfg(windows)]
pub type KeyboardInput = RawInput;
#[cfg(windows)]
pub type KeyboardListener = RawInputListener;

#[cfg(test)]
mod tests;
