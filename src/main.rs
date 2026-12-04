#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use prismic_audio::{TimelineEvent, frame_from_chart_ns, load_keysounds};
use prismic_bms::{Chart, NoteKind, load_chart_file};
use prismic_gpu::{ImageRgba8, PresentMode};
use prismic_render::GreenNumber;
use prismic_skin::{PlaySkin, SkinObject, SkinSettings, SystemOps, load_play_skin};

mod window;

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
const SKINS_DIR_NAME: &str = "Skins";
// 설정 파일 형식이 정해지기 전까지 쓰는 플레이 설정.
const GREEN_NUMBER: GreenNumber = GreenNumber(300);
const DISPLAY_OFFSET_MS: i64 = 0;
const JUDGE_OFFSET_MS: i64 = 0;
/// `true`면 노트 키음을 타임라인으로 재생하고 입력을 받지 않는다.
const AUTOPLAY: bool = false;
const PRESENT_MODE: PresentMode = PresentMode::Vsync;
/// 한 프레임에 그리는 최대 스프라이트 수. 노트 하나는 최대 3개(LN 몸통·시작·끝)다.
const SPRITE_CAPACITY: usize = 4096;

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: prismic <chart path> [play skin .lr2skin path]");
        return ExitCode::FAILURE;
    };
    let skin = match std::env::args_os().nth(2).map(PathBuf::from) {
        Some(skin_path) => match load_and_report_skin(&skin_path) {
            Ok(skin) => Some(skin),
            Err(error) => {
                log::error!("{}: {error}", skin_path.display());
                return ExitCode::FAILURE;
            }
        },
        None => None,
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

    let timeline = if AUTOPLAY {
        autoplay_timeline(&chart)
    } else {
        bgm_timeline(&chart)
    };
    playback::play(keysounds.bank, timeline, &chart, skin.as_ref())
}

/// 스킨 속 `LR2files\\Theme` 경로는 실행 파일 옆 `Skins` 폴더를 가리킨다.
fn load_and_report_skin(
    skin_path: &std::path::Path,
) -> Result<PlaySkin, Box<dyn std::error::Error>> {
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
    Ok(skin)
}

fn scene_assets(skin: Option<&PlaySkin>) -> window::SceneAssets<'_> {
    let Some(skin) = skin else {
        return window::SceneAssets::empty();
    };
    window::SceneAssets {
        images: skin
            .images
            .iter()
            .map(|image| {
                image.as_ref().map(|image| ImageRgba8 {
                    width: image.width,
                    height: image.height,
                    rgba: &image.rgba,
                })
            })
            .collect(),
        coordinate_size_px: [
            skin.header.resolution.width_px,
            skin.header.resolution.height_px,
        ],
    }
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
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use prismic_audio::{
        ClockSnapshot, KeysoundBank, MixerCommand, MixerConfig, MixerControl, MixerInput,
        REQUESTED_QUANTUM_FRAMES, TimelineEvent, chart_ns_from_frame, create_mixer,
    };
    use prismic_bms::{Chart, NoteKind};
    use prismic_input::{DEFAULT_KEYBOARD_BINDINGS, EvdevInput, LaneEvent};
    use prismic_judge::{Judge, JudgeEvent, Judgment, NotePart, ScoreBoard};
    use prismic_pipewire::{PlaybackStream, monotonic_now_ns};
    use prismic_render::{NoteLayout, NoteProgress, ScrollMap, SpriteList, visible_beats};
    use prismic_skin::PlaySkin;

    use crate::window::Scene;

    const START_LEAD_NS: i64 = 500_000_000;
    const FIRST_CYCLE_TIMEOUT: Duration = Duration::from_secs(2);
    const NANOS_PER_MILLI: i64 = 1_000_000;
    /// 판정 마감이 멀어도 이 간격마다 깨어나 종료 플래그를 본다.
    const MAX_INPUT_WAIT: Duration = Duration::from_millis(20);
    /// 입력 스레드 → 메인 스레드 판정 결과 큐. 메인이 한 프레임 동안 못 비워도 넘치지 않을 만큼 둔다.
    const JUDGE_EVENT_QUEUE_CAPACITY: usize = 1024;

    pub(crate) fn play(
        bank: KeysoundBank,
        timeline: Vec<TimelineEvent>,
        chart: &Chart,
        skin: Option<&PlaySkin>,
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
        let (control, mixer_input, render) =
            create_mixer(MixerConfig::default(), Arc::new(bank), timeline);
        let stream = match PlaybackStream::start(render) {
            Ok(stream) => stream,
            Err(error) => {
                log::error!("{error}");
                return ExitCode::FAILURE;
            }
        };

        let (judge_events, judge_event_receiver) =
            rtrb::RingBuffer::new(JUDGE_EVENT_QUEUE_CAPACITY);
        let (start_sender, start_receiver) = mpsc::channel();
        let shared = InputShared {
            stop: AtomicBool::new(false),
            judge_complete: AtomicBool::new(keyboard.is_none()),
            dropped_judge_events: AtomicU64::new(0),
        };

        let (window_result, scene_failed, score, counters) = std::thread::scope(|scope| {
            if let Some(keyboard) = keyboard {
                let input_thread = InputThread {
                    keyboard,
                    mixer: mixer_input,
                    judge_events,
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
                scroll: ScrollMap::new(&chart.timing),
                layout: skin.map(|skin| {
                    NoteLayout::new(
                        skin,
                        visible_beats(crate::GREEN_NUMBER, chart.meta.initial_bpm),
                    )
                }),
                chart_zero_frame: None,
                start_sender: Some(start_sender),
                judge_events: judge_event_receiver,
                score: ScoreBoard::default(),
                progress: vec![NoteProgress::Pending; chart.notes.len()],
                autoplay_cursor: 0,
                judge_complete: &shared.judge_complete,
                failed: false,
                warned_cycle: false,
            };
            let assets = crate::scene_assets(skin);
            let window_result = crate::window::run(
                &assets,
                crate::PRESENT_MODE,
                crate::SPRITE_CAPACITY,
                &mut scene,
            );
            shared.stop.store(true, Ordering::Release);
            scene.drain_judge_events();
            (
                window_result,
                scene.failed,
                scene.score,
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
            print_score(&score, shared.dropped_judge_events.load(Ordering::Relaxed));
        }
        ExitCode::SUCCESS
    }

    fn print_score(score: &ScoreBoard, dropped_judge_events: u64) {
        println!(
            "PGREAT {} GREAT {} GOOD {} BAD {} POOR {} (empty POOR {}), max combo {}, EX score {}, dropped judge events {dropped_judge_events}",
            score.count(Judgment::PGreat),
            score.count(Judgment::Great),
            score.count(Judgment::Good),
            score.count(Judgment::Bad),
            score.count(Judgment::Poor),
            score.count(Judgment::EmptyPoor),
            score.max_combo(),
            score.ex_score(),
        );
    }

    /// 입력 스레드와 메인 스레드가 같이 보는 상태.
    struct InputShared {
        stop: AtomicBool,
        judge_complete: AtomicBool,
        dropped_judge_events: AtomicU64,
    }

    /// 입력을 받는 즉시 판정하고 키음을 예약한다. 게임 루프(vsync) 주기를 기다리지 않아 키음 지연이 프레임 길이에 묶이지 않는다.
    struct InputThread<'a> {
        keyboard: EvdevInput,
        mixer: MixerInput,
        judge_events: rtrb::Producer<JudgeEvent>,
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
                judge_events,
                shared,
            } = &mut self;
            let mut emit = |event: JudgeEvent| {
                if judge_events.push(event).is_err() {
                    shared.dropped_judge_events.fetch_add(1, Ordering::Relaxed);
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
                    &mut emit,
                );
                if judge.is_complete() {
                    shared.judge_complete.store(true, Ordering::Release);
                }
            }
        }
    }

    /// CLOCK_MONOTONIC 입력 시각을 믹서 시계로 차트 시각에 옮기고 판정 오프셋을 더한다.
    fn judge_time_ns(clock: &ClockSnapshot, mono_ns: i64, chart_zero_frame: u64) -> i64 {
        chart_ns_from_frame(clock.frame_at(mono_ns), chart_zero_frame)
            + crate::JUDGE_OFFSET_MS * NANOS_PER_MILLI
    }

    fn handle_lane_event(
        judge: &mut Judge,
        mixer: &mut MixerInput,
        clock: &ClockSnapshot,
        chart_zero_frame: u64,
        lane_event: LaneEvent,
        emit: &mut impl FnMut(JudgeEvent),
    ) {
        let time_ns = judge_time_ns(clock, lane_event.time_ns, chart_zero_frame);
        let keysound = if lane_event.pressed {
            judge.press(lane_event.lane, time_ns, emit)
        } else {
            judge.release(lane_event.lane, time_ns, emit)
        };
        if let Some(keysound) = keysound {
            mixer.play_for_input(keysound.0, lane_event.time_ns);
        }
    }

    struct PlayScene<'a> {
        control: MixerControl,
        chart: &'a Chart,
        scroll: ScrollMap,
        layout: Option<NoteLayout>,
        /// 창과 GPU 준비가 끝난 첫 프레임에 정한다. 준비 시간 때문에 곡 앞부분을 놓치지 않게 하려는 것이다.
        chart_zero_frame: Option<u64>,
        start_sender: Option<mpsc::Sender<u64>>,
        judge_events: rtrb::Consumer<JudgeEvent>,
        score: ScoreBoard,
        progress: Vec<NoteProgress>,
        /// 오토플레이에서 아직 `Done`이 아닌 첫 노트.
        autoplay_cursor: usize,
        judge_complete: &'a AtomicBool,
        failed: bool,
        warned_cycle: bool,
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
            let chart_zero_frame = clock.frame_at(monotonic_now_ns() + START_LEAD_NS);
            self.control
                .send(MixerCommand::StartTimeline { chart_zero_frame });
            if let Some(sender) = self.start_sender.take() {
                // 입력 스레드가 없으면(오토플레이) 수신자가 없어 실패하지만 문제없다.
                let _ = sender.send(chart_zero_frame);
            }
            Some(chart_zero_frame)
        }

        fn drain_judge_events(&mut self) {
            while let Ok(event) = self.judge_events.pop() {
                self.score.apply(&event);
                let is_long = matches!(
                    self.chart.notes[event.note_index as usize].kind,
                    NoteKind::Long { .. }
                );
                let progress = match (event.part, event.judgment) {
                    (_, Judgment::EmptyPoor) => continue,
                    (NotePart::Head, Judgment::PGreat | Judgment::Great | Judgment::Good)
                        if is_long =>
                    {
                        NoteProgress::Holding
                    }
                    _ => NoteProgress::Done,
                };
                self.progress[event.note_index as usize] = progress;
            }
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
            if !self.warned_cycle && cycle_frames > REQUESTED_QUANTUM_FRAMES {
                log::warn!(
                    "actual cycle is {cycle_frames} frames, longer than the requested {REQUESTED_QUANTUM_FRAMES}; input schedule delay may be too short"
                );
                self.warned_cycle = true;
            }
            self.drain_judge_events();
            !(self.control.is_finished() && self.judge_complete.load(Ordering::Acquire))
        }

        /// 화면 시각은 오디오 시계로 잰다. 프레임 간격을 누적하지 않는다.
        fn draw(&mut self, sprites: &mut SpriteList) {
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
            let Some(layout) = self.layout.as_mut() else {
                return;
            };
            let current_beat = self.scroll.beat_at(now_ns);
            let animation_ms = now_ns / NANOS_PER_MILLI;
            layout.layout(
                &self.chart.notes,
                &self.progress,
                now_ns,
                current_beat,
                animation_ms,
                sprites,
            );
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod playback {
    use std::process::ExitCode;

    use prismic_audio::{KeysoundBank, TimelineEvent};
    use prismic_bms::Chart;
    use prismic_render::SpriteList;
    use prismic_skin::PlaySkin;

    use crate::window::Scene;

    struct IdleScene;

    impl Scene for IdleScene {
        fn is_running(&mut self) -> bool {
            true
        }

        fn draw(&mut self, _sprites: &mut SpriteList) {}
    }

    pub(crate) fn play(
        _bank: KeysoundBank,
        _timeline: Vec<TimelineEvent>,
        _chart: &Chart,
        skin: Option<&PlaySkin>,
    ) -> ExitCode {
        println!("audio output is not available on this platform yet");
        let assets = crate::scene_assets(skin);
        if let Err(error) = crate::window::run(
            &assets,
            crate::PRESENT_MODE,
            crate::SPRITE_CAPACITY,
            &mut IdleScene,
        ) {
            log::error!("window: {error}");
            return ExitCode::FAILURE;
        }
        ExitCode::SUCCESS
    }
}
