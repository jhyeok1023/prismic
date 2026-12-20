use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::schedule::Segment;
use crate::video::{VideoDecoder, VideoInfo};

/// 동영상마다 미리 만들어 두는 프레임 버퍼 수. 디코더는 화면보다 이만큼 앞서 있을 수 있다
/// (30fps면 약 0.27초). 같은 동영상을 다시 시작할 때 파일을 다시 열고 첫 프레임을 만드는 시간도 이 여유로 가린다.
const FRAMES_PER_VIDEO: usize = 8;
/// 모든 동영상의 버퍼가 차서 할 일이 없을 때 쉬는 시간.
const IDLE_SLEEP: Duration = Duration::from_millis(2);

pub(crate) struct VideoJob {
    pub(crate) path: PathBuf,
    pub(crate) segments: Vec<Segment>,
    /// 파일 끝에서 처음으로 돌아가 이어서 재생한다(스킨 배경 동영상).
    pub(crate) looping: bool,
}

struct DecodedFrame {
    segment_start_ns: i64,
    display_ns: i64,
    rgba: Vec<u8>,
}

/// 디코드 스레드 → 메인 큐 항목. 끝 표시는 버퍼를 쓰지 않는다.
enum StreamItem {
    Frame(DecodedFrame),
    /// 재생 구간이 파일 끝(또는 디코딩 에러)으로 끝났다. 컨테이너가 알려주는 길이는 MPEG 파일에서 자주 틀려서 쓰지 않는다.
    End {
        segment_start_ns: i64,
        display_ns: i64,
    },
}

impl StreamItem {
    fn display_ns(&self) -> i64 {
        match self {
            Self::Frame(frame) => frame.display_ns,
            Self::End { display_ns, .. } => *display_ns,
        }
    }
}

struct Shared {
    now_ns: AtomicI64,
    stop: AtomicBool,
    late_frames: AtomicU64,
    decode_errors: AtomicU64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VideoCounters {
    /// 화면 시각보다 늦게 디코딩돼 색 변환 없이 버린 프레임 수.
    pub late_frames: u64,
    /// 디코딩 에러로 일찍 끝난 재생 구간 수.
    pub decode_errors: u64,
}

/// 메인(렌더) 스레드 쪽 끝. 디코드 스레드가 만든 프레임을 화면 시각에 맞춰 꺼낸다. 기다리거나 할당하지 않는다.
pub struct VideoFrames {
    channels: Vec<FrameChannel>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct FrameChannel {
    filled: rtrb::Consumer<StreamItem>,
    free: rtrb::Producer<Vec<u8>>,
    current: Option<DecodedFrame>,
    pending: Pending,
}

#[derive(Clone, Copy)]
enum Pending {
    None,
    Frame,
    End { segment_start_ns: i64 },
}

/// `VideoFrames::take_update`가 돌려주는 변화. `segment_start_ns`는 재생 구간의 시작 차트 시각(BGA 이벤트 시각)이다.
#[derive(Debug, Clone, Copy)]
pub enum FrameUpdate<'a> {
    /// 새로 보일 프레임. `rgba`는 `VideoInfo` 크기의 RGBA8이다.
    Frame {
        segment_start_ns: i64,
        rgba: &'a [u8],
    },
    /// 이 구간의 동영상이 끝났다. 마지막 프레임을 계속 보여주지 않는다.
    Ended { segment_start_ns: i64 },
}

impl VideoFrames {
    pub(crate) fn empty() -> Self {
        Self {
            channels: Vec::new(),
            shared: Arc::new(Shared::new()),
            worker: None,
        }
    }

    /// 동영상 슬롯 수. 슬롯 번호는 `BgaAsset::Video::slot`이다.
    pub fn len(&self) -> usize {
        self.channels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.channels.is_empty()
    }

    /// 화면 차트 시각을 디코드 스레드에 알리고, 슬롯마다 `now_ns`까지 표시할 프레임 중 가장 늦은 것을 고른다.
    /// `now_ns`는 호출마다 줄어들면 안 된다.
    pub fn advance(&mut self, now_ns: i64) {
        self.shared.now_ns.store(now_ns, Ordering::Release);
        for channel in &mut self.channels {
            while channel
                .filled
                .peek()
                .is_ok_and(|item| item.display_ns() <= now_ns)
            {
                match channel.filled.pop() {
                    Ok(StreamItem::Frame(frame)) => {
                        if let Some(previous) = channel.current.replace(frame) {
                            // 버퍼 수가 큐 용량과 같아서 넘치지 않는다.
                            let _ = channel.free.push(previous.rgba);
                        }
                        channel.pending = Pending::Frame;
                    }
                    Ok(StreamItem::End {
                        segment_start_ns, ..
                    }) => channel.pending = Pending::End { segment_start_ns },
                    Err(_) => break,
                }
            }
        }
    }

    /// `advance` 뒤 아직 꺼내지 않은 변화가 있으면 돌려준다. 같은 변화는 한 번만 돌려준다.
    pub fn take_update(&mut self, slot: usize) -> Option<FrameUpdate<'_>> {
        let channel = self.channels.get_mut(slot)?;
        let pending = std::mem::replace(&mut channel.pending, Pending::None);
        match pending {
            Pending::None => None,
            Pending::End { segment_start_ns } => Some(FrameUpdate::Ended { segment_start_ns }),
            Pending::Frame => channel.current.as_ref().map(|frame| FrameUpdate::Frame {
                segment_start_ns: frame.segment_start_ns,
                rgba: &frame.rgba,
            }),
        }
    }

    pub fn counters(&self) -> VideoCounters {
        VideoCounters {
            late_frames: self.shared.late_frames.load(Ordering::Relaxed),
            decode_errors: self.shared.decode_errors.load(Ordering::Relaxed),
        }
    }
}

impl Drop for VideoFrames {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            log::error!("video decode thread panicked");
        }
    }
}

impl Shared {
    fn new() -> Self {
        Self {
            now_ns: AtomicI64::new(i64::MIN),
            stop: AtomicBool::new(false),
            late_frames: AtomicU64::new(0),
            decode_errors: AtomicU64::new(0),
        }
    }
}

/// 디코드 스레드를 띄워 모든 동영상을 열고 첫 프레임들을 채운 뒤 돌아온다.
/// 결과는 `jobs`와 같은 순서이고, 실패한 슬롯은 프레임을 만들지 않는다.
pub(crate) fn start(jobs: Vec<VideoJob>) -> (Vec<Result<VideoInfo, String>>, VideoFrames) {
    if jobs.is_empty() {
        return (Vec::new(), VideoFrames::empty());
    }
    let shared = Arc::new(Shared::new());
    let mut channels = Vec::with_capacity(jobs.len());
    let mut streams = Vec::with_capacity(jobs.len());
    for job in jobs {
        let (filled_producer, filled_consumer) = rtrb::RingBuffer::new(FRAMES_PER_VIDEO);
        let (free_producer, free_consumer) = rtrb::RingBuffer::new(FRAMES_PER_VIDEO);
        channels.push(FrameChannel {
            filled: filled_consumer,
            free: free_producer,
            current: None,
            pending: Pending::None,
        });
        streams.push(StreamJob {
            job,
            filled: filled_producer,
            free: free_consumer,
        });
    }
    let (ready_sender, ready_receiver) = mpsc::channel();
    let worker_shared = Arc::clone(&shared);
    let spawned = std::thread::Builder::new()
        .name("bga-video".into())
        .spawn(move || run(streams, &worker_shared, &ready_sender));
    let mut frames = VideoFrames {
        channels,
        shared,
        worker: None,
    };
    let worker = match spawned {
        Ok(worker) => worker,
        Err(error) => {
            let message = format!("failed to start video decode thread: {error}");
            let infos = (0..frames.channels.len())
                .map(|_| Err(message.clone()))
                .collect();
            return (infos, frames);
        }
    };
    frames.worker = Some(worker);
    let infos = ready_receiver.recv().unwrap_or_else(|_| {
        (0..frames.channels.len())
            .map(|_| Err(String::from("video decode thread stopped while loading")))
            .collect()
    });
    (infos, frames)
}

struct StreamJob {
    job: VideoJob,
    filled: rtrb::Producer<StreamItem>,
    free: rtrb::Consumer<Vec<u8>>,
}

/// 디코드 스레드 쪽 동영상 하나.
struct VideoStream {
    decoder: Option<VideoDecoder>,
    /// 디코더가 방금 열려서 첫 프레임 앞에 있다. 첫 구간은 로드 때 연 디코더를 그대로 쓴다.
    decoder_at_start: bool,
    path: PathBuf,
    segments: Vec<Segment>,
    next_segment: usize,
    active: Option<Segment>,
    spare: Vec<Vec<u8>>,
    /// 큐가 가득 차서 아직 못 보낸 항목. 이것을 보내기 전에는 다음 항목을 만들지 않는다(순서 유지).
    blocked: Option<StreamItem>,
    last_display_ns: i64,
    frame_duration_ns: i64,
    looping: bool,
    /// 지금 구간에서 디코딩한 프레임 수. 프레임이 없는 파일을 끝없이 다시 열지 않으려고 센다.
    decoded_in_segment: u64,
    filled: rtrb::Producer<StreamItem>,
    free: rtrb::Consumer<Vec<u8>>,
}

fn run(
    jobs: Vec<StreamJob>,
    shared: &Shared,
    ready: &mpsc::Sender<Vec<Result<VideoInfo, String>>>,
) {
    let mut infos = Vec::with_capacity(jobs.len());
    let mut streams: Vec<VideoStream> = jobs
        .into_iter()
        .map(|stream_job| {
            let StreamJob { job, filled, free } = stream_job;
            let (decoder, spare) = match VideoDecoder::open(&job.path) {
                Ok(decoder) => {
                    let info = decoder.info();
                    infos.push(Ok(info));
                    let spare = (0..FRAMES_PER_VIDEO)
                        .map(|_| vec![0; info.frame_bytes()])
                        .collect();
                    (Some(decoder), spare)
                }
                Err(error) => {
                    infos.push(Err(error.to_string()));
                    (None, Vec::new())
                }
            };
            VideoStream {
                segments: if decoder.is_some() {
                    job.segments
                } else {
                    Vec::new()
                },
                decoder,
                decoder_at_start: true,
                path: job.path,
                next_segment: 0,
                active: None,
                spare,
                blocked: None,
                last_display_ns: 0,
                frame_duration_ns: 0,
                looping: job.looping,
                decoded_in_segment: 0,
                filled,
                free,
            }
        })
        .collect();

    let mut infos = Some(infos);
    while !shared.stop.load(Ordering::Acquire) {
        let now_ns = shared.now_ns.load(Ordering::Acquire);
        let mut worked = false;
        for stream in &mut streams {
            worked |= stream.step(now_ns, shared);
        }
        if let Some(prerolled) = infos.take_if(|_| streams.iter().all(VideoStream::is_prerolled)) {
            // 메인이 먼저 끝났으면 받을 쪽이 없지만 문제없다.
            let _ = ready.send(prerolled);
        }
        if !worked {
            std::thread::sleep(IDLE_SLEEP);
        }
    }
}

impl VideoStream {
    /// 메인이 큐에서 꺼내기 전에는 더 진행할 수 없으면 `true`.
    /// 끝 표시는 버퍼를 쓰지 않아서 짧은 동영상이 여러 번 나오면 `spare`가 남은 채 큐가 찬다.
    /// 그래서 큐가 찬 것(`blocked`)도 완료로 본다. 버퍼가 바닥난 것만 보면 로드가 끝나지 않는다.
    fn is_prerolled(&self) -> bool {
        let finished = self.active.is_none() && self.next_segment >= self.segments.len();
        self.blocked.is_some() || finished || (self.active.is_some() && self.spare.is_empty())
    }

    /// 프레임 하나를 처리했으면 `true`.
    fn step(&mut self, now_ns: i64, shared: &Shared) -> bool {
        while let Ok(buffer) = self.free.pop() {
            self.spare.push(buffer);
        }
        if let Some(item) = self.blocked.take() {
            if let Err(rtrb::PushError::Full(item)) = self.filled.push(item) {
                self.blocked = Some(item);
                return false;
            }
            return true;
        }
        if self.active.is_none() && !self.begin_next_segment(now_ns, shared) {
            return false;
        }
        let (Some(segment), Some(decoder)) = (self.active, self.decoder.as_mut()) else {
            return false;
        };
        if self.spare.is_empty() {
            return false;
        }
        let pts_ns = match decoder.decode_next() {
            Ok(Some(pts_ns)) => pts_ns,
            Ok(None) => {
                if !(self.looping
                    && self.decoded_in_segment > 0
                    && self.restart_from_beginning(shared))
                {
                    self.end_segment(segment);
                }
                return true;
            }
            Err(error) => {
                log::warn!("BGA video {}: {error}", self.path.display());
                shared.decode_errors.fetch_add(1, Ordering::Relaxed);
                self.end_segment(segment);
                return true;
            }
        };
        self.frame_duration_ns = decoder.frame_duration_ns();
        self.decoded_in_segment += 1;
        let display_ns = segment.start_ns.saturating_add(pts_ns);
        if display_ns >= segment.end_ns {
            self.active = None;
            return true;
        }
        self.last_display_ns = display_ns;
        // 다음 프레임이 이미 보여야 할 시각이면 이 프레임은 화면에 나올 일이 없다. 가장 비싼 색 변환을 건너뛴다.
        if display_ns.saturating_add(decoder.frame_duration_ns()) <= now_ns {
            shared.late_frames.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        let mut rgba = self.spare.pop().expect("위에서 비어 있지 않음을 확인했다");
        if let Err(error) = decoder.convert_into(&mut rgba) {
            log::warn!("BGA video {}: {error}", self.path.display());
            shared.decode_errors.fetch_add(1, Ordering::Relaxed);
            self.spare.push(rgba);
            self.end_segment(segment);
            return true;
        }
        let frame = StreamItem::Frame(DecodedFrame {
            segment_start_ns: segment.start_ns,
            display_ns,
            rgba,
        });
        self.send(frame);
        true
    }

    /// 큐가 가득 차면 버리지 않고 들고 있는다. 디코더는 이미 지나갔으므로 버린 프레임은 다시 만들 수 없다.
    fn send(&mut self, item: StreamItem) {
        if let Err(rtrb::PushError::Full(item)) = self.filled.push(item) {
            self.blocked = Some(item);
        }
    }

    /// 마지막 프레임이 한 프레임 동안 보인 뒤 사라지게 끝 표시를 보낸다(beatoraja는 EOF에서 텍스처를 끈다).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/video/FFmpegProcessor.java
    fn end_segment(&mut self, segment: Segment) {
        self.active = None;
        let display_ns = self
            .last_display_ns
            .max(segment.start_ns)
            .saturating_add(self.frame_duration_ns)
            .min(segment.end_ns);
        self.send(StreamItem::End {
            segment_start_ns: segment.start_ns,
            display_ns,
        });
    }

    /// 마지막 프레임 다음 시각부터 같은 파일을 새 구간으로 이어 붙인다. 다시 열지 못하면 `false`.
    fn restart_from_beginning(&mut self, shared: &Shared) -> bool {
        match VideoDecoder::open(&self.path) {
            Ok(decoder) => self.decoder = Some(decoder),
            Err(error) => {
                log::warn!("video {}: reopen failed: {error}", self.path.display());
                shared.decode_errors.fetch_add(1, Ordering::Relaxed);
                return false;
            }
        }
        let start_ns = self.last_display_ns.saturating_add(self.frame_duration_ns);
        self.active = Some(Segment {
            start_ns,
            end_ns: i64::MAX,
        });
        self.last_display_ns = start_ns;
        self.decoded_in_segment = 0;
        true
    }

    /// 끝까지 이미 지나간 구간은 건너뛴다. 시작할 구간이 있으면 `true`.
    fn begin_next_segment(&mut self, now_ns: i64, shared: &Shared) -> bool {
        while let Some(&segment) = self.segments.get(self.next_segment) {
            self.next_segment += 1;
            if segment.end_ns <= now_ns {
                continue;
            }
            if !self.decoder_at_start {
                match VideoDecoder::open(&self.path) {
                    Ok(decoder) => self.decoder = Some(decoder),
                    Err(error) => {
                        log::warn!("BGA video {}: reopen failed: {error}", self.path.display());
                        shared.decode_errors.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                }
            }
            self.decoder_at_start = false;
            self.last_display_ns = segment.start_ns;
            self.decoded_in_segment = 0;
            self.active = Some(segment);
            return true;
        }
        false
    }
}
