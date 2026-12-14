/// 바인딩할 수 있는 키. 키보드 배열과 상관없는 물리 위치다. 이름은 W3C `KeyboardEvent.code`와 같다.
/// Escape·Enter는 게임이 쓰는 키라 넣지 않는다.
macro_rules! key_table {
    ($($variant:ident => ($evdev:literal, $scancode:literal, $sdl_name:literal),)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Key {
            $($variant,)*
        }

        impl Key {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// 설정 파일에 쓰는 이름(`KeyS`, `ShiftLeft`, `Space`…).
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)*
                }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $(stringify!($variant) => Some(Self::$variant),)*
                    _ => None,
                }
            }

            /// SDL 키 이름(`SDL_GetKeyFromName`이 받는 이름). 곡 선택은 SDL 키 이벤트로 입력을 받는다.
            pub fn sdl_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $sdl_name,)*
                }
            }

            /// Linux 키 코드(`linux/input-event-codes.h`의 `KEY_*`). Wayland `wl_keyboard`가 이 값을 주고, X11 키코드는 여기에 8을 더한 값이다.
            #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
            pub(crate) fn evdev_code(self) -> u16 {
                match self {
                    $(Self::$variant => $evdev,)*
                }
            }

            #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
            pub(crate) fn from_evdev_code(code: u32) -> Option<Self> {
                Self::ALL.iter().copied().find(|key| u32::from(key.evdev_code()) == code)
            }

            /// Raw Input이 주는 세트 1 스캔코드. 확장 키는 `0xE0xx`다.
            #[cfg_attr(not(windows), allow(dead_code))]
            pub(crate) fn scancode(self) -> u16 {
                match self {
                    $(Self::$variant => $scancode,)*
                }
            }
        }
    };
}

key_table! {
    KeyA => (30, 0x001E, "A"),
    KeyB => (48, 0x0030, "B"),
    KeyC => (46, 0x002E, "C"),
    KeyD => (32, 0x0020, "D"),
    KeyE => (18, 0x0012, "E"),
    KeyF => (33, 0x0021, "F"),
    KeyG => (34, 0x0022, "G"),
    KeyH => (35, 0x0023, "H"),
    KeyI => (23, 0x0017, "I"),
    KeyJ => (36, 0x0024, "J"),
    KeyK => (37, 0x0025, "K"),
    KeyL => (38, 0x0026, "L"),
    KeyM => (50, 0x0032, "M"),
    KeyN => (49, 0x0031, "N"),
    KeyO => (24, 0x0018, "O"),
    KeyP => (25, 0x0019, "P"),
    KeyQ => (16, 0x0010, "Q"),
    KeyR => (19, 0x0013, "R"),
    KeyS => (31, 0x001F, "S"),
    KeyT => (20, 0x0014, "T"),
    KeyU => (22, 0x0016, "U"),
    KeyV => (47, 0x002F, "V"),
    KeyW => (17, 0x0011, "W"),
    KeyX => (45, 0x002D, "X"),
    KeyY => (21, 0x0015, "Y"),
    KeyZ => (44, 0x002C, "Z"),
    Digit1 => (2, 0x0002, "1"),
    Digit2 => (3, 0x0003, "2"),
    Digit3 => (4, 0x0004, "3"),
    Digit4 => (5, 0x0005, "4"),
    Digit5 => (6, 0x0006, "5"),
    Digit6 => (7, 0x0007, "6"),
    Digit7 => (8, 0x0008, "7"),
    Digit8 => (9, 0x0009, "8"),
    Digit9 => (10, 0x000A, "9"),
    Digit0 => (11, 0x000B, "0"),
    F1 => (59, 0x003B, "F1"),
    F2 => (60, 0x003C, "F2"),
    F3 => (61, 0x003D, "F3"),
    F4 => (62, 0x003E, "F4"),
    F5 => (63, 0x003F, "F5"),
    F6 => (64, 0x0040, "F6"),
    F7 => (65, 0x0041, "F7"),
    F8 => (66, 0x0042, "F8"),
    F9 => (67, 0x0043, "F9"),
    F10 => (68, 0x0044, "F10"),
    F11 => (87, 0x0057, "F11"),
    F12 => (88, 0x0058, "F12"),
    Minus => (12, 0x000C, "-"),
    Equal => (13, 0x000D, "="),
    Backspace => (14, 0x000E, "Backspace"),
    Tab => (15, 0x000F, "Tab"),
    BracketLeft => (26, 0x001A, "["),
    BracketRight => (27, 0x001B, "]"),
    Semicolon => (39, 0x0027, ";"),
    Quote => (40, 0x0028, "'"),
    Backquote => (41, 0x0029, "`"),
    Backslash => (43, 0x002B, "\\"),
    Comma => (51, 0x0033, ","),
    Period => (52, 0x0034, "."),
    Slash => (53, 0x0035, "/"),
    Space => (57, 0x0039, "Space"),
    CapsLock => (58, 0x003A, "CapsLock"),
    ShiftLeft => (42, 0x002A, "Left Shift"),
    ShiftRight => (54, 0x0036, "Right Shift"),
    ControlLeft => (29, 0x001D, "Left Ctrl"),
    ControlRight => (97, 0xE01D, "Right Ctrl"),
    AltLeft => (56, 0x0038, "Left Alt"),
    AltRight => (100, 0xE038, "Right Alt"),
    Insert => (110, 0xE052, "Insert"),
    Delete => (111, 0xE053, "Delete"),
    Home => (102, 0xE047, "Home"),
    End => (107, 0xE04F, "End"),
    PageUp => (104, 0xE049, "PageUp"),
    PageDown => (109, 0xE051, "PageDown"),
    ArrowUp => (103, 0xE048, "Up"),
    ArrowDown => (108, 0xE050, "Down"),
    ArrowLeft => (105, 0xE04B, "Left"),
    ArrowRight => (106, 0xE04D, "Right"),
}
