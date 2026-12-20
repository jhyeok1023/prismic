use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::*;

const WAIT_LIMIT: Duration = Duration::from_secs(5);

static NEXT_DIR_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("prismic-fs-test-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 막히면 테스트가 끝나지 않으므로 다른 스레드에서 읽고 시간 제한을 둔다.
fn read_with_timeout(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let _ = sender.send(read_regular_file(&path, max_bytes));
    });
    receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("read_regular_file blocked")
}

fn make_fifo(path: &Path) -> bool {
    match std::process::Command::new("mkfifo").arg(path).status() {
        Ok(status) if status.success() => true,
        result => {
            eprintln!("skipping: mkfifo unavailable ({result:?})");
            false
        }
    }
}

#[test]
fn reads_a_regular_file() {
    let dir = TempDir::new();
    let path = dir.path("a.txt");
    std::fs::write(&path, b"hello").unwrap();
    assert_eq!(read_regular_file(&path, 1024).unwrap(), b"hello");
    assert!(ensure_regular_file(&path).is_ok());
}

#[test]
fn reads_a_file_exactly_at_the_cap() {
    let dir = TempDir::new();
    let path = dir.path("a.bin");
    std::fs::write(&path, [7; 16]).unwrap();
    assert_eq!(read_regular_file(&path, 16).unwrap(), [7; 16]);
}

#[test]
fn rejects_a_file_over_the_cap() {
    let dir = TempDir::new();
    let path = dir.path("sparse.bin");
    std::fs::File::create(&path).unwrap().set_len(1025).unwrap();
    let error = read_regular_file(&path, 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::FileTooLarge);
}

#[test]
fn rejects_dev_zero() {
    let error = read_with_timeout(Path::new("/dev/zero"), 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert_eq!(
        ensure_regular_file(Path::new("/dev/zero"))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn rejects_a_symlink_to_dev_zero() {
    let dir = TempDir::new();
    let path = dir.path("banner.png");
    std::os::unix::fs::symlink("/dev/zero", &path).unwrap();
    let error = read_with_timeout(&path, 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
}

#[test]
fn follows_a_symlink_to_a_regular_file() {
    let dir = TempDir::new();
    let target = dir.path("real.txt");
    std::fs::write(&target, b"x").unwrap();
    let link = dir.path("link.txt");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_eq!(read_regular_file(&link, 1024).unwrap(), b"x");
}

#[test]
fn rejects_a_fifo_without_blocking() {
    let dir = TempDir::new();
    let path = dir.path("fifo.bms");
    if !make_fifo(&path) {
        return;
    }
    let error = read_with_timeout(&path, 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert_eq!(
        ensure_regular_file(&path).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn rejects_a_unix_socket() {
    let dir = TempDir::new();
    let path = dir.path("socket.png");
    let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let error = read_with_timeout(&path, 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
}

#[test]
fn rejects_a_directory() {
    let dir = TempDir::new();
    let error = read_regular_file(&dir.0, 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
}

#[test]
fn reports_a_missing_file_as_not_found() {
    let dir = TempDir::new();
    let error = read_regular_file(&dir.path("missing"), 1024).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}
