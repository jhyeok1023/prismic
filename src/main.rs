#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use prismic_audio::{TimelineEvent, frame_from_chart_ns, load_keysounds};
use prismic_bms::{Chart, NoteKind, load_chart_file};
use prismic_skin::{PlaySkin, SkinObject, SkinSettings, SystemOps, load_play_skin};

mod window;

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
const SKINS_DIR_NAME: &str = "Skins";

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: prismic <chart path> [play skin .lr2skin path]");
        return ExitCode::FAILURE;
    };
    if let Some(skin_path) = std::env::args_os().nth(2).map(PathBuf::from)
        && let Err(error) = load_and_report_skin(&skin_path)
    {
        log::error!("{}: {error}", skin_path.display());
        return ExitCode::FAILURE;
    }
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

    println!("title: {}", chart.meta.title.as_deref().unwrap_or("(none)"));
    println!("BPM: {}", chart.meta.initial_bpm);
    println!(
        "notes: {} (long {long_count}, mine {mine_count})",
        chart.notes.len()
    );
    println!(
        "last note: {}.{:09} s",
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
        "keysounds: {} (failed {}), {:.1} MiB, {:.2} s",
        keysounds.bank.sounds().len(),
        keysounds.failures.len(),
        sample_bytes as f64 / BYTES_PER_MIB,
        load_elapsed.as_secs_f64()
    );

    let timeline = autoplay_timeline(&chart);
    playback::play(keysounds.bank, timeline)
}

/// 스킨 속 `LR2files\\Theme` 경로는 실행 파일 옆 `Skins` 폴더를 가리킨다.
fn load_and_report_skin(skin_path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let exe_dir = std::env::current_exe()?
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let skins_root = exe_dir.join(SKINS_DIR_NAME);
    let started = Instant::now();
    let skin = load_play_skin(
        skin_path,
        &skins_root,
        &SkinSettings::default(),
        &SystemOps::default(),
    )?;
    print_skin_summary(&skin, started.elapsed().as_secs_f64());
    Ok(())
}

fn print_skin_summary(skin: &PlaySkin, load_sec: f64) {
    let decoded: Vec<_> = skin.images.iter().flatten().collect();
    let decoded_bytes: usize = decoded.iter().map(|image| image.rgba.len()).sum();
    println!(
        "skin: {} ({}x{}), {} objects, {}/{} images decoded ({:.1} MiB), {load_sec:.2} s",
        skin.header.title,
        skin.header.resolution.width_px,
        skin.header.resolution.height_px,
        skin.objects.len(),
        decoded.len(),
        skin.images.len(),
        decoded_bytes as f64 / BYTES_PER_MIB,
    );
    for (lane, sprites) in skin.lanes.iter().enumerate() {
        let defined =
            |source: Option<prismic_skin::Source>| if source.is_some() { "o" } else { "-" };
        println!(
            "  lane {lane}: note {} mine {} ln {}{}{}{} hcn {}{}{}{}{} area {:?}",
            defined(sprites.note),
            defined(sprites.mine),
            defined(sprites.ln_start),
            defined(sprites.ln_end),
            defined(sprites.ln_body_active),
            defined(sprites.ln_body_inactive),
            defined(sprites.hcn_start),
            defined(sprites.hcn_end),
            defined(sprites.hcn_body),
            defined(sprites.hcn_damage),
            defined(sprites.hcn_reactive),
            sprites
                .note_area
                .map(|area| (area.x, area.y, area.w, area.h)),
        );
    }
    let count = |matches: fn(&SkinObject) -> bool| {
        skin.objects.iter().filter(|object| matches(object)).count()
    };
    println!(
        "  bar line {}, judge line {}, groove gauge {}, images {}",
        count(|object| matches!(object, SkinObject::BarLine(_))),
        count(|object| matches!(object, SkinObject::JudgeLine(_))),
        count(|object| matches!(object, SkinObject::GrooveGauge(_))),
        count(|object| matches!(object, SkinObject::Image(_))),
    );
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
                log::error!(
                    "PipeWire did not process its first cycle within {FIRST_CYCLE_TIMEOUT:?}"
                );
                return ExitCode::FAILURE;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let chart_zero_frame = clock.frame_at(monotonic_now_ns() + START_LEAD_NS);
        control.send(MixerCommand::StartTimeline { chart_zero_frame });

        let mut warned_cycle = false;
        let window_result = crate::window::run(|| {
            let cycle_frames = control.counters().last_cycle_frames;
            if !warned_cycle && cycle_frames > REQUESTED_QUANTUM_FRAMES {
                log::warn!(
                    "actual cycle is {cycle_frames} frames, longer than the requested {REQUESTED_QUANTUM_FRAMES}; input schedule delay may be too short"
                );
                warned_cycle = true;
            }
            !control.is_finished()
        });
        if let Err(error) = window_result {
            log::error!("window: {error}");
            return ExitCode::FAILURE;
        }

        let counters = control.counters();
        drop(stream);
        println!(
            "playback finished: stolen voices {}, dropped commands {}, late plays {}, last cycle {} frames",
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
        println!("audio output is not available on this platform yet");
        if let Err(error) = crate::window::run(|| true) {
            log::error!("window: {error}");
            return ExitCode::FAILURE;
        }
        ExitCode::SUCCESS
    }
}
