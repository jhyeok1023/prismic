use std::path::Path;

/// RGBA8, 행 우선, 위에서 아래로. `rgba.len() == width * height * 4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const RGBA_BYTES: usize = 4;
const ALPHA_OFFSET: usize = 3;
const OPAQUE_ALPHA: u8 = 255;
/// BMS BGA의 기본 크기. 이보다 작은 이미지는 이 크기 캔버스에 붙인다.
pub(crate) const STANDARD_BGA_SIZE_PX: u32 = 256;

/// 이미지 파일 크기 상한. 압축하지 않은 3840x2160 32비트 BMP(약 33 MB)도 들어간다.
/// `#BANNER`·`#STAGEFILE`은 파일 목록을 거치지 않으므로 FIFO·`/dev/zero`를 가리킬 수 있다.
const IMAGE_MAX_BYTES: u64 = 64 * 1024 * 1024;

fn read_image_bytes(path: &Path) -> Result<Vec<u8>, String> {
    prismic_fs::read_regular_file(path, IMAGE_MAX_BYTES).map_err(|error| error.to_string())
}

pub(crate) fn load_image(path: &Path) -> Result<BgaImage, String> {
    let bytes = read_image_bytes(path)?;
    decode_image(&bytes)
}

/// 확장자를 믿지 않고 내용으로 형식을 고른다. `.bmp`라고 적힌 PNG·JPEG 파일이 흔하다.
pub(crate) fn decode_image(bytes: &[u8]) -> Result<BgaImage, String> {
    let decoded = image::load_from_memory(bytes)
        .map_err(|error| error.to_string())?
        .into_rgba8();
    let mut image = BgaImage {
        width: decoded.width(),
        height: decoded.height(),
        rgba: decoded.into_raw(),
    };
    make_opaque_if_alpha_is_empty(&mut image);
    Ok(pad_to_standard_size(image))
}

pub(crate) fn load_resized(path: &Path, [width, height]: [u32; 2]) -> Result<BgaImage, String> {
    let bytes = read_image_bytes(path)?;
    let decoded = image::load_from_memory(&bytes)
        .map_err(|error| error.to_string())?
        .into_rgba8();
    let resized = image::imageops::resize(
        &decoded,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    let mut image = BgaImage {
        width,
        height,
        rgba: resized.into_raw(),
    };
    make_opaque_if_alpha_is_empty(&mut image);
    Ok(image)
}

/// 32비트 BMP는 알파 칸을 0으로 채워 두는 일이 많다. 모든 픽셀이 투명하면 알파를 쓰지 않은 그림으로 보고 불투명하게 만든다.
fn make_opaque_if_alpha_is_empty(image: &mut BgaImage) {
    let (pixels, _) = image.rgba.as_chunks_mut::<RGBA_BYTES>();
    if pixels.iter().any(|pixel| pixel[ALPHA_OFFSET] != 0) {
        return;
    }
    for pixel in pixels {
        pixel[ALPHA_OFFSET] = OPAQUE_ALPHA;
    }
}

/// 가로세로가 모두 256 이하면 256×256 투명 캔버스의 가로 가운데·맨 위에 붙인다(beatoraja `BGImageProcessor.convert`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/bga/BGImageProcessor.java
pub(crate) fn pad_to_standard_size(image: BgaImage) -> BgaImage {
    let size = STANDARD_BGA_SIZE_PX;
    if image.width.max(image.height) > size
        || (image.width == size && image.height == size)
        || image.width == 0
        || image.height == 0
    {
        return image;
    }
    let canvas_row_bytes = size as usize * RGBA_BYTES;
    let mut rgba = vec![0; canvas_row_bytes * size as usize];
    let left_bytes = ((size - image.width) / 2) as usize * RGBA_BYTES;
    let row_bytes = image.width as usize * RGBA_BYTES;
    for (row, source) in image.rgba.chunks_exact(row_bytes).enumerate() {
        let start = row * canvas_row_bytes + left_bytes;
        rgba[start..start + row_bytes].copy_from_slice(source);
    }
    BgaImage {
        width: size,
        height: size,
        rgba,
    }
}

/// 레이어(채널 07)용 사본. 정확히 (0, 0, 0)인 픽셀만 투명하게 한다. beatoraja 레이어 셰이더와 같은 조건이다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/glsl/layer.frag
pub(crate) fn black_transparent(image: &BgaImage) -> BgaImage {
    let mut keyed = image.clone();
    for pixel in keyed.rgba.as_chunks_mut::<RGBA_BYTES>().0 {
        if pixel[..ALPHA_OFFSET] == [0, 0, 0] {
            pixel[ALPHA_OFFSET] = 0;
        }
    }
    keyed
}
