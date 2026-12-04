use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use prismic_bms::{BgaEvent, BgaImageId, BgaLayer, load_chart_file};

use super::*;
use crate::image::{BgaImage, black_transparent, decode_image, pad_to_standard_size};
use crate::schedule::{Segment, video_segments};

const FIXTURE_VIDEO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red_64x48_1s.mpg");
const NANOS_PER_SECOND: i64 = 1_000_000_000;
const WAIT_LIMIT: Duration = Duration::from_secs(5);

static NEXT_DIR_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("prismic-bga-test-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn event(time_ns: i64, layer: BgaLayer, image: u16) -> BgaEvent {
    BgaEvent {
        time_ns,
        layer,
        image: BgaImageId(image),
    }
}

fn solid(width: u32, height: u32, rgba: [u8; 4]) -> BgaImage {
    BgaImage {
        width,
        height,
        rgba: rgba.repeat(width as usize * height as usize),
    }
}

fn write_png(path: &Path, width: u32, height: u32, rgba: [u8; 4]) {
    let image = solid(width, height, rgba);
    ::image::save_buffer(
        path,
        &image.rgba,
        width,
        height,
        ::image::ExtendedColorType::Rgba8,
    )
    .unwrap();
}

fn pixel(image: &BgaImage, x: u32, y: u32) -> [u8; 4] {
    let start = (y * image.width + x) as usize * 4;
    image.rgba[start..start + 4].try_into().unwrap()
}

#[test]
fn video_segment_ends_when_its_layer_changes() {
    let events = [
        event(0, BgaLayer::Base, 1),
        event(100, BgaLayer::Overlay, 2),
        event(500, BgaLayer::Base, 3),
    ];
    assert_eq!(
        video_segments(&events, BgaImageId(1)),
        [Segment {
            start_ns: 0,
            end_ns: 500
        }]
    );
}

#[test]
fn video_restarts_when_triggered_again() {
    let events = [
        event(0, BgaLayer::Base, 1),
        event(300, BgaLayer::Overlay, 1),
        event(400, BgaLayer::Poor, 1),
    ];
    assert_eq!(
        video_segments(&events, BgaImageId(1)),
        [
            Segment {
                start_ns: 0,
                end_ns: 300
            },
            Segment {
                start_ns: 300,
                end_ns: i64::MAX
            },
        ]
    );
}

#[test]
fn same_time_event_on_same_layer_replaces_video() {
    let events = [event(0, BgaLayer::Base, 1), event(0, BgaLayer::Base, 2)];
    assert!(video_segments(&events, BgaImageId(1)).is_empty());
}

#[test]
fn small_image_is_centered_at_top_of_standard_canvas() {
    let padded = pad_to_standard_size(solid(64, 48, [10, 20, 30, 255]));
    assert_eq!((padded.width, padded.height), (256, 256));
    assert_eq!(pixel(&padded, 96, 0), [10, 20, 30, 255]);
    assert_eq!(pixel(&padded, 159, 47), [10, 20, 30, 255]);
    assert_eq!(pixel(&padded, 95, 0), [0, 0, 0, 0]);
    assert_eq!(pixel(&padded, 160, 0), [0, 0, 0, 0]);
    assert_eq!(pixel(&padded, 100, 48), [0, 0, 0, 0]);
}

#[test]
fn large_or_standard_image_is_not_padded() {
    for (width, height) in [(256, 256), (300, 200)] {
        let image = pad_to_standard_size(solid(width, height, [1, 2, 3, 255]));
        assert_eq!((image.width, image.height), (width, height));
    }
}

#[test]
fn layer_copy_makes_only_exact_black_transparent() {
    let mut image = solid(2, 1, [0, 0, 0, 255]);
    image.rgba[4..8].copy_from_slice(&[1, 0, 0, 255]);
    let keyed = black_transparent(&image);
    assert_eq!(pixel(&keyed, 0, 0), [0, 0, 0, 0]);
    assert_eq!(pixel(&keyed, 1, 0), [1, 0, 0, 255]);
}

#[test]
fn image_without_any_alpha_becomes_opaque() {
    let dir = TempDir::new();
    let path = dir.path("a.png");
    write_png(&path, 256, 256, [50, 60, 70, 0]);
    let image = decode_image(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(pixel(&image, 0, 0), [50, 60, 70, 255]);
}

fn write_chart(dir: &TempDir, headers: &str, channels: &str) -> prismic_bms::Chart {
    let path = dir.path("chart.bms");
    let text = format!("#PLAYER 1\n#BPM 120\n{headers}\n#00111:01\n{channels}\n");
    std::fs::write(&path, text).unwrap();
    load_chart_file(&path).unwrap()
}

#[test]
fn missing_bmp_falls_back_to_png_with_other_case() {
    let dir = TempDir::new();
    write_png(&dir.path("BACK.PNG"), 256, 256, [9, 9, 9, 255]);
    let chart = write_chart(&dir, "#BMP01 back.bmp", "#00104:01\n#00107:01");
    let result = load_bga(&chart);
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    let BgaAsset::Image {
        opaque: Some(opaque),
        black_transparent: Some(keyed),
    } = &result.assets[0]
    else {
        panic!("{:?}", result.assets[0]);
    };
    assert_eq!(pixel(opaque, 0, 0), [9, 9, 9, 255]);
    assert_eq!(pixel(keyed, 0, 0), [9, 9, 9, 255]);
}

#[test]
fn poor_channel_image_is_not_loaded() {
    let dir = TempDir::new();
    write_png(&dir.path("miss.png"), 256, 256, [1, 1, 1, 255]);
    let chart = write_chart(&dir, "#BMP01 miss.png", "#00106:01");
    let result = load_bga(&chart);
    assert_eq!(result.assets, [BgaAsset::Missing]);
    assert!(result.failures.is_empty());
}

#[test]
fn unused_and_missing_images() {
    let dir = TempDir::new();
    let chart = write_chart(&dir, "#BMP01 nothing.bmp\n#BMP02 unused.bmp", "#00104:01");
    let result = load_bga(&chart);
    assert_eq!(result.assets, [BgaAsset::Missing, BgaAsset::Missing]);
    assert_eq!(result.failures.len(), 1);
    assert_eq!(result.failures[0].image, BgaImageId(0));
}

/// 디코드 스레드는 따로 돌아서 원하는 변화가 나올 때까지 기다린다. 마지막으로 본 변화를 돌려준다.
fn wait_for_update(videos: &mut VideoFrames, now_ns: i64, expected: &str) -> String {
    let started = Instant::now();
    let mut last = String::from("none");
    while started.elapsed() < WAIT_LIMIT {
        videos.advance(now_ns);
        match videos.take_update(0) {
            Some(FrameUpdate::Frame {
                segment_start_ns,
                rgba,
            }) => last = format!("frame {segment_start_ns} {}", rgba.len()),
            Some(FrameUpdate::Ended { segment_start_ns }) => {
                last = format!("ended {segment_start_ns}");
            }
            None => std::thread::sleep(Duration::from_millis(1)),
        }
        if last == expected {
            break;
        }
    }
    last
}

#[test]
fn video_is_prerolled_and_plays_until_its_end() {
    let dir = TempDir::new();
    std::fs::copy(FIXTURE_VIDEO, dir.path("movie.mpg")).unwrap();
    let chart = write_chart(&dir, "#BMP01 movie.mpg", "#00004:01");
    let mut result = load_bga(&chart);
    let BgaAsset::Video { slot: 0, info } = result.assets[0] else {
        panic!("{:?}", result.assets[0]);
    };
    assert_eq!((info.width, info.height), (64, 48));
    let videos = &mut result.videos;

    // 로드가 끝났을 때 첫 프레임이 이미 준비돼 있어야 한다.
    videos.advance(0);
    let Some(FrameUpdate::Frame {
        segment_start_ns: 0,
        rgba,
    }) = videos.take_update(0)
    else {
        panic!("first frame was not prerolled");
    };
    assert_eq!(rgba.len(), info.frame_bytes());
    assert!(
        rgba[0] > 200 && rgba[1] < 50 && rgba[2] < 50,
        "{:?}",
        &rgba[..4]
    );
    assert!(videos.take_update(0).is_none());

    let mid_frame = format!("frame 0 {}", info.frame_bytes());
    assert_eq!(
        wait_for_update(videos, NANOS_PER_SECOND / 2, &mid_frame),
        mid_frame
    );
    assert_eq!(
        wait_for_update(videos, 2 * NANOS_PER_SECOND, "ended 0"),
        "ended 0"
    );
}

#[test]
fn video_restart_plays_from_first_frame_again() {
    let dir = TempDir::new();
    std::fs::copy(FIXTURE_VIDEO, dir.path("movie.mpg")).unwrap();
    // 120BPM 4/4 한 마디 = 2초. 마디 0과 마디 2 시작에서 같은 동영상을 재생한다.
    let chart = write_chart(&dir, "#BMP01 movie.mpg", "#00004:01\n#00204:01");
    let mut result = load_bga(&chart);
    let videos = &mut result.videos;
    assert_eq!(
        wait_for_update(videos, 3 * NANOS_PER_SECOND / 2, "ended 0"),
        "ended 0"
    );
    let restarted = format!("frame {} {}", 4 * NANOS_PER_SECOND, 64 * 48 * 4);
    assert_eq!(
        wait_for_update(videos, 4 * NANOS_PER_SECOND, &restarted),
        restarted
    );
    assert_eq!(result.videos.counters().decode_errors, 0);
}
