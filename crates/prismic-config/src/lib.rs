#![forbid(unsafe_code)]

//! 런처가 쓰고 게임이 읽는 설정 파일(`config.toml`).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const CONFIG_FILE_NAME: &str = "config.toml";
/// 스킨 속 `LR2files\Theme` 경로가 가리키는 폴더. 실행 파일 옆에 있다.
pub const SKINS_DIR_NAME: &str = "Skins";

/// 창 모드에서 고를 수 있는 크기(픽셀).
pub const STANDARD_RESOLUTIONS: &[Resolution] = &[
    Resolution::new(1280, 720),
    Resolution::new(1366, 768),
    Resolution::new(1600, 900),
    Resolution::new(1920, 1080),
    Resolution::new(2560, 1440),
    Resolution::new(3840, 2160),
];

/// 고를 수 있는 오디오 한 사이클 길이(48kHz 프레임).
pub const QUANTUM_FRAME_CHOICES: &[u32] = &[64, 128, 256, 512, 1024];

/// `prismic_audio::DEFAULT_QUANTUM_FRAMES`와 같아야 한다. 설정 크레이트가 오디오 크레이트에
/// 의존하지 않게 따로 둔다.
pub const DEFAULT_QUANTUM_FRAMES: u32 = 128;

const DEFAULT_RESOLUTION: Resolution = Resolution::new(1280, 720);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub skin: SkinConfig,
    pub bms: BmsConfig,
    pub video: VideoConfig,
    pub audio: AudioConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinConfig {
    /// 플레이 스킨 `.lr2skin` 경로. 상대 경로면 `skins_dir()` 기준이다.
    pub play_skin: Option<PathBuf>,
    /// 커스텀 옵션 제목 → 라벨 인덱스. `prismic_skin::SkinSettings::option_choices`와 같은 뜻이다.
    pub option_choices: BTreeMap<String, usize>,
    /// 커스텀 파일 제목 → 확장자를 뺀 파일 이름. `prismic_skin::SkinSettings::file_choices`와 같은 뜻이다.
    pub file_choices: BTreeMap<String, String>,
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
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            window_size: DEFAULT_RESOLUTION,
            fullscreen: false,
            present_mode: PresentModeSetting::default(),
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
    /// PipeWire 출력 장치 `node.name`. `None`이면 시스템 기본 장치다.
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
    fn default_matches_previous_hard_coded_settings() {
        let config = Config::default();
        assert_eq!(config.video.window_size, Resolution::new(1280, 720));
        assert!(!config.video.fullscreen);
        assert_eq!(config.video.present_mode, PresentModeSetting::Vsync);
        assert_eq!(config.audio.quantum_frames, 128);
        assert!(STANDARD_RESOLUTIONS.contains(&config.video.window_size));
        assert!(QUANTUM_FRAME_CHOICES.contains(&config.audio.quantum_frames));
    }

    #[test]
    fn round_trips_through_toml() {
        let mut config = Config::default();
        config.skin.play_skin = Some(PathBuf::from("Skin/play.lr2skin"));
        config.skin.option_choices.insert("Lane".into(), 2);
        config
            .skin
            .file_choices
            .insert("Note".into(), "blue".into());
        config.bms.folders = vec![PathBuf::from("/bms/a"), PathBuf::from("/bms/b")];
        config.video.window_size = Resolution::new(1920, 1080);
        config.video.fullscreen = true;
        config.video.present_mode = PresentModeSetting::Mailbox;
        config.audio.quantum_frames = 256;
        config.audio.output_device = Some("alsa_output.usb".into());

        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(parse(&text).unwrap(), config);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let config = parse("[video]\nfullscreen = true\n").unwrap();
        assert!(config.video.fullscreen);
        assert_eq!(config.video.window_size, DEFAULT_RESOLUTION);
        assert_eq!(config.audio, AudioConfig::default());
    }

    #[test]
    fn out_of_range_values_fall_back_to_defaults() {
        let config = parse(
            "[video]\nwindow_size = { width_px = 0, height_px = 720 }\n[audio]\nquantum_frames = 100\n",
        )
        .unwrap();
        assert_eq!(config.video.window_size, DEFAULT_RESOLUTION);
        assert_eq!(config.audio.quantum_frames, DEFAULT_QUANTUM_FRAMES);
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
    fn missing_file_is_default() {
        let path = std::env::temp_dir().join("prismic-config-test-missing/config.toml");
        assert_eq!(load(&path).unwrap(), Config::default());
    }
}
