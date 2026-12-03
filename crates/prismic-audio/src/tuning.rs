use crate::MIXER_SAMPLE_RATE_HZ;

const NANOS_PER_SECOND: i64 = 1_000_000_000;

/// 출력 백엔드가 요청하는 한 사이클 길이(프레임). 128/48000 ≈ 2.67ms.
pub const REQUESTED_QUANTUM_FRAMES: u32 = 128;

// 목표 게임 루프 주기. 입력 이벤트는 최악의 경우 한 프레임 늦게 게임 스레드에서 처리된다.
const TARGET_FRAME_RATE_HZ: i64 = 120;

/// 입력 시각에서 키음 시작까지의 고정 지연.
/// 출력 한 사이클 + 게임 루프 한 프레임이면 명령이 대부분 해당 프레임이 렌더링되기 전에 도착한다.
/// 실측 전 초기값이다. 늦은 명령 카운터를 보고 조정한다.
pub const INPUT_SCHEDULE_DELAY_NS: i64 = REQUESTED_QUANTUM_FRAMES as i64 * NANOS_PER_SECOND
    / MIXER_SAMPLE_RATE_HZ as i64
    + NANOS_PER_SECOND / TARGET_FRAME_RATE_HZ;

pub(crate) const COMMAND_QUEUE_CAPACITY: usize = 1024;

// 아직 시작 프레임이 오지 않은 입력 재생 예약. 지연이 11ms 정도라 동시에 걸려 있는 예약은 많지 않다.
pub(crate) const PENDING_PLAY_CAPACITY: usize = 256;

pub const DEFAULT_VOICE_COUNT: usize = 256;
pub const MIN_VOICE_COUNT: usize = 32;
pub const MAX_VOICE_COUNT: usize = 1024;
