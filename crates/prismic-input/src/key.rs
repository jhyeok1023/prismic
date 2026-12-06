/// 바인딩할 수 있는 키. 키보드 배열과 상관없는 물리 위치다. 이름은 W3C `KeyboardEvent.code`와 같다.
/// Escape·Enter는 게임이 쓰는 키라 넣지 않는다.
macro_rules! key_table {
    ($($variant:ident => ($evdev:ident, $scancode:literal, $sdl_name:literal),)*) => {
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

            #[cfg(target_os = "linux")]
            pub(crate) fn evdev_key(self) -> input_linux::Key {
                match self {
                    $(Self::$variant => input_linux::Key::$evdev,)*
                }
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
    KeyA => (A, 0x001E, "A"),
    KeyB => (B, 0x0030, "B"),
    KeyC => (C, 0x002E, "C"),
    KeyD => (D, 0x0020, "D"),
    KeyE => (E, 0x0012, "E"),
    KeyF => (F, 0x0021, "F"),
    KeyG => (G, 0x0022, "G"),
    KeyH => (H, 0x0023, "H"),
    KeyI => (I, 0x0017, "I"),
    KeyJ => (J, 0x0024, "J"),
    KeyK => (K, 0x0025, "K"),
    KeyL => (L, 0x0026, "L"),
    KeyM => (M, 0x0032, "M"),
    KeyN => (N, 0x0031, "N"),
    KeyO => (O, 0x0018, "O"),
    KeyP => (P, 0x0019, "P"),
    KeyQ => (Q, 0x0010, "Q"),
    KeyR => (R, 0x0013, "R"),
    KeyS => (S, 0x001F, "S"),
    KeyT => (T, 0x0014, "T"),
    KeyU => (U, 0x0016, "U"),
    KeyV => (V, 0x002F, "V"),
    KeyW => (W, 0x0011, "W"),
    KeyX => (X, 0x002D, "X"),
    KeyY => (Y, 0x0015, "Y"),
    KeyZ => (Z, 0x002C, "Z"),
    Digit1 => (Num1, 0x0002, "1"),
    Digit2 => (Num2, 0x0003, "2"),
    Digit3 => (Num3, 0x0004, "3"),
    Digit4 => (Num4, 0x0005, "4"),
    Digit5 => (Num5, 0x0006, "5"),
    Digit6 => (Num6, 0x0007, "6"),
    Digit7 => (Num7, 0x0008, "7"),
    Digit8 => (Num8, 0x0009, "8"),
    Digit9 => (Num9, 0x000A, "9"),
    Digit0 => (Num0, 0x000B, "0"),
    F1 => (F1, 0x003B, "F1"),
    F2 => (F2, 0x003C, "F2"),
    F3 => (F3, 0x003D, "F3"),
    F4 => (F4, 0x003E, "F4"),
    F5 => (F5, 0x003F, "F5"),
    F6 => (F6, 0x0040, "F6"),
    F7 => (F7, 0x0041, "F7"),
    F8 => (F8, 0x0042, "F8"),
    F9 => (F9, 0x0043, "F9"),
    F10 => (F10, 0x0044, "F10"),
    F11 => (F11, 0x0057, "F11"),
    F12 => (F12, 0x0058, "F12"),
    Minus => (Minus, 0x000C, "-"),
    Equal => (Equal, 0x000D, "="),
    Backspace => (Backspace, 0x000E, "Backspace"),
    Tab => (Tab, 0x000F, "Tab"),
    BracketLeft => (LeftBrace, 0x001A, "["),
    BracketRight => (RightBrace, 0x001B, "]"),
    Semicolon => (Semicolon, 0x0027, ";"),
    Quote => (Apostrophe, 0x0028, "'"),
    Backquote => (Grave, 0x0029, "`"),
    Backslash => (Backslash, 0x002B, "\\"),
    Comma => (Comma, 0x0033, ","),
    Period => (Dot, 0x0034, "."),
    Slash => (Slash, 0x0035, "/"),
    Space => (Space, 0x0039, "Space"),
    CapsLock => (CapsLock, 0x003A, "CapsLock"),
    ShiftLeft => (LeftShift, 0x002A, "Left Shift"),
    ShiftRight => (RightShift, 0x0036, "Right Shift"),
    ControlLeft => (LeftCtrl, 0x001D, "Left Ctrl"),
    ControlRight => (RightCtrl, 0xE01D, "Right Ctrl"),
    AltLeft => (LeftAlt, 0x0038, "Left Alt"),
    AltRight => (RightAlt, 0xE038, "Right Alt"),
    Insert => (Insert, 0xE052, "Insert"),
    Delete => (Delete, 0xE053, "Delete"),
    Home => (Home, 0xE047, "Home"),
    End => (End, 0xE04F, "End"),
    PageUp => (PageUp, 0xE049, "PageUp"),
    PageDown => (PageDown, 0xE051, "PageDown"),
    ArrowUp => (Up, 0xE048, "Up"),
    ArrowDown => (Down, 0xE050, "Down"),
    ArrowLeft => (Left, 0xE04B, "Left"),
    ArrowRight => (Right, 0xE04D, "Right"),
}
