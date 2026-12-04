use encoding_rs::{EUC_KR, Encoding, SHIFT_JIS, UTF_8};

pub(crate) fn decode_chart_text(bytes: &[u8]) -> String {
    let encoding = detect_encoding(bytes);
    let (text, actual_encoding, had_errors) = encoding.decode(bytes);
    if had_errors {
        log::warn!(
            "invalid bytes in chart text replaced with U+FFFD while decoding as {}",
            actual_encoding.name()
        );
    }
    text.into_owned()
}

fn detect_encoding(bytes: &[u8]) -> &'static Encoding {
    if let Some((encoding, _)) = Encoding::for_bom(bytes) {
        return encoding;
    }
    if std::str::from_utf8(bytes).is_ok() {
        return UTF_8;
    }
    // EUC-KR 바이트열은 대부분 Shift_JIS 반각 가타카나로도 오류 없이 디코딩된다.
    // 그래서 "SJIS로 실패하면 EUC-KR" 방식은 쓸 수 없고, 통계 기반 감지기에 맡긴다.
    // 채널 줄은 ASCII뿐이라 인코딩 단서가 없는데, 파일 전체를 넣으면 감지가 차트 로드 시간 대부분을 쓴다.
    // 비ASCII가 있는 줄만 넣는다(실제 차트 40개에서 결과가 같고 약 80배 빨랐다).
    let mut detector = chardetng::EncodingDetector::new();
    for line in bytes.split(|&byte| byte == b'\n') {
        if !line.is_ascii() {
            detector.feed(line, false);
            detector.feed(b"\n", false);
        }
    }
    detector.feed(&[], true);
    if detector.guess(None, false) == EUC_KR {
        EUC_KR
    } else {
        SHIFT_JIS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart_bytes(title: &str, encoding: &'static Encoding) -> Vec<u8> {
        let text = format!("#PLAYER 1\n#TITLE {title}\n#ARTIST {title}\n#BPM 120\n");
        let (bytes, _, had_errors) = encoding.encode(&text);
        assert!(!had_errors);
        bytes.into_owned()
    }

    #[test]
    fn decodes_shift_jis_japanese_title() {
        let bytes = chart_bytes("ネオン・ジェネシス 恋愛サーキュレーション", SHIFT_JIS);
        assert!(decode_chart_text(&bytes).contains("恋愛サーキュレーション"));
    }

    #[test]
    fn decodes_euc_kr_korean_title() {
        let bytes = chart_bytes("한글 제목으로 된 차트 파일입니다", EUC_KR);
        assert!(decode_chart_text(&bytes).contains("한글 제목으로 된 차트 파일입니다"));
    }

    #[test]
    fn decodes_utf8_with_bom() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("#TITLE 한글と日本語\n".as_bytes());
        assert_eq!(decode_chart_text(&bytes), "#TITLE 한글と日本語\n");
    }

    #[test]
    fn decodes_utf8_without_bom() {
        let text = "#TITLE 한글と日本語\n";
        assert_eq!(decode_chart_text(text.as_bytes()), text);
    }
}
