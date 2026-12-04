#![forbid(unsafe_code)]

mod condition;
mod csv;
mod element;
mod header;
mod image;
pub mod ops;
mod path;
mod play;
mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use element::{Destination, Element, Source};
pub use header::{CustomFile, CustomOption, SkinHeader, SkinResolution};
pub use image::SkinImage;
pub use play::{
    BgaArea, ComboNumber, GrooveGauge, JUDGMENT_KIND_COUNT, LANE_COUNT, LaneSprites, NowJudge,
    NumberAlign, PlaySkin, SceneTimes, SkinObject,
};

/// LR2 `#INFORMATION`에서 7K 플레이 스킨을 뜻하는 종류 번호(`SkinHeader::skin_type`).
pub const SEVEN_KEY_PLAY_SKIN_TYPE: i32 = 0;

#[derive(Debug)]
pub enum SkinError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    IncludeCycle(PathBuf),
    IncludeTooDeep(PathBuf),
    NotSevenKeyPlaySkin {
        skin_type: i32,
    },
}

impl std::fmt::Display for SkinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "failed to read {}: {source}", path.display()),
            Self::IncludeCycle(path) => write!(f, "#INCLUDE cycle at {}", path.display()),
            Self::IncludeTooDeep(path) => {
                write!(f, "#INCLUDE nested too deep at {}", path.display())
            }
            Self::NotSevenKeyPlaySkin { skin_type } => {
                write!(f, "not a 7K play skin (#INFORMATION type {skin_type})")
            }
        }
    }
}

impl std::error::Error for SkinError {}

/// 사용자가 고른 커스텀 설정. 비어 있으면 스킨 기본값을 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkinSettings {
    /// `CustomOption::title` → `labels` 인덱스. 없으면 첫 라벨.
    pub option_choices: BTreeMap<String, usize>,
    /// `CustomFile::title` → 확장자를 뺀 파일 이름. 없으면 `CustomFile::default_name`.
    pub file_choices: BTreeMap<String, String>,
}

/// 로드 시점에 참인 LR2 시스템 op(커스텀 옵션이 아닌 op). 여기 없는 op는 거짓으로 본다.
/// `#IF`와 DST 그리기 조건에 쓴다. 플레이 중에 바뀌는 op(`ops` 모듈)는 여기서 보지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemOps {
    pub enabled: BTreeSet<i32>,
}

/// `.lr2skin` 파일의 헤더만 읽는다. `#INCLUDE`는 따라가지 않는다.
///
/// # Errors
///
/// 파일을 읽지 못하면 `SkinError::Io`.
pub fn read_skin_header(skin_path: &Path) -> Result<SkinHeader, SkinError> {
    let bytes = std::fs::read(skin_path).map_err(|source| SkinError::Io {
        path: skin_path.to_path_buf(),
        source,
    })?;
    let lines = csv::lex(
        &text::decode_skin_text(&bytes),
        &Rc::new(skin_path.to_path_buf()),
    );
    Ok(header::parse_header(&lines))
}

/// `file`의 와일드카드에 맞는 파일 이름(확장자 뺀 것)을 정렬 순서로 돌려준다.
/// 돌려준 값은 `SkinSettings::file_choices`에 그대로 넣을 수 있다. `skins_root`는 `load_play_skin`과 같다.
pub fn custom_file_candidates(file: &CustomFile, skins_root: &Path) -> Vec<String> {
    let resolver = path::PathResolver {
        skins_root,
        file_choices: Vec::new(),
    };
    resolver
        .wildcard_candidates(&file.path)
        .iter()
        .filter_map(|candidate| candidate.file_stem())
        .map(|stem| stem.to_string_lossy().into_owned())
        .collect()
}

/// LR2 7K 플레이 스킨을 읽는다. 스킨 속 `LR2files\Theme\...` 경로는 `skins_root` 아래로 바꿔 찾는다.
/// 지원하지 않는 커맨드, 찾지 못한 이미지·`#INCLUDE`, 모르는 op는 `log::warn!`으로 남기고 계속한다.
///
/// # Errors
///
/// 스킨 파일이나 찾은 `#INCLUDE` 파일을 읽지 못하면 `SkinError::Io`, `#INCLUDE`가 순환하거나 너무 깊으면
/// `IncludeCycle`/`IncludeTooDeep`, 7K 플레이 스킨이 아니면 `NotSevenKeyPlaySkin`.
pub fn load_play_skin(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<PlaySkin, SkinError> {
    let header = read_skin_header(skin_path)?;
    if header.skin_type != SEVEN_KEY_PLAY_SKIN_TYPE {
        return Err(SkinError::NotSevenKeyPlaySkin {
            skin_type: header.skin_type,
        });
    }

    let mut ops = condition::OpTable {
        custom: BTreeMap::new(),
        system: system_ops.enabled.clone(),
        unknown: BTreeSet::new(),
    };
    for option in &header.custom_options {
        let selected = settings
            .option_choices
            .get(&option.title)
            .copied()
            .filter(|index| *index < option.ops.len())
            .unwrap_or(0);
        for (index, op) in option.ops.iter().enumerate() {
            let on = ops.custom.entry(*op).or_insert(false);
            *on |= index == selected;
        }
    }

    let resolver = path::PathResolver {
        skins_root,
        file_choices: header
            .custom_files
            .iter()
            .map(|file| {
                let choice = settings
                    .file_choices
                    .get(&file.title)
                    .cloned()
                    .or_else(|| file.default_name.clone());
                (path::normalize(&file.path), choice)
            })
            .collect(),
    };

    let lines = condition::Expander::new(&mut ops, &resolver).expand_file(skin_path)?;
    let skin = play::assemble(header, &lines, &resolver, &mut ops);
    if !ops.unknown.is_empty() {
        log::warn!("unknown skin ops treated as false: {:?}", ops.unknown);
    }
    Ok(skin)
}

#[cfg(test)]
mod tests;
