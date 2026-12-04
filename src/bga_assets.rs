#![forbid(unsafe_code)]

use std::time::Instant;

use prismic_bga::{BgaAsset, BgaImage, BgaLoadResult, load_bga};
use prismic_bms::Chart;
use prismic_gpu::ImageRgba8;
use prismic_render::{BgaSource, BgaTexture};
use prismic_skin::{PlaySkin, SkinObject};

/// 검은 칸을 채울 때 색을 곱해 쓰는 1×1 흰색.
const BLANK_RGBA: [u8; 4] = [255; 4];

/// BGA 텍스처가 GPU 이미지 목록의 어디에 있는지.
pub(crate) struct BgaLayout {
    /// `Chart::bga_paths`와 같은 인덱스.
    pub sources: Vec<BgaSource>,
    pub blank: BgaTexture,
    /// 동영상 슬롯 → 스트리밍 텍스처 슬롯. 열지 못한 동영상은 `None`이다.
    pub upload_slots: Vec<Option<usize>>,
}

/// 스킨에 BGA 영역이 있을 때만 읽는다. 그릴 곳이 없으면 디코딩할 이유가 없다.
pub(crate) fn load_for_skin(chart: &Chart, skin: Option<&PlaySkin>) -> Option<BgaLoadResult> {
    let has_area = skin?
        .objects
        .iter()
        .any(|object| matches!(object, SkinObject::Bga(_)));
    if !has_area {
        return None;
    }
    let started = Instant::now();
    let result = load_bga(chart);
    print_summary(&result, started.elapsed().as_secs_f64());
    Some(result)
}

fn print_summary(result: &BgaLoadResult, load_sec: f64) {
    let mut image_count = 0;
    let mut image_bytes = 0;
    let mut video_count = 0;
    for asset in &result.assets {
        match asset {
            BgaAsset::Missing => {}
            BgaAsset::Image {
                opaque,
                black_transparent,
            } => {
                image_count += 1;
                image_bytes += [opaque, black_transparent]
                    .into_iter()
                    .flatten()
                    .map(|image| image.rgba.len())
                    .sum::<usize>();
            }
            BgaAsset::Video { .. } => video_count += 1,
        }
    }
    println!(
        "BGA: {image_count} images ({:.1} MiB), {video_count} videos, failed {}, {load_sec:.2} s",
        image_bytes as f64 / crate::BYTES_PER_MIB,
        result.failures.len(),
    );
}

/// `images`(스킨 이미지가 이미 들어 있음) 뒤에 BGA 이미지를 붙이고, 동영상마다 스트리밍 텍스처 크기를 넣는다.
/// 스트리밍 텍스처의 이미지 인덱스는 정적 이미지를 모두 붙인 뒤에 정해진다.
pub(crate) fn append<'a>(
    assets: &'a [BgaAsset],
    video_slot_count: usize,
    images: &mut Vec<Option<ImageRgba8<'a>>>,
    streaming_sizes_px: &mut Vec<[u32; 2]>,
) -> BgaLayout {
    let blank = push_blank(images);
    let mut push = |image: &'a BgaImage| {
        images.push(Some(ImageRgba8 {
            width: image.width,
            height: image.height,
            rgba: &image.rgba,
        }));
        BgaTexture {
            image: images.len() - 1,
            width_px: image.width,
            height_px: image.height,
        }
    };
    let mut push_image = |image: &'a Option<BgaImage>| image.as_ref().map(&mut push);
    let mut sources: Vec<BgaSource> = assets
        .iter()
        .map(|asset| match asset {
            BgaAsset::Missing | BgaAsset::Video { .. } => BgaSource::Missing,
            BgaAsset::Image {
                opaque,
                black_transparent,
            } => BgaSource::Image {
                opaque: push_image(opaque),
                black_transparent: push_image(black_transparent),
            },
        })
        .collect();

    let first_streaming_image = images.len();
    let mut upload_slots = vec![None; video_slot_count];
    for (source, asset) in sources.iter_mut().zip(assets) {
        let BgaAsset::Video { slot, info } = asset else {
            continue;
        };
        let streaming_slot = streaming_sizes_px.len();
        streaming_sizes_px.push([info.width, info.height]);
        if let Some(upload_slot) = upload_slots.get_mut(*slot) {
            *upload_slot = Some(streaming_slot);
        }
        *source = BgaSource::Video {
            slot: *slot,
            texture: BgaTexture {
                image: first_streaming_image + streaming_slot,
                width_px: info.width,
                height_px: info.height,
            },
        };
    }
    BgaLayout {
        sources,
        blank,
        upload_slots,
    }
}

fn push_blank(images: &mut Vec<Option<ImageRgba8<'_>>>) -> BgaTexture {
    images.push(Some(ImageRgba8 {
        width: 1,
        height: 1,
        rgba: &BLANK_RGBA,
    }));
    BgaTexture {
        image: images.len() - 1,
        width_px: 1,
        height_px: 1,
    }
}
