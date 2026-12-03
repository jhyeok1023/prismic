use std::sync::atomic::{AtomicI64, AtomicU64, Ordering, fence};

use crate::MIXER_SAMPLE_RATE_HZ;

const NANOS_PER_SECOND: i128 = 1_000_000_000;

/// 믹서 프레임 `frame`이 스피커에서 들리는 시각. `heard_ns`는 CLOCK_MONOTONIC ns다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockSnapshot {
    pub frame: u64,
    pub heard_ns: i64,
}

impl ClockSnapshot {
    /// CLOCK_MONOTONIC `mono_ns`에 들리는 믹서 프레임. 스냅샷에서 `MIXER_SAMPLE_RATE_HZ`로 외삽한다.
    pub fn frame_at(&self, mono_ns: i64) -> u64 {
        let elapsed_ns = i128::from(mono_ns) - i128::from(self.heard_ns);
        let elapsed_frames = round_div(
            elapsed_ns * i128::from(MIXER_SAMPLE_RATE_HZ),
            NANOS_PER_SECOND,
        );
        let frame = i128::from(self.frame) + elapsed_frames;
        u64::try_from(frame.max(0)).unwrap_or(u64::MAX)
    }
}

fn round_div(numerator: i128, denominator: i128) -> i128 {
    let half = denominator / 2;
    if numerator >= 0 {
        (numerator + half) / denominator
    } else {
        (numerator - half) / denominator
    }
}

/// 콜백 하나가 쓰고 여러 스레드가 읽는 seqlock. 쓰는 쪽은 대기하지 않는다.
#[derive(Default)]
pub(crate) struct AudioClock {
    sequence: AtomicU64,
    frame: AtomicU64,
    heard_ns: AtomicI64,
}

impl AudioClock {
    pub(crate) fn write(&self, snapshot: ClockSnapshot) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        self.frame.store(snapshot.frame, Ordering::Relaxed);
        self.heard_ns.store(snapshot.heard_ns, Ordering::Relaxed);
        self.sequence.store(sequence + 2, Ordering::Release);
    }

    pub(crate) fn read(&self) -> Option<ClockSnapshot> {
        loop {
            let before = self.sequence.load(Ordering::Acquire);
            if before == 0 {
                return None;
            }
            if before % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let frame = self.frame.load(Ordering::Relaxed);
            let heard_ns = self.heard_ns.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return Some(ClockSnapshot { frame, heard_ns });
            }
        }
    }
}
