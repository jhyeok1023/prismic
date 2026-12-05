// IIDX 판정 폭. 공식 자료가 없어 커뮤니티 실측값을 쓴다. 이른 쪽과 늦은 쪽이 같다.
// 근거: https://iidx.org/compendium/gauges_and_timing (Timing Windows 표: PGREAT ±16.67ms,
// GREAT ±33.33ms, GOOD ±116.67ms, BAD ±250ms. 비대칭설은 근거 없음)
// 60fps 1프레임 단위(1F, 2F, 7F, 15F)라서 ms로 반올림한 값 대신 프레임 길이로 둔다.
const NANOS_PER_SECOND: i64 = 1_000_000_000;
const FRAMES_PER_SECOND: i64 = 60;

const fn frames_ns(frames: i64) -> i64 {
    (frames * NANOS_PER_SECOND + FRAMES_PER_SECOND / 2) / FRAMES_PER_SECOND
}

pub(crate) const PGREAT_WINDOW_NS: i64 = frames_ns(1);
pub(crate) const GREAT_WINDOW_NS: i64 = frames_ns(2);
pub(crate) const GOOD_WINDOW_NS: i64 = frames_ns(7);
/// 이 폭을 늦은 쪽으로 넘긴 노트는 POOR다.
pub(crate) const BAD_WINDOW_NS: i64 = frames_ns(15);

// 공POOR 창. IIDX 수치는 알려져 있지 않아("?") beatoraja 7K 값을 쓴다.
// 근거: iidx.org 위 표의 空POOR 행, beatoraja JudgeProperty.SEVENKEYS의 다섯 번째(MS) 창 {-150000, 500000}µs
// https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/play/JudgeProperty.java
pub(crate) const EMPTY_POOR_EARLY_NS: i64 = 500_000_000;
pub(crate) const EMPTY_POOR_LATE_NS: i64 = 150_000_000;

/// 판정 하나가 받아 주는 폭. 노트 시각 기준으로 이른 쪽과 늦은 쪽 폭(ns, 둘 다 0 이상)이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JudgeWindow {
    pub early_ns: i64,
    pub late_ns: i64,
}

const fn symmetric(width_ns: i64) -> JudgeWindow {
    JudgeWindow {
        early_ns: width_ns,
        late_ns: width_ns,
    }
}

/// PGREAT, GREAT, GOOD, BAD, 空POOR 순서의 판정 폭. 화면 표시(타이밍 그래프)용이다.
pub const JUDGE_WINDOWS: [JudgeWindow; 5] = [
    symmetric(PGREAT_WINDOW_NS),
    symmetric(GREAT_WINDOW_NS),
    symmetric(GOOD_WINDOW_NS),
    symmetric(BAD_WINDOW_NS),
    JudgeWindow {
        early_ns: EMPTY_POOR_EARLY_NS,
        late_ns: EMPTY_POOR_LATE_NS,
    },
];
