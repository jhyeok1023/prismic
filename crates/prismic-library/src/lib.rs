#![forbid(unsafe_code)]

//! 설정의 BMS 폴더를 훑어 곡 목록을 만든다. 폴더 하나가 곡 하나다. SDL에 의존하지 않는다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use prismic_bms::SpeedChange;
use prismic_bms::{LibraryChart, load_library_chart};

mod details;

pub use details::{
    ChartDetails, NOTE_TYPE_COUNT, NOTE_TYPE_KEY, NOTE_TYPE_KEY_LN_BODY, NOTE_TYPE_KEY_LN_END,
    NOTE_TYPE_MINE, NOTE_TYPE_SCRATCH, NOTE_TYPE_SCRATCH_LN_BODY, NOTE_TYPE_SCRATCH_LN_END,
    NoteCounts, NoteTypeColumn, bpm_range, note_types_per_second, song_length_ns,
};

const CHART_EXTENSIONS: [&str; 3] = ["bms", "bme", "bml"];
/// 목록용 로드의 `#RANDOM` 시드. 고정해서 `#RANDOM` 차트도 실행할 때마다 같은 분기를 보여준다.
const LIBRARY_RANDOM_SEED: u64 = 0;

/// 차트 하나의 목록 표시용 정보.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartEntry {
    pub path: PathBuf,
    /// `#TITLE`이 없으면 파일 이름(확장자 제외)이다.
    pub title: String,
    pub subtitle: Option<String>,
    pub artist: Option<String>,
    pub sub_artist: Option<String>,
    pub genre: Option<String>,
    pub play_level: Option<u8>,
    pub difficulty: Difficulty,
    pub initial_bpm: f64,
    /// `#STAGEFILE`. 차트 폴더 기준으로 이은 경로이고, 파일이 있는지는 보지 않았다.
    pub stage_file: Option<PathBuf>,
    /// `#BANNER`. `stage_file`과 같다.
    pub banner: Option<PathBuf>,
    /// `#PREVIEW`. `stage_file`과 같다.
    pub preview: Option<PathBuf>,
    /// 차트 파일의 SHA-256. 플레이 기록의 키다.
    pub sha256: [u8; 32],
    pub details: ChartDetails,
}

/// `#DIFFICULTY` 1~5. 범위 밖이거나 없으면 `Unknown`이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Difficulty {
    Beginner,
    Normal,
    Hyper,
    Another,
    Leggendaria,
    Unknown,
}

impl Difficulty {
    pub fn from_bms(value: Option<u8>) -> Self {
        match value {
            Some(1) => Self::Beginner,
            Some(2) => Self::Normal,
            Some(3) => Self::Hyper,
            Some(4) => Self::Another,
            Some(5) => Self::Leggendaria,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Beginner => "BEGINNER",
            Self::Normal => "NORMAL",
            Self::Hyper => "HYPER",
            Self::Another => "ANOTHER",
            Self::Leggendaria => "LEGGENDARIA",
            Self::Unknown => "?",
        }
    }
}

/// 한 폴더의 차트들. `charts`는 비어 있지 않고 (난이도, 레벨, 경로) 순서다.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub folder: PathBuf,
    pub title: String,
    pub artist: Option<String>,
    pub charts: Vec<ChartEntry>,
}

#[derive(Debug, Clone, Copy)]
pub struct ScanProgress<'a> {
    /// 0부터 센 지금 읽는 차트 번호.
    pub index: usize,
    pub total: usize,
    pub path: &'a Path,
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub charts: Vec<ChartEntry>,
    /// 읽지 못했거나 7K SP 차트가 아닌(1P 노트 채널이 없거나 2P 노트 채널이 있는) 파일 수.
    pub skipped: usize,
}

/// `folders` 아래의 차트 파일을 재귀로 찾는다. 확장자는 대소문자를 가리지 않는다.
/// 결과는 경로순이다. 읽지 못하는 폴더는 경고하고 건너뛴다.
pub fn collect_chart_paths(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut pending: Vec<PathBuf> = folders.to_vec();
    while let Some(dir) = pending.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                log::warn!("{}: {error}", dir.display());
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // 심볼릭 링크 폴더도 따라간다(곡 폴더를 링크로 모아 두는 경우가 있다).
            if path.is_dir() {
                pending.push(path);
            } else if is_chart_file(&path) {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths.dedup();
    paths
}

fn is_chart_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            CHART_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// 차트를 하나씩 전부 읽어 목록 정보를 모은다. 읽기 전에 `on_progress`를 부른다.
/// `#RANDOM` 차트는 고정 시드로 뽑은 분기 하나의 정보다.
pub fn scan(paths: &[PathBuf], mut on_progress: impl FnMut(ScanProgress<'_>)) -> ScanResult {
    let mut result = ScanResult::default();
    for (index, path) in paths.iter().enumerate() {
        on_progress(ScanProgress {
            index,
            total: paths.len(),
            path,
        });
        match load_library_chart(path, LIBRARY_RANDOM_SEED) {
            Ok(chart) => result.charts.push(entry_of(path, chart)),
            Err(error) => {
                log::debug!("{}: {error}", path.display());
                result.skipped += 1;
            }
        }
    }
    result
}

fn entry_of(path: &Path, library: LibraryChart) -> ChartEntry {
    let details = ChartDetails::of(&library.chart, library.has_random);
    let meta = library.chart.meta;
    let title = meta
        .title
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
    ChartEntry {
        path: path.to_path_buf(),
        title,
        subtitle: meta.subtitle,
        artist: meta.artist,
        sub_artist: meta.sub_artist,
        genre: meta.genre,
        play_level: meta.play_level,
        difficulty: Difficulty::from_bms(meta.difficulty),
        initial_bpm: meta.initial_bpm,
        stage_file: meta.stage_file,
        banner: meta.banner,
        preview: meta.preview,
        sha256: meta.sha256,
        details,
    }
}

/// 부모 폴더가 같은 차트를 곡 하나로 묶는다. 곡 제목·아티스트는 정렬한 첫 차트의 것이고,
/// 곡은 제목(대소문자 무시), 폴더 순서다.
pub fn group_into_songs(charts: Vec<ChartEntry>) -> Vec<Song> {
    let mut by_folder: BTreeMap<PathBuf, Vec<ChartEntry>> = BTreeMap::new();
    for chart in charts {
        let folder = chart
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        by_folder.entry(folder).or_default().push(chart);
    }
    let mut songs: Vec<Song> = by_folder
        .into_iter()
        .map(|(folder, mut charts)| {
            charts.sort_by(|a, b| {
                (a.difficulty, a.play_level, &a.path).cmp(&(b.difficulty, b.play_level, &b.path))
            });
            Song {
                folder,
                title: charts[0].title.clone(),
                artist: charts[0].artist.clone(),
                charts,
            }
        })
        .collect();
    songs.sort_by_cached_key(|song| (song.title.to_lowercase(), song.folder.clone()));
    songs
}

/// `folder`가 들어 있는 `roots`의 인덱스. 여러 루트에 들어 있으면 가장 깊은 루트다.
/// 경로는 문자열이 아니라 경로 구성 요소로 비교하고, 정규화(심볼릭 링크 풀기 등)는 하지 않는다.
pub fn root_index(folder: &Path, roots: &[PathBuf]) -> Option<usize> {
    roots
        .iter()
        .enumerate()
        .filter(|(_, root)| folder.starts_with(root))
        .max_by_key(|(_, root)| root.components().count())
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests;
