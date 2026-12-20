use std::path::Path;
use std::sync::Once;

use ffmpeg::codec::threading;
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use ffmpeg::util::error::EAGAIN;
use ffmpeg::{Rational, Stream, decoder, frame, media};
use ffmpeg_next as ffmpeg;

const NANOS_PER_SECOND: i128 = 1_000_000_000;
/// 프레임 레이트를 알 수 없을 때 쓰는 프레임 간격.
const FALLBACK_FRAME_DURATION_NS: i64 = 1_000_000_000 / 30;
/// 출력 프레임의 긴 변 상한. BGA 영역은 이보다 작고, 큰 동영상을 그대로 두면 프레임 버퍼와 업로드가 커진다.
const MAX_OUTPUT_SIDE_PX: u32 = 1024;
const RGBA_BYTES: usize = 4;

static FFMPEG_INIT: Once = Once::new();

/// 동영상 하나의 정보. 프레임 크기는 출력(RGBA) 기준이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
}

impl VideoInfo {
    pub(crate) fn frame_bytes(&self) -> usize {
        self.width as usize * self.height as usize * RGBA_BYTES
    }
}

#[derive(Debug)]
pub(crate) enum OpenError {
    NotRegularFile(std::io::Error),
    Ffmpeg(ffmpeg::Error),
}

impl From<ffmpeg::Error> for OpenError {
    fn from(error: ffmpeg::Error) -> Self {
        Self::Ffmpeg(error)
    }
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRegularFile(error) => write!(f, "{error}"),
            Self::Ffmpeg(error) => write!(f, "{error}"),
        }
    }
}

/// 디코드 스레드에서만 쓴다. swscale 컨텍스트가 `Send`가 아니라 만든 스레드를 벗어날 수 없다.
pub(crate) struct VideoDecoder {
    input: ffmpeg::format::context::Input,
    stream_index: usize,
    decoder: decoder::Video,
    time_base: Rational,
    start_pts: i64,
    frame_duration_ns: i64,
    info: VideoInfo,
    decoded: frame::Video,
    converted: frame::Video,
    scaler: Option<Scaler>,
    decoded_frame_count: i64,
    sent_eof: bool,
}

struct Scaler {
    context: scaling::Context,
    source_format: Pixel,
    source_width: u32,
    source_height: u32,
}

impl VideoDecoder {
    pub(crate) fn open(path: &Path) -> Result<Self, OpenError> {
        // FFmpeg는 FIFO를 열면 쓰는 쪽을 기다리며 멈추고 장치 파일도 그대로 읽는다. 스킨 동영상 경로는 파일 목록을 거치지 않는다.
        prismic_fs::ensure_regular_file(path).map_err(OpenError::NotRegularFile)?;
        FFMPEG_INIT.call_once(|| {
            if let Err(error) = ffmpeg::init() {
                log::error!("FFmpeg init failed: {error}");
            }
            // FFmpeg는 기본으로 경고를 stderr에 쓴다. BMS 동영상은 손상된 프레임이 흔해서 에러만 남긴다.
            ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Error);
        });
        let input = ffmpeg::format::input(path)?;
        let stream = input
            .streams()
            .best(media::Type::Video)
            .ok_or(ffmpeg::Error::StreamNotFound)?;
        let stream_index = stream.index();
        let time_base = stream.time_base();
        let start_pts = match stream.start_time() {
            ffmpeg::ffi::AV_NOPTS_VALUE => 0,
            start => start,
        };
        let frame_duration_ns = frame_duration_ns(&stream);
        let mut context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?;
        context.set_threading(threading::Config {
            kind: threading::Type::Frame,
            count: 0,
        });
        let decoder = context.decoder().video()?;
        let (width, height) = output_size(decoder.width(), decoder.height());
        if width == 0 || height == 0 {
            return Err(ffmpeg::Error::InvalidData.into());
        }
        Ok(Self {
            input,
            stream_index,
            decoder,
            time_base,
            start_pts,
            frame_duration_ns,
            info: VideoInfo { width, height },
            decoded: frame::Video::empty(),
            converted: frame::Video::new(Pixel::RGBA, width, height),
            scaler: None,
            decoded_frame_count: 0,
            sent_eof: false,
        })
    }

    pub(crate) fn info(&self) -> VideoInfo {
        self.info
    }

    pub(crate) fn frame_duration_ns(&self) -> i64 {
        self.frame_duration_ns
    }

    /// 다음 프레임을 디코딩하고 동영상 시작부터 잰 표시 시각을 돌려준다. 끝이면 `None`.
    /// 색 변환은 하지 않는다. 늦은 프레임은 `convert_into`를 부르지 않고 버릴 수 있다.
    pub(crate) fn decode_next(&mut self) -> Result<Option<i64>, ffmpeg::Error> {
        loop {
            match self.decoder.receive_frame(&mut self.decoded) {
                Ok(()) => {
                    let index = self.decoded_frame_count;
                    self.decoded_frame_count += 1;
                    let pts_ns = match self.decoded.timestamp() {
                        Some(pts) => self.pts_to_ns(pts),
                        None => index * self.frame_duration_ns,
                    };
                    return Ok(Some(pts_ns.max(0)));
                }
                Err(ffmpeg::Error::Eof) => return Ok(None),
                Err(ffmpeg::Error::Other { errno: EAGAIN }) => self.feed_packet()?,
                Err(error) => return Err(error),
            }
        }
    }

    fn feed_packet(&mut self) -> Result<(), ffmpeg::Error> {
        if self.sent_eof {
            return Err(ffmpeg::Error::Eof);
        }
        let mut packet = ffmpeg::Packet::empty();
        loop {
            match packet.read(&mut self.input) {
                Ok(()) if packet.stream() == self.stream_index => break,
                Ok(()) => {}
                Err(ffmpeg::Error::Eof) => {
                    self.sent_eof = true;
                    return self.decoder.send_eof();
                }
                Err(error) => return Err(error),
            }
        }
        match self.decoder.send_packet(&packet) {
            // 손상된 패킷 하나 때문에 동영상 전체를 멈추지 않는다.
            Err(ffmpeg::Error::InvalidData) => Ok(()),
            result => result,
        }
    }

    /// 마지막으로 디코딩한 프레임을 RGBA로 바꿔 `rgba`(`info().frame_bytes()` 크기)에 쓴다.
    pub(crate) fn convert_into(&mut self, rgba: &mut [u8]) -> Result<(), ffmpeg::Error> {
        let format = self.decoded.format();
        let (width, height) = (self.decoded.width(), self.decoded.height());
        let scaler_matches = self.scaler.as_ref().is_some_and(|scaler| {
            scaler.source_format == format
                && scaler.source_width == width
                && scaler.source_height == height
        });
        if !scaler_matches {
            self.scaler = Some(Scaler {
                context: scaling::Context::get(
                    format,
                    width,
                    height,
                    Pixel::RGBA,
                    self.info.width,
                    self.info.height,
                    scaling::Flags::BILINEAR,
                )?,
                source_format: format,
                source_width: width,
                source_height: height,
            });
        }
        let scaler = self.scaler.as_mut().expect("바로 위에서 만들었다");
        scaler.context.run(&self.decoded, &mut self.converted)?;
        let row_bytes = self.info.width as usize * RGBA_BYTES;
        let stride = self.converted.stride(0);
        let data = self.converted.data(0);
        for (row, target) in rgba.chunks_exact_mut(row_bytes).enumerate() {
            let start = row * stride;
            target.copy_from_slice(&data[start..start + row_bytes]);
        }
        Ok(())
    }

    fn pts_to_ns(&self, pts: i64) -> i64 {
        let ticks = i128::from(pts) - i128::from(self.start_pts);
        let ns = ticks * i128::from(self.time_base.numerator()) * NANOS_PER_SECOND
            / i128::from(self.time_base.denominator().max(1));
        i64::try_from(ns).unwrap_or(i64::MAX)
    }
}

fn frame_duration_ns(stream: &Stream<'_>) -> i64 {
    [stream.avg_frame_rate(), stream.rate()]
        .into_iter()
        .find(|rate| rate.numerator() > 0 && rate.denominator() > 0)
        .and_then(|rate| {
            let ns =
                NANOS_PER_SECOND * i128::from(rate.denominator()) / i128::from(rate.numerator());
            i64::try_from(ns).ok()
        })
        .filter(|&ns| ns > 0)
        .unwrap_or(FALLBACK_FRAME_DURATION_NS)
}

/// 긴 변이 `MAX_OUTPUT_SIDE_PX`를 넘으면 비율을 유지해 줄인다.
fn output_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= MAX_OUTPUT_SIDE_PX {
        return (width, height);
    }
    let scale = |side: u32| {
        (u64::from(side) * u64::from(MAX_OUTPUT_SIDE_PX) / u64::from(longest)).max(1) as u32
    };
    (scale(width), scale(height))
}
