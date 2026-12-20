use crate::LoadError;
use crate::chart::{StopEvent, TimingSegment};
use crate::parse::{Position, RawChannel, RawChart};

const BEATS_PER_WHOLE_MEASURE: f64 = 4.0;
const SECONDS_PER_MINUTE: f64 = 60.0;
// https://hitkey.bms.ms/cmds.htm#STOPXX : 1은 4/4 박자에서 192분음표 하나 길이다.
const STOP_UNITS_PER_BEAT: f64 = 48.0;
const NANOS_PER_SECOND: f64 = 1e9;
// 정상 차트는 길어야 수십 분이다. 상한이 없으면 극단적인 BPM·STOP·마디 길이로 시각이 i64::MAX로 포화되어
// 판정 폭 같은 값을 더할 때 넘치고, 곡 길이로 크기를 정하는 버퍼가 수백 GB가 된다.
pub(crate) const MAX_CHART_TIME_SEC: f64 = 24.0 * 60.0 * 60.0;

/// 반올림을 이 함수 한 곳에서만, 오브젝트마다 한 번만 한다.
/// 구간 시작 시각을 ns로 반올림한 뒤 누적하면 BPM 변경이 많은 차트에서 오차가 쌓인다.
fn sec_to_ns(time_sec: f64) -> i64 {
    (time_sec * NANOS_PER_SECOND).round() as i64
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    beat: f64,
    time_sec: f64,
    bpm: f64,
}

pub(crate) enum TimingChange {
    Bpm(f64),
    /// 길이는 그 시점 BPM의 4분음표 수다.
    Stop {
        beats: f64,
    },
}

/// beat(4분음표 수) 위치를 시각으로 바꾼다. BMS와 bmson이 함께 쓴다.
pub(crate) struct BeatTiming {
    segments: Vec<Segment>,
    stops: Vec<StopEvent>,
}

impl BeatTiming {
    /// `changes`는 beat순이어야 하고, 같은 beat에서는 BPM 변경이 STOP보다 앞서야 한다.
    /// `last_beat`는 이 타이밍으로 시각을 구할 가장 뒤 beat다.
    /// 그때까지의 시각이 `MAX_CHART_TIME_SEC`를 넘거나 유한하지 않으면 `LoadError::ChartTooLong`이다.
    pub(crate) fn build(
        initial_bpm: f64,
        changes: impl IntoIterator<Item = (f64, TimingChange)>,
        last_beat: f64,
    ) -> Result<Self, LoadError> {
        let mut timing = Self {
            segments: vec![Segment {
                beat: 0.0,
                time_sec: 0.0,
                bpm: initial_bpm,
            }],
            stops: Vec::new(),
        };
        for (beat, change) in changes {
            // 변경을 시각순으로 넣고 있으므로 마지막 구간이 현재 구간이다.
            // segment_before를 쓰면 같은 위치에서 방금 바뀐 BPM을 놓친다.
            let current = *timing.segments.last().expect("초기 구간이 항상 있다");
            let time_sec =
                current.time_sec + (beat - current.beat) * SECONDS_PER_MINUTE / current.bpm;
            let current_bpm = current.bpm;
            match change {
                TimingChange::Bpm(bpm) => timing.segments.push(Segment {
                    beat,
                    time_sec,
                    bpm,
                }),
                TimingChange::Stop { beats } => {
                    let duration_sec = beats * SECONDS_PER_MINUTE / current_bpm;
                    timing.segments.push(Segment {
                        beat,
                        time_sec: time_sec + duration_sec,
                        bpm: current_bpm,
                    });
                    timing.stops.push(StopEvent {
                        time_ns: sec_to_ns(time_sec),
                        duration_ns: sec_to_ns(duration_sec),
                    });
                }
            }
        }
        // BPM은 양수, STOP은 0 이상만 받으므로 시각은 beat를 따라 줄지 않는다. 그래서 모든 구간·STOP을 덮는
        // 마지막 구간과 모든 오브젝트를 덮는 `last_beat` 두 곳만 보면 된다. NaN도 범위 검사에서 걸린다.
        let last_segment_sec = timing
            .segments
            .last()
            .expect("초기 구간이 항상 있다")
            .time_sec;
        let allowed_sec = 0.0..=MAX_CHART_TIME_SEC;
        if allowed_sec.contains(&last_segment_sec)
            && allowed_sec.contains(&timing.time_sec_at(last_beat))
        {
            Ok(timing)
        } else {
            Err(LoadError::ChartTooLong)
        }
    }

    /// STOP과 같은 위치의 오브젝트는 STOP이 시작하는 시각에 놓기 위해
    /// beat가 같은 구간이 아니라 그보다 앞선 구간을 기준으로 계산한다.
    fn segment_before(&self, beat: f64) -> Segment {
        let index = self
            .segments
            .partition_point(|segment| segment.beat < beat)
            .saturating_sub(1);
        self.segments[index]
    }

    fn time_sec_at(&self, beat: f64) -> f64 {
        let segment = self.segment_before(beat);
        segment.time_sec + (beat - segment.beat) * SECONDS_PER_MINUTE / segment.bpm
    }

    pub(crate) fn time_ns_at(&self, beat: f64) -> i64 {
        sec_to_ns(self.time_sec_at(beat))
    }

    pub(crate) fn public_segments(&self) -> Vec<TimingSegment> {
        self.segments
            .iter()
            .map(|segment| TimingSegment {
                time_ns: sec_to_ns(segment.time_sec),
                beat: segment.beat,
                bpm: segment.bpm,
            })
            .collect()
    }

    pub(crate) fn into_stops(self) -> Vec<StopEvent> {
        self.stops
    }
}

pub(crate) struct TimingMap {
    measure_start_beats: Vec<f64>,
    measure_beat_lengths: Vec<f64>,
    beats: BeatTiming,
}

impl TimingMap {
    /// 시각 상한은 `BeatTiming::build`와 같다.
    pub(crate) fn build(
        chart: &RawChart,
        initial_bpm: f64,
        last_measure: u16,
    ) -> Result<Self, LoadError> {
        let measure_count = usize::from(last_measure) + 2;
        let mut measure_beat_lengths = vec![BEATS_PER_WHOLE_MEASURE; measure_count];
        for (&measure, &length) in &chart.measure_lengths {
            if let Some(beats) = measure_beat_lengths.get_mut(usize::from(measure)) {
                *beats = BEATS_PER_WHOLE_MEASURE * length;
            }
        }
        let mut measure_start_beats = Vec::with_capacity(measure_count);
        let mut beat = 0.0;
        for length in &measure_beat_lengths {
            measure_start_beats.push(beat);
            beat += length;
        }
        let beat_of =
            |pos: Position| beat_in_measures(&measure_start_beats, &measure_beat_lengths, pos);

        // objects는 (위치, 채널) 순으로 정렬돼 있고 채널 순서가 BpmHex < BpmRef < Stop이다.
        // https://hitkey.bms.ms/cmds.htm#STOPXX : 같은 위치에 BPM 변경과 STOP이 있으면
        // BPM을 먼저 바꾸고 그 BPM으로 STOP 길이를 정한다.
        let changes = chart.objects.iter().filter_map(|obj| {
            let change = match obj.channel {
                RawChannel::BpmHex => TimingChange::Bpm(f64::from(obj.value)),
                RawChannel::BpmRef => match chart.bpm_defs[obj.id().index()] {
                    Some(bpm) => TimingChange::Bpm(bpm),
                    None => {
                        log::warn!(
                            "{}: #BPM{} is not defined; ignoring this BPM change",
                            obj.pos,
                            obj.id()
                        );
                        return None;
                    }
                },
                // STOP 길이는 마디 길이(#xxx02)의 영향을 받지 않고 그 시점 BPM으로만 정해진다.
                RawChannel::Stop => match chart.stop_defs[obj.id().index()] {
                    Some(units) => TimingChange::Stop {
                        beats: units / STOP_UNITS_PER_BEAT,
                    },
                    None => {
                        log::warn!(
                            "{}: #STOP{} is not defined; ignoring this stop",
                            obj.pos,
                            obj.id()
                        );
                        return None;
                    }
                },
                _ => return None,
            };
            Some((beat_of(obj.pos), change))
        });
        // 마지막 원소는 마지막 마디 다음 마디선이라 어떤 오브젝트보다 뒤다.
        let last_beat = *measure_start_beats.last().expect("마디가 둘 이상 있다");
        let beats = BeatTiming::build(initial_bpm, changes, last_beat)?;

        Ok(Self {
            measure_start_beats,
            measure_beat_lengths,
            beats,
        })
    }

    pub(crate) fn beat_of(&self, pos: Position) -> f64 {
        beat_in_measures(&self.measure_start_beats, &self.measure_beat_lengths, pos)
    }

    pub(crate) fn time_ns_of(&self, pos: Position) -> i64 {
        self.beats.time_ns_at(self.beat_of(pos))
    }

    pub(crate) fn bar_lines_ns(&self) -> Vec<i64> {
        self.measure_start_beats
            .iter()
            .map(|&beat| self.beats.time_ns_at(beat))
            .collect()
    }

    pub(crate) fn public_segments(&self) -> Vec<TimingSegment> {
        self.beats.public_segments()
    }

    pub(crate) fn into_stops(self) -> Vec<StopEvent> {
        self.beats.into_stops()
    }
}

fn beat_in_measures(
    measure_start_beats: &[f64],
    measure_beat_lengths: &[f64],
    pos: Position,
) -> f64 {
    let measure = usize::from(pos.measure);
    let (Some(start), Some(length)) = (
        measure_start_beats.get(measure),
        measure_beat_lengths.get(measure),
    ) else {
        unreachable!("TimingMap은 차트의 마지막 마디까지 만든다");
    };
    start + length * f64::from(pos.numerator) / f64::from(pos.denominator)
}
