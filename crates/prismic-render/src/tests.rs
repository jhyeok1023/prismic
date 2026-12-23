use prismic_bms::{BgaEvent, BgaImageId, BgaLayer, Lane, Note, NoteKind, TimingSegment};
use prismic_skin::{
    BgaArea, ComboNumber, Destination, Element, GrooveGauge, LaneSprites, NowJudge, NumberAlign,
    NumberElement, NumberPadding, PlaySkin, SceneTimes, SkinHeader, SkinImage, SkinObject,
    SkinResolution, Source,
};

use super::*;

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const NO_OBJECTS: PlayObjects<'static> = PlayObjects {
    notes: &[],
    progress: &[],
    bga: None,
    values: &NoValues,
};

/// 값이 하나도 없는 플레이 화면.
struct NoValues;

impl PlaySource for NoValues {
    fn number(&self, _id: i32) -> Option<i32> {
        None
    }

    fn text(&self, _id: i32) -> &str {
        ""
    }

    fn rate(&self, _id: i32) -> f32 {
        0.0
    }
}

/// 글자를 그리지 않는 시스템 폰트.
struct NoFont;

impl SystemFont for NoFont {
    fn advance_px(&mut self, _ch: char, _px_size: u16) -> f32 {
        0.0
    }

    fn draw_char(
        &mut self,
        _ch: char,
        _top_left_px: [f32; 2],
        _px_size: u16,
        _x_scale: f32,
        _color: [f32; 4],
        _out: &mut SpriteList,
    ) {
    }
}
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

const NO_COVER: LaneCover = LaneCover {
    sudden_plus: false,
    sudden_white: 0,
    lift_white: 0,
};

#[test]
fn green_number_is_tenths_of_60fps_frames() {
    assert_close(GreenNumber(300).visible_sec(), 0.5);
    // 150 BPM에서 0.5초 = 1.25beat.
    assert_close(lane_beats(GreenNumber(300), 150.0, NO_COVER), 1.25);
}

#[test]
fn hi_speed_follows_iidx_green_number_product() {
    // 174800 ÷ (BPM 150 × 녹색 300) = HS 3.8844...
    assert_close(
        GreenNumber(300).hi_speed(150.0, NO_COVER),
        174_800.0 / 45_000.0,
    );
}

#[test]
fn black_key_raises_hi_speed_and_white_key_lowers_it() {
    let start = GreenNumber(300);
    let faster = step_hi_speed(start, 150.0, NO_COVER, true);
    let slower = step_hi_speed(start, 150.0, NO_COVER, false);
    // HS 3.8844 + 0.25 = 4.1344 → 녹색 281.8, − 0.25 = 3.6344 → 녹색 320.6.
    assert_eq!(faster, GreenNumber(282));
    assert_eq!(slower, GreenNumber(321));
}

#[test]
fn hi_speed_is_clamped_to_its_range() {
    // HS 10.00(150BPM에서 녹색 116.5)를 넘지 않는다.
    let mut green = GreenNumber(300);
    for _ in 0..100 {
        green = step_hi_speed(green, 150.0, NO_COVER, true);
    }
    assert_eq!(green, GreenNumber(117));
    assert_eq!(step_hi_speed(green, 150.0, NO_COVER, true), green);
    // HS 0.50(녹색 2330.7)보다 느려지지 않는다.
    for _ in 0..100 {
        green = step_hi_speed(green, 150.0, NO_COVER, false);
    }
    assert_eq!(green, GreenNumber(2331));
    assert_eq!(step_hi_speed(green, 150.0, NO_COVER, false), green);
}

#[test]
fn out_of_range_start_only_moves_the_requested_way() {
    // 150BPM 녹색 9999는 HS 0.12로 하한 밖이다. 느리게는 그대로, 빠르게는 하한 HS로 간다.
    let slow = GreenNumber(9999);
    assert_eq!(step_hi_speed(slow, 150.0, NO_COVER, false), slow);
    assert_eq!(
        step_hi_speed(slow, 150.0, NO_COVER, true),
        GreenNumber(2331)
    );
}

#[test]
fn repeated_round_trips_do_not_drift() {
    let start = GreenNumber(300);
    let mut green = start;
    for _ in 0..20 {
        green = step_hi_speed(green, 150.0, NO_COVER, true);
        green = step_hi_speed(green, 150.0, NO_COVER, false);
    }
    assert!(green.0.abs_diff(start.0) <= 1, "drifted to {green:?}");
}

#[test]
fn lane_cover_keeps_green_and_lengthens_the_lane() {
    // 흰 숫자 500이면 가리지 않은 절반이 녹색 300(0.5초)이므로 레인 전체는 1초 = 150BPM에서 2.5beat.
    let half = LaneCover::new(true, 500, 0);
    assert_close(lane_beats(GreenNumber(300), 150.0, half), 2.5);
    // 같은 녹색이면 HS는 절반이다(174800 × 0.5 ÷ (150 × 300)).
    assert_close(
        GreenNumber(300).hi_speed(150.0, half),
        GreenNumber(300).hi_speed(150.0, NO_COVER) / 2.0,
    );
    // LIFT도 가린 길이에 들어간다.
    let lifted = LaneCover::new(true, 300, 200);
    assert_close(lane_beats(GreenNumber(300), 150.0, lifted), 2.5);
    // SUD+를 끄면 SUD+ 길이는 빠진다.
    assert_close(
        lane_beats(GreenNumber(300), 150.0, half.toggle_sudden_plus()),
        1.25,
    );
}

#[test]
fn lowering_sudden_wraps_before_covering_the_lane() {
    let mut cover = LaneCover::new(true, 0, 100);
    for _ in 0..17 {
        cover = cover.lower_sudden(50);
    }
    assert_eq!(cover.sudden_white, 850);
    assert_eq!(cover.lower_sudden(50).sudden_white, 0);
    let off = LaneCover::new(false, 100, 0);
    assert_eq!(off.lower_sudden(50), off);
    // 합이 1000 이상인 설정은 SUD+ 길이를 버린다.
    assert_eq!(LaneCover::new(true, 900, 100).sudden_white, 0);
}

#[test]
fn zero_green_number_becomes_one() {
    assert_eq!(GreenNumber::new(0), GreenNumber(1));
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
        lane_length: None,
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
            custom_offsets: Vec::new(),
        },
        scene_times: SceneTimes::default(),
        images: vec![Some(SkinImage {
            width: IMAGE_SIZE_PX,
            height: IMAGE_SIZE_PX,
            rgba: vec![0; (IMAGE_SIZE_PX * IMAGE_SIZE_PX * 4) as usize].into(),
        })],
        objects: Vec::new(),
        fonts: Vec::new(),
        image_paths: vec![None],
        system_images: Vec::new(),
        lanes: std::array::from_fn(|index| {
            if index == 0 {
                scratch.clone()
            } else {
                LaneSprites::default()
            }
        }),
        bar_line: None,
        bpm_line: None,
        stop_line: None,
        note_offset_ids: Vec::new(),
        judge_timer: 1,
        offsets: prismic_skin::OffsetTable::default(),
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
        instance.dst_px(),
        [
            NOTE_X_PX as f32,
            bottom_y_px - NOTE_HEIGHT_PX as f32,
            NOTE_WIDTH_PX as f32,
            NOTE_HEIGHT_PX as f32
        ]
    );
    assert_eq!(instance.uv[0], source_u0(0));
}

/// beatoraja 스킨은 레인 길이를 따로 준다. 같은 beat 수라도 노트는 그 길이를 기준으로 올라가야 녹색 숫자가 맞다.
#[test]
fn explicit_lane_length_sets_scroll_distance() {
    let mut skin = skin();
    skin.lanes[0].lane_length = Some(200);
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(1.0, 2.0, NoteKind::Normal)];
    let mut sprites = SpriteList::with_capacity(8);

    layout.layout(&notes, &[NoteProgress::Pending], 0, 1.0, 0, &mut sprites);
    let [instance] = sprites.instances() else {
        panic!("expected one sprite, got {:?}", sprites.instances());
    };
    // 1beat 앞 = 레인 길이(200px)의 1/4 위.
    let bottom_y_px = JUDGE_Y_PX - 50.0;
    assert_eq!(instance.dst_px()[1], bottom_y_px - NOTE_HEIGHT_PX as f32);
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
    assert_eq!(start.dst_px()[1], JUDGE_Y_PX - note_height_px);
    assert_eq!(end.dst_px()[1], end_bottom_y_px - note_height_px);
    assert_eq!(body.dst_px()[1], end_bottom_y_px);
    assert_eq!(
        body.dst_px()[3],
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
fn pending_note_sinks_into_judge_line() {
    let skin = skin();
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(0.5, 1.0, NoteKind::Normal)];
    let mut sprites = SpriteList::with_capacity(8);

    // 0.0625beat 지남 = 바닥이 판정선 6.25px 아래, 노트 10px 중 3.75px만 보인다.
    layout.layout(
        &notes,
        &[NoteProgress::Pending],
        NANOS_PER_SECOND / 2,
        1.0625,
        0,
        &mut sprites,
    );
    let [instance] = sprites.instances() else {
        panic!("expected one sprite, got {:?}", sprites.instances());
    };
    let top_y_px = JUDGE_Y_PX + 6.25 - NOTE_HEIGHT_PX as f32;
    assert_eq!(instance.dst_px()[1], top_y_px);
    assert_eq!(instance.dst_px()[3], JUDGE_Y_PX - top_y_px);
    let full_v1 = NOTE_HEIGHT_PX as f32 / IMAGE_SIZE_PX as f32;
    assert!(
        (instance.uv[3] - full_v1 * 0.375).abs() < 1e-6,
        "{instance:?}"
    );

    // 1beat 지남 = 노트 전체가 판정선 아래.
    sprites.clear();
    layout.layout(
        &notes,
        &[NoteProgress::Pending],
        NANOS_PER_SECOND,
        2.0,
        0,
        &mut sprites,
    );
    assert!(sprites.instances().is_empty(), "{:?}", sprites.instances());
}

#[test]
fn pending_long_note_body_is_cut_at_judge_line() {
    let skin = skin();
    let mut layout = NoteLayout::new(&skin, VISIBLE_BEATS);
    let notes = [note(
        0.5,
        1.0,
        NoteKind::Long {
            end_time_ns: 3 * NANOS_PER_SECOND / 2,
            end_beat: 3.0,
            end_keysound: None,
        },
    )];
    let mut sprites = SpriteList::with_capacity(8);

    // 시작 노트는 판정선 25px 아래로 다 잘리고, 몸통은 판정선까지만 남는다.
    layout.layout(
        &notes,
        &[NoteProgress::Pending],
        NANOS_PER_SECOND * 5 / 8,
        1.25,
        0,
        &mut sprites,
    );
    let [body, end] = sprites.instances() else {
        panic!("expected body and end; got {:?}", sprites.instances());
    };
    let end_bottom_y_px = JUDGE_Y_PX - 175.0;
    assert_eq!(body.dst_px()[1], end_bottom_y_px);
    assert_eq!(body.dst_px()[3], JUDGE_Y_PX - end_bottom_y_px);
    assert_eq!(end.dst_px()[1], end_bottom_y_px - NOTE_HEIGHT_PX as f32);
    assert_eq!([body.uv[0], end.uv[0]], [source_u0(80), source_u0(60)]);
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
        let quad = SpriteQuad::plain([0.0; 4], [0.0; 4]);
        sprites.push(image, SpriteBlend::Alpha, quad);
    }
    assert_eq!(
        sprites.batches(),
        [
            DrawBatch {
                image: Some(0),
                first_instance: 0,
                instance_count: 2
            },
            DrawBatch {
                image: Some(1),
                first_instance: 2,
                instance_count: 1
            },
        ]
    );
    assert_eq!(sprites.dropped_count(), 1);
    assert_eq!(sprites.capacity(), 3);
}

const NANOS_PER_MILLI: i64 = 1_000_000;
const GAUGE_SCALE: GaugeScale = GaugeScale {
    clear_percent: 80.0,
    max_percent: 100.0,
};

fn ms(value: i64) -> i64 {
    value * NANOS_PER_MILLI
}

/// 씬 시작이 차트 시각 −1초인 상태.
fn skin_state() -> SkinState {
    SkinState::new(ms(-1000), ms(60_000), 22.0, GAUGE_SCALE, vec![0.0, 4.0])
}

fn keyframe(time_ms: i32, x: i32) -> Destination {
    Destination {
        time_ms,
        x,
        y: 0,
        w: 10,
        h: 10,
        ..note_area()
    }
}

fn image_skin(element: Element) -> PlaySkin {
    PlaySkin {
        objects: vec![SkinObject::Image(element)],
        ..skin()
    }
}

/// 노트 없이 스킨 오브젝트만 그린다.
fn draw_skin(renderer: &mut SkinRenderer, state: &SkinState, now_ns: i64) -> Vec<SpriteInstance> {
    let mut sprites = SpriteList::with_capacity(256);
    renderer.draw(state, NO_OBJECTS, &mut NoFont, now_ns, 0.0, &mut sprites);
    sprites.instances().to_vec()
}

#[test]
fn image_interpolates_keyframes_and_loops_from_loop_time() {
    let element = Element {
        source: source(0),
        keyframes: vec![
            Destination {
                loop_ms: 100,
                ..keyframe(0, 0)
            },
            keyframe(200, 100),
        ],
        draw_ops: Vec::new(),
        ..Element::default()
    };
    let mut renderer = SkinRenderer::new(&image_skin(element), 1.0, Vec::new());
    let state = skin_state();
    // 씬 시작(−1000ms) 기준 50ms → x 25.
    assert_eq!(
        draw_skin(&mut renderer, &state, ms(-950))[0].dst_px()[0],
        25.0
    );
    // 250ms는 loop 구간(100~200ms)에서 150ms → x 75.
    assert_eq!(
        draw_skin(&mut renderer, &state, ms(-750))[0].dst_px()[0],
        75.0
    );
}

#[test]
fn timer_off_hides_and_loop_minus_one_hides_after_end() {
    let element = Element {
        source: source(0),
        keyframes: vec![
            Destination {
                timer: 46,
                loop_ms: -1,
                ..keyframe(0, 0)
            },
            keyframe(500, 0),
        ],
        draw_ops: Vec::new(),
        ..Element::default()
    };
    let mut renderer = SkinRenderer::new(&image_skin(element), 1.0, Vec::new());
    let mut state = skin_state();
    assert!(draw_skin(&mut renderer, &state, 0).is_empty());
    let judge = RecentJudge {
        kind: 1,
        combo: 1,
        offset_ns: ms(-10),
    };
    state.on_judge(3, judge, ms(1000));
    assert_eq!(draw_skin(&mut renderer, &state, ms(1400)).len(), 1);
    assert!(draw_skin(&mut renderer, &state, ms(1501)).is_empty());
}

#[test]
fn runtime_ops_follow_recent_judgment_timing() {
    let element = Element {
        source: source(0),
        keyframes: vec![keyframe(0, 0)],
        draw_ops: vec![prismic_skin::ops::NOW_JUDGE_1P_FAST],
        ..Element::default()
    };
    let mut renderer = SkinRenderer::new(&image_skin(element), 1.0, Vec::new());
    let mut state = skin_state();
    let fast_great = RecentJudge {
        kind: 1,
        combo: 1,
        offset_ns: ms(-10),
    };
    state.on_judge(1, fast_great, 0);
    assert_eq!(draw_skin(&mut renderer, &state, 0).len(), 1);
    state.on_judge(
        1,
        RecentJudge {
            kind: 0,
            ..fast_great
        },
        0,
    );
    assert!(
        draw_skin(&mut renderer, &state, 0).is_empty(),
        "PGREAT has no FAST/SLOW"
    );
}

#[test]
fn key_beam_timer_runs_while_pressed() {
    let element = Element {
        source: source(0),
        keyframes: vec![Destination {
            timer: 102,
            ..keyframe(0, 0)
        }],
        draw_ops: Vec::new(),
        ..Element::default()
    };
    let mut renderer = SkinRenderer::new(&image_skin(element), 1.0, Vec::new());
    let mut state = skin_state();
    state.on_key(2, true, 0);
    assert_eq!(draw_skin(&mut renderer, &state, ms(10)).len(), 1);
    state.on_key(2, false, ms(20));
    assert!(draw_skin(&mut renderer, &state, ms(30)).is_empty());
}

fn now_judge_skin(digits: u32) -> PlaySkin {
    let judge = Element {
        source: source(0),
        keyframes: vec![Destination {
            timer: 46,
            x: 200,
            y: 300,
            w: 50,
            h: 20,
            ..note_area()
        }],
        draw_ops: Vec::new(),
        ..Element::default()
    };
    let combo = ComboNumber {
        element: Element {
            source: Source {
                w: 100,
                div_x: 10,
                ..source(0)
            },
            keyframes: vec![Destination {
                timer: 46,
                x: 60,
                y: 0,
                w: 10,
                h: 20,
                ..note_area()
            }],
            draw_ops: Vec::new(),
            ..Element::default()
        },
        digits,
        align: NumberAlign::Center,
        space_px: 0,
    };
    let mut now_judge = NowJudge {
        shift_by_combo: true,
        ..NowJudge::default()
    };
    now_judge.judgments[0] = Some(judge.clone());
    now_judge.judgments[3] = Some(judge);
    now_judge.combos[0] = Some(combo.clone());
    now_judge.combos[3] = Some(combo);
    PlaySkin {
        objects: vec![SkinObject::NowJudge(Box::new(now_judge))],
        ..skin()
    }
}

#[test]
fn now_judge_draws_combo_digits_centered_and_shifts_judge() {
    let mut renderer = SkinRenderer::new(&now_judge_skin(4), 1.0, Vec::new());
    let mut state = skin_state();
    state.on_judge(
        0,
        RecentJudge {
            kind: 0,
            combo: 42,
            offset_ns: 0,
        },
        0,
    );
    let sprites = draw_skin(&mut renderer, &state, ms(10));
    let xs: Vec<f32> = sprites.iter().map(|sprite| sprite.dst_px()[0]).collect();
    // 숫자: 왼쪽 끝 200 + 60 − 4×10/2 = 240, 빈칸 2개 → 10만큼 오른쪽으로. 판정 문자는 숫자 길이 20의 절반만큼 왼쪽.
    assert_eq!(xs, [250.0, 260.0, 190.0]);
    // 숫자 4 → 칸 4, 숫자 2 → 칸 2. 칸 폭은 10px(이미지 100px의 0.1).
    assert_eq!(sprites[0].uv[0], 0.4);
    assert_eq!(sprites[1].uv[0], 0.2);
    // 판정 문자와 숫자 바닥이 같다.
    assert_eq!(sprites[0].dst_px()[1], 300.0);
}

#[test]
fn bad_judgment_shows_no_combo() {
    let mut renderer = SkinRenderer::new(&now_judge_skin(4), 1.0, Vec::new());
    let mut state = skin_state();
    state.on_judge(
        0,
        RecentJudge {
            kind: 3,
            combo: 0,
            offset_ns: 0,
        },
        0,
    );
    let sprites = draw_skin(&mut renderer, &state, ms(10));
    assert_eq!(sprites.len(), 1);
    assert_eq!(sprites[0].dst_px()[0], 200.0);
}

#[test]
fn groove_gauge_lights_parts_and_uses_clear_cells_from_80_percent() {
    let gauge = GrooveGauge {
        element: Element {
            source: Source {
                w: 40,
                div_x: 4,
                ..source(0)
            },
            keyframes: vec![Destination {
                x: 0,
                y: 0,
                w: 10,
                h: 30,
                ..note_area()
            }],
            draw_ops: Vec::new(),
            ..Element::default()
        },
        ex: false,
        add_x: 1,
        add_y: 0,
        parts: 10,
        anim_type: 1,
        anim_range: 0,
        anim_cycle_ms: 33,
    };
    let skin = PlaySkin {
        objects: vec![SkinObject::GrooveGauge(gauge)],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let mut state = skin_state();
    state.set_gauge_percent(84.0);
    let sprites = draw_skin(&mut renderer, &state, 0);
    assert_eq!(sprites.len(), 10);
    // 폭 = add_x × 50 = 50px, 10칸.
    assert_eq!(sprites[9].dst_px(), [45.0, 0.0, 5.0, 30.0]);
    let cells: Vec<f32> = sprites.iter().map(|sprite| sprite.uv[0] * 10.0).collect();
    // 칸 i의 윗값 i×10%: 80% 미만이면 +1(파랑). 8칸이 켜짐(84% → 8칸).
    assert_eq!(
        cells,
        [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 2.0, 2.0],
        "parts 1-7 lit blue, part 8 lit red, parts 9-10 unlit red"
    );
}

#[test]
fn bar_lines_scroll_with_notes_and_vanish_after_passing() {
    let bar_line = Element {
        source: source(0),
        keyframes: vec![Destination {
            x: 10,
            y: JUDGE_Y_PX as i32,
            w: 40,
            h: 2,
            ..note_area()
        }],
        draw_ops: Vec::new(),
        ..Element::default()
    };
    let skin = PlaySkin {
        objects: vec![SkinObject::Notes],
        bar_line: Some(bar_line),
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 4.0, vec![0.0, 2.0, 8.0]);
    let state = skin_state();
    let mut sprites = SpriteList::with_capacity(16);
    renderer.draw(&state, NO_OBJECTS, &mut NoFont, 0, 1.0, &mut sprites);
    // beat 0은 지났고, beat 2는 1beat 앞(레인 400px의 1/4 위), beat 8은 화면 밖.
    let ys: Vec<f32> = sprites
        .instances()
        .iter()
        .map(|sprite| sprite.dst_px()[1])
        .collect();
    assert_eq!(ys, [JUDGE_Y_PX - 100.0]);
}

const BGA_AREA_PX: [f32; 4] = [10.0, 20.0, 200.0, 100.0];
const BLANK_IMAGE: usize = 0;
const BASE_IMAGE: usize = 1;
const BASE_KEYED_IMAGE: usize = 2;
const LAYER_IMAGE: usize = 3;
const VIDEO_IMAGE: usize = 4;

fn bga_texture(image: usize, width_px: u32, height_px: u32) -> BgaTexture {
    BgaTexture {
        image,
        width_px,
        height_px,
    }
}

fn bga_event(time_ms: i64, layer: BgaLayer, image: u16) -> BgaEvent {
    BgaEvent {
        time_ns: ms(time_ms),
        layer,
        image: BgaImageId(image),
    }
}

/// BGA ID 0 = 베이스·레이어 겸용 이미지, 1 = 레이어 이미지, 2 = POOR 채널 이미지, 3 = 동영상(슬롯 0), 4 = 읽지 못한 BGA.
fn bga_state(events: Vec<BgaEvent>) -> BgaState {
    let image = |opaque, black_transparent| BgaSource::Image {
        opaque,
        black_transparent,
    };
    BgaState::new(
        events,
        vec![
            image(
                Some(bga_texture(BASE_IMAGE, 256, 256)),
                Some(bga_texture(BASE_KEYED_IMAGE, 256, 256)),
            ),
            image(None, Some(bga_texture(LAYER_IMAGE, 256, 256))),
            image(Some(bga_texture(BASE_IMAGE, 256, 256)), None),
            BgaSource::Video {
                slot: 0,
                texture: bga_texture(VIDEO_IMAGE, 320, 240),
            },
            BgaSource::Missing,
        ],
        bga_texture(BLANK_IMAGE, 1, 1),
        1,
    )
}

fn bga_skin() -> PlaySkin {
    let [x, y, w, h] = BGA_AREA_PX.map(|value| value as i32);
    PlaySkin {
        objects: vec![SkinObject::Bga(BgaArea {
            keyframes: vec![Destination {
                x,
                y,
                w,
                h,
                ..note_area()
            }],
            draw_ops: Vec::new(),
            draw_table: None,
            offset_ids: Vec::new(),
        })],
        ..skin()
    }
}

/// 그린 순서대로 (이미지 인덱스, 위치, 색).
fn draw_bga(bga: &mut BgaState, now_ms: i64) -> Vec<(usize, [f32; 4], [f32; 4])> {
    let mut renderer = SkinRenderer::new(&bga_skin(), 1.0, Vec::new());
    let mut sprites = SpriteList::with_capacity(16);
    bga.update(ms(now_ms));
    renderer.draw(
        &skin_state(),
        PlayObjects {
            bga: Some(bga),
            ..NO_OBJECTS
        },
        &mut NoFont,
        ms(now_ms),
        0.0,
        &mut sprites,
    );
    let mut drawn = Vec::new();
    for batch in sprites.batches() {
        let first = batch.first_instance as usize;
        for instance in &sprites.instances()[first..first + batch.instance_count as usize] {
            drawn.push((batch.image.unwrap(), instance.dst_px(), instance.color));
        }
    }
    drawn
}

const BLACK_FILL: (usize, [f32; 4], [f32; 4]) = (BLANK_IMAGE, BGA_AREA_PX, [0.0, 0.0, 0.0, 1.0]);
/// 256×256을 200×100 영역에 비율을 유지해 맞추면 100×100이고 가로 가운데에 놓인다.
const SQUARE_FIT_PX: [f32; 4] = [60.0, 20.0, 100.0, 100.0];

#[test]
fn bga_is_black_before_chart_start_and_without_base() {
    let mut bga = bga_state(vec![bga_event(0, BgaLayer::Base, 4)]);
    assert_eq!(draw_bga(&mut bga, -10), [BLACK_FILL]);
    assert_eq!(draw_bga(&mut bga, 10), [BLACK_FILL]);
}

#[test]
fn bga_draws_base_then_black_transparent_layer_fitted_inside_area() {
    let mut bga = bga_state(vec![
        bga_event(0, BgaLayer::Base, 0),
        bga_event(100, BgaLayer::Overlay, 0),
        bga_event(200, BgaLayer::Overlay, 1),
    ]);
    let base = (BASE_IMAGE, SQUARE_FIT_PX, [1.0; 4]);
    assert_eq!(draw_bga(&mut bga, 50), [base]);
    assert_eq!(
        draw_bga(&mut bga, 150),
        [base, (BASE_KEYED_IMAGE, SQUARE_FIT_PX, [1.0; 4])]
    );
    assert_eq!(
        draw_bga(&mut bga, 250),
        [base, (LAYER_IMAGE, SQUARE_FIT_PX, [1.0; 4])]
    );
}

#[test]
fn poor_channel_does_not_change_bga() {
    let mut bga = bga_state(vec![
        bga_event(0, BgaLayer::Base, 0),
        bga_event(0, BgaLayer::Overlay, 1),
        bga_event(100, BgaLayer::Poor, 2),
    ]);
    assert_eq!(
        draw_bga(&mut bga, 200),
        [
            (BASE_IMAGE, SQUARE_FIT_PX, [1.0; 4]),
            (LAYER_IMAGE, SQUARE_FIT_PX, [1.0; 4]),
        ]
    );
}

#[test]
fn video_shows_only_frames_of_its_current_segment_until_it_ends() {
    let mut bga = bga_state(vec![
        bga_event(0, BgaLayer::Base, 3),
        bga_event(2000, BgaLayer::Base, 3),
    ]);
    assert_eq!(draw_bga(&mut bga, 10), [BLACK_FILL]);
    assert!(bga.shows_video(0));

    bga.on_video_frame(0, 0);
    // 320×240을 200×100에 맞추면 133.3×100이다.
    let video = (
        VIDEO_IMAGE,
        [10.0 + 100.0 - 400.0 / 6.0, 20.0, 400.0 / 3.0, 100.0],
        [1.0; 4],
    );
    assert_eq!(draw_bga(&mut bga, 20), [video]);

    // 다시 시작한 구간의 프레임이 오기 전에는 이전 구간 프레임을 보여주지 않는다.
    assert_eq!(draw_bga(&mut bga, 2000), [BLACK_FILL]);
    bga.on_video_ended(0, 0);
    bga.on_video_frame(0, ms(2000));
    assert_eq!(draw_bga(&mut bga, 2010), [video]);
    bga.on_video_ended(0, ms(2000));
    assert_eq!(draw_bga(&mut bga, 3000), [BLACK_FILL]);
}

fn gauge_number(value_id: i32, digits: u32, x: i32) -> SkinObject {
    SkinObject::Number(NumberElement {
        element: Element {
            source: Source {
                w: 100,
                div_x: 10,
                ..source(0)
            },
            keyframes: vec![keyframe(0, x)],
            draw_ops: Vec::new(),
            ..Element::default()
        },
        value_id,
        align: NumberAlign::Right,
        digits,
        padding: NumberPadding::Blank,
        signed: false,
        cells_per_frame: 10,
        space_px: 0,
    })
}

#[test]
fn play_numbers_show_gauge_integer_and_first_decimal_only() {
    const NUMBER_GROOVEGAUGE: i32 = 107;
    const NUMBER_GROOVEGAUGE_AFTERDOT: i32 = 407;
    const NUMBER_SCORE: i32 = 101;
    let skin = PlaySkin {
        objects: vec![
            gauge_number(NUMBER_GROOVEGAUGE, 3, 0),
            gauge_number(NUMBER_GROOVEGAUGE_AFTERDOT, 1, 100),
            gauge_number(NUMBER_SCORE, 4, 200),
        ],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let mut state = skin_state();
    state.set_gauge_percent(73.46);
    let drawn: Vec<(f32, f32)> = draw_skin(&mut renderer, &state, 0)
        .iter()
        .map(|sprite| (sprite.dst_px()[0], sprite.uv[0]))
        .collect();
    // "73" 오른쪽 정렬(첫 칸 빔), ".4", 점수는 값이 없어 그리지 않는다.
    assert_eq!(drawn, [(10.0, 0.7), (20.0, 0.3), (100.0, 0.4)]);
}

#[test]
fn gauge_full_op_is_true_only_at_max() {
    const GAUGE_1P_100: i32 = 240;
    let element = Element {
        source: source(0),
        keyframes: vec![keyframe(0, 0)],
        draw_ops: vec![GAUGE_1P_100],
        ..Element::default()
    };
    let mut renderer = SkinRenderer::new(&image_skin(element), 1.0, Vec::new());
    let mut state = skin_state();
    state.set_gauge_percent(99.9);
    assert!(draw_skin(&mut renderer, &state, 0).is_empty());
    state.set_gauge_percent(100.0);
    assert_eq!(draw_skin(&mut renderer, &state, 0).len(), 1);
}

#[test]
fn gauge_after_dot_shows_one_for_tiny_positive_values() {
    assert_eq!(gauge_after_dot(0.0), 0);
    assert_eq!(gauge_after_dot(0.05), 1);
    assert_eq!(gauge_after_dot(73.46), 4);
    assert_eq!(gauge_after_dot(100.0), 0);
}

mod select {
    use crate::{BarLabels, BpmGraph};
    use prismic_skin::{
        BAR_BODY_FOLDER, BAR_BODY_SONG, BAR_LAMP_KIND_COUNT, BAR_TITLE_SONG, BarGraph,
        BarGraphDirection, BarSkin, BarSlot, Element, NumberAlign, NumberElement, NumberPadding,
        SelectObject, SelectSkin, TextAlign, TextElement, Track,
    };

    use super::*;
    use crate::skin_parts::number_cells;

    fn cells(value: i32, signed: bool, padding: NumberPadding, digits: usize) -> Vec<Option<i64>> {
        let mut cells = vec![None; digits];
        number_cells(value, signed, padding, &mut cells);
        cells
    }

    #[test]
    fn number_cells_follow_skin_number_padding_rules() {
        assert_eq!(
            cells(42, false, NumberPadding::Blank, 4),
            [None, None, Some(4), Some(2)]
        );
        assert_eq!(
            cells(42, false, NumberPadding::FillerCell, 4),
            [Some(10), Some(10), Some(4), Some(2)]
        );
        assert_eq!(cells(0, false, NumberPadding::Zero, 3), [Some(0); 3]);
        // 자릿수보다 긴 수는 아래 자리만 남는다.
        assert_eq!(
            cells(12345, false, NumberPadding::Blank, 3),
            [Some(3), Some(4), Some(5)]
        );
        // 24칸: 부호 칸은 앞자리 바로 왼쪽, 음수는 12칸 뒤 그림.
        assert_eq!(
            cells(-7, true, NumberPadding::Blank, 4),
            [None, None, Some(23), Some(19)]
        );
        assert_eq!(
            cells(7, true, NumberPadding::FillerCell, 3),
            [Some(11), Some(10), Some(7)]
        );
    }

    struct Bars(Vec<(&'static str, Option<i32>)>, usize, f32, BarLabels);

    impl SelectSource for Bars {
        fn bar_count(&self) -> usize {
            self.0.len()
        }

        fn bar(&self, index: usize) -> BarInfo<'_> {
            BarInfo {
                kind: BarKind::Song,
                title: self.0[index].0,
                level: self.0[index].1,
                difficulty: 3,
                lamp: 0,
                labels: self.3,
                lamp_distribution: [0; BAR_LAMP_KIND_COUNT],
                rank_distribution: [0; prismic_skin::BAR_RANK_KIND_COUNT],
            }
        }

        fn selected_bar(&self) -> usize {
            self.1
        }

        fn bar_scroll(&self) -> f32 {
            self.2
        }

        fn op(&self, id: i32) -> bool {
            id == 2
        }

        fn number(&self, _id: i32) -> Option<i32> {
            None
        }

        fn text(&self, _id: i32) -> &str {
            ""
        }

        fn rate(&self, _id: i32) -> f32 {
            0.0
        }
    }

    /// 곡 바 없이 막대 값 하나만 있는 화면.
    struct Rate(f32);

    const RATE_EXSCORE: i32 = 147;

    impl SelectSource for Rate {
        fn bar_count(&self) -> usize {
            0
        }

        fn bar(&self, _index: usize) -> BarInfo<'_> {
            BarInfo {
                kind: BarKind::Song,
                title: "",
                level: None,
                difficulty: 0,
                lamp: 0,
                labels: BarLabels::default(),
                lamp_distribution: [0; BAR_LAMP_KIND_COUNT],
                rank_distribution: [0; prismic_skin::BAR_RANK_KIND_COUNT],
            }
        }

        fn selected_bar(&self) -> usize {
            0
        }

        fn op(&self, _id: i32) -> bool {
            false
        }

        fn number(&self, _id: i32) -> Option<i32> {
            None
        }

        fn text(&self, _id: i32) -> &str {
            ""
        }

        fn rate(&self, id: i32) -> f32 {
            if id == RATE_EXSCORE { self.0 } else { 0.0 }
        }
    }

    fn draw_bar_graph(direction: BarGraphDirection, rate: f32) -> Vec<SpriteInstance> {
        draw_bar_graph_with_height(direction, 10, rate)
    }

    fn draw_bar_graph_with_height(
        direction: BarGraphDirection,
        height_px: i32,
        rate: f32,
    ) -> Vec<SpriteInstance> {
        let mut skin = select_skin();
        skin.objects = vec![SelectObject::BarGraph(BarGraph {
            element: Element {
                source: source(0),
                keyframes: vec![at(0, 10, 20, 40, height_px)],
                draw_ops: Vec::new(),
                ..Element::default()
            },
            value_id: RATE_EXSCORE,
            direction,
        })];
        let renderer = SelectRenderer::new(&skin, &[]);
        let state = SelectState::new(0, 0);
        let mut sprites = SpriteList::with_capacity(8);
        renderer.draw(
            &state,
            &Rate(rate),
            &mut FakeFont::default(),
            ms(10),
            &mut sprites,
        );
        sprites.instances().to_vec()
    }

    #[test]
    fn bar_graph_cuts_source_and_destination_by_rate() {
        // SRC는 100px 이미지의 (0, 0, 20, 10)이다.
        let right = draw_bar_graph(BarGraphDirection::Right, 0.5);
        assert_eq!(right.len(), 1);
        assert_eq!(right[0].dst_px(), [10.0, 20.0, 20.0, 10.0]);
        assert_eq!(right[0].uv, [0.0, 0.0, 0.1, 0.1]);

        // 아래 방향은 beatoraja처럼 SRC 아래쪽 절반을 뒤집어 DST 위쪽부터 붙인다.
        let down = draw_bar_graph(BarGraphDirection::Down, 0.5);
        assert_eq!(down[0].dst_px(), [10.0, 20.0, 40.0, 5.0]);
        assert_eq!(down[0].uv, [0.0, 0.1, 0.2, 0.05]);

        // 높이가 음수면 DST y에서 위로 자라고 SRC 아래쪽 절반이 바로 선다(LITONE5 스코어 그래프).
        let up = draw_bar_graph_with_height(BarGraphDirection::Down, -10, 0.5);
        assert_eq!(up[0].dst_px(), [10.0, 15.0, 40.0, 5.0]);
        assert_eq!(up[0].uv, [0.0, 0.05, 0.2, 0.1]);

        assert!(draw_bar_graph(BarGraphDirection::Right, 0.0).is_empty());
        assert_eq!(
            draw_bar_graph(BarGraphDirection::Right, 2.0)[0].dst_px(),
            [10.0, 20.0, 40.0, 10.0]
        );
    }

    /// 글자마다 폭 10px로 그리고, 그린 글자와 자리를 기록한다.
    #[derive(Default)]
    pub(super) struct FakeFont(pub(super) Vec<(char, [f32; 2])>);

    impl SystemFont for FakeFont {
        fn advance_px(&mut self, _ch: char, _px_size: u16) -> f32 {
            10.0
        }

        fn draw_char(
            &mut self,
            ch: char,
            top_left_px: [f32; 2],
            _px_size: u16,
            _x_scale: f32,
            _color: [f32; 4],
            _out: &mut SpriteList,
        ) {
            self.0.push((ch, top_left_px));
        }
    }

    fn at(time_ms: i32, x: i32, y: i32, w: i32, h: i32) -> Destination {
        Destination {
            time_ms,
            x,
            y,
            w,
            h,
            ..note_area()
        }
    }

    fn track(keyframe: Destination) -> Track {
        Track {
            keyframes: vec![keyframe],
            draw_ops: Vec::new(),
            draw_table: None,
            offset_ids: Vec::new(),
        }
    }

    fn select_skin() -> SelectSkin {
        let number_source = Source {
            image: 0,
            x: 0,
            y: 0,
            w: 100,
            h: 10,
            div_x: 10,
            div_y: 1,
            cycle_ms: 0,
            timer: 0,
            ops: [0; 3],
        };
        let mut bar = BarSkin {
            center_slot: 1,
            ..BarSkin::default()
        };
        bar.bodies[BAR_BODY_SONG] = Some(Source {
            w: 50,
            ..number_source
        });
        bar.slots[0] = BarSlot {
            on: None,
            off: Some(track(at(0, 100, 0, 50, 10))),
        };
        bar.slots[1] = BarSlot {
            on: Some(track(at(0, 80, 20, 50, 10))),
            off: Some(track(at(0, 100, 20, 50, 10))),
        };
        bar.slots[2] = BarSlot {
            on: None,
            off: Some(track(at(0, 100, 40, 50, 10))),
        };
        bar.titles[BAR_TITLE_SONG] = Some(TextElement {
            font: None,
            text_id: 0,
            align: TextAlign::Left,
            track: track(at(0, 5, 2, 100, 8)),
        });
        bar.levels[3] = Some(NumberElement {
            element: Element {
                source: number_source,
                keyframes: vec![at(0, 30, 1, 4, 8)],
                draw_ops: Vec::new(),
                ..Element::default()
            },
            value_id: 0,
            align: NumberAlign::Right,
            digits: 2,
            padding: NumberPadding::Blank,
            signed: false,
            cells_per_frame: 10,
            space_px: 0,
        });
        let mut base = skin();
        base.header.skin_type = 5;
        SelectSkin {
            header: base.header,
            scene_times: SceneTimes::default(),
            images: base.images,
            videos: Vec::new(),
            system_images: Vec::new(),
            fonts: Vec::new(),
            objects: vec![
                SelectObject::Bars,
                SelectObject::Number(NumberElement {
                    value_id: 96,
                    ..bar.levels[3].clone().unwrap()
                }),
            ],
            bar,
            offsets: prismic_skin::OffsetTable::default(),
        }
    }

    #[test]
    fn bars_put_selected_song_in_center_slot_and_parts_relative_to_body() {
        let skin = select_skin();
        let renderer = SelectRenderer::new(&skin, &[]);
        let state = SelectState::new(0, 0);
        let source = Bars(
            vec![("A", Some(7)), ("B", None), ("C", Some(12))],
            0,
            0.0,
            BarLabels::default(),
        );
        let mut font = FakeFont::default();
        let mut sprites = SpriteList::with_capacity(64);
        renderer.draw(&state, &source, &mut font, ms(10), &mut sprites);

        // 칸 0 = 마지막 곡(C), 칸 1(가운데, ON 자리) = 고른 곡(A), 칸 2 = B.
        assert_eq!(
            font.0,
            [
                ('C', [105.0, 2.0]),
                ('A', [85.0, 22.0]),
                ('B', [105.0, 42.0])
            ]
        );
        let instances = sprites.instances();
        let bodies: Vec<[f32; 4]> = instances[..3].iter().map(|i| i.dst_px()).collect();
        assert_eq!(
            bodies,
            [
                [100.0, 0.0, 50.0, 10.0],
                [80.0, 20.0, 50.0, 10.0],
                [100.0, 40.0, 50.0, 10.0]
            ]
        );
        // 레벨: C는 "12" 두 칸, A는 오른쪽 정렬 "7" 한 칸, 레벨 없는 B는 그리지 않는다.
        let levels: Vec<[f32; 2]> = instances[3..]
            .iter()
            .map(|i| [i.dst_px()[0], i.dst_px()[1]])
            .collect();
        assert_eq!(levels, [[130.0, 1.0], [134.0, 1.0], [114.0, 21.0]]);
    }

    fn bar_bodies(source: &Bars, skin: &SelectSkin) -> Vec<[f32; 4]> {
        let renderer = SelectRenderer::new(skin, &[]);
        let state = SelectState::new(0, 0);
        let mut sprites = SpriteList::with_capacity(64);
        renderer.draw(
            &state,
            source,
            &mut FakeFont::default(),
            ms(10),
            &mut sprites,
        );
        sprites.instances()[..3]
            .iter()
            .map(|i| i.dst_px())
            .collect()
    }

    #[test]
    fn scrolling_bars_start_from_the_neighbor_slot() {
        let skin = select_skin();
        let songs = vec![("A", None), ("B", None), ("C", None)];
        // 다음 곡으로 막 옮겼다: 칸마다 다음 칸 자리에서 25% 남았다. 마지막 칸은 이웃이 없어 그대로다.
        let forward = Bars(songs.clone(), 0, 0.25, BarLabels::default());
        assert_eq!(
            bar_bodies(&forward, &skin),
            [
                [95.0, 5.0, 50.0, 10.0],
                [85.0, 25.0, 50.0, 10.0],
                [100.0, 40.0, 50.0, 10.0]
            ]
        );
        let backward = Bars(songs, 0, -0.5, BarLabels::default());
        assert_eq!(
            bar_bodies(&backward, &skin),
            [
                [100.0, 0.0, 50.0, 10.0],
                [90.0, 10.0, 50.0, 10.0],
                // 앞 칸은 가운데 칸이라 ON 자리(x 80)로 간다.
                [90.0, 30.0, 50.0, 10.0]
            ]
        );
    }

    #[test]
    fn lamp_graph_segments_put_higher_lamps_left_and_skip_empty_lamps() {
        use crate::select_draw::{DistributionSegment, distribution_segments};
        let mut counts = [0; BAR_LAMP_KIND_COUNT];
        assert_eq!(distribution_segments(&counts, 40.0).count(), 0);
        counts[0] = 1;
        counts[3] = 2;
        counts[6] = 1;
        let segments: Vec<DistributionSegment> = distribution_segments(&counts, 40.0).collect();
        assert_eq!(
            segments,
            [
                DistributionSegment {
                    cell: 6,
                    x_px: 0.0,
                    w_px: 10.0
                },
                DistributionSegment {
                    cell: 3,
                    x_px: 10.0,
                    w_px: 20.0
                },
                DistributionSegment {
                    cell: 0,
                    x_px: 30.0,
                    w_px: 10.0
                },
            ]
        );
    }

    /// 램프 분포만 있는 폴더 바 하나.
    struct FolderBar([u32; BAR_LAMP_KIND_COUNT]);

    impl SelectSource for FolderBar {
        fn bar_count(&self) -> usize {
            1
        }

        fn bar(&self, _index: usize) -> BarInfo<'_> {
            BarInfo {
                kind: BarKind::Folder,
                title: "",
                level: None,
                difficulty: 0,
                lamp: 0,
                labels: BarLabels::default(),
                lamp_distribution: self.0,
                rank_distribution: [0; prismic_skin::BAR_RANK_KIND_COUNT],
            }
        }

        fn selected_bar(&self) -> usize {
            0
        }

        fn op(&self, _id: i32) -> bool {
            false
        }

        fn number(&self, _id: i32) -> Option<i32> {
            None
        }

        fn text(&self, _id: i32) -> &str {
            ""
        }

        fn rate(&self, _id: i32) -> f32 {
            0.0
        }
    }

    #[test]
    fn folder_bar_draws_lamp_graph_cells_after_its_body() {
        let mut skin = select_skin();
        skin.objects = vec![SelectObject::Bars];
        skin.bar.bodies[BAR_BODY_FOLDER] = skin.bar.bodies[BAR_BODY_SONG];
        // 램프 11칸짜리 묶음 두 개(2프레임). 칸 하나는 100px 이미지의 8x10이다.
        skin.bar.graph = Some(Element {
            source: Source {
                image: 0,
                x: 0,
                y: 0,
                w: 88,
                h: 20,
                div_x: 11,
                div_y: 2,
                cycle_ms: 0,
                timer: 0,
                ops: [0; 3],
            },
            keyframes: vec![at(0, 2, 3, 40, 4)],
            ..Element::default()
        });
        let renderer = SelectRenderer::new(&skin, &[]);
        let state = SelectState::new(0, 0);
        let mut counts = [0; BAR_LAMP_KIND_COUNT];
        counts[0] = 1;
        counts[3] = 3;
        let mut sprites = SpriteList::with_capacity(16);
        renderer.draw(
            &state,
            &FolderBar(counts),
            &mut FakeFont::default(),
            ms(10),
            &mut sprites,
        );
        // 바 하나가 세 칸 모두에 놓인다. 본문 세 개를 그린 뒤 칸마다 그래프 두 칸이 오고,
        // 가운데 칸(본문 (80, 20))의 그래프는 5·6번째다.
        let instances = sprites.instances();
        assert_eq!(instances.len(), 9);
        assert_eq!(instances[5].dst_px(), [82.0, 23.0, 30.0, 4.0]);
        assert_eq!(instances[6].dst_px(), [112.0, 23.0, 10.0, 4.0]);
        // 램프 3은 첫 묶음 네 번째 칸, 램프 0은 첫 칸이다.
        assert_eq!(instances[5].uv[0], 0.24);
        assert_eq!(instances[6].uv[0], 0.0);

        sprites.clear();
        renderer.draw(
            &state,
            &FolderBar([0; BAR_LAMP_KIND_COUNT]),
            &mut FakeFont::default(),
            ms(10),
            &mut sprites,
        );
        assert_eq!(sprites.instances().len(), 3);
    }

    #[test]
    fn labels_draw_charge_note_or_long_note_then_mine_then_random() {
        let label = |x: i32| {
            Some(Element {
                source: source(0),
                keyframes: vec![at(0, x, 0, 4, 4)],
                draw_ops: Vec::new(),
                ..Element::default()
            })
        };
        let mut skin = select_skin();
        skin.objects = vec![SelectObject::Bars];
        skin.bar.levels = Default::default();
        skin.bar.titles = Default::default();
        skin.bar.labels[0] = label(1);
        skin.bar.labels[1] = label(2);
        skin.bar.labels[2] = label(3);
        let all = BarLabels {
            charge_note: true,
            mine: true,
            random: true,
        };
        let draw = |skin: &SelectSkin| {
            let source = Bars(vec![("A", None)], 0, 0.0, all);
            let renderer = SelectRenderer::new(skin, &[]);
            let mut sprites = SpriteList::with_capacity(64);
            renderer.draw(
                &SelectState::new(0, 0),
                &source,
                &mut FakeFont::default(),
                ms(10),
                &mut sprites,
            );
            // 곡이 하나라 세 칸이 같은 곡이다. 가운데 칸(80, 20)의 라벨만 본다.
            sprites
                .instances()
                .iter()
                .filter(|i| i.dst_px()[1] == 20.0 && i.dst_px()[2] == 4.0)
                .map(|i| i.dst_px()[0])
                .collect::<Vec<_>>()
        };
        // CN 라벨(3)이 없으면 LN 라벨(0)을 쓴다.
        assert_eq!(draw(&skin), [81.0, 83.0, 82.0]);
        skin.bar.labels[3] = label(4);
        assert_eq!(draw(&skin), [84.0, 83.0, 82.0]);
    }

    #[test]
    fn bpm_graph_follows_skin_bpm_graph_texture() {
        use crate::result_graph::bpm_graph_rects;
        use prismic_bms::SpeedChange;
        use prismic_skin::{
            BPM_CHART_COLOR_MAIN, BPM_CHART_COLOR_STOP, BPM_CHART_COLOR_TRANSITION,
        };
        const S: i64 = 1_000_000_000;
        let changes = [
            SpeedChange {
                time_ns: 0,
                bpm: 150.0,
            },
            SpeedChange {
                time_ns: 4 * S,
                bpm: 0.0,
            },
            SpeedChange {
                time_ns: 5 * S,
                bpm: 150.0,
            },
            SpeedChange {
                time_ns: 9 * S,
                bpm: 150.0,
            },
        ];
        let graph = BpmGraph {
            changes: &changes,
            main_bpm: 150.0,
            min_bpm: 150.0,
            max_bpm: 150.0,
            length_ns: 9 * S,
        };
        let mut rects = Vec::new();
        bpm_graph_rects(&graph, [100.0, 62.0], 2.0, |rect, color| {
            rects.push((rect, color))
        });
        // 가로 끝은 9초 + 1초 = 100px. main BPM은 가운데(60px의 절반), STOP은 1/8로 잘려 바닥이다.
        assert_eq!(
            rects,
            [
                ([40.0, 2.0, 2.0, 28.0], BPM_CHART_COLOR_TRANSITION),
                ([0.0, 30.0, 42.0, 2.0], BPM_CHART_COLOR_MAIN),
                ([50.0, 2.0, 2.0, 28.0], BPM_CHART_COLOR_TRANSITION),
                ([40.0, 0.0, 12.0, 2.0], BPM_CHART_COLOR_STOP),
                ([50.0, 30.0, 42.0, 2.0], BPM_CHART_COLOR_MAIN),
                ([90.0, 30.0, 12.0, 2.0], BPM_CHART_COLOR_MAIN),
            ]
        );
    }
}

#[test]
fn select_state_fadeout_starts_once() {
    const MS: i64 = 1_000_000;
    let mut state = SelectState::new(100 * MS, 0);
    assert_eq!(state.scene_elapsed_ms(350 * MS), 250);
    assert_eq!(state.fadeout_elapsed_ms(350 * MS), None);
    state.start_fadeout(400 * MS);
    state.start_fadeout(500 * MS);
    assert_eq!(state.fadeout_elapsed_ms(650 * MS), Some(250));
}

/// 슬라이더 값, 막대 그래프 값, 글자를 정해서 주는 플레이 값.
struct FixedValues {
    rate: f32,
    text: &'static str,
}

impl PlaySource for FixedValues {
    fn number(&self, _id: i32) -> Option<i32> {
        None
    }

    fn text(&self, _id: i32) -> &str {
        self.text
    }

    fn rate(&self, _id: i32) -> f32 {
        self.rate
    }
}

fn draw_with_values(
    renderer: &mut SkinRenderer,
    state: &SkinState,
    values: &dyn PlaySource,
    system: &mut dyn SystemFont,
) -> Vec<SpriteInstance> {
    let mut sprites = SpriteList::with_capacity(256);
    renderer.draw(
        state,
        PlayObjects {
            values,
            ..NO_OBJECTS
        },
        system,
        0,
        0.0,
        &mut sprites,
    );
    sprites.instances().to_vec()
}

#[test]
fn slider_moves_by_rate_times_range_in_its_direction() {
    let slider = |direction| {
        SkinObject::Slider(prismic_skin::Slider {
            element: Element {
                source: source(0),
                keyframes: vec![keyframe(0, 100)],
                draw_ops: Vec::new(),
                ..Element::default()
            },
            direction,
            range_px: 200,
            value_id: 6,
            number_range: None,
        })
    };
    let skin = PlaySkin {
        objects: vec![
            slider(prismic_skin::SliderDirection::Down),
            slider(prismic_skin::SliderDirection::Left),
        ],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let values = FixedValues {
        rate: 0.25,
        text: "",
    };
    let drawn = draw_with_values(&mut renderer, &skin_state(), &values, &mut NoFont);
    assert_eq!(drawn[0].dst_px()[..2], [100.0, 50.0]);
    assert_eq!(drawn[1].dst_px()[..2], [50.0, 0.0]);
}

#[test]
fn bar_graph_grows_with_its_rate() {
    let skin = PlaySkin {
        objects: vec![SkinObject::BarGraph(prismic_skin::BarGraph {
            element: Element {
                source: source(0),
                keyframes: vec![Destination {
                    w: 100,
                    ..keyframe(0, 0)
                }],
                draw_ops: Vec::new(),
                ..Element::default()
            },
            value_id: 110,
            direction: prismic_skin::BarGraphDirection::Right,
        })],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let values = FixedValues {
        rate: 0.5,
        text: "",
    };
    let drawn = draw_with_values(&mut renderer, &skin_state(), &values, &mut NoFont);
    assert_eq!(drawn[0].dst_px()[2], 50.0);
}

#[test]
fn hidden_cover_is_cut_below_its_disappear_line() {
    let skin = PlaySkin {
        objects: vec![SkinObject::Hidden(prismic_skin::HiddenCover {
            element: Element {
                source: source(0),
                keyframes: vec![Destination {
                    y: 40,
                    h: 100,
                    ..keyframe(0, 0)
                }],
                draw_ops: Vec::new(),
                ..Element::default()
            },
            disappear_line_y: Some(100),
            line_follows_lift: true,
            follows_hidden_cover: true,
        })],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let drawn = draw_skin(&mut renderer, &skin_state(), 0);
    assert_eq!(drawn[0].dst_px(), [0.0, 40.0, 10.0, 60.0]);
    let [_, v0, _, v1] = drawn[0].uv;
    assert!((v1 - v0 - 0.6 * 10.0 / IMAGE_SIZE_PX as f32).abs() < 1e-6);
}

#[test]
fn text_draws_with_the_system_font_and_prewarm_draws_each_height() {
    #[derive(Default)]
    struct CountingFont(usize);

    impl SystemFont for CountingFont {
        fn advance_px(&mut self, _ch: char, _px_size: u16) -> f32 {
            8.0
        }

        fn draw_char(
            &mut self,
            _ch: char,
            _top_left_px: [f32; 2],
            _px_size: u16,
            _x_scale: f32,
            _color: [f32; 4],
            _out: &mut SpriteList,
        ) {
            self.0 += 1;
        }
    }

    let skin = PlaySkin {
        objects: vec![SkinObject::Text(prismic_skin::TextElement {
            font: None,
            text_id: 10,
            align: prismic_skin::TextAlign::Left,
            track: prismic_skin::Track {
                keyframes: vec![
                    Destination {
                        w: 400,
                        h: 20,
                        ..keyframe(0, 0)
                    },
                    Destination {
                        w: 400,
                        h: 30,
                        ..keyframe(100, 0)
                    },
                ],
                draw_ops: Vec::new(),
                draw_table: None,
                offset_ids: Vec::new(),
            },
        })],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let values = FixedValues {
        rate: 0.0,
        text: "abc",
    };
    let mut font = CountingFont::default();
    renderer.prewarm_text(&values, &mut font);
    assert_eq!(font.0, 6, "three glyphs at two keyframe heights");
    font.0 = 0;
    draw_with_values(&mut renderer, &skin_state(), &values, &mut font);
    assert_eq!(font.0, 3);
}

#[test]
fn judge_timing_number_is_positive_for_fast() {
    let mut state = skin_state();
    assert_eq!(state.number(525), None);
    state.on_judge(
        1,
        RecentJudge {
            kind: 1,
            combo: 1,
            offset_ns: ms(-12),
        },
        0,
    );
    assert_eq!(state.number(525), Some(12));
}

#[test]
fn now_rank_and_gauge_range_ops_follow_play_state() {
    use crate::skin_state::SkinClock;
    use prismic_skin::ops;
    let mut state = skin_state();
    state.set_now_dj_level(2);
    assert!(state.op(ops::NOW_RANK_1P_AAA + 2));
    assert!(!state.op(ops::NOW_RANK_1P_AAA));
    // 게이지 22%는 20~30% 구간(232)이다.
    assert!(state.op(ops::GAUGE_1P_RANGE_FIRST + 2));
    assert!(!state.op(ops::GAUGE_1P_RANGE_FIRST + 1));
}

#[test]
fn held_long_note_uses_the_active_body() {
    let mut skin = skin();
    skin.lanes[0].ln_body_active = Some(source(30));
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
    layout.layout(&notes, &[NoteProgress::Holding], 0, 0.5, 0, &mut sprites);
    assert_eq!(sprites.instances()[0].uv[0], source_u0(30));
    sprites.clear();
    layout.layout(&notes, &[NoteProgress::Pending], 0, 0.5, 0, &mut sprites);
    assert_eq!(sprites.instances()[0].uv[0], source_u0(80));
}

#[test]
fn bpm_at_returns_the_segment_bpm() {
    let map = ScrollMap::new(&[segment(0.0, 0.0, 120.0), segment(1.0, 2.0, 180.0)]);
    assert_eq!(map.bpm_at(-NANOS_PER_SECOND), 120.0);
    assert_eq!(map.bpm_at(NANOS_PER_SECOND / 2), 120.0);
    assert_eq!(map.bpm_at(NANOS_PER_SECOND), 180.0);
}

fn timer_image_skin(timer: i32) -> PlaySkin {
    image_skin(Element {
        source: source(0),
        keyframes: vec![
            Destination {
                timer,
                ..keyframe(0, 0)
            },
            keyframe(1000, 1000),
        ],
        draw_ops: Vec::new(),
        ..Element::default()
    })
}

#[test]
fn rhythm_timer_restarts_at_each_bar_line_and_counts_beats() {
    let mut renderer = SkinRenderer::new(&timer_image_skin(140), 1.0, Vec::new());
    let mut state = skin_state();
    state.update(ms(-10), -0.02);
    assert!(draw_skin(&mut renderer, &state, ms(-10)).is_empty());
    // 마디선은 beat 0과 4. beat 0.5 → 500ms.
    state.update(ms(250), 0.5);
    assert_eq!(
        draw_skin(&mut renderer, &state, ms(250))[0].dst_px()[0],
        500.0
    );
    // beat 4.25 → 다음 마디에서 0.25 beat → 250ms.
    state.update(ms(2125), 4.25);
    assert_eq!(
        draw_skin(&mut renderer, &state, ms(2125))[0].dst_px()[0],
        250.0
    );
}

#[test]
fn ending_timers_start_once() {
    for (timer, start) in [
        (2, SkinState::start_fadeout as fn(&mut SkinState, i64)),
        (3, SkinState::start_failed),
        (48, SkinState::on_full_combo),
    ] {
        let mut renderer = SkinRenderer::new(&timer_image_skin(timer), 1.0, Vec::new());
        let mut state = skin_state();
        assert!(draw_skin(&mut renderer, &state, ms(100)).is_empty());
        start(&mut state, ms(100));
        start(&mut state, ms(300));
        assert_eq!(
            draw_skin(&mut renderer, &state, ms(400))[0].dst_px()[0],
            300.0
        );
    }
}

#[test]
fn combo_timer_restarts_only_when_combo_continues() {
    let mut renderer = SkinRenderer::new(&timer_image_skin(446), 1.0, Vec::new());
    let mut state = skin_state();
    let great = RecentJudge {
        kind: 1,
        combo: 1,
        offset_ns: 0,
    };
    state.on_judge(1, great, ms(100));
    state.on_judge(
        1,
        RecentJudge {
            kind: 3,
            combo: 0,
            ..great
        },
        ms(200),
    );
    assert_eq!(
        draw_skin(&mut renderer, &state, ms(300))[0].dst_px()[0],
        200.0
    );
}

#[test]
fn lift_raises_judge_line_notes_and_cut_line() {
    let mut skin = skin();
    skin.objects = vec![
        SkinObject::JudgeLine(Element {
            source: source(0),
            keyframes: vec![Destination {
                y: 395,
                h: 5,
                ..keyframe(0, 0)
            }],
            draw_ops: Vec::new(),
            offset_ids: vec![prismic_skin::OFFSET_LIFT],
            ..Element::default()
        }),
        SkinObject::Notes,
    ];
    let mut renderer = SkinRenderer::new(&skin, VISIBLE_BEATS, Vec::new());
    // 판정선 y 400 = 레인 전체 길이. LIFT 1/4 → 100px 올라간다.
    renderer.set_lift(0.25);
    let mut state = skin_state();
    state.set_skin(&skin);
    state.set_lane_cover(false, LaneCover::new(false, 0, 250));
    let notes = [note(1.0, 1.0, NoteKind::Normal)];
    let progress = [NoteProgress::Pending];
    let mut sprites = SpriteList::with_capacity(16);
    renderer.draw(
        &state,
        PlayObjects {
            notes: &notes,
            progress: &progress,
            ..NO_OBJECTS
        },
        &mut NoFont,
        0,
        0.0,
        &mut sprites,
    );
    let [judge_line, note] = sprites.instances() else {
        panic!("{:?}", sprites.instances());
    };
    assert_eq!(judge_line.dst_px()[1], 295.0);
    // 1beat 앞 = 레인 길이 400px의 1/4 = 100px 위.
    assert_eq!(note.dst_px()[1], 300.0 - 100.0 - NOTE_HEIGHT_PX as f32);
}

#[test]
fn lane_cover_ops_follow_start_and_cover_state() {
    use crate::skin_state::SkinClock;
    use prismic_skin::ops;
    let mut state = skin_state();
    assert!(!state.op(ops::LANECOVER_ON));
    state.set_lane_cover(true, LaneCover::new(true, 100, 50));
    assert!(state.op(ops::LANECOVER_CHANGING));
    assert!(state.op(ops::LANECOVER_ON));
    assert!(state.op(ops::LIFT_ON));
    state.set_lane_cover(false, LaneCover::new(false, 100, 0));
    assert!(!state.op(ops::LANECOVER_CHANGING));
    assert!(!state.op(ops::LIFT_ON));
}

mod result_graphs {
    use prismic_skin::{
        BarSkin, Element, GaugeChart, ImageIndex, ImageSet, NoteChart, NoteChartKind, SelectObject,
        SelectSkin, StretchType,
    };

    use super::select::FakeFont;
    use super::*;
    use crate::result_graph::{GaugeHistory, NOTE_CHART_CATEGORY_COUNT, NoteColumn, stretch_rect};

    const WHITE_IMAGE: usize = 1;

    fn at(x: i32, y: i32, w: i32, h: i32) -> Destination {
        Destination {
            time_ms: 0,
            x,
            y,
            w,
            h,
            ..note_area()
        }
    }

    fn white(keyframe: Destination) -> Element {
        Element {
            source: Source {
                image: WHITE_IMAGE,
                w: -1,
                h: -1,
                ..source(0)
            },
            keyframes: vec![keyframe],
            ..Element::default()
        }
    }

    fn result_skin(objects: Vec<SelectObject>) -> SelectSkin {
        let base = skin();
        let mut images = base.images;
        images.push(Some(SkinImage {
            width: 1,
            height: 1,
            rgba: vec![255; 4].into(),
        }));
        SelectSkin {
            header: base.header,
            scene_times: SceneTimes::default(),
            images,
            videos: Vec::new(),
            system_images: Vec::new(),
            fonts: Vec::new(),
            objects,
            bar: BarSkin::default(),
            offsets: prismic_skin::OffsetTable::default(),
        }
    }

    struct Values {
        gauge: Vec<f32>,
        columns: Vec<NoteColumn>,
        number: Option<i32>,
    }

    impl SelectSource for Values {
        fn bar_count(&self) -> usize {
            0
        }

        fn bar(&self, _index: usize) -> BarInfo<'_> {
            unreachable!()
        }

        fn selected_bar(&self) -> usize {
            0
        }

        fn op(&self, _id: i32) -> bool {
            false
        }

        fn number(&self, _id: i32) -> Option<i32> {
            self.number
        }

        fn text(&self, _id: i32) -> &str {
            ""
        }

        fn rate(&self, _id: i32) -> f32 {
            0.0
        }

        fn gauge_history(&self) -> Option<GaugeHistory<'_>> {
            Some(GaugeHistory {
                samples_percent: &self.gauge,
                sample_interval_ms: 500,
                duration_ms: 1000,
                border_percent: 80.0,
                max_percent: 100.0,
            })
        }

        fn note_distribution(&self, kind: NoteChartKind) -> &[NoteColumn] {
            if kind == NoteChartKind::Judge {
                &self.columns
            } else {
                &[]
            }
        }
    }

    fn empty() -> Values {
        Values {
            gauge: Vec::new(),
            columns: Vec::new(),
            number: None,
        }
    }

    fn draw(objects: Vec<SelectObject>, values: &Values, now_ms: i64) -> Vec<SpriteInstance> {
        let renderer = SelectRenderer::new(&result_skin(objects), &[]);
        let state = SelectState::new(0, 0);
        let mut sprites = SpriteList::with_capacity(256);
        renderer.draw(
            &state,
            values,
            &mut FakeFont::default(),
            ms(now_ms),
            &mut sprites,
        );
        sprites.instances().to_vec()
    }

    fn rects(sprites: &[SpriteInstance]) -> Vec<[f32; 4]> {
        sprites.iter().map(|sprite| sprite.dst_px()).collect()
    }

    fn gauge_chart(delay_ms: i32) -> SelectObject {
        SelectObject::GaugeChart(GaugeChart {
            element: white(at(0, 0, 101, 52)),
            line_width_px: 2,
            delay_ms,
        })
    }

    #[test]
    fn gauge_chart_draws_areas_and_steps_split_at_the_border() {
        let values = Values {
            gauge: vec![50.0, 90.0, 90.0],
            ..empty()
        };
        let sprites = draw(vec![gauge_chart(0)], &values, 10);
        assert_eq!(
            rects(&sprites),
            [
                [0.0, 0.0, 101.0, 52.0],
                [0.0, 0.0, 101.0, 52.0 * (1.0 - 0.8)],
                [0.0, 25.0, 52.0, 2.0],
                [50.0, 5.0, 2.0, 5.0],
                [50.0, 10.0, 2.0, 15.0],
                [50.0, 5.0, 52.0, 2.0],
            ]
        );
        let green = [0.0, 1.0, 0.0, 1.0];
        let red = [1.0, 0.0, 0.0, 1.0];
        assert_eq!(sprites[2].color, green);
        assert_eq!(sprites[3].color, red);
        assert_eq!(sprites[4].color, green);
        assert_eq!(sprites[5].color, red);
    }

    #[test]
    fn gauge_chart_reveals_from_the_left_and_stops_where_samples_end() {
        let values = Values {
            gauge: vec![50.0, 90.0, 90.0],
            ..empty()
        };
        let sprites = draw(vec![gauge_chart(1000)], &values, 500);
        assert_eq!(sprites.len(), 6);
        assert_eq!(sprites[5].dst_px(), [50.0, 5.0, 2.5, 2.0]);

        // 중단한 플레이는 샘플이 곡 끝 전에 끝난다. 그 뒤에는 선이 없다.
        let aborted = Values {
            gauge: vec![50.0, 40.0],
            ..empty()
        };
        let sprites = draw(vec![gauge_chart(0)], &aborted, 10);
        assert_eq!(sprites.len(), 4);
        assert_eq!(sprites[2].dst_px(), [0.0, 25.0, 52.0, 2.0]);

        assert!(draw(vec![gauge_chart(0)], &empty(), 10).len() <= 2);
    }

    fn judge_chart(order_reverse: bool) -> SelectObject {
        SelectObject::NoteChart(NoteChart {
            element: white(at(0, 0, 20, 100)),
            kind: NoteChartKind::Judge,
            delay_ms: 0,
            background_off: true,
            order_reverse,
            no_gap: true,
            no_gap_x: false,
        })
    }

    fn column(counts: &[u16]) -> NoteColumn {
        let mut column = [0; NOTE_CHART_CATEGORY_COUNT];
        column[..counts.len()].copy_from_slice(counts);
        column
    }

    #[test]
    fn note_chart_stacks_categories_from_the_bottom() {
        let values = Values {
            columns: vec![column(&[0, 3, 2]), column(&[1])],
            ..empty()
        };
        let sprites = draw(vec![judge_chart(false)], &values, 10);
        assert_eq!(
            rects(&sprites),
            [
                [0.0, 85.0, 8.0, 15.0],
                [0.0, 75.0, 8.0, 10.0],
                [10.0, 95.0, 8.0, 5.0],
            ]
        );
        assert_eq!(sprites[0].color, [0.0, 136.0 / 255.0, 1.0, 1.0]);

        let reversed = draw(vec![judge_chart(true)], &values, 10);
        assert_eq!(
            rects(&reversed)[..2],
            [[0.0, 90.0, 8.0, 10.0], [0.0, 75.0, 8.0, 15.0]]
        );
    }

    #[test]
    fn note_chart_grows_rows_by_ten_and_draws_cells_with_gaps() {
        let values = Values {
            columns: vec![column(&[0, 25]), column(&[0, 1])],
            ..empty()
        };
        let chart = SelectObject::NoteChart(NoteChart {
            no_gap: false,
            ..match judge_chart(false) {
                SelectObject::NoteChart(chart) => chart,
                _ => unreachable!(),
            }
        });
        let sprites = draw(vec![chart], &values, 10);
        // 30줄로 늘어나 한 줄이 100/150 = 2/3배가 된다. 칸 하나는 4줄 높이다.
        assert_eq!(sprites.len(), 26);
        let scale_y = 100.0 / 150.0;
        let last = sprites[25].dst_px();
        assert_eq!(last[0], 10.0);
        assert!((last[3] - 4.0 * scale_y).abs() < 1e-4);
        assert!((last[1] - (100.0 - 4.0 * scale_y)).abs() < 1e-4);
    }

    fn lamp(cycle_ms: i32, div_y: i32, cells_per_value: u32) -> SelectObject {
        SelectObject::ImageIndex(ImageIndex {
            element: Element {
                source: Source {
                    w: 20,
                    h: 100,
                    div_y,
                    cycle_ms,
                    ..source(0)
                },
                keyframes: vec![at(5, 5, 20, 10)],
                ..Element::default()
            },
            value_id: 370,
            cells_per_value,
        })
    }

    #[test]
    fn image_index_picks_the_value_cell_and_animates_inside_it() {
        let number = |number| Values { number, ..empty() };
        let sprites = draw(vec![lamp(0, 10, 1)], &number(Some(3)), 10);
        assert_eq!(sprites.len(), 1);
        assert!((sprites[0].uv[1] - 0.3).abs() < 1e-6);

        let sprites = draw(vec![lamp(100, 10, 2)], &number(Some(1)), 60);
        assert!((sprites[0].uv[1] - 0.3).abs() < 1e-6);

        assert!(draw(vec![lamp(0, 10, 1)], &number(None), 10).is_empty());
        assert!(draw(vec![lamp(100, 10, 2)], &number(Some(5)), 10).is_empty());
    }

    fn image_set() -> SelectObject {
        let upper = Source {
            w: 20,
            h: 50,
            ..source(0)
        };
        let lower = Source { y: 50, ..upper };
        SelectObject::ImageSet(ImageSet {
            element: Element {
                source: upper,
                keyframes: vec![at(5, 5, 20, 10)],
                ..Element::default()
            },
            sources: vec![upper, lower],
            value_id: 42,
        })
    }

    #[test]
    fn image_set_picks_the_value_set_and_falls_back_to_the_first() {
        let number = |number| Values { number, ..empty() };
        let top_v = |value| {
            let sprites = draw(vec![image_set()], &number(value), 10);
            sprites.first().map(|sprite| sprite.uv[1])
        };
        assert_eq!(top_v(Some(0)), Some(0.0));
        assert_eq!(top_v(Some(1)), Some(0.5));
        assert_eq!(top_v(Some(2)), Some(0.0), "세트 수 이상이면 첫 세트");
        assert_eq!(top_v(Some(-1)), None);
        assert_eq!(top_v(None), None);
    }

    #[test]
    fn stretch_types_follow_beatoraja() {
        let full = [0.0, 0.0, 1.0, 1.0];
        let (rect, uv) = stretch_rect(
            StretchType::FitOuterTrimmed,
            [0.0, 0.0, 1920.0, 1080.0],
            [1000.0, 1000.0],
            full,
        );
        assert_eq!(rect, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(uv, [0.0, 0.21875, 1.0, 0.78125]);

        let rect_of = |stretch, rect, image| stretch_rect(stretch, rect, image, full).0;
        let wide = [0.0, 0.0, 200.0, 100.0];
        assert_eq!(rect_of(StretchType::Stretch, wide, [100.0, 100.0]), wide);
        assert_eq!(
            rect_of(StretchType::FitInner, wide, [100.0, 100.0]),
            [50.0, 0.0, 100.0, 100.0]
        );
        assert_eq!(
            rect_of(StretchType::FitOuter, wide, [100.0, 100.0]),
            [0.0, -50.0, 200.0, 200.0]
        );
        assert_eq!(
            rect_of(StretchType::FitHeight, wide, [50.0, 100.0]),
            [75.0, 0.0, 50.0, 100.0]
        );
        assert_eq!(
            rect_of(StretchType::FitWidth, wide, [50.0, 100.0]),
            [0.0, -150.0, 200.0, 400.0]
        );
        assert_eq!(
            rect_of(StretchType::NoExpanding, wide, [50.0, 50.0]),
            [75.0, 25.0, 50.0, 50.0]
        );
        assert_eq!(
            rect_of(StretchType::NoResize, wide, [400.0, 50.0]),
            [-100.0, 25.0, 400.0, 50.0]
        );
        let (rect, uv) = stretch_rect(
            StretchType::NoResizeTrimmed,
            [0.0, 0.0, 10.0, 10.0],
            [20.0, 5.0],
            full,
        );
        assert_eq!(rect, [0.0, 2.5, 10.0, 5.0]);
        assert_eq!(uv, [0.25, 0.0, 0.75, 1.0]);

        let draw_stretched = |stretch| {
            let mut element = white(at(0, 0, 200, 100));
            element.source = Source {
                w: 100,
                h: 100,
                ..source(0)
            };
            element.stretch = stretch;
            draw(vec![SelectObject::Image(element)], &empty(), 10)
        };
        assert_eq!(
            draw_stretched(StretchType::FitInner)[0].dst_px(),
            [50.0, 0.0, 100.0, 100.0]
        );
        assert_eq!(
            draw_stretched(StretchType::Stretch)[0].dst_px(),
            [0.0, 0.0, 200.0, 100.0]
        );
    }
}

struct NumberValues(Option<i32>);

impl PlaySource for NumberValues {
    fn number(&self, _id: i32) -> Option<i32> {
        self.0
    }

    fn text(&self, _id: i32) -> &str {
        ""
    }

    fn rate(&self, _id: i32) -> f32 {
        1.0
    }
}

#[test]
fn reference_number_slider_maps_min_to_max_onto_its_range() {
    let slider = |number_range| {
        SkinObject::Slider(prismic_skin::Slider {
            element: Element {
                source: source(0),
                keyframes: vec![keyframe(0, 0)],
                ..Element::default()
            },
            direction: prismic_skin::SliderDirection::Down,
            range_px: 200,
            value_id: 6,
            number_range,
        })
    };
    let skin = PlaySkin {
        // 20은 10~30의 가운데다. 범위를 뒤집어도(30~10) 같은 쪽 끝에서 잰 거리가 같다.
        objects: vec![slider(Some([10, 30])), slider(Some([30, 10]))],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let drawn = draw_with_values(
        &mut renderer,
        &skin_state(),
        &NumberValues(Some(25)),
        &mut NoFont,
    );
    assert_eq!(drawn[0].dst_px()[1], 150.0);
    assert_eq!(drawn[1].dst_px()[1], 50.0);
    // 숫자가 없으면 rate가 아니라 0이다.
    let drawn = draw_with_values(
        &mut renderer,
        &skin_state(),
        &NumberValues(None),
        &mut NoFont,
    );
    assert_eq!(drawn[0].dst_px()[1], 0.0);
}

#[test]
fn custom_offsets_move_up_and_grow_around_the_center() {
    const OFFSET_ID: i32 = 40;
    let mut skin = image_skin(Element {
        source: source(0),
        keyframes: vec![Destination {
            y: 100,
            w: 20,
            h: 10,
            ..keyframe(0, 50)
        }],
        offset_ids: vec![OFFSET_ID],
        ..Element::default()
    });
    skin.offsets.set(
        OFFSET_ID,
        prismic_skin::SkinOffset {
            x: 5,
            y: 10,
            w: 4,
            h: 2,
            ..Default::default()
        },
    );
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let mut state = skin_state();
    state.set_skin(&skin);
    let drawn = draw_with_values(&mut renderer, &state, &NumberValues(None), &mut NoFont);
    assert_eq!(drawn[0].dst_px(), [53.0, 89.0, 24.0, 12.0]);
}

fn turntable_angle_deg(state: &SkinState) -> f32 {
    let skin = image_skin(Element {
        source: source(0),
        keyframes: vec![keyframe(0, 0)],
        offset_ids: vec![prismic_skin::OFFSET_SCRATCHANGLE_1P],
        ..Element::default()
    });
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    let drawn = draw_with_values(&mut renderer, state, &NumberValues(None), &mut NoFont);
    let [right_x, right_y, ..] = drawn[0].edges_px;
    // 화면에서 반시계 방향이 양수다(y는 아래로).
    (-right_y).atan2(right_x).to_degrees().rem_euclid(360.0)
}

#[test]
fn turntable_turns_by_the_held_scratch_key() {
    let mut state = skin_state();
    state.update(ms(-1000), 0.0);
    assert_eq!(turntable_angle_deg(&state), 0.0);

    state.update(ms(-400), 0.0);
    assert!((turntable_angle_deg(&state) - 260.0).abs() < 1e-3);

    state.set_scratch_keys([true, false]);
    state.update(ms(200), 0.0);
    assert!((turntable_angle_deg(&state) - 320.0).abs() < 1e-3);

    state.set_scratch_keys([false, false]);
    state.update(ms(800), 0.0);
    assert!((turntable_angle_deg(&state) - 220.0).abs() < 1e-3);

    state.set_scratch_keys([false, true]);
    state.update(ms(1400), 0.0);
    assert!((turntable_angle_deg(&state) - 320.0).abs() < 1e-3);

    state.set_scratch_keys([true, true]);
    state.update(ms(2000), 0.0);
    assert!((turntable_angle_deg(&state) - 20.0).abs() < 1e-3);
}

#[test]
fn bpm_and_stop_lines_scroll_like_bar_lines() {
    let line = |x| Element {
        source: source(0),
        keyframes: vec![Destination {
            x,
            y: JUDGE_Y_PX as i32,
            w: 40,
            h: 2,
            ..note_area()
        }],
        ..Element::default()
    };
    let skin = PlaySkin {
        objects: vec![SkinObject::Notes],
        bpm_line: Some(line(10)),
        stop_line: Some(line(20)),
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 4.0, Vec::new());
    renderer.set_change_line_beats(vec![0.5, 2.0], vec![3.0]);
    let mut sprites = SpriteList::with_capacity(16);
    renderer.draw(&skin_state(), NO_OBJECTS, &mut NoFont, 0, 1.0, &mut sprites);
    let lines: Vec<[f32; 2]> = sprites
        .instances()
        .iter()
        .map(|sprite| [sprite.dst_px()[0], sprite.dst_px()[1]])
        .collect();
    // beat 0.5는 지났다. 레인 400px = 4beat이므로 1beat 앞은 100px 위다.
    assert_eq!(
        lines,
        [[10.0, JUDGE_Y_PX - 100.0], [20.0, JUDGE_Y_PX - 200.0]]
    );
}

#[test]
fn timing_chart_puts_recent_judgments_fast_to_the_right() {
    const LINE: [u8; 4] = [255, 0, 0, 255];
    let skin = PlaySkin {
        objects: vec![SkinObject::TimingChart(prismic_skin::TimingChart {
            element: Element {
                source: source(0),
                keyframes: vec![Destination {
                    w: 21,
                    h: 10,
                    ..keyframe(0, 100)
                }],
                ..Element::default()
            },
            judge_width_ms: 10,
            line_width_px: 1,
            colors: [LINE, [0; 4], [0; 4], [0; 4], [0; 4], [0; 4], [0; 4]],
            draw_decay: false,
        })],
        ..skin()
    };
    let mut renderer = SkinRenderer::new(&skin, 1.0, Vec::new());
    renderer.set_timing_windows([[-1, 1], [-2, 2], [-5, 5], [-8, 8], [-9, 10]]);
    let mut state = skin_state();
    let judge = |kind, offset_ms: i64| RecentJudge {
        kind,
        combo: 0,
        offset_ns: offset_ms * NANOS_PER_MILLI,
    };
    // 3ms 이르게 친 GREAT와 POOR. POOR는 그래프에 넣지 않는다.
    state.on_judge(1, judge(1, -3), 0);
    state.on_judge(1, judge(4, 5), 0);
    let drawn = draw_with_values(&mut renderer, &state, &NumberValues(None), &mut NoFont);
    let lines: Vec<&SpriteInstance> = drawn
        .iter()
        .filter(|sprite| sprite.color == [1.0, 0.0, 0.0, 1.0])
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].dst_px(), [113.0, 0.0, 1.0, 10.0]);
}

#[test]
fn option_panel_timers_follow_the_open_panel() {
    use crate::SelectState;
    const PANEL1_ON: usize = 21;
    const PANEL3_ON: usize = 23;
    const PANEL1_OFF: usize = 31;
    const PANEL3_OFF: usize = 33;
    let mut state = SelectState::new(0, 0);
    state.set_panel(1, ms(10));
    assert_eq!(state.timer_started_ns(PANEL1_ON), Some(ms(10)));
    assert_eq!(state.timer_started_ns(PANEL1_OFF), None);
    // 다른 패널로 바뀌면 앞 패널은 닫히고 새 패널이 열린다.
    state.set_panel(3, ms(20));
    assert_eq!(state.timer_started_ns(PANEL1_ON), None);
    assert_eq!(state.timer_started_ns(PANEL1_OFF), Some(ms(20)));
    assert_eq!(state.timer_started_ns(PANEL3_ON), Some(ms(20)));
    // 같은 패널이면 타이머를 다시 켜지 않는다.
    state.set_panel(3, ms(25));
    assert_eq!(state.timer_started_ns(PANEL3_ON), Some(ms(20)));
    state.set_panel(0, ms(30));
    assert_eq!(state.panel(), 0);
    assert_eq!(state.timer_started_ns(PANEL3_ON), None);
    assert_eq!(state.timer_started_ns(PANEL3_OFF), Some(ms(30)));
}
