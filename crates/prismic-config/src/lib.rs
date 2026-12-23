#![forbid(unsafe_code)]

//! 런처가 쓰고 게임이 읽는 설정 파일(`config.toml`).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const CONFIG_FILE_NAME: &str = "config.toml";
/// 스킨 속 `LR2files\Theme` 경로가 가리키는 폴더. 실행 파일 옆에 있다.
pub const SKINS_DIR_NAME: &str = "Skins";
pub const RECORDS_FILE_NAME: &str = "records.db";

/// 창 모드에서 고를 수 있는 크기(픽셀).
pub const STANDARD_RESOLUTIONS: &[Resolution] = &[
    Resolution::new(1280, 720),
    Resolution::new(1366, 768),
    Resolution::new(1600, 900),
    Resolution::new(1920, 1080),
    Resolution::new(2560, 1440),
    Resolution::new(3840, 2160),
];

/// 런처에서 고를 수 있는 프레임 제한(fps). 0은 제한 없음이다. 설정 파일에는 다른 값도 쓸 수 있다.
pub const MAX_FPS_CHOICES: &[u32] = &[0, 60, 120, 144, 240, 360, 480, 1000];

/// 고를 수 있는 오디오 한 사이클 길이(48kHz 프레임).
pub const QUANTUM_FRAME_CHOICES: &[u32] = &[64, 128, 256, 512, 1024];

/// `prismic_audio::DEFAULT_QUANTUM_FRAMES`와 같아야 한다. 설정 크레이트가 오디오 크레이트에
/// 의존하지 않게 따로 둔다.
pub const DEFAULT_QUANTUM_FRAMES: u32 = 128;

pub const DEFAULT_GREEN_NUMBER: u32 = 300;
/// 설정 파일과 런처가 받는 녹색 숫자 범위. 플레이 중 변경은 HS 범위로 따로 제한한다.
pub const GREEN_NUMBER_RANGE: std::ops::RangeInclusive<u32> = 1..=9999;
/// 흰 숫자(레인 전체 = 1000) 범위. SUD+와 LIFT 합도 이 안이어야 레인이 다 가려지지 않는다.
pub const WHITE_NUMBER_RANGE: std::ops::RangeInclusive<u32> = 0..=999;

const DEFAULT_RESOLUTION: Resolution = Resolution::new(1280, 720);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub skin: SkinConfig,
    pub bms: BmsConfig,
    pub video: VideoConfig,
    pub audio: AudioConfig,
    pub play: PlayConfig,
    pub select: SelectConfig,
    pub keys: KeysConfig,
    pub discord: DiscordConfig,
    pub launcher: LauncherConfig,
    pub experimental: ExperimentalConfig,
}

/// 곡 선택 화면.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectConfig {
    /// 곡 바 스크롤 방식. 없으면 스킨이 정한 대로 움직인다. `.pskin` 스킨에만 쓴다.
    pub bar_scroll: Option<BarScrollStyle>,
}

/// `.pskin` `bar-list`의 `scroll` 값과 이름이 같다(docs/skin-format.md 10.3절).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarScrollStyle {
    Classic,
    Spring,
}

impl BarScrollStyle {
    pub const ALL: [Self; 2] = [Self::Classic, Self::Spring];
}

/// 안정되면 지울 시험 기능 스위치(docs/adr/0040-native-skin-format.md).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExperimentalConfig {
    pub skin_pipeline: SkinPipeline,
}

/// 스킨을 읽고 그리는 경로. `Native`에서만 `.pskin`을 읽는다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinPipeline {
    #[default]
    Legacy,
    Native,
}

impl SkinPipeline {
    pub const ALL: [Self; 2] = [Self::Legacy, Self::Native];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordConfig {
    /// 참이면 게임이 Discord 상태에 지금 화면과 곡을 보인다.
    pub rich_presence: bool,
}

impl Default for DiscordConfig {
    fn default() -> Self {
        Self {
            rich_presence: true,
        }
    }
}

/// 런처만 읽는 설정. 게임은 이 값을 쓰지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub language: Language,
}

/// 런처 UI 언어. 설정 파일에는 BCP 47 태그로 쓴다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "ko")]
    Korean,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "zh-Hans")]
    SimplifiedChinese,
}

impl Language {
    pub const ALL: [Self; 4] = [
        Self::Korean,
        Self::English,
        Self::Japanese,
        Self::SimplifiedChinese,
    ];
}

/// 화면마다 `Skins/` 아래 아무 폴더의 스킨 파일 하나를 고른다.
/// 스킨 형식(LR2, 나중에 beatoraja)은 파일 확장자로 구분하므로 이 구조는 형식에 의존하지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, from = "RawSkinConfig")]
pub struct SkinConfig {
    /// 런처에서 마지막으로 모든 화면에 한 번에 적용한 `skins_dir()` 바로 아래 폴더 이름.
    /// 화면별 스킨이 이 폴더 밖에 있을 수 있고, 게임은 이 값을 읽지 않는다.
    pub theme: Option<String>,
    pub play: ScreenSkin,
    pub select: ScreenSkin,
    /// 곡을 고른 뒤 곡을 읽는 동안 보여주는 결정 화면.
    pub decide: ScreenSkin,
    /// 플레이가 끝난 뒤 보여주는 결과 화면.
    pub result: ScreenSkin,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenSkin {
    /// 스킨 파일 경로. 상대 경로면 `skins_dir()` 기준이다.
    pub path: Option<PathBuf>,
    /// 커스텀 옵션 제목 → 라벨 인덱스. `prismic_skin::SkinSettings::option_choices`와 같은 뜻이다.
    pub options: BTreeMap<String, usize>,
    /// 커스텀 파일 제목 → 확장자를 뺀 파일 이름. `prismic_skin::SkinSettings::file_choices`와 같은 뜻이다.
    pub files: BTreeMap<String, String>,
    /// 커스텀 오프셋 제목 → 값. `prismic_skin::SkinSettings::offsets`와 같은 뜻이다.
    pub offsets: BTreeMap<String, OffsetValue>,
    /// 스킨의 `#RESOLUTION`을 덮어쓴다. 없으면 스킨 헤더 값을 쓴다.
    /// `#RESOLUTION`을 안 적었는데 좌표가 HD 이상인 스킨을 위한 값이다.
    pub resolution: Option<SkinResolutionChoice>,
}

/// `#RESOLUTION` 값 0~3과 같은 순서다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinResolutionChoice {
    Sd,
    Hd,
    Fullhd,
    Uhd,
}

/// 스킨 오브젝트 위치에 더하는 값(`#CUSTOMOFFSET`). x·y·w·h는 스킨 px이고 y는 위쪽이 양수, r은 도, a는 0~255 알파다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OffsetValue {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub r: i32,
    pub a: i32,
}

/// 화면별 테이블이 생기기 전 `[skin]`에 바로 두던 플레이 스킨 키도 읽는다. 새 키가 있으면 새 키가 이긴다.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSkinConfig {
    theme: Option<String>,
    play: Option<ScreenSkin>,
    select: ScreenSkin,
    decide: ScreenSkin,
    result: ScreenSkin,
    play_skin: Option<PathBuf>,
    option_choices: BTreeMap<String, usize>,
    file_choices: BTreeMap<String, String>,
}

impl From<RawSkinConfig> for SkinConfig {
    fn from(raw: RawSkinConfig) -> Self {
        let play = raw.play.unwrap_or(ScreenSkin {
            path: raw.play_skin,
            options: raw.option_choices,
            files: raw.file_choices,
            offsets: BTreeMap::new(),
            resolution: None,
        });
        let theme = raw
            .theme
            .or_else(|| play.path.as_deref().and_then(theme_of));
        Self {
            theme,
            play,
            select: raw.select,
            decide: raw.decide,
            result: raw.result,
        }
    }
}

/// 스킨 파일 경로(`skins_dir()` 기준)의 첫 폴더 이름.
pub fn theme_of(skin_path: &Path) -> Option<String> {
    if skin_path.is_absolute() {
        return None;
    }
    let mut components = skin_path.components();
    let first = components.next()?;
    components.next()?;
    Some(first.as_os_str().to_string_lossy().into_owned())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BmsConfig {
    pub folders: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Resolution {
    pub width_px: u32,
    pub height_px: u32,
}

impl Resolution {
    pub const fn new(width_px: u32, height_px: u32) -> Self {
        Self {
            width_px,
            height_px,
        }
    }
}

impl std::fmt::Display for Resolution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} x {}", self.width_px, self.height_px)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    /// 창 모드 크기. 전체화면이면 쓰지 않는다(보더리스라 모니터 해상도를 쓴다).
    pub window_size: Resolution,
    pub fullscreen: bool,
    pub present_mode: PresentModeSetting,
    /// 초당 최대 프레임 수. 0이면 제한하지 않는다. 표시 방식과 상관없이 적용한다.
    pub max_fps: u32,
    /// Linux에서만 쓴다. 켜면 Wayland 대신 x11 비디오 드라이버(XWayland)로 창을 띄운다.
    pub xwayland: bool,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            window_size: DEFAULT_RESOLUTION,
            fullscreen: false,
            present_mode: PresentModeSetting::default(),
            max_fps: 0,
            xwayland: false,
        }
    }
}

/// `prismic_gpu::PresentMode`와 같은 값. 설정 크레이트가 GPU 크레이트에 의존하지 않게 따로 둔다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresentModeSetting {
    #[default]
    Vsync,
    Mailbox,
    Immediate,
}

impl PresentModeSetting {
    pub const ALL: [Self; 3] = [Self::Vsync, Self::Mailbox, Self::Immediate];
}

impl std::fmt::Display for PresentModeSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Vsync => "VSYNC",
            Self::Mailbox => "Mailbox",
            Self::Immediate => "Immediate",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// 출력 한 사이클 길이(48kHz 프레임). `QUANTUM_FRAME_CHOICES` 중 하나다.
    pub quantum_frames: u32,
    /// 출력 장치. Linux는 PipeWire `node.name`이다. `None`이면 시스템 기본 장치다.
    pub output_device: Option<String>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            quantum_frames: DEFAULT_QUANTUM_FRAMES,
            output_device: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayConfig {
    /// 곡 시작 BPM에서 노트가 레인 위쪽 끝에서 판정선까지 내려오는 시간(60fps 기준 0.1프레임 단위).
    /// 게임이 플레이 중에 바꾸면 곡이 끝날 때 이 값만 다시 쓴다.
    pub green_number: u32,
    /// SUD+(위쪽 레인 커버)를 켰는지. 플레이 중 START 두 번으로 바꾸면 곡이 끝날 때 다시 쓴다.
    pub sudden_plus: bool,
    /// SUD+ 길이(흰 숫자, 레인 전체 = 1000). 플레이 중 START+스크래치로 바꾸면 곡이 끝날 때 다시 쓴다.
    pub sudden_white: u32,
    /// LIFT 높이(흰 숫자). 0이면 LIFT를 쓰지 않는다. 플레이 중에는 바꾸지 않는다.
    pub lift_white: u32,
    /// 판정 오프셋(ms). 입력 시각에 더한다. 곡 선택 옵션 패널에서 바꾸면 곡이 끝날 때 다시 쓴다.
    pub judge_offset_ms: i32,
    /// 디스플레이 오프셋(ms). 노트를 그리는 시각에 더한다.
    pub display_offset_ms: i32,
    /// 참이면 노트 키음을 타임라인으로 재생하고 입력을 받지 않는다. 기록을 남기지 않는다.
    pub autoplay: bool,
    /// 거짓이면 BGA를 읽지도 그리지도 않는다. 곡 선택 옵션 패널에서 바꾸면 곡이 끝날 때 다시 쓴다.
    pub bga: bool,
    /// 배치 옵션(`off`, `random`, `r-random`, `s-random`, `mirror`). 곡 선택 옵션 패널에서 바꾸면 곡이 끝날 때 다시 쓴다.
    /// 모르는 이름이면 게임이 경고하고 `off`로 쓴다.
    pub lane_option: String,
    /// 페이스메이커 타깃(`a-`, `a`, `a+`, `aa-`, `aa`, `aa+`, `aaa-`, `aaa`, `aaa+`, `max`, `next`).
    /// 곡 선택 옵션 패널에서 바꾸면 곡이 끝날 때 다시 쓴다. 모르는 이름이면 게임이 경고하고 `next`로 쓴다.
    pub target: String,
}

/// 판정·디스플레이 오프셋 범위(ms).
pub const OFFSET_MS_RANGE: std::ops::RangeInclusive<i32> = -99..=99;

/// 키 이름은 물리 키 위치를 뜻하는 W3C `KeyboardEvent.code` 이름이다(`prismic_input::Key::name`).
/// 이름이 맞는지는 이 크레이트가 아니라 입력 크레이트가 확인한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeysConfig {
    pub scratch: String,
    /// 스크래치를 위·아래로 돌릴 때 번갈아 치도록 두 번째 키를 둔다. 어느 쪽이든 스크래치 입력이다.
    pub scratch2: String,
    pub key1: String,
    pub key2: String,
    pub key3: String,
    pub key4: String,
    pub key5: String,
    pub key6: String,
    pub key7: String,
    /// 곡 선택 옵션 패널을 여는 키. 누르고 있는 동안 열린다.
    pub panel_start: String,
    pub panel_select: String,
}

/// 스크래치 둘, 1~7번 건반, START, SELECT 순서. 앞 8개는 `prismic_input::DEFAULT_KEYBOARD_BINDINGS`와 같아야 한다
/// (입력 크레이트 테스트가 확인한다). 패널 키는 레인 키와 겹치지 않는 키를 고른다.
pub const DEFAULT_KEY_NAMES: [&str; KeysConfig::COUNT] = [
    "ShiftLeft",
    "ControlLeft",
    "KeyS",
    "KeyD",
    "KeyF",
    "Space",
    "KeyJ",
    "KeyK",
    "KeyL",
    "Tab",
    "KeyQ",
];

impl KeysConfig {
    pub const COUNT: usize = 11;
    pub const LANE_COUNT: usize = 9;
    pub const PANEL_START_SLOT: usize = Self::LANE_COUNT;
    pub const PANEL_SELECT_SLOT: usize = Self::LANE_COUNT + 1;

    /// `DEFAULT_KEY_NAMES` 순서로 돌려준다.
    pub fn names(&self) -> [&str; Self::COUNT] {
        [
            &self.scratch,
            &self.scratch2,
            &self.key1,
            &self.key2,
            &self.key3,
            &self.key4,
            &self.key5,
            &self.key6,
            &self.key7,
            &self.panel_start,
            &self.panel_select,
        ]
    }

    /// `DEFAULT_KEY_NAMES` 순서로 고칠 수 있게 돌려준다.
    pub fn names_mut(&mut self) -> [&mut String; Self::COUNT] {
        [
            &mut self.scratch,
            &mut self.scratch2,
            &mut self.key1,
            &mut self.key2,
            &mut self.key3,
            &mut self.key4,
            &mut self.key5,
            &mut self.key6,
            &mut self.key7,
            &mut self.panel_start,
            &mut self.panel_select,
        ]
    }

    pub fn lane_names(&self) -> [&str; Self::LANE_COUNT] {
        let [
            scratch,
            scratch2,
            key1,
            key2,
            key3,
            key4,
            key5,
            key6,
            key7,
            ..,
        ] = self.names();
        [scratch, scratch2, key1, key2, key3, key4, key5, key6, key7]
    }
}

impl Default for KeysConfig {
    fn default() -> Self {
        let mut keys = Self {
            scratch: String::new(),
            scratch2: String::new(),
            key1: String::new(),
            key2: String::new(),
            key3: String::new(),
            key4: String::new(),
            key5: String::new(),
            key6: String::new(),
            key7: String::new(),
            panel_start: String::new(),
            panel_select: String::new(),
        };
        for (name, default) in keys.names_mut().into_iter().zip(DEFAULT_KEY_NAMES) {
            default.clone_into(name);
        }
        keys
    }
}

impl Default for PlayConfig {
    fn default() -> Self {
        Self {
            green_number: DEFAULT_GREEN_NUMBER,
            sudden_plus: false,
            sudden_white: 0,
            lift_white: 0,
            judge_offset_ms: 0,
            display_offset_ms: 0,
            autoplay: false,
            bga: true,
            lane_option: String::from("off"),
            target: String::from("next"),
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
    Parse(toml::de::Error),
    Serialize(toml::ser::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Parse(error) => write!(f, "invalid config: {error}"),
            Self::Serialize(error) => write!(f, "failed to write config: {error}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<io::Error> for ConfigError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// 실행 파일이 있는 폴더.
///
/// # Errors
///
/// 실행 파일 경로를 알 수 없으면 에러를 돌려준다.
pub fn exe_dir() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// 실행 파일 옆 `config.toml`.
///
/// # Errors
///
/// 실행 파일 경로를 알 수 없으면 에러를 돌려준다.
pub fn config_path() -> io::Result<PathBuf> {
    Ok(exe_dir()?.join(CONFIG_FILE_NAME))
}

/// 실행 파일 옆 `Skins` 폴더.
///
/// # Errors
///
/// 실행 파일 경로를 알 수 없으면 에러를 돌려준다.
pub fn skins_dir() -> io::Result<PathBuf> {
    Ok(exe_dir()?.join(SKINS_DIR_NAME))
}

/// 실행 파일 옆 플레이 기록 DB(`records.db`).
///
/// # Errors
///
/// 실행 파일 경로를 알 수 없으면 에러를 돌려준다.
pub fn records_path() -> io::Result<PathBuf> {
    Ok(exe_dir()?.join(RECORDS_FILE_NAME))
}

/// 파일이 없으면 기본값을 돌려준다. 빠진 항목은 기본값으로 채우고, 범위 밖 값은 경고하고 기본값으로 바꾼다.
///
/// # Errors
///
/// 파일을 읽지 못하거나 TOML 문법·타입이 틀리면 에러를 돌려준다.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(error.into()),
    };
    parse(&text)
}

/// `load`와 같은 규칙으로 TOML 문자열을 읽는다.
///
/// # Errors
///
/// TOML 문법·타입이 틀리면 에러를 돌려준다.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let mut config: Config = toml::from_str(text).map_err(ConfigError::Parse)?;
    config.replace_invalid_values();
    Ok(config)
}

/// 같은 폴더의 임시 파일에 쓴 뒤 이름을 바꿔서, 쓰다가 멈춰도 이전 파일이 깨지지 않게 한다.
///
/// # Errors
///
/// 직렬화하거나 파일을 쓰지 못하면 에러를 돌려준다.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let text = toml::to_string_pretty(config).map_err(ConfigError::Serialize)?;
    let mut temp_name = path.file_name().unwrap_or_default().to_os_string();
    temp_name.push(".tmp");
    let temp_path = path.with_file_name(temp_name);
    std::fs::write(&temp_path, text)?;
    std::fs::rename(&temp_path, path)?;
    Ok(())
}

impl Config {
    fn replace_invalid_values(&mut self) {
        let size = self.video.window_size;
        if size.width_px == 0 || size.height_px == 0 {
            log::warn!("window size {size} is invalid; using {DEFAULT_RESOLUTION}");
            self.video.window_size = DEFAULT_RESOLUTION;
        }
        let quantum = self.audio.quantum_frames;
        if !QUANTUM_FRAME_CHOICES.contains(&quantum) {
            log::warn!(
                "quantum {quantum} is not one of {QUANTUM_FRAME_CHOICES:?}; using {DEFAULT_QUANTUM_FRAMES}"
            );
            self.audio.quantum_frames = DEFAULT_QUANTUM_FRAMES;
        }
        let green_number = self.play.green_number;
        if !GREEN_NUMBER_RANGE.contains(&green_number) {
            log::warn!(
                "green number {green_number} is outside {GREEN_NUMBER_RANGE:?}; using {DEFAULT_GREEN_NUMBER}"
            );
            self.play.green_number = DEFAULT_GREEN_NUMBER;
        }
        let lift_white = self.play.lift_white;
        if !WHITE_NUMBER_RANGE.contains(&lift_white) {
            log::warn!("lift {lift_white} is outside {WHITE_NUMBER_RANGE:?}; using 0");
            self.play.lift_white = 0;
        }
        let sudden_white = self.play.sudden_white;
        if !WHITE_NUMBER_RANGE.contains(&(sudden_white + self.play.lift_white)) {
            log::warn!(
                "sudden+ {sudden_white} with lift {} covers the whole lane; using 0",
                self.play.lift_white
            );
            self.play.sudden_white = 0;
        }
        for (name, offset_ms) in [
            ("judge offset", &mut self.play.judge_offset_ms),
            ("display offset", &mut self.play.display_offset_ms),
        ] {
            if !OFFSET_MS_RANGE.contains(offset_ms) {
                log::warn!("{name} {offset_ms} ms is outside {OFFSET_MS_RANGE:?}; using 0");
                *offset_ms = 0;
            }
        }
        for (key, default) in self.keys.names_mut().into_iter().zip(DEFAULT_KEY_NAMES) {
            if key.trim().is_empty() {
                log::warn!("empty key name; using {default}");
                default.clone_into(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_default() {
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn defaults_are_among_the_choices() {
        let config = Config::default();
        assert!(STANDARD_RESOLUTIONS.contains(&config.video.window_size));
        assert!(QUANTUM_FRAME_CHOICES.contains(&config.audio.quantum_frames));
    }

    #[test]
    fn round_trips_through_toml() {
        let mut config = Config::default();
        config.skin.theme = Some("Skin".into());
        config.skin.play.path = Some(PathBuf::from("Skin/play.lr2skin"));
        config.skin.play.options.insert("Lane".into(), 2);
        config.skin.play.files.insert("Note".into(), "blue".into());
        config.skin.select.path = Some(PathBuf::from("Skin/select.lr2skin"));
        config.skin.decide.path = Some(PathBuf::from("Skin/decide.lr2skin"));
        config.skin.decide.options.insert("Skip".into(), 1);
        config.skin.result.path = Some(PathBuf::from("Skin/result.lr2skin"));
        config
            .skin
            .result
            .files
            .insert("Background".into(), "AAA".into());
        config.bms.folders = vec![PathBuf::from("/bms/a"), PathBuf::from("/bms/b")];
        config.video.window_size = Resolution::new(1920, 1080);
        config.video.fullscreen = true;
        config.video.present_mode = PresentModeSetting::Mailbox;
        config.video.max_fps = 240;
        config.video.xwayland = true;
        config.audio.quantum_frames = 256;
        config.audio.output_device = Some("alsa_output.usb".into());
        config.play.green_number = 285;
        config.play.sudden_plus = true;
        config.play.sudden_white = 250;
        config.play.lift_white = 100;
        config.discord.rich_presence = false;
        config.experimental.skin_pipeline = SkinPipeline::Native;

        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(parse(&text).unwrap(), config);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let config = parse("[video]\nfullscreen = true\n").unwrap();
        assert!(config.video.fullscreen);
        assert_eq!(config.video.window_size, DEFAULT_RESOLUTION);
        assert_eq!(config.video.max_fps, 0);
        assert_eq!(config.audio, AudioConfig::default());
        assert_eq!(config.play, PlayConfig::default());
    }

    #[test]
    fn keys_default_to_the_previous_layout_and_empty_names_are_restored() {
        assert_eq!(parse("").unwrap().keys.names(), DEFAULT_KEY_NAMES);
        let config =
            parse("[keys]\nscratch = \"ShiftRight\"\nkey1 = \" \"\npanel_start = \"F1\"\n")
                .unwrap();
        let names = config.keys.names();
        assert_eq!(names[0], "ShiftRight");
        assert_eq!(names[2], DEFAULT_KEY_NAMES[2]);
        assert_eq!(names[KeysConfig::PANEL_START_SLOT], "F1");
        assert_eq!(
            names[KeysConfig::PANEL_SELECT_SLOT],
            DEFAULT_KEY_NAMES[KeysConfig::PANEL_SELECT_SLOT]
        );
    }

    #[test]
    fn language_defaults_to_korean_and_round_trips_as_a_language_tag() {
        assert_eq!(Config::default().launcher.language, Language::Korean);
        for (tag, language) in [
            ("ko", Language::Korean),
            ("en", Language::English),
            ("ja", Language::Japanese),
            ("zh-Hans", Language::SimplifiedChinese),
        ] {
            let config = parse(&format!("[launcher]\nlanguage = \"{tag}\"\n")).unwrap();
            assert_eq!(config.launcher.language, language);
            let text = toml::to_string(&config).unwrap();
            assert!(text.contains(&format!("language = \"{tag}\"")), "{text}");
        }
        assert!(parse("[launcher]\nlanguage = \"fr\"\n").is_err());
    }

    #[test]
    fn discord_rich_presence_is_on_unless_turned_off() {
        assert!(Config::default().discord.rich_presence);
        let config = parse("[discord]\nrich_presence = false\n").unwrap();
        assert!(!config.discord.rich_presence);
    }

    #[test]
    fn skin_pipeline_is_legacy_unless_set_and_round_trips_as_lowercase() {
        assert_eq!(
            Config::default().experimental.skin_pipeline,
            SkinPipeline::Legacy
        );
        assert_eq!(
            parse("").unwrap().experimental,
            ExperimentalConfig::default()
        );
        assert_eq!(
            parse("[experimental]\n")
                .unwrap()
                .experimental
                .skin_pipeline,
            SkinPipeline::Legacy
        );
        for (name, pipeline) in [
            ("legacy", SkinPipeline::Legacy),
            ("native", SkinPipeline::Native),
        ] {
            let config = parse(&format!("[experimental]\nskin_pipeline = \"{name}\"\n")).unwrap();
            assert_eq!(config.experimental.skin_pipeline, pipeline);
            let text = toml::to_string(&config).unwrap();
            assert!(
                text.contains(&format!("skin_pipeline = \"{name}\"")),
                "{text}"
            );
        }
        assert!(parse("[experimental]\nskin_pipeline = \"fast\"\n").is_err());
    }

    #[test]
    fn bar_scroll_is_unset_unless_written() {
        assert_eq!(parse("").unwrap().select.bar_scroll, None);
        for (name, style) in [
            ("classic", BarScrollStyle::Classic),
            ("spring", BarScrollStyle::Spring),
        ] {
            let config = parse(&format!("[select]\nbar_scroll = \"{name}\"\n")).unwrap();
            assert_eq!(config.select.bar_scroll, Some(style));
            let text = toml::to_string(&config).unwrap();
            assert_eq!(parse(&text).unwrap(), config, "{text}");
        }
        assert!(parse("[select]\nbar_scroll = \"bouncy\"\n").is_err());
    }

    #[test]
    fn max_fps_outside_the_launcher_choices_is_kept() {
        let config = parse("[video]\nmax_fps = 165\n").unwrap();
        assert_eq!(config.video.max_fps, 165);
    }

    #[test]
    fn out_of_range_values_fall_back_to_defaults() {
        let config = parse(
            "[video]\nwindow_size = { width_px = 0, height_px = 720 }\n[audio]\nquantum_frames = 100\n[play]\ngreen_number = 0\n",
        )
        .unwrap();
        assert_eq!(config.video.window_size, DEFAULT_RESOLUTION);
        assert_eq!(config.audio.quantum_frames, DEFAULT_QUANTUM_FRAMES);
        assert_eq!(config.play.green_number, DEFAULT_GREEN_NUMBER);
    }

    #[test]
    fn skin_resolution_is_read_per_screen() {
        let config = parse("[skin.play]\nresolution = \"fullhd\"\n").unwrap();
        assert_eq!(
            config.skin.play.resolution,
            Some(SkinResolutionChoice::Fullhd)
        );
        assert_eq!(config.skin.select.resolution, None);
    }

    #[test]
    fn play_options_and_skin_offsets_are_read_and_checked() {
        let config = parse(
            "[play]\njudge_offset_ms = -12\ndisplay_offset_ms = 150\nbga = false\n\
             [skin.play.offsets]\n\"Notes offset\" = { h = 4 }\n",
        )
        .unwrap();
        assert_eq!(config.play.judge_offset_ms, -12);
        assert_eq!(config.play.display_offset_ms, 0);
        assert!(!config.play.bga);
        assert!(!config.play.autoplay);
        assert_eq!(
            config.skin.play.offsets["Notes offset"],
            OffsetValue {
                h: 4,
                ..OffsetValue::default()
            }
        );
    }

    #[test]
    fn covers_that_hide_the_whole_lane_are_dropped() {
        let config = parse("[play]\nsudden_white = 700\nlift_white = 300\n").unwrap();
        assert_eq!((config.play.sudden_white, config.play.lift_white), (0, 300));
        let config = parse("[play]\nsudden_white = 100\nlift_white = 1000\n").unwrap();
        assert_eq!((config.play.sudden_white, config.play.lift_white), (100, 0));
    }

    #[test]
    fn wrong_type_is_an_error() {
        assert!(matches!(
            parse("[audio]\nquantum_frames = \"big\"\n"),
            Err(ConfigError::Parse(_))
        ));
    }

    #[test]
    fn save_then_load_returns_same_config() {
        let dir = std::env::temp_dir().join(format!("prismic-config-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(CONFIG_FILE_NAME);
        let mut config = Config::default();
        config.audio.quantum_frames = 512;
        save(&path, &config).unwrap();
        assert_eq!(load(&path).unwrap(), config);
        assert!(!dir.join("config.toml.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_play_skin_keys_move_to_play_table() {
        let config = parse(
            "[skin]\nplay_skin = \"LITONE5/Play/AC7.lr2skin\"\n\
             [skin.option_choices]\nLane = 1\n[skin.file_choices]\nNote = \"red\"\n",
        )
        .unwrap();
        assert_eq!(config.skin.theme.as_deref(), Some("LITONE5"));
        assert_eq!(
            config.skin.play.path,
            Some(PathBuf::from("LITONE5/Play/AC7.lr2skin"))
        );
        assert_eq!(config.skin.play.options.get("Lane"), Some(&1));
        assert_eq!(
            config.skin.play.files.get("Note").map(String::as_str),
            Some("red")
        );
        assert_eq!(config.skin.select, ScreenSkin::default());

        let text = toml::to_string_pretty(&config).unwrap();
        assert!(!text.contains("play_skin"));
        assert_eq!(parse(&text).unwrap(), config);
    }

    #[test]
    fn new_play_table_wins_over_legacy_keys() {
        let config =
            parse("[skin]\nplay_skin = \"old.lr2skin\"\n[skin.play]\npath = \"T/new.lr2skin\"\n")
                .unwrap();
        assert_eq!(config.skin.play.path, Some(PathBuf::from("T/new.lr2skin")));
    }

    #[test]
    fn theme_is_first_folder_of_relative_path() {
        assert_eq!(
            theme_of(Path::new("A/Play/x.lr2skin")).as_deref(),
            Some("A")
        );
        assert_eq!(theme_of(Path::new("x.lr2skin")), None);
        assert_eq!(theme_of(Path::new("/abs/x.lr2skin")), None);
    }

    #[test]
    fn missing_file_is_default() {
        let path = std::env::temp_dir().join("prismic-config-test-missing/config.toml");
        assert_eq!(load(&path).unwrap(), Config::default());
    }
}
