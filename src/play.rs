//! 플레이 화면. 곡을 다 읽은 뒤 결정 화면 동안 텍스처를 나눠 올리고(`prepare`·`pump_uploads`),
//! 결정 화면이 끝나면 시작한다(`start`).

#[cfg(target_os = "linux")]
pub(crate) use native::{PlaySession, PlayStatus};
#[cfg(not(target_os = "linux"))]
pub(crate) use unsupported::{PlaySession, PlayStatus};

#[cfg(target_os = "linux")]
mod native {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    const LATE_PLAY_WARN_DENOMINATOR: u64 = 20;

    use prismic_audio::{
        ClockSnapshot, DEFAULT_VOICE_COUNT, LATE_BUCKET_COUNT, LATE_BUCKET_UPPER_FRAMES,
        MIXER_SAMPLE_RATE_HZ, MixerCommand, MixerConfig, MixerControl, MixerCounters, MixerInput,
        NsSummary, chart_ns_from_frame, create_mixer, input_schedule_delay_ns,
    };
    use prismic_bga::{BgaAsset, BgaLoadResult, FrameUpdate, VideoFrames};
    use prismic_bms::{Chart, Lane, Note, NoteKind};
    use prismic_config::AudioConfig;
    use prismic_gpu::{ImageRgba8, TextureSetId, TextureUploader};
    use prismic_input::{KeyboardInput, LaneEvent};
    use prismic_judge::{
        GrooveGauge, JUDGE_WINDOWS, Judge, JudgeEvent, Judgment, NotePart, ScoreBoard,
    };
    use prismic_record::BestRecord;
    use prismic_render::{
        BgaState, GaugeScale, GreenNumber, LaneCover, LegacyPlaySource, NativePlayFrame,
        NativeRenderer, NoteProgress, OffsetValue, PlayObjects, RecentJudge, ScrollMap,
        SkinRenderer, SkinState, SpriteList, SystemFont, TIMING_WINDOW_COUNT, lane_beats,
        step_hi_speed,
    };
    use prismic_skin::{SkinImage, SystemOps};
    use prismic_text::{ATLAS_SIZE_PX, TextRenderer};
    use sdl3::keyboard::Keycode;

    use crate::audio_output::{PlaybackStream, StreamOptions, monotonic_now_ns};
    use crate::bga_assets::{self, BgaImageRef};
    use crate::play_skin_textures::PlaySkinTextures;
    use crate::play_values::{PlayInfo, PlayView};
    use crate::result::{NoteDistribution, NoteJudgment, PlayLog, PlayResult};
    use crate::select_skin::AtlasFont;
    use crate::song_load::{
        LoadedSong, NativePlaySkin, PlayOptions, PlaySkinModel, ScrollSettings,
    };
    use crate::texture_upload::{TEXTURE_UPLOAD_BYTES_PER_FRAME, UploadQueue};
    use crate::window::Gpu;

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
    /// IIDX START 버튼. 하이스피드 변경에만 쓰므로 입력 스레드가 아니라 창 키 이벤트로 받는다.
    const START_KEY: Keycode = Keycode::Return;
    /// START 두 번 누름으로 SUD+를 켜고 끌 때 두 누름의 최대 간격. IIDX 자료가 없어 사용자가 정했다.
    const START_DOUBLE_TAP: Duration = Duration::from_millis(300);
    /// START+스크래치 한 번에 SUD+를 내리는 흰 숫자. IIDX 자료가 없어 사용자가 정했다.
    const COVER_STEP_WHITE: u32 = 50;
    /// 오토플레이가 노트를 친 뒤 키를 누르고 있는 최소 시간. 키빔·키 눌림 연출용이다.
    /// beatoraja `JudgeManager.auto_minduration`(80ms)을 따른다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/JudgeManager.java
    const AUTOPLAY_MIN_PRESS_NS: i64 = 80 * NANOS_PER_MILLI;

    /// 매 프레임 `PlaySession::update`의 결과.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum PlayStatus {
        Playing,
        /// 곡 끝·FAILED 연출까지 끝났다. `finish`를 부른다.
        Finished,
    }

    /// 곡이 끝난 뒤의 연출. beatoraja `BMSPlayer`의 STATE_FINISHED/STATE_FAILED를 따른다.
    /// IIDX의 곡 끝 대기 시간 자료를 찾지 못해 스킨의 `#FADEOUT`·`#CLOSE`를 쓴다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/BMSPlayer.java
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Ending {
        /// 페이드아웃 타이머(2)를 켠 차트 시각. `#FADEOUT`이 지나면 결과로 간다.
        FadeOut { started_ns: i64 },
        /// FAILED 타이머(3)를 켠 차트 시각. `#CLOSE`가 지나면 결과로 간다.
        Failed { started_ns: i64 },
    }

    /// 입력 스레드가 메인 스레드로 보내는 것. 키 입력은 키빔 같은 스킨 타이머에 쓴다.
    #[derive(Debug, Clone, Copy)]
    enum PlayEvent {
        Judge(JudgeEvent),
        /// `time_ns`는 판정 오프셋을 더하지 않은 차트 시각이다.
        Lane {
            lane: Lane,
            pressed: bool,
            time_ns: i64,
            /// 거짓이면 스크래치 키 둘 중 하나만 뗐고 레인은 계속 눌려 있다. 레인 커버·키빔은 건드리지 않는다.
            lane_changed: bool,
            scratch_held: [bool; prismic_input::SCRATCH_KEY_COUNT],
        },
    }

    /// 플레이 세트에 올릴 정적 이미지: 스킨 이미지 뒤에 BGA 이미지. 다 올리면 버린다.
    struct PendingImages {
        skin: Vec<Option<SkinImage>>,
        /// `skin`과 같은 순서의 원본 경로. 경로가 있는 스킨 이미지는 VRAM 상주 텍스처로 올린다.
        skin_paths: Vec<Option<PathBuf>>,
        bga_assets: Vec<BgaAsset>,
        bga_refs: Vec<BgaImageRef>,
    }

    impl PendingImages {
        fn len(&self) -> usize {
            self.skin.len() + self.bga_refs.len()
        }

        fn image(&self, index: usize) -> Option<ImageRgba8<'_>> {
            match index.checked_sub(self.skin.len()) {
                None => {
                    let image = self.skin.get(index)?.as_ref()?;
                    Some(ImageRgba8 {
                        width: image.width,
                        height: image.height,
                        rgba: &image.rgba,
                    })
                }
                Some(bga_index) => {
                    bga_assets::image(&self.bga_assets, *self.bga_refs.get(bga_index)?)
                }
            }
        }
    }

    /// 입력 스레드를 띄우기 전까지 들고 있는 것.
    struct PendingInput {
        keyboard: Option<KeyboardInput>,
        mixer: MixerInput,
        play_events: rtrb::Producer<PlayEvent>,
    }

    /// 곡 하나의 플레이. 오디오 스트림은 `prepare`에서 열어 두고, 타임라인은 `start` 뒤 첫 `update`에서 시작한다.
    pub(crate) struct PlaySession {
        set: TextureSetId,
        upload: UploadQueue,
        pending_images: Option<PendingImages>,
        pending_input: Option<PendingInput>,
        input_thread: Option<JoinHandle<()>>,
        shared: Arc<InputShared>,
        scene: PlayScene,
        stream: Option<PlaybackStream>,
        started_at: Option<Instant>,
        /// ESC를 눌렀고 아직 처리하지 않았다.
        escape_pending: bool,
        /// 노트가 남은 채 ESC로 끝냈다. 결과는 FAILED다.
        aborted: bool,
        ending: Option<Ending>,
        /// 연출 중에 ESC를 다시 눌러 연출을 건너뛴다.
        skip_ending: bool,
        /// 곡과 판정이 모두 끝난 것을 처음 본 차트 시각. `#FINISHMARGIN`을 여기서부터 센다.
        finished_ns: Option<i64>,
        /// 스킨 `#FINISHMARGIN`·`#FADEOUT`·`#CLOSE`(ms). 스킨이 없으면 기다리지 않는다.
        finish_margin_ms: i64,
        fade_out_ms: i64,
        close_ms: i64,
    }

    impl PlaySession {
        /// 플레이 세트를 만들고, 키보드와 오디오 스트림을 연다. 이미지는 `pump_uploads`로 올린다.
        /// `best`는 이 차트의 지금까지 최고 기록이다. `text`가 있으면 스킨 글자의 글리프를 미리 만든다.
        pub(crate) fn prepare(
            loaded: LoadedSong,
            gpu: &mut Gpu<'_>,
            audio: &AudioConfig,
            scroll_settings: ScrollSettings,
            best: Option<BestRecord>,
            options: PlayOptions,
            text: Option<&mut TextRenderer>,
        ) -> Result<Self, String> {
            let ScrollSettings {
                green_number,
                lane_cover,
            } = scroll_settings;
            let LoadedSong {
                chart,
                skin,
                bank,
                timeline,
                bga,
                keyboard,
            } = loaded;
            #[cfg(target_os = "linux")]
            let keyboard = match keyboard {
                Some(mut keyboard) => {
                    let source = gpu.input_source().ok_or(
                        "no Wayland or X11 connection to the window; no keyboard input for play",
                    )?;
                    keyboard.set_source(source);
                    Some(keyboard)
                }
                None => None,
            };
            let (mut skin, native_skin) = match skin {
                Some(PlaySkinModel::Legacy(skin)) => (Some(*skin), None),
                Some(PlaySkinModel::Native(native)) => (None, Some(*native)),
                None => (None, None),
            };
            let info = PlayInfo::new(&chart, best)
                .with_lane_option(options.lane_option)
                .with_target(options.target);
            let sprite_capacity = match &native_skin {
                Some(native) => crate::skin_budget::native_sprite_capacity(
                    &native.skin.skin,
                    crate::NOTE_SPRITE_CAPACITY,
                    info.chart_sizes(),
                ),
                None => crate::skin_budget::sprite_capacity(
                    skin.as_ref(),
                    crate::NOTE_SPRITE_CAPACITY,
                    info.chart_sizes(),
                ),
            };
            gpu.ensure_sprite_capacity(sprite_capacity)
                .map_err(|error| error.to_string())?;

            let chart = Arc::new(chart);
            let scroll = ScrollMap::new(&chart.timing);
            let gauge = GrooveGauge::new(&chart);
            // 렌더러는 스킨 이미지 크기로 UV를 정하므로, 이미지를 업로드 대기열로 빼기 전에 만든다.
            let renderer = skin.as_ref().map(|skin| {
                let bar_line_beats = chart
                    .bar_lines_ns
                    .iter()
                    .map(|&time_ns| scroll.beat_at(time_ns))
                    .collect();
                let mut renderer = SkinRenderer::new(
                    skin,
                    lane_beats(green_number, chart.meta.initial_bpm, lane_cover),
                    bar_line_beats,
                );
                renderer.set_lift(lane_cover.lift_fraction());
                renderer.set_change_line_beats(
                    bpm_line_beats(&chart),
                    stop_line_beats(&chart, &scroll),
                );
                renderer.set_timing_windows(timing_windows_ms());
                renderer
            });
            let (skin_images, skin_paths) = match (&mut skin, native_skin.as_ref()) {
                (Some(skin), _) => (
                    std::mem::take(&mut skin.images),
                    std::mem::take(&mut skin.image_paths),
                ),
                (None, Some(native)) => {
                    (native.skin.images.clone(), native.skin.image_paths.clone())
                }
                (None, None) => (Vec::new(), Vec::new()),
            };
            let (bga_assets, videos) = match bga {
                Some(BgaLoadResult { assets, videos, .. }) => (assets, Some(videos)),
                None => (Vec::new(), None),
            };
            // 스트리밍 슬롯 0은 글자 아틀라스다(다른 장면 세트와 같다).
            let mut streaming_sizes_px = vec![[ATLAS_SIZE_PX, ATLAS_SIZE_PX]];
            let mut bga_refs = Vec::new();
            let bga = videos.map(|videos| {
                let (layout, refs) = bga_assets::layout(
                    &bga_assets,
                    videos.len(),
                    skin_images.len(),
                    &mut streaming_sizes_px,
                );
                bga_refs = refs;
                BgaPlayback {
                    state: BgaState::new(
                        chart.bga_events.clone(),
                        layout.sources,
                        layout.blank,
                        videos.len(),
                    ),
                    videos,
                    upload_slots: layout.upload_slots,
                }
            });
            let pending_images = PendingImages {
                skin: skin_images,
                skin_paths,
                bga_assets,
                bga_refs,
            };
            let atlas_image = pending_images.len();
            let coordinate_size_px = match (&skin, &native_skin) {
                (Some(skin), _) => [
                    skin.header.resolution.width_px,
                    skin.header.resolution.height_px,
                ],
                (None, Some(native)) => [native.skin.skin.width, native.skin.skin.height],
                (None, None) => crate::window::UNSKINNED_COORDINATE_SIZE_PX,
            };
            let set = gpu
                .create_texture_set(
                    pending_images.len(),
                    &streaming_sizes_px,
                    coordinate_size_px,
                )
                .map_err(|error| error.to_string())?;
            let upload = UploadQueue::new(set, pending_images.len());

            let mixer_config = MixerConfig::new(DEFAULT_VOICE_COUNT, audio.quantum_frames);
            let (control, mixer_input, render) =
                create_mixer(mixer_config, Arc::new(bank), timeline);
            let stream_options = StreamOptions {
                quantum_frames: mixer_config.quantum_frames(),
                target_device: audio.output_device.as_deref(),
            };
            let stream = match PlaybackStream::start(render, stream_options) {
                Ok(stream) => stream,
                Err(error) => {
                    gpu.destroy_texture_set(set);
                    return Err(error.to_string());
                }
            };

            let (play_events, play_event_receiver) =
                rtrb::RingBuffer::new(PLAY_EVENT_QUEUE_CAPACITY);
            let shared = Arc::new(InputShared {
                stop: AtomicBool::new(false),
                judge_complete: AtomicBool::new(keyboard.is_none()),
                dropped_play_events: AtomicU64::new(0),
            });
            let scene_times = match (&skin, &native_skin) {
                (Some(skin), _) => Some(SceneTimesMs {
                    play_start: skin.scene_times.play_start_ms,
                    finish_margin: skin.scene_times.finish_margin_ms,
                    fade_out: skin.scene_times.fade_out_ms,
                    close: skin.scene_times.close_ms,
                }),
                (None, Some(native)) => {
                    let scene = &native.skin.skin.scene;
                    Some(SceneTimesMs {
                        play_start: scene.play_start_ms,
                        finish_margin: scene.finish_margin_ms,
                        fade_out: scene.fade_out_ms,
                        close: scene.close_ms,
                    })
                }
                (None, None) => None,
            };
            let start_lead_ns = scene_times.map_or(START_LEAD_NS, |times| {
                START_LEAD_NS.max(i64::from(times.play_start) * NANOS_PER_MILLI)
            });
            let last_note_end_ns = info.song_length_ns();
            let (finish_margin_ms, fade_out_ms, close_ms) =
                scene_times.map_or((0, 0, 0), |times| {
                    (
                        i64::from(times.finish_margin.max(0)),
                        i64::from(times.fade_out.max(0)),
                        i64::from(times.close.max(0)),
                    )
                });
            let bar_line_beats: Vec<f64> = chart
                .bar_lines_ns
                .iter()
                .map(|&time_ns| scroll.beat_at(time_ns))
                .collect();
            let native = native_skin.map(|native| {
                NativePlay::new(
                    native,
                    lane_beats(green_number, chart.meta.initial_bpm, lane_cover),
                    bar_line_beats.clone(),
                    bpm_line_beats(&chart),
                    stop_line_beats(&chart, &scroll),
                )
            });
            let (start_sender, start_receiver) = mpsc::channel();
            let mut skin_state = SkinState::new(
                -start_lead_ns,
                last_note_end_ns,
                gauge.value_percent(),
                GAUGE_SCALE,
                bar_line_beats,
            );
            if let Some(skin) = &skin {
                skin_state.set_skin(skin);
            }
            if let Some(length_px) = native
                .as_ref()
                .and_then(|native| native.renderer.skin().lane_length_px())
            {
                skin_state.set_lane_length_px(length_px);
            }
            skin_state.set_lane_cover(false, lane_cover);
            let log = PlayLog::new(&chart);
            let mut scene = PlayScene {
                control,
                progress: vec![NoteProgress::Pending; chart.notes.len()],
                distribution: NoteDistribution::new(&chart, &log, last_note_end_ns),
                log,
                skin: renderer,
                native,
                skin_state,
                chart,
                scroll,
                start_lead_ns,
                chart_zero_frame: None,
                start_sender: Some(start_sender),
                start_receiver: Some(start_receiver),
                play_events: play_event_receiver,
                score: ScoreBoard::default(),
                gauge,
                autoplay_driver: AutoplayDriver::default(),
                bga,
                warned_cycle: false,
                requested_quantum_frames: mixer_config.quantum_frames(),
                green_number,
                lane_cover,
                start_held: false,
                last_start_press: None,
                info,
                atlas_image,
                judge_offset_ns: i64::from(options.judge_offset_ms) * NANOS_PER_MILLI,
                display_offset_ns: i64::from(options.display_offset_ms) * NANOS_PER_MILLI,
                autoplay: options.autoplay,
            };
            if let Some(text) = text {
                // 아직 한 프레임도 그리지 않아 배율을 모르면, 맞는 크기의 글리프는 첫 `draw`가 만든다.
                let screen_scale = gpu.screen_scale(coordinate_size_px).unwrap_or(1.0);
                scene.prewarm_text(text, screen_scale);
            }
            Ok(Self {
                set,
                upload,
                pending_images: Some(pending_images),
                pending_input: Some(PendingInput {
                    keyboard,
                    mixer: mixer_input,
                    play_events,
                }),
                input_thread: None,
                shared,
                scene,
                stream: Some(stream),
                started_at: None,
                escape_pending: false,
                aborted: false,
                ending: None,
                skip_ending: false,
                finished_ns: None,
                finish_margin_ms,
                fade_out_ms,
                close_ms,
            })
        }

        pub(crate) fn texture_set(&self) -> TextureSetId {
            self.set
        }

        /// 이미 VRAM에 있는 스킨 이미지는 올리지 않고 그 텍스처를 쓴다. `pump_uploads` 전에 한 번 부른다.
        pub(crate) fn bind_resident_textures(
            &mut self,
            gpu: &mut Gpu<'_>,
            textures: &PlaySkinTextures,
        ) -> Result<(), String> {
            let Some(images) = &mut self.pending_images else {
                return Ok(());
            };
            for (index, path) in images.skin_paths.iter().enumerate() {
                let Some(texture) = path.as_deref().and_then(|path| textures.resident(path)) else {
                    continue;
                };
                gpu.bind_resident_texture(self.set, index, texture)
                    .map_err(|error| error.to_string())?;
                images.skin[index] = None;
            }
            Ok(())
        }

        /// 이번 프레임 몫의 이미지를 올린다. 다 올리면 원본 이미지를 버린다.
        /// 경로가 있는 스킨 이미지는 VRAM 상주 텍스처로 올려 다음 곡에서 다시 쓴다.
        pub(crate) fn pump_uploads(
            &mut self,
            gpu: &mut Gpu<'_>,
            textures: &mut PlaySkinTextures,
        ) -> Result<(), String> {
            let Some(images) = &self.pending_images else {
                return Ok(());
            };
            self.upload
                .pump_with(
                    gpu,
                    TEXTURE_UPLOAD_BYTES_PER_FRAME,
                    |index| images.image(index),
                    |gpu, set, index, image| {
                        let Some(path) = images.skin_paths.get(index).and_then(Option::as_ref)
                        else {
                            return gpu.upload_image(set, index, image);
                        };
                        // 한 스킨이 같은 파일을 두 번 가리키면(같은 폰트를 두 번 선언 등) 먼저 올린 것을 쓴다.
                        let texture = match textures.resident(path) {
                            Some(texture) => texture,
                            None => textures.upload(gpu, path.clone(), image)?,
                        };
                        gpu.bind_resident_texture(set, index, texture)
                    },
                )
                .map_err(|error| error.to_string())?;
            if self.upload.is_done() {
                self.pending_images = None;
            }
            Ok(())
        }

        /// 텍스처를 다 올려 시작할 수 있다.
        pub(crate) fn is_ready(&self) -> bool {
            self.pending_images.is_none()
        }

        /// 입력 스레드를 띄운다. 타임라인은 다음 `update`에서 믹서 시계를 보고 시작한다.
        pub(crate) fn start(&mut self) -> Result<(), String> {
            let Some(pending) = self.pending_input.take() else {
                return Ok(());
            };
            self.started_at = Some(Instant::now());
            let Some(keyboard) = pending.keyboard else {
                return Ok(());
            };
            let Some(start_receiver) = self.scene.start_receiver.take() else {
                return Ok(());
            };
            let input_thread = InputThread {
                keyboard,
                mixer: pending.mixer,
                play_events: pending.play_events,
                shared: Arc::clone(&self.shared),
                judge_offset_ns: self.scene.judge_offset_ns,
            };
            let chart = Arc::clone(&self.scene.chart);
            let handle = std::thread::Builder::new()
                .name("play-input".into())
                .spawn(move || {
                    let shared = Arc::clone(&input_thread.shared);
                    input_thread.run(&chart, &start_receiver);
                    // 에러로 먼저 끝나도 곡 종료(믹서 종료 && 판정 완료)를 막지 않게 한다.
                    shared.judge_complete.store(true, Ordering::Release);
                })
                .map_err(|error| format!("failed to start the input thread: {error}"))?;
            self.input_thread = Some(handle);
            Ok(())
        }

        /// 매 프레임 부른다. 곡 끝·FAILED 연출이 끝나면 `Finished`, 실패면 에러다.
        pub(crate) fn update(&mut self) -> Result<PlayStatus, String> {
            let Some(started_at) = self.started_at else {
                return Ok(PlayStatus::Playing);
            };
            if self.scene.chart_zero_frame.is_none() && !self.scene.try_start_timeline() {
                if self.escape_pending {
                    self.aborted = true;
                    return Ok(PlayStatus::Finished);
                }
                if started_at.elapsed() > FIRST_CYCLE_TIMEOUT {
                    return Err(format!(
                        "PipeWire did not process its first cycle within {FIRST_CYCLE_TIMEOUT:?}"
                    ));
                }
                return Ok(PlayStatus::Playing);
            }
            self.scene.check_cycle();
            self.scene.drain_play_events();
            let Some(now_ns) = self.scene.display_now_ns() else {
                return Ok(PlayStatus::Playing);
            };
            if self.scene.autoplay && !self.aborted {
                self.scene.step_autoplay(now_ns);
            }
            // 중단한 플레이는 중단한 곳까지만 기록한다(결과 그래프에서 그 뒤를 그리지 않는다. 사용자 결정).
            if !self.aborted {
                self.scene.log.record_gauge(
                    now_ns,
                    self.scene.info.song_length_ns(),
                    self.scene.gauge.value_percent(),
                );
            }
            let judge_complete = if self.scene.autoplay {
                self.scene
                    .autoplay_driver
                    .is_complete(self.scene.chart.notes.len())
            } else {
                self.shared.judge_complete.load(Ordering::Acquire)
            };
            if self.ending.is_none() {
                if std::mem::take(&mut self.escape_pending) {
                    self.begin_ending_on_escape(judge_complete, now_ns);
                } else if judge_complete && self.scene.control.is_finished() {
                    // beatoraja `BMSPlayer`의 STATE_FINISHED처럼 곡이 끝난 뒤 스킨 `#FINISHMARGIN`만큼 기다렸다가
                    // 페이드아웃을 켠다.
                    // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/BMSPlayer.java
                    let finished_ns = *self.finished_ns.get_or_insert(now_ns);
                    if now_ns - finished_ns >= self.finish_margin_ms * NANOS_PER_MILLI {
                        self.ending = Some(Ending::FadeOut { started_ns: now_ns });
                        self.scene.skin_state.start_fadeout(now_ns);
                    }
                }
            }
            let Some(ending) = self.ending else {
                return Ok(PlayStatus::Playing);
            };
            let (started_ns, wait_ms) = match ending {
                Ending::FadeOut { started_ns } => (started_ns, self.fade_out_ms),
                Ending::Failed { started_ns } => (started_ns, self.close_ms),
            };
            let done = self.skip_ending || now_ns - started_ns >= wait_ms * NANOS_PER_MILLI;
            Ok(if done {
                PlayStatus::Finished
            } else {
                PlayStatus::Playing
            })
        }

        /// 노트를 다 판정한 뒤의 ESC는 곡 끝과 같고, 그 전이면 FAILED다(beatoraja `BMSPlayer.stopPlay`).
        fn begin_ending_on_escape(&mut self, judge_complete: bool, now_ns: i64) {
            if judge_complete {
                self.ending = Some(Ending::FadeOut { started_ns: now_ns });
                self.scene.skin_state.start_fadeout(now_ns);
                return;
            }
            self.aborted = true;
            self.ending = Some(Ending::Failed { started_ns: now_ns });
            self.scene.skin_state.start_failed(now_ns);
            // 판정과 키음을 멈춘다. 입력 스레드는 종료 플래그를 보고 끝난다.
            self.shared.stop.store(true, Ordering::Release);
            self.scene.control.send(MixerCommand::StopTimeline);
            self.scene.control.send(MixerCommand::StopAllVoices);
        }

        pub(crate) fn on_key_down(&mut self, key: Keycode) {
            match key {
                Keycode::Escape if self.ending.is_some() => self.skip_ending = true,
                Keycode::Escape => self.escape_pending = true,
                START_KEY => self.scene.on_start_pressed(Instant::now()),
                _ => {}
            }
        }

        pub(crate) fn on_key_up(&mut self, key: Keycode) {
            if key == START_KEY {
                self.scene.start_held = false;
                self.scene
                    .skin_state
                    .set_lane_cover(false, self.scene.lane_cover);
            }
        }

        /// 지금 녹색 숫자. 플레이 중 START+건반으로 바뀌었을 수 있다.
        pub(crate) fn green_number(&self) -> GreenNumber {
            self.scene.green_number
        }

        /// 지금 레인 커버. 플레이 중 START 두 번·START+스크래치로 바뀌었을 수 있다.
        pub(crate) fn lane_cover(&self) -> LaneCover {
            self.scene.lane_cover
        }

        /// `text`가 없으면 스킨 글자 중 LR2 폰트에 없는 글자를 그리지 않는다.
        pub(crate) fn draw(
            &mut self,
            sprites: &mut SpriteList,
            uploader: &mut TextureUploader<'_>,
            text: Option<&mut TextRenderer>,
            screen_scale: f32,
        ) {
            self.scene.draw(sprites, uploader, text, screen_scale);
        }

        /// 시작하지 않고 버린다. 플레이 세트를 지운다. 스레드와 오디오는 drop이 멈춘다.
        pub(crate) fn discard(self, gpu: &mut Gpu<'_>) {
            gpu.destroy_texture_set(self.set);
        }

        /// 입력 스레드와 오디오를 멈추고 결과를 출력한 뒤 플레이 세트를 지운다.
        /// 시작한 플레이였으면 결과를 돌려준다(시작하지 않은 세션은 `None`). ESC로 끝냈으면 FAILED다.
        pub(crate) fn finish(mut self, gpu: &mut Gpu<'_>) -> Option<PlayResult> {
            self.stop_threads();
            self.scene.drain_play_events();
            if let Some(bga) = &self.scene.bga
                && !bga.videos.is_empty()
            {
                let video = bga.videos.counters();
                log::info!(
                    "bga: video late frames {}, decode errors {}",
                    video.late_frames,
                    video.decode_errors
                );
            }
            self.stream = None;
            let counters = self.scene.control.counters();
            let judged_inputs = judged_input_count(&self.scene.score);
            let has_audio_trouble = counters.stolen_voices != 0
                || counters.dropped_commands != 0
                || late_play_rate_is_high(counters.late_plays, judged_inputs);
            // 문제가 있었던 플레이만 경고로 올려야 로그를 훑을 때 눈에 띈다.
            log::log!(
                if has_audio_trouble {
                    log::Level::Warn
                } else {
                    log::Level::Info
                },
                "audio: playback finished, stolen voices {}, dropped commands {}, late plays {}, last cycle {} frames",
                counters.stolen_voices,
                counters.dropped_commands,
                counters.late_plays,
                counters.last_cycle_frames
            );
            log_audio_timing(
                &counters,
                self.scene.requested_quantum_frames,
                self.scene.chart_zero_frame,
                if has_audio_trouble {
                    log::Level::Warn
                } else {
                    log::Level::Info
                },
            );
            gpu.destroy_texture_set(self.set);
            self.started_at?;
            print_score(
                &self.scene.score,
                &self.scene.gauge,
                self.shared.dropped_play_events.load(Ordering::Relaxed),
            );
            Some(
                PlayResult::new(
                    &self.scene.chart,
                    &self.scene.score,
                    &self.scene.gauge,
                    self.aborted,
                    std::mem::take(&mut self.scene.log),
                )
                .with_autoplay(self.scene.autoplay)
                .with_lane_option(self.scene.info.lane_option())
                .with_target(self.scene.info.target()),
            )
        }

        fn stop_threads(&mut self) {
            self.shared.stop.store(true, Ordering::Release);
            // 입력 스레드가 시작 시각을 기다리는 중이면 송신자를 버려 깨운다.
            self.scene.start_sender = None;
            if let Some(handle) = self.input_thread.take()
                && handle.join().is_err()
            {
                log::error!("input thread panicked");
            }
        }
    }

    impl Drop for PlaySession {
        fn drop(&mut self) {
            self.stop_threads();
        }
    }

    /// 입력이 키음을 예약하는 경우를 판정 수로 근사한다. 놓친 노트(POOR)는 입력이 없어 조금 부풀려진다.
    fn judged_input_count(score: &ScoreBoard) -> u32 {
        [
            Judgment::PGreat,
            Judgment::Great,
            Judgment::Good,
            Judgment::Bad,
            Judgment::Poor,
            Judgment::EmptyPoor,
        ]
        .into_iter()
        .map(|judgment| score.count(judgment))
        .sum()
    }

    /// 늦은 재생이 입력의 5%를 넘을 때만 경고한다. 기준값은 실측 전 추정이라 조정 대상이다.
    fn late_play_rate_is_high(late_plays: u64, judged_inputs: u32) -> bool {
        late_plays * LATE_PLAY_WARN_DENOMINATOR > u64::from(judged_inputs)
    }

    fn ms_from_ns(ns: i64) -> f64 {
        ns as f64 / 1_000_000.0
    }

    fn ms_from_frames(frames: u64) -> f64 {
        frames as f64 * 1000.0 / f64::from(MIXER_SAMPLE_RATE_HZ)
    }

    fn summary_text(summary: Option<NsSummary>) -> String {
        summary.map_or_else(
            || "n/a".to_owned(),
            |summary| {
                format!(
                    "min {:.2} avg {:.2} max {:.2} ms",
                    ms_from_ns(summary.min_ns),
                    ms_from_ns(summary.average_ns),
                    ms_from_ns(summary.max_ns)
                )
            },
        )
    }

    fn late_histogram_text(histogram: &[u64; LATE_BUCKET_COUNT]) -> String {
        let mut text = String::new();
        let mut lower_ms = 0.0;
        for (index, count) in histogram.iter().enumerate() {
            if index > 0 {
                text.push_str(", ");
            }
            match LATE_BUCKET_UPPER_FRAMES.get(index) {
                Some(&upper) => {
                    let upper_ms = ms_from_frames(upper);
                    text.push_str(&format!("{lower_ms:.0}-{upper_ms:.0} ms {count}"));
                    lower_ms = upper_ms;
                }
                None => text.push_str(&format!("{lower_ms:.0}+ ms {count}")),
            }
        }
        text
    }

    // 키음 지연 진단. 늦은 재생이 왜 생기는지 나눠 보려고 남긴다(docs/adr/0029-logging.md).
    fn log_audio_timing(
        counters: &MixerCounters,
        quantum_frames: u32,
        chart_zero_frame: Option<u64>,
        level: log::Level,
    ) {
        let average_late_frames = counters
            .total_late_frames
            .checked_div(counters.past_schedule_plays)
            .unwrap_or(0);
        let max_late_chart_text = match chart_zero_frame {
            Some(zero_frame) if counters.past_schedule_plays > 0 => format!(
                "{:.3} s",
                chart_ns_from_frame(counters.max_late_start_frame, zero_frame) as f64
                    / 1_000_000_000.0
            ),
            _ => "n/a".to_owned(),
        };
        log::log!(
            level,
            "audio: input schedule delay {:.2} ms, output latency {}, callback lag {}",
            ms_from_ns(input_schedule_delay_ns(quantum_frames)),
            summary_text(counters.output_latency),
            summary_text(counters.callback_lag)
        );
        log::log!(
            level,
            "audio: past-schedule plays {}, late avg {:.2} ms, max {:.2} ms at chart {max_late_chart_text}, histogram {}",
            counters.past_schedule_plays,
            ms_from_frames(average_late_frames),
            ms_from_frames(counters.max_late_frames),
            late_histogram_text(&counters.late_histogram)
        );
    }

    fn print_score(score: &ScoreBoard, gauge: &GrooveGauge, dropped_play_events: u64) {
        log::info!(
            "result: PGREAT {} GREAT {} GOOD {} BAD {} POOR {} (empty POOR {}), max combo {}, EX score {}, dropped play events {dropped_play_events}",
            score.count(Judgment::PGreat),
            score.count(Judgment::Great),
            score.count(Judgment::Good),
            score.count(Judgment::Bad),
            score.count(Judgment::Poor),
            score.count(Judgment::EmptyPoor),
            score.max_combo(),
            score.ex_score(),
        );
        log::info!(
            "result: gauge {:.1}% ({})",
            gauge.value_percent(),
            if gauge.is_clear() { "CLEAR" } else { "FAILED" }
        );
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

    /// 입력 스레드와 메인 스레드가 같이 보는 상태.
    struct InputShared {
        stop: AtomicBool,
        judge_complete: AtomicBool,
        dropped_play_events: AtomicU64,
    }

    /// 입력을 받는 즉시 판정하고 키음을 예약한다. 게임 루프(vsync) 주기를 기다리지 않아 키음 지연이 프레임 길이에 묶이지 않는다.
    struct InputThread {
        keyboard: KeyboardInput,
        mixer: MixerInput,
        play_events: rtrb::Producer<PlayEvent>,
        shared: Arc<InputShared>,
        judge_offset_ns: i64,
    }

    impl InputThread {
        fn run(self, chart: &Chart, start: &mpsc::Receiver<u64>) {
            let Self {
                keyboard,
                mut mixer,
                mut play_events,
                shared,
                judge_offset_ns,
            } = self;
            let mut keyboard = match keyboard.listen() {
                Ok(keyboard) => keyboard,
                Err(error) => {
                    log::error!("failed to listen to the keyboard: {error}");
                    return;
                }
            };
            // 메인이 타임라인을 시작하기 전에 세션이 끝나면 송신자가 사라져 여기서 끝난다.
            let Ok(chart_zero_frame) = start.recv() else {
                return;
            };
            let Some(mut clock) = mixer.clock() else {
                log::error!("input thread started before the audio clock");
                return;
            };
            // 시작 신호를 기다리는 동안(READY 연출 중) 쌓인 입력은 옛 시각을 달고 있어, 판정하면 키음이
            // 수백 ms 늦게 몰아서 난다(실측 128~590ms). 판정·키음 없이 레인 상태만 넘기고 버린다.
            let mut emit = |event: PlayEvent| {
                if play_events.push(event).is_err() {
                    shared.dropped_play_events.fetch_add(1, Ordering::Relaxed);
                }
            };
            let discarded = keyboard.wait(Some(Duration::ZERO), &mut |lane_event: LaneEvent| {
                emit_lane_state(&clock, chart_zero_frame, lane_event, &mut emit);
            });
            if let Err(error) = discarded {
                log::error!("keyboard wait failed: {error}");
                return;
            }
            let mut judge = Judge::new(chart);
            let mut input_path = InputPathStats::default();
            let mixer = &mut mixer;
            while !shared.stop.load(Ordering::Acquire) {
                let now_ns =
                    chart_time_ns(&clock, monotonic_now_ns(), chart_zero_frame) + judge_offset_ns;
                let timeout = judge
                    .next_deadline_ns()
                    .map_or(MAX_INPUT_WAIT, |deadline_ns| {
                        let wait_ns = u64::try_from(deadline_ns - now_ns).unwrap_or(0);
                        Duration::from_nanos(wait_ns).min(MAX_INPUT_WAIT)
                    });
                let mut on_lane = |lane_event: LaneEvent| {
                    let keysound_chart_ns = handle_lane_event(
                        &mut judge,
                        mixer,
                        &clock,
                        chart_zero_frame,
                        judge_offset_ns,
                        lane_event,
                        &mut emit,
                    );
                    if let Some(chart_ns) = keysound_chart_ns {
                        input_path.record(monotonic_now_ns() - lane_event.time_ns, chart_ns);
                    }
                };
                let waited = keyboard.wait(Some(timeout), &mut on_lane);
                // 마감 시각을 재기 전에 이미 찍힌 입력을 마저 읽는다. 놓침 판정보다 이른 입력이 늦게 처리되지 않게 하려는 것이다.
                let mono_now_ns = monotonic_now_ns();
                let drained = keyboard.wait(Some(Duration::ZERO), &mut on_lane);
                if let Err(error) = waited.and(drained) {
                    log::error!("keyboard wait failed: {error}");
                    return;
                }
                if let Some(latest) = mixer.clock() {
                    clock = latest;
                }
                judge.advance(
                    chart_time_ns(&clock, mono_now_ns, chart_zero_frame) + judge_offset_ns,
                    &mut |event| emit(PlayEvent::Judge(event)),
                );
                if judge.is_complete() {
                    shared.judge_complete.store(true, Ordering::Release);
                }
            }
            input_path.log();
        }
    }

    // 입력 이벤트 시각(LaneEvent::time_ns)부터 키음 명령을 큐에 넣은 순간까지. 입력 스레드 혼자 쓴다.
    struct InputPathStats {
        min_ns: i64,
        max_ns: i64,
        max_chart_ns: i64,
        total_ns: i64,
        count: i64,
    }

    impl Default for InputPathStats {
        fn default() -> Self {
            Self {
                min_ns: i64::MAX,
                max_ns: i64::MIN,
                max_chart_ns: 0,
                total_ns: 0,
                count: 0,
            }
        }
    }

    impl InputPathStats {
        fn record(&mut self, path_ns: i64, chart_ns: i64) {
            self.min_ns = self.min_ns.min(path_ns);
            if path_ns > self.max_ns {
                self.max_ns = path_ns;
                self.max_chart_ns = chart_ns;
            }
            self.total_ns += path_ns;
            self.count += 1;
        }

        fn log(&self) {
            if self.count == 0 {
                return;
            }
            log::info!(
                "audio: input path min {:.2} avg {:.2} max {:.2} ms (max at chart {:.3} s), keysound inputs {}",
                ms_from_ns(self.min_ns),
                ms_from_ns(self.total_ns / self.count),
                ms_from_ns(self.max_ns),
                self.max_chart_ns as f64 / 1_000_000_000.0,
                self.count
            );
        }
    }

    /// BPM이 바뀌는 자리(beat). STOP이 끝난 뒤 같은 BPM으로 이어지는 구간은 빼고, beatoraja `LaneRenderer`처럼
    /// 앞 구간과 BPM이 다를 때만 넣는다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/LaneRenderer.java
    fn bpm_line_beats(chart: &Chart) -> Vec<f64> {
        chart
            .timing
            .windows(2)
            .filter(|pair| pair[1].bpm != pair[0].bpm)
            .map(|pair| pair[1].beat)
            .collect()
    }

    fn stop_line_beats(chart: &Chart, scroll: &ScrollMap) -> Vec<f64> {
        chart
            .stops
            .iter()
            .map(|stop| scroll.beat_at(stop.time_ns))
            .collect()
    }

    /// 타이밍 그래프의 판정 창 띠(ms, FAST가 양수). 판정에 쓰는 폭을 그대로 보여준다.
    fn timing_windows_ms() -> [[i64; 2]; TIMING_WINDOW_COUNT] {
        JUDGE_WINDOWS.map(|window| {
            [
                -window.late_ns / NANOS_PER_MILLI,
                window.early_ns / NANOS_PER_MILLI,
            ]
        })
    }

    /// 단조 시계(믹서 시계와 같은 축) 입력 시각을 믹서 시계로 차트 시각에 옮긴다.
    fn chart_time_ns(clock: &ClockSnapshot, mono_ns: i64, chart_zero_frame: u64) -> i64 {
        chart_ns_from_frame(clock.frame_at(mono_ns), chart_zero_frame)
    }

    // 키음을 예약했으면 그 입력의 차트 시각(ns)을 돌려준다. 입력 경로 지연 진단용이다.
    fn handle_lane_event(
        judge: &mut Judge,
        mixer: &mut MixerInput,
        clock: &ClockSnapshot,
        chart_zero_frame: u64,
        judge_offset_ns: i64,
        lane_event: LaneEvent,
        emit: &mut impl FnMut(PlayEvent),
    ) -> Option<i64> {
        let chart_ns = emit_lane_state(clock, chart_zero_frame, lane_event, emit);
        if !lane_event.lane_changed {
            return None;
        }
        let time_ns = chart_ns + judge_offset_ns;
        let mut emit_judge = |event| emit(PlayEvent::Judge(event));
        let keysound = if lane_event.pressed {
            judge.press(lane_event.lane, time_ns, &mut emit_judge)
        } else {
            judge.release(lane_event.lane, time_ns, &mut emit_judge)
        };
        let keysound = keysound?;
        mixer.play_for_input(keysound.0, lane_event.time_ns);
        Some(chart_ns)
    }

    // 레인 누름·뗌을 메인 스레드에 넘기고 그 차트 시각(ns)을 돌려준다.
    fn emit_lane_state(
        clock: &ClockSnapshot,
        chart_zero_frame: u64,
        lane_event: LaneEvent,
        emit: &mut impl FnMut(PlayEvent),
    ) -> i64 {
        let chart_ns = chart_time_ns(clock, lane_event.time_ns, chart_zero_frame);
        emit(PlayEvent::Lane {
            lane: lane_event.lane,
            pressed: lane_event.pressed,
            time_ns: chart_ns,
            lane_changed: lane_event.lane_changed,
            scratch_held: lane_event.scratch_held,
        });
        chart_ns
    }

    /// 스킨 장면 시간(ms). 옛 모델과 자체 형식에서 같은 값만 모은다.
    #[derive(Debug, Clone, Copy)]
    struct SceneTimesMs {
        play_start: i32,
        finish_margin: i32,
        fade_out: i32,
        close: i32,
    }

    /// 자체 형식 스킨을 그리는 데 필요한 것(docs/adr/0040-native-skin-format.md).
    struct NativePlay {
        renderer: NativeRenderer,
        system_ops: SystemOps,
        custom_offsets: Vec<OffsetValue>,
        visible_beats: f64,
        bar_line_beats: Vec<f64>,
        bpm_line_beats: Vec<f64>,
        stop_line_beats: Vec<f64>,
    }

    impl NativePlay {
        fn new(
            native: NativePlaySkin,
            visible_beats: f64,
            bar_line_beats: Vec<f64>,
            bpm_line_beats: Vec<f64>,
            stop_line_beats: Vec<f64>,
        ) -> Self {
            let NativePlaySkin {
                skin,
                system_ops,
                custom_offsets,
            } = native;
            let sizes: Vec<_> = skin
                .images
                .iter()
                .map(|image| image.as_ref().map(|image| [image.width, image.height]))
                .collect();
            let mut renderer = NativeRenderer::new(skin.skin, &sizes);
            renderer.reset();
            Self {
                renderer,
                system_ops,
                custom_offsets,
                visible_beats,
                bar_line_beats,
                bpm_line_beats,
                stop_line_beats,
            }
        }
    }

    struct PlayScene {
        control: MixerControl,
        chart: Arc<Chart>,
        scroll: ScrollMap,
        skin: Option<SkinRenderer>,
        /// 자체 형식 스킨. `skin`과 함께 있지 않다.
        native: Option<NativePlay>,
        skin_state: SkinState,
        /// 플레이를 시작한 뒤 차트 시각 0까지의 시간. 스킨 `#PLAYSTART`(READY 연출)보다 짧지 않다.
        start_lead_ns: i64,
        /// 오디오 시계가 처음 생긴 프레임에 정한다. 준비 시간 때문에 곡 앞부분을 놓치지 않게 하려는 것이다.
        chart_zero_frame: Option<u64>,
        start_sender: Option<mpsc::Sender<u64>>,
        /// 입력 스레드에 넘기기 전까지 들고 있는다.
        start_receiver: Option<mpsc::Receiver<u64>>,
        play_events: rtrb::Consumer<PlayEvent>,
        score: ScoreBoard,
        gauge: GrooveGauge,
        progress: Vec<NoteProgress>,
        /// 결과 화면 그래프·통계용 기록.
        log: PlayLog,
        /// 스킨 노트 분포 그래프. 판정할 때마다 칸만 옮긴다.
        distribution: NoteDistribution,
        autoplay_driver: AutoplayDriver,
        bga: Option<BgaPlayback>,
        warned_cycle: bool,
        requested_quantum_frames: u32,
        green_number: GreenNumber,
        lane_cover: LaneCover,
        start_held: bool,
        /// 마지막 START 누름(두 번 누름 판정용). 두 번 누름을 처리하면 지운다.
        last_start_press: Option<Instant>,
        info: PlayInfo,
        /// 시스템 폰트 글자 아틀라스의 GPU 이미지 번호.
        atlas_image: usize,
        judge_offset_ns: i64,
        display_offset_ns: i64,
        autoplay: bool,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum AutoplayAction {
        Press {
            lane: Lane,
            time_ns: i64,
        },
        Release {
            lane: Lane,
            time_ns: i64,
        },
        /// 노트 시각(CN 끝은 끝 시각)에 친 PGREAT.
        Judge {
            note_index: u32,
            part: NotePart,
        },
    }

    #[derive(Debug, Clone, Copy)]
    struct AutoplayHold {
        note_index: u32,
        end_time_ns: i64,
        release_ns: i64,
    }

    /// 오토플레이 입력을 차트 시각 순서대로 만든다. 지뢰는 밟지 않는다.
    /// 레인을 누르고 있는데 다음 노트가 오면 떼었다가 다시 눌러 키빔을 새로 켠다.
    #[derive(Debug, Default)]
    struct AutoplayDriver {
        next_note: usize,
        holds: [Option<AutoplayHold>; Lane::COUNT],
        release_ns: [Option<i64>; Lane::COUNT],
    }

    impl AutoplayDriver {
        /// `notes`는 시각 순서다. 같은 프레임에 여러 동작이 생기면 시각이 이른 것부터 낸다.
        fn step(&mut self, notes: &[Note], now_ns: i64, mut emit: impl FnMut(AutoplayAction)) {
            loop {
                let release = earliest_due(&self.release_ns, now_ns, |time_ns| *time_ns);
                let tail = earliest_due(&self.holds, now_ns, |hold| hold.end_time_ns);
                let head = notes
                    .get(self.next_note)
                    .filter(|note| note.time_ns <= now_ns)
                    .map(|note| note.time_ns);
                let release_ns = release.map_or(i64::MAX, |(_, time_ns)| time_ns);
                let tail_ns = tail.map_or(i64::MAX, |(_, time_ns)| time_ns);
                let head_ns = head.unwrap_or(i64::MAX);
                if let Some((lane, time_ns)) = release
                    && release_ns <= tail_ns
                    && release_ns <= head_ns
                {
                    self.release_ns[lane] = None;
                    emit(AutoplayAction::Release {
                        lane: Lane::ALL[lane],
                        time_ns,
                    });
                } else if let Some((lane, time_ns)) = tail
                    && tail_ns <= head_ns
                {
                    if let Some(hold) = self.holds[lane].take() {
                        emit(AutoplayAction::Judge {
                            note_index: hold.note_index,
                            part: NotePart::Tail,
                        });
                        self.release_ns[lane] = Some(hold.release_ns.max(time_ns));
                    }
                } else if head.is_some() {
                    let note_index = self.next_note;
                    self.next_note += 1;
                    self.hit_head(&notes[note_index], note_index as u32, &mut emit);
                } else {
                    return;
                }
            }
        }

        fn hit_head(
            &mut self,
            note: &Note,
            note_index: u32,
            emit: &mut impl FnMut(AutoplayAction),
        ) {
            let lane = note.lane.index();
            let end_time_ns = match note.kind {
                NoteKind::Mine { .. } => return,
                NoteKind::Normal => None,
                NoteKind::Long { end_time_ns, .. } => Some(end_time_ns),
            };
            if self.release_ns[lane].take().is_some() || self.holds[lane].is_some() {
                emit(AutoplayAction::Release {
                    lane: note.lane,
                    time_ns: note.time_ns,
                });
            }
            emit(AutoplayAction::Press {
                lane: note.lane,
                time_ns: note.time_ns,
            });
            emit(AutoplayAction::Judge {
                note_index,
                part: NotePart::Head,
            });
            let min_release_ns = note.time_ns + AUTOPLAY_MIN_PRESS_NS;
            match end_time_ns {
                Some(end_time_ns) => {
                    // CN 끝에서 떼는데, 짧은 CN도 최소 누름 시간은 지킨다.
                    self.holds[lane] = Some(AutoplayHold {
                        note_index,
                        end_time_ns,
                        release_ns: min_release_ns.max(end_time_ns),
                    });
                }
                None => self.release_ns[lane] = Some(min_release_ns),
            }
        }

        /// 모든 노트를 쳤고 CN도 다 끝났다.
        fn is_complete(&self, note_count: usize) -> bool {
            self.next_note >= note_count && self.holds.iter().all(Option::is_none)
        }
    }

    /// 레인별 예정 중 `now_ns`까지 된 가장 이른 것의 (레인, 시각).
    fn earliest_due<T>(
        slots: &[Option<T>; Lane::COUNT],
        now_ns: i64,
        time_of: impl Fn(&T) -> i64,
    ) -> Option<(usize, i64)> {
        slots
            .iter()
            .enumerate()
            .filter_map(|(lane, slot)| slot.as_ref().map(|value| (lane, time_of(value))))
            .filter(|&(_, time_ns)| time_ns <= now_ns)
            .min_by_key(|&(_, time_ns)| time_ns)
    }

    /// 시스템 폰트가 없을 때(폰트를 찾지 못한 CLI 경로) 쓴다. 글자를 그리지 않는다.
    struct NoFont;

    impl SystemFont for NoFont {
        fn advance_px(&mut self, _ch: char, _px_size: u16) -> f32 {
            0.0
        }

        fn draw_char(
            &mut self,
            _ch: char,
            _top_left_px: [f32; 2],
            _px_size: u16,
            _x_scale: f32,
            _color: [f32; 4],
            _out: &mut SpriteList,
        ) {
        }
    }

    impl PlayScene {
        /// 오디오 시계가 아직 없으면 `false`다. 메인 스레드를 막지 않도록 기다리지 않고 다음 프레임에 다시 본다.
        fn try_start_timeline(&mut self) -> bool {
            let Some(clock) = self.control.clock() else {
                return false;
            };
            let chart_zero_frame = clock.frame_at(monotonic_now_ns() + self.start_lead_ns);
            self.control
                .send(MixerCommand::StartTimeline { chart_zero_frame });
            if let Some(sender) = self.start_sender.take() {
                // 입력 스레드가 없으면(오토플레이) 수신자가 없어 실패하지만 문제없다.
                let _ = sender.send(chart_zero_frame);
            }
            self.chart_zero_frame = Some(chart_zero_frame);
            true
        }

        fn check_cycle(&mut self) {
            let cycle_frames = self.control.counters().last_cycle_frames;
            let requested_frames = self.requested_quantum_frames;
            if !self.warned_cycle && cycle_frames > requested_frames {
                log::warn!(
                    "actual cycle is {cycle_frames} frames, longer than the requested {requested_frames}; input schedule delay may be too short"
                );
                self.warned_cycle = true;
            }
        }

        fn drain_play_events(&mut self) {
            while let Ok(event) = self.play_events.pop() {
                match event {
                    PlayEvent::Judge(event) => {
                        self.apply_judge_event(&event, self.judge_offset_ns);
                    }
                    PlayEvent::Lane {
                        lane,
                        pressed,
                        time_ns,
                        lane_changed,
                        scratch_held,
                    } => {
                        if lane == Lane::Scratch {
                            self.skin_state.set_scratch_keys(scratch_held);
                        }
                        if !lane_changed {
                            continue;
                        }
                        self.skin_state.on_key(lane.index(), pressed, time_ns);
                        if pressed && self.start_held {
                            if lane == Lane::Scratch {
                                self.set_lane_cover(self.lane_cover.lower_sudden(COVER_STEP_WHITE));
                            } else {
                                self.change_hi_speed(lane);
                            }
                        }
                    }
                }
            }
        }

        /// IIDX: START를 두 번 누르면 SUD+를 켜고 끈다. 키 반복으로 들어온 누름은 무시한다.
        /// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000
        fn on_start_pressed(&mut self, now: Instant) {
            if self.start_held {
                return;
            }
            self.start_held = true;
            let double_tap = self
                .last_start_press
                .is_some_and(|last| now.duration_since(last) <= START_DOUBLE_TAP);
            if double_tap {
                self.last_start_press = None;
                self.set_lane_cover(self.lane_cover.toggle_sudden_plus());
            } else {
                self.last_start_press = Some(now);
                self.skin_state.set_lane_cover(true, self.lane_cover);
            }
        }

        /// 녹색 숫자는 그대로 두고 레인 전체 길이(beat)만 다시 정한다(IIDX FHS).
        /// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「ハイスピード」 항목)
        fn set_lane_cover(&mut self, lane_cover: LaneCover) {
            self.lane_cover = lane_cover;
            self.skin_state.set_lane_cover(self.start_held, lane_cover);
            let visible_beats =
                lane_beats(self.green_number, self.chart.meta.initial_bpm, lane_cover);
            if let Some(skin) = &mut self.skin {
                skin.set_visible_beats(visible_beats);
            }
            if let Some(native) = &mut self.native {
                native.visible_beats = visible_beats;
            }
        }

        /// IIDX START+건반 하이스피드 변경. 검은 건반은 빠르게, 흰 건반은 느리게 한다.
        /// https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000 (「ハイスピード」 항목)
        fn change_hi_speed(&mut self, lane: Lane) {
            let faster = match lane {
                Lane::Key2 | Lane::Key4 | Lane::Key6 => true,
                Lane::Key1 | Lane::Key3 | Lane::Key5 | Lane::Key7 => false,
                Lane::Scratch => return,
            };
            let base_bpm = self.chart.meta.initial_bpm;
            let green_number = step_hi_speed(self.green_number, base_bpm, self.lane_cover, faster);
            if green_number == self.green_number {
                return;
            }
            self.green_number = green_number;
            let visible_beats = lane_beats(green_number, base_bpm, self.lane_cover);
            if let Some(skin) = &mut self.skin {
                skin.set_visible_beats(visible_beats);
            }
            if let Some(native) = &mut self.native {
                native.visible_beats = visible_beats;
            }
            log::info!(
                "green number {} (HS {:.2})",
                green_number.0,
                green_number.hi_speed(base_bpm, self.lane_cover)
            );
        }

        /// `judge_offset_ns`는 `event.offset_ns`에 들어 있는 판정 오프셋이다.
        fn apply_judge_event(&mut self, event: &JudgeEvent, judge_offset_ns: i64) {
            self.log.record_judge(event);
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
            let time_ns = note_time_ns + event.offset_ns - judge_offset_ns;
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
            if event.judgment != Judgment::EmptyPoor {
                self.distribution.record(
                    note_time_ns,
                    NoteJudgment {
                        judgment: event.judgment,
                        offset_ns: event.offset_ns,
                    },
                );
            }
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
            if self.info.is_full_combo(&self.score) {
                self.skin_state.on_full_combo(time_ns);
            }
        }

        /// 오토플레이는 판정 윈도우를 계산하지 않고 노트마다 PGREAT를 낸다. 입력 스레드가 없으므로
        /// 메인 스레드가 일반 플레이와 같은 경로(`apply_judge_event`, `on_key`)로 넘긴다.
        fn step_autoplay(&mut self, now_ns: i64) {
            let chart = Arc::clone(&self.chart);
            let mut driver = std::mem::take(&mut self.autoplay_driver);
            driver.step(&chart.notes, now_ns, |action| match action {
                AutoplayAction::Press { lane, time_ns } => {
                    self.skin_state.on_key(lane.index(), true, time_ns);
                }
                AutoplayAction::Release { lane, time_ns } => {
                    self.skin_state.on_key(lane.index(), false, time_ns);
                }
                AutoplayAction::Judge { note_index, part } => {
                    let event = JudgeEvent {
                        note_index,
                        part,
                        judgment: Judgment::PGreat,
                        offset_ns: 0,
                    };
                    self.apply_judge_event(&event, 0);
                }
            });
            self.autoplay_driver = driver;
        }

        /// 지금 화면에 보이는 차트 시각(디스플레이 오프셋 포함). 타임라인을 시작하기 전이면 `None`.
        /// 화면 시각은 오디오 시계로 잰다. 프레임 간격을 누적하지 않는다.
        fn display_now_ns(&self) -> Option<i64> {
            let chart_zero_frame = self.chart_zero_frame?;
            let clock = self.control.clock()?;
            let heard_frame = clock.frame_at(monotonic_now_ns());
            Some(chart_ns_from_frame(heard_frame, chart_zero_frame) + self.display_offset_ns)
        }

        /// 스킨 글자의 글리프를 미리 만든다.
        fn prewarm_text(&mut self, text: &mut TextRenderer, screen_scale: f32) {
            let now_ns = 0;
            let view = PlayView {
                info: &self.info,
                score: &self.score,
                scroll: &self.scroll,
                green_number: self.green_number,
                lane_cover: self.lane_cover,
                distribution: &self.distribution,
                now_ns,
            };
            let mut system = AtlasFont {
                text,
                image: self.atlas_image,
            };
            if let Some(skin) = &self.skin {
                skin.prewarm_text(&view, &mut system);
            }
            if let Some(native) = &mut self.native {
                let source = LegacyPlaySource {
                    state: &self.skin_state,
                    values: &view,
                    system_ops: &native.system_ops,
                    custom_offsets: &native.custom_offsets,
                    timing_windows_ms: timing_windows_ms(),
                    now_ns,
                };
                native
                    .renderer
                    .prewarm_text(&source, &mut system, screen_scale);
            }
        }

        fn draw(
            &mut self,
            sprites: &mut SpriteList,
            uploader: &mut TextureUploader<'_>,
            text: Option<&mut TextRenderer>,
            screen_scale: f32,
        ) {
            let Some(now_ns) = self.display_now_ns() else {
                return;
            };
            if let Some(bga) = &mut self.bga {
                bga.update(now_ns, uploader);
            }
            if self.skin.is_none() && self.native.is_none() {
                return;
            }
            let view = PlayView {
                info: &self.info,
                score: &self.score,
                scroll: &self.scroll,
                green_number: self.green_number,
                lane_cover: self.lane_cover,
                distribution: &self.distribution,
                now_ns,
            };
            self.skin_state.set_now_dj_level(view.now_dj_level());
            let current_beat = self.scroll.beat_at(now_ns);
            self.skin_state.update(now_ns, current_beat);
            let mut atlas_font;
            let system: &mut dyn SystemFont = match text {
                Some(text) => {
                    atlas_font = AtlasFont {
                        text,
                        image: self.atlas_image,
                    };
                    &mut atlas_font
                }
                None => &mut NoFont,
            };
            let bga = self.bga.as_ref().map(|bga| &bga.state);
            if let Some(native) = &mut self.native {
                let source = LegacyPlaySource {
                    state: &self.skin_state,
                    values: &view,
                    system_ops: &native.system_ops,
                    custom_offsets: &native.custom_offsets,
                    timing_windows_ms: timing_windows_ms(),
                    now_ns,
                };
                let frame = NativePlayFrame {
                    notes: &self.chart.notes,
                    progress: &self.progress,
                    current_beat,
                    visible_beats: native.visible_beats,
                    bar_line_beats: &native.bar_line_beats,
                    bpm_line_beats: &native.bpm_line_beats,
                    stop_line_beats: &native.stop_line_beats,
                    bga,
                };
                native
                    .renderer
                    .draw(now_ns, &source, Some(&frame), system, sprites, screen_scale);
                return;
            }
            let Some(skin) = self.skin.as_mut() else {
                return;
            };
            skin.draw(
                &self.skin_state,
                PlayObjects {
                    notes: &self.chart.notes,
                    progress: &self.progress,
                    bga,
                    values: &view,
                },
                system,
                now_ns,
                current_beat,
                sprites,
            );
        }
    }

    #[cfg(test)]
    mod autoplay_tests {
        use super::*;

        const MS: i64 = NANOS_PER_MILLI;

        fn note(lane: Lane, time_ns: i64, kind: NoteKind) -> Note {
            Note {
                lane,
                time_ns,
                beat: 0.0,
                keysound: None,
                kind,
            }
        }

        fn long(lane: Lane, time_ns: i64, end_time_ns: i64) -> Note {
            note(
                lane,
                time_ns,
                NoteKind::Long {
                    end_time_ns,
                    end_beat: 0.0,
                    end_keysound: None,
                },
            )
        }

        fn step(driver: &mut AutoplayDriver, notes: &[Note], now_ns: i64) -> Vec<AutoplayAction> {
            let mut actions = Vec::new();
            driver.step(notes, now_ns, |action| actions.push(action));
            actions
        }

        #[test]
        fn normal_note_presses_judges_and_releases_after_min_press() {
            let notes = [note(Lane::Key1, 100 * MS, NoteKind::Normal)];
            let mut driver = AutoplayDriver::default();
            assert!(step(&mut driver, &notes, 99 * MS).is_empty());
            assert_eq!(
                step(&mut driver, &notes, 100 * MS),
                [
                    AutoplayAction::Press {
                        lane: Lane::Key1,
                        time_ns: 100 * MS
                    },
                    AutoplayAction::Judge {
                        note_index: 0,
                        part: NotePart::Head
                    },
                ]
            );
            assert!(driver.is_complete(notes.len()));
            assert!(step(&mut driver, &notes, 179 * MS).is_empty());
            assert_eq!(
                step(&mut driver, &notes, 500 * MS),
                [AutoplayAction::Release {
                    lane: Lane::Key1,
                    time_ns: 180 * MS
                }]
            );
        }

        #[test]
        fn long_note_judges_tail_at_end_and_releases_there() {
            let notes = [long(Lane::Scratch, 0, 500 * MS)];
            let mut driver = AutoplayDriver::default();
            step(&mut driver, &notes, 0);
            assert!(!driver.is_complete(notes.len()));
            assert!(step(&mut driver, &notes, 499 * MS).is_empty());
            assert_eq!(
                step(&mut driver, &notes, 1000 * MS),
                [
                    AutoplayAction::Judge {
                        note_index: 0,
                        part: NotePart::Tail
                    },
                    AutoplayAction::Release {
                        lane: Lane::Scratch,
                        time_ns: 500 * MS
                    },
                ]
            );
            assert!(driver.is_complete(notes.len()));
        }

        #[test]
        fn short_long_note_keeps_min_press() {
            let notes = [long(Lane::Key2, 0, 10 * MS)];
            let mut driver = AutoplayDriver::default();
            let actions = step(&mut driver, &notes, 1000 * MS);
            assert_eq!(
                actions.last(),
                Some(&AutoplayAction::Release {
                    lane: Lane::Key2,
                    time_ns: AUTOPLAY_MIN_PRESS_NS
                })
            );
        }

        #[test]
        fn repeated_note_releases_before_pressing_again_in_time_order() {
            let notes = [
                note(Lane::Key3, 0, NoteKind::Normal),
                note(Lane::Key3, 50 * MS, NoteKind::Normal),
                note(Lane::Key4, 60 * MS, NoteKind::Mine { damage_raw: 1 }),
            ];
            let mut driver = AutoplayDriver::default();
            let actions = step(&mut driver, &notes, 200 * MS);
            assert_eq!(
                actions,
                [
                    AutoplayAction::Press {
                        lane: Lane::Key3,
                        time_ns: 0
                    },
                    AutoplayAction::Judge {
                        note_index: 0,
                        part: NotePart::Head
                    },
                    AutoplayAction::Release {
                        lane: Lane::Key3,
                        time_ns: 50 * MS
                    },
                    AutoplayAction::Press {
                        lane: Lane::Key3,
                        time_ns: 50 * MS
                    },
                    AutoplayAction::Judge {
                        note_index: 1,
                        part: NotePart::Head
                    },
                    AutoplayAction::Release {
                        lane: Lane::Key3,
                        time_ns: 130 * MS
                    },
                ]
            );
            assert!(driver.is_complete(notes.len()));
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod unsupported {
    use prismic_config::AudioConfig;
    use prismic_gpu::{TextureSetId, TextureUploader};
    use prismic_record::BestRecord;
    use prismic_render::{GreenNumber, LaneCover, SpriteList};
    use prismic_text::TextRenderer;
    use sdl3::keyboard::Keycode;

    use crate::play_skin_textures::PlaySkinTextures;
    use crate::result::PlayResult;
    use crate::song_load::{LoadedSong, PlayOptions, ScrollSettings};
    use crate::window::Gpu;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum PlayStatus {
        Playing,
        Finished,
    }

    /// 오디오 출력과 입력 백엔드가 아직 없는 플랫폼. 만들 수 없다.
    pub(crate) enum PlaySession {}

    impl PlaySession {
        pub(crate) fn prepare(
            _loaded: LoadedSong,
            _gpu: &mut Gpu<'_>,
            _audio: &AudioConfig,
            _scroll_settings: ScrollSettings,
            _best: Option<BestRecord>,
            _options: PlayOptions,
            _text: Option<&mut TextRenderer>,
        ) -> Result<Self, String> {
            Err(String::from(
                "audio output is not available on this platform yet",
            ))
        }

        pub(crate) fn texture_set(&self) -> TextureSetId {
            match *self {}
        }

        pub(crate) fn bind_resident_textures(
            &mut self,
            _gpu: &mut Gpu<'_>,
            _textures: &PlaySkinTextures,
        ) -> Result<(), String> {
            match *self {}
        }

        pub(crate) fn pump_uploads(
            &mut self,
            _gpu: &mut Gpu<'_>,
            _textures: &mut PlaySkinTextures,
        ) -> Result<(), String> {
            match *self {}
        }

        pub(crate) fn is_ready(&self) -> bool {
            match *self {}
        }

        pub(crate) fn start(&mut self) -> Result<(), String> {
            match *self {}
        }

        pub(crate) fn update(&mut self) -> Result<PlayStatus, String> {
            match *self {}
        }

        pub(crate) fn on_key_down(&mut self, _key: Keycode) {
            match *self {}
        }

        pub(crate) fn on_key_up(&mut self, _key: Keycode) {
            match *self {}
        }

        pub(crate) fn green_number(&self) -> GreenNumber {
            match *self {}
        }

        pub(crate) fn lane_cover(&self) -> LaneCover {
            match *self {}
        }

        pub(crate) fn draw(
            &mut self,
            _sprites: &mut SpriteList,
            _uploader: &mut TextureUploader<'_>,
            _text: Option<&mut TextRenderer>,
            _screen_scale: f32,
        ) {
            match *self {}
        }

        pub(crate) fn finish(self, _gpu: &mut Gpu<'_>) -> Option<PlayResult> {
            match self {}
        }

        pub(crate) fn discard(self, _gpu: &mut Gpu<'_>) {
            match self {}
        }
    }
}
