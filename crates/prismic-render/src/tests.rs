use prismic_bms::{Lane, Note, NoteKind, TimingSegment};
use prismic_skin::{
    Destination, LaneSprites, PlaySkin, SceneTimes, SkinHeader, SkinImage, SkinResolution, Source,
};

use super::*;

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const EPSILON: f64 = 1e-9;

fn segment(time_sec: f64, beat: f64, bpm: f64) -> TimingSegment {
    TimingSegment {
        time_ns: (time_sec * 1e9).round() as i64,
        beat,
        bpm,
    }
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < EPSILON,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn constant_bpm_scrolls_linearly_and_extrapolates_before_zero() {
    let map = ScrollMap::new(&[segment(0.0, 0.0, 120.0)]);
    assert_close(map.beat_at(0), 0.0);
    assert_close(map.beat_at(NANOS_PER_SECOND), 2.0);
    assert_close(map.beat_at(-NANOS_PER_SECOND / 2), -1.0);
}

#[test]
fn bpm_change_switches_rate_at_segment_start() {
    // 120 BPM으로 4beat(2초) 뒤 240 BPM.
    let map = ScrollMap::new(&[segment(0.0, 0.0, 120.0), segment(2.0, 4.0, 240.0)]);
    assert_close(map.beat_at(2 * NANOS_PER_SECOND), 4.0);
    assert_close(map.beat_at(3 * NANOS_PER_SECOND), 8.0);
}

#[test]
fn beat_holds_during_stop() {
    // 120 BPM, beat 4(2초)에서 1초 STOP. prismic-bms는 STOP이 끝나는 시각에 같은 beat로 구간을 만든다.
    let map = ScrollMap::new(&[segment(0.0, 0.0, 120.0), segment(3.0, 4.0, 120.0)]);
    assert_close(map.beat_at(2 * NANOS_PER_SECOND), 4.0);
    assert_close(
        map.beat_at(2 * NANOS_PER_SECOND + NANOS_PER_SECOND / 2),
        4.0,
    );
    assert_close(map.beat_at(3 * NANOS_PER_SECOND), 4.0);
    assert_close(map.beat_at(4 * NANOS_PER_SECOND), 6.0);
}

#[test]
fn green_number_is_tenths_of_60fps_frames() {
    assert_close(GreenNumber(300).visible_sec(), 0.5);
    // 150 BPM에서 0.5초 = 1.25beat.
    assert_close(visible_beats(GreenNumber(300), 150.0), 1.25);
}

const SKIN_WIDTH_PX: u32 = 640;
const SKIN_HEIGHT_PX: u32 = 480;
const IMAGE_SIZE_PX: u32 = 100;
const NOTE_X_PX: i32 = 10;
const NOTE_WIDTH_PX: i32 = 40;
const NOTE_HEIGHT_PX: i32 = 10;
const JUDGE_Y_PX: f32 = 400.0;

fn source(x: i32) -> Source {
    Source {
        image: 0,
        x,
        y: 0,
        w: 20,
        h: 10,
        div_x: 1,
        div_y: 1,
        cycle_ms: 0,
        timer: 0,
        ops: [0; 3],
    }
}

fn note_area() -> Destination {
    Destination {
        time_ms: 0,
        x: NOTE_X_PX,
        y: JUDGE_Y_PX as i32 - NOTE_HEIGHT_PX,
        w: NOTE_WIDTH_PX,
        h: NOTE_HEIGHT_PX,
        accel: 0,
        a: 255,
        r: 255,
        g: 255,
        b: 255,
        blend: 0,
        filter: 0,
        angle: 0,
        center: 0,
        loop_ms: 0,
        timer: 0,
        ops: [0; 3],
    }
}

/// 스크래치 레인 하나만 정의한 스킨. 노트·지뢰·LN 시작·끝·몸통 SRC의 x가 서로 달라 uv로 구분할 수 있다.
fn skin() -> PlaySkin {
    let scratch = LaneSprites {
        note: Some(source(0)),
        mine: Some(source(20)),
        ln_start: Some(source(40)),
        ln_end: Some(source(60)),
        ln_body_inactive: Some(source(80)),
        note_area: Some(note_area()),
        ..LaneSprites::default()
    };
    PlaySkin {
        header: SkinHeader {
            skin_type: 0,
            title: String::new(),
            maker: String::new(),
            resolution: SkinResolution {
                width_px: SKIN_WIDTH_PX,
                height_px: SKIN_HEIGHT_PX,
            },
            custom_options: Vec::new(),
            custom_files: Vec::new(),
        },
        scene_times: SceneTimes::default(),
        images: vec![Some(SkinImage {
            width: IMAGE_SIZE_PX,
            height: IMAGE_SIZE_PX,
            rgba: vec![0; (IMAGE_SIZE_PX * IMAGE_SIZE_PX * 4) as usize],
        })],
        objects: Vec::new(),
        lanes: std::array::from_fn(|index| {
            if index == 0 {
                scratch.clone()
            } else {
                LaneSprites::default()
            }
        }),
    }
}

fn note(time_sec: f64, beat: f64, kind: NoteKind) -> Note {
    Note {
        lane: Lane::Scratch,
        time_ns: (time_sec * 1e9).round() as i64,
        beat,
        keysound: None,
        kind,
    }
}

fn source_u0(x: i32) -> f32 {
    x as f32 / IMAGE_SIZE_PX as f32
}

/// 화면 전체(400px)가 4beat.
const VISIBLE_BEATS: f64 = 4.0;

#[test]
fn note_bottom_sits_on_judge_line_and_moves_up_with_beats_ahead() {
    let skin = skin();
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(1.0, 2.0, NoteKind::Normal)];
    let mut sprites = SpriteList::with_capacity(8);

    layout.layout(&notes, &[NoteProgress::Pending], 0, 1.0, 0, &mut sprites);
    let [instance] = sprites.instances() else {
        panic!("expected one sprite, got {:?}", sprites.instances());
    };
    // 1beat 앞 = 레인 길이(400px)의 1/4 위.
    let bottom_y_px = JUDGE_Y_PX - 100.0;
    assert_eq!(
        instance.dst_px,
        [
            NOTE_X_PX as f32,
            bottom_y_px - NOTE_HEIGHT_PX as f32,
            NOTE_WIDTH_PX as f32,
            NOTE_HEIGHT_PX as f32
        ]
    );
    assert_eq!(instance.uv[0], source_u0(0));
}

#[test]
fn notes_beyond_lane_top_and_judged_notes_are_skipped() {
    let skin = skin();
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [
        note(0.5, 1.0, NoteKind::Normal),
        note(1.0, 2.0, NoteKind::Mine { damage_raw: 0 }),
        note(10.0, 20.0, NoteKind::Normal),
    ];
    let mut sprites = SpriteList::with_capacity(8);

    let progress = [
        NoteProgress::Done,
        NoteProgress::Pending,
        NoteProgress::Pending,
    ];
    layout.layout(
        &notes,
        &progress,
        NANOS_PER_SECOND / 2,
        1.0,
        0,
        &mut sprites,
    );
    let [mine] = sprites.instances() else {
        panic!("expected only the mine, got {:?}", sprites.instances());
    };
    assert_eq!(mine.uv[0], source_u0(20));
}

#[test]
fn held_long_note_pins_start_to_judge_line_and_stretches_body() {
    let skin = skin();
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(
        0.0,
        0.0,
        NoteKind::Long {
            end_time_ns: 2 * NANOS_PER_SECOND,
            end_beat: 2.0,
            end_keysound: None,
        },
    )];
    let mut sprites = SpriteList::with_capacity(8);

    layout.layout(
        &notes,
        &[NoteProgress::Holding],
        NANOS_PER_SECOND,
        1.0,
        0,
        &mut sprites,
    );
    let [body, start, end] = sprites.instances() else {
        panic!("expected body, start, end; got {:?}", sprites.instances());
    };
    let note_height_px = NOTE_HEIGHT_PX as f32;
    let end_bottom_y_px = JUDGE_Y_PX - 100.0;
    assert_eq!(start.dst_px[1], JUDGE_Y_PX - note_height_px);
    assert_eq!(end.dst_px[1], end_bottom_y_px - note_height_px);
    assert_eq!(body.dst_px[1], end_bottom_y_px);
    assert_eq!(
        body.dst_px[3],
        JUDGE_Y_PX - note_height_px - end_bottom_y_px
    );
    assert_eq!(
        [body.uv[0], start.uv[0], end.uv[0]],
        [source_u0(80), source_u0(40), source_u0(60)]
    );

    sprites.clear();
    layout.layout(
        &notes,
        &[NoteProgress::Done],
        2 * NANOS_PER_SECOND,
        2.0,
        0,
        &mut sprites,
    );
    assert!(sprites.instances().is_empty());
}

#[test]
fn pending_note_keeps_falling_below_judge_line() {
    let skin = skin();
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(0.5, 1.0, NoteKind::Normal)];
    let mut sprites = SpriteList::with_capacity(8);

    layout.layout(
        &notes,
        &[NoteProgress::Pending],
        NANOS_PER_SECOND,
        2.0,
        0,
        &mut sprites,
    );
    let [instance] = sprites.instances() else {
        panic!("expected one sprite, got {:?}", sprites.instances());
    };
    // 1beat 지남 = 판정선 100px 아래.
    assert_eq!(
        instance.dst_px[1],
        JUDGE_Y_PX + 100.0 - NOTE_HEIGHT_PX as f32
    );
}

#[test]
fn animated_source_steps_through_cells() {
    let mut skin = skin();
    let animated = Source {
        w: 40,
        div_x: 2,
        cycle_ms: 100,
        ..source(0)
    };
    skin.lanes[0].note = Some(animated);
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(1.0, 2.0, NoteKind::Normal)];
    let mut sprites = SpriteList::with_capacity(8);

    layout.layout(&notes, &[NoteProgress::Pending], 0, 1.0, 60, &mut sprites);
    assert_eq!(sprites.instances()[0].uv[0], source_u0(20));
}

#[test]
fn sprite_list_merges_same_image_and_counts_overflow() {
    let mut sprites = SpriteList::with_capacity(3);
    for image in [0, 0, 1, 1] {
        sprites.push(image, SpriteInstance::default());
    }
    assert_eq!(
        sprites.batches(),
        [
            DrawBatch {
                image: 0,
                first_instance: 0,
                instance_count: 2
            },
            DrawBatch {
                image: 1,
                first_instance: 2,
                instance_count: 1
            },
        ]
    );
    assert_eq!(sprites.dropped_count(), 1);
    assert_eq!(sprites.capacity(), 3);
}
