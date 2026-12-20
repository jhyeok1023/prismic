#![forbid(unsafe_code)]

mod bmson;
mod chart;
mod control;
mod convert;
mod decode;
mod id;
mod lex;
mod parse;
mod pattern;
mod rng;
mod timing;

use std::path::Path;

use sha2::Digest;

pub use chart::{
    BgaEvent, BgaImageId, BgaLayer, BgmEvent, Chart, ChartMeta, ChartTotal, InvisibleNote,
    KeysoundId, KeysoundSlice, Lane, Note, NoteKind, SpeedChange, StopEvent, TimingSegment,
};
pub use pattern::{LaneOption, apply_lane_option};

/// 플랫폼 난수로 만든 새 시드. `load_chart_with_seed`·`apply_lane_option`에 넘긴다.
pub fn fresh_seed() -> u64 {
    rng::fresh_seed()
}

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    NoPlayableNotes,
    /// 2P 노트 채널이 있다(DP 차트). `load_library_chart`만 돌려준다.
    NotSinglePlay,
    /// 1P 건반 6·7번에 노트가 없다(5K 차트). `load_library_chart`만 돌려준다.
    /// bmson은 `mode_hint`가 `beat-5k`일 때 로드 함수 모두가 돌려준다.
    NotSevenKey,
    /// bmson JSON을 읽지 못했다.
    InvalidBmson(String),
    /// bmson `mode_hint`가 beat 계열이 아니다(`popn-9k` 등).
    UnsupportedMode(String),
    /// 차트 시각이 24시간을 넘거나 유한하지 않다(극단적인 BPM·STOP·마디 길이·pulse).
    ChartTooLong,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "failed to read chart file: {error}"),
            Self::NoPlayableNotes => write!(f, "chart has no playable 7K SP notes"),
            Self::NotSinglePlay => write!(f, "chart has 2P notes (DP)"),
            Self::NotSevenKey => write!(f, "chart has no notes on keys 6 and 7 (5K)"),
            Self::InvalidBmson(error) => write!(f, "invalid bmson: {error}"),
            Self::UnsupportedMode(mode) => write!(f, "unsupported bmson mode_hint `{mode}`"),
            Self::ChartTooLong => write!(f, "chart is longer than 24 hours"),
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
/// 7K SP로 칠 수 있는 노트가 하나도 없으면 `LoadError::NoPlayableNotes`,
/// 차트 시각이 24시간을 넘거나 유한하지 않으면 `LoadError::ChartTooLong`을 돌려준다.
/// 그래서 돌려준 차트의 시각은 모두 0 이상 24시간 이하다.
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

/// bmson 파일 바이트를 읽어 7K SP 차트로 만든다. 경로 처리와 경고는 `load_chart`와 같다.
///
/// # Errors
///
/// JSON을 읽지 못하면 `LoadError::InvalidBmson`, `mode_hint`가 `beat-7k`가 아니면
/// `LoadError::NotSevenKey`·`LoadError::NotSinglePlay`·`LoadError::UnsupportedMode`,
/// 7K SP로 칠 수 있는 노트가 없으면 `LoadError::NoPlayableNotes`, 시각 상한은 `load_chart`와 같아
/// 넘으면 `LoadError::ChartTooLong`을 돌려준다.
pub fn load_bmson(bytes: &[u8]) -> Result<Chart, LoadError> {
    let mut chart = bmson::convert(bytes)?;
    chart.meta.sha256 = sha256_of(bytes);
    Ok(chart)
}

/// 차트 파일 크기 상한. 실제 BMS는 몇 MB, 큰 bmson도 수십 MB 안쪽이다.
/// 차트 폴더의 FIFO나 `/dev/zero` 링크로 로더가 멈추거나 메모리를 다 쓰지 않게 한다.
const CHART_MAX_BYTES: u64 = 64 * 1024 * 1024;

fn read_chart_bytes(path: &Path) -> Result<Vec<u8>, LoadError> {
    prismic_fs::read_regular_file(path, CHART_MAX_BYTES).map_err(LoadError::Io)
}

fn is_bmson_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bmson"))
}

/// 곡 목록용으로 읽은 차트.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryChart {
    /// 경로는 `load_chart_file`처럼 차트 폴더 기준으로 합쳐 있다.
    pub chart: Chart,
    /// 차트에 `#RANDOM`이 있다. `chart`는 그 가운데 `seed`로 뽑은 분기 하나다.
    pub has_random: bool,
}

/// 곡 목록용으로 차트를 `seed`로 전부 읽는다. 제목과 노트가 같은 `#RANDOM` 분기에서 나온다.
///
/// # Errors
///
/// 파일을 읽지 못하면(일반 파일이 아니거나 64 MiB보다 큰 경우 포함) `LoadError::Io`, 1P 노트 채널이 없으면 `LoadError::NoPlayableNotes`,
/// 2P 노트 채널이 있으면 `LoadError::NotSinglePlay`, 1P 건반 6·7번에 노트가 없으면(5K 차트)
/// `LoadError::NotSevenKey`, 시각이 `load_chart`의 상한을 넘으면 `LoadError::ChartTooLong`을 돌려준다.
/// 확장자가 `.bmson`이면 `load_bmson`의 에러를 돌려준다.
pub fn load_library_chart(path: &Path, seed: u64) -> Result<LibraryChart, LoadError> {
    let bytes = read_chart_bytes(path)?;
    let mut library_chart = if is_bmson_path(path) {
        LibraryChart {
            chart: load_bmson(&bytes)?,
            has_random: false,
        }
    } else {
        library_chart(&bytes, seed)?
    };
    join_chart_dir(&mut library_chart.chart, path);
    Ok(library_chart)
}

/// 7K SP만 받는다. DP를 지원하면 2P 채널이 있는 차트도 돌려준다.
fn library_chart(bytes: &[u8], seed: u64) -> Result<LibraryChart, LoadError> {
    let source = decode::decode_chart_text(bytes);
    let lines = lex::lex(&source);
    let has_random = lines.iter().any(|line| {
        matches!(&line.kind, lex::LineKind::Header { name, .. } if name == "RANDOM" || name == "SETRANDOM")
    });
    let active_lines = control::evaluate(lines, &mut rng::SplitMix64::new(seed));
    let header = parse::parse_header(&active_lines);
    if header.has_2p_notes {
        return Err(LoadError::NotSinglePlay);
    }
    if !header.has_1p_notes {
        return Err(LoadError::NoPlayableNotes);
    }
    if !header.has_1p_keys_6_7 {
        return Err(LoadError::NotSevenKey);
    }
    let raw = parse::parse(&active_lines);
    let mut chart = convert::convert(&raw, seed)?;
    chart.meta.sha256 = sha256_of(bytes);
    Ok(LibraryChart { chart, has_random })
}

fn sha256_of(bytes: &[u8]) -> [u8; 32] {
    sha2::Sha256::digest(bytes).into()
}

/// 파일을 읽어 `load_chart`(확장자가 `.bmson`이면 `load_bmson`)로 로드하고, 키음·BGA·STAGEFILE·BANNER 경로를 차트 파일이 있는 폴더 기준으로 합친다.
///
/// # Errors
///
/// 파일을 읽지 못하면(일반 파일이 아니거나 64 MiB보다 큰 경우 포함) `LoadError::Io`, 그 밖에는 `load_chart`·`load_bmson`과 같다.
pub fn load_chart_file(path: &Path) -> Result<Chart, LoadError> {
    let bytes = read_chart_bytes(path)?;
    let mut chart = if is_bmson_path(path) {
        load_bmson(&bytes)?
    } else {
        load_chart(&bytes)?
    };
    join_chart_dir(&mut chart, path);
    Ok(chart)
}

fn join_chart_dir(chart: &mut Chart, chart_path: &Path) {
    let Some(chart_dir) = chart_path.parent() else {
        return;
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
}

#[cfg(test)]
mod tests;
