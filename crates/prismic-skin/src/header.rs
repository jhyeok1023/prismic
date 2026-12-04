use crate::csv::Line;

/// 스킨 좌표계 크기. DST 좌표는 이 크기 기준 픽셀이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinResolution {
    pub width_px: u32,
    pub height_px: u32,
}

/// `#RESOLUTION` 값의 순서는 beatoraja `LR2SkinHeaderLoader`(SD, HD, FULLHD, ULTRAHD)와
/// `Resolution` 열거형의 크기를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/Resolution.java
const LR2_RESOLUTIONS: [SkinResolution; 4] = [
    SkinResolution {
        width_px: 640,
        height_px: 480,
    },
    SkinResolution {
        width_px: 1280,
        height_px: 720,
    },
    SkinResolution {
        width_px: 1920,
        height_px: 1080,
    },
    SkinResolution {
        width_px: 3840,
        height_px: 2160,
    },
];

/// 라벨 `labels[i]`를 고르면 op `ops[i]`가 참이 된다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomOption {
    pub title: String,
    pub labels: Vec<String>,
    pub ops: Vec<i32>,
}

/// `path`는 스킨에 적힌 원문 그대로다(`*` 와일드카드 포함).
/// `default_name`은 확장자를 뺀 파일 이름이고 `Random`일 수 있다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFile {
    pub title: String,
    pub path: String,
    pub default_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinHeader {
    /// `#INFORMATION`의 스킨 종류. LR2에서 0이 7K 플레이 스킨이다.
    pub skin_type: i32,
    pub title: String,
    pub maker: String,
    pub resolution: SkinResolution,
    pub custom_options: Vec<CustomOption>,
    pub custom_files: Vec<CustomFile>,
}

/// LR2 본체 설정에 있던 플레이 옵션. beatoraja는 이것들을 커스텀 옵션으로 추가하고
/// `#CUSTOMOPTION_ADDITION_SETTING`의 플래그(이 순서)가 0이면 뺀다. 플레이 스킨에만 붙인다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinHeaderLoader.java
const BUILT_IN_OPTIONS: [(&str, &[(&str, i32)]); 4] = [
    ("BGA Size", &[("Normal", 30), ("Extend", 31)]),
    (
        "Ghost",
        &[("Off", 34), ("Type A", 35), ("Type B", 36), ("Type C", 37)],
    ),
    ("Score Graph", &[("Off", 38), ("On", 39)]),
    (
        "Judge Detail",
        &[("Off", 1997), ("EARLY/LATE", 1998), ("+-ms", 1999)],
    ),
];

/// LR2 `#INFORMATION` 종류 중 플레이 화면(5/7/9/10/14키와 배틀).
const LR2_PLAY_SKIN_TYPES: [i32; 8] = [0, 1, 2, 3, 4, 12, 13, 14];

pub(crate) fn parse_header(lines: &[Line]) -> SkinHeader {
    let mut header = SkinHeader {
        skin_type: 0,
        title: String::new(),
        maker: String::new(),
        resolution: LR2_RESOLUTIONS[0],
        custom_options: Vec::new(),
        custom_files: Vec::new(),
    };
    let mut built_in_enabled = [true; BUILT_IN_OPTIONS.len()];
    for line in lines {
        match line.command.as_str() {
            "INFORMATION" => {
                header.skin_type = line.int(1);
                header.title = line.text(2).to_owned();
                header.maker = line.text(3).to_owned();
            }
            "RESOLUTION" => {
                let value = line.int(1);
                match usize::try_from(value)
                    .ok()
                    .and_then(|index| LR2_RESOLUTIONS.get(index))
                {
                    Some(resolution) => header.resolution = *resolution,
                    None => log::warn!(
                        "{}:{}: unknown #RESOLUTION {value}",
                        line.file.display(),
                        line.line_number
                    ),
                }
            }
            "CUSTOMOPTION" => {
                let base_op = line.int(2);
                let labels: Vec<String> = line
                    .fields
                    .iter()
                    .skip(3)
                    .map(|label| label.trim())
                    .filter(|label| !label.is_empty())
                    .map(str::to_owned)
                    .collect();
                let ops = (0..labels.len())
                    .map(|index| base_op + i32::try_from(index).unwrap_or(i32::MAX - base_op))
                    .collect();
                header.custom_options.push(CustomOption {
                    title: line.text(1).to_owned(),
                    labels,
                    ops,
                });
            }
            "CUSTOMOPTION_ADDITION_SETTING" => {
                for (index, enabled) in built_in_enabled.iter_mut().enumerate() {
                    if !line.text(index + 1).is_empty() {
                        *enabled = line.int(index + 1) != 0;
                    }
                }
            }
            "CUSTOMFILE" => {
                let default_name = Some(line.text(3))
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
                header.custom_files.push(CustomFile {
                    title: line.text(1).to_owned(),
                    path: line.text(2).to_owned(),
                    default_name,
                });
            }
            _ => {}
        }
    }
    if !LR2_PLAY_SKIN_TYPES.contains(&header.skin_type) {
        return header;
    }
    for ((title, choices), enabled) in BUILT_IN_OPTIONS.iter().zip(built_in_enabled) {
        if enabled {
            header.custom_options.push(CustomOption {
                title: (*title).to_owned(),
                labels: choices
                    .iter()
                    .map(|(label, _)| (*label).to_owned())
                    .collect(),
                ops: choices.iter().map(|(_, op)| *op).collect(),
            });
        }
    }
    header
}
