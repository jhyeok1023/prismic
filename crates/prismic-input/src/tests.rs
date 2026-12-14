use prismic_bms::Lane;

use crate::key::Key;
use crate::mapper::{DEFAULT_KEYBOARD_BINDINGS, LaneEvent, LaneMapper, bindings_from_names};

fn event(lane: Lane, pressed: bool, time_ns: i64) -> Option<LaneEvent> {
    scratch_event(lane, pressed, time_ns, [false; 2])
}

fn scratch_event(
    lane: Lane,
    pressed: bool,
    time_ns: i64,
    scratch_held: [bool; 2],
) -> Option<LaneEvent> {
    Some(LaneEvent {
        lane,
        pressed,
        time_ns,
        lane_changed: true,
        scratch_held,
    })
}

#[test]
fn each_scratch_key_press_is_a_press_and_release_waits_for_all_keys() {
    let mut mapper = LaneMapper::new(DEFAULT_KEYBOARD_BINDINGS, 1);
    assert_eq!(
        mapper.key(0, Key::ShiftLeft, true, 1),
        scratch_event(Lane::Scratch, true, 1, [true, false])
    );
    assert_eq!(
        mapper.key(0, Key::ControlLeft, true, 2),
        scratch_event(Lane::Scratch, true, 2, [true, true])
    );
    // 다른 키가 눌려 있으면 레인은 그대로이고 방향 정보만 알린다.
    assert_eq!(
        mapper.key(0, Key::ShiftLeft, false, 3),
        Some(LaneEvent {
            lane: Lane::Scratch,
            pressed: true,
            time_ns: 3,
            lane_changed: false,
            scratch_held: [false, true],
        })
    );
    assert_eq!(
        mapper.key(0, Key::ControlLeft, false, 4),
        scratch_event(Lane::Scratch, false, 4, [false, false])
    );
}

#[test]
fn repeated_state_and_unbound_keys_are_ignored() {
    let mut mapper = LaneMapper::new(DEFAULT_KEYBOARD_BINDINGS, 1);
    assert_eq!(
        mapper.key(0, Key::KeyS, true, 1),
        event(Lane::Key1, true, 1)
    );
    assert_eq!(mapper.key(0, Key::KeyS, true, 2), None);
    assert_eq!(mapper.key(0, Key::KeyQ, true, 3), None);
    assert_eq!(
        mapper.key(0, Key::KeyS, false, 4),
        event(Lane::Key1, false, 4)
    );
    assert_eq!(mapper.key(0, Key::KeyS, false, 5), None);
}

#[test]
fn same_key_on_two_devices_counts_separately() {
    let mut mapper = LaneMapper::new(DEFAULT_KEYBOARD_BINDINGS, 2);
    assert_eq!(
        mapper.key(0, Key::KeyL, true, 1),
        event(Lane::Key7, true, 1)
    );
    assert_eq!(
        mapper.key(1, Key::KeyL, true, 2),
        event(Lane::Key7, true, 2)
    );
    assert_eq!(mapper.key(0, Key::KeyL, false, 3), None);
    assert_eq!(
        mapper.key(1, Key::KeyL, false, 4),
        event(Lane::Key7, false, 4)
    );
}

#[test]
fn default_bindings_cover_every_lane_once() {
    for lane in Lane::ALL {
        let count = DEFAULT_KEYBOARD_BINDINGS
            .iter()
            .filter(|binding| binding.lane == lane)
            .count();
        let expected = if lane == Lane::Scratch { 2 } else { 1 };
        assert_eq!(count, expected, "{lane:?}");
    }
}

#[test]
fn scancodes_are_distinct() {
    for (index, key) in Key::ALL.iter().enumerate() {
        assert!(
            Key::ALL[index + 1..]
                .iter()
                .all(|other| other.scancode() != key.scancode()),
            "{key:?}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn evdev_codes_are_distinct() {
    for (index, key) in Key::ALL.iter().enumerate() {
        assert!(
            Key::ALL[index + 1..]
                .iter()
                .all(|other| other.evdev_code() != key.evdev_code()),
            "{key:?}"
        );
        assert_eq!(
            Key::from_evdev_code(u32::from(key.evdev_code())),
            Some(*key)
        );
    }
}

/// `linux/input-event-codes.h` 값.
#[cfg(target_os = "linux")]
#[test]
fn evdev_codes_match_the_kernel_header() {
    assert_eq!(Key::KeyA.evdev_code(), 30);
    assert_eq!(Key::Digit1.evdev_code(), 2);
    assert_eq!(Key::Space.evdev_code(), 57);
    assert_eq!(Key::ShiftLeft.evdev_code(), 42);
    assert_eq!(Key::ControlLeft.evdev_code(), 29);
    assert_eq!(Key::ControlRight.evdev_code(), 97);
    assert_eq!(Key::ArrowRight.evdev_code(), 106);
}

#[cfg(target_os = "linux")]
mod timestamp {
    use crate::timestamp::input_time_ns;

    const MS: i64 = 1_000_000;

    #[test]
    fn uses_the_read_time_inside_the_event_millisecond() {
        assert_eq!(
            input_time_ns(5_000 * MS + 300_000, 5_000),
            Some(5_000 * MS + 300_000)
        );
    }

    #[test]
    fn clamps_a_late_read_to_the_end_of_the_event_millisecond() {
        assert_eq!(input_time_ns(5_004 * MS, 5_000), Some(5_001 * MS - 1));
    }

    #[test]
    fn clamps_a_read_before_the_event_millisecond_to_its_start() {
        assert_eq!(input_time_ns(5_000 * MS - 200_000, 5_000), Some(5_000 * MS));
    }

    #[test]
    fn restores_the_bits_above_32_bit_milliseconds() {
        let base_ms = 7_i64 << 32;
        assert_eq!(
            input_time_ns((base_ms + 10) * MS, 5),
            Some((base_ms + 6) * MS - 1)
        );
        // 읽은 시각은 랩어라운드 직후, 이벤트는 직전.
        assert_eq!(
            input_time_ns((base_ms + 2) * MS, u32::MAX),
            Some((base_ms - 1) * MS + MS - 1)
        );
    }

    #[test]
    fn rejects_a_different_clock_domain() {
        assert_eq!(input_time_ns(5_000 * MS, 1_000_000), None);
        assert_eq!(input_time_ns(5_000 * MS, 3_000), None);
    }
}

#[test]
fn names_round_trip_and_are_distinct() {
    for (index, key) in Key::ALL.iter().enumerate() {
        assert_eq!(Key::from_name(key.name()), Some(*key));
        assert!(
            Key::ALL[index + 1..]
                .iter()
                .all(|other| other.name() != key.name() && other.sdl_name() != key.sdl_name()),
            "{key:?}"
        );
    }
}

#[test]
fn bindings_from_names_fall_back_to_the_default_key_per_lane() {
    let bindings = bindings_from_names([
        "ShiftRight",
        "ControlRight",
        "nope",
        "KeyA",
        "KeyB",
        "KeyC",
        "KeyD",
        "KeyE",
        "KeyF",
    ]);
    assert_eq!(bindings[0].key, Key::ShiftRight);
    assert_eq!(bindings[1].key, Key::ControlRight);
    assert_eq!(bindings[2].key, Key::KeyS);
    assert_eq!(bindings[3].key, Key::KeyA);
    assert_eq!(bindings[0].lane, Lane::Scratch);
    assert_eq!(bindings[1].lane, Lane::Scratch);
    assert_eq!(bindings[2].lane, Lane::Key1);
}
