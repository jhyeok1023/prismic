use std::path::PathBuf;
use std::rc::Rc;

/// `#` 로 시작하는 스킨 CSV 한 줄. `command`는 `#`을 뺀 대문자 이름이다.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub(crate) command: String,
    pub(crate) fields: Vec<String>,
    pub(crate) file: Rc<PathBuf>,
    pub(crate) line_number: usize,
}

impl Line {
    pub(crate) fn text(&self, index: usize) -> &str {
        self.fields.get(index).map_or("", |field| field.trim())
    }

    /// 숫자가 아니면 0이다. beatoraja와 같이 `!`는 `-`로 읽는다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinLoader.java
    pub(crate) fn int(&self, index: usize) -> i32 {
        parse_int(self.text(index)).unwrap_or(0)
    }
}

pub(crate) fn parse_int(text: &str) -> Option<i32> {
    let normalized: String = text
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| if ch == '!' { '-' } else { ch })
        .collect();
    normalized.parse().ok()
}

pub(crate) fn lex(text: &str, file: &Rc<PathBuf>) -> Vec<Line> {
    text.lines()
        .enumerate()
        .filter_map(|(index, raw)| {
            let raw = raw.trim_start();
            let rest = raw.strip_prefix('#')?;
            let mut fields: Vec<String> = rest.split(',').map(str::to_owned).collect();
            let command = fields[0].trim().to_ascii_uppercase();
            fields[0] = command.clone();
            Some(Line {
                command,
                fields,
                file: Rc::clone(file),
                line_number: index + 1,
            })
        })
        .collect()
}
