const MEASURE_DIGITS: usize = 3;
const CHANNEL_LEN: usize = 2;
const MESSAGE_PREFIX_LEN: usize = MEASURE_DIGITS + CHANNEL_LEN + 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    pub(crate) line_no: usize,
    pub(crate) kind: LineKind<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LineKind<'a> {
    /// `name`은 대문자로 바꾼 값이다.
    Header { name: String, args: &'a str },
    /// `channel`은 대문자로 바꾼 값이다.
    Message {
        measure: u16,
        channel: [u8; CHANNEL_LEN],
        data: &'a str,
    },
}

pub(crate) fn lex(source: &str) -> Vec<Line<'_>> {
    source
        .lines()
        .enumerate()
        .filter_map(|(index, raw_line)| {
            // https://hitkey.bms.ms/cmds.htm#INDENT-STYLE : 들여쓴 줄도 커맨드로 읽는다.
            let body = raw_line.trim_start().strip_prefix('#')?;
            let kind = lex_message(body).unwrap_or_else(|| lex_header(body));
            Some(Line {
                line_no: index + 1,
                kind,
            })
        })
        .collect()
}

fn lex_message(body: &str) -> Option<LineKind<'_>> {
    let bytes = body.as_bytes();
    if bytes.len() < MESSAGE_PREFIX_LEN || bytes[MESSAGE_PREFIX_LEN - 1] != b':' {
        return None;
    }
    let (measure_digits, rest) = bytes.split_at(MEASURE_DIGITS);
    if !measure_digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let channel = [rest[0].to_ascii_uppercase(), rest[1].to_ascii_uppercase()];
    if !channel.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    let measure = body[..MEASURE_DIGITS].parse().ok()?;
    Some(LineKind::Message {
        measure,
        channel,
        data: body[MESSAGE_PREFIX_LEN..].trim(),
    })
}

fn lex_header(body: &str) -> LineKind<'_> {
    let (name, args) = body
        .split_once(|c: char| c.is_ascii_whitespace())
        .unwrap_or((body, ""));
    LineKind::Header {
        name: name.to_ascii_uppercase(),
        args: args.trim(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_headers_and_messages() {
        let lines = lex("#title  Some Song \n#00111:0101\nnot a command\n  #bpm 150\n#00116:\n");
        assert_eq!(
            lines,
            vec![
                Line {
                    line_no: 1,
                    kind: LineKind::Header {
                        name: "TITLE".into(),
                        args: "Some Song"
                    }
                },
                Line {
                    line_no: 2,
                    kind: LineKind::Message {
                        measure: 1,
                        channel: *b"11",
                        data: "0101"
                    }
                },
                Line {
                    line_no: 4,
                    kind: LineKind::Header {
                        name: "BPM".into(),
                        args: "150"
                    }
                },
                Line {
                    line_no: 5,
                    kind: LineKind::Message {
                        measure: 1,
                        channel: *b"16",
                        data: ""
                    }
                },
            ]
        );
    }

    #[test]
    fn uppercases_channel_and_keeps_header_without_args() {
        let lines = lex("#001d1:01\n#ENDIF\n");
        assert!(matches!(
            lines[0].kind,
            LineKind::Message {
                channel: [b'D', b'1'],
                ..
            }
        ));
        assert_eq!(
            lines[1].kind,
            LineKind::Header {
                name: "ENDIF".into(),
                args: ""
            }
        );
    }

    #[test]
    fn header_with_digits_is_not_a_message() {
        let lines = lex("#WAV01 a.wav\n#BMP01 b.bmp\n");
        assert!(
            lines
                .iter()
                .all(|line| matches!(line.kind, LineKind::Header { .. }))
        );
    }
}
