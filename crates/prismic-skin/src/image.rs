use std::path::Path;

/// RGBA8, 행 우선, 위에서 아래로. `rgba.len() == width * height * 4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
pub(crate) enum ImageError {
    Io(std::io::Error),
    Cim(&'static str),
    Decode(image::ImageError),
    Unsupported,
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Cim(reason) => write!(f, "invalid .cim: {reason}"),
            Self::Decode(error) => write!(f, "{error}"),
            Self::Unsupported => write!(f, "unsupported image format"),
        }
    }
}

const CIM_HEADER_BYTES: usize = 12;
/// 압축 해제 크기 상한. 스킨에서 본 가장 큰 이미지(3840x1080 RGB)보다 넉넉히 크다.
const CIM_MAX_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024;
const RGB_BYTES: usize = 3;
const RGBA_BYTES: usize = 4;
const OPAQUE_ALPHA: u8 = 255;

pub(crate) fn load_image(path: &Path) -> Result<SkinImage, ImageError> {
    let bytes = std::fs::read(path).map_err(ImageError::Io)?;
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "cim" => decode_cim(&bytes),
        "png" => decode_png(&bytes),
        _ => Err(ImageError::Unsupported),
    }
}

/// `.cim`은 공식 문서가 없다. 배포된 스킨 파일에서 확인한 구조:
/// zlib 스트림을 풀면 `u32 BE 폭, u32 BE 높이, u32 BE 픽셀당 바이트(3 = RGB, 4 = RGBA)` 다음에 픽셀이 위에서부터 이어진다.
pub(crate) fn decode_cim(bytes: &[u8]) -> Result<SkinImage, ImageError> {
    let data =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, CIM_MAX_DECOMPRESSED_BYTES)
            .map_err(|_| ImageError::Cim("zlib decompression failed"))?;
    let header = data
        .get(..CIM_HEADER_BYTES)
        .ok_or(ImageError::Cim("truncated header"))?;
    let read_u32 = |offset: usize| {
        u32::from_be_bytes([
            header[offset],
            header[offset + 1],
            header[offset + 2],
            header[offset + 3],
        ])
    };
    let width = read_u32(0);
    let height = read_u32(4);
    let bytes_per_pixel = read_u32(8) as usize;
    let pixels = &data[CIM_HEADER_BYTES..];
    let pixel_count = width as usize * height as usize;
    if pixels.len() != pixel_count * bytes_per_pixel {
        return Err(ImageError::Cim("pixel data size does not match header"));
    }
    let rgba = match bytes_per_pixel {
        RGBA_BYTES => pixels.to_vec(),
        RGB_BYTES => {
            let mut rgba = Vec::with_capacity(pixel_count * RGBA_BYTES);
            for rgb in pixels.as_chunks::<RGB_BYTES>().0 {
                rgba.extend_from_slice(rgb);
                rgba.push(OPAQUE_ALPHA);
            }
            rgba
        }
        _ => return Err(ImageError::Cim("unsupported bytes per pixel")),
    };
    Ok(SkinImage {
        width,
        height,
        rgba,
    })
}

fn decode_png(bytes: &[u8]) -> Result<SkinImage, ImageError> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(ImageError::Decode)?
        .into_rgba8();
    Ok(SkinImage {
        width: decoded.width(),
        height: decoded.height(),
        rgba: decoded.into_raw(),
    })
}
