use super::*;

const CHART: ChartSha256 = [7; 32];
const OTHER_CHART: ChartSha256 = [9; 32];

fn play(lamp: ClearLamp, ex_score: u32, max_combo: u32, miss_count: u32) -> PlayRecord {
    PlayRecord {
        chart_sha256: CHART,
        played_at_unix_ms: 1_700_000_000_000,
        random_seed: u64::MAX,
        lamp,
        aborted: false,
        ex_score,
        max_combo,
        miss_count,
        note_count: 100,
        judgments: JudgmentCounts {
            total: [ex_score / 2, 0, 0, 0, miss_count, 0],
            early: [1, 2, 3, 4, 5, 6],
            late: [6, 5, 4, 3, 2, 1],
        },
        gauge_percent: 82.4,
    }
}

#[test]
fn empty_poor_does_not_break_full_combo() {
    let counts = |bad, poor, empty_poor| [10, 5, 1, bad, poor, empty_poor];
    assert_eq!(
        ClearLamp::of_play(false, false, &counts(0, 0, 30)),
        ClearLamp::FullCombo
    );
    assert_eq!(
        ClearLamp::of_play(false, true, &counts(1, 0, 0)),
        ClearLamp::Clear
    );
    assert_eq!(
        ClearLamp::of_play(false, false, &counts(0, 1, 0)),
        ClearLamp::Failed
    );
    assert_eq!(
        ClearLamp::of_play(true, true, &counts(0, 0, 0)),
        ClearLamp::Failed
    );
}

#[test]
fn best_keeps_each_record_separately() {
    let first = BestRecord::merged(None, &play(ClearLamp::Clear, 150, 80, 10));
    let second = BestRecord::merged(Some(&first), &play(ClearLamp::Failed, 160, 40, 4));
    assert_eq!(second.lamp, ClearLamp::Clear);
    assert_eq!(second.ex_score, 160);
    assert_eq!(second.ex_score_counts[0], 80);
    assert_eq!(second.max_combo, 80);
    assert_eq!(second.miss_count, Some(4));
    assert_eq!(second.play_count, 2);
    assert_eq!(second.clear_count, 1);
}

#[test]
fn aborted_play_counts_only_as_a_failed_play() {
    let mut aborted = play(ClearLamp::Failed, 50, 50, 0);
    aborted.aborted = true;
    let only_aborted = BestRecord::merged(None, &aborted);
    assert_eq!(only_aborted.lamp, ClearLamp::Failed);
    assert_eq!(only_aborted.ex_score, 0);
    assert_eq!(only_aborted.max_combo, 0);
    assert_eq!(only_aborted.miss_count, None);
    assert_eq!(only_aborted.play_count, 1);

    let finished = BestRecord::merged(Some(&only_aborted), &play(ClearLamp::Failed, 0, 0, 30));
    assert_eq!(finished.miss_count, Some(30));
    assert_eq!(finished.ex_score_counts[4], 30);
}

#[test]
fn saved_best_is_read_back_after_reopening() {
    let dir = std::env::temp_dir().join(format!("prismic-record-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("records.db");
    let _ = std::fs::remove_file(&path);
    let saved = {
        let mut db = RecordDb::open(&path).unwrap();
        db.save(&play(ClearLamp::Clear, 150, 80, 10)).unwrap();
        db.save(&play(ClearLamp::FullCombo, 120, 100, 0)).unwrap()
    };
    let db = RecordDb::open(&path).unwrap();
    let best = db.load_best().unwrap();
    assert_eq!(best.len(), 1);
    assert_eq!(best[&CHART], saved);
    assert_eq!(saved.lamp, ClearLamp::FullCombo);
    assert_eq!(saved.ex_score, 150);
    assert_eq!(saved.miss_count, Some(0));
    let play_rows: i64 = db
        .connection_for_tests()
        .query_row("SELECT COUNT(*) FROM plays", [], |row| row.get(0))
        .unwrap();
    assert_eq!(play_rows, 2);
    drop(db);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn charts_have_separate_best_records() {
    let mut db = RecordDb::open_in_memory().unwrap();
    db.save(&play(ClearLamp::Clear, 150, 80, 10)).unwrap();
    let mut other = play(ClearLamp::Failed, 10, 5, 50);
    other.chart_sha256 = OTHER_CHART;
    db.save(&other).unwrap();
    let best = db.load_best().unwrap();
    assert_eq!(best[&CHART].ex_score, 150);
    assert_eq!(best[&OTHER_CHART].lamp, ClearLamp::Failed);
}

#[test]
fn newer_schema_is_rejected() {
    let dir = std::env::temp_dir().join(format!("prismic-record-schema-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("records.db");
    let _ = std::fs::remove_file(&path);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version = 99;")
        .unwrap();
    assert!(matches!(
        RecordDb::open(&path),
        Err(RecordError::UnknownSchema(99))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn store_loads_then_saves_in_the_background() {
    let dir = std::env::temp_dir().join(format!("prismic-record-store-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("records.db");
    let _ = std::fs::remove_file(&path);
    {
        let mut store = RecordStore::spawn(path.clone());
        let loaded = loop {
            if let Some(loaded) = store.poll_loaded() {
                break loaded;
            }
            std::thread::yield_now();
        };
        assert!(loaded.is_empty());
        assert!(!store.is_loading());
        store.save(play(ClearLamp::Clear, 150, 80, 10));
    }
    let best = RecordDb::open(&path).unwrap().load_best().unwrap();
    assert_eq!(best[&CHART].ex_score, 150);
    std::fs::remove_dir_all(&dir).unwrap();
}
