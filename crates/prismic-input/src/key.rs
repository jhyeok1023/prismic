/// 바인딩할 수 있는 키. 키보드 배열과 상관없는 물리 위치다. 이름은 W3C `KeyboardEvent.code`와 같다.
/// Escape·Enter는 게임이 쓰는 키라 넣지 않는다.
macro_rules! key_table {
    ($($variant:ident => ($evdev:literal, $sdl_name:literal),)*) => {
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
        }
    };
}

key_table! {
    KeyA => (30, "A"),
    KeyB => (48, "B"),
    KeyC => (46, "C"),
    KeyD => (32, "D"),
    KeyE => (18, "E"),
    KeyF => (33, "F"),
    KeyG => (34, "G"),
    KeyH => (35, "H"),
    KeyI => (23, "I"),
    KeyJ => (36, "J"),
    KeyK => (37, "K"),
    KeyL => (38, "L"),
    KeyM => (50, "M"),
    KeyN => (49, "N"),
    KeyO => (24, "O"),
    KeyP => (25, "P"),
    KeyQ => (16, "Q"),
    KeyR => (19, "R"),
    KeyS => (31, "S"),
    KeyT => (20, "T"),
    KeyU => (22, "U"),
    KeyV => (47, "V"),
    KeyW => (17, "W"),
    KeyX => (45, "X"),
    KeyY => (21, "Y"),
    KeyZ => (44, "Z"),
    Digit1 => (2, "1"),
    Digit2 => (3, "2"),
    Digit3 => (4, "3"),
    Digit4 => (5, "4"),
    Digit5 => (6, "5"),
    Digit6 => (7, "6"),
    Digit7 => (8, "7"),
    Digit8 => (9, "8"),
    Digit9 => (10, "9"),
    Digit0 => (11, "0"),
    F1 => (59, "F1"),
    F2 => (60, "F2"),
    F3 => (61, "F3"),
    F4 => (62, "F4"),
    F5 => (63, "F5"),
    F6 => (64, "F6"),
    F7 => (65, "F7"),
    F8 => (66, "F8"),
    F9 => (67, "F9"),
    F10 => (68, "F10"),
    F11 => (87, "F11"),
    F12 => (88, "F12"),
    Minus => (12, "-"),
    Equal => (13, "="),
    Backspace => (14, "Backspace"),
    Tab => (15, "Tab"),
    BracketLeft => (26, "["),
    BracketRight => (27, "]"),
    Semicolon => (39, ";"),
    Quote => (40, "'"),
    Backquote => (41, "`"),
    Backslash => (43, "\\"),
    Comma => (51, ","),
    Period => (52, "."),
    Slash => (53, "/"),
    Space => (57, "Space"),
    CapsLock => (58, "CapsLock"),
    ShiftLeft => (42, "Left Shift"),
    ShiftRight => (54, "Right Shift"),
    ControlLeft => (29, "Left Ctrl"),
    ControlRight => (97, "Right Ctrl"),
    AltLeft => (56, "Left Alt"),
    AltRight => (100, "Right Alt"),
    Insert => (110, "Insert"),
    Delete => (111, "Delete"),
    Home => (102, "Home"),
    End => (107, "End"),
    PageUp => (104, "PageUp"),
    PageDown => (109, "PageDown"),
    ArrowUp => (103, "Up"),
    ArrowDown => (108, "Down"),
    ArrowLeft => (105, "Left"),
    ArrowRight => (106, "Right"),
}
