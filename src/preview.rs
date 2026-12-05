//! 곡 선택 미리듣기. 전용 스레드가 곡마다 키음 하나짜리 믹서와 출력 스트림을 만들고 지운다.
//!
//! 미리듣기 파일은 IIDX에 없는 BMS 기능이라 고르는 규칙은 beatoraja를 따른다.
//! IIDX가 미리듣기를 한 번만 트는지는 공식 자료가 없다. 2차 자료(bmz-player 이슈의 요청자 설명)만 있다.
//! https://github.com/hyrorre/bmz-player/issues/113

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;

use prismic_config::AudioConfig;
use prismic_library::ChartEntry;

/// 미리듣기를 정할 때 필요한 차트 정보.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    chart_path: PathBuf,
    preview: Option<PathBuf>,
}

impl Target {
    fn of(chart: &ChartEntry) -> Self {
        Self {
            chart_path: chart.path.clone(),
            preview: chart.preview.clone(),
        }
    }
}

enum Request {
    Play {
        target: Target,
        /// 미리 디코딩해 둘 이웃 곡 차트.
        neighbors: Vec<Target>,
    },
    Stop,
}

/// 미리듣기 스레드 핸들. drop하면 재생을 멈추고 스레드가 끝나길 기다린다.
pub(crate) struct SongPreview {
    requests: Option<mpsc::Sender<Request>>,
    worker: Option<JoinHandle<()>>,
}

impl SongPreview {
    /// 오디오 출력이 없는 플랫폼에서는 아무것도 재생하지 않는다.
    pub(crate) fn start(audio: &AudioConfig) -> Self {
        let (requests, receiver) = mpsc::channel();
        let worker = spawn_worker(audio.clone(), receiver);
        Self {
            requests: worker.as_ref().map(|_| requests),
            worker,
        }
    }

    /// `chart`의 미리듣기를 처음부터 튼다. 같은 곡 폴더의 같은 파일이 이미 재생 중이거나 끝났으면 그대로 둔다.
    pub(crate) fn play<'a>(
        &self,
        chart: &ChartEntry,
        neighbors: impl Iterator<Item = &'a ChartEntry>,
    ) {
        self.send(Request::Play {
            target: Target::of(chart),
            neighbors: neighbors.map(Target::of).collect(),
        });
    }

    pub(crate) fn stop(&self) {
        self.send(Request::Stop);
    }

    fn send(&self, request: Request) {
        if let Some(requests) = &self.requests {
            // 스레드가 패닉으로 끝났으면 미리듣기 없이 계속한다.
            let _ = requests.send(request);
        }
    }
}

impl Drop for SongPreview {
    fn drop(&mut self) {
        drop(self.requests.take());
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            log::error!("song preview thread panicked");
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn spawn_worker(_audio: AudioConfig, _requests: mpsc::Receiver<Request>) -> Option<JoinHandle<()>> {
    None
}

#[cfg(any(target_os = "linux", windows))]
fn spawn_worker(audio: AudioConfig, requests: mpsc::Receiver<Request>) -> Option<JoinHandle<()>> {
    let spawned = std::thread::Builder::new()
        .name("song preview".into())
        .spawn(move || native::Worker::new(audio).run(&requests));
    match spawned {
        Ok(worker) => Some(worker),
        Err(error) => {
            log::warn!("failed to start song preview thread: {error}");
            None
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
mod native {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, mpsc};
    use std::time::Instant;

    use prismic_audio::{
        KeysoundBank, MIN_VOICE_COUNT, MixerCommand, MixerConfig, create_mixer, load_keysounds,
    };
    use prismic_config::AudioConfig;

    use crate::audio_output::{PlaybackStream, StreamOptions};

    use super::{Request, Target};

    const PREVIEW_KEYSOUND: u16 = 0;

    // beatoraja는 차트 폴더에서 이 접두사·확장자를 가진 파일을 미리듣기로 쓴다(대소문자 무시).
    // https://github.com/exch-bms2/beatoraja/blob/cdd5ffaaef52ca228b01f1b7af2adbf7c4a4a66a/src/bms/player/beatoraja/song/SQLiteSongDatabaseAccessor.java
    // (LegacyBMSFolder.processDirectory). beatoraja는 디렉터리 순서상 첫 파일이라 결과가 정해지지 않으므로
    // 여기서는 이름순 첫 파일을 고른다.
    const FOLDER_PREVIEW_PREFIXES: [&str; 2] = ["preview", "_preview"];
    const FOLDER_PREVIEW_EXTENSIONS: [&str; 4] = [".wav", ".ogg", ".mp3", ".flac"];

    struct Playing {
        chart_dir: PathBuf,
        file: Option<PathBuf>,
        _stream: Option<PlaybackStream>,
    }

    pub(super) struct Worker {
        audio: AudioConfig,
        /// 디코딩한 미리듣기. 지금 곡과 이웃 곡 것만 남긴다.
        cache: Vec<(PathBuf, Arc<KeysoundBank>)>,
        /// 아직 디코딩하지 않은 이웃 곡 미리듣기 파일.
        prefetch: Vec<PathBuf>,
        playing: Option<Playing>,
    }

    impl Worker {
        pub(super) fn new(audio: AudioConfig) -> Self {
            Self {
                audio,
                cache: Vec::new(),
                prefetch: Vec::new(),
                playing: None,
            }
        }

        pub(super) fn run(mut self, requests: &mpsc::Receiver<Request>) {
            loop {
                let request = match requests.try_recv() {
                    Ok(request) => request,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                    Err(mpsc::TryRecvError::Empty) => {
                        if let Some(file) = self.prefetch.pop() {
                            self.decoded(&file);
                            continue;
                        }
                        match requests.recv() {
                            Ok(request) => request,
                            Err(mpsc::RecvError) => break,
                        }
                    }
                };
                // 빠르게 스크롤하면 요청이 쌓인다. 지나간 곡은 디코딩하지 않고 마지막 요청만 따른다.
                let latest = requests.try_iter().last().unwrap_or(request);
                match latest {
                    Request::Play { target, neighbors } => self.play(&target, &neighbors),
                    Request::Stop => {
                        self.playing = None;
                        self.prefetch.clear();
                    }
                }
            }
            self.playing = None;
        }

        fn play(&mut self, target: &Target, neighbors: &[Target]) {
            let requested_at = Instant::now();
            let chart_dir = chart_dir(&target.chart_path);
            let file = resolve_preview_file(target);
            // 같은 곡의 다른 난이도로 옮긴 것이면 끊지 않는다.
            if let Some(playing) = &self.playing
                && playing.chart_dir == chart_dir
                && playing.file == file
            {
                self.queue_prefetch(file.as_deref(), neighbors);
                return;
            }
            // 새 스트림이 이전 미리듣기와 겹쳐 들리지 않게 먼저 끊는다.
            self.playing = None;
            let stream = file.as_deref().and_then(|file| {
                let bank = self.decoded(file);
                self.start_stream(bank)
            });
            if stream.is_some() {
                log::debug!(
                    "song preview started in {:.1} ms",
                    requested_at.elapsed().as_secs_f64() * 1000.0
                );
            }
            self.playing = Some(Playing {
                chart_dir,
                file: file.clone(),
                _stream: stream,
            });
            self.queue_prefetch(file.as_deref(), neighbors);
        }

        fn queue_prefetch(&mut self, current: Option<&Path>, neighbors: &[Target]) {
            let mut wanted: Vec<PathBuf> = current.map(Path::to_path_buf).into_iter().collect();
            wanted.extend(neighbors.iter().filter_map(resolve_preview_file));
            self.cache.retain(|(file, _)| wanted.contains(file));
            self.prefetch = wanted
                .into_iter()
                .filter(|file| self.cache.iter().all(|(cached, _)| cached != file))
                .collect();
        }

        fn decoded(&mut self, file: &Path) -> Arc<KeysoundBank> {
            if let Some((_, bank)) = self.cache.iter().find(|(cached, _)| cached == file) {
                return Arc::clone(bank);
            }
            // 읽지 못한 파일은 `load_keysounds`가 경고하고 빈 샘플로 둔다. 다시 시도하지 않게 그대로 캐시한다.
            let bank = Arc::new(load_keysounds(&[file.to_path_buf()]).bank);
            self.cache.push((file.to_path_buf(), Arc::clone(&bank)));
            bank
        }

        fn start_stream(&self, bank: Arc<KeysoundBank>) -> Option<PlaybackStream> {
            if bank.get(PREVIEW_KEYSOUND).frame_count() == 0 {
                return None;
            }
            let config = MixerConfig::new(MIN_VOICE_COUNT, self.audio.quantum_frames);
            let (mut control, _input, render) = create_mixer(config, bank, Vec::new());
            // 새 믹서는 프레임 0부터 렌더링하므로 첫 사이클 맨 앞에서 시작한다.
            control.send(MixerCommand::PlayAt {
                keysound: PREVIEW_KEYSOUND,
                frame: 0,
            });
            let options = StreamOptions {
                quantum_frames: config.quantum_frames(),
                target_device: self.audio.output_device.as_deref(),
            };
            match PlaybackStream::start(render, options) {
                Ok(stream) => Some(stream),
                Err(error) => {
                    log::warn!("song preview: {error}");
                    None
                }
            }
        }
    }

    fn chart_dir(chart_path: &Path) -> PathBuf {
        chart_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    }

    /// `#PREVIEW`가 있으면 그 경로, 없으면 차트 폴더의 미리듣기 파일.
    fn resolve_preview_file(target: &Target) -> Option<PathBuf> {
        if let Some(preview) = &target.preview {
            return Some(preview.clone());
        }
        let dir = chart_dir(&target.chart_path);
        let entries = std::fs::read_dir(&dir).ok()?;
        let names = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|entry| entry.file_name());
        folder_preview_name(names).map(|name| dir.join(name))
    }

    fn folder_preview_name(names: impl Iterator<Item = OsString>) -> Option<OsString> {
        names
            .filter(|name| {
                let lower = name.to_string_lossy().to_lowercase();
                FOLDER_PREVIEW_PREFIXES
                    .iter()
                    .any(|prefix| lower.starts_with(prefix))
                    && FOLDER_PREVIEW_EXTENSIONS
                        .iter()
                        .any(|extension| lower.ends_with(extension))
            })
            .min()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn pick(names: &[&str]) -> Option<String> {
            folder_preview_name(names.iter().map(OsString::from))
                .map(|name| name.to_string_lossy().into_owned())
        }

        #[test]
        fn folder_preview_matches_prefix_and_extension_ignoring_case() {
            assert_eq!(pick(&["a.wav", "PREVIEW.OGG"]), Some("PREVIEW.OGG".into()));
            assert_eq!(
                pick(&["_preview_full.flac"]),
                Some("_preview_full.flac".into())
            );
            assert_eq!(pick(&["preview.png", "my_preview.wav", "preview"]), None);
        }

        #[test]
        fn folder_preview_picks_the_first_name() {
            assert_eq!(
                pick(&["preview_b.ogg", "preview_a.wav", "preview_c.mp3"]),
                Some("preview_a.wav".into())
            );
        }

        #[test]
        fn chart_preview_wins_over_folder_files() {
            let target = Target {
                chart_path: PathBuf::from("/nonexistent/song/a.bms"),
                preview: Some(PathBuf::from("/nonexistent/song/clip.ogg")),
            };
            assert_eq!(
                resolve_preview_file(&target),
                Some(PathBuf::from("/nonexistent/song/clip.ogg"))
            );
        }
    }
}
