use std::path::PathBuf;
use std::process::ExitCode;

use prismic_bms::{NoteKind, load_chart_file};

const NANOS_PER_SECOND: i64 = 1_000_000_000;

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("사용법: prismic <차트 경로>");
        return ExitCode::FAILURE;
    };
    let chart = match load_chart_file(&path) {
        Ok(chart) => chart,
        Err(error) => {
            log::error!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let long_count = chart
        .notes
        .iter()
        .filter(|note| matches!(note.kind, NoteKind::Long { .. }))
        .count();
    let mine_count = chart
        .notes
        .iter()
        .filter(|note| matches!(note.kind, NoteKind::Mine { .. }))
        .count();
    let last_note_ns = chart.notes.last().map_or(0, |note| note.time_ns);

    println!("제목: {}", chart.meta.title.as_deref().unwrap_or("(없음)"));
    println!("BPM: {}", chart.meta.initial_bpm);
    println!(
        "노트: {} (롱노트 {long_count}, 지뢰 {mine_count})",
        chart.notes.len()
    );
    println!(
        "마지막 노트: {}.{:09}초",
        last_note_ns / NANOS_PER_SECOND,
        last_note_ns % NANOS_PER_SECOND
    );
    ExitCode::SUCCESS
}
