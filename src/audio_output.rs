//! 플랫폼 오디오 출력. 믹서와 시계 계약은 같고 백엔드만 플랫폼별로 고른다(Linux는 PipeWire).

#[cfg(target_os = "linux")]
pub(crate) use prismic_pipewire::{PlaybackStream, StreamOptions, monotonic_now_ns};
