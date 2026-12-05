use std::sync::OnceLock;

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::timing::qpc_to_ns;

static QPC_FREQUENCY: OnceLock<i64> = OnceLock::new();

/// 현재 QPC 시각(ns). `ClockSnapshot`과 `RawKeyEvent::time_ns`가 쓰는 시계다.
pub fn monotonic_now_ns() -> i64 {
    let frequency = *QPC_FREQUENCY.get_or_init(|| {
        let mut frequency = 0;
        // SAFETY: 유효한 i64 포인터를 넘긴다. XP 이후로는 실패하지 않는다.
        unsafe { QueryPerformanceFrequency(&mut frequency) }
            .expect("QueryPerformanceFrequency never fails since Windows XP");
        frequency
    });
    let mut counter = 0;
    // SAFETY: 유효한 i64 포인터를 넘긴다. XP 이후로는 실패하지 않는다.
    unsafe { QueryPerformanceCounter(&mut counter) }
        .expect("QueryPerformanceCounter never fails since Windows XP");
    qpc_to_ns(counter, frequency).unwrap_or(i64::MAX)
}
