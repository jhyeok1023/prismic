#![forbid(unsafe_code)]
//! beatoraja Lua 스킨(`.luaskin`)을 읽어 `prismic_skin`의 스킨 타입으로 바꾼다.
//! 스킨 Lua는 로드 때만 실행하고(샌드박스), 플레이 중 Lua 함수는 로드 때 구워 둔다(`bake`).
//! 흐름은 beatoraja `LuaSkinLoader`를 따른다: 헤더만 읽는 실행 한 번, `skin_config`를 넣고 전체를 읽는 실행 한 번.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/LuaSkinLoader.java

mod bake;
mod convert;
mod decide;
mod font;
mod header;
mod model;
mod play;
mod probe;
mod result;
mod sandbox;
mod select;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Table, Value};
use prismic_skin::{
    DECIDE_SKIN_TYPE, MUSIC_SELECT_SKIN_TYPE, PlaySkin, RESULT_SKIN_TYPE, SEVEN_KEY_PLAY_SKIN_TYPE,
    SelectSkin, SkinHeader, SkinImageCache, SkinSettings, SystemOps,
};

use crate::bake::Baker;
use crate::header::Selection;
use crate::model::{HeaderDoc, SkinDoc};
use crate::probe::{OpContext, Probe, ProbeState};
use crate::sandbox::Sandbox;

/// beatoraja Lua 스킨 파일 확장자.
pub const LUA_SKIN_EXTENSION: &str = "luaskin";

#[derive(Debug)]
pub enum LuaSkinError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Lua(String),
    /// 스크립트가 스킨 테이블을 돌려주지 않았거나 `type`이 없다.
    NotASkin(PathBuf),
    WrongSkinType {
        expected: i32,
        found: i32,
    },
}

impl std::fmt::Display for LuaSkinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "failed to read {}: {source}", path.display()),
            Self::Lua(message) => write!(f, "skin lua error: {message}"),
            Self::NotASkin(path) => write!(f, "{} did not return a skin table", path.display()),
            Self::WrongSkinType { expected, found } => {
                write!(f, "skin type is {found}, expected {expected}")
            }
        }
    }
}

impl std::error::Error for LuaSkinError {}

impl From<mlua::Error> for LuaSkinError {
    fn from(error: mlua::Error) -> Self {
        Self::Lua(error.to_string())
    }
}

/// `.luaskin`의 헤더만 읽는다(`skin_config` 없이 실행한다).
///
/// # Errors
///
/// 파일을 읽지 못하면 `Io`, 스크립트가 실패하면 `Lua`, 스킨 테이블이 아니면 `NotASkin`.
pub fn read_skin_header(skin_path: &Path) -> Result<SkinHeader, LuaSkinError> {
    let (doc, skin_dir) = read_header_doc(skin_path)?;
    Ok(header::to_skin_header(&doc, &skin_dir))
}

/// 7K 플레이 스킨을 읽는다. 지원하지 않는 부품과 근사로 구운 Lua 함수는 `log::warn!`으로 남긴다.
///
/// # Errors
///
/// `read_skin_header`와 같고, 7K 플레이 스킨이 아니면 `WrongSkinType`.
pub fn load_play_skin(
    skin_path: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<PlaySkin, LuaSkinError> {
    load_play_skin_with(skin_path, settings, system_ops, None)
}

/// `load_play_skin`과 같고, `image_cache`에 있는 이미지는 디코딩하지 않고 픽셀을 공유한다.
///
/// # Errors
///
/// `load_play_skin`과 같다.
pub fn load_play_skin_with(
    skin_path: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
    image_cache: Option<&SkinImageCache>,
) -> Result<PlaySkin, LuaSkinError> {
    let mut loaded = load(
        skin_path,
        settings,
        SEVEN_KEY_PLAY_SKIN_TYPE,
        system_ops,
        &|op| prismic_skin::ops::is_runtime_op(op),
    )?;
    loaded.image_cache = image_cache.cloned();
    Ok(play::convert(loaded))
}

/// 플레이 스킨이 `system_ops`일 때 쓰는 이미지 소스를 디코딩해 캐시로 돌려준다(부팅 때 미리 읽기용).
/// 읽지 못한 이미지는 넣지 않는다.
///
/// # Errors
///
/// `load_play_skin`과 같다.
pub fn preload_play_skin_images(
    skin_path: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<SkinImageCache, LuaSkinError> {
    let loaded = load(
        skin_path,
        settings,
        SEVEN_KEY_PLAY_SKIN_TYPE,
        system_ops,
        &|op| prismic_skin::ops::is_runtime_op(op),
    )?;
    let converter = convert::Converter::new(loaded, false, &[]);
    let mut cache = SkinImageCache::default();
    for (path, image) in converter.image_paths.iter().zip(&converter.images) {
        if let (Some(path), Some(image)) = (path, image) {
            cache.insert(path.clone(), image.clone());
        }
    }
    Ok(cache)
}

/// 경로가 beatoraja Lua 스킨(`.luaskin`)이면 참.
pub fn is_lua_skin(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(LUA_SKIN_EXTENSION))
}

/// 곡 선택 스킨을 읽는다. 커스텀 옵션이 아닌 op는 그릴 때 평가하도록 남긴다.
///
/// # Errors
///
/// `load_play_skin`과 같고, 곡 선택 스킨이 아니면 `WrongSkinType`.
pub fn load_select_skin(
    skin_path: &Path,
    settings: &SkinSettings,
) -> Result<SelectSkin, LuaSkinError> {
    let loaded = load(
        skin_path,
        settings,
        MUSIC_SELECT_SKIN_TYPE,
        &SystemOps::default(),
        &|_| true,
    )?;
    Ok(select::convert(loaded))
}

/// 결정 화면 스킨을 읽는다. 결과는 곡 바가 빈 `SelectSkin`이다.
///
/// # Errors
///
/// `load_play_skin`과 같고, 결정 화면 스킨이 아니면 `WrongSkinType`.
pub fn load_decide_skin(
    skin_path: &Path,
    settings: &SkinSettings,
) -> Result<SelectSkin, LuaSkinError> {
    let loaded = load(
        skin_path,
        settings,
        DECIDE_SKIN_TYPE,
        &SystemOps::default(),
        &|_| true,
    )?;
    Ok(decide::convert(loaded))
}

/// 결과 화면 스킨을 읽는다. `system_ops`(클리어 여부 등)는 로드 때 정해진 op로 보고, 나머지 op는 그릴 때 평가한다.
///
/// # Errors
///
/// `load_play_skin`과 같고, 결과 화면 스킨이 아니면 `WrongSkinType`.
pub fn load_result_skin(
    skin_path: &Path,
    settings: &SkinSettings,
    system_ops: &SystemOps,
) -> Result<SelectSkin, LuaSkinError> {
    let fixed: Vec<i32> = system_ops
        .enabled
        .iter()
        .chain(system_ops.disabled.iter())
        .copied()
        .collect();
    let loaded = load(
        skin_path,
        settings,
        RESULT_SKIN_TYPE,
        system_ops,
        &move |op| !fixed.contains(&op),
    )?;
    Ok(result::convert(loaded))
}

/// 스킨 파일이 든 폴더의 절대 경로. 소스·폰트 경로 해석(`prismic_skin::resolve_skin_file`)이 절대 경로를 받으므로
/// CLI에서 상대 경로로 준 스킨도 여기서 절대 경로로 바꾼다.
fn skin_dir_of(skin_path: &Path) -> PathBuf {
    let absolute = skin_path
        .canonicalize()
        .or_else(|_| std::path::absolute(skin_path))
        .unwrap_or_else(|_| skin_path.to_path_buf());
    absolute
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn read_header_doc(skin_path: &Path) -> Result<(HeaderDoc, PathBuf), LuaSkinError> {
    let skin_dir = skin_dir_of(skin_path);
    let probe = Rc::new(Probe {
        ops: OpContext {
            fixed: BTreeMap::new(),
            is_runtime: Box::new(|_| false),
        },
        state: RefCell::new(ProbeState::default()),
        observed_timers: RefCell::default(),
        offsets: BTreeMap::new(),
        screen_size: [1280, 720],
    });
    let sandbox = Sandbox::new(&skin_dir)?;
    install_main_state(&sandbox, &probe)?;
    let table = run_skin_file(&sandbox, skin_path)?;
    let doc = HeaderDoc::read(&table);
    if doc.skin_type < 0 {
        return Err(LuaSkinError::NotASkin(skin_path.to_path_buf()));
    }
    Ok((doc, skin_dir))
}

fn run_skin_file(sandbox: &Sandbox, skin_path: &Path) -> Result<Table, LuaSkinError> {
    let file_name = skin_path
        .file_name()
        .map(PathBuf::from)
        .ok_or_else(|| LuaSkinError::NotASkin(skin_path.to_path_buf()))?;
    match sandbox.run_file(&file_name)? {
        Value::Table(table) => Ok(table),
        _ => Err(LuaSkinError::NotASkin(skin_path.to_path_buf())),
    }
}

fn install_main_state(sandbox: &Sandbox, probe: &Rc<Probe>) -> Result<(), LuaSkinError> {
    let lua = &sandbox.lua;
    let main_state = probe::main_state_table(lua, probe, &sandbox.root)?;
    let preload: Table = lua.globals().get::<Table>("package")?.get("preload")?;
    let module = main_state.clone();
    preload.set(
        "main_state",
        lua.create_function(move |_, _: mlua::MultiValue| Ok(module.clone()))?,
    )?;
    lua.globals().set("main_state", main_state)?;
    probe::install_utility_modules(lua, probe)?;
    Ok(())
}

/// 화면별 변환이 받는 것. Lua 상태(`sandbox`)는 변환이 끝날 때까지 살아 있어야 한다(`doc`의 함수가 가리킨다).
pub(crate) struct Loaded {
    pub(crate) skin_path: PathBuf,
    pub(crate) skin_dir: PathBuf,
    pub(crate) header: SkinHeader,
    pub(crate) selection: Selection,
    pub(crate) doc: SkinDoc,
    pub(crate) baker: Baker,
    /// `doc`의 Lua 함수를 부르려면 살아 있어야 한다.
    pub(crate) sandbox: Sandbox,
    /// 미리 디코딩한 이미지. 여기 있는 경로는 다시 디코딩하지 않는다.
    pub(crate) image_cache: Option<SkinImageCache>,
}

fn load(
    skin_path: &Path,
    settings: &SkinSettings,
    expected_type: i32,
    system_ops: &SystemOps,
    is_runtime: &dyn Fn(i32) -> bool,
) -> Result<Loaded, LuaSkinError> {
    let (header_doc, skin_dir) = read_header_doc(skin_path)?;
    if header_doc.skin_type != expected_type {
        return Err(LuaSkinError::WrongSkinType {
            expected: expected_type,
            found: header_doc.skin_type,
        });
    }
    let mut header = header::to_skin_header(&header_doc, &skin_dir);
    if let Some(resolution) = settings.resolution_override {
        header.resolution = resolution;
    }
    let selection = header::select(&header_doc, &header, settings);

    let mut fixed = selection.custom_ops.clone();
    for op in &system_ops.enabled {
        fixed.insert(*op, true);
    }
    for op in &system_ops.disabled {
        fixed.entry(*op).or_insert(false);
    }
    let custom: Vec<i32> = selection.custom_ops.keys().copied().collect();
    let runtime_flags = RuntimeOps::capture(is_runtime);
    let probe = Rc::new(Probe {
        ops: OpContext {
            fixed,
            is_runtime: Box::new(move |op| !custom.contains(&op) && runtime_flags.is_runtime(op)),
        },
        state: RefCell::new(ProbeState::default()),
        observed_timers: RefCell::default(),
        offsets: selection.offset_by_id.clone(),
        screen_size: [header.resolution.width_px, header.resolution.height_px],
    });

    probe.state.borrow_mut().assumed_ops = SCRIPT_ASSUMED_OPS.into_iter().collect();
    // beatoraja처럼 헤더 실행과 전체 실행을 나눈다. 모듈 캐시(`package.loaded`)가 헤더 실행 결과를 들고 있지 않도록 상태를 새로 만든다.
    let sandbox = Sandbox::new(&skin_dir)?;
    install_main_state(&sandbox, &probe)?;
    install_skin_config(&sandbox, &selection)?;
    let table = run_skin_file(&sandbox, skin_path)?;
    let doc = SkinDoc::read(&table);
    if !doc.unhandled_root_keys.is_empty() {
        log::warn!(
            "{}: unsupported skin fields ignored: {:?}",
            skin_path.display(),
            doc.unhandled_root_keys
        );
    }
    let mut baker = Baker::new(probe);
    for timer in &doc.custom_timers {
        baker.register_custom_timer(timer.id, &timer.timer);
    }
    if doc.custom_event_count > 0 {
        log::warn!(
            "{}: {} customEvents ignored (skin events are not run)",
            skin_path.display(),
            doc.custom_event_count
        );
    }
    Ok(Loaded {
        skin_path: skin_path.to_path_buf(),
        skin_dir,
        header,
        selection,
        doc,
        baker,
        sandbox,
        image_cache: None,
    })
}

/// 스크립트 최상위가 플레이 중 op를 읽을 때 참으로 줄 op. beatoraja는 곡을 정한 뒤 결정·결과 스킨을 읽지만
/// prismic은 부팅 때 곡 없이 읽는다(docs/adr/0010-boot-waits-for-screen-skins.md). 난이도 op(150~155) 중 하나가
/// 참이라고 가정하는 스킨(ModernChic `CUSTOM.NUM.diffRGB`)이 nil을 받지 않도록 "난이도 없음"(150)을 참으로 둔다.
const SCRIPT_ASSUMED_OPS: [(i32, bool); 1] = [(150, true)];

/// `is_runtime` 판정을 `'static` 클로저로 옮기기 위해 op 번호 범위를 미리 표로 만든다.
struct RuntimeOps {
    /// 0..`RUNTIME_OP_TABLE_LEN` op의 판정. 범위 밖은 `outside`.
    table: Vec<bool>,
    outside: bool,
}

/// beatoraja op 번호(`SkinProperty.OPTION_*`)는 10000 미만이고, 커스텀 옵션은 900~999다.
const RUNTIME_OP_TABLE_LEN: i32 = 10_000;

impl RuntimeOps {
    fn capture(is_runtime: &dyn Fn(i32) -> bool) -> Self {
        Self {
            table: (0..RUNTIME_OP_TABLE_LEN).map(is_runtime).collect(),
            outside: is_runtime(RUNTIME_OP_TABLE_LEN),
        }
    }

    fn is_runtime(&self, op: i32) -> bool {
        usize::try_from(op)
            .ok()
            .and_then(|index| self.table.get(index).copied())
            .unwrap_or(self.outside)
    }
}

fn install_skin_config(sandbox: &Sandbox, selection: &Selection) -> Result<(), LuaSkinError> {
    let lua = &sandbox.lua;
    let config = lua.create_table()?;

    let option = lua.create_table()?;
    let enabled_options = lua.create_table()?;
    for (name, op) in &selection.option_by_name {
        option.set(name.as_str(), *op)?;
        enabled_options.raw_push(*op)?;
    }
    config.set("option", option)?;
    config.set("enabled_options", enabled_options)?;

    let file_path = lua.create_table()?;
    for (name, path) in &selection.files {
        if let Some(path) = path {
            file_path.set(name.as_str(), path.to_string_lossy().into_owned())?;
        }
    }
    config.set("file_path", file_path)?;

    let offset = lua.create_table()?;
    for (name, value) in &selection.offset_by_name {
        let entry = lua.create_table()?;
        entry.set("x", value.x)?;
        entry.set("y", value.y)?;
        entry.set("w", value.w)?;
        entry.set("h", value.h)?;
        entry.set("r", value.r)?;
        entry.set("a", value.a)?;
        offset.set(name.as_str(), entry)?;
    }
    config.set("offset", offset)?;
    config.set("number", lua.create_table()?)?;

    let root = sandbox.root.path().to_path_buf();
    let file_choices = selection.file_choices.clone();
    config.set(
        "get_path",
        lua.create_function(move |_, relative: String| {
            let absolute = root.join(relative.replace('\\', "/"));
            let key = absolute.to_string_lossy().to_lowercase();
            let choice = file_choices
                .iter()
                .find(|(pattern, _)| *pattern == key)
                .and_then(|(_, choice)| choice.clone());
            let resolved =
                prismic_skin::resolve_skin_file(&absolute, choice.as_deref()).unwrap_or(absolute);
            Ok(resolved.to_string_lossy().into_owned())
        })?,
    )?;
    lua.globals().set("skin_config", config)?;
    Ok(())
}

#[cfg(test)]
mod tests;
