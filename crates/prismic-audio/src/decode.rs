use std::io::{Cursor, ErrorKind};

use symphonia::core::audio::{AudioSpec, Channels};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::default::{get_codecs, get_probe};

pub(crate) struct DecodedAudio {
    pub(crate) sample_rate_hz: u32,
    pub(crate) channels: Channels,
    pub(crate) samples: Vec<f32>,
    pub(crate) skipped_packet_count: usize,
}

pub(crate) fn decode(bytes: Vec<u8>, extension: Option<&str>) -> Result<DecodedAudio, String> {
    let source = MediaSourceStream::new(
        Box::new(Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let mut format = get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| error.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("no audio track")?;
    let track_id = track.id;
    let codec_params = track
        .codec_params
        .as_ref()
        .and_then(CodecParameters::audio)
        .ok_or("audio track has no codec parameters")?;
    let mut decoder = get_codecs()
        .make_audio_decoder(codec_params, &AudioDecoderOptions::default())
        .map_err(|error| error.to_string())?;

    let mut samples = Vec::new();
    let mut spec: Option<AudioSpec> = None;
    let mut skipped_packet_count = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            // 키음 WAV는 data 청크 길이가 실제보다 긴 경우가 많다. 읽은 데까지 쓴다.
            Err(Error::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error.to_string()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buffer = match decoder.decode(&packet) {
            Ok(buffer) => buffer,
            Err(Error::DecodeError(_) | Error::IoError(_)) => {
                skipped_packet_count += 1;
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        match &spec {
            None => spec = Some(buffer.spec().clone()),
            Some(first) if first != buffer.spec() => {
                return Err("sample rate or channel layout changes mid-stream".into());
            }
            Some(_) => {}
        }
        let start = samples.len();
        samples.resize(start + buffer.samples_interleaved(), 0.0);
        buffer.copy_to_slice_interleaved(&mut samples[start..]);
    }

    let spec = spec.ok_or("no audio frames decoded")?;
    Ok(DecodedAudio {
        sample_rate_hz: spec.rate(),
        channels: spec.channels().clone(),
        samples,
        skipped_packet_count,
    })
}
