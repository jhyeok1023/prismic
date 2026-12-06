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

/// `#CUSTOMOFFSET`. 사용자가 DST에 더할 값을 정하는 오프셋 칸. `allowed`는 x, y, w, h, r(각도), a(알파) 순서로
/// 그 값을 바꿀 수 있는지다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomOffset {
    pub title: String,
    /// DST 22번째 열부터 적는 오프셋 번호(1~`OFFSET_ID_MAX`).
    pub id: i32,
    pub allowed: [bool; OFFSET_AXIS_COUNT],
}

/// DST에 더하는 값. `y`는 위쪽이 양수(beatoraja 좌표와 같음), `r`은 도, `a`는 0~255 알파에 더한다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkinOffset {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub r: i32,
    pub a: i32,
}

impl SkinOffset {
    /// `allowed`(x, y, w, h, r, a 순서)가 거짓인 축을 0으로 만든다.
    pub fn masked(self, allowed: [bool; OFFSET_AXIS_COUNT]) -> Self {
        let keep = |value: i32, axis: usize| if allowed[axis] { value } else { 0 };
        Self {
            x: keep(self.x, 0),
            y: keep(self.y, 1),
            w: keep(self.w, 2),
            h: keep(self.h, 3),
            r: keep(self.r, 4),
            a: keep(self.a, 5),
        }
    }
}

/// 오프셋 번호별 사용자 값. 정하지 않은 번호는 0이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetTable {
    values: Vec<SkinOffset>,
}

impl Default for OffsetTable {
    fn default() -> Self {
        Self {
            values: vec![SkinOffset::default(); OFFSET_ID_MAX as usize + 1],
        }
    }
}

impl OffsetTable {
    /// 범위 밖 번호는 0이다.
    pub fn get(&self, id: i32) -> SkinOffset {
        usize::try_from(id)
            .ok()
            .and_then(|index| self.values.get(index))
            .copied()
            .unwrap_or_default()
    }

    /// 범위 밖 번호는 무시한다. 같은 번호를 다시 넣으면 뒤의 값이 이긴다(beatoraja `LR2SkinCSVLoader.loadSkin`).
    pub fn set(&mut self, id: i32, offset: SkinOffset) {
        if let Some(value) = usize::try_from(id)
            .ok()
            .and_then(|index| self.values.get_mut(index))
        {
            *value = offset;
        }
    }
}

/// `CustomOffset::allowed`와 `SkinOffset` 값의 축 수(x, y, w, h, r, a).
pub const OFFSET_AXIS_COUNT: usize = 6;
/// beatoraja `SkinProperty.OFFSET_MAX`. 이보다 큰 오프셋 번호는 무시한다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
pub const OFFSET_ID_MAX: i32 = 199;
/// 플레이 중에 값이 바뀌는 오프셋(beatoraja `SkinProperty.OFFSET_*`). 턴테이블 회전각, LIFT 높이,
/// 레인 커버가 내려온 길이, HIDDEN+ 덮개 높이다.
pub const OFFSET_SCRATCHANGLE_1P: i32 = 1;
pub const OFFSET_LIFT: i32 = 3;
pub const OFFSET_LANECOVER: i32 = 4;
pub const OFFSET_HIDDEN_COVER: i32 = 5;
/// 노트 높이(h)에 더하는 내장 오프셋(beatoraja `OFFSET_NOTES_1P`).
pub const OFFSET_NOTES_1P: i32 = 30;
/// 판정 문자·콤보 숫자에 더하는 내장 오프셋(beatoraja `OFFSET_JUDGE_1P`).
pub const OFFSET_JUDGE_1P: i32 = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinHeader {
    /// `#INFORMATION`의 스킨 종류. LR2에서 0이 7K 플레이 스킨이다.
    pub skin_type: i32,
    pub title: String,
    pub maker: String,
    pub resolution: SkinResolution,
    pub custom_options: Vec<CustomOption>,
    pub custom_files: Vec<CustomFile>,
    pub custom_offsets: Vec<CustomOffset>,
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

/// beatoraja가 플레이 스킨에 붙이는 내장 오프셋 중 prismic에 대상 오브젝트가 있는 것만 둔다.
/// "All offset"(화면 전체 변환)과 "Judge Detail offset"(beatoraja가 따로 만드는 FAST/SLOW 그림)은 대상이 없다.
/// 축 순서는 `CustomOffset::allowed`와 같다.
const BUILT_IN_OFFSETS: [(&str, i32, [bool; OFFSET_AXIS_COUNT]); 2] = [
    (
        "Notes offset",
        OFFSET_NOTES_1P,
        [false, false, false, true, false, false],
    ),
    (
        "Judge offset",
        OFFSET_JUDGE_1P,
        [true, true, true, true, false, true],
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
        custom_offsets: Vec::new(),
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
            // 축 플래그가 비었으면 바꿀 수 있는 것으로 본다(beatoraja `LR2SkinHeaderLoader` CUSTOMOFFSET).
            "CUSTOMOFFSET" => {
                let allowed = std::array::from_fn(|axis| {
                    let column = axis + 3;
                    line.text(column).is_empty() || line.int(column) > 0
                });
                header.custom_offsets.push(CustomOffset {
                    title: line.text(1).to_owned(),
                    id: line.int(2),
                    allowed,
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
    for (title, id, allowed) in BUILT_IN_OFFSETS {
        header.custom_offsets.push(CustomOffset {
            title: title.to_owned(),
            id,
            allowed,
        });
    }
    header
}
