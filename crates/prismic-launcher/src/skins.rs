use std::path::{Path, PathBuf};

use prismic_config::Language;

use prismic_skin::{
    CustomOption, DECIDE_SKIN_TYPE, MUSIC_SELECT_SKIN_TYPE, RESULT_SKIN_TYPE,
    SEVEN_KEY_PLAY_SKIN_TYPE, custom_file_candidates, read_skin_header,
};

use crate::i18n::{Text, tr};

const SKIN_EXTENSION: &str = "lr2skin";

/// 스킨 파일 하나가 맡는 게임 화면.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Screen {
    Play,
    Select,
    Decide,
    Result,
}

impl Screen {
    pub const ALL: [Self; 4] = [Self::Play, Self::Select, Self::Decide, Self::Result];

    pub fn label(self, language: Language) -> &'static str {
        tr(
            language,
            match self {
                Self::Play => Text::ScreenPlay,
                Self::Select => Text::ScreenSelect,
                Self::Decide => Text::ScreenDecide,
                Self::Result => Text::ScreenResult,
            },
        )
    }

    fn of_lr2_type(skin_type: i32) -> Option<Self> {
        match skin_type {
            SEVEN_KEY_PLAY_SKIN_TYPE => Some(Self::Play),
            MUSIC_SELECT_SKIN_TYPE => Some(Self::Select),
            DECIDE_SKIN_TYPE => Some(Self::Decide),
            RESULT_SKIN_TYPE => Some(Self::Result),
            _ => None,
        }
    }
}

/// `Skins` 폴더에서 찾은, 게임이 쓰는 화면의 스킨.
#[derive(Debug, Clone)]
pub(crate) struct SkinEntry {
    /// `Skins` 폴더 기준 상대 경로. 설정 파일에 이 값을 저장한다.
    pub relative_path: PathBuf,
    /// `relative_path`의 첫 폴더. `Skins` 바로 아래 파일이면 `None`이다.
    pub theme: Option<String>,
    pub screen: Screen,
    pub title: String,
    pub maker: String,
    pub custom_options: Vec<CustomOption>,
    pub custom_files: Vec<CustomFileEntry>,
    pub custom_offsets: Vec<prismic_skin::CustomOffset>,
}

#[derive(Debug, Clone)]
pub(crate) struct CustomFileEntry {
    pub title: String,
    /// 확장자를 뺀 파일 이름. 비어 있으면 고를 파일이 없다.
    pub candidates: Vec<String>,
    pub default_name: Option<String>,
}

/// `skins_dir` 아래의 `.lr2skin`을 모두 찾아 게임이 쓰는 화면의 스킨만 상대 경로 순으로 돌려준다.
/// 헤더를 읽지 못한 파일은 경고하고 건너뛴다.
pub(crate) fn scan(skins_dir: &Path) -> Vec<SkinEntry> {
    let mut paths = Vec::new();
    collect_skin_files(skins_dir, &mut paths);
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| read_entry(skins_dir, &path))
        .collect()
}

fn collect_skin_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_skin_files(&path, out);
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(SKIN_EXTENSION))
        {
            out.push(path);
        }
    }
}

fn read_entry(skins_dir: &Path, path: &Path) -> Option<SkinEntry> {
    let header = match read_skin_header(path) {
        Ok(header) => header,
        Err(error) => {
            log::warn!("{}: {error}", path.display());
            return None;
        }
    };
    let screen = Screen::of_lr2_type(header.skin_type)?;
    let custom_files = header
        .custom_files
        .iter()
        .map(|file| CustomFileEntry {
            title: file.title.clone(),
            candidates: custom_file_candidates(file, skins_dir),
            default_name: file.default_name.clone(),
        })
        .collect();
    let relative_path = path.strip_prefix(skins_dir).unwrap_or(path).to_path_buf();
    Some(SkinEntry {
        theme: prismic_config::theme_of(&relative_path),
        relative_path,
        screen,
        title: header.title,
        maker: header.maker,
        custom_options: header.custom_options,
        custom_files,
        custom_offsets: header.custom_offsets,
    })
}

/// 스킨이 하나라도 있는 테마를 이름 순으로 돌려준다.
pub(crate) fn themes(skins: &[SkinEntry]) -> Vec<String> {
    let mut themes: Vec<String> = skins.iter().filter_map(|skin| skin.theme.clone()).collect();
    themes.sort();
    themes.dedup();
    themes
}
