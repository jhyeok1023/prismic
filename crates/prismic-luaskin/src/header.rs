//! 스킨 헤더 테이블을 `SkinHeader`로 옮기고, 사용자 설정으로 `skin_config`와 op 표를 만든다.
//! 해석은 beatoraja `JSONSkinLoader.loadJsonSkinHeader`와 `SkinLuaAccessor.exportSkinProperty`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JSONSkinLoader.java

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use prismic_skin::{
    CustomFile, CustomOffset, CustomOption, OFFSET_JUDGE_1P, OFFSET_NOTES_1P, OffsetTable,
    SEVEN_KEY_PLAY_SKIN_TYPE, SkinHeader, SkinOffset, SkinResolution, SkinSettings,
};

use crate::model::HeaderDoc;

/// LR2 경로(`prismic_skin` 헤더)와 같은 내장 오프셋. beatoraja는 "All offset"과 "Judge Detail offset"도 붙이지만
/// prismic에 대상 오브젝트가 없다.
const BUILT_IN_OFFSETS: [(&str, i32, [bool; 6]); 2] = [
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

/// 헤더를 `SkinHeader`로. 커스텀 파일 경로는 스킨 폴더 기준 절대 경로 문자열로 바꾼다
/// (`prismic_skin::custom_file_candidates`가 그대로 쓴다).
pub(crate) fn to_skin_header(doc: &HeaderDoc, skin_dir: &Path) -> SkinHeader {
    let mut custom_offsets: Vec<CustomOffset> = doc
        .offset
        .iter()
        .map(|offset| CustomOffset {
            title: offset.name.clone(),
            id: offset.id,
            allowed: offset.allowed,
        })
        .collect();
    if doc.skin_type == SEVEN_KEY_PLAY_SKIN_TYPE {
        for (title, id, allowed) in BUILT_IN_OFFSETS {
            custom_offsets.push(CustomOffset {
                title: title.to_owned(),
                id,
                allowed,
            });
        }
    }
    SkinHeader {
        skin_type: doc.skin_type,
        title: doc.name.clone(),
        maker: doc.author.clone(),
        resolution: SkinResolution {
            width_px: u32::try_from(doc.w).unwrap_or(1280),
            height_px: u32::try_from(doc.h).unwrap_or(720),
        },
        custom_options: doc
            .property
            .iter()
            .map(|property| CustomOption {
                title: property.name.clone(),
                labels: property
                    .items
                    .iter()
                    .map(|item| item.name.clone())
                    .collect(),
                ops: property.items.iter().map(|item| item.op).collect(),
            })
            .collect(),
        custom_files: doc
            .filepath
            .iter()
            .map(|file| CustomFile {
                title: file.name.clone(),
                // 소스 경로·`get_path`와 같은 키가 되도록 `\`를 `/`로 바꾼다. 다르면 사용자가 고른 파일을 못 찾는다.
                path: skin_dir
                    .join(file.path.replace('\\', "/"))
                    .to_string_lossy()
                    .into_owned(),
                default_name: file.def.clone(),
            })
            .collect(),
        custom_offsets,
    }
}

/// 사용자 설정을 적용한 스킨 설정값.
pub(crate) struct Selection {
    /// 커스텀 옵션 op → 켜짐.
    pub(crate) custom_ops: BTreeMap<i32, bool>,
    /// 옵션 이름 → 고른 op(`skin_config.option`).
    pub(crate) option_by_name: Vec<(String, i32)>,
    /// 커스텀 파일 이름 → 고른 실제 파일(`skin_config.file_path`).
    pub(crate) files: Vec<(String, Option<PathBuf>)>,
    /// 커스텀 파일 패턴(절대 경로, 소문자) → 고른 이름. `get_path`가 쓴다.
    pub(crate) file_choices: Vec<(String, Option<String>)>,
    pub(crate) offsets: OffsetTable,
    /// 오프셋 이름 → 값(`skin_config.offset`).
    pub(crate) offset_by_name: Vec<(String, SkinOffset)>,
    pub(crate) offset_by_id: BTreeMap<i32, SkinOffset>,
}

/// 고르지 않은 옵션은 헤더의 `def` 항목, 그것도 없으면 첫 항목이다(beatoraja `SkinConfig` 기본값).
pub(crate) fn select(doc: &HeaderDoc, header: &SkinHeader, settings: &SkinSettings) -> Selection {
    let mut custom_ops = BTreeMap::new();
    let mut option_by_name = Vec::new();
    for property in &doc.property {
        let default_index = property
            .def
            .as_ref()
            .and_then(|def| property.items.iter().position(|item| &item.name == def))
            .unwrap_or(0);
        let selected = settings
            .option_choices
            .get(&property.name)
            .copied()
            .filter(|index| *index < property.items.len())
            .unwrap_or(default_index);
        for (index, item) in property.items.iter().enumerate() {
            let on = custom_ops.entry(item.op).or_insert(false);
            *on |= index == selected;
        }
        if let Some(item) = property.items.get(selected) {
            option_by_name.push((property.name.clone(), item.op));
        }
    }

    let mut files = Vec::new();
    let mut file_choices = Vec::new();
    for file in &header.custom_files {
        let choice = settings
            .file_choices
            .get(&file.title)
            .cloned()
            .or_else(|| file.default_name.clone());
        let resolved = prismic_skin::resolve_skin_file(Path::new(&file.path), choice.as_deref());
        files.push((file.title.clone(), resolved));
        file_choices.push((file.path.to_lowercase(), choice));
    }

    let mut offsets = OffsetTable::default();
    let mut offset_by_name = Vec::new();
    let mut offset_by_id = BTreeMap::new();
    for offset in &header.custom_offsets {
        let value = settings
            .offsets
            .get(&offset.title)
            .copied()
            .unwrap_or_default()
            .masked(offset.allowed);
        offsets.set(offset.id, value);
        offset_by_name.push((offset.title.clone(), value));
        offset_by_id.insert(offset.id, value);
    }
    Selection {
        custom_ops,
        option_by_name,
        files,
        file_choices,
        offsets,
        offset_by_name,
        offset_by_id,
    }
}
