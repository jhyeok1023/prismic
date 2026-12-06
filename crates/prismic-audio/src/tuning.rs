use crate::MIXER_SAMPLE_RATE_HZ;

const NANOS_PER_SECOND: i64 = 1_000_000_000;

/// 출력 백엔드가 요청하는 한 사이클 길이(프레임)의 기본값. 128/48000 ≈ 2.67ms.
pub const DEFAULT_QUANTUM_FRAMES: u32 = 128;
pub const MIN_QUANTUM_FRAMES: u32 = 32;
pub const MAX_QUANTUM_FRAMES: u32 = 8192;

// 입력 스레드가 epoll에서 깨어나 판정하고 명령을 넣기까지 걸리는 시간의 여유.
const INPUT_THREAD_WAKE_MARGIN_NS: i64 = 1_000_000;

/// 한 사이클이 `quantum_frames`일 때 입력 시각에서 키음 시작까지의 고정 지연(ns).
/// 입력 스레드가 이벤트를 받는 즉시 예약하므로 출력 한 사이클 + 스레드 깨어남 여유면 명령이 대부분 제때 도착한다.
/// 실측 전 초기값이다. 늦은 명령 카운터를 보고 조정한다.
pub const fn input_schedule_delay_ns(quantum_frames: u32) -> i64 {
    quantum_frames as i64 * NANOS_PER_SECOND / MIXER_SAMPLE_RATE_HZ as i64
        + INPUT_THREAD_WAKE_MARGIN_NS
}

/// 늦게 시작한 입력 키음 중 1사이클에 이만큼(1ms)을 더한 지연까지는 사이클 경계 지터로 보고 `late_plays`에 세지 않는다.
pub const LATE_PLAY_MARGIN_FRAMES: u64 = 48;

// 출력 지연이 예약 지연보다 길면 명령은 다음 사이클 맨 앞에서 시작하고, 그 지연은 최대 1사이클이다.
// 실측(USB DAC, PipeWire 128프레임)에서 출력 지연 4.00ms > 예약 지연 3.67ms라 모든 입력 키음이 이렇게 시작했지만
// 늦은 정도는 모두 3ms 미만이었다. 그보다 늦은 것만 문제로 센다.
pub(crate) const fn late_tolerance_frames(quantum_frames: u32) -> u64 {
    quantum_frames as u64 + LATE_PLAY_MARGIN_FRAMES
}

pub(crate) const COMMAND_QUEUE_CAPACITY: usize = 1024;

// 아직 시작 프레임이 오지 않은 입력 재생 예약. 지연이 11ms 정도라 동시에 걸려 있는 예약은 많지 않다.
pub(crate) const PENDING_PLAY_CAPACITY: usize = 256;

pub const DEFAULT_VOICE_COUNT: usize = 256;
pub const MIN_VOICE_COUNT: usize = 32;
pub const MAX_VOICE_COUNT: usize = 1024;
