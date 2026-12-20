#![forbid(unsafe_code)]

mod channels;
mod clock;
mod command;
mod decode;
mod mixer;
mod resample;
mod resolve;
mod tuning;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use resample::ResamplerCache;
use resolve::DirectoryIndex;

pub use clock::ClockSnapshot;
pub use command::MixerCommand;
pub use mixer::{
    LATE_BUCKET_COUNT, LATE_BUCKET_UPPER_FRAMES, MixerConfig, MixerControl, MixerCounters,
    MixerInput, MixerRender, NsSummary, TimelineEvent, chart_ns_from_frame, create_mixer,
    frame_from_chart_ns,
};
pub use tuning::{
    DEFAULT_QUANTUM_FRAMES, DEFAULT_VOICE_COUNT, LATE_PLAY_MARGIN_FRAMES, MAX_QUANTUM_FRAMES,
    MAX_VOICE_COUNT, MIN_QUANTUM_FRAMES, MIN_VOICE_COUNT, input_schedule_delay_ns,
};

/// 믹서 출력 샘플레이트. 모든 `Keysound`는 이 레이트로 변환돼 있다.
pub const MIXER_SAMPLE_RATE_HZ: u32 = 48_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysoundChannels {
    Mono,
    Stereo,
}

impl KeysoundChannels {
    pub fn count(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
        }
    }
}

/// 디코딩이 끝난 키음. `samples`는 `MIXER_SAMPLE_RATE_HZ`, f32, 채널 인터리브다.
/// 로드에 실패한 키음은 `samples`가 비어 있다.
#[derive(Debug, Clone, PartialEq)]
pub struct Keysound {
    pub channels: KeysoundChannels,
    pub samples: Box<[f32]>,
}

impl Keysound {
    fn silent() -> Self {
        Self {
            channels: KeysoundChannels::Mono,
            samples: Box::default(),
        }
    }

    pub fn frame_count(&self) -> usize {
        self.samples.len() / self.channels.count()
    }
}

/// 키음 파일 한 구간. `file`은 `load_keysounds`에 넘긴 경로의 인덱스다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeysoundSliceFrames {
    pub file: u16,
    pub start_frame: u64,
    /// `None`이면 파일 끝까지다.
    pub frame_count: Option<u64>,
}

/// 파일 길이 안으로 자른 구간. 끝은 포함하지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ResolvedSlice {
    file: u16,
    start_frame: usize,
    end_frame: usize,
}

/// 디코딩한 키음 파일과 그 파일을 가리키는 구간 목록. 믹서 명령의 키음 인덱스는 구간 인덱스다.
/// 구간은 파일 샘플을 복사하지 않고 가리키기만 한다.
#[derive(Debug, Clone, PartialEq)]
pub struct KeysoundBank {
    sounds: Vec<Keysound>,
    slices: Vec<ResolvedSlice>,
}

impl KeysoundBank {
    fn whole_files(sounds: Vec<Keysound>) -> Self {
        let slices = sounds
            .iter()
            .enumerate()
            .map(|(file, sound)| ResolvedSlice {
                file: file as u16,
                start_frame: 0,
                end_frame: sound.frame_count(),
            })
            .collect();
        Self { sounds, slices }
    }

    /// 구간 목록을 `slices`로 바꾼다. `load_keysounds` 직후에는 파일마다 파일 전체를 가리키는 구간이 하나씩 있다.
    /// 파일 길이를 넘는 구간은 파일 끝에서 자른다.
    ///
    /// # Panics
    ///
    /// `slices`가 65536개를 넘거나, `file`이 파일 수 이상이면 패닉한다.
    #[must_use]
    pub fn with_slices(mut self, slices: &[KeysoundSliceFrames]) -> Self {
        assert!(
            slices.len() <= usize::from(u16::MAX) + 1,
            "키음 인덱스는 u16 범위여야 한다"
        );
        self.slices = slices
            .iter()
            .map(|slice| {
                let file_frames = self.sounds[usize::from(slice.file)].frame_count();
                let start_frame = usize::try_from(slice.start_frame)
                    .unwrap_or(usize::MAX)
                    .min(file_frames);
                let end_frame = slice.frame_count.map_or(file_frames, |count| {
                    start_frame
                        .saturating_add(usize::try_from(count).unwrap_or(usize::MAX))
                        .min(file_frames)
                });
                ResolvedSlice {
                    file: slice.file,
                    start_frame,
                    end_frame,
                }
            })
            .collect();
        self
    }

    /// `index`는 `load_keysounds`에 넘긴 경로의 인덱스다.
    ///
    /// # Panics
    ///
    /// `index`가 넘긴 경로 수 이상이면 패닉한다.
    pub fn get(&self, index: u16) -> &Keysound {
        &self.sounds[usize::from(index)]
    }

    /// 파일 목록. `load_keysounds`에 넘긴 경로 순서다.
    pub fn sounds(&self) -> &[Keysound] {
        &self.sounds
    }

    pub fn slice_count(&self) -> usize {
        self.slices.len()
    }

    fn slice(&self, index: u16) -> Option<ResolvedSlice> {
        self.slices.get(usize::from(index)).copied()
    }
}

#[derive(Debug)]
pub enum KeysoundLoadError {
    NotFound,
    Io(std::io::Error),
    Decode(String),
    Resample(String),
}

impl std::fmt::Display for KeysoundLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(f, "file not found"),
            Self::Io(error) => write!(f, "failed to read file: {error}"),
            Self::Decode(message) => write!(f, "failed to decode: {message}"),
            Self::Resample(message) => write!(f, "failed to resample: {message}"),
        }
    }
}

impl std::error::Error for KeysoundLoadError {}

#[derive(Debug)]
pub struct KeysoundLoadFailure {
    pub index: u16,
    pub path: PathBuf,
    pub error: KeysoundLoadError,
}

#[derive(Debug)]
pub struct KeysoundLoadResult {
    pub bank: KeysoundBank,
    /// 인덱스 오름차순이다.
    pub failures: Vec<KeysoundLoadFailure>,
}

/// 키음 파일을 모두 읽어 디코딩하고 `MIXER_SAMPLE_RATE_HZ`로 변환한다. 플레이 전에 한 번 호출한다.
///
/// `paths[i]`의 결과가 `bank.get(i)`이고, 구간 `i`가 그 파일 전체를 가리킨다. 적힌 파일이 없으면 대소문자를 무시하고 찾은 뒤
/// 같은 이름의 다른 확장자를 찾는다. 찾지 못하거나 디코딩에 실패한 키음은 빈 샘플로 두고
/// `log::warn!`과 `failures`에 남긴다. 결과는 스레드 수나 실행 순서와 관계없이 같다.
///
/// # Panics
///
/// `paths`가 `u16`으로 셀 수 있는 개수(65536)를 넘으면 패닉한다.
pub fn load_keysounds(paths: &[PathBuf]) -> KeysoundLoadResult {
    assert!(
        paths.len() <= usize::from(u16::MAX) + 1,
        "키음 인덱스는 u16 범위여야 한다"
    );
    let directories = DirectoryIndex::build(paths);
    let results = load_in_parallel(paths, &directories);

    let mut sounds = Vec::with_capacity(paths.len());
    let mut failures = Vec::new();
    for (index, (path, result)) in paths.iter().zip(results).enumerate() {
        match result {
            Ok(sound) => sounds.push(sound),
            Err(error) => {
                log::warn!("keysound {}: {error}; using silence", path.display());
                sounds.push(Keysound::silent());
                failures.push(KeysoundLoadFailure {
                    index: u16::try_from(index).expect("위에서 개수를 확인했다"),
                    path: path.clone(),
                    error,
                });
            }
        }
    }
    KeysoundLoadResult {
        bank: KeysoundBank::whole_files(sounds),
        failures,
    }
}

fn load_in_parallel(
    paths: &[PathBuf],
    directories: &DirectoryIndex,
) -> Vec<Result<Keysound, KeysoundLoadError>> {
    // 곡을 읽는 동안에도 결정 화면을 그려야 하므로 렌더 스레드 몫으로 코어 하나를 남긴다.
    let worker_count = std::thread::available_parallelism()
        .map_or(1, |count| count.get().saturating_sub(1))
        .min(paths.len())
        .max(1);
    let next_index = AtomicUsize::new(0);
    let mut slots: Vec<Option<Result<Keysound, KeysoundLoadError>>> =
        paths.iter().map(|_| None).collect();

    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..worker_count)
            .map(|_| {
                scope.spawn(|| {
                    let mut resamplers = ResamplerCache::default();
                    let mut finished = Vec::new();
                    loop {
                        let index = next_index.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(index) else {
                            break;
                        };
                        finished.push((index, load_one(path, directories, &mut resamplers)));
                    }
                    finished
                })
            })
            .collect();
        for worker in workers {
            let finished = worker
                .join()
                .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
            for (index, result) in finished {
                slots[index] = Some(result);
            }
        }
    });

    slots
        .into_iter()
        .map(|slot| slot.expect("모든 인덱스를 워커가 처리했다"))
        .collect()
}

// beatoraja와 같이 후보 하나가 디코딩에 실패하면 다음 후보를 시도한다.
// https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/audio/AudioDriver.java
fn load_one(
    path: &Path,
    directories: &DirectoryIndex,
    resamplers: &mut ResamplerCache,
) -> Result<Keysound, KeysoundLoadError> {
    let mut first_error = None;
    for candidate in directories.candidates(path) {
        match load_file(&candidate, resamplers) {
            Ok(sound) => return Ok(sound),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    Err(first_error.unwrap_or(KeysoundLoadError::NotFound))
}

/// 키음 파일 크기 상한. 10분짜리 24비트·96kHz 스테레오 WAV BGM(약 330 MB)도 들어간다.
/// 차트가 적은 경로는 폴더 밖의 아무 큰 파일도 가리킬 수 있어서 메모리를 다 쓰지 않게 한다.
const KEYSOUND_MAX_BYTES: u64 = 512 * 1024 * 1024;

fn load_file(path: &Path, resamplers: &mut ResamplerCache) -> Result<Keysound, KeysoundLoadError> {
    let bytes =
        prismic_fs::read_regular_file(path, KEYSOUND_MAX_BYTES).map_err(KeysoundLoadError::Io)?;
    let extension = path.extension().and_then(|extension| extension.to_str());
    let decoded = decode::decode(bytes, extension).map_err(KeysoundLoadError::Decode)?;
    if decoded.skipped_packet_count > 0 {
        log::warn!(
            "keysound {}: skipped {} corrupt packets while decoding",
            path.display(),
            decoded.skipped_packet_count
        );
    }
    let source_channel_count = decoded.channels.count();
    let (channels, samples) = channels::to_mono_or_stereo(&decoded.channels, decoded.samples)
        .map_err(KeysoundLoadError::Decode)?;
    if source_channel_count > channels.count() {
        log::warn!(
            "keysound {}: downmixed {source_channel_count} channels to stereo",
            path.display()
        );
    }
    let samples = resamplers
        .resample_to_mixer_rate(decoded.sample_rate_hz, channels.count(), samples)
        .map_err(KeysoundLoadError::Resample)?;
    Ok(Keysound {
        channels,
        samples: samples.into_boxed_slice(),
    })
}

#[cfg(test)]
mod mixer_tests;
#[cfg(test)]
mod tests;
