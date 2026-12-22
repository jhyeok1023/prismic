//! 스킨 형식을 경로 확장자로 골라 읽는다. 앱은 스킨을 이 크레이트로만 읽는다(docs/adr/0040-native-skin-format.md).
//!
//! - `.pskin`: 자체 형식. 컴파일된 스킨(`NativeSkin`)을 준다.
//! - `.lr2skin`·CSV(LR2), `.luaskin`(beatoraja Lua): 시험 기간에는 옛 모델(`PlaySkin`·`SelectSkin`)을 준다.
//!   LR2·Lua 가져오기가 생기면 이것도 `NativeSkin`으로 바뀐다.

#![forbid(unsafe_code)]

use std::error::Error;
use std::path::{Path, PathBuf};

use prismic_pskin::CompiledSkin;
use prismic_pskin::model::ImageDef;
use prismic_skin::{
    PlaySkin, PlaySkinLoad, SelectSkin, SkinImage, SkinImageCache, SkinSettings, SystemOps,
};

pub type SkinLoadError = Box<dyn Error + Send + Sync>;

/// 자체 형식 스킨 파일의 확장자.
pub const NATIVE_SKIN_EXTENSION: &str = "pskin";

const WHITE_PIXEL: [u8; 4] = [u8::MAX; 4];

pub fn is_native_skin(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(NATIVE_SKIN_EXTENSION))
}

/// 컴파일된 스킨과 디코딩한 이미지.
#[derive(Debug, Clone)]
pub struct NativeSkin {
    pub skin: CompiledSkin,
    /// `skin.images`, `skin.videos`, 흰 1×1(`CompiledSkin::white_image`) 순서. 곡마다 바뀌는 이미지(`ImageDef::System`), 동영상,
    /// 읽지 못한 파일은 `None`이다.
    pub images: Vec<Option<SkinImage>>,
    /// `images`와 같은 순서의 원본 파일 경로. 파일에서 읽은 이미지만 `Some`이다.
    pub image_paths: Vec<Option<PathBuf>>,
}

/// `.pskin`을 컴파일하고 이미지를 디코딩한다. `image_cache`에 있는 경로는 디코딩하지 않는다.
/// 컴파일 경고는 로그로 남긴다.
///
/// # Errors
///
/// 문법·컴파일 오류(파일·줄·열이 붙는다).
pub fn load_native_skin(
    path: &Path,
    settings: &prismic_pskin::Settings,
    image_cache: &SkinImageCache,
) -> Result<NativeSkin, SkinLoadError> {
    let skin = compile_native_skin(path, settings)?;
    let mut image_paths: Vec<Option<PathBuf>> = skin
        .images
        .iter()
        .map(|image| match image {
            ImageDef::File(path) => Some(path.clone()),
            ImageDef::System(_) => None,
        })
        .collect();
    image_paths.resize(skin.white_image() + 1, None);
    let mut images: Vec<Option<SkinImage>> = image_paths
        .iter()
        .map(|path| path.as_deref().and_then(|path| image_cache.get(path)))
        .collect();
    let missing: Vec<usize> = (0..images.len())
        .filter(|&index| images[index].is_none() && image_paths[index].is_some())
        .collect();
    let missing_paths: Vec<PathBuf> = missing
        .iter()
        .filter_map(|&index| image_paths[index].clone())
        .collect();
    for (index, image) in missing
        .into_iter()
        .zip(prismic_skin::load_skin_images(&missing_paths))
    {
        images[index] = image;
    }
    images[skin.white_image()] = Some(SkinImage {
        width: 1,
        height: 1,
        rgba: WHITE_PIXEL.to_vec().into(),
    });
    Ok(NativeSkin {
        skin,
        images,
        image_paths,
    })
}

/// `.pskin`을 컴파일만 한다(이미지는 읽지 않는다). 컴파일 경고는 로그로 남긴다.
///
/// # Errors
///
/// 문법·컴파일 오류(파일·줄·열이 붙는다).
pub fn compile_native_skin(
    path: &Path,
    settings: &prismic_pskin::Settings,
) -> Result<CompiledSkin, SkinLoadError> {
    let compiled = prismic_pskin::load(path, settings)?;
    if !compiled.warnings.is_empty() {
        let report = prismic_pskin::Diagnostics {
            files: compiled.files,
            items: compiled.warnings,
        };
        log::warn!("skin warnings:\n{report}");
    }
    Ok(compiled.skin)
}

/// `skins_dir`은 LR2 스킨의 `LR2files\Theme` 경로 기준이다. beatoraja 스킨은 스킨 파일 폴더 기준이라 쓰지 않는다.
///
/// # Errors
///
/// 스킨 파일을 읽지 못함, 스킨 형식 오류.
pub fn load_play_skin(
    skin_path: &Path,
    skins_dir: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    load: PlaySkinLoad<'_>,
) -> Result<PlaySkin, SkinLoadError> {
    if prismic_luaskin::is_lua_skin(skin_path) {
        return Ok(prismic_luaskin::load_play_skin_with(
            skin_path,
            settings,
            system_ops,
            load.image_cache,
        )?);
    }
    Ok(prismic_skin::load_play_skin_with(
        skin_path, skins_dir, settings, system_ops, load,
    )?)
}

/// `load_play_skin`과 같은 규칙으로 플레이 스킨 이미지를 미리 디코딩한다. `.pskin`은 파일 이미지를 모두 읽는다.
///
/// # Errors
///
/// 스킨 파일을 읽지 못함, 스킨 형식 오류.
pub fn preload_play_skin_images(
    skin_path: &Path,
    skins_dir: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    font_chars: Option<&std::collections::BTreeSet<char>>,
) -> Result<SkinImageCache, SkinLoadError> {
    if is_native_skin(skin_path) {
        let native = load_native_skin(
            skin_path,
            &native_settings(settings),
            &SkinImageCache::default(),
        )?;
        let mut cache = SkinImageCache::default();
        for (path, image) in native.image_paths.into_iter().zip(native.images) {
            if let (Some(path), Some(image)) = (path, image) {
                cache.insert(path, image);
            }
        }
        return Ok(cache);
    }
    if prismic_luaskin::is_lua_skin(skin_path) {
        return Ok(prismic_luaskin::preload_play_skin_images(
            skin_path, settings, system_ops,
        )?);
    }
    Ok(prismic_skin::preload_play_skin_images(
        skin_path, skins_dir, settings, system_ops, font_chars,
    )?)
}

/// 옛 모델의 스킨 설정에서 `.pskin` 컴파일 설정(옵션·파일 선택 제목 → 고른 값)을 만든다.
pub fn native_settings(settings: &SkinSettings) -> prismic_pskin::Settings {
    prismic_pskin::Settings {
        options: settings.option_choices.clone(),
        files: settings.file_choices.clone(),
    }
}

/// # Errors
///
/// 스킨 파일을 읽지 못함, 스킨 형식 오류.
pub fn load_select_skin(
    skin_path: &Path,
    skins_dir: &Path,
    settings: &SkinSettings,
) -> Result<SelectSkin, SkinLoadError> {
    if prismic_luaskin::is_lua_skin(skin_path) {
        return Ok(prismic_luaskin::load_select_skin(skin_path, settings)?);
    }
    Ok(prismic_skin::load_select_skin(
        skin_path, skins_dir, settings,
    )?)
}

/// # Errors
///
/// 스킨 파일을 읽지 못함, 스킨 형식 오류.
pub fn load_decide_skin(
    skin_path: &Path,
    skins_dir: &Path,
    settings: &SkinSettings,
) -> Result<SelectSkin, SkinLoadError> {
    if prismic_luaskin::is_lua_skin(skin_path) {
        return Ok(prismic_luaskin::load_decide_skin(skin_path, settings)?);
    }
    Ok(prismic_skin::load_decide_skin(
        skin_path, skins_dir, settings,
    )?)
}

/// # Errors
///
/// 스킨 파일을 읽지 못함, 스킨 형식 오류.
pub fn load_result_skin(
    skin_path: &Path,
    skins_dir: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<SelectSkin, SkinLoadError> {
    if prismic_luaskin::is_lua_skin(skin_path) {
        return Ok(prismic_luaskin::load_result_skin(
            skin_path, settings, system_ops,
        )?);
    }
    Ok(prismic_skin::load_result_skin(
        skin_path, skins_dir, settings, system_ops,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 저장소에 둔 손으로 쓴 예제 스킨이 형식 변경 뒤에도 컴파일되는지 본다.
    #[test]
    fn example_play_skin_compiles_and_decodes_images() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/skin-examples/minimal-play/play.pskin");
        let native = load_native_skin(
            &path,
            &prismic_pskin::Settings::default(),
            &SkinImageCache::default(),
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert!(native.skin.validate());
        let decoded = native.images.iter().flatten().count();
        let files = native.image_paths.iter().flatten().count();
        assert_eq!(decoded, files + 1, "file images and the white pixel");
        assert!(native.images[native.skin.white_image()].is_some());
        assert!(files > 0);
    }
}
