use encoding_rs::{SHIFT_JIS, UTF_8};

/// LR2 스킨은 Shift_JIS(MS932)로 쓰인다. 직접 만든 스킨을 위해 UTF-8로 유효하면 UTF-8로 읽는다.
pub(crate) fn decode_skin_text(bytes: &[u8]) -> String {
    let encoding = if std::str::from_utf8(bytes).is_ok() {
        UTF_8
    } else {
        SHIFT_JIS
    };
    let (text, _, had_errors) = encoding.decode(bytes);
    if had_errors {
        log::warn!("invalid bytes in skin text replaced with U+FFFD");
    }
    text.into_owned()
}
