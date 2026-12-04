//! BGA 파일을 찾아 이미지는 로드 때 RGBA8로 디코딩하고, 동영상은 디코드 스레드가 화면 시각을 따라 미리 디코딩한다.
//! SDL·GPU에 의존하지 않는다. 이유는 docs/adr/0004-bga-ffmpeg-streaming.md에 있다.

#![forbid(unsafe_code)]

mod image;
mod resolve;
mod schedule;
mod stream;
mod video;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use prismic_bms::{BgaImageId, BgaLayer, Chart};

use resolve::{DirectoryIndex, is_video_path};
use stream::VideoJob;

pub use image::BgaImage;
pub use stream::{FrameUpdate, VideoCounters, VideoFrames};
pub use video::VideoInfo;

/// `Chart::bga_paths` 하나의 로드 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgaAsset {
    /// 차트에서 쓰지 않거나, 찾지 못했거나, 읽지 못했다.
    Missing,
    /// 256×256 이하 이미지는 256×256 캔버스에 붙인 결과다.
    /// `opaque`는 베이스 채널에, `black_transparent`는 레이어 채널에 쓰는 경우에만 있다.
    Image {
        opaque: Option<BgaImage>,
        black_transparent: Option<BgaImage>,
    },
    /// 프레임은 `VideoFrames`의 `slot`번에서 받는다.
    Video { slot: usize, info: VideoInfo },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgaLoadFailure {
    pub image: BgaImageId,
    pub path: PathBuf,
    pub error: String,
}

pub struct BgaLoadResult {
    /// `Chart::bga_paths`와 같은 인덱스.
    pub assets: Vec<BgaAsset>,
    pub videos: VideoFrames,
    /// 인덱스 오름차순이다.
    pub failures: Vec<BgaLoadFailure>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Usage {
    opaque: bool,
    black_transparent: bool,
}

enum Plan {
    Unused,
    NotFound,
    Image(Vec<PathBuf>),
    Video { slot: usize, path: PathBuf },
}

/// 차트가 쓰는 BGA를 모두 읽는다. 플레이 전에 한 번 호출한다.
///
/// 이미지는 디코딩까지 마치고, 동영상은 디코드 스레드에서 열어 첫 프레임들을 채운 뒤 돌아온다.
/// 적힌 파일이 없으면 대소문자를 무시하고 찾은 뒤 같은 이름의 다른 확장자를 찾는다.
/// 동영상을 열지 못하면 같은 파일을 이미지로 읽어 본다. 실패한 BGA는 `Missing`으로 두고
/// `log::warn!`과 `failures`에 남긴다.
pub fn load_bga(chart: &Chart) -> BgaLoadResult {
    let usages = usages(chart);
    let directories = DirectoryIndex::build(&chart.bga_paths);
    let mut video_jobs = Vec::new();
    let plans: Vec<Plan> = chart
        .bga_paths
        .iter()
        .zip(&usages)
        .enumerate()
        .map(|(index, (path, usage))| {
            plan(index, path, *usage, &directories, chart, &mut video_jobs)
        })
        .collect();

    // 동영상 스레드가 첫 프레임을 채우는 동안 이미지를 디코딩한다.
    let (video_results, videos, images) = std::thread::scope(|scope| {
        let video_thread = scope.spawn(|| stream::start(video_jobs));
        let images = decode_in_parallel(&plans);
        let (video_results, videos) = video_thread
            .join()
            .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
        (video_results, videos, images)
    });

    let mut assets = Vec::with_capacity(plans.len());
    let mut failures = Vec::new();
    for (index, ((plan, image), usage)) in plans.iter().zip(images).zip(&usages).enumerate() {
        let id = BgaImageId(u16::try_from(index).expect("BGA ID는 2자리 36진수다"));
        let path = &chart.bga_paths[index];
        let mut fail = |error: String| {
            log::warn!("BGA {}: {error}", path.display());
            failures.push(BgaLoadFailure {
                image: id,
                path: path.clone(),
                error,
            });
            BgaAsset::Missing
        };
        let asset = match plan {
            Plan::Unused => BgaAsset::Missing,
            Plan::NotFound => fail(String::from("file not found")),
            Plan::Image(_) => match image {
                Some(Ok(image)) => image_asset(image, *usage),
                Some(Err(error)) => fail(error),
                None => fail(String::from("file not found")),
            },
            Plan::Video { slot, path: file } => match &video_results[*slot] {
                Ok(info) => BgaAsset::Video {
                    slot: *slot,
                    info: *info,
                },
                // beatoraja처럼 동영상으로 열지 못한 파일은 이미지로 읽어 본다.
                // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/bga/BGAProcessor.java (setModel)
                Err(video_error) => match image::load_image(file) {
                    Ok(image) => image_asset(image, *usage),
                    Err(_) => fail(format!("cannot open as video: {video_error}")),
                },
            },
        };
        assets.push(asset);
    }
    BgaLoadResult {
        assets,
        videos,
        failures,
    }
}

/// 시각 0부터 끝없이 반복 재생하는 동영상 하나를 연다(스킨 배경 등). 프레임은 `VideoFrames`의 0번 슬롯에서 받고,
/// `advance`에 주는 시각은 재생을 시작한 뒤 지난 ns다. 첫 프레임들을 채운 뒤 돌아온다.
///
/// # Errors
///
/// 파일을 동영상으로 열지 못하면 에러 메시지를 돌려준다.
pub fn open_looping_video(path: &Path) -> Result<(VideoInfo, VideoFrames), String> {
    let (mut infos, frames) = stream::start(vec![VideoJob {
        path: path.to_path_buf(),
        segments: vec![schedule::Segment {
            start_ns: 0,
            end_ns: i64::MAX,
        }],
        looping: true,
    }]);
    let info = infos
        .pop()
        .unwrap_or_else(|| Err(String::from("video decode thread did not start")))?;
    Ok((info, frames))
}

/// 정지 이미지를 읽어 `size_px` 크기로 늘이거나 줄인다(스테이지파일, 배너 등). 내용으로 형식을 고른다.
///
/// # Errors
///
/// 파일을 읽지 못하거나 이미지가 아니면 에러 메시지를 돌려준다.
pub fn load_image_resized(path: &Path, size_px: [u32; 2]) -> Result<BgaImage, String> {
    image::load_resized(path, size_px)
}

fn usages(chart: &Chart) -> Vec<Usage> {
    let mut usages = vec![Usage::default(); chart.bga_paths.len()];
    for event in &chart.bga_events {
        let Some(usage) = usages.get_mut(usize::from(event.image.0)) else {
            continue;
        };
        match event.layer {
            BgaLayer::Base => usage.opaque = true,
            BgaLayer::Overlay => usage.black_transparent = true,
            // POOR BGA는 그리지 않으므로(prismic-render `bga` 모듈) 읽지 않는다.
            BgaLayer::Poor => {}
        }
    }
    usages
}

fn plan(
    index: usize,
    path: &Path,
    usage: Usage,
    directories: &DirectoryIndex,
    chart: &Chart,
    video_jobs: &mut Vec<VideoJob>,
) -> Plan {
    if !usage.opaque && !usage.black_transparent {
        return Plan::Unused;
    }
    let candidates = directories.candidates(path);
    let Some(first) = candidates.first() else {
        return Plan::NotFound;
    };
    if is_video_path(first) {
        let slot = video_jobs.len();
        let id = BgaImageId(u16::try_from(index).expect("BGA ID는 2자리 36진수다"));
        video_jobs.push(VideoJob {
            path: first.clone(),
            segments: schedule::video_segments(&chart.bga_events, id),
            looping: false,
        });
        return Plan::Video {
            slot,
            path: first.clone(),
        };
    }
    let images: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|candidate| !is_video_path(candidate))
        .collect();
    if images.is_empty() {
        Plan::NotFound
    } else {
        Plan::Image(images)
    }
}

fn image_asset(image: BgaImage, usage: Usage) -> BgaAsset {
    let black_transparent = usage
        .black_transparent
        .then(|| image::black_transparent(&image));
    BgaAsset::Image {
        opaque: usage.opaque.then_some(image),
        black_transparent,
    }
}

/// 이미지 후보를 차례로 시도한다. 이미지 계획이 아니면 `None`이다.
fn decode_in_parallel(plans: &[Plan]) -> Vec<Option<Result<BgaImage, String>>> {
    // 곡을 읽는 동안에도 결정 화면을 그려야 하므로 렌더 스레드 몫으로 코어 하나를 남긴다.
    let worker_count = std::thread::available_parallelism()
        .map_or(1, |count| count.get().saturating_sub(1))
        .min(plans.len())
        .max(1);
    let next_index = AtomicUsize::new(0);
    let mut slots: Vec<Option<Result<BgaImage, String>>> = plans.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..worker_count)
            .map(|_| {
                scope.spawn(|| {
                    let mut finished = Vec::new();
                    loop {
                        let index = next_index.fetch_add(1, Ordering::Relaxed);
                        let Some(plan) = plans.get(index) else {
                            break;
                        };
                        if let Plan::Image(candidates) = plan {
                            finished.push((index, decode_first(candidates)));
                        }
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
}

fn decode_first(candidates: &[PathBuf]) -> Result<BgaImage, String> {
    let mut first_error = None;
    for candidate in candidates {
        match image::load_image(candidate) {
            Ok(image) => return Ok(image),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| String::from("file not found")))
}

#[cfg(test)]
mod tests;
