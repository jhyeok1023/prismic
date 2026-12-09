//! Discord 클라이언트의 로컬 IPC 끝점. 클라이언트는 `discord-ipc-0`부터 비어 있는 번호를 쓴다.

use std::io;

const PIPE_COUNT: u32 = 10;

#[cfg(unix)]
pub(crate) type Stream = std::os::unix::net::UnixStream;
#[cfg(windows)]
pub(crate) type Stream = std::fs::File;

#[cfg(unix)]
pub(crate) fn connect() -> io::Result<Stream> {
    use std::time::Duration;
    // 응답이 끊기면 워커가 여기서 영영 멈추지 않게 한다.
    const IO_TIMEOUT: Duration = Duration::from_secs(5);
    let mut last_error = io::Error::from(io::ErrorKind::NotFound);
    for path in socket_candidates(|name| std::env::var_os(name)) {
        match Stream::connect(&path) {
            Ok(stream) => {
                stream.set_read_timeout(Some(IO_TIMEOUT))?;
                stream.set_write_timeout(Some(IO_TIMEOUT))?;
                return Ok(stream);
            }
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

/// Flatpak·Snap Discord는 런타임 폴더 아래 자기 폴더에 소켓을 만든다.
#[cfg(unix)]
fn socket_candidates(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    const BASE_VARS: [&str; 4] = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"];
    const SUBDIRS: [&str; 3] = ["", "app/com.discordapp.Discord", "snap.discord"];
    let mut bases: Vec<PathBuf> = Vec::new();
    for base in BASE_VARS
        .iter()
        .filter_map(|name| env(name))
        .map(PathBuf::from)
        .chain([PathBuf::from("/tmp")])
    {
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    let mut candidates = Vec::new();
    for base in &bases {
        for subdir in SUBDIRS {
            for index in 0..PIPE_COUNT {
                candidates.push(base.join(subdir).join(format!("discord-ipc-{index}")));
            }
        }
    }
    candidates
}

/// 동기 named pipe라 읽기 타임아웃을 걸 수 없다. 워커 스레드만 읽으므로 게임은 막히지 않는다.
#[cfg(windows)]
pub(crate) fn connect() -> io::Result<Stream> {
    let mut last_error = io::Error::from(io::ErrorKind::NotFound);
    for index in 0..PIPE_COUNT {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{index}"))
        {
            Ok(file) => return Ok(file),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn candidates_cover_runtime_dir_sandboxes_and_tmp() {
        let candidates =
            socket_candidates(|name| (name == "XDG_RUNTIME_DIR").then(|| "/run/user/1000".into()));
        assert_eq!(
            candidates.first().map(|path| path.as_path()),
            Some(Path::new("/run/user/1000/discord-ipc-0"))
        );
        assert!(
            candidates.contains(&"/run/user/1000/app/com.discordapp.Discord/discord-ipc-3".into())
        );
        assert!(candidates.contains(&"/run/user/1000/snap.discord/discord-ipc-9".into()));
        assert!(candidates.contains(&"/tmp/discord-ipc-0".into()));
        assert_eq!(candidates.len(), 2 * 3 * PIPE_COUNT as usize);
    }

    #[test]
    fn repeated_base_is_tried_once() {
        let candidates = socket_candidates(|name| match name {
            "TMPDIR" => Some("/tmp".into()),
            "TMP" => Some("/var/tmp".into()),
            _ => None,
        });
        assert_eq!(candidates.len(), 2 * 3 * PIPE_COUNT as usize);
    }
}
