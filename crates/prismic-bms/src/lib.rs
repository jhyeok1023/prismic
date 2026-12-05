#![forbid(unsafe_code)]

mod chart;
mod control;
mod convert;
mod decode;
mod id;
mod lex;
mod parse;
mod rng;
mod timing;

use std::path::Path;

use sha2::Digest;

pub use chart::{
    BgaEvent, BgaImageId, BgaLayer, BgmEvent, Chart, ChartMeta, InvisibleNote, KeysoundId, Lane,
    Note, NoteKind, StopEvent, TimingSegment,
};

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    NoPlayableNotes,
    /// 2P 노트 채널이 있다(DP 차트). `load_chart_header`만 돌려준다.
    NotSinglePlay,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "failed to read chart file: {error}"),
            Self::NoPlayableNotes => write!(f, "chart has no playable 7K SP notes"),
            Self::NotSinglePlay => write!(f, "chart has 2P notes (DP)"),
        }
    }
}

impl std::error::Error for LoadError {}

/// 차트 파일 바이트를 읽어 7K SP 차트로 만든다. `#RANDOM` 시드는 새로 만들고 `Chart::random_seed`에 남긴다.
///
/// 키음·BGA 경로는 차트에 적힌 그대로 둔다. 차트 폴더 기준 경로가 필요하면 `load_chart_file`을 쓴다.
/// 범위 밖 커맨드·채널과 잘못된 줄은 `log::warn!`으로 남기고 로드는 계속한다.
///
/// # Errors
///
/// 7K SP로 칠 수 있는 노트가 하나도 없으면 `LoadError::NoPlayableNotes`를 돌려준다.
pub fn load_chart(bytes: &[u8]) -> Result<Chart, LoadError> {
    load_chart_with_seed(bytes, rng::fresh_seed())
}

/// `load_chart`와 같지만 `#RANDOM`을 `seed`로 뽑는다.
/// 같은 바이트와 같은 시드면 어느 플랫폼에서든 같은 `Chart`가 나온다(리플레이용).
///
/// # Errors
///
/// `load_chart`와 같다.
pub fn load_chart_with_seed(bytes: &[u8], seed: u64) -> Result<Chart, LoadError> {
    let source = decode::decode_chart_text(bytes);
    let lines = lex::lex(&source);
    let active_lines = control::evaluate(lines, &mut rng::SplitMix64::new(seed));
    let raw = parse::parse(&active_lines);
    let mut chart = convert::convert(&raw, seed)?;
    chart.meta.sha256 = sha256_of(bytes);
    Ok(chart)
}

/// 곡 목록용으로 헤더만 읽는다. 노트 시각과 키음·BGA 정의는 만들지 않아 `load_chart`보다 훨씬 빠르다.
/// `#RANDOM`은 새 시드로 평가한다(`#IF` 안의 제목도 읽기 위해서다). `#BPM`이 없으면 `initial_bpm`은 기본값 130이다.
/// STAGEFILE·BANNER 경로는 `load_chart_file`처럼 차트 폴더 기준으로 합친다.
/// 범위 밖 커맨드·채널 경고는 남기지 않는다.
///
/// # Errors
///
/// 파일을 읽지 못하면 `LoadError::Io`, 1P 노트 채널이 없으면 `LoadError::NoPlayableNotes`,
/// 2P 노트 채널이 있으면 `LoadError::NotSinglePlay`를 돌려준다.
pub fn load_chart_header(path: &Path) -> Result<ChartMeta, LoadError> {
    let bytes = std::fs::read(path).map_err(LoadError::Io)?;
    let mut meta = chart_header(&bytes, rng::fresh_seed())?;
    if let Some(chart_dir) = path.parent() {
        for path in meta
            .stage_file
            .iter_mut()
            .chain(meta.banner.iter_mut())
            .chain(meta.preview.iter_mut())
        {
            *path = chart_dir.join(&*path);
        }
    }
    Ok(meta)
}

/// 7K SP만 받는다. DP를 지원하면 2P 채널이 있는 차트도 돌려준다.
fn chart_header(bytes: &[u8], seed: u64) -> Result<ChartMeta, LoadError> {
    let source = decode::decode_chart_text(bytes);
    let lines = lex::lex(&source);
    let active_lines = control::evaluate(lines, &mut rng::SplitMix64::new(seed));
    let header = parse::parse_header(&active_lines);
    if header.has_2p_notes {
        return Err(LoadError::NotSinglePlay);
    }
    if !header.has_1p_notes {
        return Err(LoadError::NoPlayableNotes);
    }
    let initial_bpm = header.chart.bpm.unwrap_or(convert::DEFAULT_BPM);
    let mut meta = convert::meta_of(&header.chart, initial_bpm);
    meta.sha256 = sha256_of(bytes);
    Ok(meta)
}

fn sha256_of(bytes: &[u8]) -> [u8; 32] {
    sha2::Sha256::digest(bytes).into()
}

/// 파일을 읽어 `load_chart`로 로드하고, 키음·BGA·STAGEFILE·BANNER 경로를 차트 파일이 있는 폴더 기준으로 합친다.
///
/// # Errors
///
/// 파일을 읽지 못하면 `LoadError::Io`, 그 밖에는 `load_chart`와 같다.
pub fn load_chart_file(path: &Path) -> Result<Chart, LoadError> {
    let bytes = std::fs::read(path).map_err(LoadError::Io)?;
    let mut chart = load_chart(&bytes)?;
    let Some(chart_dir) = path.parent() else {
        return Ok(chart);
    };
    for path in chart
        .keysound_paths
        .iter_mut()
        .chain(chart.bga_paths.iter_mut())
        .chain(chart.meta.stage_file.iter_mut())
        .chain(chart.meta.banner.iter_mut())
        .chain(chart.meta.preview.iter_mut())
    {
        *path = chart_dir.join(&*path);
    }
    Ok(chart)
}

#[cfg(test)]
mod tests;
