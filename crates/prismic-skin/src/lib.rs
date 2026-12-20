#![forbid(unsafe_code)]

mod assembler;
mod condition;
mod csv;
mod element;
mod header;
mod image;
mod lr2font;
pub mod ops;
mod path;
mod play;
pub mod pskin_map;
mod select;
mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use assembler::SkinVideo;
pub use element::{DRAW_TABLE_MAX_OPS, Destination, DrawTable, Element, Source, StretchType};
pub use header::{
    CustomFile, CustomOffset, CustomOption, OFFSET_AXIS_COUNT, OFFSET_HIDDEN_COVER, OFFSET_ID_MAX,
    OFFSET_JUDGE_1P, OFFSET_LANECOVER, OFFSET_LIFT, OFFSET_NOTES_1P, OFFSET_SCRATCHANGLE_1P,
    OffsetTable, SkinHeader, SkinOffset, SkinResolution,
};
pub use image::{SkinImage, SkinImageCache};
pub use lr2font::{Glyph, Lr2Font};
pub use play::{
    BgaArea, ComboNumber, GrooveGauge, HiddenCover, JUDGMENT_KIND_COUNT, LANE_COUNT, LaneSprites,
    NowJudge, NumberAlign, PlaySkin, SceneTimes, SkinObject, Slider, SliderDirection,
    TIMING_COLOR_CENTER, TIMING_COLOR_COUNT, TIMING_COLOR_LINE, TIMING_COLOR_PGREAT, TimingChart,
};
pub use select::{
    BAR_BODY_FOLDER, BAR_BODY_KIND_COUNT, BAR_BODY_SONG, BAR_LABEL_KIND_COUNT, BAR_LAMP_KIND_COUNT,
    BAR_LAMP_NO_PLAY, BAR_LEVEL_KIND_COUNT, BAR_RANK_KIND_COUNT, BAR_SLOT_COUNT, BAR_TITLE_FOLDER,
    BAR_TITLE_KIND_COUNT, BAR_TITLE_NORMAL, BAR_TITLE_SONG, BPM_CHART_COLOR_COUNT,
    BPM_CHART_COLOR_MAIN, BPM_CHART_COLOR_MAX, BPM_CHART_COLOR_MIN, BPM_CHART_COLOR_OTHER,
    BPM_CHART_COLOR_STOP, BPM_CHART_COLOR_TRANSITION, BarGraph, BarGraphDirection, BarGraphKind,
    BarSkin, BarSlot, BpmChart, GaugeChart, ImageIndex, ImageSet, NoteChart, NoteChartKind,
    NumberElement, NumberPadding, SelectObject, SelectSkin, SystemImage, SystemImageSlot,
    TextAlign, TextElement, Track,
};

/// LR2 `#INFORMATION`에서 7K 플레이 스킨을 뜻하는 종류 번호(`SkinHeader::skin_type`).
pub const SEVEN_KEY_PLAY_SKIN_TYPE: i32 = 0;
/// LR2 `#INFORMATION`에서 곡 선택 스킨을 뜻하는 종류 번호(`SkinHeader::skin_type`).
pub const MUSIC_SELECT_SKIN_TYPE: i32 = 5;
/// LR2 `#INFORMATION`에서 결정 화면 스킨을 뜻하는 종류 번호(`SkinHeader::skin_type`).
pub const DECIDE_SKIN_TYPE: i32 = 6;
/// LR2 `#INFORMATION`에서 결과 화면 스킨을 뜻하는 종류 번호(`SkinHeader::skin_type`).
pub const RESULT_SKIN_TYPE: i32 = 7;

#[derive(Debug)]
pub enum SkinError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    IncludeCycle(PathBuf),
    IncludeTooDeep(PathBuf),
    /// 실행된 `#INCLUDE` 횟수나 펼친 총 줄 수가 한도를 넘었다.
    IncludeLimit(PathBuf),
    WrongSkinType {
        expected: i32,
        found: i32,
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
            Self::IncludeLimit(path) => {
                write!(
                    f,
                    "#INCLUDE count or total lines over limit at {}",
                    path.display()
                )
            }
            Self::WrongSkinType { expected, found } => {
                write!(f, "#INFORMATION type is {found}, expected {expected}")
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
    /// `CustomOffset::title` → 값. 없으면 0이고, `CustomOffset::allowed`가 거짓인 축은 0으로 만든다.
    pub offsets: BTreeMap<String, SkinOffset>,
    /// 있으면 스킨 헤더의 `#RESOLUTION`보다 우선한다.
    pub resolution_override: Option<SkinResolution>,
}

/// 로드 시점에 참인 LR2 시스템 op(커스텀 옵션이 아닌 op). 여기 없는 op는 거짓으로 본다.
/// `#IF`와 DST 그리기 조건에 쓴다. 플레이 중에 바뀌는 op(`ops` 모듈)는 여기서 보지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemOps {
    pub enabled: BTreeSet<i32>,
    /// 거짓인 줄 아는 op. 거짓으로 보는 것은 목록에 없는 op와 같지만 모르는 op 경고를 남기지 않는다.
    pub disabled: BTreeSet<i32>,
}

/// `.lr2skin` 파일의 헤더만 읽는다. `#INCLUDE`는 따라가지 않는다.
///
/// # Errors
///
/// 파일을 읽지 못하면 `SkinError::Io`.
pub fn read_skin_header(skin_path: &Path) -> Result<SkinHeader, SkinError> {
    let bytes = text::read_skin_text_file(skin_path).map_err(|source| SkinError::Io {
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

/// `paths`를 여러 스레드로 디코딩한다(PNG, `.cim`). 결과는 `paths` 순서이고, 읽지 못한 파일은 경고를 남기고 `None`이다.
/// LR2가 아닌 스킨 로더(`prismic-luaskin`)가 쓴다.
pub fn load_skin_images(paths: &[PathBuf]) -> Vec<Option<SkinImage>> {
    paths
        .iter()
        .zip(image::load_images_in_parallel(paths))
        .map(|(path, result)| match result {
            Ok(image) => Some(image),
            Err(error) => {
                log::warn!("failed to load skin image {}: {error}", path.display());
                None
            }
        })
        .collect()
}

/// 스킨 이미지 파일 하나를 읽는다. 읽지 못하면 경고를 남기고 `None`.
pub fn load_skin_image(path: &Path) -> Option<SkinImage> {
    image::load_image(path)
        .map_err(|error| log::warn!("failed to load skin image {}: {error}", path.display()))
        .ok()
}

/// `path`를 실제 파일로 바꾼다. 경로 성분 대소문자가 달라도 찾고, 파일 이름의 `*` 와일드카드는
/// `choice`(확장자 뺀 파일 이름이나 `*` 부분, `Random`이면 무시)에 맞는 파일, 없으면 정렬 순서 첫 파일로 바꾼다.
/// `|...|` 구간 규칙은 LR2 경로와 같다.
pub fn resolve_skin_file(path: &Path, choice: Option<&str>) -> Option<PathBuf> {
    let resolver = path::PathResolver {
        skins_root: Path::new("/"),
        file_choices: vec![(
            path::normalize(&path.to_string_lossy()),
            choice.map(str::to_owned),
        )],
    };
    resolver.resolve(&path.to_string_lossy())
}

/// beatoraja가 동영상으로 여는 확장자면 참.
pub fn is_skin_video(path: &Path) -> bool {
    assembler::is_video(path)
}

/// LR2 7K 플레이 스킨을 읽는다. 스킨 속 `LR2files\Theme\...` 경로는 `skins_root` 아래로 바꿔 찾는다.
/// 지원하지 않는 커맨드, 찾지 못한 이미지·`#INCLUDE`, 모르는 op는 `log::warn!`으로 남기고 계속한다.
///
/// # Errors
///
/// 스킨 파일이나 찾은 `#INCLUDE` 파일을 읽지 못하면 `SkinError::Io`, `#INCLUDE`가 순환하거나 너무 깊으면
/// `IncludeCycle`/`IncludeTooDeep`/`IncludeLimit`, 7K 플레이 스킨이 아니면 `WrongSkinType`.
pub fn load_play_skin(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<PlaySkin, SkinError> {
    load_play_skin_with(
        skin_path,
        skins_root,
        settings,
        system_ops,
        PlaySkinLoad::default(),
    )
}

/// 플레이 스킨 이미지를 읽는 방식. 기본값은 캐시 없이 모든 폰트 텍스처를 읽는다.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlaySkinLoad<'a> {
    /// 여기 있는 이미지는 디코딩하지 않고 픽셀을 공유한다. 없는 이미지는 여러 스레드로 디코딩한다.
    pub image_cache: Option<&'a SkinImageCache>,
    /// 있으면 `#LR2FONT` 텍스처 중 이 글자가 든 것만 읽는다. 다른 글자는 폰트에서 빠진다(그리면 시스템 폰트로 그린다).
    pub font_chars: Option<&'a BTreeSet<char>>,
}

/// `load_play_skin`과 같고 이미지 읽는 방식을 고른다.
///
/// # Errors
///
/// `load_play_skin`과 같다.
pub fn load_play_skin_with(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    load: PlaySkinLoad<'_>,
) -> Result<PlaySkin, SkinError> {
    let prepared = prepare(
        skin_path,
        skins_root,
        settings,
        system_ops,
        SEVEN_KEY_PLAY_SKIN_TYPE,
    )?;
    let Prepared {
        header,
        lines,
        resolver,
        mut ops,
        offsets,
    } = prepared;
    let skin = play::assemble(header, &lines, &resolver, &mut ops, offsets, load);
    warn_unknown_ops(&ops);
    Ok(skin)
}

/// 플레이 스킨이 `system_ops`일 때 SRC로 가리키는 이미지와, `font_chars` 글자가 든 `#LR2FONT` 텍스처를
/// 여러 스레드로 디코딩해 캐시로 돌려준다. 읽지 못한 이미지는 넣지 않는다(스킨을 읽을 때 다시 시도하고 경고한다).
///
/// # Errors
///
/// `load_play_skin`과 같다.
pub fn preload_play_skin_images(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    font_chars: Option<&BTreeSet<char>>,
) -> Result<SkinImageCache, SkinError> {
    let Prepared {
        lines, resolver, ..
    } = prepare(
        skin_path,
        skins_root,
        settings,
        system_ops,
        SEVEN_KEY_PLAY_SKIN_TYPE,
    )?;
    let paths = assembler::prefetch_image_paths(&lines, &resolver, font_chars, false);
    let mut cache = SkinImageCache::default();
    for (path, result) in paths.iter().zip(image::load_images_in_parallel(&paths)) {
        if let Ok(image) = result {
            cache.insert(path.clone(), image);
        }
    }
    Ok(cache)
}

/// LR2 곡 선택 스킨을 읽는다. 경로 규칙과 경고는 `load_play_skin`과 같다.
/// 커스텀 옵션이 아닌 op는 그릴 때 평가하도록 남긴다(선택한 곡에 따라 바뀐다).
///
/// # Errors
///
/// `load_play_skin`과 같고, 곡 선택 스킨이 아니면 `WrongSkinType`.
pub fn load_select_skin(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
) -> Result<SelectSkin, SkinError> {
    load_select_like_skin(
        skin_path,
        skins_root,
        settings,
        &SystemOps::default(),
        MUSIC_SELECT_SKIN_TYPE,
    )
}

/// LR2 결정 화면 스킨을 읽는다. 결정 스킨이 쓰는 커맨드(이미지·숫자·글자·시스템 이미지)는 곡 선택 스킨과 같아서
/// 결과도 `SelectSkin`이다(곡 바는 비어 있다). 경로 규칙, 경고, op 평가는 `load_select_skin`과 같다.
///
/// # Errors
///
/// `load_play_skin`과 같고, 결정 화면 스킨이 아니면 `WrongSkinType`.
pub fn load_decide_skin(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
) -> Result<SelectSkin, SkinError> {
    load_select_like_skin(
        skin_path,
        skins_root,
        settings,
        &SystemOps::default(),
        DECIDE_SKIN_TYPE,
    )
}

/// LR2 결과 화면 스킨을 읽는다. 이미지·숫자·글자 커맨드가 곡 선택 스킨과 같아 결과도 `SelectSkin`이다(곡 바는 비어 있다).
/// 경로 규칙과 경고는 `load_select_skin`과 같다.
/// `#IF`는 `system_ops`(클리어 여부 등)로 평가한다. DST 그리기 조건의 커스텀 옵션이 아닌 op는 그릴 때 평가하도록 남긴다.
///
/// # Errors
///
/// `load_play_skin`과 같고, 결과 화면 스킨이 아니면 `WrongSkinType`.
pub fn load_result_skin(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<SelectSkin, SkinError> {
    load_select_like_skin(
        skin_path,
        skins_root,
        settings,
        system_ops,
        RESULT_SKIN_TYPE,
    )
}

fn load_select_like_skin(
    skin_path: &Path,
    skins_root: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    expected_type: i32,
) -> Result<SelectSkin, SkinError> {
    let Prepared {
        header,
        lines,
        resolver,
        mut ops,
        offsets,
    } = prepare(skin_path, skins_root, settings, system_ops, expected_type)?;
    let skin = select::assemble(header, &lines, &resolver, &mut ops, offsets);
    warn_unknown_ops(&ops);
    Ok(skin)
}

struct Prepared<'a> {
    header: SkinHeader,
    lines: Vec<csv::Line>,
    resolver: path::PathResolver<'a>,
    ops: condition::OpTable,
    offsets: OffsetTable,
}

fn prepare<'a>(
    skin_path: &Path,
    skins_root: &'a Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    expected_type: i32,
) -> Result<Prepared<'a>, SkinError> {
    let mut header = read_skin_header(skin_path)?;
    if let Some(resolution) = settings.resolution_override {
        header.resolution = resolution;
    }
    if header.skin_type != expected_type {
        return Err(SkinError::WrongSkinType {
            expected: expected_type,
            found: header.skin_type,
        });
    }

    let mut ops = condition::OpTable {
        custom: BTreeMap::new(),
        system: system_ops.enabled.clone(),
        disabled: system_ops.disabled.clone(),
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

    let mut offsets = OffsetTable::default();
    for offset in &header.custom_offsets {
        let value = settings
            .offsets
            .get(&offset.title)
            .copied()
            .unwrap_or_default();
        offsets.set(offset.id, value.masked(offset.allowed));
    }

    let lines = condition::Expander::new(&mut ops, &resolver).expand_file(skin_path)?;
    Ok(Prepared {
        header,
        lines,
        resolver,
        ops,
        offsets,
    })
}

fn warn_unknown_ops(ops: &condition::OpTable) {
    if !ops.unknown.is_empty() {
        log::warn!("unknown skin ops treated as false: {:?}", ops.unknown);
    }
}

#[cfg(test)]
mod tests;
