//! 플레이 스킨 이미지를 곡마다 다시 디코딩·업로드하지 않게 RAM 캐시와 VRAM 상주 텍스처로 들고 있는다
//! (docs/adr/0025-resident-play-skin-textures.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

use prismic_config::ScreenSkin;
use prismic_gpu::{GpuError, ImageRgba8, ResidentTextureId};
use prismic_skin::SkinImageCache;

use crate::song_load::{PlayOptions, boot_system_ops};
use crate::texture_upload::TEXTURE_UPLOAD_BYTES_PER_FRAME;
use crate::window::Gpu;

/// 부팅 때 읽는 플레이 스킨.
pub(crate) struct PlaySkinSource {
    pub skin_path: PathBuf,
    pub skins_dir: PathBuf,
    pub skin_settings: ScreenSkin,
    pub options: PlayOptions,
}

pub(crate) struct PlaySkinTextures {
    preload: Option<JoinHandle<SkinImageCache>>,
    /// 곡 로드 스레드와 같이 쓴다. 부팅 디코딩이 끝나기 전에는 비어 있다.
    cache: Arc<SkinImageCache>,
    /// 부팅 캐시 중 아직 VRAM에 올리지 않은 경로(경로순).
    boot_uploads: Vec<PathBuf>,
    /// 원본 파일 경로 → VRAM 상주 텍스처. 같은 경로면 픽셀이 같다.
    resident: HashMap<PathBuf, ResidentTextureId>,
}

impl PlaySkinTextures {
    /// 별도 스레드에서 `source`의 `#IMAGE` 이미지를 디코딩한다. 폰트 텍스처는 곡마다 쓰는 글자만 읽으므로 여기서 읽지 않는다.
    pub(crate) fn start(source: Option<PlaySkinSource>) -> Self {
        let preload = source.and_then(|source| {
            let spawned = std::thread::Builder::new()
                .name("play-skin-preload".into())
                .spawn(move || preload(&source));
            spawned
                .inspect_err(|error| log::error!("failed to start the play skin preload: {error}"))
                .ok()
        });
        Self {
            preload,
            cache: Arc::default(),
            boot_uploads: Vec::new(),
            resident: HashMap::new(),
        }
    }

    /// 부팅 디코딩이 끝났으면 받아서 이번 프레임 몫을 VRAM에 올린다.
    pub(crate) fn update(&mut self, gpu: &mut Gpu<'_>) -> Result<(), GpuError> {
        if let Some(preload) = self.preload.take_if(|preload| preload.is_finished()) {
            let cache = preload.join().unwrap_or_else(|_| {
                log::error!("play skin preload thread panicked");
                SkinImageCache::default()
            });
            log::info!(
                "play skin: preload {} images, {:.1} MiB",
                cache.len(),
                cache.rgba_bytes() as f64 / crate::BYTES_PER_MIB
            );
            self.boot_uploads = cache.paths().map(Path::to_path_buf).collect();
            self.boot_uploads.reverse();
            self.cache = Arc::new(cache);
        }
        let mut budget_bytes = TEXTURE_UPLOAD_BYTES_PER_FRAME;
        while let Some(path) = self.boot_uploads.last() {
            let Some(image) = self.cache.get(path) else {
                self.boot_uploads.pop();
                continue;
            };
            let size = image.rgba.len();
            if size > budget_bytes && budget_bytes < TEXTURE_UPLOAD_BYTES_PER_FRAME {
                break;
            }
            budget_bytes = budget_bytes.saturating_sub(size);
            let path = self.boot_uploads.pop().expect("checked above");
            let rgba = ImageRgba8 {
                width: image.width,
                height: image.height,
                rgba: &image.rgba,
            };
            self.upload(gpu, path, &rgba)?;
        }
        Ok(())
    }

    /// 부팅 디코딩과 VRAM 업로드가 끝났다(플레이 스킨이 없어도 끝난 것으로 본다).
    pub(crate) fn is_settled(&self) -> bool {
        self.preload.is_none() && self.boot_uploads.is_empty()
    }

    pub(crate) fn cache(&self) -> Arc<SkinImageCache> {
        Arc::clone(&self.cache)
    }

    pub(crate) fn resident(&self, path: &Path) -> Option<ResidentTextureId> {
        self.resident.get(path).copied()
    }

    /// `image`(파일 `path`의 픽셀)를 VRAM 상주 텍스처로 올리고 `path`로 기억한다.
    pub(crate) fn upload(
        &mut self,
        gpu: &mut Gpu<'_>,
        path: PathBuf,
        image: &ImageRgba8<'_>,
    ) -> Result<ResidentTextureId, GpuError> {
        let texture = gpu.upload_resident_texture(image)?;
        self.resident.insert(path, texture);
        Ok(texture)
    }
}

fn preload(source: &PlaySkinSource) -> SkinImageCache {
    let settings = crate::select_skin::skin_settings(&source.skin_settings);
    let no_font_chars = std::collections::BTreeSet::new();
    match prismic_skin_loader::preload_play_skin_images(
        &source.skin_path,
        &source.skins_dir,
        &settings,
        &boot_system_ops(source.options),
        Some(&no_font_chars),
    ) {
        Ok(cache) => cache,
        Err(error) => {
            log::warn!("play skin preload {}: {error}", source.skin_path.display());
            SkinImageCache::default()
        }
    }
}
