#![cfg(target_os = "linux")]

mod devices;
mod ffi;

pub use devices::{OutputDevice, list_output_devices};

use pipewire as pw;
use pw::context::ContextRc;
use pw::core::CoreRc;
use pw::properties::properties;
use pw::spa;
use pw::stream::{Stream, StreamFlags, StreamListener, StreamRc, StreamState};
use pw::thread_loop::ThreadLoopRc;
use spa::pod::Pod;
use spa::sys as spa_sys;

use prismic_audio::{MIXER_SAMPLE_RATE_HZ, MixerRender};

const NANOS_PER_SECOND: i128 = 1_000_000_000;
const CHANNEL_COUNT: usize = 2;
const BYTES_PER_SAMPLE: usize = std::mem::size_of::<f32>();
const BYTES_PER_FRAME: usize = CHANNEL_COUNT * BYTES_PER_SAMPLE;
// 한 번에 렌더링하는 최대 프레임. 이보다 긴 사이클은 나눠서 렌더링한다.
const SCRATCH_FRAMES: usize = 4096;
const NODE_NAME: &str = "prismic";

#[derive(Debug)]
pub struct OutputError(pw::Error);

impl std::fmt::Display for OutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "failed to open PipeWire output: {}", self.0)
    }
}

impl std::error::Error for OutputError {}

impl From<pw::Error> for OutputError {
    fn from(error: pw::Error) -> Self {
        Self(error)
    }
}

/// 스트림을 열 때 PipeWire에 요청하는 값.
#[derive(Debug, Clone, Copy)]
pub struct StreamOptions<'a> {
    /// 한 사이클 길이(48kHz 프레임). 믹서의 `MixerConfig::quantum_frames`와 같아야 한다.
    pub quantum_frames: u32,
    /// 출력 장치의 `node.name`(`OutputDevice::node_name`). `None`이면 세션 매니저 기본 장치다.
    pub target_device: Option<&'a str>,
}

struct CallbackState {
    mixer: MixerRender,
    scratch: Vec<f32>,
}

/// 곡 하나 동안 믹서 출력을 PipeWire로 보내는 스트림.
///
/// PipeWire 객체는 `Send`가 아니라서 만든 스레드에서 drop해야 한다. drop하면 스트림을 끊고
/// 믹서 상태(타임라인, 키음 뱅크 참조)를 이 스레드에서 해제한다.
pub struct PlaybackStream {
    // Drop에서 순서대로 직접 해제한다. 아래 필드는 루프를 멈춘 뒤 선언 순서대로 해제된다.
    listener: Option<StreamListener<CallbackState>>,
    stream: Option<StreamRc>,
    _context: ContextRc,
    thread_loop: ThreadLoopRc,
}

impl PlaybackStream {
    /// 48kHz f32 스테레오 출력 스트림을 열고 `mixer`로 채우기 시작한다.
    /// 한 사이클 길이로 `options.quantum_frames`를 요청하지만, 실제 값은 그래프가 정한다.
    /// `options.target_device`가 없어진 장치면 세션 매니저가 기본 장치로 연결한다.
    ///
    /// # Errors
    ///
    /// PipeWire 데몬에 연결하지 못하거나 스트림을 만들지 못하면 에러를 돌려준다.
    pub fn start(mixer: MixerRender, options: StreamOptions<'_>) -> Result<Self, OutputError> {
        let thread_loop = ffi::new_thread_loop(NODE_NAME)?;
        let lock = thread_loop.lock();
        let context = ContextRc::new(&thread_loop, None)?;
        let core: CoreRc = context.connect_rc(None)?;
        let mut stream_properties = properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Playback",
            *pw::keys::MEDIA_ROLE => "Game",
            *pw::keys::NODE_NAME => NODE_NAME,
            *pw::keys::NODE_LATENCY => format!("{}/{MIXER_SAMPLE_RATE_HZ}", options.quantum_frames),
            *pw::keys::NODE_RATE => format!("1/{MIXER_SAMPLE_RATE_HZ}"),
            *pw::keys::AUDIO_CHANNELS => CHANNEL_COUNT.to_string(),
        };
        if let Some(device) = options.target_device {
            stream_properties.insert(*pw::keys::TARGET_OBJECT, device);
        }
        let stream = StreamRc::new(core, NODE_NAME, stream_properties)?;
        let state = CallbackState {
            mixer,
            scratch: vec![0.0; SCRATCH_FRAMES * CHANNEL_COUNT],
        };
        let listener = stream
            .add_local_listener_with_user_data(state)
            .state_changed(|_, _, _, new_state| {
                if let StreamState::Error(message) = new_state {
                    log::error!("PipeWire stream error: {message}");
                }
            })
            .process(process)
            .register()?;

        let format = format_pod_bytes();
        let mut params = [Pod::from_bytes(&format).expect("직렬화한 포맷은 유효한 POD다")];
        stream.connect(
            spa::utils::Direction::Output,
            None,
            StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS,
            &mut params,
        )?;
        log::info!(
            "PipeWire output: requested {} frames at {MIXER_SAMPLE_RATE_HZ} Hz, target {}",
            options.quantum_frames,
            options.target_device.unwrap_or("(default)")
        );
        drop(lock);
        thread_loop.start();

        Ok(Self {
            listener: Some(listener),
            stream: Some(stream),
            _context: context,
            thread_loop,
        })
    }
}

impl Drop for PlaybackStream {
    fn drop(&mut self) {
        let lock = self.thread_loop.lock();
        if let Some(stream) = &self.stream
            && let Err(error) = stream.disconnect()
        {
            log::warn!("failed to disconnect PipeWire stream: {error}");
        }
        // 리스너를 스트림보다 먼저 해제해야 한다(PipeWire 1.6.12 src/pipewire/stream.c).
        // - 리스너 hook을 제거하면 hook_removed가 pw_loop_locked(data_loop, ...)로 data loop 락을 잡고
        //   RT 콜백을 지운다. 그래서 이 시점에 실행 중인 process 콜백이 끝난 뒤에 믹서 상태가 해제된다.
        // - 반대로 스트림을 먼저 파괴하면 pw_stream_destroy가 hook 목록을 정리하고 스트림 메모리를 해제하므로,
        //   뒤이어 StreamListener를 drop할 때 해제된 목록에 쓰게 된다.
        drop(self.listener.take());
        drop(self.stream.take());
        drop(lock);
        self.thread_loop.stop();
    }
}

/// 출력 콜백. data loop의 실시간 스레드에서 돌므로 할당·락·로그를 하지 않는다.
fn process(stream: &Stream, state: &mut CallbackState) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let requested_frames = usize::try_from(buffer.requested()).unwrap_or(usize::MAX);
    let Some(data) = buffer.datas_mut().first_mut() else {
        return;
    };
    let cycle_first_frame = state.mixer.rendered_frames();

    let written_frames = match data.data() {
        Some(bytes) => {
            let capacity_frames = bytes.len() / BYTES_PER_FRAME;
            let frames = match requested_frames {
                0 => capacity_frames,
                requested => requested.min(capacity_frames),
            };
            render_into(state, &mut bytes[..frames * BYTES_PER_FRAME]);
            frames
        }
        None => 0,
    };
    let chunk = data.chunk_mut();
    *chunk.offset_mut() = 0;
    *chunk.stride_mut() = BYTES_PER_FRAME as i32;
    *chunk.size_mut() = (written_frames * BYTES_PER_FRAME) as u32;

    state
        .mixer
        .record_cycle_frames(u32::try_from(written_frames).unwrap_or(u32::MAX));
    if let Ok(time) = stream.time()
        && let Some(heard_ns) = first_frame_heard_ns(&time)
    {
        state.mixer.publish_clock(cycle_first_frame, heard_ns);
        state
            .mixer
            .record_output_latency(heard_ns.saturating_sub(time.now()));
        state
            .mixer
            .record_callback_lag(monotonic_now_ns().saturating_sub(time.now()));
    }
}

// f32 슬라이스를 바이트로 재해석하면 unsafe가 필요해서, 미리 잡은 스크래치에 렌더링한 뒤 바이트로 복사한다.
fn render_into(state: &mut CallbackState, bytes: &mut [u8]) {
    let (frames_out, _) = bytes.as_chunks_mut::<BYTES_PER_FRAME>();
    for frames_chunk in frames_out.chunks_mut(SCRATCH_FRAMES) {
        let scratch = &mut state.scratch[..frames_chunk.len() * CHANNEL_COUNT];
        state.mixer.render(scratch);
        let (samples_out, _) = frames_chunk
            .as_flattened_mut()
            .as_chunks_mut::<BYTES_PER_SAMPLE>();
        for (out, sample) in samples_out.iter_mut().zip(scratch.iter()) {
            *out = sample.to_le_bytes();
        }
    }
}

/// 이번 사이클에 쓴 첫 프레임이 스피커에서 들리는 CLOCK_MONOTONIC ns.
/// pw_time 문서의 지연 공식(`now` + 장치 지연 + 리샘플러에 쌓인 프레임 + 큐에 쌓인 프레임)을 따른다.
/// https://docs.pipewire.org/structpw__time.html
fn first_frame_heard_ns(time: &pw::stream::Time) -> Option<i64> {
    let rate = time.rate();
    heard_ns_from_time(StreamTime {
        now_ns: time.now(),
        delay_ticks: time.delay(),
        tick_rate_num: rate.num,
        tick_rate_denom: rate.denom,
        stream_buffered_frames: time.buffered().saturating_add(time.queued()),
    })
}

#[derive(Debug, Clone, Copy)]
struct StreamTime {
    now_ns: i64,
    delay_ticks: i64,
    tick_rate_num: u32,
    tick_rate_denom: u32,
    stream_buffered_frames: u64,
}

fn heard_ns_from_time(time: StreamTime) -> Option<i64> {
    if time.tick_rate_denom == 0 {
        return None;
    }
    let device_delay_ns =
        i128::from(time.delay_ticks) * i128::from(time.tick_rate_num) * NANOS_PER_SECOND
            / i128::from(time.tick_rate_denom);
    let stream_buffered_ns = i128::from(time.stream_buffered_frames) * NANOS_PER_SECOND
        / i128::from(MIXER_SAMPLE_RATE_HZ);
    i64::try_from(i128::from(time.now_ns) + device_delay_ns + stream_buffered_ns).ok()
}

fn format_pod_bytes() -> Vec<u8> {
    let mut audio_info = spa::param::audio::AudioInfoRaw::new();
    audio_info.set_format(spa::param::audio::AudioFormat::F32LE);
    audio_info.set_rate(MIXER_SAMPLE_RATE_HZ);
    audio_info.set_channels(CHANNEL_COUNT as u32);
    let mut position = [0; spa_sys::SPA_AUDIO_MAX_CHANNELS as usize];
    position[0] = spa_sys::SPA_AUDIO_CHANNEL_FL;
    position[1] = spa_sys::SPA_AUDIO_CHANNEL_FR;
    audio_info.set_position(position);

    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: spa_sys::SPA_TYPE_OBJECT_Format,
            id: spa_sys::SPA_PARAM_EnumFormat,
            properties: audio_info.into(),
        }),
    )
    .expect("고정된 오디오 포맷은 항상 직렬화된다")
    .0
    .into_inner()
}

/// 현재 CLOCK_MONOTONIC 시각(ns). `ClockSnapshot`과 같은 시계다.
pub fn monotonic_now_ns() -> i64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec * 1_000_000_000 + now.tv_nsec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heard_time_adds_device_delay_and_stream_buffer() {
        let time = StreamTime {
            now_ns: 1_000_000_000,
            delay_ticks: 256,
            tick_rate_num: 1,
            tick_rate_denom: 48_000,
            stream_buffered_frames: 48,
        };
        // 256/48000s = 5_333_333ns, 48/48000s = 1ms
        assert_eq!(heard_ns_from_time(time), Some(1_006_333_333));
    }

    #[test]
    fn heard_time_is_unknown_before_rate_is_set() {
        let time = StreamTime {
            now_ns: 0,
            delay_ticks: 0,
            tick_rate_num: 0,
            tick_rate_denom: 0,
            stream_buffered_frames: 0,
        };
        assert_eq!(heard_ns_from_time(time), None);
    }
}
