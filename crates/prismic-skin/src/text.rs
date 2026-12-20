use std::path::Path;

use encoding_rs::{SHIFT_JIS, UTF_8};

/// `.lr2skin`·CSV·`#INCLUDE`·`.lr2font` 크기 상한. 큰 스킨 CSV와 CJK 폰트 표도 1~2 MB다.
/// 스킨 경로는 아무 파일이나 가리킬 수 있어서 FIFO·`/dev/zero`로 로더가 멈추거나 메모리를 다 쓰지 않게 한다.
const SKIN_TEXT_MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) fn read_skin_text_file(path: &Path) -> std::io::Result<Vec<u8>> {
    prismic_fs::read_regular_file(path, SKIN_TEXT_MAX_BYTES)
}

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
