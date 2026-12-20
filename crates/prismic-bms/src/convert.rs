use std::path::PathBuf;

use crate::LoadError;
use crate::chart::{
    BgaEvent, BgaImageId, BgmEvent, Chart, ChartMeta, ChartTotal, InvisibleNote, KeysoundId,
    KeysoundSlice, Lane, Note, NoteKind,
};
use crate::id::ObjId;
use crate::parse::{Position, RawChannel, RawChart, RawNoteKind};
use crate::timing::TimingMap;

const LANE_COUNT: usize = 8;
const LANES: [Lane; LANE_COUNT] = [
    Lane::Scratch,
    Lane::Key1,
    Lane::Key2,
    Lane::Key3,
    Lane::Key4,
    Lane::Key5,
    Lane::Key6,
    Lane::Key7,
];
// https://hitkey.bms.ms/cmds.htm#BPM : #BPM을 생략하면 130이다.
pub(crate) const DEFAULT_BPM: f64 = 130.0;

pub(crate) fn convert(raw: &RawChart, random_seed: u64) -> Result<Chart, LoadError> {
    let initial_bpm = raw.bpm.unwrap_or_else(|| {
        log::warn!("#BPM is missing; using default {DEFAULT_BPM}");
        DEFAULT_BPM
    });
    let last_measure = raw
        .objects
        .iter()
        .map(|obj| obj.pos.measure)
        .chain(raw.measure_lengths.keys().copied())
        .max()
        .ok_or(LoadError::NoPlayableNotes)?;
    let timing = TimingMap::build(raw, initial_bpm, last_measure)?;

    let (keysound_index, keysound_paths) = densify(&raw.wav_paths);
    let (bga_index, bga_paths) = densify(&raw.bmp_paths);
    let keysound_of = |id: ObjId| keysound_index[id.index()].map(KeysoundId);

    let mut notes = Vec::new();
    let mut invisible_notes = Vec::new();
    let mut bgm_events = Vec::new();
    let mut bga_events = Vec::new();
    let mut long_ends: [Vec<(Position, ObjId)>; LANE_COUNT] = Default::default();
    let mut visibles: [Vec<(Position, ObjId)>; LANE_COUNT] = Default::default();

    for obj in &raw.objects {
        let id = obj.id();
        match obj.channel {
            RawChannel::BpmHex | RawChannel::BpmRef | RawChannel::Stop => {}
            RawChannel::Bgm => {
                if let Some(keysound) = keysound_of(id) {
                    bgm_events.push(BgmEvent {
                        time_ns: timing.time_ns_of(obj.pos),
                        keysound,
                    });
                }
            }
            RawChannel::Bga(layer) => {
                if let Some(image) = bga_index[id.index()] {
                    bga_events.push(BgaEvent {
                        time_ns: timing.time_ns_of(obj.pos),
                        layer,
                        image: BgaImageId(image),
                    });
                }
            }
            RawChannel::Note { lane, kind } => match kind {
                RawNoteKind::Visible => visibles[lane as usize].push((obj.pos, id)),
                RawNoteKind::Invisible => invisible_notes.push(InvisibleNote {
                    lane,
                    time_ns: timing.time_ns_of(obj.pos),
                    keysound: keysound_of(id),
                }),
                RawNoteKind::Long => long_ends[lane as usize].push((obj.pos, id)),
                // https://hitkey.bms.ms/cmds.htm#LANDMINE : 지뢰 채널의 값은 키음이 아니라 데미지이고,
                // 밟으면 #WAV00을 재생한다.
                RawNoteKind::Mine => notes.push(Note {
                    lane,
                    time_ns: timing.time_ns_of(obj.pos),
                    beat: timing.beat_of(obj.pos),
                    keysound: keysound_of(ObjId::NULL),
                    kind: NoteKind::Mine {
                        damage_raw: id.value(),
                    },
                }),
            },
        }
    }

    for (lane, objs) in LANES.into_iter().zip(visibles) {
        // https://hitkey.bms.ms/cmds.htm#LNOBJ : #LNOBJ ID 노트는 롱노트의 끝이고,
        // 같은 레인에서 그 바로 앞의 보이는 노트가 시작이다.
        let mut pending: Option<(Position, ObjId)> = None;
        for (pos, id) in objs {
            if !raw.lnobj_ids.contains(&id) {
                if let Some((start, start_id)) = pending.replace((pos, id)) {
                    notes.push(normal_note(&timing, lane, start, keysound_of(start_id)));
                }
                continue;
            }
            match pending.take() {
                // https://hitkey.bms.ms/cmds.htm#LNOBJ : 대부분의 구현은 끝 표시를 울리지 않는다.
                // 근거: jbms-parser Section.makeTimeLines의 #LNOBJ 끝(`new LongNote(-2)`)
                // https://github.com/exch-bms2/jbms-parser/blob/9c99046682a70bb8cb60c9fb7b7201beb88c4e3b/src/bms/model/Section.java#L371
                Some((start, start_id)) => notes.push(long_note(
                    &timing,
                    lane,
                    (start, keysound_of(start_id)),
                    (pos, None),
                )),
                None => log::warn!(
                    "{lane:?}: #LNOBJ end note at {pos} has no preceding start note; dropping it"
                ),
            }
        }
        if let Some((start, start_id)) = pending {
            notes.push(normal_note(&timing, lane, start, keysound_of(start_id)));
        }
    }

    for (lane, objs) in LANES.into_iter().zip(long_ends) {
        // https://hitkey.bms.ms/cmds.htm#LNTYPE-1 : 레인별로 위치순 두 개씩 묶으면 시작과 끝이 된다.
        // #LNOBJ 롱노트와 섞어 묶지 않는다. 둘이 겹칠 때의 우선순위는 hitkey도 정하지 않았다.
        let (pairs, unpaired) = objs.as_chunks::<2>();
        for &[(start, start_id), (end, end_id)] in pairs {
            let start_keysound = keysound_of(start_id);
            // https://hitkey.bms.ms/cmds.htm#LNTYPE-1 은 끝 키음을 무시하지만, 끝 ID가 시작과 다르면 떼는 소리로
            // 쓰는 확장(#KEYUP-SOUNDING-AT-ENDPOINT-OF-LNTYPE1)이 있다. 같은 ID를 끝에 다시 울리면
            // 키음이 두 번 들리므로 다를 때만 남긴다. 근거: jbms-parser Section.makeTimeLines
            // https://github.com/exch-bms2/jbms-parser/blob/9c99046682a70bb8cb60c9fb7b7201beb88c4e3b/src/bms/model/Section.java#L461
            let end_keysound = keysound_of(end_id).filter(|&end| Some(end) != start_keysound);
            notes.push(long_note(
                &timing,
                lane,
                (start, start_keysound),
                (end, end_keysound),
            ));
        }
        if let [(start, _)] = unpaired {
            log::warn!("{lane:?}: long note starting at {start} has no end; dropping it");
        }
    }

    if notes.is_empty() {
        return Err(LoadError::NoPlayableNotes);
    }
    notes.sort_by_key(|note| (note.time_ns, note.lane));
    invisible_notes.sort_by_key(|note| (note.time_ns, note.lane));
    bgm_events.sort_by_key(|event| event.time_ns);
    bga_events.sort_by_key(|event| event.time_ns);

    Ok(Chart {
        meta: meta_of(raw, initial_bpm),
        notes,
        invisible_notes,
        bgm_events,
        bga_events,
        bar_lines_ns: timing.bar_lines_ns(),
        timing: timing.public_segments(),
        stops: timing.into_stops(),
        keysounds: (0..keysound_paths.len())
            .map(|file| KeysoundSlice::whole_file(file as u16))
            .collect(),
        keysound_paths,
        bga_paths,
        random_seed,
    })
}

fn long_note(
    timing: &TimingMap,
    lane: Lane,
    (start, keysound): (Position, Option<KeysoundId>),
    (end, end_keysound): (Position, Option<KeysoundId>),
) -> Note {
    Note {
        lane,
        time_ns: timing.time_ns_of(start),
        beat: timing.beat_of(start),
        keysound,
        kind: NoteKind::Long {
            end_time_ns: timing.time_ns_of(end),
            end_beat: timing.beat_of(end),
            end_keysound,
        },
    }
}

fn normal_note(
    timing: &TimingMap,
    lane: Lane,
    pos: Position,
    keysound: Option<KeysoundId>,
) -> Note {
    Note {
        lane,
        time_ns: timing.time_ns_of(pos),
        beat: timing.beat_of(pos),
        keysound,
        kind: NoteKind::Normal,
    }
}

/// 플레이 중에 정의되지 않은 ID를 건너뛰며 찾지 않도록, 정의된 것만 0부터 다시 매긴다.
/// 결과는 ID 순서를 따르므로 실행할 때마다 같다.
fn densify(paths: &[Option<String>]) -> (Vec<Option<u16>>, Vec<PathBuf>) {
    let mut dense_paths = Vec::new();
    let index = paths
        .iter()
        .map(|path| {
            let path = path.as_ref()?;
            dense_paths.push(PathBuf::from(path));
            Some((dense_paths.len() - 1) as u16)
        })
        .collect();
    (index, dense_paths)
}

pub(crate) fn meta_of(raw: &RawChart, initial_bpm: f64) -> ChartMeta {
    ChartMeta {
        title: raw.title.clone(),
        subtitle: raw.subtitle.clone(),
        artist: raw.artist.clone(),
        sub_artist: raw.sub_artist.clone(),
        genre: raw.genre.clone(),
        play_level: raw.play_level,
        difficulty: raw.difficulty,
        rank: raw.rank,
        def_ex_rank: raw.def_ex_rank,
        total: raw.total.map(ChartTotal::Absolute),
        initial_bpm,
        stage_file: file_path(raw.stage_file.as_deref()),
        banner: file_path(raw.banner.as_deref()),
        preview: file_path(raw.preview.as_deref()),
        sha256: [0; 32],
    }
}

/// 값 없는 `#STAGEFILE`·`#BANNER`는 파일이 없는 것으로 본다. 그대로 두면 차트 폴더 자체를 가리킨다.
pub(crate) fn file_path(value: Option<&str>) -> Option<PathBuf> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
