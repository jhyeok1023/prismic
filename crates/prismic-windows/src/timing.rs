#![cfg_attr(not(windows), allow(dead_code))]

use prismic_audio::MIXER_SAMPLE_RATE_HZ;

const NANOS_PER_SECOND: i128 = 1_000_000_000;
const NANOS_PER_HNS: i128 = 100;
const HNS_PER_SECOND: i128 = 10_000_000;

/// QPC 카운터 값을 ns로 바꾼다. `frequency`가 0이면 `None`.
pub(crate) fn qpc_to_ns(counter: i64, frequency: i64) -> Option<i64> {
    if frequency <= 0 {
        return None;
    }
    i64::try_from(i128::from(counter) * NANOS_PER_SECOND / i128::from(frequency)).ok()
}

/// `IAudioClock::GetPosition` 한 번의 결과.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClockPosition {
    /// 재생 위치(`frequency` 단위).
    pub position: u64,
    /// `IAudioClock::GetFrequency`.
    pub frequency: u64,
    /// 위치를 읽은 QPC 시각(100ns 단위).
    pub qpc_hns: u64,
}

/// 믹서 프레임 `frame`이 스피커에서 들리는 QPC ns.
/// GetPosition의 위치는 지금 스피커에서 나오는 프레임이고 QPC는 그 위치를 읽은 시각이다.
/// https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclock-getposition
pub(crate) fn heard_ns_from_position(clock: ClockPosition, frame: u64) -> Option<i64> {
    if clock.frequency == 0 {
        return None;
    }
    let sample_rate = i128::from(MIXER_SAMPLE_RATE_HZ);
    let played_frames = i128::from(clock.position) * sample_rate / i128::from(clock.frequency);
    let ahead_ns = (i128::from(frame) - played_frames) * NANOS_PER_SECOND / sample_rate;
    i64::try_from(i128::from(clock.qpc_hns) * NANOS_PER_HNS + ahead_ns).ok()
}

/// IAudioClient3 공유 모드 주기는 `fundamental`의 배수이면서 `[min, max]` 안이어야 한다.
/// https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-initializesharedaudiostream
pub(crate) fn snap_period_frames(requested: u32, fundamental: u32, min: u32, max: u32) -> u32 {
    if fundamental == 0 {
        return requested.clamp(min, max.max(min));
    }
    let rounded = (requested + fundamental / 2) / fundamental * fundamental;
    let mut period = rounded.clamp(min, max.max(min));
    if !period.is_multiple_of(fundamental) {
        period = period.div_ceil(fundamental) * fundamental;
        if period > max {
            period -= fundamental;
        }
    }
    period
}

/// 48kHz 프레임 수를 WASAPI의 REFERENCE_TIME(100ns 단위)으로 바꾼다.
pub(crate) fn hns_from_frames(frames: u32) -> i64 {
    i64::try_from(i128::from(frames) * HNS_PER_SECOND / i128::from(MIXER_SAMPLE_RATE_HZ))
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qpc_converts_with_frequency() {
        assert_eq!(qpc_to_ns(10_000_000, 10_000_000), Some(1_000_000_000));
        assert_eq!(qpc_to_ns(3, 3_000_000), Some(1_000));
        assert_eq!(qpc_to_ns(1, 0), None);
    }

    #[test]
    fn heard_time_adds_frames_ahead_of_the_play_position() {
        // 48kHz f32 스테레오 공유 모드는 보통 바이트/초(384000)를 주파수로 준다.
        let clock = ClockPosition {
            position: 384_000,
            frequency: 384_000,
            qpc_hns: 10_000_000,
        };
        // 1초(48000프레임) 재생 중, 그보다 480프레임(10ms) 뒤 프레임.
        assert_eq!(
            heard_ns_from_position(clock, 48_480),
            Some(1_000_000_000 + 10_000_000)
        );
    }

    #[test]
    fn heard_time_can_be_in_the_past() {
        let clock = ClockPosition {
            position: 48_000,
            frequency: 48_000,
            qpc_hns: 10_000_000,
        };
        assert_eq!(heard_ns_from_position(clock, 47_952), Some(999_000_000));
    }

    #[test]
    fn heard_time_is_unknown_without_frequency() {
        let clock = ClockPosition {
            position: 0,
            frequency: 0,
            qpc_hns: 0,
        };
        assert_eq!(heard_ns_from_position(clock, 0), None);
    }

    #[test]
    fn period_snaps_to_fundamental_within_limits() {
        assert_eq!(snap_period_frames(128, 48, 48, 480), 144);
        assert_eq!(snap_period_frames(120, 48, 48, 480), 144);
        assert_eq!(snap_period_frames(100, 48, 48, 480), 96);
        assert_eq!(snap_period_frames(16, 48, 48, 480), 48);
        assert_eq!(snap_period_frames(4096, 48, 48, 480), 480);
        assert_eq!(snap_period_frames(256, 0, 480, 480), 480);
    }

    #[test]
    fn frames_convert_to_reference_time() {
        assert_eq!(hns_from_frames(48_000), 10_000_000);
        assert_eq!(hns_from_frames(480), 100_000);
    }
}
