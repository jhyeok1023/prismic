use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// RGBA8, 행 우선, 위에서 아래로. `rgba.len() == width * height * 4`.
/// 픽셀은 공유한다. 복제해도 픽셀을 복사하지 않는다(`SkinImageCache`와 스킨이 같은 픽셀을 쓴다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// 경로별로 미리 디코딩한 스킨 이미지. 스킨을 읽을 때 여기 있는 경로는 디코딩하지 않고 픽셀을 공유한다.
/// 순회는 경로순이다.
#[derive(Debug, Clone, Default)]
pub struct SkinImageCache {
    images: BTreeMap<PathBuf, SkinImage>,
}

impl SkinImageCache {
    pub fn len(&self) -> usize {
        self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    /// 픽셀 바이트 합.
    pub fn rgba_bytes(&self) -> usize {
        self.images.values().map(|image| image.rgba.len()).sum()
    }

    /// 픽셀은 복사하지 않고 공유한다.
    pub fn get(&self, path: &Path) -> Option<SkinImage> {
        self.images.get(path).cloned()
    }

    /// 경로순.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.images.keys().map(PathBuf::as_path)
    }

    pub(crate) fn insert(&mut self, path: PathBuf, image: SkinImage) {
        self.images.insert(path, image);
    }
}

/// `paths`를 여러 스레드로 디코딩한다. 결과는 `paths` 순서다.
pub(crate) fn load_images_in_parallel(paths: &[PathBuf]) -> Vec<Result<SkinImage, ImageError>> {
    // 스킨을 읽는 동안에도 화면을 그려야 하므로 렌더 스레드 몫으로 코어 하나를 남긴다.
    let worker_count = std::thread::available_parallelism()
        .map_or(1, |count| count.get().saturating_sub(1))
        .min(paths.len())
        .max(1);
    let next_index = AtomicUsize::new(0);
    let mut slots: Vec<Option<Result<SkinImage, ImageError>>> =
        paths.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..worker_count)
            .map(|_| {
                scope.spawn(|| {
                    let mut finished = Vec::new();
                    loop {
                        let index = next_index.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(index) else {
                            break;
                        };
                        finished.push((index, load_image(path)));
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
        .map(|slot| slot.expect("every index is decoded once"))
        .collect()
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

/// 이미지 파일 크기 상한. 스킨 아틀라스 PNG는 수십 MB를 넘지 않는다.
/// 스킨 경로는 아무 파일이나 가리킬 수 있어서 FIFO·`/dev/zero`로 로더가 멈추거나 메모리를 다 쓰지 않게 한다.
const IMAGE_MAX_BYTES: u64 = 64 * 1024 * 1024;
const CIM_HEADER_BYTES: usize = 12;
/// 압축 해제 크기 상한. 스킨에서 본 가장 큰 이미지(3840x1080 RGB)보다 넉넉히 크다.
const CIM_MAX_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024;
const RGB_BYTES: usize = 3;
const RGBA_BYTES: usize = 4;
const OPAQUE_ALPHA: u8 = 255;

pub(crate) fn load_image(path: &Path) -> Result<SkinImage, ImageError> {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let decode = match extension.as_str() {
        "cim" => decode_cim,
        "png" => decode_png,
        _ => return Err(ImageError::Unsupported),
    };
    let bytes = prismic_fs::read_regular_file(path, IMAGE_MAX_BYTES).map_err(ImageError::Io)?;
    decode(&bytes)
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
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or(ImageError::Cim("image dimensions overflow"))?;
    let expected_bytes = pixel_count
        .checked_mul(bytes_per_pixel)
        .ok_or(ImageError::Cim("image dimensions overflow"))?;
    if pixels.len() != expected_bytes {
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
        rgba: rgba.into(),
    })
}

fn decode_png(bytes: &[u8]) -> Result<SkinImage, ImageError> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(ImageError::Decode)?
        .into_rgba8();
    Ok(SkinImage {
        width: decoded.width(),
        height: decoded.height(),
        rgba: decoded.into_raw().into(),
    })
}
