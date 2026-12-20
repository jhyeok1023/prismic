//! 스킨 형식(LR2 `.lr2skin`, beatoraja `.luaskin`)을 경로 확장자로 골라 읽는다(.claude/rules/config.md).

use std::error::Error;
use std::path::Path;

use prismic_skin::{PlaySkin, PlaySkinLoad, SelectSkin, SkinImageCache, SkinSettings, SystemOps};

pub(crate) type SkinLoadError = Box<dyn Error>;

/// `skins_dir`은 LR2 스킨의 `LR2files\Theme` 경로 기준이다. beatoraja 스킨은 스킨 파일 폴더 기준이라 쓰지 않는다.
pub(crate) fn load_play_skin(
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

/// `load_play_skin`과 같은 규칙으로 플레이 스킨 이미지를 미리 디코딩한다.
pub(crate) fn preload_play_skin_images(
    skin_path: &Path,
    skins_dir: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    font_chars: Option<&std::collections::BTreeSet<char>>,
) -> Result<SkinImageCache, SkinLoadError> {
    if prismic_luaskin::is_lua_skin(skin_path) {
        return Ok(prismic_luaskin::preload_play_skin_images(
            skin_path, settings, system_ops,
        )?);
    }
    Ok(prismic_skin::preload_play_skin_images(
        skin_path, skins_dir, settings, system_ops, font_chars,
    )?)
}

pub(crate) fn load_select_skin(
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

pub(crate) fn load_decide_skin(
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

pub(crate) fn load_result_skin(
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
