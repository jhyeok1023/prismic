use symphonia::core::audio::{Channels, Position};

use crate::KeysoundChannels;

// ITU-R BS.775 스테레오 다운믹스: 센터·서라운드는 −3dB로 양쪽 또는 같은 쪽에 더하고 LFE는 버린다.
// https://www.itu.int/rec/R-REC-BS.775
const SURROUND_GAIN: f32 = std::f32::consts::FRAC_1_SQRT_2;

const CENTER_POSITIONS: Position = Position::FRONT_CENTER
    .union(Position::REAR_CENTER)
    .union(Position::TOP_CENTER)
    .union(Position::TOP_FRONT_CENTER)
    .union(Position::TOP_REAR_CENTER)
    .union(Position::BOTTOM_FRONT_CENTER);

const LEFT_SURROUND_POSITIONS: Position = Position::REAR_LEFT
    .union(Position::FRONT_LEFT_CENTER)
    .union(Position::SIDE_LEFT)
    .union(Position::TOP_FRONT_LEFT)
    .union(Position::TOP_REAR_LEFT)
    .union(Position::TOP_SIDE_LEFT)
    .union(Position::BOTTOM_FRONT_LEFT)
    .union(Position::FRONT_LEFT_WIDE);

const RIGHT_SURROUND_POSITIONS: Position = Position::REAR_RIGHT
    .union(Position::FRONT_RIGHT_CENTER)
    .union(Position::SIDE_RIGHT)
    .union(Position::TOP_FRONT_RIGHT)
    .union(Position::TOP_REAR_RIGHT)
    .union(Position::TOP_SIDE_RIGHT)
    .union(Position::BOTTOM_FRONT_RIGHT)
    .union(Position::FRONT_RIGHT_WIDE);

/// 모노·스테레오는 그대로 두고, 3채널 이상은 스테레오로 다운믹스한다.
pub(crate) fn to_mono_or_stereo(
    layout: &Channels,
    samples: Vec<f32>,
) -> Result<(KeysoundChannels, Vec<f32>), String> {
    match layout.count() {
        0 => Err("audio has no channels".into()),
        1 => Ok((KeysoundChannels::Mono, samples)),
        2 => Ok((KeysoundChannels::Stereo, samples)),
        channel_count => {
            let gains = stereo_gains(layout, channel_count);
            Ok((KeysoundChannels::Stereo, downmix(&samples, &gains)))
        }
    }
}

/// 원본 채널마다 (왼쪽, 오른쪽) 게인. 인터리브 순서는 `Position` 비트 오름차순이다.
fn stereo_gains(layout: &Channels, channel_count: usize) -> Vec<(f32, f32)> {
    let Channels::Positioned(positions) = layout else {
        // 위치 정보가 없으면 어느 채널이 앞인지 알 수 없어서 첫 두 채널을 왼쪽·오른쪽으로 본다.
        let mut gains = vec![(0.0, 0.0); channel_count];
        gains[0] = (1.0, 0.0);
        gains[1] = (0.0, 1.0);
        return gains;
    };
    positions
        .iter()
        .map(|position| {
            if position == Position::FRONT_LEFT {
                (1.0, 0.0)
            } else if position == Position::FRONT_RIGHT {
                (0.0, 1.0)
            } else if CENTER_POSITIONS.contains(position) {
                (SURROUND_GAIN, SURROUND_GAIN)
            } else if LEFT_SURROUND_POSITIONS.contains(position) {
                (SURROUND_GAIN, 0.0)
            } else if RIGHT_SURROUND_POSITIONS.contains(position) {
                (0.0, SURROUND_GAIN)
            } else {
                (0.0, 0.0)
            }
        })
        .collect()
}

fn downmix(samples: &[f32], gains: &[(f32, f32)]) -> Vec<f32> {
    let mut stereo = Vec::with_capacity(samples.len() / gains.len() * 2);
    for frame in samples.chunks_exact(gains.len()) {
        let (mut left, mut right) = (0.0, 0.0);
        for (&sample, &(left_gain, right_gain)) in frame.iter().zip(gains) {
            left += sample * left_gain;
            right += sample * right_gain;
        }
        stereo.push(left);
        stereo.push(right);
    }
    stereo
}
