use prismic_bms::Lane;

use crate::mapper::{DEFAULT_KEYBOARD_BINDINGS, Key, KeyBinding, LaneEvent, LaneMapper};

fn event(lane: Lane, pressed: bool, time_ns: i64) -> Option<LaneEvent> {
    Some(LaneEvent {
        lane,
        pressed,
        time_ns,
    })
}

#[test]
fn each_scratch_key_press_is_a_press_and_release_waits_for_all_keys() {
    let two_scratch_keys = [
        KeyBinding {
            key: Key::LeftShift,
            lane: Lane::Scratch,
        },
        KeyBinding {
            key: Key::LeftCtrl,
            lane: Lane::Scratch,
        },
    ];
    let mut mapper = LaneMapper::new(&two_scratch_keys, 1);
    assert_eq!(
        mapper.key(0, Key::LeftShift, true, 1),
        event(Lane::Scratch, true, 1)
    );
    assert_eq!(
        mapper.key(0, Key::LeftCtrl, true, 2),
        event(Lane::Scratch, true, 2)
    );
    assert_eq!(mapper.key(0, Key::LeftShift, false, 3), None);
    assert_eq!(
        mapper.key(0, Key::LeftCtrl, false, 4),
        event(Lane::Scratch, false, 4)
    );
}

#[test]
fn repeated_state_and_unbound_keys_are_ignored() {
    let mut mapper = LaneMapper::new(DEFAULT_KEYBOARD_BINDINGS, 1);
    assert_eq!(mapper.key(0, Key::S, true, 1), event(Lane::Key1, true, 1));
    assert_eq!(mapper.key(0, Key::S, true, 2), None);
    assert_eq!(mapper.key(0, Key::Q, true, 3), None);
    assert_eq!(mapper.key(0, Key::S, false, 4), event(Lane::Key1, false, 4));
    assert_eq!(mapper.key(0, Key::S, false, 5), None);
}

#[test]
fn same_key_on_two_devices_counts_separately() {
    let mut mapper = LaneMapper::new(DEFAULT_KEYBOARD_BINDINGS, 2);
    assert_eq!(mapper.key(0, Key::L, true, 1), event(Lane::Key7, true, 1));
    assert_eq!(mapper.key(1, Key::L, true, 2), event(Lane::Key7, true, 2));
    assert_eq!(mapper.key(0, Key::L, false, 3), None);
    assert_eq!(mapper.key(1, Key::L, false, 4), event(Lane::Key7, false, 4));
}

#[test]
fn default_bindings_cover_every_lane_once() {
    for lane in Lane::ALL {
        let count = DEFAULT_KEYBOARD_BINDINGS
            .iter()
            .filter(|binding| binding.lane == lane)
            .count();
        assert_eq!(count, 1, "{lane:?}");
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
