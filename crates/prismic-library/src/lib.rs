#![forbid(unsafe_code)]

//! 설정의 BMS 폴더를 훑어 곡 목록을 만든다. 폴더 하나가 곡 하나다. SDL에 의존하지 않는다.

use std::collections::{BTreeMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

pub use prismic_bms::SpeedChange;
use prismic_bms::{LibraryChart, load_library_chart};

mod details;

pub use details::{
    ChartDetails, NOTE_TYPE_COUNT, NOTE_TYPE_KEY, NOTE_TYPE_KEY_LN_BODY, NOTE_TYPE_KEY_LN_END,
    NOTE_TYPE_MINE, NOTE_TYPE_SCRATCH, NOTE_TYPE_SCRATCH_LN_BODY, NOTE_TYPE_SCRATCH_LN_END,
    NoteCounts, NoteTypeColumn, bpm_range, note_distribution_column_count, note_types_per_second,
    song_length_ns,
};

const CHART_EXTENSIONS: [&str; 4] = ["bms", "bme", "bml", "bmson"];
/// 목록용 로드의 `#RANDOM` 시드. 고정해서 `#RANDOM` 차트도 실행할 때마다 같은 분기를 보여준다.
/// 링크 순환은 방문 기록으로 막으므로 이 값은 비정상적으로 깊은 폴더에 대한 보조 장치다.
const MAX_FOLDER_DEPTH: usize = 32;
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
    /// 이 차트까지 읽기를 마친 차트 수 − 1. 여러 스레드가 읽으므로 `path`의 순서와는 상관없다.
    pub index: usize,
    pub total: usize,
    pub path: &'a Path,
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub charts: Vec<ChartEntry>,
    /// 읽지 못했거나 7K SP 차트가 아닌(1P 노트 채널이 없거나, 2P 노트 채널이 있거나,
    /// 1P 건반 6·7번에 노트가 없는 5K) 파일 수.
    pub skipped: usize,
}

/// `folders` 아래의 차트 파일을 재귀로 찾는다. 확장자는 대소문자를 가리지 않는다.
/// 결과는 경로순이다. 읽지 못하는 폴더는 경고하고 건너뛴다. 일반 파일이 아닌 항목(FIFO, 소켓, 장치)은 뺀다.
/// 같은 폴더(`dev`, `inode`)는 먼저 만난 경로 하나로만 훑고, 폴더는 설정 순서와 이름순으로 돈다.
pub fn collect_chart_paths(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut visited = HashSet::new();
    for folder in folders {
        walk_chart_folder(folder, 0, &mut visited, &mut paths);
    }
    paths.sort();
    paths.dedup();
    paths
}

fn walk_chart_folder(
    dir: &Path,
    depth: usize,
    visited: &mut HashSet<(u64, u64)>,
    paths: &mut Vec<PathBuf>,
) {
    if depth > MAX_FOLDER_DEPTH {
        log::warn!(
            "{}: 폴더가 {MAX_FOLDER_DEPTH}단계보다 깊어 건너뜁니다",
            dir.display()
        );
        return;
    }
    // 링크가 순환하면 같은 폴더가 경로만 바꿔 가며 끝없이 나오므로 폴더마다 한 번만 훑는다.
    // 같은 곡 폴더가 링크 이름으로도 실제 이름으로도 보일 때 곡이 중복되는 것도 막는다.
    if let Ok(metadata) = std::fs::metadata(dir)
        && !visited.insert((metadata.dev(), metadata.ino()))
    {
        log::debug!("{}: 이미 훑은 폴더라 건너뜁니다", dir.display());
        return;
    }
    let mut entries: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.flatten().map(|entry| entry.path()).collect(),
        Err(error) => {
            log::warn!("{}: {error}", dir.display());
            return;
        }
    };
    entries.sort();
    for path in entries {
        // 심볼릭 링크 폴더·파일도 따라간다(곡 폴더를 링크로 모아 두는 경우가 있다).
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            walk_chart_folder(&path, depth + 1, visited, paths);
        } else if metadata.is_file() && is_chart_file(&path) {
            paths.push(path);
        }
    }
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

/// 차트를 전부 읽어 목록 정보를 모은다. 차트 하나를 읽을 때마다 부르는 스레드에서 `on_progress`를 부른다.
/// `charts`는 `paths` 순서다. `#RANDOM` 차트는 고정 시드로 뽑은 분기 하나의 정보다.
pub fn scan(paths: &[PathBuf], mut on_progress: impl FnMut(ScanProgress<'_>)) -> ScanResult {
    // 스캔 중에도 부팅 화면을 그려야 하므로 렌더 스레드 몫으로 코어 하나를 남긴다.
    let worker_count = std::thread::available_parallelism()
        .map_or(1, |count| count.get().saturating_sub(1))
        .min(paths.len())
        .max(1);
    let next_index = AtomicUsize::new(0);
    let mut slots: Vec<Option<ChartEntry>> = paths.iter().map(|_| None).collect();
    let mut skipped = 0;
    std::thread::scope(|scope| {
        let (sender, finished) = mpsc::channel();
        for _ in 0..worker_count {
            let sender = sender.clone();
            let next_index = &next_index;
            scope.spawn(move || {
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(index) else {
                        break;
                    };
                    // 내려받은 차트 하나가 파서를 패닉시켜도 부팅 전체가 막히면 안 되므로 그 차트만 건너뛴다.
                    // 클로저는 `path`를 읽기만 하고 소유한 결과를 돌려주므로 unwind 후 깨진 상태가 남지 않는다.
                    let loaded = panic::catch_unwind(AssertUnwindSafe(|| {
                        load_library_chart(path, LIBRARY_RANDOM_SEED)
                    }));
                    let entry = match loaded {
                        Ok(Ok(chart)) => Some(entry_of(path, chart)),
                        Ok(Err(error)) => {
                            log::debug!("{}: {error}", path.display());
                            None
                        }
                        Err(payload) => {
                            let message = payload
                                .downcast_ref::<&str>()
                                .copied()
                                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                                .unwrap_or("unknown panic");
                            log::warn!(
                                "{}: chart loading panicked; skipping it: {message}",
                                path.display()
                            );
                            None
                        }
                    };
                    if sender.send((index, entry)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for (done, (index, entry)) in finished.iter().enumerate() {
            on_progress(ScanProgress {
                index: done,
                total: paths.len(),
                path: &paths[index],
            });
            match entry {
                Some(entry) => slots[index] = Some(entry),
                None => skipped += 1,
            }
        }
    });
    ScanResult {
        charts: slots.into_iter().flatten().collect(),
        skipped,
    }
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
