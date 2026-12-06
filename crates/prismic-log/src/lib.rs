#![forbid(unsafe_code)]

use std::backtrace::Backtrace;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};

use flexi_logger::{
    Cleanup, Criterion, Duplicate, FileSpec, Logger, LoggerHandle, Naming, WriteMode, opt_format,
};

const LOG_DIR_NAME: &str = "Logs";
// symphonia는 OGG 키음 하나를 열 때마다 info를 두 줄 내서, 곡 하나에 수천 줄이 쌓이고 로그 회전이 빨라진다.
const DEFAULT_FILTER: &str = "info,symphonia=warn";
const ROTATE_SIZE_BYTES: u64 = 2 * 1024 * 1024;
const KEPT_LOG_FILES: usize = 5;

/// `init`이 돌려준 값을 `main`이 끝날 때까지 들고 있어야 한다. 버리면 파일 출력이 멈춘다.
pub struct LogGuard {
    _handle: Option<LoggerHandle>,
}

/// 실행 파일 옆 `Logs/<app_name>.log`에 기록하고 패닉 훅을 건다. `main`의 맨 처음에 한 번만 부른다.
///
/// 레벨은 `RUST_LOG`가 있으면 그것을, 없으면 `info`를 쓴다.
/// 로그 파일을 만들 수 없으면 stderr로만 출력하며 에러를 돌려주지 않는다.
pub fn init(app_name: &str) -> LogGuard {
    let handle = start_file_logger(app_name).or_else(start_stderr_logger);
    install_panic_hook();
    LogGuard { _handle: handle }
}

/// 실행 파일 옆 로그 폴더. 실행 파일 경로를 알 수 없으면 현재 폴더 기준이다.
pub fn log_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
        .join(LOG_DIR_NAME)
}

/// 실행마다 한 번, 문제 분석에 필요한 환경 정보를 `info`로 남긴다.
pub fn log_session_start(app_name: &str) {
    log::info!(
        "session: {app_name} {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    if let Some(os_name) = os_description() {
        log::info!("session: os {os_name}");
    }
    if let Ok(cpu_count) = std::thread::available_parallelism() {
        log::info!("session: cpu threads {cpu_count}");
    }
    match std::env::current_exe() {
        Ok(exe) => log::info!("session: exe {}", exe.display()),
        Err(error) => log::warn!("session: exe path unavailable: {error}"),
    }
    log::info!("session: log dir {}", log_dir().display());
}

fn start_file_logger(app_name: &str) -> Option<LoggerHandle> {
    let spec = FileSpec::default()
        .directory(log_dir())
        .basename(app_name)
        .suppress_timestamp();
    let duplicate = if cfg!(debug_assertions) || !cfg!(windows) {
        Duplicate::All
    } else {
        Duplicate::None
    };
    Logger::try_with_env_or_str(DEFAULT_FILTER)
        .or_else(|_| Logger::try_with_str(DEFAULT_FILTER))
        .ok()?
        .log_to_file(spec)
        .format(opt_format)
        .rotate(
            Criterion::Size(ROTATE_SIZE_BYTES),
            Naming::Timestamps,
            Cleanup::KeepLogFiles(KEPT_LOG_FILES),
        )
        .append()
        // 패닉 직후 프로세스가 죽어도 마지막 줄까지 파일에 남도록 버퍼링하지 않는다.
        .write_mode(WriteMode::Direct)
        .duplicate_to_stderr(duplicate)
        .start()
        .ok()
}

fn start_stderr_logger() -> Option<LoggerHandle> {
    Logger::try_with_env_or_str(DEFAULT_FILTER)
        .or_else(|_| Logger::try_with_str(DEFAULT_FILTER))
        .ok()?
        .log_to_stderr()
        .format(opt_format)
        .start()
        .ok()
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        // 로그가 없는 환경에서 원인을 추적하려면 RUST_BACKTRACE 설정과 무관하게 항상 캡처해야 한다.
        let backtrace = Backtrace::force_capture();
        log::error!(
            "panic: thread '{}' at {}: {}\n{backtrace}",
            thread.name().unwrap_or("<unnamed>"),
            location_text(info),
            payload_text(info),
        );
        log::logger().flush();
    }));
}

fn location_text(info: &PanicHookInfo<'_>) -> String {
    match info.location() {
        Some(location) => format!("{}:{}", location.file(), location.line()),
        None => "<unknown>".to_owned(),
    }
}

fn payload_text(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "<non-string payload>".to_owned()
    }
}

#[cfg(target_os = "linux")]
fn os_description() -> Option<String> {
    let release = std::fs::read_to_string("/etc/os-release").ok()?;
    let pretty_name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))?
        .trim_matches('"')
        .to_owned();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    Some(format!("{pretty_name} (kernel {})", kernel.trim()))
}

// Windows 빌드 번호는 FFI 없이 얻을 수 없고 이 크레이트는 unsafe를 금지한다.
#[cfg(not(target_os = "linux"))]
fn os_description() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_filter_silences_symphonia_info_only() {
        let spec = flexi_logger::LogSpecification::parse(DEFAULT_FILTER).unwrap();
        let level_of = |module: &str| {
            spec.module_filters()
                .iter()
                .find(|filter| filter.module_name.as_deref() == Some(module))
                .map(|filter| filter.level_filter)
        };
        assert_eq!(level_of("symphonia"), Some(log::LevelFilter::Warn));
        assert_eq!(level_of("prismic"), None);
    }

    #[test]
    fn log_dir_is_next_to_exe() {
        let dir = log_dir();
        assert_eq!(dir.file_name().and_then(|n| n.to_str()), Some(LOG_DIR_NAME));
        assert!(dir.parent().is_some_and(Path::is_dir));
    }
}
