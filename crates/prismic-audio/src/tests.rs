use std::path::{Path, PathBuf};

use super::*;

const PCM_SUBFORMAT_GUID: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

struct TestDir(PathBuf);

impl TestDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("prismic-audio-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("임시 디렉터리를 만들 수 있어야 한다");
        Self(path)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("임시 파일을 쓸 수 있어야 한다");
        path
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wav_bytes(sample_rate_hz: u32, channel_count: u16, samples: &[i16]) -> Vec<u8> {
    wav_bytes_with_mask(sample_rate_hz, channel_count, None, samples)
}

/// `channel_mask`가 있으면 WAVE_FORMAT_EXTENSIBLE로 쓴다.
fn wav_bytes_with_mask(
    sample_rate_hz: u32,
    channel_count: u16,
    channel_mask: Option<u32>,
    samples: &[i16],
) -> Vec<u8> {
    let block_align = channel_count * 2;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(
        &(if channel_mask.is_some() {
            0xFFFE_u16
        } else {
            1
        })
        .to_le_bytes(),
    );
    fmt.extend_from_slice(&channel_count.to_le_bytes());
    fmt.extend_from_slice(&sample_rate_hz.to_le_bytes());
    fmt.extend_from_slice(&(sample_rate_hz * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&16_u16.to_le_bytes());
    if let Some(mask) = channel_mask {
        fmt.extend_from_slice(&22_u16.to_le_bytes());
        fmt.extend_from_slice(&16_u16.to_le_bytes());
        fmt.extend_from_slice(&mask.to_le_bytes());
        fmt.extend_from_slice(&PCM_SUBFORMAT_GUID);
    }
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    let riff_len = 4 + 8 + fmt.len() + 8 + data.len();
    bytes.extend_from_slice(&u32::try_from(riff_len).unwrap().to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&u32::try_from(fmt.len()).unwrap().to_le_bytes());
    bytes.extend_from_slice(&fmt);
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
    bytes.extend_from_slice(&data);
    bytes
}

// i16 → f32 변환이 정확히 떨어지는 값만 쓴다.
const HALF: i16 = 16384;
const QUARTER: i16 = 8192;

#[test]
fn mono_at_mixer_rate_is_kept_as_is() {
    let dir = TestDir::new("mono");
    let path = dir.write("a.wav", &wav_bytes(48_000, 1, &[HALF, -HALF, QUARTER]));
    let result = load_keysounds(&[path]);
    assert!(result.failures.is_empty());
    let sound = result.bank.get(0);
    assert_eq!(sound.channels, KeysoundChannels::Mono);
    assert_eq!(&*sound.samples, &[0.5, -0.5, 0.25]);
}

#[test]
fn stereo_44100_is_resampled_to_48000() {
    let dir = TestDir::new("resample");
    let frames = 44_100;
    let samples: Vec<i16> = (0..frames * 2)
        .map(|i| if i % 2 == 0 { QUARTER } else { -QUARTER })
        .collect();
    let path = dir.write("a.wav", &wav_bytes(44_100, 2, &samples));
    let result = load_keysounds(&[path]);
    assert!(result.failures.is_empty());
    let sound = result.bank.get(0);
    assert_eq!(sound.channels, KeysoundChannels::Stereo);
    assert!(
        sound.frame_count().abs_diff(48_000) <= 1,
        "{}",
        sound.frame_count()
    );
    let middle = sound.frame_count() / 2 * 2;
    assert!((sound.samples[middle] - 0.25).abs() < 1e-3);
    assert!((sound.samples[middle + 1] + 0.25).abs() < 1e-3);
}

#[test]
fn surround_is_downmixed_to_stereo() {
    let dir = TestDir::new("downmix");
    // FL, FR, FC, LFE
    let mask = 0b1111;
    let path = dir.write(
        "a.wav",
        &wav_bytes_with_mask(48_000, 4, Some(mask), &[HALF, QUARTER, HALF, HALF]),
    );
    let result = load_keysounds(&[path]);
    assert!(result.failures.is_empty());
    let sound = result.bank.get(0);
    assert_eq!(sound.channels, KeysoundChannels::Stereo);
    let center = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((sound.samples[0] - (0.5 + center)).abs() < 1e-6);
    assert!((sound.samples[1] - (0.25 + center)).abs() < 1e-6);
}

#[test]
fn file_name_case_is_ignored() {
    let dir = TestDir::new("case");
    dir.write("A.WAV", &wav_bytes(48_000, 1, &[HALF]));
    let result = load_keysounds(&[dir.path("a.wav")]);
    assert!(result.failures.is_empty());
    assert_eq!(&*result.bank.get(0).samples, &[0.5]);
}

#[test]
fn exact_case_wins_over_other_case() {
    let dir = TestDir::new("exact-case");
    dir.write("A.wav", &wav_bytes(48_000, 1, &[QUARTER]));
    dir.write("a.wav", &wav_bytes(48_000, 1, &[HALF]));
    let result = load_keysounds(&[dir.path("a.wav")]);
    assert_eq!(&*result.bank.get(0).samples, &[0.5]);
}

#[test]
fn alternative_extensions_follow_beatoraja_order() {
    let dir = TestDir::new("alternative");
    // 내용은 WAV지만 symphonia는 확장자가 아니라 내용으로 형식을 판별한다.
    dir.write("a.flac", &wav_bytes(48_000, 1, &[QUARTER]));
    dir.write("a.wav", &wav_bytes(48_000, 1, &[HALF]));
    let result = load_keysounds(&[dir.path("a.mp3")]);
    assert!(result.failures.is_empty());
    assert_eq!(&*result.bank.get(0).samples, &[0.5]);
}

#[test]
fn broken_candidate_falls_back_to_next_extension() {
    let dir = TestDir::new("broken-fallback");
    dir.write("a.wav", b"not audio");
    dir.write("a.ogg", &wav_bytes(48_000, 1, &[HALF]));
    let result = load_keysounds(&[dir.path("a.wav")]);
    assert!(result.failures.is_empty());
    assert_eq!(&*result.bank.get(0).samples, &[0.5]);
}

#[cfg(not(windows))]
#[test]
fn backslash_separator_is_treated_as_directory() {
    let dir = TestDir::new("backslash");
    std::fs::create_dir_all(dir.path("sub")).unwrap();
    dir.write("sub/a.wav", &wav_bytes(48_000, 1, &[HALF]));
    let result = load_keysounds(&[dir.path("sub\\a.wav")]);
    assert!(result.failures.is_empty());
    assert_eq!(&*result.bank.get(0).samples, &[0.5]);
}

#[test]
fn failures_are_silent_and_do_not_shift_indices() {
    let dir = TestDir::new("failures");
    let paths = [
        dir.write("a.wav", &wav_bytes(48_000, 1, &[HALF])),
        dir.path("missing.wav"),
        dir.write("broken.wav", b"RIFF garbage"),
        dir.write("b.wav", &wav_bytes(48_000, 1, &[QUARTER])),
    ];
    let result = load_keysounds(&paths);
    assert_eq!(&*result.bank.get(0).samples, &[0.5]);
    assert!(result.bank.get(1).samples.is_empty());
    assert!(result.bank.get(2).samples.is_empty());
    assert_eq!(&*result.bank.get(3).samples, &[0.25]);

    let failed: Vec<(u16, &Path)> = result
        .failures
        .iter()
        .map(|failure| (failure.index, failure.path.as_path()))
        .collect();
    assert_eq!(
        failed,
        vec![(1, paths[1].as_path()), (2, paths[2].as_path())]
    );
    assert!(matches!(
        result.failures[0].error,
        KeysoundLoadError::NotFound
    ));
    assert!(matches!(
        result.failures[1].error,
        KeysoundLoadError::Decode(_)
    ));
}

#[test]
fn many_keysounds_load_deterministically() {
    let dir = TestDir::new("deterministic");
    let paths: Vec<PathBuf> = (0..64_i16)
        .map(|i| {
            let rate_hz = if i % 3 == 0 { 44_100 } else { 48_000 };
            let samples: Vec<i16> = (0..500).map(|n| n * i).collect();
            dir.write(&format!("{i}.wav"), &wav_bytes(rate_hz, 1, &samples))
        })
        .collect();
    let first = load_keysounds(&paths);
    let second = load_keysounds(&paths);
    assert!(first.failures.is_empty());
    assert_eq!(first.bank, second.bank);
    assert_eq!(first.bank.get(5).samples[1], f32::from(5_i16) / 32768.0);
}

#[test]
fn wav_with_overstated_data_length_keeps_what_was_read() {
    let dir = TestDir::new("truncated");
    let mut bytes = wav_bytes(48_000, 1, &[HALF, QUARTER]);
    let data_len_offset = bytes.len() - 4 - 4;
    bytes[data_len_offset..data_len_offset + 4].copy_from_slice(&1000_u32.to_le_bytes());
    let riff_len = u32::try_from(data_len_offset + 4 - 8 + 1000).unwrap();
    bytes[4..8].copy_from_slice(&riff_len.to_le_bytes());
    let path = dir.write("a.wav", &bytes);
    let result = load_keysounds(&[path]);
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    assert_eq!(&*result.bank.get(0).samples, &[0.5, 0.25]);
}
