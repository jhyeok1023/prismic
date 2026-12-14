const NANOS_PER_MILLI: i64 = 1_000_000;
const MILLIS_WRAP: i64 = 1 << 32;
/// 이벤트 시각이 읽은 시각보다 이만큼 늦어도 같은 시계로 본다. ms로 잘린 값끼리 비교하므로 1ms다.
const MAX_EVENT_AHEAD_NS: i64 = NANOS_PER_MILLI;
/// 컴포지터가 이보다 늦게 전달하면 시각 도메인이 다르다고 본다.
const MAX_DELIVERY_DELAY_NS: i64 = 1_000_000_000;

/// 창 시스템 키 이벤트의 시각(ns, CLOCK_MONOTONIC)을 정한다.
///
/// `read_ns`는 이벤트를 읽은 직후의 CLOCK_MONOTONIC, `event_ms`는 이벤트에 실린 32비트 ms 시각이다.
/// 이벤트 시각이 CLOCK_MONOTONIC ms로 보이면 읽은 시각을 `[event_ms, event_ms + 1ms)`로 자른다.
/// 컴포지터가 늦게 전달해도 오차가 1ms 안에 묶이고, 빨리 전달하면 ms보다 촘촘한 읽은 시각을 쓴다.
/// 도메인이 다르면 `None`이고 호출자는 `read_ns`를 쓴다.
///
/// 근거: KWin은 libinput 이벤트 시각(커널이 찍은 CLOCK_MONOTONIC)을 ms로 보내고, Xwayland 서버 시각은
/// `GetTimeInMillis`(CLOCK_MONOTONIC)다. KWin 6.8.4는 `zwp_input_timestamps_v1`을 광고하지 않는다(`wayland-info`).
/// 프로토콜은 시각의 기준을 정하지 않으므로 값으로 확인한다.
pub(crate) fn input_time_ns(read_ns: i64, event_ms: u32) -> Option<i64> {
    let read_ms = read_ns.div_euclid(NANOS_PER_MILLI);
    let mut event_full_ms = (read_ms & !(MILLIS_WRAP - 1)) | i64::from(event_ms);
    if event_full_ms - read_ms > MILLIS_WRAP / 2 {
        event_full_ms -= MILLIS_WRAP;
    } else if read_ms - event_full_ms > MILLIS_WRAP / 2 {
        event_full_ms += MILLIS_WRAP;
    }
    let event_ns = event_full_ms * NANOS_PER_MILLI;
    let delay_ns = read_ns - event_ns;
    if !(-MAX_EVENT_AHEAD_NS..=MAX_DELIVERY_DELAY_NS).contains(&delay_ns) {
        return None;
    }
    Some(read_ns.clamp(event_ns, event_ns + NANOS_PER_MILLI - 1))
}

/// 도메인이 다른 이벤트 시각을 만나면 처음 한 번만 경고한다.
#[derive(Debug, Default)]
pub(crate) struct EventClock {
    warned: bool,
}

impl EventClock {
    pub(crate) fn time_ns(&mut self, read_ns: i64, event_ms: u32) -> i64 {
        input_time_ns(read_ns, event_ms).unwrap_or_else(|| {
            if !self.warned {
                self.warned = true;
                log::warn!(
                    "key event time {event_ms} ms is not CLOCK_MONOTONIC (read at {read_ns} ns); using the read time"
                );
            }
            read_ns
        })
    }
}

pub(crate) fn monotonic_now_ns() -> i64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec * 1_000_000_000 + now.tv_nsec
}
