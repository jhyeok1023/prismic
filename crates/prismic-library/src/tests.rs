use std::path::{Path, PathBuf};

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "prismic-library-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn chart_text(title: &str, difficulty: u8, level: u8) -> String {
    format!(
        "#PLAYER 1\n#TITLE {title}\n#ARTIST someone\n#BPM 150\n#DIFFICULTY {difficulty}\n#PLAYLEVEL {level}\n#WAV01 a.wav\n#00111:0101\n"
    )
}

/// 2P 쪽(21 채널)에만 노트가 있어 7K SP로 칠 노트가 없다.
const DOUBLE_ONLY_CHART: &str = "#PLAYER 3\n#TITLE dp\n#BPM 120\n#WAV01 a.wav\n#00121:01\n";
/// 1P·2P 양쪽에 노트가 있는 DP 차트. 7K SP만 받으므로 목록에서 뺀다.
const DOUBLE_CHART: &str = "#PLAYER 3\n#TITLE dp\n#BPM 120\n#WAV01 a.wav\n#00111:01\n#00121:01\n";

fn names(paths: &[PathBuf], root: &Path) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            path.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

#[test]
fn collects_chart_files_recursively_in_path_order() {
    let dir = TempDir::new("collect");
    dir.write("b/song.BME", "");
    dir.write("a/deep/x.bml", "");
    dir.write("a/y.bms", "");
    dir.write("a/readme.txt", "");
    dir.write("a/z.bmson", "");
    let paths = collect_chart_paths(&[dir.0.clone(), dir.0.join("missing")]);
    assert_eq!(
        names(&paths, &dir.0),
        ["a/deep/x.bml", "a/y.bms", "b/song.BME"]
    );
}

#[test]
fn scan_skips_charts_without_7k_notes_and_reports_progress() {
    let dir = TempDir::new("scan");
    let good = dir.write("s/hyper.bme", &chart_text("Song", 3, 10));
    let double_only = dir.write("s/dp.bme", DOUBLE_ONLY_CHART);
    let double = dir.write("s/dp7.bme", DOUBLE_CHART);
    let paths = vec![double_only, double, good.clone()];
    let mut seen = Vec::new();
    let result = scan(&paths, |progress| {
        seen.push((progress.index, progress.total));
    });
    assert_eq!(seen, [(0, 3), (1, 3), (2, 3)]);
    assert_eq!(result.skipped, 2);
    assert_eq!(result.charts.len(), 1);
    let entry = &result.charts[0];
    assert_eq!(entry.path, good);
    assert_eq!(entry.title, "Song");
    assert_eq!(entry.artist.as_deref(), Some("someone"));
    assert_eq!(entry.difficulty, Difficulty::Hyper);
    assert_eq!(entry.play_level, Some(10));
}

#[test]
fn missing_title_falls_back_to_file_name() {
    let dir = TempDir::new("untitled");
    let path = dir.write("s/untitled.bms", "#BPM 120\n#WAV01 a.wav\n#00111:01\n");
    let result = scan(&[path], |_| {});
    assert_eq!(result.charts[0].title, "untitled");
    assert_eq!(result.charts[0].difficulty, Difficulty::Unknown);
}

fn entry(path: &str, title: &str, difficulty: Difficulty, level: u8) -> ChartEntry {
    ChartEntry {
        path: PathBuf::from(path),
        title: title.to_owned(),
        subtitle: None,
        artist: None,
        sub_artist: None,
        genre: None,
        play_level: Some(level),
        difficulty,
        initial_bpm: 120.0,
        stage_file: None,
        banner: None,
        preview: None,
        sha256: [0; 32],
    }
}

#[test]
fn groups_by_folder_and_sorts_songs_and_charts() {
    let songs = group_into_songs(vec![
        entry("/b/another.bms", "beta [A]", Difficulty::Another, 12),
        entry("/a/x.bms", "Zeta", Difficulty::Normal, 5),
        entry("/b/hyper.bms", "beta", Difficulty::Hyper, 9),
        entry("/b/unknown.bms", "beta ?", Difficulty::Unknown, 1),
        entry("/b/normal.bms", "beta [N]", Difficulty::Normal, 4),
    ]);
    let titles: Vec<_> = songs.iter().map(|song| song.title.as_str()).collect();
    assert_eq!(titles, ["beta [N]", "Zeta"]);
    let difficulties: Vec<_> = songs[0].charts.iter().map(|c| c.difficulty).collect();
    assert_eq!(
        difficulties,
        [
            Difficulty::Normal,
            Difficulty::Hyper,
            Difficulty::Another,
            Difficulty::Unknown
        ]
    );
    assert_eq!(songs[0].folder, PathBuf::from("/b"));
}

#[test]
fn difficulty_labels_follow_bms_values() {
    let labels: Vec<_> = (0..=6)
        .map(|value| Difficulty::from_bms(Some(value)).label())
        .collect();
    assert_eq!(
        labels,
        [
            "?",
            "BEGINNER",
            "NORMAL",
            "HYPER",
            "ANOTHER",
            "LEGGENDARIA",
            "?"
        ]
    );
}
