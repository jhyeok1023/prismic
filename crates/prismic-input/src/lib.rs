#![forbid(unsafe_code)]

mod key;
#[cfg(target_os = "linux")]
mod linux;
mod mapper;
#[cfg(windows)]
mod raw_input;
#[cfg(target_os = "linux")]
mod timestamp;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11;

pub use key::Key;
#[cfg(target_os = "linux")]
pub use linux::{LinuxInput, LinuxInputListener};
pub use mapper::{
    DEFAULT_KEYBOARD_BINDINGS, KeyBinding, LaneEvent, SCRATCH_KEY_COUNT, bindings_from_names,
};
#[cfg(target_os = "linux")]
pub use prismic_sdl_native::NativeInputSource;
#[cfg(windows)]
pub use raw_input::{RawInput, RawInputListener};

/// 곡을 읽을 때 여는 키보드 입력. 스레드 사이로 옮길 수 있고, `listen`으로 입력 스레드에 묶는다.
#[cfg(target_os = "linux")]
pub type KeyboardInput = LinuxInput;
/// 입력 스레드에서 `wait`로 레인 입력을 받는다.
#[cfg(target_os = "linux")]
pub type KeyboardListener = LinuxInputListener;
#[cfg(windows)]
pub type KeyboardInput = RawInput;
#[cfg(windows)]
pub type KeyboardListener = RawInputListener;

#[cfg(test)]
mod tests;
