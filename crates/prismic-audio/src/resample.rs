use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

use crate::MIXER_SAMPLE_RATE_HZ;

// FixedSync::Both에서는 힌트일 뿐이고, 실제 청크 길이는 변환 비율에 맞게 반올림된다.
const CHUNK_SIZE_HINT_FRAMES: usize = 1024;

/// 워커 스레드 하나가 쓰는 리샘플러 캐시. 같은 (레이트, 채널 수) 조합은 FFT 계획을 다시 만들지 않는다.
#[derive(Default)]
pub(crate) struct ResamplerCache {
    entries: Vec<(u32, usize, Fft<f32>)>,
}

impl ResamplerCache {
    pub(crate) fn resample_to_mixer_rate(
        &mut self,
        source_rate_hz: u32,
        channel_count: usize,
        samples: Vec<f32>,
    ) -> Result<Vec<f32>, String> {
        let frame_count = samples.len() / channel_count;
        if source_rate_hz == MIXER_SAMPLE_RATE_HZ || frame_count == 0 {
            return Ok(samples);
        }
        let resampler = self.get_or_create(source_rate_hz, channel_count)?;
        let input = InterleavedSlice::new(&samples, channel_count, frame_count)
            .map_err(|error| error.to_string())?;
        let output = resampler
            .process_all(&input, frame_count, None)
            .map_err(|error| error.to_string())?;
        Ok(output.take_data())
    }

    fn get_or_create(
        &mut self,
        source_rate_hz: u32,
        channel_count: usize,
    ) -> Result<&mut Fft<f32>, String> {
        let position = self.entries.iter().position(|&(rate_hz, channels, _)| {
            rate_hz == source_rate_hz && channels == channel_count
        });
        let index = match position {
            Some(index) => index,
            None => {
                let resampler = Fft::new(
                    source_rate_hz as usize,
                    MIXER_SAMPLE_RATE_HZ as usize,
                    CHUNK_SIZE_HINT_FRAMES,
                    channel_count,
                    FixedSync::Both,
                )
                .map_err(|error| error.to_string())?;
                self.entries
                    .push((source_rate_hz, channel_count, resampler));
                self.entries.len() - 1
            }
        };
        Ok(&mut self.entries[index].2)
    }
}
