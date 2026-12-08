use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU8, AtomicU32, AtomicU64, Ordering};

use crate::clock::{AudioClock, ClockSnapshot};
use crate::tuning::{
    COMMAND_QUEUE_CAPACITY, DEFAULT_QUANTUM_FRAMES, DEFAULT_VOICE_COUNT, MAX_QUANTUM_FRAMES,
    MAX_VOICE_COUNT, MIN_QUANTUM_FRAMES, MIN_VOICE_COUNT, PENDING_PLAY_CAPACITY,
    input_schedule_delay_ns, late_tolerance_frames,
};
use crate::{KeysoundBank, KeysoundChannels, MIXER_SAMPLE_RATE_HZ, MixerCommand};

const NANOS_PER_SECOND: i128 = 1_000_000_000;
const OUTPUT_CHANNEL_COUNT: usize = 2;

/// 차트 시각(ns)을 차트 0 기준 믹서 프레임으로 바꾼다. 반올림하고, 음수 시각은 0으로 둔다.
pub fn frame_from_chart_ns(time_ns: i64) -> u64 {
    if time_ns <= 0 {
        return 0;
    }
    let scaled = i128::from(time_ns) * i128::from(MIXER_SAMPLE_RATE_HZ) + NANOS_PER_SECOND / 2;
    u64::try_from(scaled / NANOS_PER_SECOND).unwrap_or(u64::MAX)
}

/// 믹서 프레임 `frame`이 들리는 차트 시각(ns). `chart_zero_frame`은 `StartTimeline`에 넘긴 값이다.
/// 차트 0보다 이르면 음수다.
pub fn chart_ns_from_frame(frame: u64, chart_zero_frame: u64) -> i64 {
    let frames = i128::from(frame) - i128::from(chart_zero_frame);
    let ns = frames * NANOS_PER_SECOND / i128::from(MIXER_SAMPLE_RATE_HZ);
    i64::try_from(ns).unwrap_or(if ns < 0 { i64::MIN } else { i64::MAX })
}

/// 미리 정해진 재생. `frame`은 차트 0 기준 프레임이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineEvent {
    pub frame: u64,
    pub keysound: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MixerConfig {
    voice_count: usize,
    quantum_frames: u32,
}

impl MixerConfig {
    /// `quantum_frames`는 출력 백엔드에 요청하는 한 사이클 길이(프레임)이고 입력 키음 예약 지연을 정한다.
    /// `voice_count`가 `MIN_VOICE_COUNT..=MAX_VOICE_COUNT` 밖이면 경고하고 `DEFAULT_VOICE_COUNT`를,
    /// `quantum_frames`가 `MIN_QUANTUM_FRAMES..=MAX_QUANTUM_FRAMES` 밖이면 경고하고 `DEFAULT_QUANTUM_FRAMES`를 쓴다.
    pub fn new(voice_count: usize, quantum_frames: u32) -> Self {
        let voice_count = if (MIN_VOICE_COUNT..=MAX_VOICE_COUNT).contains(&voice_count) {
            voice_count
        } else {
            log::warn!(
                "voice count {voice_count} is outside {MIN_VOICE_COUNT}..={MAX_VOICE_COUNT}; using default {DEFAULT_VOICE_COUNT}"
            );
            DEFAULT_VOICE_COUNT
        };
        let quantum_frames = if (MIN_QUANTUM_FRAMES..=MAX_QUANTUM_FRAMES).contains(&quantum_frames)
        {
            quantum_frames
        } else {
            log::warn!(
                "quantum {quantum_frames} is outside {MIN_QUANTUM_FRAMES}..={MAX_QUANTUM_FRAMES}; using default {DEFAULT_QUANTUM_FRAMES}"
            );
            DEFAULT_QUANTUM_FRAMES
        };
        Self {
            voice_count,
            quantum_frames,
        }
    }

    pub fn voice_count(&self) -> usize {
        self.voice_count
    }

    pub fn quantum_frames(&self) -> u32 {
        self.quantum_frames
    }
}

impl Default for MixerConfig {
    fn default() -> Self {
        Self {
            voice_count: DEFAULT_VOICE_COUNT,
            quantum_frames: DEFAULT_QUANTUM_FRAMES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MixerCounters {
    /// 보이스가 모자라 가장 오래된 보이스를 교체한 횟수.
    pub stolen_voices: u64,
    /// 명령 큐가 가득 차서 버린 명령 수.
    pub dropped_commands: u64,
    /// 시작 프레임이 이미 지나서(또는 예약 자리가 없어서) 사이클 맨 앞에서 시작한 재생 수.
    /// 출력 지연이 예약 지연보다 길면 거의 모든 입력 키음이 여기에 든다.
    pub past_schedule_plays: u64,
    /// `past_schedule_plays` 중 예약보다 1사이클 + `LATE_PLAY_MARGIN_FRAMES`를 넘겨 시작했거나
    /// 예약 자리가 없어 바로 시작한 재생 수.
    pub late_plays: u64,
    /// `past_schedule_plays`가 예약 프레임보다 늦게 시작한 프레임 수의 합과 최댓값.
    /// 예약 자리가 없어 바로 시작한 재생은 0으로 센다.
    pub total_late_frames: u64,
    pub max_late_frames: u64,
    /// 최대 지연이 난 재생을 시작한 믹서 프레임(`rendered_frames` 축). 늦은 재생이 없으면 0이다.
    pub max_late_start_frame: u64,
    /// 늦은 재생을 늦은 프레임 수로 나눈 분포. `i`번째 칸은 `LATE_BUCKET_UPPER_FRAMES[i]` 미만이고
    /// 마지막 칸은 그 이상 전부다.
    pub late_histogram: [u64; LATE_BUCKET_COUNT],
    /// 백엔드가 `record_output_latency`로 기록한 출력 지연. 기록 전에는 `None`이다.
    pub output_latency: Option<NsSummary>,
    /// 백엔드가 `record_callback_lag`로 기록한 콜백 지연. 기록 전에는 `None`이다.
    pub callback_lag: Option<NsSummary>,
    /// 가장 최근 사이클의 길이(프레임). 백엔드가 기록하기 전에는 0이다.
    pub last_cycle_frames: u32,
}

/// 늦은 재생 분포 칸의 상한(프레임, 미만). 48kHz에서 1, 3, 5, 10, 20ms다.
pub const LATE_BUCKET_UPPER_FRAMES: [u64; 5] = [48, 144, 240, 480, 960];
pub const LATE_BUCKET_COUNT: usize = LATE_BUCKET_UPPER_FRAMES.len() + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NsSummary {
    pub min_ns: i64,
    pub max_ns: i64,
    pub average_ns: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum TimelineState {
    Stopped,
    Running,
    Finished,
}

#[derive(Default)]
struct SharedState {
    clock: AudioClock,
    stolen_voices: AtomicU64,
    dropped_commands: AtomicU64,
    past_schedule_plays: AtomicU64,
    late_plays: AtomicU64,
    total_late_frames: AtomicU64,
    max_late_frames: AtomicU64,
    max_late_start_frame: AtomicU64,
    late_histogram: [AtomicU64; LATE_BUCKET_COUNT],
    output_latency: NsStats,
    callback_lag: NsStats,
    last_cycle_frames: AtomicU32,
    timeline_state: AtomicU8,
    busy_voices: AtomicU32,
}

struct NsStats {
    min_ns: AtomicI64,
    max_ns: AtomicI64,
    total_ns: AtomicI64,
    count: AtomicI64,
}

impl Default for NsStats {
    fn default() -> Self {
        Self {
            min_ns: AtomicI64::new(i64::MAX),
            max_ns: AtomicI64::new(i64::MIN),
            total_ns: AtomicI64::new(0),
            count: AtomicI64::new(0),
        }
    }
}

impl NsStats {
    fn record(&self, ns: i64) {
        self.min_ns.fetch_min(ns, Ordering::Relaxed);
        self.max_ns.fetch_max(ns, Ordering::Relaxed);
        self.total_ns.fetch_add(ns, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
    }

    fn summary(&self) -> Option<NsSummary> {
        let count = self.count.load(Ordering::Relaxed);
        if count == 0 {
            return None;
        }
        Some(NsSummary {
            min_ns: self.min_ns.load(Ordering::Relaxed),
            max_ns: self.max_ns.load(Ordering::Relaxed),
            average_ns: self.total_ns.load(Ordering::Relaxed) / count,
        })
    }
}

impl SharedState {
    fn timeline_state(&self) -> TimelineState {
        match self.timeline_state.load(Ordering::Acquire) {
            1 => TimelineState::Running,
            2 => TimelineState::Finished,
            _ => TimelineState::Stopped,
        }
    }

    fn set_timeline_state(&self, state: TimelineState) {
        self.timeline_state.store(state as u8, Ordering::Release);
    }
}

/// 게임 스레드용 `MixerControl`, 입력 스레드용 `MixerInput`, 출력 콜백용 `MixerRender`를 만든다.
/// 필요한 버퍼는 여기서 모두 할당한다.
///
/// `timeline`은 `frame` 오름차순이어야 한다. `keysound`는 `bank`의 구간 인덱스이고, 범위 밖인 이벤트와 명령은 무시한다.
pub fn create_mixer(
    config: MixerConfig,
    bank: Arc<KeysoundBank>,
    timeline: Vec<TimelineEvent>,
) -> (MixerControl, MixerInput, MixerRender) {
    debug_assert!(timeline.is_sorted_by_key(|event| event.frame));
    let (producer, consumer) = rtrb::RingBuffer::new(COMMAND_QUEUE_CAPACITY);
    // SPSC 큐는 생산자가 하나여야 해서 입력 스레드용 큐를 따로 둔다.
    let (input_producer, input_consumer) = rtrb::RingBuffer::new(COMMAND_QUEUE_CAPACITY);
    let shared = Arc::new(SharedState::default());
    let file_count = bank.sounds().len();
    let render = MixerRender {
        commands: consumer,
        input_commands: input_consumer,
        shared: Arc::clone(&shared),
        bank,
        timeline,
        timeline_cursor: 0,
        timeline_zero_frame: 0,
        voices: vec![Voice::IDLE; config.voice_count()],
        voice_of_file: vec![None; file_count],
        pending_plays: Vec::with_capacity(PENDING_PLAY_CAPACITY),
        rendered_frames: 0,
        next_voice_serial: 0,
        late_tolerance_frames: late_tolerance_frames(config.quantum_frames()),
    };
    let control = MixerControl {
        commands: producer,
        shared: Arc::clone(&shared),
    };
    let input = MixerInput {
        commands: input_producer,
        shared,
        schedule_delay_ns: input_schedule_delay_ns(config.quantum_frames()),
    };
    (control, input, render)
}

fn push_command(
    commands: &mut rtrb::Producer<MixerCommand>,
    shared: &SharedState,
    command: MixerCommand,
) -> bool {
    if commands.push(command).is_ok() {
        return true;
    }
    shared.dropped_commands.fetch_add(1, Ordering::Relaxed);
    false
}

/// 게임 스레드에서 믹서를 조작하는 핸들.
pub struct MixerControl {
    commands: rtrb::Producer<MixerCommand>,
    shared: Arc<SharedState>,
}

impl MixerControl {
    /// 큐가 가득 차면 명령을 버리고 `false`를 돌려준다(`dropped_commands` 증가).
    pub fn send(&mut self, command: MixerCommand) -> bool {
        push_command(&mut self.commands, &self.shared, command)
    }

    /// 출력이 첫 사이클을 처리하기 전에는 `None`이다.
    pub fn clock(&self) -> Option<ClockSnapshot> {
        self.shared.clock.read()
    }

    pub fn counters(&self) -> MixerCounters {
        MixerCounters {
            stolen_voices: self.shared.stolen_voices.load(Ordering::Relaxed),
            dropped_commands: self.shared.dropped_commands.load(Ordering::Relaxed),
            past_schedule_plays: self.shared.past_schedule_plays.load(Ordering::Relaxed),
            late_plays: self.shared.late_plays.load(Ordering::Relaxed),
            total_late_frames: self.shared.total_late_frames.load(Ordering::Relaxed),
            max_late_frames: self.shared.max_late_frames.load(Ordering::Relaxed),
            max_late_start_frame: self.shared.max_late_start_frame.load(Ordering::Relaxed),
            late_histogram: self
                .shared
                .late_histogram
                .each_ref()
                .map(|count| count.load(Ordering::Relaxed)),
            output_latency: self.shared.output_latency.summary(),
            callback_lag: self.shared.callback_lag.summary(),
            last_cycle_frames: self.shared.last_cycle_frames.load(Ordering::Relaxed),
        }
    }

    /// 타임라인을 끝까지 재생했고 울리거나 예약된 보이스가 없으면 `true`.
    pub fn is_finished(&self) -> bool {
        self.shared.timeline_state() == TimelineState::Finished
            && self.shared.busy_voices.load(Ordering::Acquire) == 0
    }
}

/// 입력 스레드에서 입력 키음을 예약하는 핸들. 게임 스레드의 `MixerControl`과 따로 큐를 쓴다.
pub struct MixerInput {
    commands: rtrb::Producer<MixerCommand>,
    shared: Arc<SharedState>,
    schedule_delay_ns: i64,
}

impl MixerInput {
    /// CLOCK_MONOTONIC `input_ns`에 들어온 입력의 키음을 `input_schedule_delay_ns(quantum)` 뒤 프레임에 예약한다.
    /// 출력이 아직 시계를 게시하지 않았으면 바로 재생한다. 큐가 가득 차면 버리고 `false`를 돌려준다.
    pub fn play_for_input(&mut self, keysound: u16, input_ns: i64) -> bool {
        let frame = self.clock().map_or(0, |clock| {
            clock.frame_at(input_ns.saturating_add(self.schedule_delay_ns))
        });
        push_command(
            &mut self.commands,
            &self.shared,
            MixerCommand::PlayAt { keysound, frame },
        )
    }

    /// 출력이 첫 사이클을 처리하기 전에는 `None`이다.
    pub fn clock(&self) -> Option<ClockSnapshot> {
        self.shared.clock.read()
    }
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    active: bool,
    keysound: u16,
    file: u16,
    start_frame: u64,
    stop_frame: u64,
    serial: u64,
}

impl Voice {
    const IDLE: Self = Self {
        active: false,
        keysound: 0,
        file: 0,
        start_frame: 0,
        stop_frame: u64::MAX,
        serial: 0,
    };
}

#[derive(Debug, Clone, Copy)]
struct PendingPlay {
    keysound: u16,
    frame: u64,
}

/// 출력 콜백에서 쓰는 믹서. `render`는 할당·락·해제를 하지 않는다.
/// 타임라인과 키음 뱅크 참조를 갖고 있으므로 콜백이 아닌 스레드에서 drop해야 한다.
pub struct MixerRender {
    commands: rtrb::Consumer<MixerCommand>,
    input_commands: rtrb::Consumer<MixerCommand>,
    shared: Arc<SharedState>,
    bank: Arc<KeysoundBank>,
    timeline: Vec<TimelineEvent>,
    timeline_cursor: usize,
    timeline_zero_frame: u64,
    voices: Vec<Voice>,
    voice_of_file: Vec<Option<u16>>,
    pending_plays: Vec<PendingPlay>,
    rendered_frames: u64,
    next_voice_serial: u64,
    late_tolerance_frames: u64,
}

impl MixerRender {
    /// 다음 `render`가 채울 첫 프레임.
    pub fn rendered_frames(&self) -> u64 {
        self.rendered_frames
    }

    /// 백엔드가 매 사이클 "프레임 `frame`이 CLOCK_MONOTONIC `heard_ns`에 들린다"를 게시한다.
    pub fn publish_clock(&self, frame: u64, heard_ns: i64) {
        self.shared.clock.write(ClockSnapshot { frame, heard_ns });
    }

    /// 이번 사이클 첫 프레임이 들리기까지 남은 시간(ns). 들리는 시각 − 게시한 순간의 단조 시계다.
    pub fn record_output_latency(&self, latency_ns: i64) {
        self.shared.output_latency.record(latency_ns);
    }

    /// 백엔드가 사이클 시각을 잰 순간부터 콜백이 실제로 돈 순간까지의 시간(ns).
    pub fn record_callback_lag(&self, lag_ns: i64) {
        self.shared.callback_lag.record(lag_ns);
    }

    pub fn record_cycle_frames(&self, frames: u32) {
        self.shared
            .last_cycle_frames
            .store(frames, Ordering::Relaxed);
    }

    /// `out`을 스테레오 인터리브 f32로 채운다. 프레임 수는 `out.len() / 2`다.
    ///
    /// # Panics
    ///
    /// `out.len()`이 홀수면 패닉한다.
    pub fn render(&mut self, out: &mut [f32]) {
        assert!(
            out.len().is_multiple_of(OUTPUT_CHANNEL_COUNT),
            "출력 버퍼는 스테레오 인터리브여야 한다"
        );
        let cycle_start = self.rendered_frames;
        let cycle_end = cycle_start + (out.len() / OUTPUT_CHANNEL_COUNT) as u64;

        while let Ok(command) = self.commands.pop() {
            self.apply(command, cycle_start);
        }
        while let Ok(command) = self.input_commands.pop() {
            self.apply(command, cycle_start);
        }
        self.start_due_voices(cycle_start, cycle_end);

        out.fill(0.0);
        for voice_index in 0..self.voices.len() {
            self.mix_voice(voice_index, cycle_start, cycle_end, out);
        }
        for sample in out.iter_mut() {
            *sample = sample.clamp(-1.0, 1.0);
        }

        self.rendered_frames = cycle_end;
        let busy_voices =
            self.voices.iter().filter(|voice| voice.active).count() + self.pending_plays.len();
        self.shared
            .busy_voices
            .store(busy_voices as u32, Ordering::Release);
    }

    fn apply(&mut self, command: MixerCommand, cycle_start: u64) {
        match command {
            MixerCommand::PlayAt { keysound, frame } => {
                let no_room = self.pending_plays.len() == PENDING_PLAY_CAPACITY;
                if frame < cycle_start || no_room {
                    self.record_past_schedule_play(
                        cycle_start.saturating_sub(frame),
                        cycle_start,
                        no_room,
                    );
                    self.start_voice(keysound, cycle_start, cycle_start);
                } else {
                    self.pending_plays.push(PendingPlay { keysound, frame });
                }
            }
            MixerCommand::StartTimeline { chart_zero_frame } => {
                self.timeline_zero_frame = chart_zero_frame;
                let first_unplayed_chart_frame = cycle_start.saturating_sub(chart_zero_frame);
                self.timeline_cursor = self.timeline_cursor.max(
                    self.timeline
                        .partition_point(|event| event.frame < first_unplayed_chart_frame),
                );
                self.shared.set_timeline_state(TimelineState::Running);
            }
            MixerCommand::StopTimeline => {
                self.shared.set_timeline_state(TimelineState::Stopped);
            }
            MixerCommand::SeekTimeline { chart_frame } => {
                self.timeline_cursor = self
                    .timeline
                    .partition_point(|event| event.frame < chart_frame);
                if self.shared.timeline_state() == TimelineState::Finished {
                    self.shared.set_timeline_state(TimelineState::Stopped);
                }
            }
            MixerCommand::StopAllVoices => {
                self.voices.fill(Voice::IDLE);
                self.voice_of_file.fill(None);
                self.pending_plays.clear();
            }
        }
    }

    // 이 카운터들은 콜백 하나만 쓰므로 최댓값과 그 위치를 load·store로 갱신해도 경쟁이 없다.
    fn record_past_schedule_play(&self, late_frames: u64, start_frame: u64, no_room: bool) {
        let shared = &self.shared;
        shared.past_schedule_plays.fetch_add(1, Ordering::Relaxed);
        if no_room || late_frames > self.late_tolerance_frames {
            shared.late_plays.fetch_add(1, Ordering::Relaxed);
        }
        shared
            .total_late_frames
            .fetch_add(late_frames, Ordering::Relaxed);
        if late_frames > shared.max_late_frames.load(Ordering::Relaxed) {
            shared.max_late_frames.store(late_frames, Ordering::Relaxed);
            shared
                .max_late_start_frame
                .store(start_frame, Ordering::Relaxed);
        }
        let bucket = LATE_BUCKET_UPPER_FRAMES
            .iter()
            .position(|&upper| late_frames < upper)
            .unwrap_or(LATE_BUCKET_UPPER_FRAMES.len());
        shared.late_histogram[bucket].fetch_add(1, Ordering::Relaxed);
    }

    /// 타임라인과 예약 재생 중 이번 사이클에 시작할 것을 프레임순으로 시작한다.
    /// 같은 키음 재트리거가 정확한 프레임에서 이전 보이스를 끊으려면 순서가 맞아야 한다.
    fn start_due_voices(&mut self, cycle_start: u64, cycle_end: u64) {
        loop {
            let timeline_next = self.next_timeline_start();
            let pending_next = self
                .pending_plays
                .iter()
                .enumerate()
                .min_by_key(|(_, play)| play.frame)
                .map(|(index, play)| (index, play.frame));

            let take_timeline = match (timeline_next, pending_next) {
                (Some(timeline_frame), Some((_, pending_frame))) => timeline_frame <= pending_frame,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            if take_timeline {
                let frame = timeline_next.expect("위에서 확인했다");
                if frame >= cycle_end {
                    break;
                }
                let keysound = self.timeline[self.timeline_cursor].keysound;
                self.timeline_cursor += 1;
                // 실행 중에 커서를 뒤로 옮기면 이미 지난 이벤트가 생긴다. 한꺼번에 울리지 않게 건너뛴다.
                if frame >= cycle_start {
                    self.start_voice(keysound, frame, cycle_start);
                }
            } else {
                let (index, frame) = pending_next.expect("위에서 확인했다");
                if frame >= cycle_end {
                    break;
                }
                let play = self.pending_plays.swap_remove(index);
                self.start_voice(play.keysound, frame, cycle_start);
            }
        }

        if self.shared.timeline_state() == TimelineState::Running
            && self.timeline_cursor == self.timeline.len()
        {
            self.shared.set_timeline_state(TimelineState::Finished);
        }
    }

    fn next_timeline_start(&self) -> Option<u64> {
        if self.shared.timeline_state() != TimelineState::Running {
            return None;
        }
        let event = self.timeline.get(self.timeline_cursor)?;
        Some(self.timeline_zero_frame.saturating_add(event.frame))
    }

    fn start_voice(&mut self, keysound: u16, start_frame: u64, cycle_start: u64) {
        let Some(slice) = self.bank.slice(keysound) else {
            return;
        };
        if slice.start_frame >= slice.end_frame {
            return;
        }
        let file_index = usize::from(slice.file);

        // 같은 키음 파일이 다시 시작되면 이전 보이스를 그 프레임에서 끊는다. IIDX 동작 자료는 찾지 못했고,
        // BGM과 건반을 구분하지 않는 beatoraja 관례를 따른다.
        // https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/audio/AbstractAudioDriver.java
        // 구간이 아니라 파일 단위로 끊는다. bmson은 한 파일을 노트마다 잘라 이어 재생하는데,
        // 파일 끝까지 재생하는 구간이 같은 파일의 다음 구간과 겹쳐 두 번 들리지 않게 한다(ADR 0035).
        if let Some(previous) = self.voice_of_file[file_index] {
            let voice = &mut self.voices[usize::from(previous)];
            voice.stop_frame = voice.stop_frame.min(start_frame);
        }

        let slot = match self.voices.iter().position(|voice| !voice.active) {
            Some(slot) => slot,
            None => {
                self.shared.stolen_voices.fetch_add(1, Ordering::Relaxed);
                let oldest = self.oldest_voice();
                let stolen_file = usize::from(self.voices[oldest].file);
                if self.voice_of_file[stolen_file] == Some(oldest as u16) {
                    self.voice_of_file[stolen_file] = None;
                }
                oldest
            }
        };
        self.voices[slot] = Voice {
            active: true,
            keysound,
            file: slice.file,
            start_frame: start_frame.max(cycle_start),
            stop_frame: u64::MAX,
            serial: self.next_voice_serial,
        };
        self.next_voice_serial += 1;
        self.voice_of_file[file_index] = Some(slot as u16);
    }

    fn oldest_voice(&self) -> usize {
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, voice)| voice.serial)
            .map_or(0, |(index, _)| index)
    }

    fn mix_voice(&mut self, voice_index: usize, cycle_start: u64, cycle_end: u64, out: &mut [f32]) {
        let voice = self.voices[voice_index];
        if !voice.active {
            return;
        }
        let Some(slice) = self.bank.slice(voice.keysound) else {
            return;
        };
        let sound = self.bank.get(slice.file);
        let natural_end = voice.start_frame + (slice.end_frame - slice.start_frame) as u64;
        let voice_end = natural_end.min(voice.stop_frame);
        let from = voice.start_frame.max(cycle_start);
        let to = voice_end.min(cycle_end);

        if from < to {
            let out_offset = (from - cycle_start) as usize;
            let source_offset = slice.start_frame + (from - voice.start_frame) as usize;
            let frame_count = (to - from) as usize;
            let out_frames = &mut out[out_offset * OUTPUT_CHANNEL_COUNT
                ..(out_offset + frame_count) * OUTPUT_CHANNEL_COUNT];
            match sound.channels {
                KeysoundChannels::Mono => {
                    let source = &sound.samples[source_offset..source_offset + frame_count];
                    let (out_frames, _) = out_frames.as_chunks_mut::<OUTPUT_CHANNEL_COUNT>();
                    for (frame, &sample) in out_frames.iter_mut().zip(source) {
                        frame[0] += sample;
                        frame[1] += sample;
                    }
                }
                KeysoundChannels::Stereo => {
                    let source = &sound.samples[source_offset * OUTPUT_CHANNEL_COUNT
                        ..(source_offset + frame_count) * OUTPUT_CHANNEL_COUNT];
                    for (out_sample, &sample) in out_frames.iter_mut().zip(source) {
                        *out_sample += sample;
                    }
                }
            }
        }

        if voice_end <= cycle_end {
            self.voices[voice_index].active = false;
            let file_index = usize::from(voice.file);
            if self.voice_of_file[file_index] == Some(voice_index as u16) {
                self.voice_of_file[file_index] = None;
            }
        }
    }
}
