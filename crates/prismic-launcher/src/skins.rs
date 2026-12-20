use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use prismic_config::Language;

use prismic_skin::{
    CustomOption, DECIDE_SKIN_TYPE, MUSIC_SELECT_SKIN_TYPE, RESULT_SKIN_TYPE,
    SEVEN_KEY_PLAY_SKIN_TYPE, custom_file_candidates, read_skin_header,
};

use crate::i18n::{Text, tr};

/// LR2 스킨, beatoraja Lua 스킨, 자체 형식 스킨. 형식은 확장자로 구분한다.
const SKIN_EXTENSIONS: [&str; 3] = [
    "lr2skin",
    prismic_luaskin::LUA_SKIN_EXTENSION,
    prismic_skin_loader::NATIVE_SKIN_EXTENSION,
];
/// 링크 순환은 방문 기록으로 막으므로 이 값은 비정상적으로 깊은 폴더에 대한 보조 장치다.
const MAX_FOLDER_DEPTH: usize = 32;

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

/// `skins_dir` 아래의 `.lr2skin`·`.luaskin`을 모두 찾아 게임이 쓰는 화면의 스킨만 상대 경로 순으로 돌려준다.
/// 헤더를 읽지 못한 파일은 경고하고 건너뛴다.
pub(crate) fn scan(skins_dir: &Path) -> Vec<SkinEntry> {
    let mut paths = Vec::new();
    collect_skin_files(skins_dir, 0, &mut HashSet::new(), &mut paths);
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| read_entry(skins_dir, &path))
        .collect()
}

fn collect_skin_files(
    dir: &Path,
    depth: usize,
    visited: &mut HashSet<(u64, u64)>,
    out: &mut Vec<PathBuf>,
) {
    if depth > MAX_FOLDER_DEPTH {
        log::warn!(
            "{}: 폴더가 {MAX_FOLDER_DEPTH}단계보다 깊어 건너뜁니다",
            dir.display()
        );
        return;
    }
    // 링크가 순환하면 같은 폴더가 경로만 바꿔 가며 끝없이 나오므로 폴더마다 한 번만 훑는다.
    if let Ok(metadata) = std::fs::metadata(dir)
        && !visited.insert((metadata.dev(), metadata.ino()))
    {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_skin_files(&path, depth + 1, visited, out);
        } else if path.extension().is_some_and(|extension| {
            SKIN_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        }) {
            out.push(path);
        }
    }
}

fn read_entry(skins_dir: &Path, path: &Path) -> Option<SkinEntry> {
    if prismic_skin_loader::is_native_skin(path) {
        return read_native_entry(skins_dir, path);
    }
    let header = if prismic_luaskin::is_lua_skin(path) {
        prismic_luaskin::read_skin_header(path).map_err(|error| error.to_string())
    } else {
        read_skin_header(path).map_err(|error| error.to_string())
    };
    let header = match header {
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

/// 자체 형식 스킨은 기본 설정으로 컴파일해 옵션·파일·오프셋 선언을 읽는다(이미지는 읽지 않는다).
fn read_native_entry(skins_dir: &Path, path: &Path) -> Option<SkinEntry> {
    use prismic_pskin::model::Screen as NativeScreen;
    let skin = match prismic_skin_loader::compile_native_skin(path, &Default::default()) {
        Ok(skin) => skin,
        Err(error) => {
            log::warn!("{error}");
            return None;
        }
    };
    let screen = match skin.screen {
        NativeScreen::Play => Screen::Play,
        NativeScreen::Select => Screen::Select,
        NativeScreen::Decide => Screen::Decide,
        NativeScreen::Result => Screen::Result,
    };
    let relative_path = path.strip_prefix(skins_dir).unwrap_or(path).to_path_buf();
    Some(SkinEntry {
        theme: prismic_config::theme_of(&relative_path),
        relative_path,
        screen,
        title: skin.title,
        maker: skin.maker,
        custom_options: skin
            .options
            .into_iter()
            .map(|option| CustomOption {
                title: option.title,
                labels: option.labels,
                ops: Vec::new(),
            })
            .collect(),
        custom_files: skin
            .file_options
            .into_iter()
            .map(|file| CustomFileEntry {
                title: file.title,
                candidates: file.candidates,
                default_name: file.chosen,
            })
            .collect(),
        custom_offsets: skin
            .offsets
            .into_iter()
            .map(|offset| prismic_skin::CustomOffset {
                title: offset.title,
                // 자체 형식은 오프셋을 제목으로만 가리킨다. 런처는 번호를 쓰지 않는다.
                id: 0,
                allowed: [
                    offset.axes.x,
                    offset.axes.y,
                    offset.axes.w,
                    offset.axes.h,
                    offset.axes.angle,
                    offset.axes.alpha,
                ],
            })
            .collect(),
    })
}

/// 스킨이 하나라도 있는 테마를 이름 순으로 돌려준다.
pub(crate) fn themes(skins: &[SkinEntry]) -> Vec<String> {
    let mut themes: Vec<String> = skins.iter().filter_map(|skin| skin.theme.clone()).collect();
    themes.sort();
    themes.dedup();
    themes
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn collect_skin_files_survives_symlink_cycles() {
        let root =
            std::env::temp_dir().join(format!("prismic-launcher-skins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/x.lr2skin"), "").unwrap();
        symlink(".", root.join("a/loop1")).unwrap();
        symlink(".", root.join("a/loop2")).unwrap();
        symlink("..", root.join("a/up")).unwrap();
        let mut paths = Vec::new();
        collect_skin_files(&root, 0, &mut HashSet::new(), &mut paths);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(paths.len(), 1);
    }
}
