#![forbid(unsafe_code)]
// release의 Windows 빌드는 콘솔 창을 띄우지 않는다. 진단은 `Logs/`의 로그 파일이 맡는다.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use prismic_config::{Config, PresentModeSetting};
use prismic_gpu::PresentMode;

mod app;
#[cfg(any(target_os = "linux", windows))]
mod audio_output;
mod bga_assets;
mod menu;
mod pacemaker;
mod play;
mod play_skin_textures;
mod play_values;
mod presence;
mod preview;
mod result;
mod select_skin;
mod skin_budget;
mod skin_property;
mod song_folder;
mod song_load;
mod texture_upload;
mod window;

use window::{WindowMode, WindowSettings};

const USAGE: &str = "usage: prismic [--fullscreen] [<chart path> [play skin .lr2skin path]]";
const FULLSCREEN_FLAG: &str = "--fullscreen";
const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
/// 한 프레임에 노트와 마디선에 쓰는 최대 스프라이트 수. 노트 하나는 최대 3개(LN 몸통·시작·끝)다.
/// 스킨 오브젝트 몫은 `skin_budget::sprite_capacity`가 더한다.
const NOTE_SPRITE_CAPACITY: usize = 4096;

fn main() -> ExitCode {
    let _log_guard = prismic_log::init("prismic");
    prismic_log::log_session_start("prismic");

    let Some(Args {
        chart_path,
        skin_path,
        force_fullscreen,
    }) = parse_args(std::env::args_os().skip(1))
    else {
        log::error!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let (config, skins_dir) = match load_config() {
        Ok(loaded) => loaded,
        Err(error) => {
            log::error!("config: {error}");
            return ExitCode::FAILURE;
        }
    };
    let window_settings = window_settings(&config, force_fullscreen);
    let (mut app, sprite_capacity) = match chart_path {
        None => match app::App::menu(&config, skins_dir) {
            Ok(menu) => menu,
            Err(error) => {
                log::error!("menu: {error}");
                return ExitCode::FAILURE;
            }
        },
        Some(chart_path) => {
            let skin_path = skin_path.or_else(|| {
                config
                    .skin
                    .play
                    .path
                    .as_ref()
                    .map(|path| skins_dir.join(path))
            });
            let app = app::App::single_chart(&config, skins_dir, chart_path, skin_path);
            (app, NOTE_SPRITE_CAPACITY)
        }
    };
    if let Err(error) = window::run(window_settings, sprite_capacity, &mut app) {
        log::error!("window: {error}");
        return ExitCode::FAILURE;
    }
    if app.failed() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[derive(Debug, PartialEq, Eq)]
struct Args {
    /// 없으면 부팅(곡 스캔)과 곡 선택 화면으로 시작한다.
    chart_path: Option<PathBuf>,
    /// 없으면 설정 파일의 플레이 스킨을 쓴다.
    skin_path: Option<PathBuf>,
    /// `true`면 설정 파일과 상관없이 전체화면이다.
    force_fullscreen: bool,
}

fn load_config() -> Result<(Config, PathBuf), Box<dyn std::error::Error>> {
    let config = prismic_config::load(&prismic_config::config_path()?)?;
    Ok((config, prismic_config::skins_dir()?))
}

fn window_settings(config: &Config, force_fullscreen: bool) -> WindowSettings {
    let video = &config.video;
    WindowSettings {
        mode: if force_fullscreen || video.fullscreen {
            WindowMode::Fullscreen
        } else {
            WindowMode::Windowed
        },
        size_px: [video.window_size.width_px, video.window_size.height_px],
        present_mode: match video.present_mode {
            PresentModeSetting::Vsync => PresentMode::Vsync,
            PresentModeSetting::Mailbox => PresentMode::Mailbox,
            PresentModeSetting::Immediate => PresentMode::Immediate,
        },
        min_frame_interval: (video.max_fps > 0).then(|| Duration::from_secs(1) / video.max_fps),
        #[cfg(target_os = "linux")]
        xwayland: video.xwayland,
    }
}

/// 플래그는 위치와 상관없다. 모르는 플래그나 위치 인자 개수가 맞지 않으면 `None`이다.
fn parse_args(args: impl Iterator<Item = OsString>) -> Option<Args> {
    let mut force_fullscreen = false;
    let mut chart_path = None;
    let mut skin_path = None;
    for arg in args {
        if arg == FULLSCREEN_FLAG {
            force_fullscreen = true;
        } else if arg.to_string_lossy().starts_with("--") {
            return None;
        } else if chart_path.is_none() {
            chart_path = Some(PathBuf::from(arg));
        } else if skin_path.is_none() {
            skin_path = Some(PathBuf::from(arg));
        } else {
            return None;
        }
    }
    Some(Args {
        chart_path,
        skin_path,
        force_fullscreen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<Args> {
        parse_args(args.iter().map(OsString::from))
    }

    fn expected(chart: &str, skin: Option<&str>, force_fullscreen: bool) -> Option<Args> {
        Some(Args {
            chart_path: Some(PathBuf::from(chart)),
            skin_path: skin.map(PathBuf::from),
            force_fullscreen,
        })
    }

    #[test]
    fn positional_only_does_not_force_fullscreen() {
        assert_eq!(
            parse(&["a.bms", "s.lr2skin"]),
            expected("a.bms", Some("s.lr2skin"), false)
        );
        assert_eq!(parse(&["a.bms"]), expected("a.bms", None, false));
    }

    #[test]
    fn fullscreen_flag_anywhere() {
        let want = expected("a.bms", Some("s.lr2skin"), true);
        assert_eq!(parse(&["--fullscreen", "a.bms", "s.lr2skin"]), want);
        assert_eq!(parse(&["a.bms", "--fullscreen", "s.lr2skin"]), want);
        assert_eq!(parse(&["a.bms", "s.lr2skin", "--fullscreen"]), want);
    }

    #[test]
    fn no_chart_starts_the_menu() {
        let menu = |force_fullscreen| {
            Some(Args {
                chart_path: None,
                skin_path: None,
                force_fullscreen,
            })
        };
        assert_eq!(parse(&[]), menu(false));
        assert_eq!(parse(&["--fullscreen"]), menu(true));
    }

    #[test]
    fn rejects_bad_arguments() {
        assert_eq!(parse(&["--window", "a.bms"]), None);
        assert_eq!(parse(&["a.bms", "s.lr2skin", "extra"]), None);
    }

    #[test]
    fn fullscreen_flag_overrides_config() {
        let mut config = Config::default();
        assert_eq!(window_settings(&config, false).mode, WindowMode::Windowed);
        assert_eq!(window_settings(&config, true).mode, WindowMode::Fullscreen);
        config.video.fullscreen = true;
        assert_eq!(window_settings(&config, false).mode, WindowMode::Fullscreen);
    }

    #[test]
    fn config_default_quantum_matches_mixer_default() {
        assert_eq!(
            prismic_config::DEFAULT_QUANTUM_FRAMES,
            prismic_audio::DEFAULT_QUANTUM_FRAMES
        );
    }
}
