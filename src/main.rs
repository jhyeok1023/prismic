#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use prismic_audio::{TimelineEvent, frame_from_chart_ns, load_keysounds};
use prismic_bms::{Chart, NoteKind, load_chart_file};

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;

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

    let load_started = Instant::now();
    let keysounds = load_keysounds(&chart.keysound_paths);
    let load_elapsed = load_started.elapsed();
    let sample_bytes: usize = keysounds
        .bank
        .sounds()
        .iter()
        .map(|sound| std::mem::size_of_val(&*sound.samples))
        .sum();
    println!(
        "키음: {}개 (실패 {}), {:.1} MiB, {:.2}초",
        keysounds.bank.sounds().len(),
        keysounds.failures.len(),
        sample_bytes as f64 / BYTES_PER_MIB,
        load_elapsed.as_secs_f64()
    );

    let timeline = autoplay_timeline(&chart);
    playback::play(keysounds.bank, timeline)
}

/// 오토플레이: BGM과 칠 수 있는 노트의 키음을 차트 시각에 재생한다. 지뢰는 밟지 않으므로 넣지 않는다.
fn autoplay_timeline(chart: &Chart) -> Vec<TimelineEvent> {
    let bgm = chart
        .bgm_events
        .iter()
        .map(|event| (event.time_ns, event.keysound));
    let notes = chart.notes.iter().filter_map(|note| match note.kind {
        NoteKind::Normal | NoteKind::Long { .. } => note.keysound.map(|id| (note.time_ns, id)),
        NoteKind::Mine { .. } => None,
    });
    let mut timeline: Vec<TimelineEvent> = bgm
        .chain(notes)
        .map(|(time_ns, keysound)| TimelineEvent {
            frame: frame_from_chart_ns(time_ns),
            keysound: keysound.0,
        })
        .collect();
    timeline.sort_by_key(|event| event.frame);
    timeline
}

#[cfg(target_os = "linux")]
mod playback {
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use prismic_audio::{
        KeysoundBank, MixerCommand, MixerConfig, REQUESTED_QUANTUM_FRAMES, TimelineEvent,
        create_mixer,
    };
    use prismic_pipewire::{PlaybackStream, monotonic_now_ns};

    const START_LEAD_NS: i64 = 500_000_000;
    const FIRST_CYCLE_TIMEOUT: Duration = Duration::from_secs(2);
    const POLL_INTERVAL: Duration = Duration::from_millis(50);

    pub(crate) fn play(bank: KeysoundBank, timeline: Vec<TimelineEvent>) -> ExitCode {
        let (mut control, render) = create_mixer(MixerConfig::default(), Arc::new(bank), timeline);
        let stream = match PlaybackStream::start(render) {
            Ok(stream) => stream,
            Err(error) => {
                log::error!("{error}");
                return ExitCode::FAILURE;
            }
        };

        let waiting_since = Instant::now();
        let clock = loop {
            if let Some(clock) = control.clock() {
                break clock;
            }
            if waiting_since.elapsed() > FIRST_CYCLE_TIMEOUT {
                log::error!("PipeWire가 첫 사이클을 처리하지 않는다");
                return ExitCode::FAILURE;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let chart_zero_frame = clock.frame_at(monotonic_now_ns() + START_LEAD_NS);
        control.send(MixerCommand::StartTimeline { chart_zero_frame });

        let mut warned_cycle = false;
        while !control.is_finished() {
            std::thread::sleep(POLL_INTERVAL);
            let cycle_frames = control.counters().last_cycle_frames;
            if !warned_cycle && cycle_frames > REQUESTED_QUANTUM_FRAMES {
                log::warn!(
                    "실제 사이클이 {cycle_frames}프레임으로 요청한 {REQUESTED_QUANTUM_FRAMES}프레임보다 길다. 입력 예약 지연이 부족할 수 있다"
                );
                warned_cycle = true;
            }
        }

        let counters = control.counters();
        drop(stream);
        println!(
            "재생 끝: 보이스 교체 {}, 버린 명령 {}, 늦은 재생 {}, 마지막 사이클 {}프레임",
            counters.stolen_voices,
            counters.dropped_commands,
            counters.late_plays,
            counters.last_cycle_frames
        );
        ExitCode::SUCCESS
    }
}

#[cfg(not(target_os = "linux"))]
mod playback {
    use std::process::ExitCode;

    use prismic_audio::{KeysoundBank, TimelineEvent};

    pub(crate) fn play(_bank: KeysoundBank, _timeline: Vec<TimelineEvent>) -> ExitCode {
        println!("이 플랫폼의 오디오 출력은 아직 없다");
        ExitCode::SUCCESS
    }
}
