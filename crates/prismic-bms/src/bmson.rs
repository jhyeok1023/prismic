//! bmson 1.0.0 차트. 명세: https://bmson-spec.readthedocs.io/en/master/doc/index.html

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

use crate::LoadError;
use crate::chart::{
    BgaEvent, BgaImageId, BgaLayer, BgmEvent, Chart, ChartMeta, ChartTotal, KeysoundId,
    KeysoundSlice, Lane, Note, NoteKind,
};
use crate::convert::{DEFAULT_BPM, file_path};
use crate::timing::{BeatTiming, TimingChange};

// https://bmson-spec.readthedocs.io/en/master/doc/index.html#bmsoninfo : 생략하면 쓰는 값.
const DEFAULT_RESOLUTION: f64 = 240.0;
const DEFAULT_MODE_HINT: &str = "beat-7k";
const DEFAULT_TOTAL_PERCENT: f64 = 100.0;
// https://bmson-spec.readthedocs.io/en/master/doc/index.html#barline : lines가 null이면 4/4 마디선을 만든다.
const BEATS_PER_DEFAULT_MEASURE: f64 = 4.0;
// 아주 작은 resolution이나 큰 y로 마디선 Vec이 메모리를 다 잡아 부팅 스캔이 죽지 않게 상한을 둔다.
// BMS 마디 번호가 세 자리라 1000마디면 충분하다. https://hitkey.bms.ms/cmds.htm#CHANNEL
const MAX_GENERATED_MEASURES: u64 = 1000;

#[derive(Deserialize)]
struct Bmson {
    #[serde(rename = "version")]
    _version: Option<Value>,
    info: Info,
    lines: Option<Vec<Pulse>>,
    bpm_events: Option<Vec<BpmEvent>>,
    stop_events: Option<Vec<StopEvent>>,
    sound_channels: Option<Vec<SoundChannel>>,
    bga: Option<Bga>,
    #[serde(flatten)]
    unknown: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Info {
    title: Option<String>,
    subtitle: Option<String>,
    artist: Option<String>,
    subartists: Option<Vec<String>>,
    genre: Option<String>,
    mode_hint: Option<String>,
    chart_name: Option<String>,
    level: Option<f64>,
    init_bpm: Option<f64>,
    judge_rank: Option<f64>,
    total: Option<f64>,
    #[serde(rename = "back_image")]
    _back_image: Option<Value>,
    eyecatch_image: Option<String>,
    #[serde(rename = "title_image")]
    _title_image: Option<Value>,
    banner_image: Option<String>,
    preview_music: Option<String>,
    resolution: Option<f64>,
    #[serde(flatten)]
    unknown: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Pulse {
    y: u64,
}

#[derive(Deserialize)]
struct BpmEvent {
    y: u64,
    bpm: f64,
}

#[derive(Deserialize)]
struct StopEvent {
    y: u64,
    duration: i64,
}

#[derive(Deserialize)]
struct SoundChannel {
    name: String,
    notes: Option<Vec<RawNote>>,
}

#[derive(Deserialize)]
struct RawNote {
    x: Option<Value>,
    y: u64,
    #[serde(default)]
    l: u64,
    #[serde(default)]
    c: bool,
    #[serde(flatten)]
    unknown: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Bga {
    bga_header: Option<Vec<BgaHeader>>,
    bga_events: Option<Vec<BgaPulseEvent>>,
    layer_events: Option<Vec<BgaPulseEvent>>,
    #[serde(rename = "poor_events")]
    _poor_events: Option<Value>,
    #[serde(flatten)]
    unknown: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct BgaHeader {
    id: u64,
    name: String,
}

#[derive(Deserialize)]
struct BgaPulseEvent {
    y: u64,
    id: u64,
}

/// pulse 위치를 시각으로 바꾼다.
struct PulseTiming {
    pulses_per_beat: f64,
    beats: BeatTiming,
}

impl PulseTiming {
    fn beat_of(&self, y: u64) -> f64 {
        y as f64 / self.pulses_per_beat
    }

    fn time_ns_of(&self, y: u64) -> i64 {
        self.beats.time_ns_at(self.beat_of(y))
    }
}

/// 건반 레인에 놓일 노트 후보. 같은 레인의 다른 노트와 겹치는지 본 뒤에 노트나 BGM이 된다.
struct LaneNote {
    lane: Lane,
    y: u64,
    length: u64,
    keysound: Option<KeysoundId>,
}

pub(crate) fn convert(bytes: &[u8]) -> Result<Chart, LoadError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let bmson: Bmson = serde_json::from_slice(bytes)
        .map_err(|error| LoadError::InvalidBmson(error.to_string()))?;
    warn_unknown_fields(&bmson);
    check_mode(bmson.info.mode_hint.as_deref())?;

    let timing = pulse_timing(&bmson)?;
    let channels = bmson.sound_channels.as_deref().unwrap_or_default();
    let mut keysound_paths = Vec::new();
    let mut slices = SliceTable::default();
    let mut bgm_events = Vec::new();
    let mut lane_notes = Vec::new();
    let mut ignored_lane_count = 0_usize;

    for channel in channels {
        let Ok(file) = u16::try_from(keysound_paths.len()) else {
            log::warn!(
                "bmson: more than {} sound channels; ignoring the rest",
                usize::from(u16::MAX) + 1
            );
            break;
        };
        keysound_paths.push(PathBuf::from(&channel.name));

        let mut notes: Vec<&RawNote> = channel.notes.iter().flatten().collect();
        notes.sort_by_key(|note| note.y);
        let mut start_ns = 0_i64;
        for (index, note) in notes.iter().enumerate() {
            // https://bmson-spec.readthedocs.io/en/master/doc/index.html#sound-channel : c가 false면 파일 처음부터,
            // true면 앞 노트가 끝난 위치부터 이어 재생한다. 다음 노트(같은 pulse는 건너뜀)가 이어 재생이면 그 노트에서
            // 끊고, 아니면 파일 끝까지 재생한다. BGM 노트도 재생 위치를 진행시킨다.
            // 근거: jbms-parser BMSONDecoder의 starttime·duration 계산
            // https://github.com/exch-bms2/jbms-parser/blob/master/src/bms/model/BMSONDecoder.java
            if !note.c {
                start_ns = 0;
            }
            let next_index = index + notes[index..].partition_point(|other| other.y <= note.y);
            let length_ns = notes
                .get(next_index)
                .filter(|next| next.c)
                .map(|next| timing.time_ns_of(next.y) - timing.time_ns_of(note.y));
            let keysound = slices.id_of(KeysoundSlice {
                file,
                start_ns,
                length_ns,
            });
            start_ns += length_ns.unwrap_or(0);

            match lane_of(note.x.as_ref()) {
                Some(LaneOf::Bgm) => {
                    if let Some(keysound) = keysound {
                        bgm_events.push(BgmEvent {
                            time_ns: timing.time_ns_of(note.y),
                            keysound,
                        });
                    }
                }
                Some(LaneOf::Lane(lane)) => lane_notes.push(LaneNote {
                    lane,
                    y: note.y,
                    length: note.l,
                    keysound,
                }),
                None => ignored_lane_count += 1,
            }
        }
    }
    if ignored_lane_count > 0 {
        log::warn!("bmson: ignoring {ignored_lane_count} notes outside 7K SP lanes");
    }

    let notes = place_lane_notes(lane_notes, &timing, &mut bgm_events);
    if notes.is_empty() {
        return Err(LoadError::NoPlayableNotes);
    }
    bgm_events.sort_by_key(|event| event.time_ns);

    let (bga_paths, bga_events) = bga_of(bmson.bga.as_ref(), &timing);
    let last_pulse = last_pulse(&bmson);
    let bar_lines_ns = bar_lines_ns(bmson.lines.as_deref(), last_pulse, &timing);

    Ok(Chart {
        meta: meta_of(&bmson.info, initial_bpm(&bmson.info)),
        notes,
        invisible_notes: Vec::new(),
        bgm_events,
        bga_events,
        bar_lines_ns,
        timing: timing.beats.public_segments(),
        stops: timing.beats.into_stops(),
        keysound_paths,
        keysounds: slices.slices,
        bga_paths,
        random_seed: 0,
    })
}

fn check_mode(mode_hint: Option<&str>) -> Result<(), LoadError> {
    match mode_hint.unwrap_or(DEFAULT_MODE_HINT) {
        "beat-7k" => Ok(()),
        "beat-5k" => Err(LoadError::NotSevenKey),
        "beat-10k" | "beat-14k" => Err(LoadError::NotSinglePlay),
        other => Err(LoadError::UnsupportedMode(other.to_owned())),
    }
}

fn warn_unknown_fields(bmson: &Bmson) {
    let mut fields: BTreeSet<String> = bmson.unknown.keys().cloned().collect();
    fields.extend(bmson.info.unknown.keys().map(|key| format!("info.{key}")));
    if let Some(bga) = &bmson.bga {
        fields.extend(bga.unknown.keys().map(|key| format!("bga.{key}")));
    }
    fields.extend(
        bmson
            .sound_channels
            .iter()
            .flatten()
            .flat_map(|channel| channel.notes.iter().flatten())
            .flat_map(|note| note.unknown.keys())
            .map(|key| format!("sound_channels.notes.{key}")),
    );
    for field in fields {
        log::warn!("bmson: ignoring unsupported field `{field}`");
    }
}

fn pulse_timing(bmson: &Bmson) -> Result<PulseTiming, LoadError> {
    // https://bmson-spec.readthedocs.io/en/master/doc/index.html#bmsoninfo : 0이나 null이면 기본값, 음수면 절댓값.
    let pulses_per_beat = match bmson.info.resolution {
        Some(resolution) if resolution != 0.0 && resolution.is_finite() => resolution.abs(),
        _ => DEFAULT_RESOLUTION,
    };

    let mut changes: Vec<(u64, u8, TimingChange)> = Vec::new();
    for event in bmson.bpm_events.iter().flatten() {
        if event.bpm > 0.0 && event.bpm.is_finite() {
            changes.push((event.y, 0, TimingChange::Bpm(event.bpm)));
        } else {
            log::warn!(
                "bmson: BPM {} at pulse {} is invalid; ignoring it",
                event.bpm,
                event.y
            );
        }
    }
    for event in bmson.stop_events.iter().flatten() {
        if event.duration >= 0 {
            changes.push((
                event.y,
                1,
                TimingChange::Stop {
                    beats: event.duration as f64 / pulses_per_beat,
                },
            ));
        } else {
            log::warn!(
                "bmson: negative stop duration at pulse {}; ignoring it",
                event.y
            );
        }
    }
    // https://bmson-spec.readthedocs.io/en/master/doc/index.html#stopevent : 같은 pulse에서는 BPM을 먼저 바꾸고
    // 그 BPM으로 STOP 길이를 정한다.
    changes.sort_by_key(|&(y, order, _)| (y, order));
    let beats = BeatTiming::build(
        initial_bpm(&bmson.info),
        changes
            .into_iter()
            .map(|(y, _, change)| (y as f64 / pulses_per_beat, change)),
        last_beat(bmson, pulses_per_beat),
    )?;
    Ok(PulseTiming {
        pulses_per_beat,
        beats,
    })
}

fn initial_bpm(info: &Info) -> f64 {
    match info.init_bpm {
        Some(bpm) if bpm > 0.0 && bpm.is_finite() => bpm,
        _ => {
            log::warn!("bmson: info.init_bpm is missing or invalid; using default {DEFAULT_BPM}");
            DEFAULT_BPM
        }
    }
}

enum LaneOf {
    Bgm,
    Lane(Lane),
}

/// https://bmson-spec.readthedocs.io/en/master/doc/index.html#note : x가 0이나 null이면 BGM이다.
/// beat-7k는 1–7이 건반, 8이 스크래치다.
fn lane_of(x: Option<&Value>) -> Option<LaneOf> {
    let x = match x {
        None | Some(Value::Null) => return Some(LaneOf::Bgm),
        Some(value) => value.as_u64()?,
    };
    let lane = match x {
        0 => return Some(LaneOf::Bgm),
        1 => Lane::Key1,
        2 => Lane::Key2,
        3 => Lane::Key3,
        4 => Lane::Key4,
        5 => Lane::Key5,
        6 => Lane::Key6,
        7 => Lane::Key7,
        8 => Lane::Scratch,
        _ => return None,
    };
    Some(LaneOf::Lane(lane))
}

/// 같은 레인에서 앞 노트와 같은 pulse에 있거나 롱노트 구간 안에 있는 노트는 칠 수 없으므로 BGM으로 돌린다.
/// 근거: jbms-parser BMSONDecoder가 롱노트 안의 노트를 배경음으로 돌리는 처리
/// https://github.com/exch-bms2/jbms-parser/blob/master/src/bms/model/BMSONDecoder.java
fn place_lane_notes(
    mut lane_notes: Vec<LaneNote>,
    timing: &PulseTiming,
    bgm_events: &mut Vec<BgmEvent>,
) -> Vec<Note> {
    lane_notes.sort_by_key(|note| (note.lane, note.y));
    let mut notes = Vec::with_capacity(lane_notes.len());
    let mut demoted_count = 0_usize;
    let mut occupied: Option<(Lane, u64)> = None;
    for lane_note in lane_notes {
        let blocked = occupied
            .is_some_and(|(lane, until_y)| lane == lane_note.lane && lane_note.y <= until_y);
        if blocked {
            demoted_count += 1;
            if let Some(keysound) = lane_note.keysound {
                bgm_events.push(BgmEvent {
                    time_ns: timing.time_ns_of(lane_note.y),
                    keysound,
                });
            }
            continue;
        }
        // `last_pulse`와 같게 포화시킨다. 넘쳐서 돌면 끝이 시작보다 앞서고, 시각 상한 검사도 비껴간다.
        let end_y = lane_note.y.saturating_add(lane_note.length);
        occupied = Some((lane_note.lane, end_y));
        let kind = if lane_note.length > 0 {
            NoteKind::Long {
                end_time_ns: timing.time_ns_of(end_y),
                end_beat: timing.beat_of(end_y),
                end_keysound: None,
            }
        } else {
            NoteKind::Normal
        };
        notes.push(Note {
            lane: lane_note.lane,
            time_ns: timing.time_ns_of(lane_note.y),
            beat: timing.beat_of(lane_note.y),
            keysound: lane_note.keysound,
            kind,
        });
    }
    if demoted_count > 0 {
        log::warn!(
            "bmson: {demoted_count} notes overlap another note in the same lane; playing them as BGM"
        );
    }
    notes.sort_by_key(|note| (note.time_ns, note.lane));
    notes
}

/// 같은 구간을 가리키는 노트는 키음 ID를 함께 쓴다. ID가 u16을 넘으면 그 노트는 무음이 된다.
#[derive(Default)]
struct SliceTable {
    slices: Vec<KeysoundSlice>,
    ids: BTreeMap<(u16, i64, Option<i64>), KeysoundId>,
    overflow_warned: bool,
}

impl SliceTable {
    fn id_of(&mut self, slice: KeysoundSlice) -> Option<KeysoundId> {
        let key = (slice.file, slice.start_ns, slice.length_ns);
        if let Some(&id) = self.ids.get(&key) {
            return Some(id);
        }
        let Ok(index) = u16::try_from(self.slices.len()) else {
            if !self.overflow_warned {
                log::warn!("bmson: more than 65536 keysound slices; later notes are silent");
                self.overflow_warned = true;
            }
            return None;
        };
        let id = KeysoundId(index);
        self.slices.push(slice);
        self.ids.insert(key, id);
        Some(id)
    }
}

/// `poor_events`는 BMS POOR BGA처럼 읽지 않는다(.claude/rules/bga.md).
fn bga_of(bga: Option<&Bga>, timing: &PulseTiming) -> (Vec<PathBuf>, Vec<BgaEvent>) {
    let Some(bga) = bga else {
        return (Vec::new(), Vec::new());
    };
    let mut paths = Vec::new();
    let mut image_of_id = BTreeMap::new();
    for header in bga.bga_header.iter().flatten() {
        let Ok(image) = u16::try_from(paths.len()) else {
            log::warn!("bmson: too many BGA headers; ignoring the rest");
            break;
        };
        if image_of_id.insert(header.id, BgaImageId(image)).is_some() {
            log::warn!(
                "bmson: BGA id {} is defined twice; using the last one",
                header.id
            );
        }
        paths.push(PathBuf::from(&header.name));
    }

    let mut events = Vec::new();
    let layers = [
        (BgaLayer::Base, &bga.bga_events),
        (BgaLayer::Overlay, &bga.layer_events),
    ];
    for (layer, layer_events) in layers {
        for event in layer_events.iter().flatten() {
            match image_of_id.get(&event.id) {
                Some(&image) => events.push(BgaEvent {
                    time_ns: timing.time_ns_of(event.y),
                    layer,
                    image,
                }),
                None => log::warn!(
                    "bmson: BGA id {} at pulse {} is not in bga_header; ignoring it",
                    event.id,
                    event.y
                ),
            }
        }
    }
    events.sort_by_key(|event| (event.time_ns, event.layer));
    (paths, events)
}

fn last_pulse(bmson: &Bmson) -> u64 {
    let note_ends = bmson
        .sound_channels
        .iter()
        .flatten()
        .flat_map(|channel| channel.notes.iter().flatten())
        .map(|note| note.y.saturating_add(note.l));
    let bpm_ys = bmson.bpm_events.iter().flatten().map(|event| event.y);
    let stop_ys = bmson.stop_events.iter().flatten().map(|event| event.y);
    note_ends.chain(bpm_ys).chain(stop_ys).max().unwrap_or(0)
}

/// 시각을 구할 가장 뒤 beat. 마디선과 BGA 이벤트까지 덮는다.
fn last_beat(bmson: &Bmson, pulses_per_beat: f64) -> f64 {
    let line_ys = bmson.lines.iter().flatten().map(|line| line.y);
    let bga_ys = bmson.bga.iter().flat_map(|bga| {
        bga.bga_events
            .iter()
            .chain(&bga.layer_events)
            .flatten()
            .map(|event| event.y)
    });
    let max_pulse = line_ys.chain(bga_ys).fold(last_pulse(bmson), u64::max);
    // 기본 마디선은 마지막 pulse 다음 마디선까지 만들므로(`bar_lines_ns`) 한 마디를 더 본다.
    let default_bar_line_beats = if bmson.lines.is_none() {
        BEATS_PER_DEFAULT_MEASURE
    } else {
        0.0
    };
    max_pulse as f64 / pulses_per_beat + default_bar_line_beats
}

fn bar_lines_ns(lines: Option<&[Pulse]>, last_pulse: u64, timing: &PulseTiming) -> Vec<i64> {
    let mut bar_lines: Vec<i64> = match lines {
        Some(lines) => lines.iter().map(|line| timing.time_ns_of(line.y)).collect(),
        // https://bmson-spec.readthedocs.io/en/master/doc/index.html#barline : null이면 4/4 마디선을 만든다.
        // jbms-parser는 마디선을 만들지 않지만 명세를 따른다(ADR 0035).
        None => {
            let pulses_per_measure = timing.pulses_per_beat * BEATS_PER_DEFAULT_MEASURE;
            let measures = (last_pulse as f64 / pulses_per_measure).floor();
            let measure_count = if measures < MAX_GENERATED_MEASURES as f64 {
                measures as u64 + 1
            } else {
                log::warn!(
                    "bmson: default bar lines exceed {MAX_GENERATED_MEASURES} measures; stopping there"
                );
                MAX_GENERATED_MEASURES
            };
            (0..=measure_count)
                .map(|measure| {
                    timing
                        .beats
                        .time_ns_at(measure as f64 * BEATS_PER_DEFAULT_MEASURE)
                })
                .collect()
        }
    };
    bar_lines.sort_unstable();
    bar_lines.dedup();
    bar_lines
}

fn meta_of(info: &Info, initial_bpm: f64) -> ChartMeta {
    // https://bmson-spec.readthedocs.io/en/master/doc/index.html#bmsoninfo : 음수 total은 절댓값으로 본다.
    let total_percent = info.total.unwrap_or(DEFAULT_TOTAL_PERCENT).abs();
    ChartMeta {
        title: non_empty(info.title.as_deref()),
        subtitle: subtitle_of(info.subtitle.as_deref(), info.chart_name.as_deref()),
        artist: non_empty(info.artist.as_deref()),
        sub_artist: info
            .subartists
            .as_ref()
            .filter(|names| !names.is_empty())
            .map(|names| names.join(" / ")),
        genre: non_empty(info.genre.as_deref()),
        play_level: info
            .level
            .filter(|level| (0.0..=f64::from(u8::MAX)).contains(level))
            .map(|level| level as u8),
        difficulty: None,
        rank: info.judge_rank.map(|rank| rank as i64),
        def_ex_rank: None,
        total: Some(ChartTotal::PercentOfDefault(total_percent)),
        initial_bpm,
        stage_file: file_path(info.eyecatch_image.as_deref()),
        banner: file_path(info.banner_image.as_deref()),
        preview: file_path(info.preview_music.as_deref()),
        sha256: [0; 32],
    }
}

/// bmson 한 곡의 차트들은 제목이 같고 `chart_name`으로만 구별된다.
/// jbms-parser처럼 부제 뒤에 `[chart_name]`을 붙인다.
/// https://github.com/exch-bms2/jbms-parser/blob/master/src/bms/model/BMSONDecoder.java
fn subtitle_of(subtitle: Option<&str>, chart_name: Option<&str>) -> Option<String> {
    let subtitle = non_empty(subtitle);
    let chart_name = non_empty(chart_name);
    match (subtitle, chart_name) {
        (Some(subtitle), Some(chart_name)) => Some(format!("{subtitle} [{chart_name}]")),
        (None, Some(chart_name)) => Some(format!("[{chart_name}]")),
        (subtitle, None) => subtitle,
    }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
