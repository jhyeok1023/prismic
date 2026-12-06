//! 곡 선택 최상위의 폴더 바와 폴더 안의 곡 바 목록(ADR 0021).

use std::path::{Path, PathBuf};

use prismic_library::{ChartEntry, Song};
use prismic_record::{BestRecord, BestRecords, ClearLamp};
use prismic_skin::{BAR_LAMP_KIND_COUNT, BAR_LAMP_NO_PLAY, BAR_RANK_KIND_COUNT};

use crate::select_skin::bar_lamp;

/// IIDX 30 선곡 화면처럼 램프 폴더는 높은 램프부터 놓는다.
/// https://p.eagate.573.jp/game/2dx/30/howto/new/04.html
const LAMP_FOLDER_ORDER: [ClearLamp; 4] = [
    ClearLamp::FullCombo,
    ClearLamp::Clear,
    ClearLamp::Failed,
    ClearLamp::NoPlay,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderKind {
    /// `config.bms.folders`의 인덱스.
    Root(usize),
    AllSongs,
    Level(u8),
    Lamp(ClearLamp),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Folder {
    pub kind: FolderKind,
    pub title: String,
    /// 폴더 안 차트의 LR2 램프 번호별 수. 차트 하나를 한 번 센다(곡 단위가 아니다).
    pub lamp_counts: [u32; BAR_LAMP_KIND_COUNT],
    /// 폴더 안 차트의 스코어 랭크 칸(`rank_cell`)별 수.
    pub rank_counts: [u32; BAR_RANK_KIND_COUNT],
}

impl Folder {
    fn new(kind: FolderKind, title: String) -> Self {
        Self {
            kind,
            title,
            lamp_counts: [0; BAR_LAMP_KIND_COUNT],
            rank_counts: [0; BAR_RANK_KIND_COUNT],
        }
    }

    /// 폴더 바 램프: 안에 든 차트 중 가장 낮은 램프다. 안 친 차트가 하나라도 있으면 NO PLAY다.
    /// beatoraja `DirectoryBar.getLamp`와 같다.
    pub fn lamp(&self) -> usize {
        self.lamp_counts
            .iter()
            .position(|&count| count > 0)
            .unwrap_or(BAR_LAMP_NO_PLAY)
    }
}

/// 열린 폴더 안의 곡 바 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FolderEntry {
    /// `Select::songs`의 인덱스.
    pub song: usize,
    /// 이 폴더에서 고를 수 있는 `Song::charts`의 인덱스. 비어 있지 않고 오름차순이다.
    pub charts: Vec<usize>,
}

/// 곡마다 그 곡이 들어 있는 설정 루트의 인덱스.
pub(crate) fn song_roots(songs: &[Song], roots: &[PathBuf]) -> Vec<Option<usize>> {
    songs
        .iter()
        .map(|song| prismic_library::root_index(&song.folder, roots))
        .collect()
}

/// 최상위 폴더 바 목록. 램프 수는 비어 있으므로 `refresh_lamp_counts`로 채운다.
pub(crate) fn build_folders(
    songs: &[Song],
    song_roots: &[Option<usize>],
    roots: &[PathBuf],
) -> Vec<Folder> {
    let mut folders: Vec<Folder> = roots
        .iter()
        .enumerate()
        .filter(|(index, _)| song_roots.contains(&Some(*index)))
        .map(|(index, root)| Folder::new(FolderKind::Root(index), root_title(root)))
        .collect();
    folders.push(Folder::new(FolderKind::AllSongs, "ALL SONGS".to_owned()));
    let mut levels: Vec<u8> = songs
        .iter()
        .flat_map(|song| song.charts.iter().filter_map(|chart| chart.play_level))
        .collect();
    levels.sort_unstable();
    levels.dedup();
    folders.extend(
        levels
            .into_iter()
            .map(|level| Folder::new(FolderKind::Level(level), format!("LEVEL {level}"))),
    );
    folders.extend(
        LAMP_FOLDER_ORDER
            .into_iter()
            .map(|lamp| Folder::new(FolderKind::Lamp(lamp), lamp_title(lamp).to_owned())),
    );
    folders
}

fn root_title(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

fn lamp_title(lamp: ClearLamp) -> &'static str {
    match lamp {
        ClearLamp::NoPlay => "NO PLAY",
        ClearLamp::Failed => "FAILED",
        ClearLamp::Clear => "CLEAR",
        ClearLamp::FullCombo => "FULL COMBO",
    }
}

/// 스코어 랭크 분포 칸: EX 점수율을 27등분한 칸(27에서 자른다). 기록이 없거나 노트가 없으면 0이다.
/// beatoraja `DirectoryBar.updateFolderStatus`와 같다. IIDX DJ LEVEL 분포 표시의 칸 나누기 자료는 찾지 못했다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/bar/DirectoryBar.java
fn rank_cell(best: Option<&BestRecord>) -> usize {
    let Some(best) = best.filter(|best| best.note_count > 0) else {
        return 0;
    };
    let max_ex_score = u64::from(best.note_count) * 2;
    let cell = u64::from(best.ex_score) * (BAR_RANK_KIND_COUNT as u64 - 1) / max_ex_score;
    (cell as usize).min(BAR_RANK_KIND_COUNT - 1)
}

fn chart_lamp(song: &Song, chart: usize, best_records: &BestRecords) -> ClearLamp {
    best_records
        .get(&song.charts[chart].sha256)
        .map_or(ClearLamp::NoPlay, |best| best.lamp)
}

fn contains_chart(
    kind: FolderKind,
    songs: &[Song],
    song_roots: &[Option<usize>],
    best_records: &BestRecords,
    song: usize,
    chart: usize,
) -> bool {
    folder_contains(kind, song_roots[song], &songs[song].charts[chart], || {
        chart_lamp(&songs[song], chart, best_records)
    })
}

/// `lamp`는 램프 폴더일 때만 부른다(기록 조회를 피하려고).
fn folder_contains(
    kind: FolderKind,
    song_root: Option<usize>,
    chart: &ChartEntry,
    lamp: impl FnOnce() -> ClearLamp,
) -> bool {
    match kind {
        FolderKind::Root(root) => song_root == Some(root),
        FolderKind::AllSongs => true,
        FolderKind::Level(level) => chart.play_level == Some(level),
        FolderKind::Lamp(folder_lamp) => lamp() == folder_lamp,
    }
}

/// `kind` 폴더 안의 곡 바를 `out`에 다시 쓴다. 곡 순서는 `songs` 순서다.
pub(crate) fn write_entries(
    kind: FolderKind,
    songs: &[Song],
    song_roots: &[Option<usize>],
    best_records: &BestRecords,
    out: &mut Vec<FolderEntry>,
) {
    out.clear();
    for (song_index, song) in songs.iter().enumerate() {
        let charts: Vec<usize> = (0..song.charts.len())
            .filter(|&chart| {
                contains_chart(kind, songs, song_roots, best_records, song_index, chart)
            })
            .collect();
        if !charts.is_empty() {
            out.push(FolderEntry {
                song: song_index,
                charts,
            });
        }
    }
}

/// 폴더마다 안에 든 차트의 램프 수를 다시 센다.
/// 기록 조회(SHA-256 해시)는 차트마다 한 번만 하고, 폴더 조건은 그 결과로 판단한다.
/// 결과 화면에서 돌아올 때 메인 스레드에서 돌므로 폴더 수 × 차트 수만큼 조회하지 않으려는 것이다.
pub(crate) fn refresh_lamp_counts(
    folders: &mut [Folder],
    songs: &[Song],
    song_roots: &[Option<usize>],
    best_records: &BestRecords,
) {
    for folder in folders.iter_mut() {
        folder.lamp_counts = [0; BAR_LAMP_KIND_COUNT];
        folder.rank_counts = [0; BAR_RANK_KIND_COUNT];
    }
    for (song, root) in songs.iter().zip(song_roots) {
        for chart in &song.charts {
            let best = best_records.get(&chart.sha256);
            let lamp = best.map_or(ClearLamp::NoPlay, |best| best.lamp);
            let lamp_cell = bar_lamp(lamp);
            let rank = rank_cell(best);
            for folder in folders.iter_mut() {
                if folder_contains(folder.kind, *root, chart, || lamp) {
                    folder.lamp_counts[lamp_cell] += 1;
                    folder.rank_counts[rank] += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use prismic_library::{ChartEntry, Difficulty};
    use prismic_record::BestRecord;

    use super::*;

    fn chart(level: Option<u8>, id: u8) -> ChartEntry {
        ChartEntry {
            path: PathBuf::from(format!("c{id}.bms")),
            title: String::new(),
            subtitle: None,
            artist: None,
            sub_artist: None,
            genre: None,
            play_level: level,
            difficulty: Difficulty::Hyper,
            initial_bpm: 120.0,
            stage_file: None,
            banner: None,
            preview: None,
            sha256: [id; 32],
            details: Default::default(),
        }
    }

    fn song(folder: &str, charts: Vec<ChartEntry>) -> Song {
        Song {
            folder: PathBuf::from(folder),
            title: folder.to_owned(),
            artist: None,
            charts,
        }
    }

    fn library() -> (Vec<Song>, Vec<PathBuf>) {
        let songs = vec![
            song("/b/x", vec![chart(Some(7), 1), chart(Some(12), 2)]),
            song("/a/y", vec![chart(Some(7), 3), chart(None, 4)]),
        ];
        let roots = vec![
            PathBuf::from("/a"),
            PathBuf::from("/empty"),
            PathBuf::from("/b"),
        ];
        (songs, roots)
    }

    fn best(lamp: ClearLamp) -> BestRecord {
        BestRecord {
            lamp,
            ex_score: 0,
            ex_score_counts: Default::default(),
            max_combo: 0,
            note_count: 0,
            miss_count: None,
            play_count: 1,
            clear_count: 0,
        }
    }

    #[test]
    fn folders_are_roots_with_songs_then_all_songs_levels_and_lamps() {
        let (songs, roots) = library();
        let song_roots = song_roots(&songs, &roots);
        let titles: Vec<String> = build_folders(&songs, &song_roots, &roots)
            .into_iter()
            .map(|folder| folder.title)
            .collect();
        assert_eq!(
            titles,
            [
                "a",
                "b",
                "ALL SONGS",
                "LEVEL 7",
                "LEVEL 12",
                "FULL COMBO",
                "CLEAR",
                "FAILED",
                "NO PLAY"
            ]
        );
    }

    #[test]
    fn entries_keep_only_matching_charts() {
        let (songs, roots) = library();
        let song_roots = song_roots(&songs, &roots);
        let mut records = BestRecords::new();
        records.insert([2; 32], best(ClearLamp::Clear));
        let mut entries = Vec::new();
        let mut entries_of = |kind| {
            write_entries(kind, &songs, &song_roots, &records, &mut entries);
            entries
                .iter()
                .map(|entry| (entry.song, entry.charts.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(entries_of(FolderKind::Root(0)), [(1, vec![0, 1])]);
        assert_eq!(
            entries_of(FolderKind::Level(7)),
            [(0, vec![0]), (1, vec![0])]
        );
        assert_eq!(
            entries_of(FolderKind::Lamp(ClearLamp::Clear)),
            [(0, vec![1])]
        );
        assert_eq!(
            entries_of(FolderKind::Lamp(ClearLamp::NoPlay)),
            [(0, vec![0]), (1, vec![0, 1])]
        );
        assert_eq!(entries_of(FolderKind::Lamp(ClearLamp::FullCombo)), []);
    }

    #[test]
    fn rank_cells_split_the_ex_rate_into_27ths() {
        let scored = |ex_score, note_count| BestRecord {
            ex_score,
            note_count,
            ..best(ClearLamp::Clear)
        };
        assert_eq!(rank_cell(None), 0);
        assert_eq!(rank_cell(Some(&scored(10, 0))), 0);
        // 최대 EX 200. 100/200 × 27 = 13.5 → 13, 만점은 27.
        assert_eq!(rank_cell(Some(&scored(100, 100))), 13);
        assert_eq!(rank_cell(Some(&scored(200, 100))), 27);
        // 기록의 노트 수가 차트와 달라도 27을 넘지 않는다.
        assert_eq!(rank_cell(Some(&scored(300, 100))), 27);

        let (songs, roots) = library();
        let song_roots = song_roots(&songs, &roots);
        let mut folders = build_folders(&songs, &song_roots, &roots);
        let mut records = BestRecords::new();
        records.insert([1; 32], scored(200, 100));
        refresh_lamp_counts(&mut folders, &songs, &song_roots, &records);
        let all = &folders[2];
        assert_eq!(all.rank_counts[27], 1);
        assert_eq!(
            all.rank_counts.iter().sum::<u32>(),
            all.lamp_counts.iter().sum::<u32>()
        );
    }

    #[test]
    fn lamp_counts_count_each_chart_and_folder_lamp_is_the_lowest() {
        let (songs, roots) = library();
        let song_roots = song_roots(&songs, &roots);
        let mut folders = build_folders(&songs, &song_roots, &roots);
        let mut records = BestRecords::new();
        records.insert([1; 32], best(ClearLamp::FullCombo));
        records.insert([2; 32], best(ClearLamp::Clear));
        refresh_lamp_counts(&mut folders, &songs, &song_roots, &records);
        let root_b = &folders[1];
        assert_eq!(root_b.lamp_counts[3], 1);
        assert_eq!(root_b.lamp_counts[6], 1);
        assert_eq!(root_b.lamp_counts.iter().sum::<u32>(), 2);
        assert_eq!(root_b.lamp(), 3);
        let all = &folders[2];
        assert_eq!(all.lamp_counts[BAR_LAMP_NO_PLAY], 2);
        assert_eq!(all.lamp(), BAR_LAMP_NO_PLAY);
        let full_combo = &folders[5];
        assert_eq!(full_combo.lamp_counts.iter().sum::<u32>(), 1);
        assert_eq!(full_combo.lamp(), 6);
    }
}
