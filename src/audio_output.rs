//! 플랫폼 오디오 출력. 믹서와 시계 계약은 같고 백엔드만 다르다(Linux PipeWire, Windows WASAPI).

#[cfg(target_os = "linux")]
pub(crate) use prismic_pipewire::{PlaybackStream, StreamOptions, monotonic_now_ns};
#[cfg(windows)]
pub(crate) use prismic_windows::{PlaybackStream, StreamOptions, monotonic_now_ns};
