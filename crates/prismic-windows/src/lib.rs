//! Windows FFI: WASAPI 출력, Raw Input 키보드, QPC 시계.
//! 시각 변환 계산(`timing`)은 플랫폼과 상관없어 Linux에서도 테스트한다.

mod timing;

#[cfg(windows)]
mod clock;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod devices;
#[cfg(windows)]
mod raw_input;
#[cfg(windows)]
mod wasapi;

#[cfg(windows)]
pub use clock::monotonic_now_ns;
#[cfg(windows)]
pub use devices::{OutputDevice, list_output_devices};
#[cfg(windows)]
pub use raw_input::{RawKeyEvent, RawKeyboard, is_scancode_down};
#[cfg(windows)]
pub use wasapi::{OutputError, PlaybackStream, StreamOptions};
