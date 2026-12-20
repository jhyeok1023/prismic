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
        "#PLAYER 1\n#TITLE {title}\n#ARTIST someone\n#BPM 150\n#DIFFICULTY {difficulty}\n#PLAYLEVEL {level}\n#WAV01 a.wav\n#00111:0101\n#00118:01\n"
    )
}

/// 2P 쪽(21 채널)에만 노트가 있어 7K SP로 칠 노트가 없다.
const DOUBLE_ONLY_CHART: &str = "#PLAYER 3\n#TITLE dp\n#BPM 120\n#WAV01 a.wav\n#00121:01\n";
/// 1P 건반 6·7번(18·19)에 노트가 없는 5K 차트. 7K SP만 받으므로 목록에서 뺀다.
const FIVE_KEY_CHART: &str = "#PLAYER 1\n#TITLE 5k\n#BPM 120\n#WAV01 a.wav\n#00111:01\n#00116:01\n";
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
        ["a/deep/x.bml", "a/y.bms", "a/z.bmson", "b/song.BME"]
    );
}

#[test]
fn self_symlink_does_not_repeat_charts() {
    let dir = TempDir::new("self-link");
    dir.write("s/a.bms", "");
    std::os::unix::fs::symlink(".", dir.0.join("s/loop")).unwrap();
    let paths = collect_chart_paths(std::slice::from_ref(&dir.0));
    assert_eq!(names(&paths, &dir.0), ["s/a.bms"]);
}

#[test]
fn several_symlink_cycles_finish_with_each_chart_once() {
    let dir = TempDir::new("two-links");
    dir.write("s/a.bms", "");
    std::os::unix::fs::symlink(".", dir.0.join("s/a")).unwrap();
    std::os::unix::fs::symlink(".", dir.0.join("s/b")).unwrap();
    std::os::unix::fs::symlink("..", dir.0.join("s/up")).unwrap();
    let paths = collect_chart_paths(std::slice::from_ref(&dir.0));
    assert_eq!(names(&paths, &dir.0), ["s/a.bms"]);
}

#[test]
fn symlinked_song_folder_and_chart_file_are_collected() {
    let dir = TempDir::new("link-song");
    let real = dir.write("elsewhere/song/x.bms", "");
    dir.write("elsewhere/file.bme", "");
    std::fs::create_dir_all(dir.0.join("root")).unwrap();
    std::os::unix::fs::symlink(real.parent().unwrap(), dir.0.join("root/pack")).unwrap();
    std::os::unix::fs::symlink(dir.0.join("elsewhere/file.bme"), dir.0.join("root/y.bme")).unwrap();
    let root = dir.0.join("root");
    let paths = collect_chart_paths(std::slice::from_ref(&root));
    assert_eq!(names(&paths, &root), ["pack/x.bms", "y.bme"]);
}

#[test]
fn alias_of_same_folder_keeps_first_name_in_order() {
    let dir = TempDir::new("alias");
    dir.write("real/x.bms", "");
    std::os::unix::fs::symlink("real", dir.0.join("alias")).unwrap();
    let paths = collect_chart_paths(std::slice::from_ref(&dir.0));
    assert_eq!(names(&paths, &dir.0), ["alias/x.bms"]);
}

#[test]
fn overlapping_roots_collect_each_chart_once() {
    let dir = TempDir::new("overlap");
    dir.write("a/sub/x.bms", "");
    let roots = [dir.0.join("a/sub"), dir.0.clone()];
    let paths = collect_chart_paths(&roots);
    assert_eq!(names(&paths, &dir.0), ["a/sub/x.bms"]);
}

#[test]
fn folders_deeper_than_cap_are_skipped() {
    let dir = TempDir::new("deep");
    let mut relative = String::new();
    for _ in 0..=MAX_FOLDER_DEPTH {
        relative.push_str("d/");
    }
    dir.write(&format!("{relative}x.bms"), "");
    dir.write("top.bms", "");
    let paths = collect_chart_paths(std::slice::from_ref(&dir.0));
    assert_eq!(names(&paths, &dir.0), ["top.bms"]);
}

#[test]
fn non_regular_files_with_chart_extension_are_skipped() {
    let dir = TempDir::new("non-regular");
    dir.write("ok.bms", "");
    let _socket = std::os::unix::net::UnixListener::bind(dir.0.join("sock.bms")).unwrap();
    std::os::unix::fs::symlink("/dev/null", dir.0.join("null.bme")).unwrap();
    let paths = collect_chart_paths(std::slice::from_ref(&dir.0));
    assert_eq!(names(&paths, &dir.0), ["ok.bms"]);
}

#[test]
fn scan_skips_charts_without_7k_notes_and_reports_progress() {
    let dir = TempDir::new("scan");
    let good = dir.write("s/hyper.bme", &chart_text("Song", 3, 10));
    let double_only = dir.write("s/dp.bme", DOUBLE_ONLY_CHART);
    let double = dir.write("s/dp7.bme", DOUBLE_CHART);
    let five_key = dir.write("s/5key.bms", FIVE_KEY_CHART);
    let paths = vec![double_only, double, five_key, good.clone()];
    let mut seen = Vec::new();
    let result = scan(&paths, |progress| {
        seen.push((progress.index, progress.total));
    });
    assert_eq!(seen, [(0, 4), (1, 4), (2, 4), (3, 4)]);
    assert_eq!(result.skipped, 3);
    assert_eq!(result.charts.len(), 1);
    let entry = &result.charts[0];
    assert_eq!(entry.path, good);
    assert_eq!(entry.title, "Song");
    assert_eq!(entry.artist.as_deref(), Some("someone"));
    assert_eq!(entry.difficulty, Difficulty::Hyper);
    assert_eq!(entry.play_level, Some(10));
}

#[test]
fn scan_reads_7k_bmson_and_skips_other_modes() {
    let dir = TempDir::new("scan-bmson");
    let chart = |mode: &str| {
        format!(
            r#"{{"version":"1.0.0","info":{{"title":"Neon","chart_name":"SP HYPER","level":9,
            "init_bpm":130,"mode_hint":"{mode}"}},
            "sound_channels":[{{"name":"a.wav","notes":[{{"x":1,"y":0,"l":0,"c":false}}]}}]}}"#
        )
    };
    let seven = dir.write("s/7.bmson", &chart("beat-7k"));
    let nine = dir.write("s/9.bmson", &chart("popn-9k"));
    let result = scan(&[nine, seven.clone()], |_| {});
    assert_eq!(result.skipped, 1);
    assert_eq!(result.charts.len(), 1);
    let entry = &result.charts[0];
    assert_eq!(entry.path, seven);
    assert_eq!(entry.subtitle.as_deref(), Some("[SP HYPER]"));
    assert_eq!(entry.play_level, Some(9));
}

#[test]
fn scan_keeps_path_order() {
    let dir = TempDir::new("scan-order");
    let paths: Vec<PathBuf> = (0..32)
        .map(|index| {
            dir.write(
                &format!("s{index:02}/c.bme"),
                &chart_text(&format!("Song {index:02}"), 3, 10),
            )
        })
        .collect();
    let result = scan(&paths, |_| {});
    let scanned: Vec<&PathBuf> = result.charts.iter().map(|entry| &entry.path).collect();
    assert_eq!(scanned, paths.iter().collect::<Vec<_>>());
}

#[test]
fn missing_title_falls_back_to_file_name() {
    let dir = TempDir::new("untitled");
    let path = dir.write("s/untitled.bms", "#BPM 120\n#WAV01 a.wav\n#00118:01\n");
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
        details: ChartDetails::default(),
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
fn root_index_picks_the_deepest_root_containing_the_folder() {
    let roots = [
        PathBuf::from("/bms"),
        PathBuf::from("/bms/new"),
        PathBuf::from("/other"),
    ];
    assert_eq!(root_index(Path::new("/bms/old/song"), &roots), Some(0));
    assert_eq!(root_index(Path::new("/bms/new/song"), &roots), Some(1));
    assert_eq!(root_index(Path::new("/other"), &roots), Some(2));
    assert_eq!(root_index(Path::new("/bmsx/song"), &roots), None);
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

fn details(source: &str) -> ChartDetails {
    let chart = prismic_bms::load_chart_with_seed(source.as_bytes(), 0).unwrap();
    ChartDetails::of(&chart, false)
}

#[test]
fn details_count_long_notes_twice_and_split_types() {
    // 120BPM: 한 마디 2초. 건반 2개, 스크래치 1개, 건반 CN 1개(0초~1초), 지뢰 1개.
    let details = details(
        "#BPM 120\n#LNTYPE 1\n#WAV01 a.wav\n#00011:0101\n#00016:01\n#00052:0101\n#000D3:01\n",
    );
    assert_eq!(details.note_count, 5);
    assert_eq!(
        details.note_counts,
        NoteCounts {
            key: 2,
            key_long: 2,
            scratch: 1,
            scratch_long: 0,
            mine: 1,
        }
    );
    assert!(details.has_long_notes);
    assert!(details.has_mines);
    assert!(!details.has_bpm_change);
    assert_eq!(details.length_ns, 1_000_000_000);
    assert_eq!(details.note_types_per_second.len(), 2);
    let first = details.note_types_per_second[0];
    assert_eq!(first[NOTE_TYPE_KEY], 1);
    assert_eq!(first[NOTE_TYPE_SCRATCH], 1);
    assert_eq!(first[NOTE_TYPE_KEY_LN_BODY], 1);
    assert_eq!(first[NOTE_TYPE_MINE], 1);
    let second = details.note_types_per_second[1];
    assert_eq!(second[NOTE_TYPE_KEY], 1);
    assert_eq!(second[NOTE_TYPE_KEY_LN_BODY], 0);
    assert_eq!(second[NOTE_TYPE_KEY_LN_END], 1);
}

#[test]
fn details_main_bpm_is_the_bpm_with_most_notes_and_stops_are_zero_speed() {
    // 마디 0: 120BPM 노트 1개. 마디 1부터 240BPM 노트 4개. 마디 1 처음에 STOP.
    let details = details(
        "#BPM 120\n#STOP01 192\n#WAV01 a.wav\n#00011:01\n#00103:F0\n#00109:01\n#00111:01010101\n",
    );
    assert_eq!(details.min_bpm, 120.0);
    assert_eq!(details.max_bpm, 240.0);
    assert_eq!(details.main_bpm, 240.0);
    assert!(details.has_bpm_change);
    let speeds: Vec<f64> = details.speed_changes.iter().map(|c| c.bpm).collect();
    assert_eq!(speeds, vec![120.0, 0.0, 240.0, 240.0]);
    let times: Vec<i64> = details.speed_changes.iter().map(|c| c.time_ns).collect();
    assert_eq!(times[1], 2_000_000_000);
    assert_eq!(times[3], details.length_ns);
}

#[test]
fn details_density_skips_sparse_seconds() {
    // 120BPM, 한 마디 2초. 0초·1초에 4개씩, 2초에 1개. 노트 9개 / 3열 / 4 = 0이라 모든 열을 센다.
    let details = details("#BPM 120\n#WAV01 a.wav\n#00011:0101010101010101\n#00111:01\n");
    assert_eq!(details.note_types_per_second.len(), 3);
    assert_eq!(details.density_average, 3.0);
}

#[test]
fn note_distribution_stops_at_one_hour_and_piles_later_notes_into_last_column() {
    // 1BPM에서 한 마디는 240초라 마디 30 처음은 7200초(2시간)다.
    let details = details("#BPM 1\n#WAV01 a.wav\n#00011:01\n#03011:01\n");
    assert_eq!(details.length_ns, 7_200_000_000_000);
    assert_eq!(note_distribution_column_count(details.length_ns), 3600);
    assert_eq!(details.note_types_per_second.len(), 3600);
    assert_eq!(details.note_types_per_second[3599][NOTE_TYPE_KEY], 1);
    assert_eq!(note_distribution_column_count(1_500_000_000), 2);
}
