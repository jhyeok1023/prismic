#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use prismic_audio::{TimelineEvent, frame_from_chart_ns, load_keysounds};
use prismic_bga::BgaAsset;
use prismic_bms::{Chart, NoteKind, load_chart_file};
use prismic_config::{Config, PresentModeSetting};
use prismic_gpu::{ImageRgba8, PresentMode};
use prismic_render::GreenNumber;
use prismic_skin::{PlaySkin, SkinObject, SkinSettings, SystemOps, load_play_skin};

mod bga_assets;
mod menu;
mod select_skin;
mod skin_budget;

mod window;

use window::{WindowMode, WindowSettings};

const USAGE: &str = "usage: prismic [--fullscreen] [<chart path> [play skin .lr2skin path]]";
const FULLSCREEN_FLAG: &str = "--fullscreen";
const NANOS_PER_SECOND: i64 = 1_000_000_000;
const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
// 설정 파일에 아직 넣지 않은 플레이 설정.
const GREEN_NUMBER: GreenNumber = GreenNumber(300);
const DISPLAY_OFFSET_MS: i64 = 0;
const JUDGE_OFFSET_MS: i64 = 0;
/// `true`면 노트 키음을 타임라인으로 재생하고 입력을 받지 않는다.
const AUTOPLAY: bool = false;
/// 한 프레임에 노트와 마디선에 쓰는 최대 스프라이트 수. 노트 하나는 최대 3개(LN 몸통·시작·끝)다.
/// 스킨 오브젝트 몫은 `skin_budget::sprite_capacity`가 더한다.
const NOTE_SPRITE_CAPACITY: usize = 4096;
// 로드 때 참으로 두는 LR2 시스템 op. 번호는 beatoraja `SkinProperty`와 같다.
// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java
const OPTION_AUTOPLAY_OFF: i32 = 32;
const OPTION_AUTOPLAY_ON: i32 = 33;
/// 차트와 키음을 다 읽은 뒤에 창을 띄우므로 플레이 화면은 항상 로드가 끝난 상태다.
const OPTION_LOADED: i32 = 81;
/// IIDX NORMAL 게이지만 구현했다.
const OPTION_GAUGE_GROOVE: i32 = 42;
/// BGA 표시 설정. 끄는 설정은 아직 없다.
const OPTION_BGA_ON: i32 = 41;
const OPTION_CHART_WITHOUT_BGA: i32 = 170;
const OPTION_CHART_WITH_BGA: i32 = 171;

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let Some(Args {
        chart_path,
        skin_path,
        force_fullscreen,
    }) = parse_args(std::env::args_os().skip(1))
    else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let (config, skins_dir) = match load_config() {
        Ok(loaded) => loaded,
        Err(error) => {
            log::error!("config: {error}");
            return ExitCode::FAILURE;
        }
    };
    let window_settings = window_settings(&config, force_fullscreen);
    let Some(path) = chart_path else {
        return menu::run(&config, &skins_dir, window_settings);
    };
    let skin_path = skin_path.or_else(|| {
        config
            .skin
            .play
            .path
            .as_ref()
            .map(|path| skins_dir.join(path))
    });
    let chart = match load_chart_file(&path) {
        Ok(chart) => chart,
        Err(error) => {
            log::error!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    // 스킨의 BGA 영역은 차트에 BGA가 있는지(op 170/171)에 따라 로드 때 남거나 버려지므로 차트를 먼저 읽는다.
    let skin = match skin_path {
        Some(skin_path) => match load_and_report_skin(&skin_path, &skins_dir, &config, &chart) {
            Ok(skin) => Some(skin),
            Err(error) => {
                log::error!("{}: {error}", skin_path.display());
                return ExitCode::FAILURE;
            }
        },
        None => None,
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

    let bga = bga_assets::load_for_skin(&chart, skin.as_ref());

    let timeline = if AUTOPLAY {
        autoplay_timeline(&chart)
    } else {
        bgm_timeline(&chart)
    };
    playback::play(
        keysounds.bank,
        timeline,
        &chart,
        skin.as_ref(),
        bga,
        window_settings,
        &config.audio,
    )
}

#[derive(Debug, PartialEq, Eq)]
struct Args {
    /// 없으면 부팅(곡 스캔)과 곡 선택 화면으로 시작한다.
    chart_path: Option<PathBuf>,
    /// 없으면 설정 파일의 플레이 스킨을 쓴다.
    skin_path: Option<PathBuf>,
    /// `true`면 설정 파일과 상관없이 전체화면이다.
    force_fullscreen: bool,
}

fn load_config() -> Result<(Config, PathBuf), Box<dyn std::error::Error>> {
    let config = prismic_config::load(&prismic_config::config_path()?)?;
    Ok((config, prismic_config::skins_dir()?))
}

fn window_settings(config: &Config, force_fullscreen: bool) -> WindowSettings {
    let video = &config.video;
    WindowSettings {
        mode: if force_fullscreen || video.fullscreen {
            WindowMode::Fullscreen
        } else {
            WindowMode::Windowed
        },
        size_px: [video.window_size.width_px, video.window_size.height_px],
        present_mode: match video.present_mode {
            PresentModeSetting::Vsync => PresentMode::Vsync,
            PresentModeSetting::Mailbox => PresentMode::Mailbox,
            PresentModeSetting::Immediate => PresentMode::Immediate,
        },
    }
}

/// 플래그는 위치와 상관없다. 모르는 플래그나 위치 인자 개수가 맞지 않으면 `None`이다.
fn parse_args(args: impl Iterator<Item = OsString>) -> Option<Args> {
    let mut force_fullscreen = false;
    let mut chart_path = None;
    let mut skin_path = None;
    for arg in args {
        if arg == FULLSCREEN_FLAG {
            force_fullscreen = true;
        } else if arg.to_string_lossy().starts_with("--") {
            return None;
        } else if chart_path.is_none() {
            chart_path = Some(PathBuf::from(arg));
        } else if skin_path.is_none() {
            skin_path = Some(PathBuf::from(arg));
        } else {
            return None;
        }
    }
    Some(Args {
        chart_path,
        skin_path,
        force_fullscreen,
    })
}

/// 스킨 속 `LR2files\\Theme` 경로는 `skins_dir`을 가리킨다.
fn load_and_report_skin(
    skin_path: &Path,
    skins_dir: &Path,
    config: &Config,
    chart: &Chart,
) -> Result<PlaySkin, Box<dyn std::error::Error>> {
    let started = Instant::now();
    let autoplay_op = if AUTOPLAY {
        OPTION_AUTOPLAY_ON
    } else {
        OPTION_AUTOPLAY_OFF
    };
    let chart_bga_op = if chart.bga_events.is_empty() {
        OPTION_CHART_WITHOUT_BGA
    } else {
        OPTION_CHART_WITH_BGA
    };
    let system_ops = SystemOps {
        enabled: [
            autoplay_op,
            OPTION_LOADED,
            OPTION_GAUGE_GROOVE,
            OPTION_BGA_ON,
            chart_bga_op,
        ]
        .into_iter()
        .collect(),
    };
    let settings = SkinSettings {
        option_choices: config.skin.play.options.clone(),
        file_choices: config.skin.play.files.clone(),
    };
    let skin = load_play_skin(skin_path, skins_dir, &settings, &system_ops)?;
    print_skin_summary(&skin, started.elapsed().as_secs_f64());
    Ok(skin)
}

/// 스킨 이미지 뒤에 BGA 이미지와 동영상 텍스처를 붙인다. BGA가 있으면 그 배치도 돌려준다.
fn scene_assets<'a>(
    skin: Option<&'a PlaySkin>,
    bga: Option<(&'a [BgaAsset], usize)>,
) -> (window::SceneAssets<'a>, Option<bga_assets::BgaLayout>) {
    let Some(skin) = skin else {
        return (window::SceneAssets::empty(), None);
    };
    let mut images: Vec<_> = skin
        .images
        .iter()
        .map(|image| {
            image.as_ref().map(|image| ImageRgba8 {
                width: image.width,
                height: image.height,
                rgba: &image.rgba,
            })
        })
        .collect();
    let mut streaming_sizes_px = Vec::new();
    let layout = bga.map(|(assets, video_slot_count)| {
        bga_assets::append(
            assets,
            video_slot_count,
            &mut images,
            &mut streaming_sizes_px,
        )
    });
    let assets = window::SceneAssets {
        images,
        streaming_sizes_px,
        coordinate_size_px: [
            skin.header.resolution.width_px,
            skin.header.resolution.height_px,
        ],
    };
    (assets, layout)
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
        "  bar line {}, judge line {}, groove gauge {}, now judge {}, images {}",
        if skin.bar_line.is_some() { 1 } else { 0 },
        count(|object| matches!(object, SkinObject::JudgeLine(_))),
        count(|object| matches!(object, SkinObject::GrooveGauge(_))),
        count(|object| matches!(object, SkinObject::NowJudge(_))),
        count(|object| matches!(object, SkinObject::Image(_))),
    );
}

/// 실제 플레이: BGM만 미리 재생한다. 노트 키음은 입력으로만 재생하고, 놓친 노트의 키음은 내지 않는다.
fn bgm_timeline(chart: &Chart) -> Vec<TimelineEvent> {
    chart
        .bgm_events
        .iter()
        .map(|event| TimelineEvent {
            frame: frame_from_chart_ns(event.time_ns),
            keysound: event.keysound.0,
        })
        .collect()
}

/// 오토플레이: BGM과 칠 수 있는 노트의 키음을 차트 시각에 재생한다. 지뢰는 밟지 않으므로 넣지 않는다.
fn autoplay_timeline(chart: &Chart) -> Vec<TimelineEvent> {
    let bgm = chart
        .bgm_events
        .iter()
        .map(|event| (event.time_ns, event.keysound));
    let notes = chart.notes.iter().flat_map(|note| {
        let (start, end) = match note.kind {
            NoteKind::Normal => (note.keysound, None),
            NoteKind::Long {
                end_time_ns,
                end_keysound,
                ..
            } => (note.keysound, end_keysound.map(|id| (end_time_ns, id))),
            NoteKind::Mine { .. } => (None, None),
        };
        start.map(|id| (note.time_ns, id)).into_iter().chain(end)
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
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use prismic_audio::{
        ClockSnapshot, DEFAULT_VOICE_COUNT, KeysoundBank, MixerCommand, MixerConfig, MixerControl,
        MixerInput, TimelineEvent, chart_ns_from_frame, create_mixer,
    };
    use prismic_bga::{BgaLoadResult, FrameUpdate, VideoFrames};
    use prismic_bms::{Chart, Lane, NoteKind};
    use prismic_config::AudioConfig;
    use prismic_gpu::TextureUploader;
    use prismic_input::{DEFAULT_KEYBOARD_BINDINGS, EvdevInput, LaneEvent};
    use prismic_judge::{GrooveGauge, Judge, JudgeEvent, Judgment, NotePart, ScoreBoard};
    use prismic_pipewire::{PlaybackStream, StreamOptions, monotonic_now_ns};
    use prismic_render::{
        BgaState, GaugeScale, NoteProgress, PlayObjects, RecentJudge, ScrollMap, SkinRenderer,
        SkinState, SpriteList, visible_beats,
    };
    use prismic_skin::PlaySkin;

    use crate::window::{Scene, WindowSettings};

    const START_LEAD_NS: i64 = 500_000_000;
    const FIRST_CYCLE_TIMEOUT: Duration = Duration::from_secs(2);
    const NANOS_PER_MILLI: i64 = 1_000_000;
    /// 판정 마감이 멀어도 이 간격마다 깨어나 종료 플래그를 본다.
    const MAX_INPUT_WAIT: Duration = Duration::from_millis(20);
    /// 입력 스레드 → 메인 스레드 판정 결과·키 입력 큐. 메인이 한 프레임 동안 못 비워도 넘치지 않을 만큼 둔다.
    const PLAY_EVENT_QUEUE_CAPACITY: usize = 1024;
    const GAUGE_SCALE: GaugeScale = GaugeScale {
        clear_percent: GrooveGauge::CLEAR_PERCENT,
        max_percent: GrooveGauge::MAX_PERCENT,
    };

    /// 입력 스레드가 메인 스레드로 보내는 것. 키 입력은 키빔 같은 스킨 타이머에 쓴다.
    #[derive(Debug, Clone, Copy)]
    enum PlayEvent {
        Judge(JudgeEvent),
        /// `time_ns`는 판정 오프셋을 더하지 않은 차트 시각이다.
        Lane {
            lane: Lane,
            pressed: bool,
            time_ns: i64,
        },
    }

    /// BGA 상태와 디코드 스레드 쪽 끝. 동영상 프레임은 화면에 쓰일 때만 업로드한다.
    struct BgaPlayback {
        state: BgaState,
        videos: VideoFrames,
        /// 동영상 슬롯 → 스트리밍 텍스처 슬롯.
        upload_slots: Vec<Option<usize>>,
    }

    impl BgaPlayback {
        fn update(&mut self, now_ns: i64, uploader: &mut TextureUploader<'_>) {
            self.state.update(now_ns);
            self.videos.advance(now_ns);
            for slot in 0..self.videos.len() {
                match self.videos.take_update(slot) {
                    Some(FrameUpdate::Frame {
                        segment_start_ns,
                        rgba,
                    }) => {
                        if let Some(Some(upload_slot)) = self.upload_slots.get(slot)
                            && self.state.shows_video(slot)
                        {
                            uploader.upload(*upload_slot, rgba);
                            self.state.on_video_frame(slot, segment_start_ns);
                        }
                    }
                    Some(FrameUpdate::Ended { segment_start_ns }) => {
                        self.state.on_video_ended(slot, segment_start_ns);
                    }
                    None => {}
                }
            }
        }
    }

    pub(crate) fn play(
        bank: KeysoundBank,
        timeline: Vec<TimelineEvent>,
        chart: &Chart,
        skin: Option<&PlaySkin>,
        bga: Option<BgaLoadResult>,
        window_settings: WindowSettings,
        audio: &AudioConfig,
    ) -> ExitCode {
        let keyboard = if crate::AUTOPLAY {
            None
        } else {
            match EvdevInput::open(DEFAULT_KEYBOARD_BINDINGS) {
                Ok(keyboard) => Some(keyboard),
                Err(error) => {
                    log::error!("{error}");
                    return ExitCode::FAILURE;
                }
            }
        };
        let mixer_config = MixerConfig::new(DEFAULT_VOICE_COUNT, audio.quantum_frames);
        let (control, mixer_input, render) = create_mixer(mixer_config, Arc::new(bank), timeline);
        let stream_options = StreamOptions {
            quantum_frames: mixer_config.quantum_frames(),
            target_device: audio.output_device.as_deref(),
        };
        let stream = match PlaybackStream::start(render, stream_options) {
            Ok(stream) => stream,
            Err(error) => {
                log::error!("{error}");
                return ExitCode::FAILURE;
            }
        };

        let (play_events, play_event_receiver) = rtrb::RingBuffer::new(PLAY_EVENT_QUEUE_CAPACITY);
        let (start_sender, start_receiver) = mpsc::channel();
        let shared = InputShared {
            stop: AtomicBool::new(false),
            judge_complete: AtomicBool::new(keyboard.is_none()),
            dropped_play_events: AtomicU64::new(0),
        };
        let start_lead_ns = skin.map_or(START_LEAD_NS, |skin| {
            START_LEAD_NS.max(i64::from(skin.scene_times.play_start_ms) * NANOS_PER_MILLI)
        });
        let last_note_end_ns = chart
            .notes
            .iter()
            .map(|note| match note.kind {
                NoteKind::Long { end_time_ns, .. } => end_time_ns,
                NoteKind::Normal | NoteKind::Mine { .. } => note.time_ns,
            })
            .max()
            .unwrap_or(0);
        let scroll = ScrollMap::new(&chart.timing);
        let gauge = GrooveGauge::new(chart);
        let (bga_assets, videos) = match bga {
            Some(BgaLoadResult { assets, videos, .. }) => (Some(assets), Some(videos)),
            None => (None, None),
        };
        let (assets, bga_layout) = crate::scene_assets(
            skin,
            bga_assets
                .as_deref()
                .zip(videos.as_ref().map(VideoFrames::len)),
        );
        let bga = bga_layout.zip(videos).map(|(layout, videos)| BgaPlayback {
            state: BgaState::new(
                chart.bga_events.clone(),
                layout.sources,
                layout.blank,
                videos.len(),
            ),
            videos,
            upload_slots: layout.upload_slots,
        });

        let (window_result, scene_failed, score, counters) = std::thread::scope(|scope| {
            if let Some(keyboard) = keyboard {
                let input_thread = InputThread {
                    keyboard,
                    mixer: mixer_input,
                    play_events,
                    shared: &shared,
                };
                scope.spawn(move || {
                    let shared = input_thread.shared;
                    input_thread.run(chart, &start_receiver);
                    // 에러로 먼저 끝나도 곡 종료(믹서 종료 && 판정 완료)를 막지 않게 한다.
                    shared.judge_complete.store(true, Ordering::Release);
                });
            }
            let mut scene = PlayScene {
                control,
                chart,
                skin: skin.map(|skin| {
                    let bar_line_beats = chart
                        .bar_lines_ns
                        .iter()
                        .map(|&time_ns| scroll.beat_at(time_ns))
                        .collect();
                    SkinRenderer::new(
                        skin,
                        visible_beats(crate::GREEN_NUMBER, chart.meta.initial_bpm),
                        bar_line_beats,
                    )
                }),
                skin_state: SkinState::new(
                    -start_lead_ns,
                    last_note_end_ns,
                    gauge.value_percent(),
                    GAUGE_SCALE,
                ),
                scroll,
                start_lead_ns,
                chart_zero_frame: None,
                start_sender: Some(start_sender),
                play_events: play_event_receiver,
                score: ScoreBoard::default(),
                gauge,
                progress: vec![NoteProgress::Pending; chart.notes.len()],
                autoplay_cursor: 0,
                judge_complete: &shared.judge_complete,
                bga,
                failed: false,
                warned_cycle: false,
                requested_quantum_frames: mixer_config.quantum_frames(),
            };
            let window_result = crate::window::run(
                &assets,
                window_settings,
                crate::skin_budget::sprite_capacity(skin, crate::NOTE_SPRITE_CAPACITY),
                &mut scene,
            );
            shared.stop.store(true, Ordering::Release);
            scene.drain_play_events();
            if let Some(bga) = &scene.bga {
                let video = bga.videos.counters();
                if !bga.videos.is_empty() {
                    println!(
                        "BGA video: late frames {}, decode errors {}",
                        video.late_frames, video.decode_errors
                    );
                }
            }
            (
                window_result,
                scene.failed,
                (scene.score, scene.gauge),
                scene.control.counters(),
            )
        });
        if let Err(error) = window_result {
            log::error!("window: {error}");
            return ExitCode::FAILURE;
        }
        if scene_failed {
            return ExitCode::FAILURE;
        }

        drop(stream);
        println!(
            "playback finished: stolen voices {}, dropped commands {}, late plays {}, last cycle {} frames",
            counters.stolen_voices,
            counters.dropped_commands,
            counters.late_plays,
            counters.last_cycle_frames
        );
        if !crate::AUTOPLAY {
            let (score, gauge) = score;
            print_score(
                &score,
                &gauge,
                shared.dropped_play_events.load(Ordering::Relaxed),
            );
        }
        ExitCode::SUCCESS
    }

    fn print_score(score: &ScoreBoard, gauge: &GrooveGauge, dropped_play_events: u64) {
        println!(
            "PGREAT {} GREAT {} GOOD {} BAD {} POOR {} (empty POOR {}), max combo {}, EX score {}, dropped play events {dropped_play_events}",
            score.count(Judgment::PGreat),
            score.count(Judgment::Great),
            score.count(Judgment::Good),
            score.count(Judgment::Bad),
            score.count(Judgment::Poor),
            score.count(Judgment::EmptyPoor),
            score.max_combo(),
            score.ex_score(),
        );
        println!(
            "gauge {:.1}% ({})",
            gauge.value_percent(),
            if gauge.is_clear() { "CLEAR" } else { "FAILED" }
        );
    }

    /// 입력 스레드와 메인 스레드가 같이 보는 상태.
    struct InputShared {
        stop: AtomicBool,
        judge_complete: AtomicBool,
        dropped_play_events: AtomicU64,
    }

    /// 입력을 받는 즉시 판정하고 키음을 예약한다. 게임 루프(vsync) 주기를 기다리지 않아 키음 지연이 프레임 길이에 묶이지 않는다.
    struct InputThread<'a> {
        keyboard: EvdevInput,
        mixer: MixerInput,
        play_events: rtrb::Producer<PlayEvent>,
        shared: &'a InputShared,
    }

    impl InputThread<'_> {
        fn run(mut self, chart: &Chart, start: &mpsc::Receiver<u64>) {
            // 메인이 타임라인을 시작하기 전에 창이 닫히면 송신자가 사라져 여기서 끝난다.
            let Ok(chart_zero_frame) = start.recv() else {
                return;
            };
            let Some(clock) = self.mixer.clock() else {
                log::error!("input thread started before the audio clock");
                return;
            };
            let mut judge = Judge::new(chart);
            let mut clock = clock;
            let Self {
                keyboard,
                mixer,
                play_events,
                shared,
            } = &mut self;
            let mut emit = |event: PlayEvent| {
                if play_events.push(event).is_err() {
                    shared.dropped_play_events.fetch_add(1, Ordering::Relaxed);
                }
            };
            while !shared.stop.load(Ordering::Acquire) {
                let now_ns = judge_time_ns(&clock, monotonic_now_ns(), chart_zero_frame);
                let timeout = judge
                    .next_deadline_ns()
                    .map_or(MAX_INPUT_WAIT, |deadline_ns| {
                        let wait_ns = u64::try_from(deadline_ns - now_ns).unwrap_or(0);
                        Duration::from_nanos(wait_ns).min(MAX_INPUT_WAIT)
                    });
                let mut on_lane = |lane_event: LaneEvent| {
                    handle_lane_event(
                        &mut judge,
                        mixer,
                        &clock,
                        chart_zero_frame,
                        lane_event,
                        &mut emit,
                    );
                };
                let waited = keyboard.wait(Some(timeout), &mut on_lane);
                // 마감 시각을 재기 전에 이미 찍힌 입력을 마저 읽는다. 놓침 판정보다 이른 입력이 늦게 처리되지 않게 하려는 것이다.
                let mono_now_ns = monotonic_now_ns();
                let drained = keyboard.wait(Some(Duration::ZERO), &mut on_lane);
                if let Err(error) = waited.and(drained) {
                    log::error!("evdev wait failed: {error}");
                    return;
                }
                if let Some(latest) = mixer.clock() {
                    clock = latest;
                }
                judge.advance(
                    judge_time_ns(&clock, mono_now_ns, chart_zero_frame),
                    &mut |event| emit(PlayEvent::Judge(event)),
                );
                if judge.is_complete() {
                    shared.judge_complete.store(true, Ordering::Release);
                }
            }
        }
    }

    /// CLOCK_MONOTONIC 입력 시각을 믹서 시계로 차트 시각에 옮긴다.
    fn chart_time_ns(clock: &ClockSnapshot, mono_ns: i64, chart_zero_frame: u64) -> i64 {
        chart_ns_from_frame(clock.frame_at(mono_ns), chart_zero_frame)
    }

    /// `chart_time_ns`에 판정 오프셋을 더한다.
    fn judge_time_ns(clock: &ClockSnapshot, mono_ns: i64, chart_zero_frame: u64) -> i64 {
        chart_time_ns(clock, mono_ns, chart_zero_frame) + JUDGE_OFFSET_NS
    }

    const JUDGE_OFFSET_NS: i64 = crate::JUDGE_OFFSET_MS * NANOS_PER_MILLI;

    fn handle_lane_event(
        judge: &mut Judge,
        mixer: &mut MixerInput,
        clock: &ClockSnapshot,
        chart_zero_frame: u64,
        lane_event: LaneEvent,
        emit: &mut impl FnMut(PlayEvent),
    ) {
        let chart_ns = chart_time_ns(clock, lane_event.time_ns, chart_zero_frame);
        emit(PlayEvent::Lane {
            lane: lane_event.lane,
            pressed: lane_event.pressed,
            time_ns: chart_ns,
        });
        let time_ns = chart_ns + JUDGE_OFFSET_NS;
        let mut emit_judge = |event| emit(PlayEvent::Judge(event));
        let keysound = if lane_event.pressed {
            judge.press(lane_event.lane, time_ns, &mut emit_judge)
        } else {
            judge.release(lane_event.lane, time_ns, &mut emit_judge)
        };
        if let Some(keysound) = keysound {
            mixer.play_for_input(keysound.0, lane_event.time_ns);
        }
    }

    struct PlayScene<'a> {
        control: MixerControl,
        chart: &'a Chart,
        scroll: ScrollMap,
        skin: Option<SkinRenderer>,
        skin_state: SkinState,
        /// 창을 띄운 뒤 차트 시각 0까지의 시간. 스킨 `#PLAYSTART`(READY 연출)보다 짧지 않다.
        start_lead_ns: i64,
        /// 창과 GPU 준비가 끝난 첫 프레임에 정한다. 준비 시간 때문에 곡 앞부분을 놓치지 않게 하려는 것이다.
        chart_zero_frame: Option<u64>,
        start_sender: Option<mpsc::Sender<u64>>,
        play_events: rtrb::Consumer<PlayEvent>,
        score: ScoreBoard,
        gauge: GrooveGauge,
        progress: Vec<NoteProgress>,
        /// 오토플레이에서 아직 `Done`이 아닌 첫 노트.
        autoplay_cursor: usize,
        judge_complete: &'a AtomicBool,
        bga: Option<BgaPlayback>,
        failed: bool,
        warned_cycle: bool,
        requested_quantum_frames: u32,
    }

    impl PlayScene<'_> {
        fn start_timeline(&mut self) -> Option<u64> {
            let waiting_since = Instant::now();
            let clock = loop {
                if let Some(clock) = self.control.clock() {
                    break clock;
                }
                if waiting_since.elapsed() > FIRST_CYCLE_TIMEOUT {
                    log::error!(
                        "PipeWire did not process its first cycle within {FIRST_CYCLE_TIMEOUT:?}"
                    );
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let chart_zero_frame = clock.frame_at(monotonic_now_ns() + self.start_lead_ns);
            self.control
                .send(MixerCommand::StartTimeline { chart_zero_frame });
            if let Some(sender) = self.start_sender.take() {
                // 입력 스레드가 없으면(오토플레이) 수신자가 없어 실패하지만 문제없다.
                let _ = sender.send(chart_zero_frame);
            }
            Some(chart_zero_frame)
        }

        fn drain_play_events(&mut self) {
            while let Ok(event) = self.play_events.pop() {
                match event {
                    PlayEvent::Judge(event) => self.apply_judge_event(&event),
                    PlayEvent::Lane {
                        lane,
                        pressed,
                        time_ns,
                    } => self.skin_state.on_key(lane.index(), pressed, time_ns),
                }
            }
        }

        fn apply_judge_event(&mut self, event: &JudgeEvent) {
            self.score.apply(event);
            self.gauge.apply(event);
            self.skin_state
                .set_gauge_percent(self.gauge.value_percent());
            let note = &self.chart.notes[event.note_index as usize];
            let (note_time_ns, long_note) = match (event.part, note.kind) {
                (NotePart::Tail, NoteKind::Long { end_time_ns, .. }) => (end_time_ns, true),
                (_, NoteKind::Long { .. }) => (note.time_ns, true),
                _ => (note.time_ns, false),
            };
            // 판정 시각에는 판정 오프셋이 들어 있으므로 빼서 화면 시계(차트 시각)에 맞춘다.
            let time_ns = note_time_ns + event.offset_ns - JUDGE_OFFSET_NS;
            let lane = note.lane.index();
            self.skin_state.on_judge(
                lane,
                RecentJudge {
                    kind: event.judgment.index(),
                    combo: self.score.combo(),
                    offset_ns: event.offset_ns,
                },
                time_ns,
            );
            let progress = match (event.part, event.judgment) {
                (_, Judgment::EmptyPoor) => return,
                (NotePart::Head, Judgment::PGreat | Judgment::Great | Judgment::Good)
                    if long_note =>
                {
                    NoteProgress::Holding
                }
                _ => NoteProgress::Done,
            };
            self.skin_state
                .on_hold(lane, progress == NoteProgress::Holding, time_ns);
            self.progress[event.note_index as usize] = progress;
        }

        /// 오토플레이는 판정이 없으므로 시각으로 노트를 지운다.
        fn update_autoplay_progress(&mut self, now_ns: i64) {
            let mut index = self.autoplay_cursor;
            while let Some(note) = self.chart.notes.get(index)
                && note.time_ns <= now_ns
            {
                let finished = match note.kind {
                    NoteKind::Long { end_time_ns, .. } => end_time_ns <= now_ns,
                    NoteKind::Normal | NoteKind::Mine { .. } => true,
                };
                self.progress[index] = if finished {
                    NoteProgress::Done
                } else {
                    NoteProgress::Holding
                };
                if finished && index == self.autoplay_cursor {
                    self.autoplay_cursor += 1;
                }
                index += 1;
            }
        }
    }

    impl Scene for PlayScene<'_> {
        fn is_running(&mut self) -> bool {
            if self.chart_zero_frame.is_none() {
                self.chart_zero_frame = self.start_timeline();
                if self.chart_zero_frame.is_none() {
                    self.failed = true;
                    return false;
                }
            }
            let cycle_frames = self.control.counters().last_cycle_frames;
            let requested_frames = self.requested_quantum_frames;
            if !self.warned_cycle && cycle_frames > requested_frames {
                log::warn!(
                    "actual cycle is {cycle_frames} frames, longer than the requested {requested_frames}; input schedule delay may be too short"
                );
                self.warned_cycle = true;
            }
            self.drain_play_events();
            !(self.control.is_finished() && self.judge_complete.load(Ordering::Acquire))
        }

        /// 화면 시각은 오디오 시계로 잰다. 프레임 간격을 누적하지 않는다.
        fn draw(&mut self, sprites: &mut SpriteList, uploader: &mut TextureUploader<'_>) {
            let (Some(chart_zero_frame), Some(clock)) =
                (self.chart_zero_frame, self.control.clock())
            else {
                return;
            };
            let heard_frame = clock.frame_at(monotonic_now_ns());
            let now_ns = chart_ns_from_frame(heard_frame, chart_zero_frame)
                + crate::DISPLAY_OFFSET_MS * NANOS_PER_MILLI;
            if crate::AUTOPLAY {
                self.update_autoplay_progress(now_ns);
            }
            if let Some(bga) = &mut self.bga {
                bga.update(now_ns, uploader);
            }
            let Some(skin) = self.skin.as_mut() else {
                return;
            };
            self.skin_state.update(now_ns);
            let current_beat = self.scroll.beat_at(now_ns);
            skin.draw(
                &self.skin_state,
                PlayObjects {
                    notes: &self.chart.notes,
                    progress: &self.progress,
                    bga: self.bga.as_ref().map(|bga| &bga.state),
                },
                now_ns,
                current_beat,
                sprites,
            );
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod playback {
    use std::process::ExitCode;

    use prismic_audio::{KeysoundBank, TimelineEvent};
    use prismic_bga::BgaLoadResult;
    use prismic_bms::Chart;
    use prismic_config::AudioConfig;
    use prismic_gpu::TextureUploader;
    use prismic_render::SpriteList;
    use prismic_skin::PlaySkin;

    use crate::window::{Scene, WindowSettings};

    struct IdleScene;

    impl Scene for IdleScene {
        fn is_running(&mut self) -> bool {
            true
        }

        fn draw(&mut self, _sprites: &mut SpriteList, _uploader: &mut TextureUploader<'_>) {}
    }

    pub(crate) fn play(
        _bank: KeysoundBank,
        _timeline: Vec<TimelineEvent>,
        _chart: &Chart,
        skin: Option<&PlaySkin>,
        _bga: Option<BgaLoadResult>,
        window_settings: WindowSettings,
        _audio: &AudioConfig,
    ) -> ExitCode {
        println!("audio output is not available on this platform yet");
        let (assets, _) = crate::scene_assets(skin, None);
        if let Err(error) = crate::window::run(
            &assets,
            window_settings,
            crate::skin_budget::sprite_capacity(skin, crate::NOTE_SPRITE_CAPACITY),
            &mut IdleScene,
        ) {
            log::error!("window: {error}");
            return ExitCode::FAILURE;
        }
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<Args> {
        parse_args(args.iter().map(OsString::from))
    }

    fn expected(chart: &str, skin: Option<&str>, force_fullscreen: bool) -> Option<Args> {
        Some(Args {
            chart_path: Some(PathBuf::from(chart)),
            skin_path: skin.map(PathBuf::from),
            force_fullscreen,
        })
    }

    #[test]
    fn positional_only_does_not_force_fullscreen() {
        assert_eq!(
            parse(&["a.bms", "s.lr2skin"]),
            expected("a.bms", Some("s.lr2skin"), false)
        );
        assert_eq!(parse(&["a.bms"]), expected("a.bms", None, false));
    }

    #[test]
    fn fullscreen_flag_anywhere() {
        let want = expected("a.bms", Some("s.lr2skin"), true);
        assert_eq!(parse(&["--fullscreen", "a.bms", "s.lr2skin"]), want);
        assert_eq!(parse(&["a.bms", "--fullscreen", "s.lr2skin"]), want);
        assert_eq!(parse(&["a.bms", "s.lr2skin", "--fullscreen"]), want);
    }

    #[test]
    fn no_chart_starts_the_menu() {
        let menu = |force_fullscreen| {
            Some(Args {
                chart_path: None,
                skin_path: None,
                force_fullscreen,
            })
        };
        assert_eq!(parse(&[]), menu(false));
        assert_eq!(parse(&["--fullscreen"]), menu(true));
    }

    #[test]
    fn rejects_bad_arguments() {
        assert_eq!(parse(&["--window", "a.bms"]), None);
        assert_eq!(parse(&["a.bms", "s.lr2skin", "extra"]), None);
    }

    #[test]
    fn fullscreen_flag_overrides_config() {
        let mut config = Config::default();
        assert_eq!(window_settings(&config, false).mode, WindowMode::Windowed);
        assert_eq!(window_settings(&config, true).mode, WindowMode::Fullscreen);
        config.video.fullscreen = true;
        assert_eq!(window_settings(&config, false).mode, WindowMode::Fullscreen);
    }

    #[test]
    fn config_default_quantum_matches_mixer_default() {
        assert_eq!(
            prismic_config::DEFAULT_QUANTUM_FRAMES,
            prismic_audio::DEFAULT_QUANTUM_FRAMES
        );
    }
}
