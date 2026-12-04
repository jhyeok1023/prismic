#![forbid(unsafe_code)]
#![cfg(target_os = "linux")]

mod evdev;
mod mapper;

pub use evdev::{EvdevInput, OpenError};
pub use mapper::{DEFAULT_KEYBOARD_BINDINGS, KeyBinding, LaneEvent};

#[cfg(test)]
mod tests;
