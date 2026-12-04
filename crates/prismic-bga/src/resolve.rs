use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

// 적힌 파일이 없을 때 같은 이름으로 찾는 확장자. 목록과 순서는 beatoraja를 따른다.
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/bga/BGImageProcessor.java (pic_extension)
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/video/VideoFormat.java
pub(crate) const IMAGE_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "gif", "bmp", "png", "tga"];
pub(crate) const VIDEO_EXTENSIONS: [&str; 9] = [
    "mp4", "m4v", "wmv", "webm", "mpg", "mpeg", "m1v", "m2v", "avi",
];

type LowercaseNameIndex = BTreeMap<String, Vec<OsString>>;

pub(crate) fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|video| video.eq_ignore_ascii_case(extension))
        })
}

/// BGA가 있는 디렉터리의 파일 목록. Windows에서 만든 차트는 대소문자가 다른 파일명을 적는 일이 흔해서,
/// 디렉터리를 한 번 읽어 대소문자를 무시하고 찾는다(`prismic-audio`의 키음 찾기와 같은 방식).
pub(crate) struct DirectoryIndex {
    directories: BTreeMap<PathBuf, LowercaseNameIndex>,
}

impl DirectoryIndex {
    pub(crate) fn build(paths: &[PathBuf]) -> Self {
        let directories: BTreeSet<PathBuf> = paths
            .iter()
            .map(|path| parent_directory(&normalize_separators(path)))
            .collect();
        Self {
            directories: directories
                .into_iter()
                .map(|directory| {
                    let names = list_files(&directory);
                    (directory, names)
                })
                .collect(),
        }
    }

    /// 있는 파일만 우선순위 순서로 돌려준다. 적힌 이름이 먼저이고, 적힌 확장자와 같은 종류(동영상/이미지)의
    /// 다른 확장자가 그다음, 다른 종류의 확장자가 마지막이다(beatoraja `BGAProcessor.setModel`).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/bga/BGAProcessor.java
    pub(crate) fn candidates(&self, path: &Path) -> Vec<PathBuf> {
        let path = normalize_separators(path);
        let directory = parent_directory(&path);
        let (Some(file_name), Some(names)) = (path.file_name(), self.directories.get(&directory))
        else {
            return Vec::new();
        };
        let stem = path.file_stem().unwrap_or(file_name);
        let (first, second): (&[&str], &[&str]) = if is_video_path(&path) {
            (&VIDEO_EXTENSIONS, &IMAGE_EXTENSIONS)
        } else {
            (&IMAGE_EXTENSIONS, &VIDEO_EXTENSIONS)
        };
        let mut wanted_names = vec![file_name.to_os_string()];
        for extension in first.iter().chain(second) {
            let mut name = stem.to_os_string();
            name.push(".");
            name.push(extension);
            wanted_names.push(name);
        }

        let mut candidates = Vec::new();
        for wanted in &wanted_names {
            if let Some(actual) = find_ignoring_case(names, wanted) {
                let candidate = directory.join(actual);
                if !candidates.contains(&candidate) {
                    candidates.push(candidate);
                }
            }
        }
        candidates
    }
}

/// 대소문자만 다른 파일이 여럿이면 정확히 같은 이름, 없으면 정렬상 첫 이름을 고른다.
fn find_ignoring_case<'a>(names: &'a LowercaseNameIndex, wanted: &OsStr) -> Option<&'a OsStr> {
    let matches = names.get(&wanted.to_string_lossy().to_lowercase())?;
    matches
        .iter()
        .find(|actual| actual.as_os_str() == wanted)
        .or(matches.first())
        .map(OsString::as_os_str)
}

fn list_files(directory: &Path) -> LowercaseNameIndex {
    let mut names = LowercaseNameIndex::new();
    let Ok(entries) = std::fs::read_dir(directory) else {
        return names;
    };
    for entry in entries.flatten() {
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name();
        names
            .entry(name.to_string_lossy().to_lowercase())
            .or_default()
            .push(name);
    }
    for same_names in names.values_mut() {
        same_names.sort();
    }
    names
}

fn parent_directory(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(windows)]
fn normalize_separators(path: &Path) -> PathBuf {
    path.to_path_buf()
}

// Windows에서 만든 차트는 하위 폴더 파일을 `#BMP01 bga\a.bmp`처럼 `\`로 적는다.
#[cfg(not(windows))]
fn normalize_separators(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(text) if text.contains('\\') => PathBuf::from(text.replace('\\', "/")),
        _ => path.to_path_buf(),
    }
}
