use std::path::{Path, PathBuf};

use prismic_skin::{
    CustomOption, SEVEN_KEY_PLAY_SKIN_TYPE, custom_file_candidates, read_skin_header,
};

const SKIN_EXTENSION: &str = "lr2skin";

/// `Skins` 폴더에서 찾은 7K 플레이 스킨.
#[derive(Debug, Clone)]
pub(crate) struct SkinEntry {
    /// `Skins` 폴더 기준 상대 경로. 설정 파일에 이 값을 저장한다.
    pub relative_path: PathBuf,
    pub title: String,
    pub maker: String,
    pub custom_options: Vec<CustomOption>,
    pub custom_files: Vec<CustomFileEntry>,
}

#[derive(Debug, Clone)]
pub(crate) struct CustomFileEntry {
    pub title: String,
    /// 확장자를 뺀 파일 이름. 비어 있으면 고를 파일이 없다.
    pub candidates: Vec<String>,
    pub default_name: Option<String>,
}

/// `skins_dir` 아래의 `.lr2skin`을 모두 찾아 7K 플레이 스킨만 상대 경로 순으로 돌려준다.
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
    if header.skin_type != SEVEN_KEY_PLAY_SKIN_TYPE {
        return None;
    }
    let custom_files = header
        .custom_files
        .iter()
        .map(|file| CustomFileEntry {
            title: file.title.clone(),
            candidates: custom_file_candidates(file, skins_dir),
            default_name: file.default_name.clone(),
        })
        .collect();
    Some(SkinEntry {
        relative_path: path.strip_prefix(skins_dir).unwrap_or(path).to_path_buf(),
        title: header.title,
        maker: header.maker,
        custom_options: header.custom_options,
        custom_files,
    })
}
