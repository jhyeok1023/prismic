use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use prismic_audio::{MIXER_SAMPLE_RATE_HZ, MixerRender};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_E_UNSUPPORTED_FORMAT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient,
    IAudioClient3, IAudioClock, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0, eConsole,
    eRender,
};
use windows::Win32::Media::KernelStreaming::{
    SPEAKER_FRONT_LEFT, SPEAKER_FRONT_RIGHT, WAVE_FORMAT_EXTENSIBLE,
};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    WaitForSingleObject,
};
use windows::core::{Interface, PCWSTR, w};

use crate::clock::monotonic_now_ns;
use crate::com::ComApartment;
use crate::timing::{ClockPosition, heard_ns_from_position, hns_from_frames, snap_period_frames};

const CHANNEL_COUNT: usize = 2;
const BYTES_PER_SAMPLE: usize = std::mem::size_of::<f32>();
const BYTES_PER_FRAME: usize = CHANNEL_COUNT * BYTES_PER_SAMPLE;
/// 장치가 사라져 이벤트가 오지 않아도 멈춤 요청을 이 간격으로 확인한다.
const STOP_POLL_MS: u32 = 100;

#[derive(Debug)]
pub enum OutputError {
    Windows {
        context: &'static str,
        error: windows::core::Error,
    },
    Thread(std::io::Error),
    ThreadStopped,
}

impl OutputError {
    fn windows(context: &'static str) -> impl FnOnce(windows::core::Error) -> Self {
        move |error| Self::Windows { context, error }
    }
}

impl std::fmt::Display for OutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Windows { context, error } => {
                write!(f, "failed to open WASAPI output ({context}): {error}")
            }
            Self::Thread(error) => write!(f, "failed to start the WASAPI thread: {error}"),
            Self::ThreadStopped => write!(f, "WASAPI thread stopped before opening the output"),
        }
    }
}

impl std::error::Error for OutputError {}

/// 스트림을 열 때 WASAPI에 요청하는 값.
#[derive(Debug, Clone, Copy)]
pub struct StreamOptions<'a> {
    /// 한 사이클 길이(48kHz 프레임). 믹서의 `MixerConfig::quantum_frames`와 같아야 한다.
    pub quantum_frames: u32,
    /// 출력 장치의 엔드포인트 ID(`OutputDevice::node_name`). `None`이면 기본 장치다.
    pub target_device: Option<&'a str>,
}

/// 곡 하나 동안 믹서 출력을 WASAPI 공유 모드로 보내는 스트림.
///
/// drop하면 출력 스레드를 멈추고 기다린 뒤, 믹서 상태(타임라인, 키음 뱅크 참조)를 이 스레드에서 해제한다.
pub struct PlaybackStream {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<MixerRender>>,
}

struct Request {
    quantum_frames: u32,
    target_device: Option<String>,
}

impl PlaybackStream {
    /// 48kHz f32 스테레오 출력 스트림을 열고 `mixer`로 채우기 시작한다.
    /// 장치 믹스 포맷이 48kHz면 `options.quantum_frames`에 가까운 엔진 주기를 요청하고,
    /// 아니면 Windows 변환을 거치는 기본 주기 스트림을 연다.
    /// `options.target_device`가 없어진 장치면 기본 장치로 연다.
    ///
    /// # Errors
    ///
    /// 출력 스레드를 띄우지 못하거나 장치·스트림을 열지 못하면 에러를 돌려준다.
    pub fn start(mixer: MixerRender, options: StreamOptions<'_>) -> Result<Self, OutputError> {
        let request = Request {
            quantum_frames: options.quantum_frames,
            target_device: options.target_device.map(str::to_owned),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let (ready_sender, ready) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("wasapi".into())
            .spawn(move || render_thread(mixer, &request, &thread_stop, &ready_sender))
            .map_err(OutputError::Thread)?;
        let opened = ready.recv().unwrap_or(Err(OutputError::ThreadStopped));
        match opened {
            Ok(()) => Ok(Self {
                stop,
                thread: Some(thread),
            }),
            Err(error) => {
                drop(thread.join());
                Err(error)
            }
        }
    }
}

impl Drop for PlaybackStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            match thread.join() {
                Ok(mixer) => drop(mixer),
                Err(_) => log::error!("WASAPI thread panicked"),
            }
        }
    }
}

/// 믹서는 출력 루프가 끝난 뒤 호출 스레드에서 해제하도록 돌려준다.
fn render_thread(
    mut mixer: MixerRender,
    request: &Request,
    stop: &AtomicBool,
    ready: &mpsc::SyncSender<Result<(), OutputError>>,
) -> MixerRender {
    let com = match ComApartment::enter() {
        Ok(com) => com,
        Err(error) => {
            let _ = ready.send(Err(OutputError::windows("CoInitializeEx")(error)));
            return mixer;
        }
    };
    match Output::open(request) {
        Ok(mut output) => {
            let _ = ready.send(Ok(()));
            output.run(&mut mixer, stop);
        }
        Err(error) => {
            let _ = ready.send(Err(error));
        }
    }
    drop(com);
    mixer
}

struct Event(HANDLE);

impl Event {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: 이름 없는 자동 리셋 이벤트를 만든다. 핸들은 Drop에서 닫는다.
        unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map(Self)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: new가 만든 핸들이고 여기서 한 번만 닫는다. 클라이언트는 이 구조체보다 먼저 drop된다.
        if let Err(error) = unsafe { CloseHandle(self.0) } {
            log::warn!("failed to close WASAPI event: {error}");
        }
    }
}

/// 출력 스레드에서만 쓰는 WASAPI 객체. 필드 선언 순서대로 해제되므로 이벤트를 마지막에 둔다.
struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    clock: IAudioClock,
    clock_frequency: u64,
    buffer_frames: u32,
    /// 장치 버퍼 정렬을 가정하지 않으려고 여기에 렌더링한 뒤 바이트로 복사한다. 버퍼 크기만큼 미리 잡는다.
    scratch: Vec<f32>,
    event: Event,
}

impl Output {
    fn open(request: &Request) -> Result<Self, OutputError> {
        let device = open_device(request.target_device.as_deref())?;
        let format = mixer_format();
        let (client, period_frames) = match init_low_latency(
            &device,
            &format,
            request.quantum_frames,
        ) {
            Ok(opened) => opened,
            Err(error) => {
                log::info!(
                    "WASAPI low-latency shared stream unavailable ({error}); using a converted stream"
                );
                init_converted(&device, &format, request.quantum_frames)?
            }
        };
        let event = Event::new().map_err(OutputError::windows("CreateEventW"))?;
        // SAFETY: 아래 호출은 모두 Initialize가 끝난 클라이언트에 대한 것이다.
        // 이벤트 핸들은 클라이언트보다 오래 산다(Output 필드 순서).
        let (render, clock, clock_frequency, buffer_frames) = unsafe {
            client
                .SetEventHandle(event.0)
                .map_err(OutputError::windows("SetEventHandle"))?;
            let render: IAudioRenderClient = client
                .GetService()
                .map_err(OutputError::windows("IAudioRenderClient"))?;
            let clock: IAudioClock = client
                .GetService()
                .map_err(OutputError::windows("IAudioClock"))?;
            let clock_frequency = clock
                .GetFrequency()
                .map_err(OutputError::windows("GetFrequency"))?;
            let buffer_frames = client
                .GetBufferSize()
                .map_err(OutputError::windows("GetBufferSize"))?;
            (render, clock, clock_frequency, buffer_frames)
        };
        log::info!("WASAPI output: period {period_frames} frames, buffer {buffer_frames} frames");
        Ok(Self {
            client,
            render,
            clock,
            clock_frequency,
            buffer_frames,
            scratch: vec![0.0; buffer_frames as usize * CHANNEL_COUNT],
            event,
        })
    }

    fn run(&mut self, mixer: &mut MixerRender, stop: &AtomicBool) {
        let mut task_index = 0;
        // SAFETY: 상수 문자열과 유효한 u32 포인터를 넘긴다. 성공하면 같은 스레드에서 되돌린다.
        let mmcss = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) };
        if let Err(error) = &mmcss {
            log::warn!("failed to raise WASAPI thread priority: {error}");
        }
        // SAFETY: 초기화와 이벤트 설정이 끝난 클라이언트다.
        match unsafe { self.client.Start() } {
            Ok(()) => {
                if let Err(error) = self.render_loop(mixer, stop) {
                    log::error!("WASAPI output stopped: {error}");
                }
                // SAFETY: Start가 성공한 클라이언트다.
                if let Err(error) = unsafe { self.client.Stop() } {
                    log::warn!("failed to stop WASAPI stream: {error}");
                }
            }
            Err(error) => log::error!("failed to start WASAPI stream: {error}"),
        }
        if let Ok(handle) = mmcss {
            // SAFETY: 이 스레드에서 AvSetMmThreadCharacteristicsW가 돌려준 핸들이다.
            if let Err(error) = unsafe { AvRevertMmThreadCharacteristics(handle) } {
                log::warn!("failed to revert WASAPI thread priority: {error}");
            }
        }
    }

    /// 출력 루프. 이벤트를 기다리는 것 말고는 막지 않고, 할당·락·로그를 하지 않는다.
    fn render_loop(
        &mut self,
        mixer: &mut MixerRender,
        stop: &AtomicBool,
    ) -> windows::core::Result<()> {
        while !stop.load(Ordering::Acquire) {
            // SAFETY: 이벤트 핸들은 self가 살아 있는 동안 유효하다.
            if unsafe { WaitForSingleObject(self.event.0, STOP_POLL_MS) } != WAIT_OBJECT_0 {
                continue;
            }
            // SAFETY: 시작한 클라이언트에 대한 호출이다.
            let padding = unsafe { self.client.GetCurrentPadding() }?;
            let frames = self.buffer_frames.saturating_sub(padding);
            if frames > 0 {
                self.write(mixer, frames)?;
            }
        }
        Ok(())
    }

    fn write(&mut self, mixer: &mut MixerRender, frames: u32) -> windows::core::Result<()> {
        let cycle_first_frame = mixer.rendered_frames();
        let samples = &mut self.scratch[..frames as usize * CHANNEL_COUNT];
        mixer.render(samples);
        // SAFETY: frames는 버퍼 크기 − 패딩이라 GetBuffer가 그만큼 쓸 수 있는 공간을 준다.
        // 복사하는 바이트 수는 frames × BYTES_PER_FRAME이고 scratch도 그만큼 채웠다.
        unsafe {
            let data = self.render.GetBuffer(frames)?;
            std::ptr::copy_nonoverlapping(
                samples.as_ptr().cast::<u8>(),
                data,
                frames as usize * BYTES_PER_FRAME,
            );
            self.render.ReleaseBuffer(frames, 0)?;
        }
        mixer.record_cycle_frames(frames);

        let mut position = 0;
        let mut qpc_hns = 0;
        // SAFETY: 유효한 u64 포인터 둘을 넘긴다.
        if unsafe { self.clock.GetPosition(&mut position, Some(&mut qpc_hns)) }.is_ok()
            && let Some(heard_ns) = heard_ns_from_position(
                ClockPosition {
                    position,
                    frequency: self.clock_frequency,
                    qpc_hns,
                },
                cycle_first_frame,
            )
        {
            mixer.publish_clock(cycle_first_frame, heard_ns);
            mixer.record_output_latency(heard_ns.saturating_sub(monotonic_now_ns()));
        }
        Ok(())
    }
}

fn mixer_format() -> WAVEFORMATEXTENSIBLE {
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: CHANNEL_COUNT as u16,
            nSamplesPerSec: MIXER_SAMPLE_RATE_HZ,
            nAvgBytesPerSec: MIXER_SAMPLE_RATE_HZ * BYTES_PER_FRAME as u32,
            nBlockAlign: BYTES_PER_FRAME as u16,
            wBitsPerSample: (BYTES_PER_SAMPLE * 8) as u16,
            cbSize: (std::mem::size_of::<WAVEFORMATEXTENSIBLE>()
                - std::mem::size_of::<WAVEFORMATEX>()) as u16,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: (BYTES_PER_SAMPLE * 8) as u16,
        },
        dwChannelMask: SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT,
        SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
    }
}

fn format_ptr(format: &WAVEFORMATEXTENSIBLE) -> *const WAVEFORMATEX {
    std::ptr::from_ref(format).cast()
}

fn open_device(target: Option<&str>) -> Result<IMMDevice, OutputError> {
    // SAFETY: COM이 초기화된 스레드에서 표준 열거자 클래스를 만든다.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(OutputError::windows("IMMDeviceEnumerator"))?;
    if let Some(id) = target {
        let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: wide는 NUL로 끝나고 호출이 끝날 때까지 산다.
        match unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) } {
            Ok(device) => return Ok(device),
            Err(error) => {
                log::warn!("output device {id} unavailable ({error}); using the default device");
            }
        }
    }
    // SAFETY: COM 객체 메서드 호출이다.
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(OutputError::windows("GetDefaultAudioEndpoint"))
}

/// 장치 믹스 포맷이 48kHz일 때만 엔진 주기를 직접 고를 수 있다(포맷 변환이 없는 경로).
fn init_low_latency(
    device: &IMMDevice,
    format: &WAVEFORMATEXTENSIBLE,
    quantum_frames: u32,
) -> windows::core::Result<(IAudioClient, u32)> {
    // SAFETY: 아래는 모두 COM 메서드 호출이다. GetMixFormat이 준 메모리는 읽은 뒤 바로 CoTaskMemFree로 해제하고,
    // 포맷 포인터는 호출 동안 사는 지역 값을 가리킨다.
    unsafe {
        let client: IAudioClient3 = device.Activate(CLSCTX_ALL, None)?;
        let mix = client.GetMixFormat()?;
        let mix_rate_hz = (*mix).nSamplesPerSec;
        CoTaskMemFree(Some(mix.cast_const().cast()));
        if mix_rate_hz != MIXER_SAMPLE_RATE_HZ {
            return Err(windows::core::Error::new(
                AUDCLNT_E_UNSUPPORTED_FORMAT,
                format!("device mix rate is {mix_rate_hz} Hz"),
            ));
        }
        let mut default_frames = 0;
        let mut fundamental_frames = 0;
        let mut min_frames = 0;
        let mut max_frames = 0;
        client.GetSharedModeEnginePeriod(
            format_ptr(format),
            &mut default_frames,
            &mut fundamental_frames,
            &mut min_frames,
            &mut max_frames,
        )?;
        let period_frames =
            snap_period_frames(quantum_frames, fundamental_frames, min_frames, max_frames);
        client.InitializeSharedAudioStream(
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            period_frames,
            format_ptr(format),
            None,
        )?;
        Ok((client.cast()?, period_frames))
    }
}

/// 장치 레이트가 48kHz가 아니면 레이트 변환을 Windows에 맡긴다. 주기는 엔진 기본값(보통 10ms)이다.
fn init_converted(
    device: &IMMDevice,
    format: &WAVEFORMATEXTENSIBLE,
    quantum_frames: u32,
) -> Result<(IAudioClient, u32), OutputError> {
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: COM 메서드 호출이다. 포맷 포인터는 호출 동안 사는 값을 가리킨다.
    unsafe {
        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(OutputError::windows("IAudioClient"))?;
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                hns_from_frames(quantum_frames),
                0,
                format_ptr(format),
                None,
            )
            .map_err(OutputError::windows("IAudioClient::Initialize"))?;
        let mut default_period_hns = 0;
        client
            .GetDevicePeriod(Some(&mut default_period_hns), None)
            .map_err(OutputError::windows("GetDevicePeriod"))?;
        let period_frames =
            u32::try_from(i64::from(MIXER_SAMPLE_RATE_HZ) * default_period_hns / 10_000_000)
                .unwrap_or(u32::MAX);
        Ok((client, period_frames))
    }
}
