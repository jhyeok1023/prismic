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
                .all(|other| other.evdev_key() as u16 != key.evdev_key() as u16),
            "{key:?}"
        );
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
