#![forbid(unsafe_code)]

use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

/// `path`가 일반 파일인지 확인한다. 심볼릭 링크는 대상을 본다. 파일을 열지 않으므로 FIFO에서도 막히지 않는다.
///
/// # Errors
///
/// 메타데이터를 읽지 못하면 그 에러, 일반 파일이 아니면(FIFO·장치·소켓·디렉터리) `ErrorKind::InvalidInput`.
pub fn ensure_regular_file(path: &Path) -> io::Result<()> {
    check_regular(&std::fs::metadata(path)?)
}

/// 일반 파일 `path`를 통째로 읽는다. `max_bytes`보다 큰 파일은 읽지 않는다.
///
/// # Errors
///
/// 일반 파일이 아니면 `ErrorKind::InvalidInput`, `max_bytes`바이트보다 크면 `ErrorKind::FileTooLarge`,
/// 그 밖에는 열기·읽기 에러.
pub fn read_regular_file(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    // FIFO는 여는 순간 쓰는 쪽을 기다리며 막히므로 열기 전에 확인한다.
    let before_open = std::fs::metadata(path)?;
    check_regular(&before_open)?;
    check_size(before_open.len(), max_bytes)?;
    let file = File::open(path)?;
    // 확인과 열기 사이에 파일이 바뀔 수 있다(TOCTOU). 장치로 바뀐 것은 연 파일을 다시 보아 거른다.
    // FIFO로 바뀌면 열기에서 막히지만, 로컬 파일을 그 틈에 바꾸는 경쟁이 필요해서 받아들인다.
    let opened = file.metadata()?;
    check_regular(&opened)?;
    check_size(opened.len(), max_bytes)?;
    let mut bytes = Vec::with_capacity(usize::try_from(opened.len()).unwrap_or(0));
    // 연 뒤에 파일이 커져도 상한 너머는 읽지 않는다.
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    check_size(bytes.len() as u64, max_bytes)?;
    Ok(bytes)
}

fn check_regular(metadata: &Metadata) -> io::Result<()> {
    if metadata.is_file() {
        Ok(())
    } else {
        Err(io::Error::new(
            ErrorKind::InvalidInput,
            "not a regular file",
        ))
    }
}

fn check_size(len_bytes: u64, max_bytes: u64) -> io::Result<()> {
    if len_bytes <= max_bytes {
        Ok(())
    } else {
        Err(io::Error::new(
            ErrorKind::FileTooLarge,
            format!("file is larger than {max_bytes} bytes"),
        ))
    }
}

#[cfg(test)]
mod tests;
